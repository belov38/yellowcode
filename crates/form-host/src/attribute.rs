use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, ObjRef, Registry, TypeId, Value,
};
use platform_catalog::TypeIdx;

use crate::args;
use crate::names::{member_ru, refuse, same, type_idx};

struct Kind {
    name: &'static str,
    props: &'static [(&'static str, Default)],
    writable: bool,
}

#[derive(Clone, Copy)]
enum Default {
    Undefined,
    Empty,
    False,
}

const FORM_ATTRIBUTE: Kind = Kind {
    name: "РеквизитФормы",
    props: &[
        ("Имя", Default::Undefined),
        ("ТипЗначения", Default::Undefined),
        ("Путь", Default::Empty),
        ("Заголовок", Default::Empty),
        ("СохраняемыеДанные", Default::False),
    ],
    writable: true,
};

const CHOICE_PARAMETER: Kind = Kind {
    name: "ПараметрВыбора",
    props: &[
        ("Имя", Default::Undefined),
        ("Значение", Default::Undefined),
    ],
    writable: false,
};

pub(crate) struct RecordObject {
    t: TypeIdx,
    writable: bool,
    props: RefCell<Vec<(&'static str, Value)>>,
}

impl RecordObject {
    fn prop(&self, name: &str) -> Value {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    fn text(&self, name: &str) -> String {
        match self.prop(name) {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        }
    }

    pub(crate) fn form_attribute(v: &Value) -> Option<&RecordObject> {
        v.as_object()
            .and_then(|o| o.as_any().downcast_ref::<RecordObject>())
            .filter(|r| r.t == type_idx(FORM_ATTRIBUTE.name))
    }

    pub(crate) fn name(&self) -> String {
        self.text("Имя")
    }

    pub(crate) fn path(&self) -> String {
        self.text("Путь")
    }

    pub(crate) fn title(&self) -> String {
        self.text("Заголовок")
    }

    pub(crate) fn stored(&self) -> bool {
        matches!(self.prop("СохраняемыеДанные"), Value::Bool(true))
    }

    pub(crate) fn types(&self) -> Value {
        self.prop("ТипЗначения")
    }
}

impl HostObject for RecordObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let props = self.props.borrow();
        match member_ru(self.t, m).and_then(|name| props.iter().find(|(n, _)| same(n, name))) {
            Some((_, v)) => Ok(v.clone()),
            None => Err(refuse(self.t, m).into()),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if !self.writable {
            return Err(refuse(self.t, m).into());
        }
        let Some(name) = member_ru(self.t, m) else {
            return Err(refuse(self.t, m).into());
        };
        let mut props = self.props.borrow_mut();
        let Some(slot) = props.iter_mut().find(|(n, _)| same(n, name)) else {
            return Err(refuse(self.t, m).into());
        };
        let old = std::mem::replace(&mut slot.1, v);
        drop(props);
        drop(old);
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(self.t, m).into())
    }
}

fn constructor(kind: &'static Kind) -> bsl_vm::CtorFn {
    Arc::new(move |ex: &mut Execution, args: &mut [Arg]| {
        let mut props = Vec::with_capacity(kind.props.len());
        for (i, (p, default)) in kind.props.iter().enumerate() {
            let v = match (args::value(ex, args, i)?, default) {
                (Value::Undefined, Default::Empty) => Value::from(""),
                (Value::Undefined, Default::False) => Value::Bool(false),
                (v, _) => v,
            };
            props.push((*p, v));
        }
        if !matches!(props[0].1, Value::String(_)) {
            return Err(HostError::text(
                "Неверный тип параметра (1)",
                "Invalid parameter type (1)",
            )
            .into());
        }
        Ok(Value::Object(Rc::new(RecordObject {
            t: type_idx(kind.name),
            writable: kind.writable,
            props: RefCell::new(props),
        }) as ObjRef))
    })
}

pub(crate) fn register(reg: &mut Registry) {
    for kind in [&FORM_ATTRIBUTE, &CHOICE_PARAMETER] {
        reg.type_impl(
            type_idx(kind.name),
            bsl_vm::TypeImpl {
                ctor: Some(constructor(kind)),
            },
        );
    }
}
