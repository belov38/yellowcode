use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use bsl_prim::Str;
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    ObjRef, Registry, TypeId, Value,
};
use platform_catalog::TypeIdx;

use crate::args;
use crate::names::{own, own_index, refuse, same, type_idx};

pub(crate) const STRUCT: &str = "ДанныеФормыСтруктура";
pub(crate) const COLL: &str = "ДанныеФормыКоллекция";
const SET: &str = "ДанныеФормыСтруктураСКоллекцией";
pub(crate) const ROW: &str = "ДанныеФормыЭлементКоллекции";
pub(crate) const TREE: &str = "ДанныеФормыДерево";
pub(crate) const TREE_ROW: &str = "ДанныеФормыЭлементДерева";
pub(crate) const TREE_ITEMS: &str = "ДанныеФормыКоллекцияЭлементовДерева";

#[derive(Default)]
pub(crate) struct Fields(RefCell<Vec<(String, Value)>>);

impl Fields {
    fn find(&self, name: &str) -> Option<usize> {
        let fields = self.0.borrow();
        fields.iter().position(|(n, _)| same(n, name)).or_else(|| {
            let other = other_name(name)?;
            fields.iter().position(|(n, _)| same(n, other))
        })
    }
    fn get(&self, i: usize) -> Option<Value> {
        self.0.borrow().get(i).map(|(_, v)| v.clone())
    }
    fn set(&self, i: usize, v: Value) {
        let old = self
            .0
            .borrow_mut()
            .get_mut(i)
            .map(|f| std::mem::replace(&mut f.1, v));
        drop(old);
    }
    pub(crate) fn put(&self, name: &str, v: Value) {
        match self.find(name) {
            Some(i) => self.set(i, v),
            None => self.0.borrow_mut().push((name.to_string(), v)),
        }
    }
    pub(crate) fn value(&self, name: &str) -> Option<Value> {
        self.find(name).and_then(|i| self.get(i))
    }
    fn take(&self, name: &str) {
        let old = self.find(name).map(|i| self.0.borrow_mut().remove(i));
        drop(old);
    }
    pub(crate) fn snapshot(&self) -> Vec<(String, Value)> {
        self.0.borrow().clone()
    }
    fn names(&self) -> Vec<String> {
        self.0.borrow().iter().map(|(n, _)| n.clone()).collect()
    }
    fn name_at(&self, i: usize) -> Option<String> {
        self.0.borrow().get(i).map(|(n, _)| n.clone())
    }
    fn replace(&self, fields: Vec<(String, Value)>) {
        let old = std::mem::replace(&mut *self.0.borrow_mut(), fields);
        drop(old);
    }
}

pub struct FormStruct {
    t: TypeIdx,
    pub(crate) fields: Fields,
    origin: RefCell<Option<Value>>,
    refusal: RefCell<Option<Exception>>,
    metadata: RefCell<Option<Value>>,
    types: RefCell<Vec<(String, Option<bsl_stdlib::TypeDescription>)>>,
    held: RefCell<HeldRecord>,
    not_taken: RefCell<Vec<String>>,
}

#[derive(Clone, Default)]
enum HeldRecord {
    #[default]
    Shown,
    Key(Vec<(String, Value)>),
}

thread_local! {
    static UO_OPS: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn uo_ops() -> u64 {
    UO_OPS.with(Cell::get)
}

fn count_uo_ops(n: u64) {
    UO_OPS.with(|c| c.set(c.get().wrapping_add(n)));
}

pub(crate) fn count_filled(target: &Value) {
    fn of(c: &FormColl) -> u64 {
        let rows = c.rows.borrow();
        let nested = rows
            .iter()
            .filter_map(|r| r.children.as_ref())
            .filter(|c| c.len() > 0)
            .map(|c| of(c))
            .sum::<u64>();
        1 + rows.len() as u64 + nested
    }
    if let Some(c) = target
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<FormColl>())
    {
        count_uo_ops(of(c));
    }
}

fn exchanges(order: &[usize]) -> u64 {
    let mut seen = vec![false; order.len()];
    let mut cycles = 0;
    for i in 0..order.len() {
        if seen[i] {
            continue;
        }
        cycles += 1;
        let mut k = i;
        while let Some(s) = seen.get_mut(k).filter(|s| !**s) {
            *s = true;
            k = order[k];
        }
    }
    (order.len() - cycles) as u64
}

pub struct FormColl {
    t: Cell<TypeIdx>,
    me: Weak<FormColl>,
    columns: RefCell<Vec<String>>,
    defaults: RefCell<Vec<Value>>,
    types: RefCell<Vec<(String, Value)>>,
    section_types: RefCell<Vec<(String, Value)>>,
    wide_types: RefCell<Vec<(String, Rc<crate::open::WideType>)>>,
    rows: Rc<RefCell<Vec<Rc<FormRow>>>>,
    view: RefCell<Option<Rc<FormColl>>>,
    ids: Rc<Cell<i64>>,
    log: TreeLog,
    tree: bool,
    parent: Option<Weak<FormRow>>,
    section: Cell<bool>,
    nested: RefCell<Vec<(String, Columns)>>,
    changes: Cell<Changes>,
    members: Fields,
    record_set: RefCell<Option<(String, bool)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TreeOp {
    Clear { parent: i64 },
    Add { parent: i64, index: usize, id: i64 },
    Other,
}

type TreeLog = Rc<RefCell<Option<Vec<TreeOp>>>>;

#[derive(Clone, Copy)]
pub(crate) struct Changes {
    pub(crate) full: bool,
    pub(crate) first: i64,
    pub(crate) clears: u64,
}

const UNCHANGED: Changes = Changes {
    full: false,
    first: -1,
    clears: 0,
};

type Columns = Vec<(String, Value)>;

const LINE_NUMBER: MemberId = MemberId(u32::MAX);

const SOURCE_LINE_NUMBER: MemberId = MemberId(u32::MAX - 1);

const LINE: &str = "НомерСтроки";
const SOURCE_LINE: &str = "ИсходныйНомерСтроки";

pub struct FormRow {
    t: TypeIdx,
    id: Cell<i64>,
    fields: Fields,
    owner: Weak<FormColl>,
    children: Option<Rc<FormColl>>,
    source_line: Cell<i64>,
}

pub(crate) fn new_struct(fields: Vec<(String, Value)>, origin: Option<Value>) -> Rc<FormStruct> {
    Rc::new(FormStruct {
        t: type_idx(STRUCT),
        fields: Fields(RefCell::new(fields)),
        origin: RefCell::new(origin),
        refusal: RefCell::new(None),
        metadata: RefCell::new(None),
        types: RefCell::new(Vec::new()),
        held: RefCell::new(HeldRecord::Shown),
        not_taken: Default::default(),
    })
}

pub(crate) fn given_struct(fields: Vec<(String, Value)>, refusal: Exception) -> Rc<FormStruct> {
    let s = new_struct(fields, None);
    *s.refusal.borrow_mut() = Some(refusal);
    s
}

pub(crate) fn new_coll_with(columns: Vec<(String, Value)>, tree: bool) -> Rc<FormColl> {
    let (names, defaults) = columns.into_iter().unzip();
    coll_in(
        names,
        defaults,
        tree,
        Rc::new(Cell::new(0)),
        TreeLog::default(),
        None,
    )
}

impl FormColl {
    pub(crate) fn set_column_types(&self, types: Vec<(String, Value)>) {
        *self.types.borrow_mut() = types;
    }

    pub(crate) fn set_wide_types(&self, types: Vec<(String, Rc<crate::open::WideType>)>) {
        *self.wide_types.borrow_mut() = types;
    }

    pub(crate) fn add_wide_type(&self, name: &str, ty: Rc<crate::open::WideType>) {
        self.wide_types.borrow_mut().push((name.to_string(), ty));
    }

    fn value_types(
        &self,
        ex: &mut Execution,
        columns: &[String],
    ) -> Result<Vec<(String, Value)>, Exception> {
        let mut types = self.types.borrow().clone();
        types.extend(self.section_types.borrow().iter().cloned());
        let wide = self.wide_types.borrow().clone();
        for (name, ty) in wide {
            let wanted = columns.iter().any(|c| same(c, &name));
            if wanted
                && !types.iter().any(|(n, _)| same(n, &name))
                && let Some(t) = crate::open::wide_description(ex, &ty)?
            {
                types.push((name, t));
            }
        }
        Ok(types)
    }

    pub(crate) fn add_column_type(&self, name: &str, ty: Value) {
        let mut types = self.types.borrow_mut();
        types.retain(|(n, _)| !same(n, name));
        types.push((name.to_string(), ty));
    }

    fn column_type(&self, name: &str) -> Option<bsl_stdlib::TypeDescription> {
        let of = |types: &[(String, Value)]| {
            types
                .iter()
                .find(|(n, _)| same(n, name))
                .and_then(|(_, t)| bsl_stdlib::type_description_of(t))
        };
        let own = of(&self.types.borrow()).or_else(|| of(&self.section_types.borrow()));
        own.or_else(|| {
            let row = self.parent.as_ref()?.upgrade()?;
            row.owner.upgrade()?.column_type(name)
        })
    }
}

fn number_type(ex: &mut Execution, digits: i64) -> Result<Value, Exception> {
    let q = ex.construct_by_name(
        "КвалификаторыЧисла",
        &mut [Arg::Val(Value::from(digits)), Arg::Val(Value::from(0i64))],
    )?;
    ex.construct_by_name(
        "ОписаниеТипов",
        &mut [Arg::Val(Value::from("Число")), Arg::Val(q)],
    )
}

fn coll_in(
    columns: Vec<String>,
    defaults: Vec<Value>,
    tree: bool,
    ids: Rc<Cell<i64>>,
    log: TreeLog,
    parent: Option<Weak<FormRow>>,
) -> Rc<FormColl> {
    Rc::new_cyclic(|me| FormColl {
        t: Cell::new(type_idx(match (tree, parent.is_none()) {
            (false, _) => COLL,
            (true, true) => TREE,
            (true, false) => TREE_ITEMS,
        })),
        me: me.clone(),
        columns: RefCell::new(columns),
        defaults: RefCell::new(defaults),
        types: RefCell::new(Vec::new()),
        section_types: RefCell::new(Vec::new()),
        wide_types: RefCell::new(Vec::new()),
        rows: Rc::new(RefCell::new(Vec::new())),
        view: RefCell::new(None),
        ids,
        log,
        tree,
        parent,
        section: Cell::new(false),
        nested: RefCell::new(Vec::new()),
        changes: Cell::new(UNCHANGED),
        members: Fields(RefCell::new(Vec::new())),
        record_set: RefCell::new(None),
    })
}

pub(crate) fn new_set(
    columns: Vec<(String, Value)>,
    members: Vec<(String, Value)>,
) -> Rc<FormColl> {
    let c = new_coll_with(columns, false);
    c.members.replace(members);
    c.t.set(type_idx(SET));
    c
}

impl FormColl {
    pub(crate) fn mark_record_set(&self, name: String, subordinate: bool) {
        self.section.set(subordinate);
        *self.record_set.borrow_mut() = Some((name, subordinate));
    }
    pub(crate) fn record_set(&self) -> Option<String> {
        self.record_set.borrow().as_ref().map(|(n, _)| n.clone())
    }
    fn has_source_line(&self) -> bool {
        self.section.get() || self.record_set.borrow().is_some()
    }
    pub(crate) fn member(&self, name: &str) -> Option<Value> {
        self.members.value(name)
    }
    pub(crate) fn members(&self) -> Vec<(String, Value)> {
        self.members.snapshot()
    }
    pub(crate) fn shared(&self) -> Option<Rc<FormColl>> {
        self.me.upgrade()
    }
    pub(crate) fn take(&self, other: &FormColl) {
        self.clear();
        copy_rows(self, other.rows());
        self.members.replace(other.members.snapshot());
        self.changes.set(Changes {
            clears: self.changes.get().clears,
            ..other.changes.get()
        });
    }
}

impl FormStruct {
    pub(crate) fn type_fields(&self, names: &[&str], ty: &bsl_stdlib::TypeDescription) {
        let mut types = self.types.borrow_mut();
        types.extend(names.iter().map(|n| (n.to_string(), Some(ty.clone()))));
    }
    pub(crate) fn field(&self, name: &str) -> Option<Value> {
        self.fields.value(name)
    }
}

impl FormRow {
    pub(crate) fn set_source_line(&self, n: i64) {
        self.source_line.set(n);
    }
    pub(crate) fn values(&self) -> Vec<(String, Value)> {
        self.fields.snapshot()
    }
    fn has_source_line(&self) -> bool {
        self.owner.upgrade().is_some_and(|c| c.has_source_line())
    }
}

fn own_default(default: &Value) -> Value {
    match bsl_stdlib::value_list_items(default) {
        Some(items) if items.is_empty() => bsl_stdlib::new_value_list(items),
        _ => default.clone(),
    }
}

impl FormColl {
    pub(crate) fn add_column(&self, name: &str, default: Value) {
        if self.columns.borrow().iter().any(|c| same(c, name)) {
            return;
        }
        self.columns.borrow_mut().push(name.to_string());
        self.defaults.borrow_mut().push(default.clone());
        for r in self.rows.borrow().iter() {
            r.put(name, own_default(&default));
            if let Some(c) = &r.children {
                c.add_column(name, default.clone());
            }
        }
    }

    pub(crate) fn column_values(&self, name: &str) -> Vec<Value> {
        (self.rows.borrow().iter())
            .map(|r| r.fields.value(name).unwrap_or_default())
            .collect()
    }

    pub(crate) fn set_column(&self, name: &str, values: Vec<Value>) {
        for (r, v) in self.rows.borrow().iter().zip(values) {
            r.put(name, v);
        }
    }

    pub(crate) fn remove_column(&self, name: &str) {
        let at = self.columns.borrow().iter().position(|c| same(c, name));
        let Some(i) = at else {
            return;
        };
        self.columns.borrow_mut().remove(i);
        let old = {
            let mut defaults = self.defaults.borrow_mut();
            (i < defaults.len()).then(|| defaults.remove(i))
        };
        drop(old);
        self.types.borrow_mut().retain(|(n, _)| !same(n, name));
        for r in self.rows.borrow().iter() {
            r.fields.take(name);
        }
    }

    pub(crate) fn set_nested(&self, name: &str, columns: Vec<(String, Value)>) {
        let mut nested = self.nested.borrow_mut();
        nested.retain(|(n, _)| !same(n, name));
        nested.push((name.to_string(), columns));
    }

    fn nested_coll(&self, name: &str) -> Option<Rc<FormColl>> {
        self.nested
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, cols)| new_coll_with(cols.clone(), false))
    }

    pub(crate) fn has_column(&self, name: &str) -> bool {
        self.columns.borrow().iter().any(|c| same(c, name))
    }

    pub(crate) fn add(&self, at: Option<usize>) -> Rc<FormRow> {
        let id = self.ids.get();
        self.ids.set(id + 1);
        let fields = self
            .columns
            .borrow()
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let v = match self.nested_coll(c) {
                    Some(n) => Value::Object(n),
                    None => (self.defaults.borrow().get(k)).map_or(Value::Undefined, own_default),
                };
                (c.clone(), v)
            })
            .collect();
        let columns = self.columns.borrow().clone();
        let tree = self.tree;
        let ids = self.ids.clone();
        let log = self.log.clone();
        let row = Rc::new_cyclic(|me: &Weak<FormRow>| FormRow {
            t: type_idx(if tree { TREE_ROW } else { ROW }),
            id: Cell::new(id),
            fields: Fields(RefCell::new(fields)),
            owner: self.me.clone(),
            source_line: Cell::new(0),
            children: tree.then(|| {
                coll_in(
                    columns,
                    self.defaults.borrow().clone(),
                    true,
                    ids,
                    log,
                    Some(me.clone()),
                )
            }),
        });
        let mut rows = self.rows.borrow_mut();
        let at = at.unwrap_or(rows.len()).min(rows.len());
        let end = at == rows.len();
        rows.insert(at, row.clone());
        drop(rows);
        self.log(TreeOp::Add {
            parent: self.parent_id(),
            index: at,
            id,
        });
        let mut now = self.changes.get();
        if !end {
            now.full = true;
        } else if !now.full && now.first == -1 {
            now.first = i64::try_from(at).unwrap_or(-1);
        }
        self.changes.set(now);
        row
    }
    fn parent_id(&self) -> i64 {
        let row = self.parent.as_ref().and_then(Weak::upgrade);
        row.map_or(-1, |r| r.id.get())
    }
    fn log(&self, op: TreeOp) {
        if self.tree
            && let Some(log) = self.log.borrow_mut().as_mut()
        {
            log.push(op);
        }
    }
    pub(crate) fn track(&self) {
        *self.log.borrow_mut() = Some(Vec::new());
    }
    pub(crate) fn tree_ops(&self) -> Option<Vec<TreeOp>> {
        self.log.borrow().clone()
    }
    pub(crate) fn changes(&self) -> Changes {
        self.changes.get()
    }
    pub(crate) fn set_changes(&self, full: bool, first: i64) {
        self.changes.set(Changes {
            full,
            first,
            ..self.changes.get()
        });
    }
    fn changed_whole(&self) {
        self.changes.set(Changes {
            full: true,
            ..self.changes.get()
        });
    }
    pub(crate) fn len(&self) -> usize {
        self.rows.borrow().len()
    }
    pub(crate) fn add_with_id(&self, at: usize, id: i64) -> Rc<FormRow> {
        let next = self.ids.get();
        self.ids.set(id);
        let row = self.add(Some(at));
        self.ids.set(next.max(id + 1));
        row
    }
    pub(crate) fn remove_at(&self, i: usize) -> bool {
        let mut rows = self.rows.borrow_mut();
        if i >= rows.len() {
            return false;
        }
        let old = rows.remove(i);
        drop(rows);
        drop(old);
        self.log(TreeOp::Other);
        self.changed_whole();
        true
    }
    pub(crate) fn move_row(&self, i: usize, delta: i64) -> bool {
        let mut rows = self.rows.borrow_mut();
        let to = i64::try_from(i)
            .ok()
            .and_then(|i| i.checked_add(delta))
            .and_then(|to| usize::try_from(to).ok())
            .filter(|to| *to < rows.len());
        let Some(to) = to.filter(|_| i < rows.len()) else {
            return false;
        };
        let r = rows.remove(i);
        rows.insert(to, r);
        self.log(TreeOp::Other);
        if delta != 0 {
            self.changed_whole();
        }
        true
    }
    pub(crate) fn swap_rows(&self, i: usize, j: usize) -> bool {
        let mut rows = self.rows.borrow_mut();
        if i >= rows.len() || j >= rows.len() {
            return false;
        }
        rows.swap(i, j);
        self.log(TreeOp::Other);
        self.changed_whole();
        true
    }
    pub(crate) fn find_id(&self, id: i64) -> Option<(usize, Rc<FormRow>)> {
        self.rows
            .borrow()
            .iter()
            .enumerate()
            .find(|(_, r)| r.id.get() == id)
            .map(|(i, r)| (i, r.clone()))
    }
    pub(crate) fn is_tree(&self) -> bool {
        self.tree
    }
    fn items_view(&self) -> Rc<FormColl> {
        if let Some(v) = self.view.borrow().as_ref() {
            return v.clone();
        }
        let v = Rc::new_cyclic(|me| FormColl {
            t: Cell::new(type_idx(TREE_ITEMS)),
            me: me.clone(),
            columns: RefCell::new(self.columns.borrow().clone()),
            defaults: RefCell::new(self.defaults.borrow().clone()),
            types: RefCell::new(self.types.borrow().clone()),
            section_types: RefCell::new(self.section_types.borrow().clone()),
            wide_types: RefCell::new(self.wide_types.borrow().clone()),
            rows: self.rows.clone(),
            view: RefCell::new(None),
            ids: self.ids.clone(),
            log: self.log.clone(),
            tree: true,
            parent: None,
            section: Cell::new(false),
            nested: RefCell::new(self.nested.borrow().clone()),
            changes: Cell::new(UNCHANGED),
            members: Fields(RefCell::new(Vec::new())),
            record_set: RefCell::new(None),
        });
        *self.view.borrow_mut() = Some(v.clone());
        v
    }
    pub(crate) fn mark_section(&self) {
        self.section.set(true);
    }
    pub(crate) fn is_section(&self) -> bool {
        self.section.get()
    }
    pub(crate) fn rows(&self) -> Vec<Rc<FormRow>> {
        self.rows.borrow().clone()
    }
    pub(crate) fn reassign(&self, ids: &[i64], next: i64) {
        for (r, id) in self.rows.borrow().iter().zip(ids) {
            r.id.set(*id);
        }
        self.ids.set(next);
    }
    pub(crate) fn last_id(&self) -> i64 {
        self.ids.get() - 1
    }
    pub(crate) fn row(&self, i: usize) -> Option<Rc<FormRow>> {
        self.rows.borrow().get(i).cloned()
    }
    pub(crate) fn clear(&self) {
        let old = std::mem::take(&mut *self.rows.borrow_mut());
        drop(old);
        self.log(TreeOp::Clear {
            parent: self.parent_id(),
        });
        let now = self.changes.get();
        self.changes.set(Changes {
            full: true,
            clears: now.clears + 1,
            ..now
        });
    }
    fn index_of(&self, r: &FormRow) -> Option<usize> {
        self.rows
            .borrow()
            .iter()
            .position(|x| std::ptr::eq(Rc::as_ptr(x), r))
    }
    pub(crate) fn by_id(&self, id: i64) -> Option<Rc<FormRow>> {
        for r in self.rows.borrow().iter() {
            if r.id.get() == id {
                return Some(r.clone());
            }
            if let Some(found) = r.children.as_ref().and_then(|c| c.by_id(id)) {
                return Some(found);
            }
        }
        None
    }
}

impl FormRow {
    pub(crate) fn put(&self, name: &str, v: Value) {
        self.fields.put(name, v);
    }
    pub(crate) fn id(&self) -> i64 {
        self.id.get()
    }
    pub(crate) fn value(&self, name: &str) -> Option<Value> {
        self.fields.value(name)
    }
    pub(crate) fn children(&self) -> Option<Rc<FormColl>> {
        self.children.clone()
    }
    pub(crate) fn source_line(&self) -> i64 {
        self.source_line.get()
    }
}

fn row_arg(ex: &mut Execution, c: &FormColl, args: &[Arg]) -> Result<Option<usize>, Exception> {
    Ok(match args::value(ex, args, 0)? {
        Value::Number(n) => n
            .to_i64()
            .and_then(|i| usize::try_from(i).ok())
            .filter(|&i| i < c.len()),
        Value::Object(o) => o
            .as_any()
            .downcast_ref::<FormRow>()
            .and_then(|r| c.index_of(r)),
        _ => None,
    })
}

fn index_error() -> CallError {
    HostError::text(
        "Индекс находится за границами диапазона",
        "Index is out of range",
    )
    .into()
}

fn fields_member(f: &Fields, name: &str) -> Option<MemberId> {
    f.find(name).and_then(own)
}

fn fields_get(f: &Fields, t: TypeIdx, m: MemberId) -> CallResult<Value> {
    match own_index(m).and_then(|i| f.get(i)) {
        Some(v) => Ok(v),
        None => match crate::names::member_ru(t, m)
            .and_then(|n| f.find(n))
            .and_then(|i| f.get(i))
        {
            Some(v) => Ok(v),
            None => Err(refuse(t, m).into()),
        },
    }
}

fn fields_set(f: &Fields, t: TypeIdx, m: MemberId, v: Value) -> CallResult<()> {
    match own_index(m) {
        Some(i) if f.get(i).is_some() => {
            f.set(i, v);
            Ok(())
        }
        _ => Err(refuse(t, m).into()),
    }
}

const FIELD: MemberKind = MemberKind::Property {
    readable: true,
    writable: true,
};

fn property(ex: &mut Execution, fields: &Fields, args: &mut [Arg]) -> CallResult<Value> {
    let name = args::text(ex, args, 0)?;
    let found = fields.value(name.trim());
    let has = found.is_some();
    if let Some(Arg::Place(p)) = args.get(1) {
        p.set(ex, found.unwrap_or_default())?;
    }
    Ok(Value::Bool(has))
}

impl FormStruct {
    fn typed(&self, ex: &mut Execution, name: &str, v: Value) -> Result<Value, Exception> {
        if self
            .fields
            .value(name)
            .is_some_and(|now| is_form_data(&now))
        {
            return Ok(v);
        }
        let known = self
            .types
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, t)| t.clone());
        let td = match known {
            Some(t) => t,
            None => {
                let t = self.field_type(ex, name)?;
                self.types.borrow_mut().push((name.to_string(), t.clone()));
                t
            }
        };
        match td {
            Some(td) => Ok(crate::assign::to_field_type(ex, &td, v)?),
            None => Ok(v),
        }
    }

    fn field_type(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<bsl_stdlib::TypeDescription>, Exception> {
        let given = self.metadata.borrow().clone();
        let origin = self.origin.borrow().clone();
        let md = match (given, origin) {
            (Some(md), _) => Some(md),
            (None, Some(v)) => object_metadata(ex, &v)?,
            (None, None) => None,
        };
        let Some(md) = md else {
            return Ok(None);
        };
        let ty = match attribute_type(ex, &md, name)? {
            Some(t) => Some(t),
            None => {
                let all = ex.global_property("Метаданные")?;
                member_named(ex, &all, "ОбщиеРеквизиты", name)?
            }
        };
        Ok(ty
            .as_ref()
            .and_then(bsl_stdlib::type_description_of)
            .filter(|td| {
                !td.types()
                    .contains(&crate::names::type_id("ХранилищеЗначения"))
            }))
    }
}

fn given<T>(r: Result<T, Exception>) -> Result<Option<T>, Exception> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e @ Exception::Fatal(_)) => Err(e),
        Err(_) => Ok(None),
    }
}

fn object_metadata(ex: &mut Execution, v: &Value) -> Result<Option<Value>, Exception> {
    let register = applied_name(ex, v)
        .as_deref()
        .and_then(|n| n.strip_prefix("РегистрСведенийМенеджерЗаписи."))
        .map(str::to_string);
    let Some(register) = register else {
        return given(ex.call_method(v, "Метаданные", &mut [], true));
    };
    let md = ex.global_property("Метаданные")?;
    let Some(all) = given(ex.get_member(&md, "РегистрыСведений"))? else {
        return Ok(None);
    };
    given(ex.get_member(&all, &register))
}

fn attribute_type(ex: &mut Execution, md: &Value, name: &str) -> Result<Option<Value>, Exception> {
    for coll in [
        "Реквизиты",
        "Измерения",
        "Ресурсы",
        "СтандартныеРеквизиты",
        "ПризнакиУчета",
        "РеквизитыАдресации",
    ] {
        if let Some(t) = member_named(ex, md, coll, name)? {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

fn member_named(
    ex: &mut Execution,
    md: &Value,
    coll: &str,
    name: &str,
) -> Result<Option<Value>, Exception> {
    let Some(Value::Object(all)) = given(ex.get_member(md, coll))? else {
        return Ok(None);
    };
    for a in given(rows_of(ex, &all))?.unwrap_or_default() {
        if let Some(Value::String(n)) = given(ex.get_member(&a, "Имя"))?
            && same(&n.to_string_lossy(), name)
        {
            return given(ex.get_member(&a, "Тип"));
        }
    }
    Ok(None)
}

impl HostObject for FormStruct {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn property_names(&self, _ex: &mut Execution, _retained: u64) -> CallResult<Option<Vec<Str>>> {
        Ok(Some(
            self.fields
                .names()
                .iter()
                .map(|n| Str::from(n.as_str()))
                .collect(),
        ))
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        fields_member(&self.fields, name)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        own_index(m).map(|_| FIELD)
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        fields_get(&self.fields, self.t, m)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if let Some(now) = own_index(m).and_then(|i| self.fields.get(i)) {
            keeps_form_data(ex, &now)?;
        }
        let name = own_index(m).and_then(|i| self.fields.name_at(i));
        let v = match name {
            Some(n) => self.typed(ex, &n, v)?,
            None => v,
        };
        fields_set(&self.fields, self.t, m, v)
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match crate::names::member_ru(self.t, m).unwrap_or("") {
            "Свойство" => property(ex, &self.fields, args),
            _ => Err(refuse(self.t, m).into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let name = key_name(ex, key)?;
        self.fields.value(&name).ok_or_else(|| {
            HostError::key("bsl:IDS_RTE_PROP_NOTFOUND")
                .with_arg(&name)
                .into()
        })
    }
    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let name = key_name(ex, key)?;
        match self.fields.find(&name) {
            Some(i) => {
                if let Some(now) = self.fields.get(i) {
                    keeps_form_data(ex, &now)?;
                }
                let v = self.typed(ex, &name, v)?;
                self.fields.set(i, v);
                Ok(())
            }
            None => Err(HostError::key("bsl:IDS_RTE_PROP_NOTFOUND")
                .with_arg(&name)
                .into()),
        }
    }
}

pub(crate) fn keeps_form_data(ex: &Execution, now: &Value) -> CallResult<()> {
    let Some(o) = now.as_object() else {
        return Ok(());
    };
    if o.as_any().is::<FormStruct>()
        || o.as_any().is::<FormColl>()
        || applied_name(ex, now).is_some_and(|n| n.contains("НаборЗаписей."))
    {
        return Err(HostError::text(
            "Нельзя изменять поле, содержащее объект данных формы",
            "Cannot modify the field that contains the form data object",
        )
        .into());
    }
    if crate::items::is_dynamic_list(now) {
        return Err(HostError::text(
            "Нельзя устанавливать значение реквизиту формы типа ДинамическийСписок",
            "Cannot set the value of the form attribute of the DynamicList type",
        )
        .into());
    }
    Ok(())
}

fn key_name(_ex: &mut Execution, key: &Value) -> CallResult<String> {
    match key {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Err(HostError::key("bsl:IDS_RTE_PROP_NOTFOUND")
            .with_arg("")
            .into()),
    }
}

impl FormColl {
    fn columns_of(&self, list: &Value) -> CallResult<Vec<String>> {
        let plain = |c: &String| !self.nested.borrow().iter().any(|(n, _)| same(n, c));
        let text = match list {
            Value::Undefined => String::new(),
            Value::String(s) => s.to_string_lossy(),
            _ => return Err(bsl_stdlib::bind::type_mismatch(2).into()),
        };
        if text.is_empty() {
            return Ok(self.unloaded().into_iter().filter(plain).collect());
        }
        let mut out = Vec::new();
        for name in appobj::row_filter::listed_names(&text) {
            let c = self.column_of(name)?;
            if !plain(&c) {
                continue;
            }
            out.push(c);
        }
        Ok(out)
    }

    fn sort(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<()> {
        let table = self.unload(ex, &[])?;
        let cols = ex.get_member(&table, "Колонки")?;
        let names = self.columns.borrow().clone();
        let mut at = String::from("ПозицияСтроки");
        while names.iter().any(|n| same(n, &at)) {
            at.push('_');
        }
        ex.call_method(
            &cols,
            "Добавить",
            &mut [Arg::Val(Value::from(at.as_str()))],
            false,
        )?;
        let count = self.len();
        for i in 0..count {
            let line = ex.call_method(
                &table,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )?;
            ex.set_member(&line, &at, Value::from(i as i64))?;
        }
        ex.call_method(&table, "Сортировать", args, false)?;
        let old = self.rows.borrow().clone();
        let mut order = Vec::with_capacity(count);
        let mut from = Vec::with_capacity(count);
        for k in 0..count {
            let line = ex.call_method(
                &table,
                "Получить",
                &mut [Arg::Val(Value::from(k as i64))],
                true,
            )?;
            let i = match ex.get_member(&line, &at)? {
                Value::Number(n) => n.trunc_to_i64_saturating().max(0) as usize,
                _ => k,
            };
            order.push(old.get(i).cloned().ok_or_else(index_error)?);
            from.push(i);
        }
        *self.rows.borrow_mut() = order;
        let n = exchanges(&from);
        if n > 0 {
            self.changed_whole();
        }
        count_uo_ops(n);
        Ok(())
    }

    fn shift(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let mut number = |n: usize| -> CallResult<i64> {
            let v = bsl_stdlib::bind::arg_number_or_mismatch(ex, args.get(n), n + 1)?;
            Ok(v.trunc_to_i64_saturating())
        };
        let (at, offset) = (number(0)?, number(1)?);
        let from = usize::try_from(at)
            .ok()
            .filter(|i| *i < self.len())
            .ok_or_else(|| crate::form::bad_param(1))?;
        if offset == 0 {
            return Ok(());
        }
        if !self.move_row(from, offset) {
            return Err(crate::form::bad_param(2).into());
        }
        count_uo_ops(1);
        Ok(())
    }

    fn find_rows(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let filter = args::value(ex, args, 0)?;
        let found = self.matching(ex, &filter)?;
        let out = ex.construct_by_name("Массив", &mut [])?;
        for at in found {
            let row = self.row(at).ok_or_else(index_error)?;
            ex.call_method(
                &out,
                "Добавить",
                &mut [Arg::Val(Value::Object(row as ObjRef))],
                false,
            )?;
        }
        Ok(out)
    }

    fn matching(&self, ex: &mut Execution, filter: &Value) -> CallResult<Vec<usize>> {
        let fields = appobj::row_filter::filter_fields(filter)
            .ok_or_else(|| bsl_stdlib::bind::type_mismatch(1))?;
        let mut wanted = Vec::with_capacity(fields.len());
        for (name, value) in fields {
            wanted.push((self.column_of(&name)?, value));
        }
        let mut out = Vec::new();
        let rows = self.rows.borrow().clone();
        'rows: for (at, row) in rows.iter().enumerate() {
            ex.charge(1)?;
            for (c, value) in &wanted {
                let cell = self.cell(row, at, c);
                if !appobj::row_filter::holds(ex, &cell, value)? {
                    continue 'rows;
                }
            }
            out.push(at);
        }
        Ok(out)
    }

    fn unloaded(&self) -> Vec<String> {
        let own = self.columns.borrow();
        if !self.section.get() {
            let source = self.has_source_line().then(|| SOURCE_LINE.to_string());
            return own.iter().cloned().chain(source).collect();
        }
        std::iter::once(LINE)
            .chain(
                own.iter()
                    .map(String::as_str)
                    .filter(|c| !same(c, LINE) && !same(c, SOURCE_LINE)),
            )
            .chain(std::iter::once(SOURCE_LINE))
            .map(str::to_string)
            .collect()
    }

    pub(crate) fn section_attributes(
        &self,
        ex: &mut Execution,
        own: &[(String, String)],
        added: &[(String, String)],
    ) -> CallResult<Vec<(String, String, Option<Value>)>> {
        let mut types = self.types.borrow().clone();
        types.extend(self.section_types.borrow().iter().cloned());
        let mut out = vec![(LINE.to_string(), "N".to_string(), Some(number_type(ex, 9)?))];
        let mut totals = Vec::new();
        for c in self.unloaded() {
            if c == LINE || c == SOURCE_LINE {
                continue;
            }
            let titled = |of: &[(String, String)]| {
                of.iter().find(|(n, _)| same(n, &c)).map(|(_, t)| t.clone())
            };
            let title = titled(own);
            let ty = types
                .iter()
                .find(|(n, _)| same(n, &c))
                .map(|(_, t)| t.clone());
            let number = ty
                .as_ref()
                .and_then(bsl_stdlib::type_description_of)
                .is_some_and(|t| t.types() == [TypeId::NUMBER]);
            if number && let Some(t) = &title {
                totals.push((format!("Итог{c}"), format!("{t} (итог)"), ty.clone()));
            }
            let title = title.or_else(|| titled(added)).unwrap_or_default();
            out.push((c, title, ty));
        }
        let count = number_type(ex, 10)?;
        out.push((
            "КоличествоСтрок".to_string(),
            "Количество строк".to_string(),
            Some(count),
        ));
        out.extend(totals);
        Ok(out)
    }

    fn column_of(&self, name: &str) -> CallResult<String> {
        let mut all = self.unloaded().into_iter();
        let other = other_name(name).or(same(name, "SourceLineNumber").then_some(SOURCE_LINE));
        all.find(|c| same(c, name) || other.is_some_and(|o| same(c, o)))
            .ok_or_else(|| HostError::text("Неизвестная колонка", "Unknown column").into())
    }

    fn cell(&self, row: &FormRow, at: usize, name: &str) -> Value {
        if self.section.get() && name == LINE {
            return Value::from(i64::try_from(at).map_or(0, |i| i + 1));
        }
        if self.has_source_line() && name == SOURCE_LINE {
            return Value::from(row.source_line.get());
        }
        row.value(name).unwrap_or_default()
    }

    fn unload(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let which = args::value(ex, args, 0)?;
        let picked = self.rows_given(ex, &which)?;
        let list = args::value(ex, args, 1)?;
        let columns = self.columns_of(&list)?;
        let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let cols = ex.get_member(&table, "Колонки")?;
        let types = self.value_types(ex, &columns)?;
        for (k, c) in columns.iter().enumerate() {
            let mut args = vec![Arg::Val(Value::from(c.as_str()))];
            if let Some((_, t)) = types.iter().find(|(n, _)| same(n, c)) {
                args.push(Arg::Val(t.clone()));
            } else if self.has_source_line() && (c == LINE || c == SOURCE_LINE) {
                let number = ex.call_global("Тип", &mut [Arg::Val(Value::from("Число"))])?;
                let list = ex.construct_by_name("Массив", &mut [])?;
                ex.call_method(&list, "Добавить", &mut [Arg::Val(number)], false)?;
                args.push(Arg::Val(
                    ex.construct_by_name("ОписаниеТипов", &mut [Arg::Val(list)])?,
                ));
            } else {
                args.push(Arg::Omitted);
            }
            args.push(Arg::Val(Value::from("")));
            args.push(Arg::Val(Value::from(20i64)));
            if columns[..k].contains(c) {
                bsl_stdlib::add_repeated_column(ex, &cols, &mut args)?;
            } else {
                ex.call_method(&cols, "Добавить", &mut args, false)?;
            }
        }
        for at in picked {
            let row = ex.call_method(&table, "Добавить", &mut [], true)?;
            let Some((at, r)) = at.and_then(|at| Some((at, self.row(at)?))) else {
                continue;
            };
            for (k, c) in columns.iter().enumerate() {
                let v = self.cell(&r, at, c);
                if columns[..k].contains(c) {
                    ex.index_set(&row, &Value::from(k as i64), v)?;
                } else {
                    ex.set_member(&row, c, v)?;
                }
            }
        }
        Ok(table)
    }

    fn total(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let name = match args::value(ex, args, 0)? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        let column = self.column_of(&name)?;
        let mut sum = Value::from(0i64);
        if self.section.get() && (column == LINE || column == SOURCE_LINE) {
            return Ok(sum);
        }
        let ty = self
            .types
            .borrow()
            .iter()
            .chain(self.section_types.borrow().iter())
            .find(|(n, _)| same(n, &column))
            .and_then(|(_, t)| bsl_stdlib::type_description_of(t))
            .ok_or_else(|| HostError::not_implemented(COLL, "Итог (колонка без типа)"))?;
        if ty.types() != [TypeId::NUMBER] {
            return Ok(sum);
        }
        let rows = self.rows.borrow().clone();
        for (at, row) in rows.iter().enumerate() {
            ex.charge(1)?;
            let cell = self.cell(row, at, &column);
            if matches!(cell, Value::Number(_)) {
                sum = bsl_vm::ops::binary(ex, bsl_vm::ops::BinOp::Add, &sum, &cell)?;
            }
        }
        Ok(sum)
    }

    fn rows_given(&self, ex: &mut Execution, which: &Value) -> CallResult<Vec<Option<usize>>> {
        let mismatch = || CallError::from(bsl_stdlib::bind::type_mismatch(1));
        match which {
            Value::Undefined => Ok((0..self.len()).map(Some).collect()),
            v if v.as_object().map(|o| HostObject::type_id(&**o))
                == Some(TypeId::of_catalog(type_idx("Массив"))) =>
            {
                let n = match ex.call_method(v, "Количество", &mut [], true)? {
                    Value::Number(n) => n.trunc_to_i64_saturating().max(0) as usize,
                    _ => 0,
                };
                let places: std::collections::HashMap<i64, usize> = self
                    .rows
                    .borrow()
                    .iter()
                    .enumerate()
                    .map(|(at, r)| (r.id.get(), at))
                    .collect();
                let mut out = Vec::with_capacity(n);
                for i in 0..n {
                    let item = ex.call_method(
                        v,
                        "Получить",
                        &mut [Arg::Val(Value::from(i as i64))],
                        true,
                    )?;
                    let id = item
                        .as_object()
                        .and_then(|o| o.as_any().downcast_ref::<FormRow>())
                        .filter(|r| r.t == type_idx(ROW))
                        .map(|r| r.id.get())
                        .ok_or_else(mismatch)?;
                    out.push(places.get(&id).copied());
                }
                Ok(out)
            }
            v => Ok(self.matching(ex, v)?.into_iter().map(Some).collect()),
        }
    }

    fn load(&self, ex: &mut Execution, table: &Value) -> Result<(), Exception> {
        let cols = ex.get_member(table, "Колонки")?;
        let mut taken: Vec<(String, Option<i64>)> = Vec::new();
        for c in self.columns.borrow().iter() {
            let found = ex.call_method(
                &cols,
                "Найти",
                &mut [Arg::Val(Value::from(c.as_str()))],
                true,
            )?;
            if !matches!(found, Value::Undefined) {
                taken.push((c.clone(), None));
            } else if let Some(i) = unfound_column(ex, &cols, c)? {
                taken.push((c.clone(), Some(i)));
            }
        }
        let n = match ex.call_method(table, "Количество", &mut [], true)? {
            Value::Number(n) => n.trunc_to_i64_saturating().max(0) as usize,
            _ => 0,
        };
        self.clear();
        for i in 0..n {
            let src = ex.call_method(
                table,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )?;
            let row = self.add(None);
            for (c, by_number) in &taken {
                let v = match by_number {
                    None => ex.get_member(&src, c)?,
                    Some(i) => {
                        ex.call_method(&src, "Получить", &mut [Arg::Val(Value::from(*i))], true)?
                    }
                };
                if let Some(Value::Object(o)) = row.fields.value(c)
                    && let Some(nested) = o.as_any().downcast_ref::<FormColl>()
                    && self.nested_coll(c).is_some()
                {
                    if !matches!(v, Value::Undefined | Value::Null) {
                        nested.load(ex, &v)?;
                    }
                    continue;
                }
                let v = row.typed(ex, c, v)?;
                row.put(c, v);
            }
        }
        Ok(())
    }
}

fn unfound_column(ex: &mut Execution, cols: &Value, name: &str) -> Result<Option<i64>, Exception> {
    let n = match ex.call_method(cols, "Количество", &mut [], true)? {
        Value::Number(n) => n.trunc_to_i64_saturating(),
        _ => 0,
    };
    let folded = bsl_prim::fold_name(name);
    for i in 0..n {
        let col = ex.call_method(cols, "Получить", &mut [Arg::Val(Value::from(i))], true)?;
        if let Value::String(own) = ex.get_member(&col, "Имя")?
            && bsl_prim::fold_name(&own.to_string_lossy()) == folded
        {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

impl HostObject for FormColl {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.get())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        fields_member(&self.members, name)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        own_index(m).map(|_| MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(v) = own_index(m).and_then(|i| self.members.get(i)) {
            return Ok(v);
        }
        Err(refuse(self.t.get(), m).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(self.t.get(), m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let name = crate::names::member_ru(self.t.get(), m).unwrap_or("");
        if matches!(name, "Добавить" | "Вставить" | "Очистить" | "Удалить")
        {
            count_uo_ops(1);
        }
        match name {
            "Свойство" => property(ex, &self.members, args),
            "Количество" => Ok(Value::from(self.len() as i64)),
            "Добавить" => Ok(Value::Object(self.add(None))),
            "Вставить" => {
                let at = match args::value(ex, args, 0)? {
                    Value::Number(n) => n.trunc_to_i64_saturating().max(0) as usize,
                    _ => 0,
                };
                Ok(Value::Object(self.add(Some(at))))
            }
            "Очистить" => {
                self.clear();
                Ok(Value::Undefined)
            }
            "Удалить" => {
                let i = row_arg(ex, self, args)?.ok_or_else(index_error)?;
                self.remove_at(i);
                Ok(Value::Undefined)
            }
            "Получить" => {
                let i = row_arg(ex, self, args)?.ok_or_else(index_error)?;
                Ok(self
                    .row(i)
                    .map(|r| Value::Object(r as ObjRef))
                    .unwrap_or_default())
            }
            "Индекс" => Ok(Value::from(
                row_arg(ex, self, args)?.map_or(-1, |i| i as i64),
            )),
            "НайтиПоИдентификатору" => {
                let id = match args::value(ex, args, 0)? {
                    Value::Number(n) => n.trunc_to_i64_saturating(),
                    _ => -1,
                };
                Ok(self
                    .by_id(id)
                    .map(|r| Value::Object(r as ObjRef))
                    .unwrap_or_default())
            }
            "ПолучитьЭлементы" if self.t.get() == type_idx(TREE) => {
                Ok(Value::Object(self.items_view()))
            }
            "ПолучитьЭлементы" if self.tree => {
                Ok(Value::Object(self.me.upgrade().ok_or_else(index_error)?))
            }
            "Выгрузить" => self.unload(ex, args),
            "Итог" if !self.tree && self.t.get() != type_idx(TREE) => self.total(ex, args),
            "НайтиСтроки" if !self.tree && self.t.get() != type_idx(TREE) => {
                self.find_rows(ex, args)
            }
            "Сортировать" if !self.tree && self.t.get() != type_idx(TREE) => {
                self.sort(ex, args)?;
                Ok(Value::Undefined)
            }
            "Сдвинуть" if self.t.get() != type_idx(TREE) => {
                self.shift(ex, args)?;
                Ok(Value::Undefined)
            }
            "Загрузить" => {
                let table = args::value(ex, args, 0)?;
                self.load(ex, &table)?;
                count_uo_ops(1 + self.len() as u64);
                Ok(Value::Undefined)
            }
            "ПолучитьРодителя" => Ok(self
                .parent
                .as_ref()
                .and_then(Weak::upgrade)
                .map(|r| Value::Object(r as ObjRef))
                .unwrap_or_default()),
            _ => Err(refuse(self.t.get(), m).into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        if matches!(key, Value::String(_)) && !self.members.0.borrow().is_empty() {
            let name = key_name(ex, key)?;
            return self.members.value(&name).ok_or_else(|| {
                HostError::key("bsl:IDS_RTE_PROP_NOTFOUND")
                    .with_arg(&name)
                    .into()
            });
        }
        let past = || match self.record_set.borrow().is_some() {
            true => HostError::key("bsl:IDS_RTE_INDEX_OFFBOUND").into(),
            false => index_error(),
        };
        let i = row_arg(ex, self, &[Arg::Val(key.clone())])?.ok_or_else(past)?;
        Ok(self
            .row(i)
            .map(|r| Value::Object(r as ObjRef))
            .unwrap_or_default())
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.row(i)
            .map(|r| Value::Object(r as ObjRef))
            .ok_or_else(index_error)
    }
}

impl FormRow {
    fn typed(&self, ex: &mut Execution, name: &str, v: Value) -> Result<Value, Exception> {
        match self.owner.upgrade().and_then(|c| c.column_type(name)) {
            Some(td) => Ok(crate::assign::to_field_type(ex, &td, v)?),
            None => Ok(v),
        }
    }

    fn line_number(&self) -> Option<i64> {
        let owner = self.owner.upgrade()?;
        if !owner.section.get() {
            return None;
        }
        let at = owner
            .rows
            .borrow()
            .iter()
            .position(|r| std::ptr::eq(Rc::as_ptr(r), self))?;
        i64::try_from(at).ok().map(|i| i + 1)
    }
}

impl HostObject for FormRow {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn property_names(&self, _ex: &mut Execution, _retained: u64) -> CallResult<Option<Vec<Str>>> {
        Ok(Some(
            self.fields
                .names()
                .iter()
                .map(|n| Str::from(n.as_str()))
                .collect(),
        ))
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        if self.line_number().is_some() && same(name, "НомерСтроки") {
            return Some(LINE_NUMBER);
        }
        if self.has_source_line() && (same(name, SOURCE_LINE) || same(name, "SourceLineNumber")) {
            return Some(SOURCE_LINE_NUMBER);
        }
        fields_member(&self.fields, name)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m == LINE_NUMBER || m == SOURCE_LINE_NUMBER {
            return Some(MemberKind::Property {
                readable: true,
                writable: false,
            });
        }
        own_index(m).map(|_| FIELD)
    }
    fn writes_read_only(&self, m: MemberId) -> bool {
        !self.has_source_line()
            && crate::names::member_ru(self.t, m) == Some(SOURCE_LINE)
            && self.fields.value(SOURCE_LINE).is_some()
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m == LINE_NUMBER
            && let Some(n) = self.line_number()
        {
            return Ok(Value::from(n));
        }
        if m == SOURCE_LINE_NUMBER
            || (self.has_source_line() && crate::names::member_ru(self.t, m) == Some(SOURCE_LINE))
        {
            return Ok(Value::from(self.source_line()));
        }
        fields_get(&self.fields, self.t, m)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let m = match crate::names::member_ru(self.t, m) {
            Some(n) if own_index(m).is_none() => fields_member(&self.fields, n).unwrap_or(m),
            _ => m,
        };
        let name = own_index(m).and_then(|i| self.fields.name_at(i));
        let v = match name {
            Some(n) => self.typed(ex, &n, v)?,
            None => v,
        };
        fields_set(&self.fields, self.t, m, v)?;
        if let Some(c) = self.owner.upgrade() {
            let first = c.changes.get().first;
            let at = c.index_of(self).and_then(|i| i64::try_from(i).ok());
            if first == -1 || at.is_some_and(|i| i < first) {
                c.changed_whole();
            }
        }
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match crate::names::member_ru(self.t, m).unwrap_or("") {
            "ПолучитьИдентификатор" => Ok(Value::from(self.id.get())),
            "Свойство" => {
                if self.line_number().is_some()
                    && same(args::text(ex, args, 0)?.trim(), "НомерСтроки")
                {
                    return Err(
                        HostError::not_implemented(ROW, "Свойство (\"НомерСтроки\")").into(),
                    );
                }
                property(ex, &self.fields, args)
            }
            "ПолучитьЭлементы" => match &self.children {
                Some(c) => Ok(Value::Object(c.clone())),
                None => Err(refuse(self.t, m).into()),
            },
            "ПолучитьРодителя" => Ok(self
                .owner
                .upgrade()
                .and_then(|c| c.parent.as_ref().and_then(Weak::upgrade))
                .map(|r| Value::Object(r as ObjRef))
                .unwrap_or_default()),
            _ => Err(refuse(self.t, m).into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let name = key_name(ex, key)?;
        if same(&name, "НомерСтроки")
            && let Some(n) = self.line_number()
        {
            return Ok(Value::from(n));
        }
        if same(&name, SOURCE_LINE) && self.line_number().is_some() {
            return Ok(Value::from(self.source_line()));
        }
        self.fields.value(&name).ok_or_else(|| {
            HostError::key("bsl:IDS_RTE_PROP_NOTFOUND")
                .with_arg(&name)
                .into()
        })
    }
    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let name = key_name(ex, key)?;
        if same(&name, "НомерСтроки") && self.line_number().is_some() {
            return Err(HostError::not_implemented(ROW, "[\"НомерСтроки\"] (запись)").into());
        }
        match self.fields.find(&name) {
            Some(i) => {
                let v = self.typed(ex, &name, v)?;
                self.fields.set(i, v);
                Ok(())
            }
            None => Err(HostError::key("bsl:IDS_RTE_PROP_NOTFOUND")
                .with_arg(&name)
                .into()),
        }
    }
}

pub(crate) fn applied_name(ex: &Execution, v: &Value) -> Option<String> {
    if let Value::Object(o) = v
        && let Some(ext) = o
            .as_any()
            .downcast_ref::<crate::extmd_obj::ExternalReportObject>()
    {
        return Some(ext.applied_name_ru());
    }
    let t = v.type_id();
    ex.runtime().types().app_type(t).map(|i| i.name_ru.clone())
}

pub(crate) type KeyField = (String, String, Value, Option<String>);

pub(crate) fn record_key_fields(
    ex: &mut Execution,
    v: &Value,
) -> Option<Result<Vec<KeyField>, Exception>> {
    let register = applied_name(ex, v)?
        .strip_prefix("РегистрСведенийКлючЗаписи.")?
        .to_string();
    Some((|| {
        let mut out = Vec::new();
        if let Ok(p) = ex.get_member(v, "Период") {
            out.push(("Period".to_string(), "Период".to_string(), p, None));
        }
        let md = ex.global_property("Метаданные")?;
        let coll = ex.get_member(&md, "РегистрыСведений")?;
        let reg = ex.get_member(&coll, &register)?;
        if let Value::Object(rows) = ex.get_member(&reg, "Измерения")? {
            for r in rows_of(ex, &rows)? {
                if let Value::String(n) = ex.get_member(&r, "Имя")? {
                    let n = n.to_string_lossy();
                    let value = ex.get_member(v, &n)?;
                    let ty = ex.get_member(&r, "Тип")?;
                    let types = ex.call_method(&ty, "Типы", &mut [], true)?;
                    let count = ex.call_method(&types, "Количество", &mut [], true)?;
                    let xsi = if matches!(&count, Value::Number(c) if c.to_string() != "1") {
                        xml_type_of(ex, &value)?
                    } else {
                        None
                    };
                    out.push((n.clone(), n, value, xsi));
                }
            }
        }
        Ok(out)
    })())
}

fn xml_type_of(ex: &mut Execution, v: &Value) -> Result<Option<String>, Exception> {
    let t = ex.call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])?;
    if matches!(t, Value::Undefined) {
        return Ok(None);
    }
    let name = ex.get_member(&t, "ИмяТипа")?;
    let uri = ex.get_member(&t, "URIПространстваИмен")?;
    let (Value::String(name), Value::String(uri)) = (name, uri) else {
        return Ok(None);
    };
    let prefix = match uri.to_string_lossy().as_str() {
        "http://v8.1c.ru/8.1/data/enterprise/current-config" | "" => "cfg",
        "http://www.w3.org/2001/XMLSchema" => "xs",
        "http://v8.1c.ru/8.1/data/core" => "v8",
        _ => return Ok(None),
    };
    Ok(Some(format!("{prefix}:{}", name.to_string_lossy())))
}

pub(crate) fn record_manager_names(
    ex: &mut Execution,
    v: &Value,
    register: &str,
) -> Result<Vec<String>, Exception> {
    let mut out = Vec::new();
    if ex.get_member(v, "Период").is_ok() {
        out.push("Период".to_string());
    }
    let md = ex.global_property("Метаданные")?;
    let coll = ex.get_member(&md, "РегистрыСведений")?;
    let reg = ex.get_member(&coll, register)?;
    for part in ["Измерения", "Ресурсы", "Реквизиты"] {
        if let Value::Object(rows) = ex.get_member(&reg, part)? {
            for r in rows_of(ex, &rows)? {
                if let Value::String(n) = ex.get_member(&r, "Имя")? {
                    out.push(n.to_string_lossy());
                }
            }
        }
    }
    Ok(out)
}

fn is_section(ex: &Execution, v: &Value) -> bool {
    applied_name(ex, v).is_some_and(|n| {
        n.contains("ТабличнаяЧасть") && !n.contains("Строка")
            || n.starts_with("ПланСчетовВидыСубконто.")
    })
}

pub(crate) fn is_value_tree(v: &Value) -> bool {
    matches!(v, Value::Object(o) if crate::names::type_id("ДеревоЗначений") == HostObject::type_id(&**o))
}

pub(crate) fn is_struct(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.as_any().is::<FormStruct>())
}

pub(crate) fn is_value_table(v: &Value) -> bool {
    matches!(v, Value::Object(o) if crate::names::type_id("ТаблицаЗначений") == HostObject::type_id(&**o))
}

pub(crate) fn property_names(ex: &mut Execution, o: &ObjRef) -> Result<Vec<String>, Exception> {
    match o.property_names(ex, 0) {
        Ok(Some(n)) => Ok(n.iter().map(|s| s.to_string_lossy()).collect()),
        Ok(None) => Ok(Vec::new()),
        Err(e) => Err(ex.call_error(e)),
    }
}

pub(crate) fn rows_of(ex: &mut Execution, o: &ObjRef) -> Result<Vec<Value>, Exception> {
    let n = o.iter_len(ex).unwrap_or(0);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        out.push(o.iter_get(ex, i).map_err(|e| ex.call_error(e))?);
    }
    Ok(out)
}

pub(crate) fn table_columns(
    ex: &mut Execution,
    t: &Value,
) -> Result<Vec<(String, Value)>, Exception> {
    let cols = ex.get_member(t, "Колонки")?;
    let Value::Object(o) = &cols else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for c in rows_of(ex, o)? {
        if let Value::String(s) = ex.get_member(&c, "Имя")? {
            let d = ex
                .get_member(&c, "ТипЗначения")
                .and_then(|t| type_default(ex, &t))
                .unwrap_or_default();
            out.push((s.to_string_lossy(), d));
        }
    }
    Ok(out)
}

pub(crate) fn table_types(
    ex: &mut Execution,
    t: &Value,
) -> Result<Vec<(String, Value)>, Exception> {
    let cols = ex.get_member(t, "Колонки")?;
    let Value::Object(o) = &cols else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for c in rows_of(ex, o)? {
        if let Value::String(s) = ex.get_member(&c, "Имя")? {
            out.push((s.to_string_lossy(), ex.get_member(&c, "ТипЗначения")?));
        }
    }
    Ok(out)
}

pub(crate) fn type_default(ex: &mut Execution, t: &Value) -> Result<Value, Exception> {
    ex.call_method(
        t,
        "ПривестиЗначение",
        &mut [Arg::Val(Value::Undefined)],
        true,
    )
}

fn names(columns: &[(String, Value)]) -> Vec<String> {
    columns.iter().map(|(n, _)| n.clone()).collect()
}

pub fn to_form(ex: &mut Execution, v: &Value) -> Result<Value, Exception> {
    to_form_read(ex, v, None)
}

pub(crate) fn to_form_of_record(
    ex: &mut Execution,
    v: &Value,
    source: &Value,
) -> Result<Value, Exception> {
    to_form_read(ex, v, Some(source))
}

fn to_form_read(ex: &mut Execution, v: &Value, source: Option<&Value>) -> Result<Value, Exception> {
    let Value::Object(o) = v else {
        return Ok(v.clone());
    };
    if is_value_tree(v) {
        let columns = table_columns(ex, v)?;
        let c = new_coll_with(columns.clone(), true);
        let rows = ex.get_member(v, "Строки")?;
        fill_tree(ex, &c, &rows, &names(&columns))?;
        return Ok(Value::Object(c));
    }
    if is_value_table(v) {
        let columns = table_columns(ex, v)?;
        let c = new_coll_with(columns.clone(), false);
        fill_coll(ex, &c, o, &names(&columns))?;
        c.changes.set(UNCHANGED);
        return Ok(Value::Object(c));
    }
    if is_section(ex, v) {
        return section_to_form(ex, v, None);
    }
    if applied_name(ex, v).is_none() {
        return Ok(v.clone());
    }
    let mut names = property_names(ex, o)?;
    let mut record = false;
    if let Some(register) = applied_name(ex, v)
        .as_deref()
        .and_then(|n| n.strip_prefix("РегистрСведенийМенеджерЗаписи."))
        .map(str::to_string)
    {
        names = record_manager_names(ex, v, &register)?;
        record = true;
    }
    for t in metadata_names(ex, v, "СтандартныеРеквизиты")
        .into_iter()
        .chain(metadata_names(ex, v, "Реквизиты"))
        .chain(metadata_names(ex, v, "ПризнакиУчета"))
        .chain(metadata_names(ex, v, "ТабличныеЧасти"))
    {
        if !names.iter().any(|n| same(n, &t)) {
            names.push(t);
        }
    }
    let mut fields = Vec::with_capacity(names.len() + 2);
    for n in names {
        let fv = ex.get_member(v, &n)?;
        let fv = if is_section(ex, &fv) {
            let md = section_columns(ex, v, &n);
            section_to_form(ex, &fv, md)?
        } else if (is_value_table(&fv) || is_value_tree(&fv))
            && attribute_is_monotype_table_or_tree(ex, v, &n)
        {
            to_form_read(ex, &fv, None)?
        } else {
            fv
        };
        fields.push((n, fv));
    }
    if matches!(ex.get_member(v, "ЭтоГруппа"), Ok(Value::Bool(true))) {
        for (n, fv) in fields.iter_mut() {
            if matches!(fv, Value::Null)
                && let Some(empty) = attribute_empty_value(ex, v, n)
            {
                *fv = empty;
            }
        }
    }
    if !fields.iter().any(|(n, _)| same(n, MOVEMENTS))
        && !metadata_names(ex, v, "Движения").is_empty()
        && let Ok(m) = ex.get_member(v, MOVEMENTS)
    {
        fields.push((MOVEMENTS.to_string(), m));
    }
    if applied_name(ex, v).is_some_and(|n| n.starts_with("ПланСчетовОбъект."))
        && let Ok(kinds) = ex.get_member(v, EXT_DIMENSION_TYPES)
    {
        let kinds = section_to_form(ex, &kinds, None)?;
        fields.push((EXT_DIMENSION_TYPES.to_string(), kinds));
    }
    if record {
        fields.push((
            "ИсходныйКлючЗаписи".to_string(),
            source.cloned().unwrap_or_else(|| Value::from("")),
        ));
    }
    if let Some(id) = report_type_id(ex, v) {
        if !fields.iter().any(|(n, _)| same(n, REPORT_COMPOSER)) {
            let c = ex.get_member(v, REPORT_COMPOSER)?;
            fields.insert(0, (REPORT_COMPOSER.to_string(), c));
        }
        fields.push((REPORT_TYPE_ID.to_string(), Value::from(id.as_str())));
    }
    Ok(Value::Object(new_struct(
        fields,
        Some(appobj::objects::instance_value(v)),
    )))
}

fn record_manager_from(
    ex: &mut Execution,
    s: &FormStruct,
    register: &str,
) -> Result<Value, Exception> {
    let regs = ex.global_property("РегистрыСведений")?;
    let manager = ex.get_member(&regs, register)?;
    let made = ex.call_method(&manager, "СоздатьМенеджерЗаписи", &mut [], true)?;
    let held = s.held.borrow().clone();
    let key = match held {
        HeldRecord::Key(key) => Some(key),
        HeldRecord::Shown => match s.fields.value("ИсходныйКлючЗаписи") {
            Some(shown) => match record_key_fields(ex, &shown) {
                Some(f) => Some(f?.into_iter().map(|(_, ru, v, _)| (ru, v)).collect()),
                None => None,
            },
            None => None,
        },
    };
    if let Some(key) = key {
        for (name, value) in key {
            ex.set_member(&made, &name, value)?;
        }
        ex.call_method(&made, "Прочитать", &mut [], false)?;
    }
    let fields: Vec<(String, Value)> = s.fields.0.borrow().clone();
    for (name, value) in fields {
        if same(&name, "ИсходныйКлючЗаписи") {
            continue;
        }
        ex.set_member(&made, &name, value)?;
    }
    Ok(made)
}

pub(crate) fn has_source_key(data: &Value) -> bool {
    let Value::Object(o) = data else {
        return false;
    };
    o.as_any()
        .downcast_ref::<FormStruct>()
        .is_some_and(|s| s.fields.find("ИсходныйКлючЗаписи").is_some())
}

pub(crate) fn is_new_record(data: &Value) -> bool {
    let Value::Object(o) = data else {
        return false;
    };
    let Some(s) = o.as_any().downcast_ref::<FormStruct>() else {
        return false;
    };
    matches!(s.fields.value("ИсходныйКлючЗаписи"), Some(Value::String(k)) if k.is_empty())
        && !matches!(&*s.held.borrow(), HeldRecord::Key(_))
}

pub(crate) fn set_source_key(data: &Value, key: Value) -> bool {
    let Value::Object(o) = data else {
        return false;
    };
    let Some(s) = o.as_any().downcast_ref::<FormStruct>() else {
        return false;
    };
    match s.fields.find("ИсходныйКлючЗаписи") {
        Some(i) => {
            s.fields.set(i, key);
            *s.held.borrow_mut() = HeldRecord::Shown;
            true
        }
        None => false,
    }
}

const EXT_DIMENSION_TYPES: &str = "ВидыСубконто";

const MOVEMENTS: &str = "Движения";

fn other_name(name: &str) -> Option<&'static str> {
    const PLATFORM: &[(&str, &str)] = &[
        (REPORT_COMPOSER, "SettingsComposer"),
        (REPORT_TYPE_ID, "ReportObjectTypeID"),
        (EXT_DIMENSION_TYPES, "ExtDimensionTypes"),
    ];
    PLATFORM
        .iter()
        .copied()
        .chain(appobj::model::StdAttr::ALL.iter().map(|a| a.names()))
        .find_map(|(ru, en)| {
            if same(name, ru) {
                Some(en)
            } else if same(name, en) {
                Some(ru)
            } else {
                None
            }
        })
}

const REPORT_COMPOSER: &str = "КомпоновщикНастроек";
const REPORT_TYPE_ID: &str = "ИдентификаторТипаОтчета";

fn report_type_id(ex: &Execution, v: &Value) -> Option<String> {
    if let Value::Object(o) = v
        && let Some(ext) = o
            .as_any()
            .downcast_ref::<crate::extmd_obj::ExternalReportObject>()
    {
        return ext.report_type_id_string();
    }
    let info = ex.runtime().types().app_type(v.type_id())?;
    if !info.name_ru.starts_with("ОтчетОбъект.") {
        return None;
    }
    let h: String = info.guid.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        h.get(0..8)?,
        h.get(8..12)?,
        h.get(12..16)?,
        h.get(16..20)?,
        h.get(20..32)?
    ))
}

fn section_to_form(
    ex: &mut Execution,
    v: &Value,
    md: Option<Vec<(String, Value, Option<Value>)>>,
) -> Result<Value, Exception> {
    let Value::Object(o) = v else {
        return Ok(v.clone());
    };
    let mut types = Vec::new();
    let columns = match ex.call_method(v, "ВыгрузитьКолонки", &mut [], true) {
        Ok(t) => {
            types = table_types(ex, &t)?;
            types.retain(|(n, _)| !same(n, LINE));
            let mut columns = table_columns(ex, &t)?;
            columns.retain(|(n, _)| !same(n, LINE));
            columns
        }
        Err(_) => match md {
            Some(md) => md
                .into_iter()
                .map(|(n, d, t)| {
                    types.extend(t.map(|t| (n.clone(), t)));
                    (n, d)
                })
                .collect(),
            None => {
                let rows = rows_of(ex, o)?;
                match rows.first() {
                    Some(Value::Object(r)) => property_names(ex, r)?
                        .into_iter()
                        .map(|n| (n, Value::Undefined))
                        .collect(),
                    _ => Vec::new(),
                }
            }
        },
    };
    let c = new_coll_with(columns.clone(), false);
    c.mark_section();
    *c.section_types.borrow_mut() = types;
    fill_coll(ex, &c, o, &names(&columns))?;
    for (k, r) in c.rows().iter().enumerate() {
        r.source_line.set(i64::try_from(k).map_or(0, |k| k + 1));
    }
    c.changes.set(UNCHANGED);
    Ok(Value::Object(c))
}

fn section_columns(
    ex: &mut Execution,
    v: &Value,
    name: &str,
) -> Option<Vec<(String, Value, Option<Value>)>> {
    let md = ex.call_method(v, "Метаданные", &mut [], true).ok()?;
    let sections = ex.get_member(&md, "ТабличныеЧасти").ok()?;
    let section = ex.get_member(&sections, name).ok()?;
    let Value::Object(cols) = ex.get_member(&section, "Реквизиты").ok()? else {
        return None;
    };
    let mut columns = Vec::new();
    for c in rows_of(ex, &cols).ok()? {
        if let Ok(Value::String(cn)) = ex.get_member(&c, "Имя") {
            let t = ex.get_member(&c, "Тип").ok();
            let d = t
                .as_ref()
                .and_then(|t| type_default(ex, t).ok())
                .unwrap_or_default();
            columns.push((cn.to_string_lossy(), d, t));
        }
    }
    Some(columns)
}

fn attribute_is_monotype_table_or_tree(ex: &mut Execution, v: &Value, name: &str) -> bool {
    let Ok(md) = ex.call_method(v, "Метаданные", &mut [], true) else {
        return false;
    };
    let Ok(attrs) = ex.get_member(&md, "Реквизиты") else {
        return false;
    };
    let Ok(a) = ex.call_method(&attrs, "Найти", &mut [Arg::Val(Value::from(name))], true)
    else {
        return false;
    };
    if matches!(a, Value::Undefined) {
        return false;
    }
    let Ok(t) = ex.get_member(&a, "Тип") else {
        return false;
    };
    let Some(td) = bsl_stdlib::type_description_of(&t) else {
        return false;
    };
    let vt = crate::names::type_id("ТаблицаЗначений");
    let vtr = crate::names::type_id("ДеревоЗначений");
    matches!(td.types(), [only] if *only == vt || *only == vtr)
}

fn attribute_empty_value(ex: &mut Execution, v: &Value, name: &str) -> Option<Value> {
    let md = ex.call_method(v, "Метаданные", &mut [], true).ok()?;
    let attrs = ex.get_member(&md, "Реквизиты").ok()?;
    let a = ex
        .call_method(&attrs, "Найти", &mut [Arg::Val(Value::from(name))], true)
        .ok()?;
    if matches!(a, Value::Undefined) {
        return None;
    }
    let t = ex.get_member(&a, "Тип").ok()?;
    ex.call_method(&t, "ПривестиЗначение", &mut [], true).ok()
}

fn metadata_names(ex: &mut Execution, v: &Value, what: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(md) = ex.call_method(v, "Метаданные", &mut [], true) else {
        return out;
    };
    let Ok(Value::Object(sections)) = ex.get_member(&md, what) else {
        return out;
    };
    let Ok(rows) = rows_of(ex, &sections) else {
        return out;
    };
    for r in rows {
        if let Ok(Value::String(n)) = ex.get_member(&r, "Имя") {
            out.push(n.to_string_lossy());
        }
    }
    out
}

fn fill_coll(
    ex: &mut Execution,
    c: &FormColl,
    src: &ObjRef,
    columns: &[String],
) -> Result<(), Exception> {
    c.clear();
    for r in rows_of(ex, src)? {
        let row = c.add(None);
        for col in columns {
            let fv = ex.get_member(&r, col)?;
            row.put(col, fv);
        }
    }
    Ok(())
}

fn fill_tree(
    ex: &mut Execution,
    c: &FormColl,
    rows: &Value,
    columns: &[String],
) -> Result<(), Exception> {
    c.clear();
    let Value::Object(o) = rows else {
        return Ok(());
    };
    for r in rows_of(ex, o)? {
        let row = c.add(None);
        for col in columns {
            let fv = ex.get_member(&r, col)?;
            row.put(col, fv);
        }
        if let Some(children) = row.children() {
            let sub = ex.get_member(&r, "Строки")?;
            fill_tree(ex, &children, &sub, columns)?;
        }
    }
    Ok(())
}

fn add_columns(
    ex: &mut Execution,
    c: &FormColl,
    to: &Value,
    columns: &[String],
) -> Result<(), Exception> {
    let types = c.value_types(ex, columns)?;
    for col in columns {
        let mut args = vec![Arg::Val(Value::from(col.as_str()))];
        if let Some((_, t)) = types.iter().find(|(n, _)| same(n, col)) {
            args.push(Arg::Val(t.clone()));
        }
        ex.call_method(to, "Добавить", &mut args, false)?;
    }
    Ok(())
}

fn tree_out(
    ex: &mut Execution,
    c: &FormColl,
    rows: &Value,
    columns: &[String],
) -> Result<(), Exception> {
    for row in c.rows() {
        let r = ex.call_method(rows, "Добавить", &mut [], true)?;
        for col in columns {
            if let Some(fv) = row.fields.value(col) {
                ex.set_member(&r, col, fv)?;
            }
        }
        if let Some(children) = row.children() {
            let sub = ex.get_member(&r, "Строки")?;
            tree_out(ex, &children, &sub, columns)?;
        }
    }
    Ok(())
}

fn copy_rows(dst: &FormColl, src: Vec<Rc<FormRow>>) {
    for r in src {
        let row = dst.add(None);
        row.fields.replace(r.fields.0.borrow().clone());
        row.source_line.set(r.source_line.get());
        if let (Some(d), Some(s)) = (row.children(), r.children())
            && s.len() > 0
        {
            d.clear();
            copy_rows(&d, s.rows());
        }
    }
}

pub fn from_metadata(
    ex: &mut Execution,
    collection: &str,
    name: &str,
    cause: Exception,
) -> Result<Value, Exception> {
    let md = ex.global_property("Метаданные")?;
    let coll = ex.get_member(&md, collection)?;
    let obj = ex.get_member(&coll, name)?;
    let mut fields = Vec::new();
    let attrs = ex.get_member(&obj, "Реквизиты")?;
    if let Value::Object(a) = &attrs {
        for r in rows_of(ex, a)? {
            let Value::String(n) = ex.get_member(&r, "Имя")? else {
                continue;
            };
            let t = ex.get_member(&r, "Тип")?;
            let v = ex.call_method(
                &t,
                "ПривестиЗначение",
                &mut [Arg::Val(Value::Undefined)],
                true,
            )?;
            fields.push((n.to_string_lossy(), v));
        }
    }
    let sections = ex.get_member(&obj, "ТабличныеЧасти")?;
    if let Value::Object(ts) = &sections {
        for r in rows_of(ex, ts)? {
            let Value::String(n) = ex.get_member(&r, "Имя")? else {
                continue;
            };
            let mut types = Vec::new();
            let mut columns = Vec::new();
            if let Value::Object(cols) = ex.get_member(&r, "Реквизиты")? {
                for c in rows_of(ex, &cols)? {
                    if let Value::String(cn) = ex.get_member(&c, "Имя")? {
                        let t = ex.get_member(&c, "Тип").ok();
                        let d = t
                            .as_ref()
                            .and_then(|t| type_default(ex, t).ok())
                            .unwrap_or_default();
                        types.extend(t.map(|t| (cn.to_string_lossy(), t)));
                        columns.push((cn.to_string_lossy(), d));
                    }
                }
            }
            let section = new_coll_with(columns, false);
            section.mark_section();
            *section.section_types.borrow_mut() = types;
            fields.push((n.to_string_lossy(), Value::Object(section)));
        }
    }
    let s = new_struct(fields, None);
    *s.refusal.borrow_mut() = Some(cause);
    *s.metadata.borrow_mut() = Some(obj);
    Ok(Value::Object(s))
}

pub(crate) fn is_form_data(v: &Value) -> bool {
    v.as_object().is_some_and(|o| {
        let a = o.as_any();
        a.is::<FormStruct>() || a.is::<FormColl>() || a.is::<FormRow>()
    })
}

pub(crate) fn object_of(ex: &mut Execution, v: &Value) -> Result<Option<Value>, Exception> {
    if let Value::Object(o) = v
        && let Some(s) = o.as_any().downcast_ref::<FormStruct>()
    {
        let origin = s.origin.borrow().clone();
        if let Some(origin) = origin.filter(appobj::objects::is_reference_object) {
            return Ok(Some(origin));
        }
    }
    from_form(ex, v)
}

pub(crate) fn taken_whole(ex: &mut Execution, v: &Value) -> Result<(), Exception> {
    let field = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<FormStruct>())
        .and_then(|s| s.not_taken.borrow().first().cloned());
    match field {
        Some(f) => Err(ex.error(appobj::objects::not_taken_error(&f))),
        None => Ok(()),
    }
}

pub fn from_form(ex: &mut Execution, v: &Value) -> Result<Option<Value>, Exception> {
    let Value::Object(o) = v else {
        return Ok(None);
    };
    if let Some(s) = o.as_any().downcast_ref::<FormStruct>() {
        let Some(origin) = s.origin.borrow().clone() else {
            if let Some(e) = s.refusal.borrow().clone() {
                return Err(e);
            }
            return Ok(None);
        };
        let register = applied_name(ex, &origin)
            .as_deref()
            .and_then(|n| n.strip_prefix("РегистрСведенийМенеджерЗаписи."))
            .map(str::to_string);
        if let Some(register) = register {
            return record_manager_from(ex, s, &register).map(Some);
        }
        let stored = written_to_base(ex, &origin);
        let before = appobj::objects::not_taken_of(&origin);
        appobj::objects::note_not_taken(&origin, &[]);
        let not_taken = match put_fields(ex, s, &origin, stored) {
            Ok(fields) => fields,
            Err(e) => {
                appobj::objects::note_not_taken(&origin, &before);
                return Err(e);
            }
        };
        if !appobj::objects::note_not_taken(&origin, &not_taken)
            && let Some(field) = not_taken.first()
        {
            return Err(ex.error(appobj::objects::not_taken_error(field)));
        }
        s.not_taken.replace(not_taken);
        return Ok(Some(origin));
    }
    if let Some(c) = crate::record_set::data_of(v) {
        return crate::record_set::from_form(ex, c).map(Some);
    }
    if let Some(c) = o.as_any().downcast_ref::<FormColl>()
        && c.is_tree()
    {
        let t = ex.construct_by_name("ДеревоЗначений", &mut [])?;
        let cols = ex.get_member(&t, "Колонки")?;
        let columns = c.columns.borrow().clone();
        add_columns(ex, c, &cols, &columns)?;
        let rows = ex.get_member(&t, "Строки")?;
        tree_out(ex, c, &rows, &columns)?;
        return Ok(Some(t));
    }
    if let Some(c) = o.as_any().downcast_ref::<FormColl>() {
        let t = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let cols = ex.get_member(&t, "Колонки")?;
        let columns = c.columns.borrow().clone();
        add_columns(ex, c, &cols, &columns)?;
        for i in 0..c.len() {
            let Some(row) = c.row(i) else { continue };
            let r = ex.call_method(&t, "Добавить", &mut [], true)?;
            for col in &columns {
                if let Some(fv) = row.fields.value(col) {
                    ex.set_member(&r, col, fv)?;
                }
            }
        }
        return Ok(Some(t));
    }
    Ok(None)
}

fn put_fields(
    ex: &mut Execution,
    s: &FormStruct,
    origin: &Value,
    stored: bool,
) -> Result<Vec<String>, Exception> {
    let fields: Vec<(String, Value)> = s.fields.0.borrow().clone();
    let mut not_taken = Vec::new();
    for (name, fv) in fields {
        match &fv {
            Value::Object(f) if f.as_any().downcast_ref::<FormColl>().is_some() => {
                let section = ex.get_member(origin, &name)?;
                let told = stored.then_some(name.as_str());
                not_taken.extend(refill_section(ex, &section, told, f)?);
            }
            _ if fv.type_id() == crate::names::type_id("СписокЗначений") => {
                if ex.set_member(origin, &name, fv.clone()).is_err()
                    && let Ok(dst) = ex.get_member(origin, &name)
                    && dst.type_id() == crate::names::type_id("СписокЗначений")
                {
                    refill_value_list(ex, &dst, &fv)?;
                }
            }
            _ => {
                if let Err(e) = ex.set_member(origin, &name, fv.clone())
                    && stored
                {
                    not_taken.extend(lost_field(ex, origin, "", &name, &fv, e)?);
                }
            }
        }
    }
    Ok(not_taken)
}

fn refill_value_list(ex: &mut Execution, dst: &Value, src: &Value) -> Result<(), Exception> {
    if let (Value::Object(a), Value::Object(b)) = (dst, src)
        && Rc::ptr_eq(a, b)
    {
        return Ok(());
    }
    ex.call_method(dst, "Очистить", &mut [], false)?;
    let count = match ex.call_method(src, "Количество", &mut [], true)? {
        Value::Number(n) => n.trunc_to_i64_saturating(),
        _ => 0,
    };
    for i in 0..count {
        let item = ex.call_method(src, "Получить", &mut [Arg::Val(Value::from(i))], true)?;
        let val = ex.get_member(&item, "Значение")?;
        let pres = ex.get_member(&item, "Представление")?;
        let check = ex.get_member(&item, "Пометка")?;
        let pic = ex.get_member(&item, "Картинка")?;
        ex.call_method(
            dst,
            "Добавить",
            &mut [
                Arg::Val(val),
                Arg::Val(pres),
                Arg::Val(check),
                Arg::Val(pic),
            ],
            false,
        )?;
    }
    Ok(())
}

pub(crate) fn same_value(a: &Value, b: &Value) -> bool {
    match (
        bsl_stdlib::value_storage_bytes(a),
        bsl_stdlib::value_storage_bytes(b),
    ) {
        (Some(a), Some(b)) => return a == b,
        (None, None) => {}
        _ => return false,
    }
    if let (Some(a), Some(b)) = (
        bsl_stdlib::type_description_of(a),
        bsl_stdlib::type_description_of(b),
    ) {
        return a == b;
    }
    a.type_id() == b.type_id() && bsl_vm::ops::equal(a, b)
}

pub(crate) fn written_to_base(ex: &Execution, v: &Value) -> bool {
    !applied_name(ex, v)
        .is_some_and(|n| n.starts_with("ОбработкаОбъект.") || n.starts_with("ОтчетОбъект."))
}

fn never_set(ex: &mut Execution, name: &str, e: &bsl_vm::ErrorInfo) -> bool {
    use bsl_stdlib::bind::msg;
    if crate::names::same(name, "ИмяПредопределенныхДанных") {
        return true;
    }
    let told = e.brief();
    [msg::PROP_NOT_WRITABLE, msg::PROP_NOT_FOUND]
        .into_iter()
        .any(|key| {
            let known = ex.error(HostError::key(key).with_arg(name).raw());
            matches!(known, Exception::Catchable(i) if i.brief() == told)
        })
}

fn lost_field(
    ex: &mut Execution,
    target: &Value,
    section: &str,
    name: &str,
    given: &Value,
    e: Exception,
) -> Result<Option<String>, Exception> {
    let Exception::Catchable(info) = &e else {
        return Err(e);
    };
    if matches!(target, Value::Object(o) if o.find_member(name).is_none())
        || never_set(ex, name, info)
    {
        return Ok(None);
    }
    let hidden = section.is_empty() && appobj::objects::without_attribute(target, name);
    if hidden
        && (matches!(given, Value::Null)
            || attribute_empty_value(ex, target, name)
                .is_some_and(|empty| same_value(&empty, given)))
    {
        return Ok(None);
    }
    let stays = match ex.get_member(target, name) {
        Ok(was) => same_value(&was, given),
        Err(_) => !matches!(
            ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(given.clone())]),
            Ok(Value::Bool(true))
        ),
    };
    if stays {
        return Ok(None);
    }
    Ok(Some(if section.is_empty() {
        name.to_string()
    } else {
        format!("{section}.{name}")
    }))
}

fn lines_kept(
    ex: &mut Execution,
    section: &Value,
    c: &FormColl,
) -> Result<Option<usize>, Exception> {
    let Value::Object(o) = section else {
        return Ok(None);
    };
    let lines = rows_of(ex, o)?;
    if lines.len() > c.len() {
        return Ok(None);
    }
    for (line, row) in lines.iter().zip(c.rows()) {
        for (name, now) in row.fields.snapshot() {
            if matches!(line, Value::Object(l) if l.find_member(&name).is_none()) {
                continue;
            }
            let same = ex
                .get_member(line, &name)
                .is_ok_and(|was| same_value(&was, &now));
            if !same {
                return Ok(None);
            }
        }
    }
    Ok(Some(lines.len()))
}

fn refill_section(
    ex: &mut Execution,
    section: &Value,
    told: Option<&str>,
    c: &ObjRef,
) -> Result<Option<String>, Exception> {
    let Some(c) = c.as_any().downcast_ref::<FormColl>() else {
        return Ok(None);
    };
    let kept = match c.changes().full {
        true => None,
        false => lines_kept(ex, section, c)?,
    };
    let before = appobj::section_state(section);
    let mut done = put_lines(ex, section, told, c, kept);
    if let (Err(_) | Ok(Some(_)), Some(state)) = (&done, before) {
        appobj::put_section_state(section, state);
        if kept.is_none() && lines_kept(ex, section, c)? == Some(c.len()) {
            done = Ok(None);
        }
    }
    done
}

fn put_lines(
    ex: &mut Execution,
    section: &Value,
    told: Option<&str>,
    c: &FormColl,
    kept: Option<usize>,
) -> Result<Option<String>, Exception> {
    if kept.is_none() {
        ex.call_method(section, "Очистить", &mut [], false)?;
    }
    for i in kept.unwrap_or(0)..c.len() {
        let Some(row) = c.row(i) else { continue };
        let r = ex.call_method(section, "Добавить", &mut [], true)?;
        let fields: Vec<(String, Value)> = row.fields.0.borrow().clone();
        for (name, fv) in fields {
            if let Err(e) = ex.set_member(&r, &name, fv.clone())
                && let Some(section_name) = told
                && let Some(field) = lost_field(ex, &r, section_name, &name, &fv, e)?
            {
                return Ok(Some(field));
            }
        }
    }
    Ok(None)
}

pub fn fill_form(ex: &mut Execution, v: &Value, target: &Value) -> Result<bool, Exception> {
    fill_form_as(ex, v, target, false)
}

pub(crate) fn fill_form_as(
    ex: &mut Execution,
    v: &Value,
    target: &Value,
    read: bool,
) -> Result<bool, Exception> {
    let Value::Object(t) = target else {
        return Ok(false);
    };
    if !t.as_any().is::<FormStruct>() && !t.as_any().is::<FormColl>() {
        return Ok(false);
    }
    if let Some(set) = crate::record_set::data_of(target) {
        return crate::record_set::fill(ex, v, set);
    }
    let made = to_form(ex, v)?;
    let Value::Object(m) = &made else {
        return Ok(false);
    };
    if let (Some(dst), Some(src)) = (
        t.as_any().downcast_ref::<FormStruct>(),
        m.as_any().downcast_ref::<FormStruct>(),
    ) {
        for (name, now) in src.fields.0.borrow().iter() {
            if let (Some(Value::Object(old)), Value::Object(now)) = (dst.fields.value(name), now)
                && let (Some(old), Some(now)) = (
                    old.as_any().downcast_ref::<FormColl>(),
                    now.as_any().downcast_ref::<FormColl>(),
                )
            {
                keep_columns(old, now);
                keep_ids(old, now, read);
            }
        }
        dst.fields.replace(src.fields.0.borrow().clone());
        *dst.origin.borrow_mut() = src.origin.borrow().clone();
        if let Some(names) = appobj::record_manager_key_names(v) {
            let mut key = Vec::with_capacity(names.len());
            for name in names {
                let value = ex.get_member(v, &name)?;
                key.push((name, value));
            }
            *dst.held.borrow_mut() = HeldRecord::Key(key);
        }
        return Ok(true);
    }
    if let (Some(dst), Some(src)) = (
        t.as_any().downcast_ref::<FormColl>(),
        m.as_any().downcast_ref::<FormColl>(),
    ) {
        keep_columns(dst, src);
        let rows = std::mem::take(&mut *src.rows.borrow_mut());
        dst.clear();
        copy_rows(dst, rows);
        return Ok(true);
    }
    Ok(false)
}

pub fn strings_of_columns(
    ex: &mut Execution,
    target: &Value,
    columns: &[String],
) -> Result<(), Exception> {
    let Value::Object(t) = target else {
        return Ok(());
    };
    let Some(coll) = t.as_any().downcast_ref::<FormColl>() else {
        return Ok(());
    };
    let rows = coll.rows.borrow().clone();
    for r in rows {
        for c in columns {
            let Some(i) = r.fields.find(c) else {
                continue;
            };
            let Some(v) = r.fields.get(i) else {
                continue;
            };
            if matches!(v, Value::String(_) | Value::Undefined) {
                continue;
            }
            let text = ex.present(&v)?;
            r.fields.set(i, Value::String(text));
        }
    }
    Ok(())
}

pub type TypedColumns = Vec<(String, Vec<String>)>;

const IB_REFS: [&str; 8] = [
    "CatalogRef.",
    "DocumentRef.",
    "ChartOfCharacteristicTypesRef.",
    "ChartOfAccountsRef.",
    "ChartOfCalculationTypesRef.",
    "ExchangePlanRef.",
    "BusinessProcessRef.",
    "TaskRef.",
];

fn type_allowed(types: &[String], name: &str) -> bool {
    types.iter().any(|t| match t.as_str() {
        "cfg:AnyIBRef" => IB_REFS.iter().any(|k| name.starts_with(k)),
        t => t.split_once(':').map_or(t, |(_, l)| l) == name,
    })
}

pub fn fit_composite_columns(
    ex: &mut Execution,
    target: &Value,
    columns: &[(String, Vec<String>)],
) -> Result<(), Exception> {
    fn rows(
        ex: &mut Execution,
        coll: &FormColl,
        columns: &[(String, Vec<String>)],
    ) -> Result<(), Exception> {
        for r in coll.rows() {
            for (c, types) in columns {
                let Some(i) = r.fields.find(c) else {
                    continue;
                };
                let Some(v) = r.fields.get(i) else {
                    continue;
                };
                if matches!(v, Value::String(_) | Value::Undefined) {
                    continue;
                }
                let t = ex.call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])?;
                let name = match ex.get_member(&t, "ИмяТипа") {
                    Ok(Value::String(n)) => n.to_string_lossy(),
                    _ => String::new(),
                };
                if !name.is_empty() && type_allowed(types, &name) {
                    continue;
                }
                let text = ex.present(&v)?;
                r.fields.set(i, Value::String(text));
            }
            if let Some(ch) = r.children() {
                rows(ex, &ch, columns)?;
            }
        }
        Ok(())
    }
    let Value::Object(t) = target else {
        return Ok(());
    };
    let Some(coll) = t.as_any().downcast_ref::<FormColl>() else {
        return Ok(());
    };
    rows(ex, coll, columns)
}

pub(crate) fn lacks_column(
    ex: &mut Execution,
    v: &Value,
    target: &Value,
) -> Result<bool, Exception> {
    let Value::Object(t) = target else {
        return Ok(false);
    };
    let Some(coll) = t.as_any().downcast_ref::<FormColl>() else {
        return Ok(false);
    };
    if coll.section.get() || !(is_value_table(v) || is_value_tree(v)) {
        return Ok(false);
    }
    let columns = ex.get_member(v, "Колонки")?;
    let names = coll.columns.borrow().clone();
    for name in names {
        let mut a = [Arg::Val(Value::from(name.as_str()))];
        if matches!(
            ex.call_method(&columns, "Найти", &mut a, true)?,
            Value::Undefined
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn check_columns(ex: &mut Execution, v: &Value, target: &Value) -> CallResult<()> {
    if lacks_column(ex, v, target)? {
        return Err(HostError::text(
            "Недопустимое значение параметра (параметр номер '2')",
            "Invalid parameter value (parameter number '2')",
        )
        .into());
    }
    Ok(())
}

pub(crate) fn fit_columns(ex: &mut Execution, target: &Value) -> Result<(), Exception> {
    type Types = Vec<(String, Option<bsl_stdlib::TypeDescription>)>;
    fn rows(ex: &mut Execution, coll: &FormColl, types: &mut Types) -> Result<(), Exception> {
        for r in coll.rows() {
            for (i, (name, v)) in r.fields.snapshot().into_iter().enumerate() {
                if is_form_data(&v) {
                    continue;
                }
                if types.get(i).is_none_or(|(n, _)| *n != name) {
                    types.truncate(i);
                    if types.len() < i {
                        types.resize(i, (String::new(), None));
                    }
                    types.push((name.clone(), coll.column_type(&name)));
                }
                if let Some((_, Some(td))) = types.get(i) {
                    let v = crate::assign::to_field_type(ex, td, v)?;
                    r.fields.set(i, v);
                }
            }
            if let Some(below) = r.children() {
                rows(ex, &below, types)?;
            }
        }
        Ok(())
    }
    match target {
        Value::Object(t) => match t.as_any().downcast_ref::<FormColl>() {
            Some(coll) => rows(ex, coll, &mut Vec::new()),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

fn keep_columns(old: &FormColl, now: &FormColl) {
    let columns = old.columns.borrow().clone();
    let defaults = old.defaults.borrow().clone();
    for (k, c) in columns.iter().enumerate() {
        now.add_column(c, defaults.get(k).cloned().unwrap_or_default());
    }
    for (name, ty) in old.types.borrow().iter() {
        if !now.types.borrow().iter().any(|(n, _)| same(n, name)) {
            now.add_column_type(name, ty.clone());
        }
    }
}

fn keep_ids(old: &FormColl, now: &FormColl, read: bool) {
    if !old.has_source_line() || !now.has_source_line() {
        return;
    }
    let before = old.rows.borrow();
    let count = now.rows.borrow().len();
    let mut ids: Vec<i64> = before
        .iter()
        .zip(1i64..)
        .take_while(|(r, place)| {
            let line = r.source_line();
            line == *place || (!read && line == 0)
        })
        .map(|(r, _)| r.id.get())
        .take(count)
        .collect();
    let mut next = old.ids.get();
    while ids.len() < count {
        ids.push(next);
        next += 1;
    }
    now.reassign(&ids, next);
}

fn not_form_data() -> CallError {
    HostError::text(
        "Неверный тип параметра (ДанныеФормы)",
        "Invalid parameter type (FormData)",
    )
    .into()
}

pub(crate) fn register(reg: &mut Registry) {
    reg.global_fn(
        "ДанныеФормыВЗначение",
        "FormDataToValue",
        Arc::new(|ex: &mut Execution, args: &mut [Arg]| {
            let v = args::value(ex, args, 0)?;
            match from_form(ex, &v)? {
                Some(v) => {
                    appobj::objects::ask_use(ex, &v)?;
                    Ok(v)
                }
                None => Err(not_form_data()),
            }
        }),
    );
    reg.global_fn(
        "ЗначениеВДанныеФормы",
        "ValueToFormData",
        Arc::new(|ex: &mut Execution, args: &mut [Arg]| {
            let v = args::value(ex, args, 0)?;
            let target = args::value(ex, args, 1)?;
            check_columns(ex, &v, &target)?;
            if fill_form(ex, &v, &target)? {
                fit_columns(ex, &target)?;
                count_filled(&target);
                Ok(Value::Undefined)
            } else {
                Err(not_form_data())
            }
        }),
    );
}
