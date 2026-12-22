use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_prim::{Number, Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};
use onec_client::{ListItem, Value, ValueList};

use super::stop;
use super::values::{arg_value, from_vm, to_vm};
use super::{Shared, WeakShared};

#[derive(Clone)]
pub(super) struct Origin {
    pub(super) bridge: WeakShared,
    pub(super) form: usize,
    pub(super) path: String,
}

pub(super) fn list_value(v: &Value, server: TypeId) -> Option<VmValue> {
    list_value_at(v, server, None)
}

pub(super) fn list_value_at(v: &Value, server: TypeId, origin: Option<Origin>) -> Option<VmValue> {
    let Value::ValueList(l) = v else {
        return None;
    };
    Some(VmValue::Object(Rc::new(ListObject {
        list: Rc::new(RefCell::new(l.clone())),
        server,
        origin,
    })))
}

pub(super) fn list_of(o: &dyn HostObject) -> Option<Value> {
    o.as_any()
        .downcast_ref::<ListObject>()
        .map(|l| Value::ValueList(l.list.borrow().clone()))
}

const WHAT: &str = "СписокЗначений";
const ITEM_TYPE: &str = "ЭлементСпискаЗначений";

fn catalog_type(name: &str) -> TypeId {
    platform_catalog::catalog()
        .find_type(name)
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn catalog_member<X>(
    ty: &str,
    m: MemberId,
    method: bool,
    own: &[(&str, &str, X)],
) -> (String, Option<MemberId>) {
    let c = platform_catalog::catalog();
    let Some(info) = c.find_type(ty).map(|t| c.type_info(t)) else {
        return (String::new(), None);
    };
    let i = usize::try_from(m.0).unwrap_or(usize::MAX);
    let names = if method {
        i.checked_sub(info.properties.len())
            .and_then(|j| info.methods.get(j))
            .map(|x| (x.name_ru.as_str(), x.name_en.as_str()))
    } else {
        info.properties
            .get(i)
            .map(|x| (x.name_ru.as_str(), x.name_en.as_str()))
    };
    let Some((ru, en)) = names else {
        return (String::new(), None);
    };
    let en = en.to_lowercase();
    let at = own
        .iter()
        .position(|(_, e, _)| *e == en)
        .and_then(|p| u32::try_from(p).ok())
        .map(MemberId);
    (ru.to_string(), at)
}

const CHANGES: &[&str] = &[
    "вставить",
    "insert",
    "очистить",
    "clear",
    "сортироватьпозначению",
    "sortbyvalue",
    "сдвинуть",
    "move",
    "загрузитьзначения",
    "loadvalues",
];

fn refuse(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(stop(ex, &format!("{WHAT}.{what} (not implemented)"), false))
}

fn number(n: u64) -> VmValue {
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
    Add,
    Delete,
    SortByPresentation,
    FillChecks,
    LoadValues,
}

const LIST_MEMBERS: &[(&str, &str, ListMember)] = &[
    ("количество", "count", ListMember::Count),
    ("получить", "get", ListMember::Get),
    ("найтипозначению", "findbyvalue", ListMember::FindByValue),
    ("найтипоидентификатору", "findbyid", ListMember::FindById),
    ("добавить", "add", ListMember::Add),
    ("удалить", "delete", ListMember::Delete),
    (
        "сортироватьпопредставлению",
        "sortbypresentation",
        ListMember::SortByPresentation,
    ),
    ("заполнитьпометки", "fillchecks", ListMember::FillChecks),
    ("загрузитьзначения", "loadvalues", ListMember::LoadValues),
];

fn mark_checks(bridge: &Shared, o: &Origin) {
    let mark = format!("{}{}", super::CHECK_MARK, o.path);
    let mut b = bridge.borrow_mut();
    if let Some(p) = b.pending_at(o.form)
        && !p.iter().any(|(n, _)| *n == mark)
    {
        p.push((mark, Value::Undefined));
    }
}

struct ListObject {
    list: Rc<RefCell<ValueList>>,
    server: TypeId,
    origin: Option<Origin>,
}

impl ListObject {
    fn item(&self, id: u64) -> VmValue {
        VmValue::Object(Rc::new(ItemObject {
            list: self.list.clone(),
            id,
            server: self.server,
            origin: self.origin.clone(),
        }))
    }

    fn item_at(&self, index: usize) -> Option<VmValue> {
        let id = self.list.borrow().items().get(index)?.id();
        Some(self.item(id))
    }

    fn changed(&self) -> CallResult<()> {
        let Some(o) = &self.origin else {
            return Ok(());
        };
        let bridge: Shared = o.bridge.upgrade().ok_or_else(|| {
            CallError::from(HostError::text(
                "Сеанс клиента закрыт",
                "The client session is closed",
            ))
        })?;
        super::form::assign(
            &bridge,
            o.form,
            o.path.clone(),
            Value::ValueList(self.list.borrow().clone()),
        );
        Ok(())
    }

    fn fill_checks(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<VmValue> {
        let check = match args.first().map(|a| arg_value(ex, a)).transpose()? {
            Some(VmValue::Bool(b)) => b,
            _ => {
                return Err(refuse(
                    ex,
                    "ЗаполнитьПометки of a value not Булево (not observed)",
                ));
            }
        };
        let Some(o) = self.origin.clone() else {
            return Err(refuse(
                ex,
                "ЗаполнитьПометки of a list not of the form data (not observed)",
            ));
        };
        let items: Vec<ListItem> = self
            .list
            .borrow()
            .items()
            .iter()
            .map(|i| {
                let mut i = i.clone();
                i.check = check;
                i
            })
            .collect();
        let list = match self.rebuilt(items) {
            Ok(l) => l,
            Err(e) => return Err(refuse(ex, &format!("ЗаполнитьПометки: {e}"))),
        };
        *self.list.borrow_mut() = list;
        self.changed()?;
        let bridge: Shared = o.bridge.upgrade().ok_or_else(|| {
            CallError::from(HostError::text(
                "Сеанс клиента закрыт",
                "The client session is closed",
            ))
        })?;
        mark_checks(&bridge, &o);
        Ok(VmValue::Undefined)
    }

    fn rebuilt(&self, items: Vec<ListItem>) -> Result<ValueList, String> {
        let old = self.list.borrow();
        let mut out = ValueList::new(old.value_type.clone());
        for i in items {
            let id = i.id();
            out.push_with_id(i, id).map_err(|e| e.to_string())?;
        }
        out.set_last_id(old.last_id()).map_err(|e| e.to_string())?;
        Ok(out)
    }

    fn load_values(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<VmValue> {
        let v = match args.first() {
            Some(a) => arg_value(ex, a).map_err(CallError::Exc)?,
            None => VmValue::Undefined,
        };
        if bsl_stdlib::is_fixed_array(&v) {
            return Err(refuse(ex, "ЗагрузитьЗначения: a fixed array"));
        }
        let Some(values) = bsl_stdlib::array_items(&v) else {
            return Err(bsl_stdlib::bind::type_mismatch(1).into());
        };
        if !self.list.borrow().value_type.is_empty() {
            return Err(refuse(
                ex,
                "ЗагрузитьЗначения: a list with its own ТипЗначения",
            ));
        }
        if values.is_empty() && self.list.borrow().items().is_empty() {
            return Ok(VmValue::Undefined);
        }
        let mut items = Vec::with_capacity(values.len());
        for value in &values {
            let value =
                from_vm(ex, value).map_err(|e| refuse(ex, &format!("ЗагрузитьЗначения: {e}")))?;
            items.push(ListItem::new(value));
        }
        let mut l = self
            .rebuilt(Vec::new())
            .map_err(|e| refuse(ex, &format!("ЗагрузитьЗначения: {e}")))?;
        for item in items {
            l.push(item)
                .map_err(|e| HostError::text(&e.to_string(), &e.to_string()))?;
        }
        *self.list.borrow_mut() = l;
        self.changed()?;
        Ok(VmValue::Undefined)
    }

    fn add(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<VmValue> {
        let mut given = Vec::with_capacity(4);
        for i in 0..4 {
            given.push(match args.get(i) {
                Some(a) => arg_value(ex, a).map_err(CallError::Exc)?,
                None => VmValue::Undefined,
            });
        }
        let mut given = given.into_iter();
        let mut next = || given.next().unwrap_or(VmValue::Undefined);
        let (value, presentation, check, picture) = (next(), next(), next(), next());
        if !matches!(picture, VmValue::Undefined) {
            return Err(refuse(ex, "Добавить: an item with a picture"));
        }
        let value = from_vm(ex, &value).map_err(|e| refuse(ex, &format!("Добавить: {e}")))?;
        let mut item = ListItem::new(value);
        item.presentation = match presentation {
            VmValue::Undefined => String::new(),
            VmValue::String(s) => s.to_string_lossy(),
            _ => return Err(refuse(ex, "Добавить: a presentation that is no string")),
        };
        item.check = match check {
            VmValue::Undefined => false,
            VmValue::Bool(b) => b,
            _ => return Err(refuse(ex, "Добавить: a check that is no boolean")),
        };
        let id = {
            let mut l = self.list.borrow_mut();
            l.push(item)
                .map_err(|e| HostError::text(&e.to_string(), &e.to_string()))?;
            l.items().last().map(ListItem::id).unwrap_or_default()
        };
        self.changed()?;
        Ok(self.item(id))
    }

    fn delete(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<VmValue> {
        let v = match args.first() {
            Some(a) => arg_value(ex, a).map_err(CallError::Exc)?,
            None => VmValue::Undefined,
        };
        let index = match &v {
            VmValue::Object(o) => match o.as_any().downcast_ref::<ItemObject>() {
                Some(i) if Rc::ptr_eq(&i.list, &self.list) => self
                    .list
                    .borrow()
                    .items()
                    .iter()
                    .position(|x| x.id() == i.id),
                _ => None,
            },
            _ => index_of(&v).filter(|i| *i < self.list.borrow().items().len()),
        };
        let Some(index) = index else {
            return Err(out_of_range(ex));
        };
        let mut items = self.list.borrow().items().to_vec();
        items.remove(index);
        let l = self
            .rebuilt(items)
            .map_err(|e| refuse(ex, &format!("Удалить: {e}")))?;
        *self.list.borrow_mut() = l;
        self.changed()?;
        Ok(VmValue::Undefined)
    }

    fn sort_by_presentation(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<VmValue> {
        let direction = match args.first() {
            Some(a) => arg_value(ex, a).map_err(CallError::Exc)?,
            None => VmValue::Undefined,
        };
        let items = self.list.borrow().items().to_vec();
        let keys = ex.construct_by_name("СписокЗначений", &mut [])?;
        for (n, item) in items.iter().enumerate() {
            let text = if item.presentation.is_empty() {
                let v = to_vm(ex, &item.value, self.server);
                ex.present(&v).map_err(CallError::Exc)?
            } else {
                Str::from(item.presentation.as_str())
            };
            ex.call_method(
                &keys,
                "Добавить",
                &mut [Arg::Val(number(n as u64)), Arg::Val(VmValue::String(text))],
                true,
            )?;
        }
        let mut sort_args = match direction {
            VmValue::Undefined => Vec::new(),
            d => vec![Arg::Val(d)],
        };
        ex.call_method(&keys, "СортироватьПоПредставлению", &mut sort_args, false)?;
        let mut order = Vec::with_capacity(items.len());
        for i in 0..items.len() {
            let item =
                ex.call_method(&keys, "Получить", &mut [Arg::Val(number(i as u64))], true)?;
            let n = ex.get_member(&item, "Значение").map_err(CallError::Exc)?;
            let at = index_of(&n)
                .and_then(|k| items.get(k).cloned())
                .ok_or_else(|| refuse(ex, "СортироватьПоПредставлению: the order of the items"))?;
            order.push(at);
        }
        let l = self
            .rebuilt(order)
            .map_err(|e| refuse(ex, &format!("СортироватьПоПредставлению: {e}")))?;
        *self.list.borrow_mut() = l;
        self.changed()?;
        Ok(VmValue::Undefined)
    }
}

impl HostObject for ListObject {
    fn type_id(&self) -> TypeId {
        catalog_type(WHAT)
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
        let (is_function, min_args, max_args) = match x {
            ListMember::Count => (true, 0, 0),
            ListMember::Get | ListMember::FindByValue | ListMember::FindById => (true, 1, 1),
            ListMember::Add => (true, 0, 4),
            ListMember::Delete => (false, 1, 1),
            ListMember::SortByPresentation => (false, 0, 1),
            ListMember::FillChecks => (false, 1, 1),
            ListMember::LoadValues => (false, 1, 1),
        };
        Some(MemberKind::Method {
            is_function,
            min_args,
            max_args: Some(max_args),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let (name, own) = catalog_member(WHAT, m, true, LIST_MEMBERS);
        let Some((_, _, x)) = own
            .and_then(|m| usize::try_from(m.0).ok())
            .and_then(|i| LIST_MEMBERS.get(i))
        else {
            let why = if CHANGES.contains(&fold_name(&name).as_ref()) {
                "a change of a value list on the client"
            } else {
                "a member of a value list on the client"
            };
            return Err(CallError::Exc(stop(
                ex,
                &format!("{WHAT}.{name}: {why} (not implemented)"),
                false,
            )));
        };
        let arg = |ex: &mut Execution, args: &[Arg]| -> CallResult<VmValue> {
            match args.first() {
                Some(a) => arg_value(ex, a).map_err(CallError::Exc),
                None => Ok(VmValue::Undefined),
            }
        };
        match x {
            ListMember::Count => Ok(number(self.list.borrow().items().len() as u64)),
            ListMember::Get => {
                let v = arg(ex, args)?;
                match index_of(&v).and_then(|i| self.item_at(i)) {
                    Some(item) => Ok(item),
                    None => Err(out_of_range(ex)),
                }
            }
            ListMember::FindByValue => {
                let v = arg(ex, args)?;
                let wanted =
                    from_vm(ex, &v).map_err(|e| refuse(ex, &format!("НайтиПоЗначению: {e}")))?;
                let id = self
                    .list
                    .borrow()
                    .items()
                    .iter()
                    .find(|i| i.value == wanted)
                    .map(ListItem::id);
                Ok(id.map_or(VmValue::Undefined, |id| self.item(id)))
            }
            ListMember::FindById => {
                let v = arg(ex, args)?;
                let id = match &v {
                    VmValue::Number(n) => n.to_i64().and_then(|i| u64::try_from(i).ok()),
                    _ => None,
                };
                let found =
                    id.filter(|id| self.list.borrow().items().iter().any(|i| i.id() == *id));
                Ok(found.map_or(VmValue::Undefined, |id| self.item(id)))
            }
            ListMember::Add => self.add(ex, args),
            ListMember::Delete => self.delete(ex, args),
            ListMember::SortByPresentation => self.sort_by_presentation(ex, args),
            ListMember::FillChecks => self.fill_checks(ex, args),
            ListMember::LoadValues => self.load_values(ex, args),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        match index_of(key).and_then(|i| self.item_at(i)) {
            Some(item) => Ok(item),
            None => Err(out_of_range(ex)),
        }
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.list.borrow().items().len())
    }
    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        self.item_at(i).ok_or_else(|| out_of_range(ex))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(WHAT)))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<ListObject>()?;
        Some(Rc::ptr_eq(&o.list, &self.list) || *o.list.borrow() == *self.list.borrow())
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
    list: Rc<RefCell<ValueList>>,
    id: u64,
    server: TypeId,
    origin: Option<Origin>,
}

impl ItemObject {
    fn item(&self) -> Option<ListItem> {
        self.list
            .borrow()
            .items()
            .iter()
            .find(|i| i.id() == self.id)
            .cloned()
    }
}

impl HostObject for ItemObject {
    fn type_id(&self) -> TypeId {
        catalog_type(ITEM_TYPE)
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
        let (_, own) = catalog_member(ITEM_TYPE, m, false, ITEM_MEMBERS);
        let (Some((_, _, x)), Some(item)) = (
            own.and_then(|m| usize::try_from(m.0).ok())
                .and_then(|i| ITEM_MEMBERS.get(i)),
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
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        let (catalog_name, own) = catalog_member(ITEM_TYPE, m, false, ITEM_MEMBERS);
        let entry = own
            .and_then(|m| usize::try_from(m.0).ok())
            .and_then(|i| ITEM_MEMBERS.get(i));
        let name = catalog_name.as_str();
        let (Some((_, _, ItemMember::Check)), VmValue::Bool(check), Some(o)) =
            (entry, &v, self.origin.as_ref())
        else {
            return Err(refuse(
                ex,
                &format!("Элемент.{name}: a change of a value list on the client"),
            ));
        };
        let rebuilt = {
            let old = self.list.borrow();
            let mut out = ValueList::new(old.value_type.clone());
            let mut built = Ok(());
            for i in old.items() {
                let mut i = i.clone();
                if i.id() == self.id {
                    i.check = *check;
                }
                let id = i.id();
                if let Err(e) = out.push_with_id(i, id) {
                    built = Err(e);
                }
            }
            built
                .and_then(|()| out.set_last_id(old.last_id()))
                .map(|()| out)
        };
        let list = match rebuilt {
            Ok(l) => l,
            Err(e) => return Err(refuse(ex, &format!("Элемент.Пометка: {e}"))),
        };
        *self.list.borrow_mut() = list.clone();
        let bridge: Shared = o.bridge.upgrade().ok_or_else(|| {
            CallError::from(HostError::text(
                "Сеанс клиента закрыт",
                "The client session is closed",
            ))
        })?;
        super::form::assign(&bridge, o.form, o.path.clone(), Value::ValueList(list));
        mark_checks(&bridge, o);
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        let (_, own) = catalog_member(ITEM_TYPE, m, true, ITEM_MEMBERS);
        match (
            own.and_then(|m| usize::try_from(m.0).ok())
                .and_then(|i| ITEM_MEMBERS.get(i)),
            self.item(),
        ) {
            (Some((_, _, ItemMember::GetId)), Some(item)) => Ok(number(item.id())),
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
        Some(Rc::ptr_eq(&o.list, &self.list) && o.id == self.id)
    }
}
