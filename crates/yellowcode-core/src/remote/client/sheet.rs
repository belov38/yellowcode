use std::any::Any;
use std::rc::Rc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};

use super::{WeakShared, stop};

const WHAT: &str = "ТабличныйДокумент";

pub(super) fn sheet_value(bridge: &WeakShared, form: usize, attr: usize, ty: TypeId) -> VmValue {
    VmValue::Object(Rc::new(SheetObject {
        bridge: bridge.clone(),
        form,
        attr,
        ty,
    }))
}

pub(super) fn area_value(
    form: usize,
    attr: usize,
    name: String,
    rect: [u32; 4],
    ty: TypeId,
) -> VmValue {
    VmValue::Object(Rc::new(AreaObject {
        form,
        attr,
        name,
        rect,
        ty,
    }))
}

pub(super) fn area_of(v: &VmValue) -> Option<(usize, usize, [u32; 4])> {
    let VmValue::Object(o) = v else {
        return None;
    };
    o.as_any()
        .downcast_ref::<AreaObject>()
        .map(|a| (a.form, a.attr, a.rect))
}

fn not_here(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(stop(
        ex,
        &format!(
            "{what}: a value of the server is not looked into on this client (not implemented)"
        ),
        false,
    ))
}

const AREA: MemberId = MemberId(0);

struct SheetObject {
    bridge: WeakShared,
    form: usize,
    attr: usize,
    ty: TypeId,
}

impl HostObject for SheetObject {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match fold_name(name).as_ref() {
            "область" | "area" => Ok(Some(AREA)),
            _ => Err(stop(
                ex,
                &format!(
                    "{WHAT}.{name}: a value of the server is not looked into on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m == AREA).then_some(MemberKind::Method {
            is_function: true,
            min_args: 0,
            max_args: Some(4),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        if m != AREA {
            return Err(not_here(ex, WHAT));
        }
        let name = match args {
            [a] => match super::values::arg_value(ex, a)? {
                VmValue::String(s) => s.to_string_lossy(),
                _ => return Err(not_here(ex, &format!("{WHAT}.Область by coordinates"))),
            },
            _ => return Err(not_here(ex, &format!("{WHAT}.Область by coordinates"))),
        };
        let Some(b) = self.bridge.upgrade() else {
            return Err(
                HostError::text("Сеанс клиента закрыт", "The client session is closed").into(),
            );
        };
        let found = b.borrow().frm(self.form).sheet_area(self.attr, &name);
        match found {
            Ok((name, rect)) => Ok(area_value(self.form, self.attr, name, rect, self.ty)),
            Err(e) => Err(CallError::Exc(stop(
                ex,
                &format!("{e} (not implemented)"),
                false,
            ))),
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(WHAT)))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<SheetObject>()?;
        Some(o.form == self.form && o.attr == self.attr)
    }
}

const NAME: MemberId = MemberId(0);

struct AreaObject {
    form: usize,
    attr: usize,
    name: String,
    rect: [u32; 4],
    ty: TypeId,
}

impl HostObject for AreaObject {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match fold_name(name).as_ref() {
            "имя" | "name" => Ok(Some(NAME)),
            _ => Err(stop(
                ex,
                &format!(
                    "{WHAT}.Область.{name}: a value of the server is not looked into on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m == NAME).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        if m != NAME {
            return Err(HostError::text("Нет свойства", "No property").into());
        }
        Ok(VmValue::String(Str::from(self.name.as_str())))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(not_here(ex, &format!("{WHAT}.Область.Имя set")))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(not_here(ex, &format!("{WHAT}.Область")))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.name.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<AreaObject>()?;
        Some(o.form == self.form && o.attr == self.attr && o.rect == self.rect)
    }
}
