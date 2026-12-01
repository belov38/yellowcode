use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeIdx, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

const PROPERTY: &str = "СистемаВзаимодействия";

pub fn member_ru(t: TypeIdx, m: MemberId) -> Option<(bool, &'static str)> {
    let info = catalog().types().get(usize::from(t.0))?;
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info.properties.get(k).map(|p| (false, p.name_ru.as_str())),
        Some(j) => info.methods.get(j).map(|x| (true, x.name_ru.as_str())),
    }
}

pub struct Unregistered {
    pub ty: TypeIdx,
}

impl HostObject for Unregistered {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member_ru(self.ty, m).map_or("?", |(_, n)| n);
        Err(HostError::not_implemented(PROPERTY, name).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = member_ru(self.ty, m).map_or("?", |(_, n)| n);
        Err(HostError::not_implemented(PROPERTY, name).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, name)) = member_ru(self.ty, m) else {
            return Err(HostError::not_implemented(PROPERTY, "?").into());
        };
        match name {
            "ИспользованиеДоступно" | "ИнформационнаяБазаЗарегистрирована" if args.is_empty() => {
                Ok(Value::Bool(false))
            }
            _ => Err(HostError::not_implemented(PROPERTY, name).into()),
        }
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Unregistered>().is_some())
    }
}

pub fn register(reg: &mut Registry) {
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
        Arc::new(move |_| Ok(Value::Object(Rc::new(Unregistered { ty })))),
    );
}
