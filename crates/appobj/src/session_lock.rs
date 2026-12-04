use crate::meta::{arg_value, member_name};
use crate::session::call_ctx;
use crate::session_info::outside_call;
use bsl_prim::{BslDate, Str};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const TYPE: &str = "БлокировкаСеансов";
const GLOBAL: &str = "Глобальный контекст";

#[derive(Clone, Default)]
pub(crate) struct LockData {
    set: bool,
    begin: Option<BslDate>,
    end: Option<BslDate>,
    message: String,
    key: String,
    param: String,
}

#[derive(Default)]
pub(crate) struct SessionLockState(Mutex<LockData>);

impl SessionLockState {
    fn get(&self) -> LockData {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, data: LockData) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = data;
    }
}

struct SessionsLock {
    ty: TypeIdx,
    data: RefCell<LockData>,
}

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(TYPE, what)
}

fn date(d: Option<BslDate>) -> Value {
    Value::Date(d.unwrap_or(BslDate::EMPTY))
}

impl HostObject for SessionsLock {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let d = self.data.borrow();
        match member_name(catalog(), self.ty, m) {
            Some((false, _, "Use")) => Ok(Value::Bool(d.set)),
            Some((false, _, "Begin")) => Ok(date(d.begin)),
            Some((false, _, "End")) => Ok(date(d.end)),
            Some((false, _, "Message")) => Ok(Value::String(Str::from(d.message.as_str()))),
            Some((false, _, "KeyCode")) => Ok(Value::String(Str::from(d.key.as_str()))),
            Some((false, _, "Parameter")) => Ok(Value::String(Str::from(d.param.as_str()))),
            Some((_, ru, _)) => Err(refuse(ru).into()),
            None => Err(refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name = member_name(catalog(), self.ty, m);
        let mut d = self.data.borrow_mut();
        match (name, v) {
            (Some((false, _, "Use")), Value::Bool(b)) => d.set = b,
            (Some((false, _, "Begin")), Value::Date(x)) => d.begin = Some(x),
            (Some((false, _, "End")), Value::Date(x)) => d.end = Some(x),
            (Some((false, _, "Message")), Value::String(s)) => d.message = s.to_string_lossy(),
            (Some((false, _, "KeyCode")), Value::String(s)) => d.key = s.to_string_lossy(),
            (Some((false, _, "Parameter")), Value::String(s)) => d.param = s.to_string_lossy(),
            (Some((false, ru, _)), _) => {
                return Err(refuse(&format!("{ru}: значение другого типа")).into());
            }
            (Some((_, ru, _)), _) => return Err(refuse(ru).into()),
            (None, _) => return Err(refuse(&m.0.to_string()).into()),
        }
        Ok(())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(&what).into())
    }
}

fn new_lock(ty: TypeIdx, data: LockData) -> Value {
    Value::Object(Rc::new(SessionsLock {
        ty,
        data: RefCell::new(data),
    }))
}

fn admit(ex: &mut Execution, method: &str) -> CallResult<()> {
    let privileged = ex.effective_flags().privileged;
    let ctx = call_ctx(ex).ok_or_else(outside_call)?;
    if ctx.sess.user().no_users || privileged {
        return Ok(());
    }
    Err(HostError::not_implemented(GLOBAL, &format!("{method}: сеанс с пользователями")).into())
}

pub(crate) fn register(app: &Arc<crate::Application>, reg: &mut Registry) {
    let Some(ty) = catalog().find_type(TYPE) else {
        return;
    };
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| Ok(new_lock(ty, LockData::default())))),
        },
    );
    let state = app.session_lock().clone();
    reg.global_fn(
        "ПолучитьБлокировкуСеансов",
        "GetSessionsLock",
        Arc::new(move |ex, _| {
            admit(ex, "ПолучитьБлокировкуСеансов")?;
            Ok(new_lock(ty, state.get()))
        }),
    );
    let state = app.session_lock().clone();
    reg.global_fn(
        "УстановитьБлокировкуСеансов",
        "SetSessionsLock",
        Arc::new(move |ex, args| {
            admit(ex, "УстановитьБлокировкуСеансов")?;
            let v = arg_value(ex, args, 0)?;
            let data = match &v {
                Value::Object(o) => o
                    .as_any()
                    .downcast_ref::<SessionsLock>()
                    .map(|l| l.data.borrow().clone()),
                _ => None,
            };
            let Some(data) = data else {
                return Err(HostError::not_implemented(
                    GLOBAL,
                    "УстановитьБлокировкуСеансов: не БлокировкаСеансов",
                )
                .into());
            };
            state.set(data);
            Ok(Value::Undefined)
        }),
    );
}
