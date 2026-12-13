use crate::bind::msg;
use crate::collections::{not_implemented, type_name};
use bsl_prim::Str;
use bsl_vm::{CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use platform_catalog::{ResultType, catalog};
use std::any::Any;
use std::cell::RefCell;

pub(crate) const TYPE: &str = "НастройкиОбработкиОшибок";

const ADDRESS: &str = "АдресСервисаОбработкиОшибок";
const ADDRESS_ALIAS: MemberId = MemberId(10_000);
const ADDRESS_ALIAS_RU: &str = "адрессервисарегистрацииошибок";
const ADDRESS_ALIAS_EN: &str = "errorregistrationserviceurl";

fn default(types: &[ResultType]) -> Option<Value> {
    let [t] = types else {
        return None;
    };
    match t.name_ru.as_str() {
        "Строка" => Some(Value::String(Str::from(""))),
        "ВариантОтображенияСообщенияОбОшибке" => {
            crate::api::system_enum_value("ErrorMessageDisplayVariant", "Auto")
        }
        "РежимОтправкиИнформацииОбОшибке" => {
            crate::api::system_enum_value("ErrorReportingMode", "Auto")
        }
        _ => None,
    }
}

pub(crate) fn new_settings() -> Option<Value> {
    let ty = catalog().find_type(TYPE)?;
    let info = catalog().types().get(usize::from(ty.0))?;
    let values = info.properties.iter().map(|p| default(&p.types)).collect();
    Some(Value::Object(std::rc::Rc::new(Settings {
        ty,
        values: RefCell::new(values),
    })))
}

pub(crate) fn register(reg: &mut bsl_vm::Registry) {
    let Some(ty) = catalog().find_type(TYPE) else {
        return;
    };
    reg.type_impl(
        ty,
        bsl_vm::TypeImpl {
            ctor: Some(std::sync::Arc::new(move |_, args| {
                if !args.is_empty() {
                    return Err(HostError::not_implemented(TYPE, "Новый: с параметрами").into());
                }
                new_settings().ok_or_else(|| HostError::not_implemented(TYPE, "Новый").into())
            })),
        },
    );
}

struct Settings {
    ty: TypeIdx,
    values: RefCell<Vec<Option<Value>>>,
}

impl Settings {
    fn property(&self, m: MemberId) -> Option<usize> {
        let info = catalog().types().get(usize::from(self.ty.0))?;
        if m == ADDRESS_ALIAS {
            return info.properties.iter().position(|p| p.name_ru == ADDRESS);
        }
        let k = usize::try_from(m.0).ok()?;
        (k < info.properties.len()).then_some(k)
    }
}

impl HostObject for Settings {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let value = self
            .property(m)
            .and_then(|k| self.values.borrow().get(k).cloned().flatten());
        value.ok_or_else(|| self.refused(m).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some(k) = self.property(m) else {
            return Err(self.refused(m).into());
        };
        let mut values = self.values.borrow_mut();
        match values.get_mut(k) {
            Some(Some(old)) if Value::type_id(old) == Value::type_id(&v) => {
                *old = v;
                Ok(())
            }
            Some(Some(old)) if !matches!(old, Value::String(_)) => {
                Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).raw().into())
            }
            _ => Err(self.refused(m).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let name = name.to_lowercase();
        (name == ADDRESS_ALIAS_RU || name == ADDRESS_ALIAS_EN).then_some(ADDRESS_ALIAS)
    }

    fn call(
        &self,
        _ex: &mut Execution,
        m: MemberId,
        _args: &mut [bsl_vm::Arg],
    ) -> CallResult<Value> {
        Err(not_implemented(self.ty, m).into())
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, self.ty)))
    }
}

impl Settings {
    fn refused(&self, m: MemberId) -> HostError {
        if m == ADDRESS_ALIAS {
            return HostError::not_implemented(TYPE, ADDRESS);
        }
        not_implemented(self.ty, m)
    }
}
