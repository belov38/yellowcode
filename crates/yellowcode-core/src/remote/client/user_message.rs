use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Execution, HostObject, MemberId, Registry, TypeId, TypeImpl, UserMessage,
    Value,
};
use platform_catalog::TypeIdx;

use super::values::arg_value;

const TEXTS: [&str; 3] = ["Text", "Field", "DataPath"];
const VALUES: [&str; 2] = ["DataKey", "TargetID"];

fn message_type() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type("СообщениеПользователю")
}

struct Message {
    props: RefCell<Vec<(&'static str, Value)>>,
    data: RefCell<Option<Value>>,
}

impl Message {
    fn value(&self, en: &str) -> Value {
        let set = self
            .props
            .borrow()
            .iter()
            .find(|(n, _)| *n == en)
            .map(|(_, v)| v.clone());
        set.unwrap_or_else(|| {
            if TEXTS.contains(&en) {
                Value::String(Str::from(""))
            } else {
                Value::Undefined
            }
        })
    }
}

fn not_implemented(ex: &mut Execution, member: &str) -> bsl_vm::CallError {
    super::refused(ex, "СообщениеПользователю", member).into()
}

impl HostObject for Message {
    fn type_id(&self) -> TypeId {
        message_type().map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member(m) {
            Some((false, _, en)) => Ok(self.value(en)),
            Some((_, ru, _)) => Err(not_implemented(ex, ru)),
            None => Err(not_implemented(ex, &m.0.to_string())),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some((false, ru, en)) = member(m) else {
            return Err(not_implemented(ex, &m.0.to_string()));
        };
        let Some(en) = TEXTS.iter().chain(VALUES.iter()).find(|n| **n == en) else {
            return Err(not_implemented(ex, ru));
        };
        let v = if TEXTS.contains(en) {
            let s = ex.present(&v)?;
            if *en == "Field" && s.to_string_lossy().contains(' ') {
                Value::String(Str::from(s.to_string_lossy().replace(' ', "").as_str()))
            } else {
                Value::String(s)
            }
        } else {
            v
        };
        let mut props = self.props.borrow_mut();
        props.retain(|(n, _)| n != en);
        props.push((en, v));
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(m) {
            Some((true, _, "Message")) => {
                let text = match self.value("Text") {
                    Value::String(s) => s.to_string_lossy(),
                    _ => String::new(),
                };
                ex.push_message(UserMessage { text, status: None });
                Ok(Value::Undefined)
            }
            Some((true, _, "SetData")) => {
                let v = match args.first() {
                    Some(a) => arg_value(ex, a)?,
                    None => Value::Undefined,
                };
                *self.data.borrow_mut() = Some(v);
                Ok(Value::Undefined)
            }
            Some((_, ru, _)) => Err(not_implemented(ex, ru)),
            None => Err(not_implemented(ex, &m.0.to_string())),
        }
    }
}

fn member(m: MemberId) -> Option<(bool, &'static str, &'static str)> {
    let info = platform_catalog::catalog().type_info(message_type()?);
    let i = m.0 as usize;
    match info.properties.get(i) {
        Some(p) => Some((false, p.name_ru.as_str(), p.name_en.as_str())),
        None => info
            .methods
            .get(i - info.properties.len())
            .map(|x| (true, x.name_ru.as_str(), x.name_en.as_str())),
    }
}

pub(super) fn register(reg: &mut Registry) {
    if let Some(t) = message_type() {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|_, _| {
                    Ok(Value::Object(Rc::new(Message {
                        props: RefCell::new(Vec::new()),
                        data: RefCell::new(None),
                    })))
                })),
            },
        );
    }
}
