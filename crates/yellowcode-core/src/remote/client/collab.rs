use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

use bsl_stdlib::bind::arg_value;
use bsl_stdlib::collab::{Unregistered, member_ru};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, Value,
};
use platform_catalog::catalog;

const PROPERTY: &str = "СистемаВзаимодействия";

struct ClientCollab {
    inner: Unregistered,
}

impl HostObject for ClientCollab {
    fn type_id(&self) -> TypeId {
        HostObject::type_id(&self.inner)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.inner.get(ex, m)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        self.inner.set(ex, m, v)
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if let Some((
            true,
            name @ ("ПодключитьОбработчикФормированияКоманд"
            | "ПодключитьОбработчикДействияСообщения"),
        )) = member_ru(self.inner.ty, m)
            && args.len() == 1
        {
            let handler = arg_value(ex, args.first())?;
            if super::notify::is_notify(&handler) {
                return Ok(Value::Undefined);
            }
            return Err(HostError::not_implemented(
                PROPERTY,
                &format!("{name} (not a notification description)"),
            )
            .into());
        }
        self.inner.call(ex, m, args)
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<ClientCollab>().is_some())
    }
}

pub(super) fn register(reg: &mut Registry) {
    let Some(ty) = catalog().find_type("МенеджерСистемыВзаимодействия")
    else {
        return;
    };
    let Some(p) = catalog().find_global_property(PROPERTY) else {
        return;
    };
    let en = p.name_en.clone();
    reg.global_prop(
        PROPERTY,
        &en,
        Arc::new(move |_| {
            Ok(Value::Object(Rc::new(ClientCollab {
                inner: Unregistered { ty },
            })))
        }),
    );
}
