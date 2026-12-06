use std::any::Any;
use std::rc::Rc;

use bsl_compiler::AppMethodSig;
use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    ObjRef, TypeId, Value as VmValue,
};

use super::values::from_vm;
use super::{Shared, Types, WeakShared, stop};

struct OwnerForm {
    bridge: WeakShared,
    types: Types,
    exports: Vec<AppMethodSig>,
}

pub(super) fn value(bridge: WeakShared, types: Types, exports: Vec<AppMethodSig>) -> VmValue {
    let o: ObjRef = Rc::new(OwnerForm {
        bridge,
        types,
        exports,
    });
    VmValue::Object(o)
}

fn shared(w: &WeakShared) -> CallResult<Shared> {
    w.upgrade().ok_or_else(|| {
        HostError::text("Сеанс клиента закрыт", "The client session is closed").into()
    })
}

fn refused(ex: &mut Execution, name: &str) -> Exception {
    let t = format!(
        "ВладелецФормы.{name}: of the owner of a form opened by the code of a command only its exported procedures are \
         called on this client"
    );
    stop(ex, &t, false)
}

impl OwnerForm {
    fn export(&self, m: MemberId) -> Option<&AppMethodSig> {
        self.exports.get(m.0 as usize)
    }
}

impl HostObject for OwnerForm {
    fn type_id(&self) -> TypeId {
        self.types.form
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let folded = fold_name(name);
        let i = self
            .exports
            .iter()
            .position(|e| fold_name(&e.name) == folded)?;
        u32::try_from(i).ok().map(MemberId)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        match self.find_member(name) {
            Some(m) => Ok(Some(m)),
            None => Err(refused(ex, name)),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let e = self.export(m)?;
        let required = e.params.iter().filter(|p| !p.has_default).count();
        Some(MemberKind::Method {
            is_function: e.is_function,
            min_args: u16::try_from(required).unwrap_or(u16::MAX),
            max_args: u16::try_from(e.params.len()).ok(),
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = self.export(m).map(|e| e.name.clone()).unwrap_or_default();
        Err(CallError::Exc(refused(ex, &name)))
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: VmValue) -> CallResult<()> {
        let name = self.export(m).map(|e| e.name.clone()).unwrap_or_default();
        Err(CallError::Exc(refused(ex, &name)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let Some(e) = self.export(m) else {
            return Err(CallError::Exc(refused(ex, "?")));
        };
        let name = e.name.clone();
        if e.is_function {
            let t = format!(
                "ВладелецФормы.{name}: the result of an exported function of the owner of a form opened by the code \
                 of a command is not given on this client (only its exported procedures are called)"
            );
            return Err(CallError::Exc(stop(ex, &t, false)));
        }
        let mut values = Vec::with_capacity(args.len());
        for i in 0..args.len() {
            let v = super::ui::arg(ex, args, i)?;
            match from_vm(ex, &v) {
                Ok(v) => values.push(v),
                Err(err) => {
                    let t = format!(
                        "ВладелецФормы.{name}: an argument not carried to the owner: {err}"
                    );
                    return Err(CallError::Exc(stop(ex, &t, false)));
                }
            }
        }
        shared(&self.bridge)?
            .borrow_mut()
            .owner_calls
            .push((name, values));
        Ok(VmValue::Undefined)
    }
}
