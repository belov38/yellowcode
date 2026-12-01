use crate::Application;
use crate::values::refs::as_ref;
use bsl_prim::Str;
use bsl_vm::{
    AppXdtoProp, AppXdtoValue, Arg, CallResult, Execution, HostError, HostObject, MemberId,
    Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "УдалениеОбъекта";
pub(crate) const NS_DATA: &str = "http://v8.1c.ru/data";

fn refusal(member: &str) -> HostError {
    HostError::not_implemented(TYPE, member)
}

pub(crate) fn type_idx() -> Option<TypeIdx> {
    catalog().find_type(TYPE)
}

pub(crate) struct ObjectDeletion {
    ty: TypeIdx,
    r: Value,
}

impl ObjectDeletion {
    fn value(ty: TypeIdx, r: Value) -> Value {
        Value::Object(Rc::new(ObjectDeletion { ty, r }))
    }

    pub(crate) fn old_xml(&self) -> Vec<AppXdtoProp> {
        vec![AppXdtoProp {
            name: "Ref".into(),
            ns: Some(NS_DATA.into()),
            value: AppXdtoValue::Value {
                value: self.r.clone(),
                typed: true,
            },
        }]
    }
}

pub(crate) fn from_old_xml(app: &Application, props: Vec<AppXdtoProp>) -> CallResult<Value> {
    let ty = type_idx().ok_or_else(|| refusal("Новый"))?;
    match props.as_slice() {
        [
            AppXdtoProp {
                name,
                value: AppXdtoValue::Value { value, typed: true },
                ..
            },
        ] if name == "Ref" && is_own_ref(app, value) => {
            Ok(ObjectDeletion::value(ty, value.clone()))
        }
        _ => Err(refusal("ПрочитатьXML: форма, которая не наблюдалась").into()),
    }
}

fn is_own_ref(app: &Application, v: &Value) -> bool {
    let _ = app;
    as_ref(v).is_some()
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let Some(ty) = type_idx() else {
        return;
    };
    let weak = Arc::downgrade(app);
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |ex: &mut Execution, args: &mut [Arg]| {
                let v = crate::meta::arg_value(ex, args, 0)?;
                let own = weak.upgrade().is_some_and(|app| is_own_ref(&app, &v));
                if !own || args.len() != 1 {
                    return Err(refusal("Новый: параметр не ссылка").into());
                }
                Ok(ObjectDeletion::value(ty, v))
            })),
        },
    );
}

impl HostObject for ObjectDeletion {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            TypeId::of_catalog(self.ty),
        )))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match crate::meta::member_name(catalog(), self.ty, m) {
            Some((false, "Ссылка", _)) => Ok(self.r.clone()),
            Some((_, ru, _)) => Err(refusal(ru).into()),
            None => Err(refusal(&m.0.to_string()).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let name = crate::meta::member_name(catalog(), self.ty, m)
            .map_or_else(|| m.0.to_string(), |(_, ru, _)| ru.to_string());
        Err(refusal(&name).into())
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let name = crate::meta::member_name(catalog(), self.ty, m)
            .map_or_else(|| m.0.to_string(), |(_, ru, _)| ru.to_string());
        Err(refusal(&name).into())
    }
}
