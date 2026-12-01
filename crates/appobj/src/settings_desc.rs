use crate::meta::member_name;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    RetainedMemory, TypeId, TypeIdx, TypeImpl, Value, creation_number,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "ОписаниеНастроек";

#[derive(Clone)]
pub(crate) struct Fields {
    pub object_key: Value,
    pub settings_key: Value,
    pub presentation: Str,
    pub user: Str,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            object_key: Value::Undefined,
            settings_key: Value::Undefined,
            presentation: Str::new(),
            user: Str::new(),
        }
    }
}

pub(crate) struct Description {
    ty: TypeIdx,
    fields: RefCell<Fields>,
    props: Value,
    hash: i32,
}

impl Description {
    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(TYPE, member)
    }

    pub(crate) fn fields(&self) -> Fields {
        self.fields.borrow().clone()
    }

    pub(crate) fn set_fields(&self, f: Fields) {
        *self.fields.borrow_mut() = f;
    }
}

pub(crate) fn new_description(f: Fields) -> Option<Value> {
    let ty = catalog().find_type(TYPE)?;
    Some(Value::Object(Rc::new(Description {
        ty,
        fields: RefCell::new(f),
        props: bsl_stdlib::new_structure(Vec::new()),
        hash: creation_number() as i32,
    })))
}

pub(crate) fn as_description(v: &Value) -> Option<&Description> {
    match v {
        Value::Object(o) => o.as_any().downcast_ref::<Description>(),
        _ => None,
    }
}

impl HostObject for Description {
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
        let f = self.fields.borrow();
        visit.value(&f.object_key)?;
        visit.value(&f.settings_key)?;
        visit.value(&Value::String(f.presentation.clone()))?;
        visit.value(&Value::String(f.user.clone()))?;
        visit.value(&self.props)?;
        Ok(true)
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let f = self.fields.borrow();
        match member_name(catalog(), self.ty, m) {
            Some((false, _, "ObjectKey")) => Ok(f.object_key.clone()),
            Some((false, _, "SettingsKey")) => Ok(f.settings_key.clone()),
            Some((false, _, "Presentation")) => Ok(Value::String(f.presentation.clone())),
            Some((false, _, "User")) => Ok(Value::String(f.user.clone())),
            Some((false, _, "AdditionalProperties")) => Ok(self.props.clone()),
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let text = |v: Value, ru: &str| -> CallResult<Str> {
            match v {
                Value::String(s) => Ok(s),
                _ => Err(self.refuse(&format!("{ru}: значение не строка")).into()),
            }
        };
        let name = member_name(catalog(), self.ty, m);
        let mut f = self.fields.borrow_mut();
        match name {
            Some((false, _, "ObjectKey")) => f.object_key = v,
            Some((false, _, "SettingsKey")) => f.settings_key = v,
            Some((false, ru, "Presentation")) => f.presentation = text(v, ru)?,
            Some((false, ru, "User")) => f.user = text(v, ru)?,
            Some((false, ru, "AdditionalProperties")) => {
                return Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
                    .with_arg(ru)
                    .raw()
                    .into());
            }
            Some((_, ru, _)) => return Err(self.refuse(ru).into()),
            None => return Err(self.refuse(&m.0.to_string()).into()),
        }
        Ok(())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }
}

pub(crate) fn register(reg: &mut Registry) {
    let Some(ty) = catalog().find_type(TYPE) else {
        return;
    };
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                new_description(Fields::default())
                    .ok_or_else(|| HostError::not_implemented(TYPE, "Новый").into())
            })),
        },
    );
}
