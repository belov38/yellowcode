use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

use bsl_vm::{Arg, CallResult, Execution, HostObject, MemberId, Registry, TypeId, TypeIdx, Value};

const PROPERTY: &str = "ОкноВнешнегоСайта";

struct Site {
    ty: TypeIdx,
}

impl Site {
    fn member(&self, m: MemberId) -> Option<(bool, String)> {
        let info = platform_catalog::catalog()
            .types()
            .get(usize::from(self.ty.0))?;
        let k = usize::try_from(m.0).ok()?;
        match k.checked_sub(info.properties.len()) {
            None => info.properties.get(k).map(|p| (false, p.name_ru.clone())),
            Some(j) => info.methods.get(j).map(|x| (true, x.name_ru.clone())),
        }
    }
}

impl HostObject for Site {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match self.member(m) {
            Some((false, n)) if n == "Доступно" => Ok(Value::Bool(false)),
            other => {
                let n = other.map_or_else(|| "?".to_string(), |(_, n)| n);
                Err(super::stop(
                    ex,
                    &format!("{PROPERTY}.{n}: not implemented on this client"),
                    false,
                )
                .into())
            }
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let n = self.member(m).map_or_else(|| "?".to_string(), |(_, n)| n);
        Err(super::stop(
            ex,
            &format!("{PROPERTY}.{n}: not implemented on this client"),
            false,
        )
        .into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let n = self.member(m).map_or_else(|| "?".to_string(), |(_, n)| n);
        Err(super::stop(
            ex,
            &format!("{PROPERTY}.{n}: not implemented on this client"),
            false,
        )
        .into())
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(other.as_any().is::<Site>())
    }
}

pub(super) fn register(reg: &mut Registry) {
    let c = platform_catalog::catalog();
    let Some(p) = c.find_global_property(PROPERTY) else {
        return;
    };
    let Some(ty) = p.types.first().and_then(|t| c.find_type(&t.name_ru)) else {
        return;
    };
    let en = p.name_en.clone();
    reg.global_prop(
        PROPERTY,
        &en,
        Arc::new(move |_| Ok(Value::Object(Rc::new(Site { ty })))),
    );
}
