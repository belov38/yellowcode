mod json;

use crate::Application;
use crate::meta::{arg_value, member_name, no_field};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeIdx, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use json::notification_json;

const MANAGER: &str = "УведомленияКлиента";

#[derive(Default)]
pub(crate) struct Notices {
    queues: Mutex<HashMap<u32, VecDeque<String>>>,
    arrived: Condvar,
}

impl Notices {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, VecDeque<String>>> {
        self.queues.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn send(&self, to: Option<&[u32]>, body: &str) -> Vec<u32> {
        let mut q = self.lock();
        let mut missing = Vec::new();
        match to {
            None => q.values_mut().for_each(|v| v.push_back(body.to_string())),
            Some(numbers) => {
                for n in numbers {
                    match q.get_mut(n) {
                        Some(v) => v.push_back(body.to_string()),
                        None => missing.push(*n),
                    }
                }
            }
        }
        drop(q);
        self.arrived.notify_all();
        missing
    }
}

impl Application {
    pub fn open_notifications(&self, number: u32) {
        self.notices.lock().entry(number).or_default();
    }

    pub fn close_notifications(&self, number: u32) {
        self.notices.lock().remove(&number);
        self.notices.arrived.notify_all();
    }

    pub fn wait_notification(&self, number: u32, timeout: Duration) -> Option<String> {
        let until = Instant::now() + timeout;
        let mut q = self.notices.lock();
        loop {
            if let Some(body) = q.get_mut(&number)?.pop_front() {
                return Some(body);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            q = self
                .notices
                .arrived
                .wait_timeout(q, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let c = catalog();
    let (Some(p), Some(ty)) = (
        c.find_global_property(MANAGER),
        c.find_type("МенеджерУведомленийКлиента"),
    ) else {
        return;
    };
    let app = app.clone();
    reg.global_prop(
        MANAGER,
        &p.name_en.clone(),
        Arc::new(move |_| {
            Ok(Value::Object(Rc::new(Manager {
                app: app.clone(),
                ty,
            })))
        }),
    );
}

struct Manager {
    app: Arc<Application>,
    ty: TypeIdx,
}

impl Manager {
    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(MANAGER, what)
    }

    fn send(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let key = arg_value(ex, args, 0)?;
        let Value::String(key) = &key else {
            return Err(self
                .refuse("ОтправитьУведомление: ключ не строкой (не наблюдалось)")
                .into());
        };
        let key = json::text(key).map_err(|what| self.refuse(&what))?;
        let data = arg_value(ex, args, 1)?;
        let to = match arg_value(ex, args, 2)? {
            Value::Undefined => None,
            v => {
                let items = bsl_stdlib::array_items(&v).ok_or_else(|| {
                    self.refuse("ОтправитьУведомление: адресаты не массивом номеров сеансов (не наблюдалось)")
                })?;
                let mut numbers = Vec::with_capacity(items.len());
                for x in &items {
                    let n = match x {
                        Value::Number(n) if n.is_integer() => {
                            n.to_i64().and_then(|n| u32::try_from(n).ok())
                        }
                        _ => None,
                    };
                    numbers.push(n.ok_or_else(|| {
                        self.refuse(
                            "ОтправитьУведомление: адресат не номером сеанса (не наблюдалось)",
                        )
                    })?);
                }
                Some(numbers)
            }
        };
        let variant = ex.script_variant();
        let runtime = ex.runtime();
        let ty = |v: &Value| {
            let name = runtime.types().name(v.type_id(), variant).to_string();
            let mut text = name;
            let mut e = bsl_vm::error_info_of(v);
            while let Some(info) = e {
                text.push_str(&format!(
                    " «{}» ({}, line {})",
                    info.description.to_string_lossy(),
                    info.module_name.to_string_lossy(),
                    info.line
                ));
                e = info.cause.clone();
            }
            text
        };
        let app = &self.app;
        let lang = ex.lang();
        let error = |info: &bsl_vm::ErrorInfo| {
            crate::raised::json(
                info,
                &crate::raised::Place {
                    origin: "",
                    sysver: "",
                    lang,
                    module_id: &|m| app.module_id(m),
                },
            )
        };
        let names = json::Names {
            of_type: &ty,
            error: &error,
        };
        let body = notification_json(&key, &data, &names).map_err(|what| self.refuse(&what))?;
        let missing = self.app.notices.send(to.as_deref(), &body);
        if !missing.is_empty() {
            eprintln!(
                "УведомленияКлиента.ОтправитьУведомление «{key}»: нет сеансов с номерами {missing:?}, не доставлено"
            );
        }
        Ok(Value::Undefined)
    }
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(no_field(&m.0.to_string()).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(no_field(&m.0.to_string()).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        match en {
            "SendNotification" => self.send(ex, args),
            _ => Err(self.refuse(ru).into()),
        }
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<Manager>()
                .is_some_and(|o| Arc::ptr_eq(&o.app, &self.app)),
        )
    }
}
