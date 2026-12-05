use crate::meta::member_name;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, RetainedMemory, TypeId,
    Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const PARAMETERS: &str = "ПараметрыЗаписиИсторииДанных";

pub(crate) struct HistoryParams {
    ty: TypeIdx,
    cancel: Cell<bool>,
    comment: RefCell<String>,
    after_write: Cell<bool>,
    update_now: Cell<bool>,
    presentations: Value,
    data: Value,
}

impl HistoryParams {
    pub(crate) fn new(owner: &str) -> Result<Rc<HistoryParams>, HostError> {
        let ty = catalog()
            .find_type(PARAMETERS)
            .ok_or_else(|| HostError::not_implemented(owner, "ЗаписьИсторииДанных"))?;
        Ok(Rc::new(HistoryParams {
            ty,
            cancel: Cell::new(false),
            comment: RefCell::new(String::new()),
            after_write: Cell::new(false),
            update_now: Cell::new(false),
            presentations: bsl_stdlib::new_map(),
            data: bsl_stdlib::new_structure(Vec::new()),
        }))
    }

    pub(crate) fn changed(&self) -> bool {
        self.cancel.get()
            || !self.comment.borrow().is_empty()
            || self.after_write.get()
            || self.update_now.get()
    }

    fn property(&self, m: MemberId) -> Option<&'static str> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, en)) => Some(en),
            _ => None,
        }
    }

    fn name(&self, m: MemberId) -> String {
        member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string())
    }

    fn not_implemented(member: &str) -> HostError {
        HostError::not_implemented(PARAMETERS, member)
    }
}

impl HostObject for HistoryParams {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        visit.value(&self.presentations)?;
        visit.value(&self.data)?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from(PARAMETERS)))
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match self.property(m) {
            Some("Cancel") => Ok(Value::Bool(self.cancel.get())),
            Some("VersionComment") => Ok(Value::from(self.comment.borrow().as_str())),
            Some("ExecuteAfterWriteVersionProcessing") => Ok(Value::Bool(self.after_write.get())),
            Some("UpdateHistoryImmediatelyAfterWrite") => Ok(Value::Bool(self.update_now.get())),
            Some("AdditionalDataFieldsPresentations") => Ok(self.presentations.clone()),
            Some("AdditionalData") => Ok(self.data.clone()),
            _ => Err(Self::not_implemented(&self.name(m)).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match (self.property(m), v) {
            (Some("Cancel"), Value::Bool(b)) => {
                self.cancel.set(b);
                Ok(())
            }
            (Some("VersionComment"), Value::String(s)) => {
                *self.comment.borrow_mut() = s.to_string_lossy();
                Ok(())
            }
            (
                Some(
                    "Cancel"
                    | "VersionComment"
                    | "ExecuteAfterWriteVersionProcessing"
                    | "UpdateHistoryImmediatelyAfterWrite",
                ),
                _,
            ) => Err(Self::not_implemented(&format!("{}: значение", self.name(m))).into()),
            _ => Err(Self::not_implemented(&self.name(m)).into()),
        }
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(Self::not_implemented(&self.name(m)).into())
    }
}
