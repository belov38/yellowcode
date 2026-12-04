use crate::Application;
use crate::meta::{arg_value, member_name};
use crate::model::MdPath;
use brace::Node;
use bsl_prim::{Str, fold_name};
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec, register_codec};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, Registry,
    RetainedMemory, TypeId, TypeIdx, TypeImpl, Value, creation_number,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const USAGE: &str = "ИспользованиеСобытияЖурналаРегистрации";
const ACCESS: &str = "ОписаниеИспользованияСобытияДоступЖурналаРегистрации";
const GET: &str = "ПолучитьИспользованиеСобытияЖурналаРегистрации";
const SET: &str = "УстановитьИспользованиеСобытияЖурналаРегистрации";
const ACCESS_EVENTS: [&str; 2] = ["_$Access$_.Access", "_$Access$_.AccessDenied"];

#[derive(Clone, Debug, PartialEq)]
struct AccessData {
    object: String,
    access: Vec<String>,
    registration: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Described {
    Undefined,
    Text(String),
    Accesses(Vec<AccessData>),
}

#[derive(Clone, Debug, PartialEq)]
struct UsageData {
    used: bool,
    description: Described,
}

#[derive(Default)]
pub(crate) struct EventUsages {
    set: Mutex<HashMap<String, UsageData>>,
}

impl EventUsages {
    fn get(&self, event: &str) -> UsageData {
        let set = self.set.lock().unwrap_or_else(|e| e.into_inner());
        set.get(event).cloned().unwrap_or_else(|| UsageData {
            used: true,
            description: if ACCESS_EVENTS.contains(&event) {
                Described::Accesses(Vec::new())
            } else {
                Described::Undefined
            },
        })
    }

    fn put(&self, event: &str, u: UsageData) {
        self.set
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(event.to_string(), u);
    }
}

fn refuse(ty: &str, member: &str) -> HostError {
    HostError::not_implemented(ty, member)
}

fn bad_param(n: usize) -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: VALUE_MISMATCH,
        args: vec![n.to_string()],
        suffix: String::new(),
    });
    e
}

fn invalid_description(object: &str) -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    use platform_catalog::messages::{Lang, render_key};
    let head = |lang| render_key(VALUE_MISMATCH, &["2".to_string()], "", lang).unwrap_or_default();
    HostError::text(
        &format!(
            "{} (Неверное описание регистрации доступа: {object}.)",
            head(Lang::Ru)
        ),
        &format!(
            "{} (Invalid access registration description: {object}.)",
            head(Lang::En)
        ),
    )
}

struct Usage {
    ty: TypeIdx,
    used: Cell<bool>,
    description: RefCell<Value>,
    hash: i32,
}

fn new_usage(ty: TypeIdx, used: bool, description: Value) -> Value {
    Value::Object(Rc::new(Usage {
        ty,
        used: Cell::new(used),
        description: RefCell::new(description),
        hash: creation_number() as i32,
    }))
}

fn usage_flag(ex: &mut Execution, v: Value) -> CallResult<bool> {
    match v {
        Value::Bool(b) => Ok(b),
        Value::Number(_) | Value::String(_) => match ex.call_global("Булево", &mut [Arg::Val(v)])?
        {
            Value::Bool(b) => Ok(b),
            _ => Err(crate::session::internal("Булево").into()),
        },
        Value::Undefined => Err(crate::session::type_mismatch().into()),
        _ => Err(refuse(USAGE, "Использование: значение другого типа").into()),
    }
}

impl HostObject for Usage {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(self.hash)
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            HostObject::type_id(self),
        )))
    }
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        visit.value(&self.description.borrow())?;
        Ok(true)
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, "Использование", _)) => Ok(Value::Bool(self.used.get())),
            Some((false, "ОписаниеИспользования", _)) => {
                Ok(self.description.borrow().clone())
            }
            Some((_, ru, _)) => Err(refuse(USAGE, ru).into()),
            None => Err(refuse(USAGE, &m.0.to_string()).into()),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match member_name(catalog(), self.ty, m) {
            Some((false, "Использование", _)) => self.used.set(usage_flag(ex, v)?),
            Some((false, "ОписаниеИспользования", _)) => {
                *self.description.borrow_mut() = v
            }
            Some((_, ru, _)) => return Err(refuse(USAGE, ru).into()),
            None => return Err(refuse(USAGE, &m.0.to_string()).into()),
        }
        Ok(())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(refuse(USAGE, ru).into()),
            None => Err(refuse(USAGE, &m.0.to_string()).into()),
        }
    }
}

struct Access {
    ty: TypeIdx,
    object: RefCell<Str>,
    access: RefCell<Value>,
    registration: RefCell<Value>,
    hash: i32,
}

fn new_array(ex: &mut Execution, items: &[String]) -> CallResult<Value> {
    let a = ex.construct_by_name("Массив", &mut [])?;
    for s in items {
        ex.call_method(
            &a,
            "Добавить",
            &mut [Arg::Val(Value::from(s.as_str()))],
            false,
        )?;
    }
    Ok(a)
}

fn new_access(ex: &mut Execution, ty: TypeIdx, d: &AccessData) -> CallResult<Value> {
    let access = new_array(ex, &d.access)?;
    let registration = new_array(ex, &d.registration)?;
    Ok(Value::Object(Rc::new(Access {
        ty,
        object: RefCell::new(Str::from(d.object.as_str())),
        access: RefCell::new(access),
        registration: RefCell::new(registration),
        hash: creation_number() as i32,
    })))
}

fn as_access(v: &Value) -> Option<&Access> {
    match v {
        Value::Object(o) => o.as_any().downcast_ref::<Access>(),
        _ => None,
    }
}

fn strings(ex: &mut Execution, v: &Value) -> CallResult<Option<Vec<String>>> {
    let Some(items) = bsl_stdlib::array_items(v) else {
        return Ok(None);
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Value::String(s) => out.push(s.to_string_lossy()),
            _ => return Ok(None),
        }
    }
    ex.reserve(out.iter().map(|s| s.len() as u64 + 16).sum())?;
    Ok(Some(out))
}

impl Access {
    fn data(&self, ex: &mut Execution) -> CallResult<AccessData> {
        let access = self.access.borrow().clone();
        let registration = self.registration.borrow().clone();
        let (Some(access), Some(registration)) =
            (strings(ex, &access)?, strings(ex, &registration)?)
        else {
            return Err(refuse(ACCESS, "поля: не массив строк").into());
        };
        Ok(AccessData {
            object: self.object.borrow().to_string_lossy(),
            access,
            registration,
        })
    }
}

impl HostObject for Access {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(self.hash)
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            HostObject::type_id(self),
        )))
    }
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        visit.value(&Value::String(self.object.borrow().clone()))?;
        visit.value(&self.access.borrow())?;
        visit.value(&self.registration.borrow())?;
        Ok(true)
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, "Объект", _)) => Ok(Value::String(self.object.borrow().clone())),
            Some((false, "ПоляДоступа", _)) => Ok(self.access.borrow().clone()),
            Some((false, "ПоляРегистрации", _)) => {
                Ok(self.registration.borrow().clone())
            }
            Some((_, ru, _)) => Err(refuse(ACCESS, ru).into()),
            None => Err(refuse(ACCESS, &m.0.to_string()).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let fields = |v: Value, ru: &str| -> CallResult<Value> {
            match v {
                v if bsl_stdlib::array_items(&v).is_some() => Ok(v),
                Value::String(_) => Err(crate::session::type_mismatch().into()),
                _ => Err(refuse(ACCESS, &format!("{ru}: не массив")).into()),
            }
        };
        match member_name(catalog(), self.ty, m) {
            Some((false, ru @ "Объект", _)) => match v {
                Value::String(s) => *self.object.borrow_mut() = s,
                _ => return Err(refuse(ACCESS, &format!("{ru}: значение не строка")).into()),
            },
            Some((false, ru @ "ПоляДоступа", _)) => {
                *self.access.borrow_mut() = fields(v, ru)?
            }
            Some((false, ru @ "ПоляРегистрации", _)) => {
                *self.registration.borrow_mut() = fields(v, ru)?
            }
            Some((_, ru, _)) => return Err(refuse(ACCESS, ru).into()),
            None => return Err(refuse(ACCESS, &m.0.to_string()).into()),
        }
        Ok(())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(refuse(ACCESS, ru).into()),
            None => Err(refuse(ACCESS, &m.0.to_string()).into()),
        }
    }
}

struct UsageCodec;

impl ValueCodec for UsageCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(u) = v.as_any().downcast_ref::<Usage>() else {
            return Err(ex.error(crate::session::internal(
                "the codec of a usage of an event got another object",
            )));
        };
        let description = u.description.borrow().clone();
        let d = w.write_value(ex, &description)?;
        Ok(Some(vec![Node::List(vec![
            Node::int(i64::from(u.used.get())),
            d,
        ])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        _: &[Node],
        _: &mut InternalReader,
    ) -> Result<Value, Exception> {
        Err(ex.error(refuse(USAGE, "ЗначениеИзСтрокиВнутр")))
    }
}

struct AccessCodec;

impl ValueCodec for AccessCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(a) = v.as_any().downcast_ref::<Access>() else {
            return Err(ex.error(crate::session::internal(
                "the codec of an access description got another object",
            )));
        };
        let d = a.data(ex).map_err(|e| match e {
            bsl_vm::CallError::Exc(x) => x,
            other => ex.error(crate::session::internal(&format!("{other:?}"))),
        })?;
        let mut list = |items: &[String], ex: &mut Execution| -> Result<Node, Exception> {
            let mut l = vec![Node::int(items.len() as i64)];
            for s in items {
                l.push(w.write_value(ex, &Value::from(s.as_str()))?);
            }
            Ok(Node::List(l))
        };
        let access = list(&d.access, ex)?;
        let registration = list(&d.registration, ex)?;
        Ok(Some(vec![Node::List(vec![
            Node::str(d.object),
            access,
            registration,
        ])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        _: &[Node],
        _: &mut InternalReader,
    ) -> Result<Value, Exception> {
        Err(ex.error(refuse(ACCESS, "ЗначениеИзСтрокиВнутр")))
    }
}

fn event_arg(ex: &mut Execution, args: &[Arg], member: &str) -> CallResult<String> {
    match arg_value(ex, args, 0)? {
        Value::String(s) if s.is_empty() => Err(bad_param(1).into()),
        Value::String(s) => Ok(s.to_string_lossy()),
        Value::Number(_) => Err(crate::meta::type_mismatch(1).into()),
        _ => Err(refuse("Глобальный контекст", &format!("{member}: имя события")).into()),
    }
}

struct Types {
    usage: TypeIdx,
    access: TypeIdx,
}

fn get(ex: &mut Execution, args: &mut [Arg], app: &Application, t: &Types) -> CallResult<Value> {
    let event = event_arg(ex, args, GET)?;
    let u = app.event_usages().get(&event);
    let description = match &u.description {
        Described::Undefined => Value::Undefined,
        Described::Text(s) => Value::from(s.as_str()),
        Described::Accesses(list) => {
            let a = ex.construct_by_name("Массив", &mut [])?;
            for d in list {
                let item = new_access(ex, t.access, d)?;
                ex.call_method(&a, "Добавить", &mut [Arg::Val(item)], false)?;
            }
            a
        }
    };
    Ok(new_usage(t.usage, u.used, description))
}

fn has_field(app: &Application, obj: crate::model::ObjId, name: &str) -> bool {
    let folded = fold_name(name);
    app.model()
        .obj(obj)
        .fields
        .iter()
        .any(|f| fold_name(&f.name) == folded)
}

fn described(ex: &mut Execution, app: &Application, v: &Value) -> CallResult<Described> {
    match v {
        Value::Undefined => return Ok(Described::Undefined),
        Value::String(s) => return Ok(Described::Text(s.to_string_lossy())),
        _ => {}
    }
    let Some(items) = bsl_stdlib::array_items(v) else {
        return Err(refuse(
            "Глобальный контекст",
            &format!("{SET}: описание использования"),
        )
        .into());
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(a) = as_access(&item) else {
            return Err(refuse(
                "Глобальный контекст",
                &format!("{SET}: элемент описания использования"),
            )
            .into());
        };
        let d = a.data(ex)?;
        match app.model().find_full_name(&d.object) {
            Some(MdPath::Object(obj)) => {
                if let Some(f) = d
                    .access
                    .iter()
                    .chain(&d.registration)
                    .find(|f| !has_field(app, obj, f))
                {
                    return Err(refuse(
                        "Глобальный контекст",
                        &format!("{SET}: поле описания доступа {f}"),
                    )
                    .into());
                }
            }
            Some(_) => {
                return Err(refuse(
                    "Глобальный контекст",
                    &format!("{SET}: объект описания доступа {}", d.object),
                )
                .into());
            }
            None => return Err(invalid_description(&d.object).into()),
        }
        out.push(d);
    }
    Ok(Described::Accesses(out))
}

fn set(ex: &mut Execution, args: &mut [Arg], app: &Application) -> CallResult<Value> {
    let event = event_arg(ex, args, SET)?;
    let v = arg_value(ex, args, 1)?;
    let Some(u) = (match &v {
        Value::Object(o) => o.as_any().downcast_ref::<Usage>(),
        _ => None,
    }) else {
        return Err(crate::meta::type_mismatch(2).into());
    };
    let used = u.used.get();
    let description = u.description.borrow().clone();
    let description = described(ex, app, &description)?;
    app.event_usages()
        .put(&event, UsageData { used, description });
    Ok(Value::Undefined)
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let (Some(usage), Some(access)) = (catalog().find_type(USAGE), catalog().find_type(ACCESS))
    else {
        return;
    };
    register_codec(usage, Arc::new(UsageCodec));
    register_codec(access, Arc::new(AccessCodec));
    reg.type_impl(
        usage,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| {
                let used = match args.first() {
                    None | Some(Arg::Omitted) => true,
                    Some(_) => match arg_value(ex, args, 0)? {
                        Value::Bool(b) => b,
                        _ => return Err(refuse(USAGE, "Новый: Использование не Булево").into()),
                    },
                };
                let description = match args.get(1) {
                    None | Some(Arg::Omitted) => Value::Undefined,
                    Some(_) => arg_value(ex, args, 1)?,
                };
                if args.len() > 2 {
                    return Err(refuse(USAGE, "Новый: третий параметр").into());
                }
                Ok(new_usage(usage, used, description))
            })),
        },
    );
    reg.type_impl(
        access,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| {
                let object = match args.first() {
                    None | Some(Arg::Omitted) => String::new(),
                    Some(_) => match arg_value(ex, args, 0)? {
                        Value::String(s) => s.to_string_lossy(),
                        _ => return Err(refuse(ACCESS, "Новый: Объект не строка").into()),
                    },
                };
                if args.len() > 1 {
                    return Err(refuse(ACCESS, "Новый: второй параметр").into());
                }
                new_access(
                    ex,
                    access,
                    &AccessData {
                        object,
                        access: Vec::new(),
                        registration: Vec::new(),
                    },
                )
            })),
        },
    );
    let types = Arc::new(Types { usage, access });
    let (a, t) = (app.clone(), types.clone());
    reg.global_fn(
        GET,
        "GetEventLogEventUse",
        Arc::new(move |ex, args| get(ex, args, &a, &t)),
    );
    let a = app.clone();
    reg.global_fn(
        SET,
        "SetEventLogEventUse",
        Arc::new(move |ex, args| set(ex, args, &a)),
    );
}
