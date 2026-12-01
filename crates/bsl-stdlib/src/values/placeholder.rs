use crate::collections::not_implemented;
use bsl_prim::Str;
use bsl_vm::HostError;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostObject, MemberId, Registry, RetainedMemory, TypeId,
    TypeIdx, TypeImpl, Value,
};
use platform_catalog::catalog;
use std::cell::RefCell;
use std::{any::Any, rc::Rc, sync::Arc};

pub struct Placeholder {
    t: TypeIdx,
    hash: i32,
    other: RefCell<Option<String>>,
}

const OTHER: MemberId = MemberId(u32::MAX - 1);

impl Placeholder {
    fn refuse(&self, m: MemberId) -> bsl_vm::CallError {
        if m == OTHER {
            let ty = catalog()
                .types()
                .get(usize::from(self.t.0))
                .map_or("", |i| i.name_ru.as_str());
            let name = self.other.borrow().clone().unwrap_or_default();
            return HostError::not_implemented(ty, &name).raw().into();
        }
        not_implemented(self.t, m).raw().into()
    }
}
impl HostObject for Placeholder {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(self.refuse(m))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(self.refuse(m))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(self.refuse(m))
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        *self.other.borrow_mut() = Some(name.to_string());
        Some(OTHER)
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            ex.runtime()
                .types()
                .presentation(TypeId::of_catalog(self.t), ex.lang()),
        )))
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(self.hash)
    }
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    for (i, info) in catalog().types().iter().enumerate() {
        if info.new_no_args != Some(true) {
            continue;
        }
        let Ok(i) = u16::try_from(i) else { break };
        let t = TypeIdx(i);
        reg.fallback_type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(move |_, _| {
                    Ok(Value::Object(Rc::new(Placeholder {
                        t,
                        hash: bsl_vm::creation_number() as i32,
                        other: RefCell::new(None),
                    })))
                })),
            },
        );
    }
}
