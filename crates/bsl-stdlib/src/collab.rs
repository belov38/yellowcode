use crate::bind::{arg_value, type_mismatch};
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
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, name)) = member_ru(self.ty, m) else {
            return Err(HostError::not_implemented(PROPERTY, "?").into());
        };
        match name {
            "ИспользованиеДоступно" | "ИнформационнаяБазаЗарегистрирована" if args.is_empty() => {
                Ok(Value::Bool(false))
            }
            "ПолучитьДанныеРегистрацииИнформационнойБазы" if args.is_empty() => {
                Ok(Value::Undefined)
            }
            "УстановитьДанныеРегистрацииИнформационнойБазы" if args.len() == 1 => {
                match arg_value(ex, args.first())? {
                    Value::Undefined => Ok(Value::Undefined),
                    Value::String(_) => Err(type_mismatch(1).into()),
                    _ => Err(HostError::not_implemented(PROPERTY, name).into()),
                }
            }
            "ПолучитьПользователя" if args.len() == 1 => {
                match arg_value(ex, args.first())? {
                    Value::String(_) | Value::Undefined | Value::Number(_) => {
                        Err(type_mismatch(1).into())
                    }
                    v if is_uuid(&v) || is_catalog_ref(ex, &v) => Err(type_mismatch(1).into()),
                    _ => Err(HostError::not_implemented(PROPERTY, name).into()),
                }
            }
            "ПолучитьИнтеграцию" if args.len() == 1 => {
                match arg_value(ex, args.first())? {
                    Value::Undefined => Err(type_mismatch(1).into()),
                    Value::String(_) | Value::Number(_) => not_registered(ex, name),
                    v if is_uuid(&v) => not_registered(ex, name),
                    _ => Err(HostError::not_implemented(PROPERTY, name).into()),
                }
            }
            "ПолучитьИнтеграции"
            | "СоздатьИнтеграцию"
            | "ИдентификаторТекущегоПользователя"
            | "ПолучитьТипыВнешнихСистем"
                if args.is_empty() =>
            {
                not_registered(ex, name)
            }
            "ПолучитьИдентификаторПользователя" if args.len() == 1 => {
                match arg_value(ex, args.first())? {
                    v if is_uuid(&v) => not_registered(ex, name),
                    _ => Err(HostError::not_implemented(PROPERTY, name).into()),
                }
            }
            _ => Err(HostError::not_implemented(PROPERTY, name).into()),
        }
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Unregistered>().is_some())
    }
}

fn is_catalog_ref(ex: &Execution, v: &Value) -> bool {
    matches!(v, Value::Object(_))
        && ex
            .runtime()
            .types()
            .name(v.type_id(), bsl_vm::Lang::Ru)
            .starts_with("СправочникСсылка.")
}

fn is_uuid(v: &Value) -> bool {
    crate::values::uuid_bytes(v).is_some()
}

fn not_registered(ex: &Execution, name: &str) -> CallResult<Value> {
    if matches!(ex.env().interface_language(), bsl_vm::Lang::En) {
        return Err(HostError::not_implemented(PROPERTY, name).into());
    }
    let e = HostError::text(
        "Система взаимодействия не зарегистрирована",
        "Система взаимодействия не зарегистрирована",
    );
    Err(crate::bind::with_other(e, false).into())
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
