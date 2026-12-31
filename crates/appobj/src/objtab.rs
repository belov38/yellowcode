use crate::Application;
use crate::model::{ObjId, ObjKind, StdAttr, TabDef};
use crate::read_budget as budget;
use crate::readtab::{TabView, column_index};
use crate::values::field::default_of;
use bsl_prim::{Number, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    ObjRef, RetainedMemory, TypeId, Value,
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::{Rc, Weak};
use std::sync::Arc;

const METHOD_BASE: u32 = 1 << 20;
const COLUMN_BASE: u32 = 1 << 21;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Count,
    Get,
    IndexOf,
    Add,
    Insert,
    Delete,
    Clear,
    Load,
    Total,
    Find,
    FindRows,
    Unload,
    UnloadColumn,
    UnloadColumns,
    LoadColumn,
    Move,
    GroupBy,
    Sort,
}

struct Method {
    ru: &'static str,
    en: &'static str,
    is_function: bool,
    min_args: u16,
    max_args: Option<u16>,
    op: Op,
}

const fn m(
    ru: &'static str,
    en: &'static str,
    is_function: bool,
    min_args: u16,
    max_args: Option<u16>,
    op: Op,
) -> Method {
    Method {
        ru,
        en,
        is_function,
        min_args,
        max_args,
        op,
    }
}

const METHODS: &[Method] = &[
    m("Количество", "Count", true, 0, Some(0), Op::Count),
    m("Получить", "Get", true, 1, Some(1), Op::Get),
    m("Индекс", "IndexOf", true, 1, Some(1), Op::IndexOf),
    m("Добавить", "Add", true, 0, Some(0), Op::Add),
    m("Вставить", "Insert", true, 1, Some(1), Op::Insert),
    m("Удалить", "Delete", false, 1, Some(1), Op::Delete),
    m("Очистить", "Clear", false, 0, Some(0), Op::Clear),
    m("Загрузить", "Load", false, 1, Some(1), Op::Load),
    m("Сдвинуть", "Move", false, 2, Some(2), Op::Move),
    m("Свернуть", "GroupBy", false, 1, Some(2), Op::GroupBy),
    m("Выгрузить", "Unload", true, 0, Some(2), Op::Unload),
    m(
        "ВыгрузитьКолонку",
        "UnloadColumn",
        true,
        1,
        None,
        Op::UnloadColumn,
    ),
    m(
        "ВыгрузитьКолонки",
        "UnloadColumns",
        true,
        0,
        Some(1),
        Op::UnloadColumns,
    ),
    m(
        "ЗагрузитьКолонку",
        "LoadColumn",
        false,
        2,
        Some(2),
        Op::LoadColumn,
    ),
    m("Найти", "Find", true, 1, Some(2), Op::Find),
    m("НайтиСтроки", "FindRows", true, 1, Some(1), Op::FindRows),
    m("Итог", "Total", true, 1, Some(1), Op::Total),
    m("Сортировать", "Sort", false, 1, Some(2), Op::Sort),
];

fn internal(text: &str) -> HostError {
    HostError::text(&format!("internal: {text}"), &format!("internal: {text}"))
}

fn off_bound() -> HostError {
    HostError::key(bsl_stdlib::bind::msg::RANGE)
}

fn foreign_line() -> HostError {
    HostError::text(
        "Недопустимое значение параметра (параметр номер '2') (Строка не принадлежит коллекции)",
        "Invalid parameter value (parameter number '2') (Row does not belong to collection)",
    )
}

fn value_mismatch(n: usize) -> HostError {
    let mut e = HostError::key(bsl_stdlib::bind::msg::VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: bsl_stdlib::bind::msg::VALUE_MISMATCH,
        args: vec![n.to_string()],
        suffix: String::new(),
    });
    e
}

pub(crate) fn not_writable(name: &str) -> HostError {
    HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
        .with_arg(name)
        .raw()
}

#[derive(Clone, Default)]
struct Edits {
    whole: bool,
    stored: usize,
    assigned: BTreeSet<u64>,
}

impl Edits {
    fn of(stored: usize) -> Edits {
        Edits {
            stored,
            ..Edits::default()
        }
    }
}

pub(crate) struct TabState {
    rows: Vec<Vec<Value>>,
    ids: Vec<u64>,
    next_id: u64,
    touched: bool,
    edits: Edits,
}

pub struct SectionState(TabState);

pub fn section_state(v: &Value) -> Option<SectionState> {
    let tab = v.as_object()?;
    let tab = tab.as_any().downcast_ref::<ObjTab>()?;
    Some(SectionState(tab.state()))
}

pub fn put_section_state(v: &Value, state: SectionState) {
    if let Some(o) = v.as_object()
        && let Some(tab) = o.as_any().downcast_ref::<ObjTab>()
    {
        tab.set_state(state.0);
    }
}

pub(crate) struct ObjTab {
    app: Arc<Application>,
    obj: ObjId,
    tab: usize,
    ty: TypeId,
    row_ty: TypeId,
    me: Weak<ObjTab>,
    rows: RefCell<Vec<Vec<Value>>>,
    ids: RefCell<Vec<u64>>,
    next_id: Cell<u64>,
    modified: Rc<Cell<bool>>,
    touched: Cell<bool>,
    edits: RefCell<Edits>,
    bytes: Cell<u64>,
}

impl ObjTab {
    pub(crate) fn new(
        app: &Arc<Application>,
        obj: ObjId,
        tab: usize,
        rows: Vec<Vec<Value>>,
        modified: Rc<Cell<bool>>,
    ) -> Result<Rc<ObjTab>, HostError> {
        let types = app
            .types()
            .ok_or_else(|| internal("the types are not registered"))?;
        let (Some(ty), Some(row_ty)) = (
            types.tabular_type(obj, tab, false),
            types.tabular_type(obj, tab, true),
        ) else {
            return Err(internal("no tabular section type"));
        };
        let n = rows.len() as u64;
        let bytes = Self::measure(&rows);
        let edits = RefCell::new(Edits::of(rows.len()));
        Ok(Rc::new_cyclic(|me| ObjTab {
            app: app.clone(),
            obj,
            tab,
            ty,
            row_ty,
            me: me.clone(),
            rows: RefCell::new(rows),
            ids: RefCell::new((1..=n).collect()),
            next_id: Cell::new(n.saturating_add(1)),
            modified,
            touched: Cell::new(false),
            edits,
            bytes: Cell::new(bytes),
        }))
    }

    fn measure(rows: &[Vec<Value>]) -> u64 {
        budget::rc_size::<ObjTab>()
            .saturating_add(budget::rc_size::<RefCell<Vec<Vec<Value>>>>())
            .saturating_add(budget::rows(rows, rows.len()))
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.bytes.get()
    }

    fn def(&self) -> Result<&TabDef, HostError> {
        self.app
            .model()
            .obj(self.obj)
            .tabular
            .get(self.tab)
            .ok_or_else(|| internal("no such section"))
    }

    fn presentation_of(&self, ex: &mut Execution, ty: TypeId) -> CallResult<Option<bsl_prim::Str>> {
        let def = self.app.model().obj(self.obj);
        if matches!(def.kind, ObjKind::DataProcessor | ObjKind::Report) {
            let lang = ex.script_variant();
            let (part, row) = if lang == bsl_vm::Lang::Ru {
                ("ТабличнаяЧасть", "Строка")
            } else {
                ("TabularSection", "Row")
            };
            let row = if ty == self.row_ty { row } else { "" };
            let tab = self.def()?;
            return Ok(Some(bsl_prim::Str::from(
                format!(
                    "{}{part}{row}.{}.{}",
                    def.kind.name(lang),
                    def.name,
                    tab.name
                )
                .as_str(),
            )));
        }
        if self.def().is_ok_and(|t| t.std_list.is_some()) {
            return Ok(Some(bsl_prim::Str::from(
                ex.runtime().types().name(ty, ex.script_variant()),
            )));
        }
        Ok(None)
    }

    fn type_name(&self) -> String {
        self.def()
            .map_or_else(|_| String::new(), |t| format!("ТабличнаяЧасть.{}", t.name))
    }

    pub(crate) fn lines(&self) -> Vec<Vec<Value>> {
        self.rows.borrow().clone()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.borrow().is_empty()
    }

    pub(crate) fn state(&self) -> TabState {
        TabState {
            rows: self.lines(),
            ids: self.ids.borrow().clone(),
            next_id: self.next_id.get(),
            touched: self.touched.get(),
            edits: self.edits.borrow().clone(),
        }
    }

    pub(crate) fn set_state(&self, state: TabState) {
        let TabState {
            rows,
            ids,
            next_id,
            touched,
            edits,
        } = state;
        self.bytes.set(Self::measure(&rows));
        *self.rows.borrow_mut() = rows;
        *self.ids.borrow_mut() = ids;
        self.next_id.set(next_id);
        self.touched.set(touched);
        *self.edits.borrow_mut() = edits;
    }

    pub(crate) fn replace(&self, rows: Vec<Vec<Value>>) {
        self.put(rows);
        self.clear_touched();
    }

    pub(crate) fn fill_from(&self, rows: Vec<Vec<Value>>) {
        self.put(rows);
        self.touched.set(true);
        self.edits.borrow_mut().whole = true;
    }

    fn put(&self, rows: Vec<Vec<Value>>) {
        let n = rows.len() as u64;
        self.bytes.set(Self::measure(&rows));
        *self.rows.borrow_mut() = rows;
        *self.ids.borrow_mut() = (1..=n).collect();
        self.next_id.set(n.saturating_add(1));
    }

    pub(crate) fn touched(&self) -> bool {
        self.touched.get()
    }

    pub(crate) fn clear_touched(&self) {
        self.touched.set(false);
        *self.edits.borrow_mut() = Edits::of(self.rows.borrow().len());
    }

    pub(crate) fn written_by_line(&self) -> Option<Vec<bool>> {
        let edits = self.edits.borrow();
        let ids = self.ids.borrow();
        if edits.whole || ids.len() < edits.stored {
            return None;
        }
        let stored = ids.iter().take(edits.stored);
        let assigned: Vec<bool> = stored.map(|id| edits.assigned.contains(id)).collect();
        let count = assigned.iter().filter(|a| **a).count();
        (count.saturating_mul(4) <= ids.len()).then_some(assigned)
    }

    fn touch(&self) {
        self.touched.set(true);
        self.modified.set(true);
    }

    fn changed(&self) {
        self.edits.borrow_mut().whole = true;
        self.touch();
    }

    fn assigned(&self, ids: impl IntoIterator<Item = u64>) {
        self.edits.borrow_mut().assigned.extend(ids);
        self.touch();
    }

    fn line_col(&self) -> Option<usize> {
        self.def()
            .ok()?
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::LineNumber))
    }

    fn renumber(&self, from: usize) {
        let Some(col) = self.line_col() else {
            return;
        };
        for (j, row) in self.rows.borrow_mut().iter_mut().enumerate().skip(from) {
            if let Some(cell) = row.get_mut(col) {
                *cell = Value::Number(Number::from_i64(i64::try_from(j + 1).unwrap_or(i64::MAX)));
            }
        }
    }

    fn position_of(&self, id: u64, hint: usize) -> Option<usize> {
        let ids = self.ids.borrow();
        if ids.get(hint) == Some(&id) {
            Some(hint)
        } else {
            ids.iter().rposition(|x| *x == id)
        }
    }

    fn row_object(&self, ex: &mut Execution, at: usize) -> CallResult<Value> {
        let id = self.ids.borrow().get(at).copied().ok_or_else(off_bound)?;
        let me = self
            .me
            .upgrade()
            .ok_or_else(|| internal("the section is gone"))?;
        budget::reserve(
            ex,
            self.bytes
                .get()
                .saturating_add(budget::rc_size::<ObjTabRow>()),
        )?;
        Ok(Value::Object(Rc::new(ObjTabRow {
            tab: me,
            id,
            hint: Cell::new(at),
        })))
    }

    fn blank_line(&self, ex: &mut Execution) -> CallResult<Vec<Value>> {
        let def = self.def()?;
        let mut line = Vec::new();
        line.try_reserve_exact(def.fields.len())
            .map_err(|_| ex.out_of_memory())?;
        for f in &def.fields {
            line.push(match f.std {
                Some(StdAttr::LineNumber) => Value::Number(Number::from_i64(0)),
                _ => default_of(&self.app, f)?,
            });
        }
        Ok(line)
    }

    fn add(&self, ex: &mut Execution, at: Option<usize>) -> CallResult<Value> {
        ex.charge(1)?;
        let cols = self.def()?.fields.len();
        let grow = budget::slots::<Vec<Value>>(1)
            .saturating_add(budget::slots::<Value>(cols))
            .saturating_add(budget::slots::<u64>(1));
        budget::reserve(
            ex,
            self.bytes
                .get()
                .saturating_add(grow)
                .saturating_add(budget::rc_size::<ObjTabRow>()),
        )?;
        let line = self.blank_line(ex)?;
        let len = self.rows.borrow().len();
        let at = at.unwrap_or(len);
        if at > len {
            return Err(off_bound().into());
        }
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        self.rows.borrow_mut().insert(at, line);
        self.ids.borrow_mut().insert(at, id);
        self.bytes.set(self.bytes.get().saturating_add(grow));
        self.renumber(at);
        if at == len {
            self.touch();
        } else {
            self.changed();
        }
        self.row_object(ex, at)
    }

    fn delete(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let arg = crate::meta::arg_value(ex, args, 0)?;
        let at = match &arg {
            Value::Number(n) => {
                usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| off_bound())?
            }
            other => {
                let row = other
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<ObjTabRow>())
                    .filter(|r| std::ptr::eq(&*r.tab, self))
                    .ok_or_else(|| crate::meta::type_mismatch(1))?;
                self.position_of(row.id, row.hint.get())
                    .ok_or_else(off_bound)?
            }
        };
        if at >= self.rows.borrow().len() {
            return Err(off_bound().into());
        }
        self.rows.borrow_mut().remove(at);
        self.ids.borrow_mut().remove(at);
        self.renumber(at);
        self.changed();
        Ok(Value::Undefined)
    }

    fn sort(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let selector = crate::meta::arg_value(ex, args, 0)?;
        let Value::String(selector) = selector else {
            return Err(crate::meta::type_mismatch(1).into());
        };
        if args.len() > 1 {
            let compare = crate::meta::arg_value(ex, args, 1)?;
            let compare_values = compare.as_object().is_some()
                && ex
                    .runtime()
                    .types()
                    .name(compare.type_id(), bsl_vm::Lang::Ru)
                    == "СравнениеЗначений";
            if !matches!(compare, Value::Undefined) && !compare_values {
                return Err(crate::meta::type_mismatch(2).into());
            }
        }
        let def = self.def()?;
        let is_space = |u: &u16| char::from_u32(u32::from(*u)).is_some_and(char::is_whitespace);
        let mut columns: Vec<(usize, bool)> = Vec::new();
        let mut line_number = false;
        for piece in selector.units().split(|u| *u == u16::from(b',')) {
            if piece.is_empty() {
                continue;
            }
            let start = piece.iter().position(|u| !is_space(u));
            let end = piece.iter().rposition(|u| !is_space(u));
            let (Some(start), Some(end)) = (start, end) else {
                return Err(value_mismatch(1).into());
            };
            let mut words = piece
                .get(start..=end)
                .unwrap_or_default()
                .split(|u| *u == 0x20)
                .filter(|w| !w.is_empty());
            let name = words
                .next()
                .map(|w| bsl_prim::Str::from_units(w).to_string_lossy())
                .unwrap_or_default();
            let desc = words.next().is_some_and(|w| {
                matches!(
                    fold_name(&bsl_prim::Str::from_units(w).to_string_lossy()).as_str(),
                    "убыв" | "desc"
                )
            });
            if words.next().is_some() {
                return Err(value_mismatch(1).into());
            }
            let folded = fold_name(&name);
            if folded == fold_name("НомерСтроки") || folded == fold_name("LineNumber") {
                line_number = true;
                continue;
            }
            let col = def
                .fields
                .iter()
                .position(|f| f.std.is_none() && fold_name(&f.name) == folded)
                .ok_or_else(|| HostError::key("core85:IDS_VT_COLUMNCODE_ERROR"))?;
            columns.push((col, desc));
        }
        if columns.is_empty() {
            if line_number {
                return Err(value_mismatch(1).into());
            }
            return Ok(Value::Undefined);
        }
        let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let table_columns = ex.get_member(&table, "Колонки")?;
        for i in 0..=columns.len() {
            ex.call_method(
                &table_columns,
                "Добавить",
                &mut [Arg::Val(Value::from(format!("К{i}").as_str()))],
                false,
            )?;
        }
        let items: Vec<(Vec<Value>, u64)> = {
            let rows = self.rows.borrow();
            let ids = self.ids.borrow();
            rows.iter().cloned().zip(ids.iter().copied()).collect()
        };
        for (at, (row, _)) in items.iter().enumerate() {
            let line = ex.call_method(&table, "Добавить", &mut [], true)?;
            for (k, (c, _)) in columns.iter().enumerate() {
                let v = row.get(*c).cloned().unwrap_or(Value::Undefined);
                ex.set_member(&line, &format!("К{k}"), v)?;
            }
            let place = Value::Number(Number::from_i64(i64::try_from(at).unwrap_or(i64::MAX)));
            ex.set_member(&line, &format!("К{}", columns.len()), place)?;
        }
        let order: Vec<String> = columns
            .iter()
            .enumerate()
            .map(|(k, (_, desc))| format!("К{k}{}", if *desc { " Убыв" } else { "" }))
            .collect();
        ex.call_method(
            &table,
            "Сортировать",
            &mut [Arg::Val(Value::from(order.join(",").as_str()))],
            false,
        )?;
        let places = ex.call_method(
            &table,
            "ВыгрузитьКолонку",
            &mut [Arg::Val(Value::from(
                format!("К{}", columns.len()).as_str(),
            ))],
            true,
        )?;
        let places =
            bsl_stdlib::array_items(&places).ok_or_else(|| internal("the column of the places"))?;
        let mut sorted = Vec::with_capacity(items.len());
        for p in places {
            let Value::Number(n) = p else {
                return Err(internal("a place of a line").into());
            };
            let at = usize::try_from(n.trunc_to_i64_saturating())
                .map_err(|_| internal("a place of a line"))?;
            sorted.push(
                items
                    .get(at)
                    .cloned()
                    .ok_or_else(|| internal("a place of a line"))?,
            );
        }
        let items = sorted;
        let (rows, ids): (Vec<_>, Vec<_>) = items.into_iter().unzip();
        *self.rows.borrow_mut() = rows;
        *self.ids.borrow_mut() = ids;
        self.renumber(0);
        self.changed();
        Ok(Value::Undefined)
    }

    fn load_column(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let source = crate::meta::arg_value(ex, args, 0)?;
        let plain = platform_catalog::catalog()
            .find_type("Массив")
            .is_some_and(|t| source.type_id() == TypeId::of_catalog(t));
        let items = plain
            .then(|| bsl_stdlib::array_items(&source))
            .flatten()
            .ok_or_else(|| crate::meta::type_mismatch(1))?;
        let def = self.def()?;
        let col = match crate::meta::arg_value(ex, args, 1)? {
            Value::String(name) => column_index(def, &name.to_string_lossy()),
            Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating())
                .ok()
                .and_then(|i| {
                    (0..def.fields.len())
                        .filter(|c| Some(*c) != self.line_col())
                        .nth(i)
                }),
            _ => None,
        }
        .filter(|c| Some(*c) != self.line_col());
        let Some((col, field)) = col.and_then(|c| Some((c, def.fields.get(c)?))) else {
            return Err(HostError::text(
                "Недопустимое значение параметра (параметр номер '2') (Колонка не принадлежит коллекции)",
                "Invalid parameter value (parameter number '2') (Column does not belong to collection)",
            )
            .into());
        };
        let count = self.rows.borrow().len().min(items.len());
        let mut cast = Vec::with_capacity(count);
        let mut live = self.bytes.get();
        for v in items.into_iter().take(count) {
            ex.charge(1)?;
            let v = crate::values::typedesc::cast_to_field(&self.app, ex, field, v)?;
            live = live.saturating_add(budget::value_heap(&v));
            budget::reserve(ex, live)?;
            cast.push(v);
        }
        if count == 0 {
            return Ok(Value::Undefined);
        }
        for (row, v) in self.rows.borrow_mut().iter_mut().zip(cast) {
            if let Some(cell) = row.get_mut(col) {
                *cell = v;
            }
        }
        self.bytes.set(Self::measure(&self.rows.borrow()));
        self.changed();
        Ok(Value::Undefined)
    }

    fn shift(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let line = crate::meta::arg_value(ex, args, 0)?;
        let len = self.rows.borrow().len();
        let from = match &line {
            Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating())
                .ok()
                .filter(|at| *at < len)
                .ok_or_else(off_bound)?,
            other => {
                let row = other
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<ObjTabRow>())
                    .ok_or_else(|| crate::meta::type_mismatch(1))?;
                Some(row)
                    .filter(|r| std::ptr::eq(&*r.tab, self))
                    .and_then(|r| self.position_of(r.id, r.hint.get()))
                    .ok_or_else(foreign_line)?
            }
        };
        if matches!(crate::meta::arg_value(ex, args, 1)?, Value::Undefined) {
            return Err(crate::meta::type_mismatch(2).into());
        }
        let offset = bsl_stdlib::bind::arg_i64(ex, args.get(1), 2)?;
        let to = i64::try_from(from)
            .ok()
            .and_then(|at| at.checked_add(offset))
            .and_then(|at| usize::try_from(at).ok())
            .filter(|at| *at < len)
            .ok_or_else(|| HostError::key(bsl_stdlib::bind::msg::BAD_OFFSET))?;
        if from == to {
            return Ok(Value::Undefined);
        }
        ex.charge(len as u64)?;
        {
            let mut rows = self.rows.borrow_mut();
            let mut ids = self.ids.borrow_mut();
            let row = rows.remove(from);
            rows.insert(to, row);
            let id = ids.remove(from);
            ids.insert(to, id);
        }
        self.renumber(from.min(to));
        self.changed();
        Ok(Value::Undefined)
    }

    fn group(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let keys = self.group_columns(ex, args, 0)?;
        let sums = self.group_columns(ex, args, 1)?;
        let def = self.def()?;
        if let Some(both) = keys.iter().find(|k| sums.contains(k)) {
            let name = def.fields.get(*both).map_or("", |f| f.name.as_str());
            return Err(HostError::text(
                &format!(
                    "Колонка \"{name}\" не может одновременно быть колонкой группировки и колонкой суммирования"
                ),
                &format!("Column \"{name}\" cannot be both grouping column and summation column"),
            )
            .into());
        }
        let source: Vec<(Vec<Value>, u64)> = {
            let rows = self.rows.borrow();
            let ids = self.ids.borrow();
            rows.iter().cloned().zip(ids.iter().copied()).collect()
        };
        let columns: Vec<usize> = keys.iter().chain(&sums).copied().collect();
        let cells = (source.len() as u64).saturating_mul(columns.len() as u64);
        budget::reserve(
            ex,
            self.bytes
                .get()
                .saturating_mul(2)
                .saturating_add(cells.saturating_mul(128)),
        )?;
        let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let table_columns = ex.get_member(&table, "Колонки")?;
        let names: Vec<String> = (0..columns.len()).map(|i| format!("К{i}")).collect();
        for name in &names {
            ex.call_method(
                &table_columns,
                "Добавить",
                &mut [Arg::Val(Value::from(name.as_str()))],
                false,
            )?;
        }
        for (row, _) in &source {
            ex.charge(1)?;
            let line = ex.call_method(&table, "Добавить", &mut [], true)?;
            for (i, at) in columns.iter().enumerate() {
                let key = Value::from(i64::try_from(i).unwrap_or(i64::MAX));
                ex.index_set(
                    &line,
                    &key,
                    row.get(*at).cloned().unwrap_or(Value::Undefined),
                )?;
            }
        }
        let (by, of) = names.split_at(keys.len());
        ex.call_method(
            &table,
            "Свернуть",
            &mut [
                Arg::Val(Value::from(by.join(",").as_str())),
                Arg::Val(Value::from(of.join(",").as_str())),
            ],
            false,
        )?;
        let count = match ex.call_method(&table, "Количество", &mut [], true)? {
            Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating()).unwrap_or(0),
            _ => return Err(internal("a count that is not a number").into()),
        };
        let kept: Vec<usize> = sums
            .iter()
            .copied()
            .filter(|c| {
                source
                    .iter()
                    .any(|(row, _)| !matches!(row.get(*c), Some(Value::Number(_)) | None))
            })
            .collect();
        if count < source.len()
            && let Some(f) = kept.first().and_then(|c| def.fields.get(*c))
        {
            return Err(HostError::not_implemented(
                &format!("ТабличнаяЧасть.{}", def.name),
                &format!("Свернуть: сумма значений не типа Число, колонка {}", f.name),
            )
            .into());
        }
        let mut rows = Vec::with_capacity(count);
        let mut ids = Vec::with_capacity(count);
        let mut lines = source.iter();
        for n in 0..count {
            let at = Value::from(i64::try_from(n).unwrap_or(i64::MAX));
            let grouped = ex.index_get(&table, &at)?;
            let mut row = self.blank_line(ex)?;
            for (i, at) in columns.iter().enumerate() {
                let key = Value::from(i64::try_from(i).unwrap_or(i64::MAX));
                let value = ex.index_get(&grouped, &key)?;
                let Some(f) = def.fields.get(*at) else {
                    continue;
                };
                let cast = crate::values::typedesc::cast_to_field(&self.app, ex, f, value)?;
                if let Some(cell) = row.get_mut(*at) {
                    *cell = cast;
                }
            }
            let first = lines
                .find(|(line, _)| {
                    keys.iter().all(|k| match (line.get(*k), row.get(*k)) {
                        (Some(a), Some(b)) => bsl_vm::ops::equal(a, b),
                        _ => false,
                    })
                })
                .ok_or_else(|| internal("a group without its first line"))?;
            for c in &kept {
                if let (Some(cell), Some(v)) = (row.get_mut(*c), first.0.get(*c)) {
                    *cell = v.clone();
                }
            }
            ids.push(first.1);
            rows.push(row);
        }
        self.bytes.set(Self::measure(&rows));
        *self.rows.borrow_mut() = rows;
        *self.ids.borrow_mut() = ids;
        self.renumber(0);
        self.changed();
        Ok(Value::Undefined)
    }

    fn group_columns(&self, ex: &mut Execution, args: &[Arg], n: usize) -> CallResult<Vec<usize>> {
        let list = match crate::meta::arg_value(ex, args, n)? {
            Value::Undefined => return Ok(Vec::new()),
            Value::String(s) if s.is_empty() => return Ok(Vec::new()),
            other => other,
        };
        let columns = {
            let rows = self.rows.borrow();
            TabView {
                app: &self.app,
                obj: self.obj,
                tab: self.tab,
                rows: rows.as_slice(),
                bytes: self.bytes.get(),
            }
            .listed_columns(ex, list)?
        };
        if self.line_col().is_some_and(|c| columns.contains(&c)) {
            return Err(HostError::text(
                "Использование колонки НомерСтроки в данной операции недопустимо",
                "The LineNumber column cannot be used in this operation",
            )
            .into());
        }
        Ok(columns)
    }

    fn load(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let source = crate::meta::arg_value(ex, args, 0)?;
        let table = source
            .as_object()
            .and_then(|o| {
                o.as_any()
                    .downcast_ref::<bsl_stdlib::collections::ValueTable>()
            })
            .ok_or_else(|| crate::meta::type_mismatch(1))?;
        let columns = table.columns(ex)?;
        let names = column_names(ex, &columns)?;
        let def = self.def()?;
        let mut map: Vec<(usize, usize)> = Vec::new();
        for (i, f) in def.fields.iter().enumerate() {
            if f.std == Some(StdAttr::LineNumber) {
                continue;
            }
            let wanted = fold_name(&f.name);
            if let Some(at) = names.iter().position(|n| fold_name(n) == wanted) {
                map.push((i, at));
            }
        }
        let count = table.rows(ex)?.len();
        let mut lines = Vec::new();
        let mut live = self.bytes.get();
        for r in 0..count {
            ex.charge(1)?;
            let mut line = self.blank_line(ex)?;
            for &(ours, theirs) in &map {
                let value = table.cell(ex, r, theirs)?;
                let Some(f) = def.fields.get(ours) else {
                    continue;
                };
                let cast = crate::values::typedesc::cast_to_field(&self.app, ex, f, value)?;
                live = live.saturating_add(budget::value_heap(&cast));
                budget::reserve(ex, live)?;
                if let Some(cell) = line.get_mut(ours) {
                    *cell = cast;
                }
            }
            live = live.saturating_add(budget::slots::<Value>(line.len()));
            lines.push(line);
        }
        self.put(lines);
        self.renumber(0);
        self.changed();
        Ok(Value::Undefined)
    }

    fn view_call(&self, op: Op, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let found = {
            let rows = self.rows.borrow();
            let view = TabView {
                app: &self.app,
                obj: self.obj,
                tab: self.tab,
                rows: rows.as_slice(),
                bytes: self.bytes.get(),
            };
            match op {
                Op::Total => return view.total(ex, args),
                Op::Unload => return view.unload(ex, args),
                Op::UnloadColumn => return view.unload_column(ex, args),
                Op::UnloadColumns => return view.unload_columns(ex, args),
                _ => view.find_index(ex, args)?,
            }
        };
        match found {
            Some(at) => self.row_object(ex, at),
            None => Ok(Value::Undefined),
        }
    }
}

fn column_names(ex: &mut Execution, columns: &Value) -> CallResult<Vec<String>> {
    let Some(collection) = columns.as_object() else {
        return Err(internal("the columns of a table are not an object").into());
    };
    let count = collection.iter_len(ex).unwrap_or(0);
    let mut names = Vec::new();
    for i in 0..count {
        let column = collection.iter_get(ex, i)?;
        let name = ex.get_member(&column, "Имя").map_err(CallError::Exc)?;
        names.push(match name {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        });
    }
    Ok(names)
}

fn visit_lines(
    rows: &[Vec<Value>],
    capacity: usize,
    visit: &mut dyn RetainedMemory,
) -> Result<(), Exception> {
    if capacity != 0 {
        visit.allocation(
            rows.as_ptr() as usize,
            budget::slots::<Vec<Value>>(capacity),
        )?;
    }
    for row in rows {
        visit.work(1)?;
        if row.capacity() != 0
            && visit.allocation(
                row.as_ptr() as usize,
                budget::slots::<Value>(row.capacity()),
            )?
        {
            for value in row {
                visit.value(value)?;
            }
        }
    }
    Ok(())
}

fn index_arg(args: &[Arg], ex: &mut Execution) -> CallResult<usize> {
    let v = crate::meta::arg_value(ex, args, 0)?;
    let Value::Number(n) = &v else {
        return Err(crate::meta::type_mismatch(1).into());
    };
    usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| off_bound().into())
}

impl HostObject for ObjTab {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        let rows = self.rows.borrow();
        visit_lines(&rows, rows.capacity(), visit)?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        self.presentation_of(ex, self.ty)
    }

    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(internal("a tabular section has no properties").into())
    }

    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(internal("a tabular section has no properties").into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some(method) =
            m.0.checked_sub(METHOD_BASE)
                .and_then(|i| METHODS.get(i as usize))
        else {
            return Err(internal("unknown method of a tabular section").into());
        };
        match method.op {
            Op::Count => Ok(Value::from(
                i64::try_from(self.rows.borrow().len()).unwrap_or(i64::MAX),
            )),
            Op::Get => {
                let i = index_arg(args, ex)?;
                self.row_object(ex, i)
            }
            Op::IndexOf => {
                let v = crate::meta::arg_value(ex, args, 0)?;
                let at = v
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<ObjTabRow>())
                    .filter(|r| std::ptr::eq(&*r.tab, self))
                    .and_then(|r| self.position_of(r.id, r.hint.get()))
                    .map_or(-1, |at| i64::try_from(at).unwrap_or(-1));
                Ok(Value::from(at))
            }
            Op::Add => self.add(ex, None),
            Op::Insert => {
                let at = index_arg(args, ex)?;
                self.add(ex, Some(at))
            }
            Op::Delete => self.delete(ex, args),
            Op::Clear => {
                self.rows.borrow_mut().clear();
                self.ids.borrow_mut().clear();
                self.bytes.set(Self::measure(&[]));
                self.changed();
                Ok(Value::Undefined)
            }
            Op::Load => self.load(ex, args),
            Op::Sort => self.sort(ex, args),
            Op::Total | Op::Find | Op::Unload | Op::UnloadColumn | Op::UnloadColumns => {
                self.view_call(method.op, ex, args)
            }
            Op::FindRows => {
                let found = {
                    let rows = self.rows.borrow();
                    TabView {
                        app: &self.app,
                        obj: self.obj,
                        tab: self.tab,
                        rows: rows.as_slice(),
                        bytes: self.bytes.get(),
                    }
                    .find_rows(ex, args)?
                };
                budget::reserve(
                    ex,
                    self.bytes.get().saturating_add(
                        (found.len() as u64)
                            .saturating_mul(budget::rc_size::<ObjTabRow>().saturating_add(64)),
                    ),
                )?;
                let mut lines = Vec::with_capacity(found.len());
                for at in found {
                    lines.push(self.row_object(ex, at)?);
                }
                Ok(bsl_stdlib::new_array(lines))
            }
            Op::LoadColumn => self.load_column(ex, args),
            Op::Move => self.shift(ex, args),
            Op::GroupBy => self.group(ex, args),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = fold_name(name);
        METHODS
            .iter()
            .position(|x| fold_name(x.ru) == n || fold_name(x.en) == n)
            .and_then(|i| u32::try_from(i).ok())
            .map(|i| MemberId(METHOD_BASE + i))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let x = METHODS.get(m.0.checked_sub(METHOD_BASE)? as usize)?;
        Some(MemberKind::Method {
            is_function: x.is_function,
            min_args: x.min_args,
            max_args: x.max_args,
        })
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.rows.borrow().len())
    }

    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.row_object(ex, i)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let Value::Number(n) = key else {
            return Err(crate::meta::type_mismatch(1).into());
        };
        let i = usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| off_bound())?;
        self.row_object(ex, i)
    }

    fn index_set(&self, _: &mut Execution, _: &Value, _: Value) -> CallResult<()> {
        Err(not_writable(&self.type_name()).into())
    }
}

pub(crate) struct ObjTabRow {
    tab: Rc<ObjTab>,
    id: u64,
    hint: Cell<usize>,
}

impl ObjTabRow {
    fn at(&self) -> Result<usize, HostError> {
        let at = self
            .tab
            .position_of(self.id, self.hint.get())
            .ok_or_else(off_bound)?;
        self.hint.set(at);
        Ok(at)
    }

    fn column(&self, ex: &Execution, m: MemberId) -> Result<usize, HostError> {
        let own = if m.0 >= COLUMN_BASE {
            Some(m)
        } else {
            ex.runtime()
                .types()
                .app_type(self.tab.row_ty)
                .and_then(|t| t.template)
                .and_then(|t| crate::meta::member_name(platform_catalog::catalog(), t, m))
                .and_then(|(method, ru, _)| (!method).then(|| self.find_member(ru)).flatten())
        };
        own.and_then(|m| m.0.checked_sub(COLUMN_BASE))
            .map(|i| i as usize)
            .ok_or_else(|| internal("no such column"))
    }
}

impl ObjTabRow {
    fn indexed(&self, key: &Value) -> Result<MemberId, HostError> {
        let refuse = |what: &str| {
            HostError::not_implemented(&format!("{}.Строка", self.tab.type_name()), what)
        };
        let Value::String(name) = key else {
            return Err(refuse("[ключ не строка]"));
        };
        let name = name.to_string_lossy();
        self.find_member(&name)
            .ok_or_else(|| refuse(&format!("[{name}]")))
    }
}

pub(crate) fn is_deleted_line(v: &Value) -> bool {
    v.as_object()
        .and_then(|o| {
            o.as_any()
                .downcast_ref::<ObjTabRow>()
                .map(|r| r.at().is_err())
        })
        .unwrap_or(false)
}

impl HostObject for ObjTabRow {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        let tab: ObjRef = self.tab.clone();
        visit.value(&Value::Object(tab))?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        self.tab.row_ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        self.tab.presentation_of(ex, self.tab.row_ty)
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let col = self.column(ex, m)?;
        let at = self.at()?;
        let rows = self.tab.rows.borrow();
        let value = rows
            .get(at)
            .and_then(|r| r.get(col))
            .ok_or_else(|| internal("no such column"))?;
        budget::reserve(
            ex,
            self.tab
                .bytes
                .get()
                .saturating_add(budget::value_heap(value)),
        )?;
        Ok(value.clone())
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let col = self.column(ex, m)?;
        let def = self.tab.def()?;
        let f = def
            .fields
            .get(col)
            .ok_or_else(|| internal("no such column"))?;
        if f.std == Some(StdAttr::LineNumber) {
            return Err(not_writable(&f.name).into());
        }
        let at = self.at()?;
        let cast = crate::values::typedesc::cast_to_field(&self.tab.app, ex, f, v)?;
        let grow = budget::value_heap(&cast);
        budget::reserve(ex, self.tab.bytes.get().saturating_add(grow))?;
        {
            let mut rows = self.tab.rows.borrow_mut();
            let cell = rows
                .get_mut(at)
                .and_then(|r| r.get_mut(col))
                .ok_or_else(|| internal("no such column"))?;
            let old = budget::value_heap(cell);
            *cell = cast;
            self.tab.bytes.set(
                self.tab
                    .bytes
                    .get()
                    .saturating_sub(old)
                    .saturating_add(grow),
            );
        }
        self.tab.assigned([self.id]);
        Ok(())
    }

    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(internal("a row has no methods").into())
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let m = self.indexed(key)?;
        self.get(ex, m)
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let m = self.indexed(key)?;
        self.set(ex, m, v)
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let def = self.tab.def().ok()?;
        column_index(def, name)
            .and_then(|i| u32::try_from(i).ok())
            .map(|i| MemberId(COLUMN_BASE + i))
    }

    fn property_names(
        &self,
        ex: &mut Execution,
        retained: u64,
    ) -> CallResult<Option<Vec<bsl_prim::Str>>> {
        let def = self.tab.def()?;
        ex.charge(def.fields.len() as u64)?;
        let bytes = def.fields.iter().fold(0u64, |n, f| {
            n.saturating_add((f.name.len() as u64).saturating_mul(2).saturating_add(64))
        });
        budget::reserve(ex, retained.saturating_add(bytes))?;
        Ok(Some(
            def.fields
                .iter()
                .map(|f| bsl_prim::Str::from(f.name.as_str()))
                .collect(),
        ))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let col = m.0.checked_sub(COLUMN_BASE)? as usize;
        let f = self.tab.def().ok()?.fields.get(col)?;
        Some(MemberKind::Property {
            readable: true,
            writable: f.std != Some(StdAttr::LineNumber),
        })
    }
}
