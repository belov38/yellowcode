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
    items: std::cell::RefCell<std::collections::BTreeMap<u32, Item>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Group,
    Detail,
    Resource,
}

#[derive(Clone, Debug)]
pub struct FieldValue {
    pub path: String,
    pub title: String,
    pub value: Value,
    pub text: String,
    pub kind: FieldKind,
}

#[derive(Clone, Debug, Default)]
struct Item {
    parents: Vec<u32>,
    group: Vec<String>,
    values: Vec<FieldValue>,
}

#[derive(Clone, Debug)]
pub struct CellDetails {
    pub own: Vec<FieldValue>,
    pub above: Vec<FieldValue>,
    pub restriction: Vec<String>,
    pub grouped: bool,
}

pub fn cell_details(v: &Value, id: u32) -> Option<CellDetails> {
    let d = of(v)?;
    let items = d.items.borrow();
    let item = items.get(&id)?;
    if item.values.is_empty() {
        return None;
    }
    let only_resources = item.values.iter().all(|f| f.kind == FieldKind::Resource);
    let mut above = Vec::new();
    let mut restriction: Vec<String> = Vec::new();
    let mut grouped = false;
    let mut stack: Vec<(u32, bool)> = item
        .parents
        .iter()
        .rev()
        .map(|&p| (p, only_resources))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    while let Some((p, take)) = stack.pop() {
        let Some(it) = items.get(&p) else { continue };
        let take = take && it.group.is_empty();
        if take {
            above.extend(it.values.iter().cloned());
        }
        if !seen.insert(p) {
            continue;
        }
        if !it.group.is_empty() {
            grouped = true;
            for f in &it.group {
                if !restriction
                    .iter()
                    .any(|r| r.to_lowercase() == f.to_lowercase())
                {
                    restriction.push(f.clone());
                }
            }
        }
        stack.extend(it.parents.iter().rev().map(|&q| (q, take)));
    }
    restriction.sort_by_key(|f| f.to_lowercase());
    Some(CellDetails {
        own: item.values.clone(),
        above,
        restriction,
        grouped,
    })
}

pub(crate) fn construct(_: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let ty = catalog_type(DATA).ok_or_else(|| HostError::not_implemented(DATA, "Новый"))?;
    Ok(Value::Object(Rc::new(DetailsData {
        ty,
        ids: Cell::new(0),
        items: Default::default(),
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

    pub(crate) fn group(&self, id: Option<u32>, fields: &[&str], parents: &[Option<u32>]) {
        if let Some(id) = id {
            self.items.borrow_mut().insert(
                id,
                Item {
                    parents: parents.iter().flatten().copied().collect(),
                    group: fields.iter().map(|f| f.to_string()).collect(),
                    values: Vec::new(),
                },
            );
        }
    }

    pub(crate) fn values(&self, id: Option<u32>, values: Vec<FieldValue>, parents: &[Option<u32>]) {
        if let Some(id) = id {
            self.items.borrow_mut().insert(
                id,
                Item {
                    parents: parents.iter().flatten().copied().collect(),
                    group: Vec::new(),
                    values,
                },
            );
        }
    }

    fn refuse(&self, what: &str) -> bsl_vm::CallError {
        HostError::not_implemented(type_name(self.ty), what).into()
    }
}

struct SharedDetails {
    ty: TypeIdx,
    ids: u32,
    items: Vec<SharedItem>,
}

type SharedItem = (u32, Vec<u32>, Vec<String>, Vec<SharedField>);

struct SharedField {
    path: String,
    title: String,
    value: bsl_vm::SharedValue,
    text: String,
    kind: FieldKind,
}

impl bsl_vm::SharedObject for SharedDetails {
    fn to_value(&self, ex: &mut Execution) -> Result<Value, bsl_vm::Exception> {
        let mut items = std::collections::BTreeMap::new();
        for (id, parents, group, values) in &self.items {
            let mut vs = Vec::with_capacity(values.len());
            for f in values {
                vs.push(FieldValue {
                    path: f.path.clone(),
                    title: f.title.clone(),
                    value: f.value.to_value(ex)?,
                    text: f.text.clone(),
                    kind: f.kind,
                });
            }
            items.insert(
                *id,
                Item {
                    parents: parents.clone(),
                    group: group.clone(),
                    values: vs,
                },
            );
        }
        Ok(Value::Object(Rc::new(DetailsData {
            ty: self.ty,
            ids: Cell::new(self.ids),
            items: std::cell::RefCell::new(items),
        })))
    }
}

impl HostObject for DetailsData {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn to_shared(&self) -> Option<bsl_vm::SharedValue> {
        let mut items = Vec::new();
        for (id, it) in self.items.borrow().iter() {
            let mut values = Vec::with_capacity(it.values.len());
            for f in &it.values {
                values.push(SharedField {
                    path: f.path.clone(),
                    title: f.title.clone(),
                    value: bsl_vm::SharedValue::from_value(&f.value)?,
                    text: f.text.clone(),
                    kind: f.kind,
                });
            }
            items.push((*id, it.parents.clone(), it.group.clone(), values));
        }
        Some(bsl_vm::SharedValue::Object(std::sync::Arc::new(
            SharedDetails {
                ty: self.ty,
                ids: self.ids.get(),
                items,
            },
        )))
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
