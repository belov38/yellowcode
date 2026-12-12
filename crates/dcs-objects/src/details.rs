use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

const DATA: &str = "DataCompositionDetailsData";
const ID: &str = "DataCompositionDetailsID";

fn catalog_type(id: &str) -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(id)
}

fn type_name(t: TypeIdx) -> &'static str {
    platform_catalog::catalog().type_info(t).name_ru.as_str()
}

pub(crate) struct DetailsData {
    ty: TypeIdx,
    ids: Cell<u32>,
}

pub(crate) fn construct(_: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let ty = catalog_type(DATA).ok_or_else(|| HostError::not_implemented(DATA, "Новый"))?;
    Ok(Value::Object(Rc::new(DetailsData {
        ty,
        ids: Cell::new(0),
    })))
}

pub(crate) fn number(v: &Value) -> Option<u32> {
    v.as_object()?
        .as_any()
        .downcast_ref::<DetailsId>()
        .map(|d| d.n)
}

pub(crate) fn of(v: &Value) -> Option<&DetailsData> {
    v.as_object()?.as_any().downcast_ref::<DetailsData>()
}

impl DetailsData {
    pub(crate) fn new_id(&self) -> Value {
        let n = self.ids.get().saturating_add(1);
        self.ids.set(n);
        match catalog_type(ID) {
            Some(ty) => Value::Object(Rc::new(DetailsId { ty, n })),
            None => Value::Undefined,
        }
    }

    pub(crate) fn new_number(&self) -> u32 {
        let n = self.ids.get().saturating_add(1);
        self.ids.set(n);
        n
    }

    fn refuse(&self, what: &str) -> bsl_vm::CallError {
        HostError::not_implemented(type_name(self.ty), what).into()
    }
}

impl HostObject for DetailsData {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(self.refuse("свойство"))
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(self.refuse("свойство"))
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(self.refuse("метод"))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(type_name(self.ty))))
    }
}

pub(crate) struct DetailsId {
    ty: TypeIdx,
    n: u32,
}

impl DetailsId {
    fn refuse(&self, what: &str) -> bsl_vm::CallError {
        HostError::not_implemented(type_name(self.ty), what).into()
    }
}

impl HostObject for DetailsId {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(self.refuse("свойство"))
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(self.refuse("свойство"))
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(self.refuse("метод"))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Err(self.refuse("представление"))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        other
            .as_any()
            .downcast_ref::<DetailsId>()
            .map(|o| o.n == self.n)
    }
}
