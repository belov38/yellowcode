use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use bsl_prim::{Number, Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    TypeId, Value as VmValue,
};
use onec_client::{Cell, Coll, Value};
use platform_catalog::{TypeIdx, catalog};

use super::values::{arg_value, from_vm, server_value, to_vm};
use super::{Shared, Types, WeakShared, stop};

#[derive(Clone, Copy)]
pub(crate) struct CollTypes {
    collection: TypeIdx,
    tree: TypeIdx,
    items: TypeIdx,
    row: TypeIdx,
    node: TypeIdx,
    pub(super) structure: TypeIdx,
}

impl CollTypes {
    pub(super) const NAMES: [&'static str; 6] = [
        "ДанныеФормыКоллекция",
        "ДанныеФормыДерево",
        "ДанныеФормыКоллекцияЭлементовДерева",
        "ДанныеФормыЭлементКоллекции",
        "ДанныеФормыЭлементДерева",
        "ДанныеФормыСтруктура",
    ];

    pub(crate) fn of_platform() -> CollTypes {
        let [collection, tree, items, row, node, structure] =
            Self::NAMES.map(|name| catalog().find_type(name).unwrap_or(TypeIdx(0)));
        CollTypes {
            collection,
            tree,
            items,
            row,
            node,
            structure,
        }
    }
}

const OWN: u32 = 1 << 16;

pub(super) fn own(i: usize) -> MemberId {
    let id = u32::try_from(i).ok().and_then(|i| i.checked_add(OWN));
    MemberId(id.unwrap_or(u32::MAX))
}

pub(super) fn own_index(m: MemberId) -> Option<usize> {
    m.0.checked_sub(OWN).and_then(|i| usize::try_from(i).ok())
}

pub(super) fn platform_member(t: TypeIdx, m: MemberId) -> Option<&'static str> {
    let info = catalog().types().get(usize::from(t.0))?;
    let k = usize::try_from(m.0).ok()?;
    let name = match k.checked_sub(info.properties.len()) {
        None => &info.properties.get(k)?.name_ru,
        Some(j) => &info.methods.get(j)?.name_ru,
    };
    Some(name)
}

pub(super) fn no_field(ex: &mut Execution, t: TypeIdx, m: MemberId) -> CallError {
    let name = platform_member(t, m).unwrap_or_default();
    CallError::Exc(ex.error(HostError::text(
        &format!("Поле объекта не обнаружено ({name})"),
        &format!("Object field not found ({name})"),
    )))
}

pub(super) fn is_member(t: TypeIdx, m: MemberId, name: &str) -> bool {
    platform_member(t, m).is_some_and(|n| *fold_name(n) == *name)
}

pub(super) fn property_key(ex: &mut Execution, args: &[Arg]) -> CallResult<Option<String>> {
    let Some(a) = args.first() else {
        return Ok(None);
    };
    Ok(match arg_value(ex, a)? {
        VmValue::String(s) => {
            Some(s.to_string_lossy().trim().to_string()).filter(|s| !s.is_empty())
        }
        _ => None,
    })
}

pub(super) fn property_answer(
    ex: &mut Execution,
    args: &[Arg],
    found: Option<VmValue>,
) -> CallResult<VmValue> {
    let has = found.is_some();
    if let Some(Arg::Place(p)) = args.get(1) {
        p.clone().set(ex, found.unwrap_or(VmValue::Undefined))?;
    }
    Ok(VmValue::Bool(has))
}

fn sort_keys(text: &str) -> Option<Vec<(String, bool)>> {
    let mut keys = Vec::new();
    for part in text.split(',') {
        let mut words = part.split_whitespace();
        let Some(name) = words.next() else {
            continue;
        };
        let asc = !words
            .next()
            .is_some_and(|w| matches!(&*fold_name(w), "убыв" | "desc"));
        if words.next().is_some() {
            return None;
        }
        keys.push((name.to_string(), asc));
    }
    Some(keys).filter(|k| !k.is_empty())
}

fn shared(w: &WeakShared) -> CallResult<Shared> {
    w.upgrade().ok_or_else(|| {
        HostError::text("Сеанс клиента закрыт", "The client session is closed").into()
    })
}

fn receive(
    ex: &mut Execution,
    bridge: &WeakShared,
    form: usize,
    coll: Coll,
    id: i64,
) -> Result<(), CallError> {
    let b = shared(bridge)?;
    let mut b = b.borrow_mut();
    if b.frm(form).coll_fragment(coll, id).is_none() {
        return Ok(());
    }
    let Some((session, run, _)) = b.form_parts(form) else {
        return Ok(());
    };
    session
        .coll_receive(run, coll, id)
        .map_err(|e| CallError::Exc(stop(ex, &e.to_string(), false)))
}

fn host(t: &str) -> CallError {
    HostError::text(t, t).into()
}

fn bad_value(ex: &mut Execution) -> CallError {
    CallError::Exc(ex.error(HostError::text(
        "Недопустимое значение параметра (параметр номер '1')",
        "Invalid parameter value (parameter number '1')",
    )))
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Table,
    Tree,
    Items(Option<i64>),
}

pub(super) fn coll_value(
    bridge: &WeakShared,
    form: usize,
    types: Types,
    c: Coll,
    tree: bool,
) -> VmValue {
    VmValue::Object(Rc::new(CollObject {
        bridge: bridge.clone(),
        form,
        types,
        coll: c,
        shape: if tree { Shape::Tree } else { Shape::Table },
    }))
}

pub(super) fn row_value(
    bridge: &WeakShared,
    form: usize,
    types: Types,
    c: Coll,
    id: i64,
) -> VmValue {
    let row = Rc::new(RowObject {
        bridge: bridge.clone(),
        form,
        types,
        coll: c,
        id,
        last: RefCell::new(None),
    });
    LIVE_ROWS.with_borrow_mut(|rows| {
        if rows.len() == rows.capacity() {
            rows.retain(|r| r.strong_count() > 0);
        }
        rows.push(Rc::downgrade(&row));
    });
    VmValue::Object(row)
}

type LastCells = Rc<RefCell<Vec<Option<Cell>>>>;

thread_local! {
    static LIVE_ROWS: RefCell<Vec<Weak<RowObject>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn keep_rows(bridge: &Shared) {
    let rows: Vec<Rc<RowObject>> =
        LIVE_ROWS.with_borrow(|rows| rows.iter().filter_map(Weak::upgrade).collect());
    let b = bridge.borrow();
    let mut kept: HashMap<(usize, Coll, i64), LastCells> = HashMap::new();
    for row in rows {
        if !row.bridge.upgrade().is_some_and(|r| Rc::ptr_eq(&r, bridge)) {
            continue;
        }
        let form = b.frm(row.form);
        if form.coll_contains(row.coll, row.id) {
            let at = (row.form, row.coll, row.id);
            let cells = match kept.get(&at) {
                Some(cells) => cells.clone(),
                None => {
                    let columns = form.coll_columns(row.coll).len();
                    let cells: LastCells = Rc::new(RefCell::new(
                        (0..columns)
                            .map(|k| form.coll_cell(row.coll, row.id, k).ok())
                            .collect(),
                    ));
                    kept.insert(at, cells.clone());
                    cells
                }
            };
            row.last.replace(Some(cells));
        }
    }
}

struct Method {
    ru: &'static str,
    en: &'static str,
    function: bool,
    min: u16,
    max: u16,
    table: bool,
    tree: bool,
    items: bool,
}

const fn m(
    ru: &'static str,
    en: &'static str,
    function: bool,
    min: u16,
    max: u16,
    shapes: (bool, bool, bool),
) -> Method {
    Method {
        ru,
        en,
        function,
        min,
        max,
        table: shapes.0,
        tree: shapes.1,
        items: shapes.2,
    }
}

const T: (bool, bool, bool) = (true, false, false);
const TI: (bool, bool, bool) = (true, false, true);
const TR: (bool, bool, bool) = (false, true, false);
const TTR: (bool, bool, bool) = (true, true, false);
const ALL: (bool, bool, bool) = (true, true, true);

const METHODS: &[Method] = &[
    m("количество", "count", true, 0, 0, TI),
    m("добавить", "add", true, 0, 0, TI),
    m("вставить", "insert", true, 1, 1, TI),
    m("удалить", "delete", false, 1, 1, TI),
    m("очистить", "clear", false, 0, 0, TI),
    m("индекс", "indexof", true, 1, 1, TI),
    m("получить", "get", true, 1, 1, TI),
    m("сдвинуть", "move", false, 2, 2, TI),
    m("найтистроки", "findrows", true, 1, 1, T),
    m("найтипоидентификатору", "findbyid", true, 1, 1, TTR),
    m("итог", "total", true, 1, 1, T),
    m("получитьэлементы", "getitems", true, 0, 0, TR),
    m("выгрузить", "unload", true, 0, 2, ALL),
    m("загрузить", "load", false, 1, 1, ALL),
    m("загрузитьколонку", "loadcolumn", false, 2, 2, ALL),
    m("сортировать", "sort", false, 1, 1, T),
];

const NOT_ON_CLIENT: &[&str] = &["выгрузить", "загрузить", "загрузитьколонку"];

pub(super) struct CollObject {
    bridge: WeakShared,
    form: usize,
    types: Types,
    coll: Coll,
    shape: Shape,
}

impl CollObject {
    fn parent(&self) -> Option<i64> {
        match self.shape {
            Shape::Items(p) => p,
            _ => None,
        }
    }

    fn rows(&self, ex: &mut Execution) -> Result<Vec<i64>, CallError> {
        let b = shared(&self.bridge)?;
        let r = b
            .borrow()
            .frm(self.form)
            .coll_rows(self.coll, self.parent());
        r.map_err(|e| CallError::Exc(stop(ex, &e, false)))
    }

    fn row(&self, id: i64) -> VmValue {
        row_value(&self.bridge, self.form, self.types, self.coll, id)
    }

    fn type_idx(&self) -> TypeIdx {
        match self.shape {
            Shape::Table => self.types.coll.collection,
            Shape::Tree => self.types.coll.tree,
            Shape::Items(_) => self.types.coll.items,
        }
    }

    fn method(&self, m: MemberId) -> Option<&'static Method> {
        match own_index(m) {
            Some(i) => METHODS.get(i),
            None => {
                let name = fold_name(platform_member(self.type_idx(), m)?);
                METHODS.iter().find(|x| x.ru == &*name)
            }
        }
    }

    fn sort(&self, ex: &mut Execution, columns: &VmValue) -> CallResult<VmValue> {
        let VmValue::String(text) = columns else {
            return Err(bad_value(ex));
        };
        let Some(keys) = sort_keys(&text.to_string_lossy()) else {
            return Err(bad_value(ex));
        };
        let b = shared(&self.bridge)?;
        let known = b.borrow().frm(self.form).coll_columns(self.coll);
        let mut by = Vec::with_capacity(keys.len());
        for (name, asc) in keys {
            let Some(c) = known.iter().find(|c| named(c, &name)) else {
                return Err(CallError::Exc(
                    ex.error(HostError::text("Неизвестная колонка", "Unknown column")),
                ));
            };
            by.push((c.id.clone(), asc));
        }
        for id in self.rows(ex)? {
            receive(ex, &self.bridge, self.form, self.coll, id)?;
        }
        let done = {
            let mut b = b.borrow_mut();
            let Some((session, run, pending)) = b.form_parts(self.form) else {
                return Err(host("Форма закрыта"));
            };
            let done = session.sort_collection(run, self.coll, &by, pending);
            if done.is_ok() {
                pending.clear();
            }
            done
        };
        done.map_err(|e| CallError::Exc(stop(ex, &e.to_string(), false)))?;
        Ok(VmValue::Undefined)
    }

    fn path(&self) -> String {
        self.bridge
            .upgrade()
            .map(|b| b.borrow().frm(self.form).coll_path(self.coll))
            .unwrap_or_default()
    }

    fn place(&self, ex: &mut Execution, v: &VmValue) -> Result<usize, CallError> {
        let rows = self.rows(ex)?;
        let at = match v {
            VmValue::Object(o) => o
                .as_any()
                .downcast_ref::<RowObject>()
                .filter(|r| r.coll == self.coll)
                .and_then(|r| rows.iter().position(|x| *x == r.id)),
            other => index_of(other).filter(|i| *i < rows.len()),
        };
        at.ok_or_else(|| {
            CallError::Exc(ex.error(HostError::text(
                "Индекс находится за границами диапазона",
                "Index out of range",
            )))
        })
    }

    fn changed(&self, ex: &mut Execution, r: Result<(), String>) -> CallResult<VmValue> {
        r.map_err(|e| CallError::Exc(stop(ex, &e, false)))?;
        Ok(VmValue::Undefined)
    }

    fn column(&self, ex: &mut Execution, v: &VmValue) -> Result<usize, CallError> {
        let name = match v {
            VmValue::String(s) => s.to_string_lossy(),
            _ => return Err(host("Неверный тип параметра: ожидается имя колонки")),
        };
        let b = shared(&self.bridge)?;
        let columns = b.borrow().frm(self.form).coll_columns(self.coll);
        columns.iter().position(|c| named(c, &name)).ok_or_else(|| {
            CallError::Exc(ex.error(HostError::text(
                &format!("Колонка не найдена ({name})"),
                &format!("No column ({name})"),
            )))
        })
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn named(f: &onec_client::FormField, name: &str) -> bool {
    let n = fold_name(name);
    [f.name.as_deref(), f.name_ru.as_deref()]
        .into_iter()
        .flatten()
        .any(|x| fold_name(x) == n)
}

fn cell_vm(ex: &Execution, c: &Cell, t: Types) -> VmValue {
    match c {
        Cell::Value(v) => to_vm(ex, v, t.server),
        Cell::Raw(_) => server_value(t.server, None, "значение"),
    }
}

impl HostObject for CollObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        _ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let n = fold_name(name);
        let found = METHODS.iter().position(|x| {
            (x.ru == &*n || x.en == &*n)
                && match self.shape {
                    Shape::Table => x.table,
                    Shape::Tree => x.tree,
                    Shape::Items(_) => x.items,
                }
        });
        match found {
            Some(i) => Ok(Some(own(i))),
            None => Ok(None),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let x = self.method(m)?;
        Some(MemberKind::Method {
            is_function: x.function,
            min_args: x.min,
            max_args: Some(x.max),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let Some(x) = self.method(m) else {
            return Err(HostError::text("Метод не найден", "No method").into());
        };
        if args.len() < usize::from(x.min) {
            return Err(CallError::Exc(ex.error(HostError::text(
                "Недостаточно фактических параметров",
                "Not enough actual parameters",
            ))));
        }
        let mut vals = Vec::with_capacity(args.len());
        for a in args.iter() {
            vals.push(arg_value(ex, a)?);
        }
        let arg = |i: usize| vals.get(i).cloned().unwrap_or(VmValue::Undefined);
        if NOT_ON_CLIENT.contains(&x.ru) {
            return Err(CallError::Exc(ex.error(HostError::text(
                "Метод недоступен на клиенте",
                "The method is not available on the client",
            ))));
        }
        let b = shared(&self.bridge)?;
        let parent = self.parent();
        match x.ru {
            "количество" => Ok(number(self.rows(ex)?.len())),
            "добавить" | "вставить" => {
                let at = if x.ru == "вставить" {
                    let i = index_of(&arg(0))
                        .ok_or_else(|| host("Неверный тип параметра: ожидается индекс"))?;
                    if i > self.rows(ex)?.len() {
                        return Err(bad_value(ex));
                    }
                    Some(i)
                } else {
                    None
                };
                let r = b
                    .borrow_mut()
                    .frm_mut(self.form)
                    .coll_insert(self.coll, parent, at);
                let id = r.map_err(|e| CallError::Exc(stop(ex, &e, false)))?;
                Ok(self.row(id))
            }
            "удалить" => {
                let at = self.place(ex, &arg(0))?;
                keep_rows(&b);
                let r = b
                    .borrow_mut()
                    .frm_mut(self.form)
                    .coll_remove(self.coll, parent, at);
                self.changed(ex, r)
            }
            "очистить" => {
                keep_rows(&b);
                let r = b
                    .borrow_mut()
                    .frm_mut(self.form)
                    .coll_clear(self.coll, parent);
                self.changed(ex, r)
            }
            "сдвинуть" => {
                if !matches!(arg(0), VmValue::Number(_)) {
                    return Err(CallError::Exc(ex.error(HostError::text(
                        "Несоответствие типов (параметр номер '1')",
                        "Type mismatch (parameter number '1')",
                    ))));
                }
                let at = self.place(ex, &arg(0))?;
                let delta = match arg(1) {
                    VmValue::Number(n) => n.to_i64().ok_or_else(|| host("Неверное смещение"))?,
                    _ => return Err(host("Неверный тип параметра: ожидается смещение")),
                };
                let r = b
                    .borrow_mut()
                    .frm_mut(self.form)
                    .coll_move(self.coll, at, delta);
                self.changed(ex, r)
            }
            "индекс" => {
                let rows = self.rows(ex)?;
                let at = match arg(0) {
                    VmValue::Object(o) => o
                        .as_any()
                        .downcast_ref::<RowObject>()
                        .filter(|r| r.coll == self.coll)
                        .and_then(|r| rows.iter().position(|x| *x == r.id)),
                    _ => None,
                };
                Ok(at.map_or(VmValue::Number(Number::from_i64(-1)), number))
            }
            "получить" => {
                let rows = self.rows(ex)?;
                match index_of(&arg(0)).and_then(|i| rows.get(i)) {
                    Some(id) => Ok(self.row(*id)),
                    None => Err(CallError::Exc(ex.error(HostError::text(
                        "Индекс находится за границами диапазона",
                        "Index out of range",
                    )))),
                }
            }
            "найтипоидентификатору" => {
                let id = match from_vm(ex, &arg(0)) {
                    Ok(v) => super::items::row_id(&v),
                    Err(_) => None,
                };
                let found = id.filter(|id| b.borrow().frm(self.form).coll_contains(self.coll, *id));
                Ok(found.map_or(VmValue::Undefined, |id| self.row(id)))
            }
            "получитьэлементы" => Ok(VmValue::Object(Rc::new(CollObject {
                bridge: self.bridge.clone(),
                form: self.form,
                types: self.types,
                coll: self.coll,
                shape: Shape::Items(None),
            }))),
            "итог" => {
                let col = self.column(ex, &arg(0))?;
                let rows = self.rows(ex)?;
                let mut sum = Number::from_i64(0);
                for id in rows {
                    receive(ex, &self.bridge, self.form, self.coll, id)?;
                    let c = b.borrow().frm(self.form).coll_cell(self.coll, id, col);
                    if let Ok(Cell::Value(Value::Number(n))) = c
                        && let Some(n) = Number::parse(n.as_str())
                    {
                        sum = sum.add(&n);
                    }
                }
                Ok(VmValue::Number(sum))
            }
            "сортировать" => self.sort(ex, &arg(0)),
            "найтистроки" => {
                let Some(filter) = bsl_stdlib::structure_fields(&arg(0)) else {
                    return Err(host("Неверный тип параметра: ожидается структура"));
                };
                let columns = b.borrow().frm(self.form).coll_columns(self.coll);
                let mut keys = Vec::new();
                for (k, v) in filter {
                    let Some(ci) = columns.iter().position(|c| named(c, &k)) else {
                        return Err(CallError::Exc(ex.error(HostError::text(
                            &format!("Колонка не найдена ({k})"),
                            &format!("No column ({k})"),
                        ))));
                    };
                    keys.push((ci, v));
                }
                let mut found = Vec::new();
                for id in self.rows(ex)? {
                    receive(ex, &self.bridge, self.form, self.coll, id)?;
                    let mut all = true;
                    for (ci, v) in &keys {
                        let c = b.borrow().frm(self.form).coll_cell(self.coll, id, *ci);
                        let cv = c
                            .map(|c| cell_vm(ex, &c, self.types))
                            .unwrap_or(VmValue::Undefined);
                        if !bsl_vm::ops::equal(&cv, v) {
                            all = false;
                            break;
                        }
                    }
                    if all {
                        found.push(self.row(id));
                    }
                }
                Ok(bsl_stdlib::new_array(found))
            }
            _ => Err(CallError::Exc(stop(
                ex,
                &format!(
                    "{}.{}: not observed on the client (not implemented)",
                    self.path(),
                    capital(x.ru)
                ),
                false,
            ))),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        if self.shape == Shape::Tree {
            return Err(HostError::text(
                "Получение элемента по индексу для значения не определено",
                "Getting an item by index is not defined for the value",
            )
            .into());
        }
        let rows = self.rows(ex)?;
        match index_of(key).and_then(|i| rows.get(i)) {
            Some(id) => Ok(self.row(*id)),
            None => Err(CallError::Exc(ex.error(HostError::text(
                "Индекс находится за границами диапазона",
                "Index out of range",
            )))),
        }
    }
    fn iter_len(&self, ex: &mut Execution) -> Option<usize> {
        if self.shape == Shape::Tree {
            return None;
        }
        self.rows(ex).ok().map(|r| r.len())
    }
    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        let rows = self.rows(ex)?;
        rows.get(i)
            .map(|id| self.row(*id))
            .ok_or_else(|| HostError::text("Нет строки", "No row").into())
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(match self.shape {
            Shape::Table => "ДанныеФормыКоллекция",
            Shape::Tree => "ДанныеФормыДерево",
            Shape::Items(_) => "ДанныеФормыКоллекцияЭлементовДерева",
        })))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<CollObject>()?;
        Some(o.coll == self.coll && o.shape == self.shape)
    }
}

pub(super) struct RowObject {
    bridge: WeakShared,
    form: usize,
    types: Types,
    pub(super) coll: Coll,
    pub(super) id: i64,
    last: RefCell<Option<LastCells>>,
}

impl RowObject {
    fn type_idx(&self) -> TypeIdx {
        let tree = self
            .bridge
            .upgrade()
            .is_some_and(|b| b.borrow().frm(self.form).coll_is_tree(self.coll));
        if tree {
            self.types.coll.node
        } else {
            self.types.coll.row
        }
    }

    fn column(&self, name: &str) -> Option<usize> {
        let b = self.bridge.upgrade()?;
        let columns = b.borrow().frm(self.form).coll_columns(self.coll);
        columns.iter().position(|c| named(c, name))
    }

    fn column_of(&self, m: MemberId) -> Option<usize> {
        own_index(m).or_else(|| self.column(platform_member(self.type_idx(), m)?))
    }

    fn writable(&self, m: MemberId) -> bool {
        let field = self.column_of(m).and_then(|at| {
            let b = self.bridge.upgrade()?;
            let columns = b.borrow().frm(self.form).coll_columns(self.coll);
            columns.into_iter().nth(at)
        });
        field.is_some_and(|f| !f.read_only)
    }

    fn detached(&self, b: &Shared) -> bool {
        self.last.borrow().is_some() && !b.borrow().frm(self.form).coll_contains(self.coll, self.id)
    }

    fn gone(&self, ex: &mut Execution) -> CallError {
        CallError::Exc(ex.error(HostError::text(
            "Строка коллекции удалена",
            "The row of the collection is deleted",
        )))
    }
}

impl HostObject for RowObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let b = self
            .bridge
            .upgrade()
            .ok_or_else(|| stop(ex, "the client session is closed", false))?;
        let columns = b.borrow().frm(self.form).coll_columns(self.coll);
        match columns.iter().position(|c| named(c, name)) {
            Some(i) => Ok(Some(own(i))),
            None => {
                let path = b.borrow().frm(self.form).coll_path(self.coll);
                Err(stop(
                    ex,
                    &format!("{path}: a row has no column {name} on this client"),
                    false,
                ))
            }
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: self.writable(m),
        })
    }
    fn writes_read_only(&self, m: MemberId) -> bool {
        self.writable(m)
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let Some(at) = self.column_of(m) else {
            return Err(no_field(ex, self.type_idx(), m));
        };
        let b = shared(&self.bridge)?;
        if self.detached(&b) {
            let cell = self
                .last
                .borrow()
                .as_ref()
                .and_then(|l| l.borrow().get(at).cloned().flatten());
            return match cell {
                Some(c) => Ok(cell_vm(ex, &c, self.types)),
                None => Err(self.gone(ex)),
            };
        }
        receive(ex, &self.bridge, self.form, self.coll, self.id)?;
        let c = b.borrow().frm(self.form).coll_cell(self.coll, self.id, at);
        match c {
            Ok(c) => Ok(cell_vm(ex, &c, self.types)),
            Err(_) => Err(self.gone(ex)),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        let Some(at) = self.column_of(m) else {
            return Err(no_field(ex, self.type_idx(), m));
        };
        let b = shared(&self.bridge)?;
        if self.detached(&b) {
            let v = from_vm(ex, &v)
                .and_then(|v| b.borrow().frm(self.form).coll_value(self.coll, at, v))
                .map_err(|e| CallError::Exc(stop(ex, &e, false)))?;
            let last = self.last.borrow().clone();
            if let Some(cell) = last
                .as_ref()
                .map(|l| l.borrow_mut())
                .as_mut()
                .and_then(|l| l.get_mut(at))
            {
                *cell = Some(Cell::Value(v));
            }
            return Ok(());
        }
        if !b.borrow().frm(self.form).coll_contains(self.coll, self.id) {
            return Err(self.gone(ex));
        }
        let v = from_vm(ex, &v).map_err(|e| CallError::Exc(stop(ex, &e, false)))?;
        let r = b
            .borrow_mut()
            .frm_mut(self.form)
            .coll_set(self.coll, self.id, at, v);
        r.map_err(|e| CallError::Exc(stop(ex, &e, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let b = shared(&self.bridge)?;
        let name = platform_member(self.type_idx(), m).map(fold_name);
        match name.as_deref() {
            Some("свойство") => {
                let key = property_key(ex, args)?;
                let found = match key.and_then(|k| self.column(&k)) {
                    Some(at) => Some(self.get(ex, own(at))?),
                    None => None,
                };
                property_answer(ex, args, found)
            }
            Some("получитьидентификатор") => {
                Ok(VmValue::Number(Number::from_i64(self.id)))
            }
            Some("получитьэлементы") => Ok(VmValue::Object(Rc::new(CollObject {
                bridge: self.bridge.clone(),
                form: self.form,
                types: self.types,
                coll: self.coll,
                shape: Shape::Items(Some(self.id)),
            }))),
            Some("получитьродителя") => {
                if !b.borrow().frm(self.form).coll_contains(self.coll, self.id) {
                    return Err(self.gone(ex));
                }
                let p = b.borrow().frm(self.form).coll_parent(self.coll, self.id);
                Ok(p.map_or(VmValue::Undefined, |p| {
                    row_value(&self.bridge, self.form, self.types, self.coll, p)
                }))
            }
            _ => Err(HostError::text("Метод не найден", "No method").into()),
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("ДанныеФормыЭлементКоллекции")))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<RowObject>()?;
        Some(o.coll == self.coll && o.id == self.id)
    }
}
