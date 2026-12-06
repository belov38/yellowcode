use std::any::Any;

use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};

const FILTER: MemberId = MemberId(0);

pub(super) fn is_dynamic_list(raw: &str) -> bool {
    raw.contains("<dl:SettingsComposer")
}

fn fixed_filter_items(raw: &str) -> usize {
    let Some(at) = raw.find("<dcsset:fixedSettings") else {
        return 0;
    };
    let rest = &raw[at..];
    let end = rest.find("</dcsset:fixedSettings>").unwrap_or(rest.len());
    let fixed = &rest[..end];
    let Some(f) = fixed.find("<dcsset:filter") else {
        return 0;
    };
    let filter = &fixed[f..];
    let close = filter.find("</dcsset:filter>").unwrap_or(filter.len());
    filter[..close].matches("<dcsset:item").count()
}

pub(super) fn list_value(ty: TypeId, name: &str, raw: &str) -> VmValue {
    VmValue::Object(std::rc::Rc::new(DynamicList {
        ty,
        name: name.to_string(),
        filter_items: fixed_filter_items(raw),
    }))
}

struct DynamicList {
    ty: TypeId,
    name: String,
    filter_items: usize,
}

impl HostObject for DynamicList {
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
    ) -> Result<Option<MemberId>, Exception> {
        match &*fold_name(name) {
            "отбор" | "filter" => Ok(Some(FILTER)),
            _ => Err(super::stop(
                ex,
                &format!(
                    "{}.{name}: a value of the server is not looked into on this client (not implemented)",
                    self.name
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        if self.filter_items > 0 {
            return Err(super::stop(
                ex,
                &format!(
                    "{}.Отбор with {} items of the fixed filter: not looked into on this client (not observed)",
                    self.name, self.filter_items
                ),
                false,
            )
            .into());
        }
        Ok(VmValue::Object(std::rc::Rc::new(EmptyFilter {
            ty: self.ty,
            path: format!("{}.Отбор", self.name),
            items: false,
        })))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(CallError::Exc(super::stop(
            ex,
            &format!("{}.Отбор: set on this client (not implemented)", self.name),
            false,
        )))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(CallError::Exc(super::stop(
            ex,
            &format!(
                "{}: a method of a dynamic list on this client (not implemented)",
                self.name
            ),
            false,
        )))
    }
}

struct EmptyFilter {
    ty: TypeId,
    path: String,
    items: bool,
}

const ITEMS: MemberId = MemberId(0);
const COUNT: MemberId = MemberId(1);

impl HostObject for EmptyFilter {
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
    ) -> Result<Option<MemberId>, Exception> {
        match (self.items, &*fold_name(name)) {
            (false, "элементы" | "items") => Ok(Some(ITEMS)),
            (true, "количество" | "count") => Ok(Some(COUNT)),
            _ => Err(super::stop(
                ex,
                &format!(
                    "{}.{name}: a value of the server is not looked into on this client (not implemented)",
                    self.path
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        Some(if m == COUNT {
            MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }
        } else {
            MemberKind::Property {
                readable: true,
                writable: false,
            }
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Ok(VmValue::Object(std::rc::Rc::new(EmptyFilter {
            ty: self.ty,
            path: format!("{}.Элементы", self.path),
            items: true,
        })))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(CallError::Exc(super::stop(
            ex,
            &format!("{}: set on this client (not implemented)", self.path),
            false,
        )))
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Ok(VmValue::Number(bsl_prim::Number::from_i64(0)))
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        self.items.then_some(0)
    }
}
