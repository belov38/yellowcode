use crate::collab::member_ru;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeIdx,
    TypeImpl, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "ДоставляемоеУведомление";

struct Notification {
    ty: TypeIdx,
    text: RefCell<Value>,
    data: RefCell<Value>,
    recipients: Value,
}

impl Notification {
    fn refuse(&self, m: MemberId) -> HostError {
        let name = member_ru(self.ty, m).map_or("?", |(_, n)| n);
        HostError::not_implemented(TYPE, name)
    }
}

impl HostObject for Notification {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(TYPE)))
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_ru(self.ty, m) {
            Some((false, "Текст")) => Ok(self.text.borrow().clone()),
            Some((false, "Данные")) => Ok(self.data.borrow().clone()),
            Some((false, "Получатели")) => Ok(self.recipients.clone()),
            _ => Err(self.refuse(m).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let (slot, name) = match member_ru(self.ty, m) {
            Some((false, "Текст")) => (&self.text, "Текст"),
            Some((false, "Данные")) => (&self.data, "Данные"),
            _ => return Err(self.refuse(m).into()),
        };
        if !matches!(v, Value::String(_) | Value::Number(_) | Value::Undefined) {
            return Err(HostError::not_implemented(
                TYPE,
                &format!("{name}: значение не строка и не число"),
            )
            .into());
        }
        let shown = ex.present(&v)?;
        *slot.borrow_mut() = Value::String(shown);
        Ok(())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(self.refuse(m).into())
    }
}

pub(crate) fn register(reg: &mut Registry) {
    let Some(ty) = catalog().find_type(TYPE) else {
        return;
    };
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |_, args: &mut [Arg]| {
                if !args.is_empty() {
                    return Err(HostError::not_implemented(TYPE, "Новый с параметрами").into());
                }
                Ok(Value::Object(Rc::new(Notification {
                    ty,
                    text: RefCell::new(Value::from("")),
                    data: RefCell::new(Value::from("")),
                    recipients: crate::new_array(Vec::new()),
                })))
            })),
        },
    );
}
