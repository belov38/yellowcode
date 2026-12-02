use std::any::Any;
use std::rc::Rc;

use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, TypeId, Value,
};

use crate::names::type_idx;

pub(crate) struct Opaque {
    name: String,
    document: Option<String>,
}

pub(crate) fn value(type_name: &str) -> Value {
    Value::Object(Rc::new(Opaque {
        name: type_name.to_string(),
        document: None,
    }) as ObjRef)
}

pub(crate) fn formatted_document(type_name: &str, id: String) -> Value {
    Value::Object(Rc::new(Opaque {
        name: type_name.to_string(),
        document: Some(id),
    }) as ObjRef)
}

pub(crate) fn type_name(v: &Value) -> Option<&str> {
    let Value::Object(o) = v else { return None };
    o.as_any().downcast_ref::<Opaque>().map(|d| d.name.as_str())
}

pub(crate) fn document_id(v: &Value) -> Option<&str> {
    let Value::Object(o) = v else { return None };
    o.as_any()
        .downcast_ref::<Opaque>()
        .and_then(|d| d.document.as_deref())
}

fn member(m: MemberId) -> &'static str {
    crate::names::member_ru(type_idx("Структура"), m).unwrap_or("?")
}

impl Opaque {
    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(&format!("РеквизитФормы<{}>", self.name), what)
    }
}

impl HostObject for Opaque {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx("Структура"))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        Err(ex.error(self.refuse(name)))
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(self.refuse(member(m)).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(self.refuse(member(m)).into())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(self.refuse(member(m)).into())
    }
}
