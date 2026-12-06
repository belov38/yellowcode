use std::any::Any;
use std::rc::Rc;

use bsl_prim::{Number, Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};
use onec_client::{Value, ValueList};

use super::stop;
use super::values::{arg_value, from_vm, to_vm};

pub(super) fn list_value(v: &Value, server: TypeId) -> Option<VmValue> {
    let Value::ValueList(l) = v else {
        return None;
    };
    Some(VmValue::Object(Rc::new(ListObject {
        list: Rc::new(l.clone()),
        original: v.clone(),
        server,
    })))
}

pub(super) fn list_of(o: &dyn HostObject) -> Option<Value> {
    o.as_any()
        .downcast_ref::<ListObject>()
        .map(|l| l.original.clone())
}

const WHAT: &str = "СписокЗначений";

const CHANGES: &[&str] = &[
    "добавить",
    "add",
    "вставить",
    "insert",
    "удалить",
    "delete",
    "очистить",
    "clear",
    "сортироватьпозначению",
    "sortbyvalue",
    "сортироватьпопредставлению",
    "sortbypresentation",
    "сдвинуть",
    "move",
    "заполнитьпометки",
    "fillchecks",
    "загрузитьзначения",
    "loadvalues",
];

fn refuse(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(stop(ex, &format!("{WHAT}.{what} (not implemented)"), false))
}

fn number(n: usize) -> VmValue {
    VmValue::Number(Number::from_i64(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn index_of(v: &VmValue) -> Option<usize> {
    match v {
        VmValue::Number(n) => n.to_i64().and_then(|i| usize::try_from(i).ok()),
        _ => None,
    }
}

fn out_of_range(ex: &mut Execution) -> CallError {
    CallError::Exc(ex.error(HostError::text(
        "Индекс находится за границами диапазона",
        "Index out of range",
    )))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListMember {
    Count,
    Get,
    FindByValue,
    FindById,
}

const LIST_MEMBERS: &[(&str, &str, ListMember)] = &[
    ("количество", "count", ListMember::Count),
    ("получить", "get", ListMember::Get),
    ("найтипозначению", "findbyvalue", ListMember::FindByValue),
    ("найтипоидентификатору", "findbyid", ListMember::FindById),
];

struct ListObject {
    list: Rc<ValueList>,
    original: Value,
    server: TypeId,
}

impl ListObject {
    fn item(&self, index: usize) -> VmValue {
        VmValue::Object(Rc::new(ItemObject {
            list: self.list.clone(),
            index,
            server: self.server,
        }))
    }
}

impl HostObject for ListObject {
    fn type_id(&self) -> TypeId {
        self.server
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        let f = fold_name(name).to_string();
        if let Some(i) = LIST_MEMBERS
            .iter()
            .position(|(ru, en, _)| *ru == f.as_str() || *en == f.as_str())
        {
            return Ok(Some(MemberId(u32::try_from(i).unwrap_or(u32::MAX))));
        }
        let why = if CHANGES.contains(&f.as_str()) {
            "a change of a value list on the client"
        } else {
            "a member of a value list on the client"
        };
        Err(stop(
            ex,
            &format!("{WHAT}.{name}: {why} (not implemented)"),
            false,
        ))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (_, _, x) = LIST_MEMBERS.get(usize::try_from(m.0).ok()?)?;
        Some(MemberKind::Method {
            is_function: true,
            min_args: u16::from(*x != ListMember::Count),
            max_args: Some(u16::from(*x != ListMember::Count)),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let Some((_, _, x)) = usize::try_from(m.0).ok().and_then(|i| LIST_MEMBERS.get(i)) else {
            return Err(HostError::text("Нет метода", "No method").into());
        };
        let items = self.list.items();
        let arg = |ex: &mut Execution, args: &[Arg]| -> CallResult<VmValue> {
            match args.first() {
                Some(a) => arg_value(ex, a).map_err(CallError::Exc),
                None => Ok(VmValue::Undefined),
            }
        };
        match x {
            ListMember::Count => Ok(number(items.len())),
            ListMember::Get => {
                let v = arg(ex, args)?;
                match index_of(&v).filter(|i| *i < items.len()) {
                    Some(i) => Ok(self.item(i)),
                    None => Err(out_of_range(ex)),
                }
            }
            ListMember::FindByValue => {
                let v = arg(ex, args)?;
                let wanted =
                    from_vm(ex, &v).map_err(|e| refuse(ex, &format!("НайтиПоЗначению: {e}")))?;
                Ok(items
                    .iter()
                    .position(|i| i.value == wanted)
                    .map_or(VmValue::Undefined, |i| self.item(i)))
            }
            ListMember::FindById => {
                let v = arg(ex, args)?;
                let id = match &v {
                    VmValue::Number(n) => n.to_i64().and_then(|i| u64::try_from(i).ok()),
                    _ => None,
                };
                Ok(id
                    .and_then(|id| items.iter().position(|i| i.id() == id))
                    .map_or(VmValue::Undefined, |i| self.item(i)))
            }
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        match index_of(key).filter(|i| *i < self.list.items().len()) {
            Some(i) => Ok(self.item(i)),
            None => Err(out_of_range(ex)),
        }
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.list.items().len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        Ok(self.item(i))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(WHAT)))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<ListObject>()?;
        Some(Rc::ptr_eq(&o.list, &self.list) || o.original == self.original)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemMember {
    Value,
    Presentation,
    Check,
    GetId,
}

const ITEM_MEMBERS: &[(&str, &str, ItemMember)] = &[
    ("значение", "value", ItemMember::Value),
    ("представление", "presentation", ItemMember::Presentation),
    ("пометка", "check", ItemMember::Check),
    ("получитьидентификатор", "getid", ItemMember::GetId),
];

struct ItemObject {
    list: Rc<ValueList>,
    index: usize,
    server: TypeId,
}

impl ItemObject {
    fn item(&self) -> Option<&onec_client::ListItem> {
        self.list.items().get(self.index)
    }
}

impl HostObject for ItemObject {
    fn type_id(&self) -> TypeId {
        self.server
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        let f = fold_name(name).to_string();
        match ITEM_MEMBERS
            .iter()
            .position(|(ru, en, _)| *ru == f.as_str() || *en == f.as_str())
        {
            Some(i) => Ok(Some(MemberId(u32::try_from(i).unwrap_or(u32::MAX)))),
            None => Err(stop(
                ex,
                &format!(
                    "{WHAT}.Элемент.{name}: a member of an item of a value list on the client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (_, _, x) = ITEM_MEMBERS.get(usize::try_from(m.0).ok()?)?;
        Some(match x {
            ItemMember::GetId => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            },
            _ => MemberKind::Property {
                readable: true,
                writable: true,
            },
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let (Some((_, _, x)), Some(item)) = (
            usize::try_from(m.0).ok().and_then(|i| ITEM_MEMBERS.get(i)),
            self.item(),
        ) else {
            return Err(HostError::text("Нет свойства", "No property").into());
        };
        Ok(match x {
            ItemMember::Value => to_vm(ex, &item.value, self.server),
            ItemMember::Presentation => VmValue::String(Str::from(item.presentation.as_str())),
            ItemMember::Check => VmValue::Bool(item.check),
            ItemMember::GetId => return Err(HostError::text("Нет свойства", "No property").into()),
        })
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: VmValue) -> CallResult<()> {
        let name = usize::try_from(m.0)
            .ok()
            .and_then(|i| ITEM_MEMBERS.get(i))
            .map_or("", |(ru, _, _)| *ru);
        Err(refuse(
            ex,
            &format!("Элемент.{name}: a change of a value list on the client"),
        ))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        match (
            usize::try_from(m.0).ok().and_then(|i| ITEM_MEMBERS.get(i)),
            self.item(),
        ) {
            (Some((_, _, ItemMember::GetId)), Some(item)) => Ok(VmValue::Number(Number::from_i64(
                i64::try_from(item.id()).unwrap_or(i64::MAX),
            ))),
            _ => Err(refuse(ex, "Элемент")),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let Some(item) = self.item() else {
            return Ok(None);
        };
        if !item.presentation.is_empty() {
            return Ok(Some(Str::from(item.presentation.as_str())));
        }
        let v = to_vm(ex, &item.value, self.server);
        ex.present(&v).map(Some).map_err(CallError::Exc)
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<ItemObject>()?;
        Some(Rc::ptr_eq(&o.list, &self.list) && o.index == self.index)
    }
}
