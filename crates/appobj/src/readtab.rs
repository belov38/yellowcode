use crate::Application;
use crate::model::{FieldDef, ObjId, StdAttr, TabDef, TypeAtom, TypeSet};
use crate::read::read_tabular;
use crate::row_filter::{self, same_value};
use crate::values::refs::RefValue;
use bsl_prim::{Number, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Category, CategorySet, Execution, HostError, HostObject, MemberId,
    MemberKind, TypeId, Value,
};
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

type SetColumns = HashMap<usize, bsl_stdlib::TypeDescription>;
pub(crate) type SectionTypes = Mutex<HashMap<(ObjId, usize), Arc<SetColumns>>>;

const METHOD_BASE: u32 = 1 << 20;
const COLUMN_BASE: u32 = 1 << 21;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Count,
    Get,
    IndexOf,
    Write,
    Total,
    Find,
    Unload,
    UnloadColumn,
    UnloadColumns,
    FindRows,
    Later,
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
    m("Добавить", "Add", true, 0, Some(0), Op::Write),
    m("Вставить", "Insert", true, 1, Some(1), Op::Write),
    m("Удалить", "Delete", false, 1, Some(1), Op::Write),
    m("Очистить", "Clear", false, 0, Some(0), Op::Write),
    m("Загрузить", "Load", false, 1, Some(1), Op::Write),
    m("Сдвинуть", "Move", false, 2, Some(2), Op::Write),
    m("Свернуть", "GroupBy", false, 1, Some(2), Op::Write),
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
        Op::Write,
    ),
    m("Найти", "Find", true, 1, Some(2), Op::Find),
    m("НайтиСтроки", "FindRows", true, 1, Some(1), Op::FindRows),
    m("Итог", "Total", true, 1, Some(1), Op::Total),
    m("Сортировать", "Sort", false, 0, None, Op::Later),
];

fn read_only() -> HostError {
    let mut e = HostError::text(
        "Объект недоступен для изменения.",
        "Object is not available for modification.",
    );
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::ScriptRuntimeError,
        Category::ScriptUseError,
    ]));
    e
}

fn off_bound() -> HostError {
    HostError::key(bsl_stdlib::bind::msg::RANGE)
}

fn blank(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' ')
}

fn is_line_number(name: &str) -> bool {
    fold_name(name) == fold_name(StdAttr::LineNumber.names().0)
}

fn no_column() -> HostError {
    HostError::text(
        "Недопустимое значение параметра (параметр номер '1') (Колонка не принадлежит коллекции)",
        "Invalid parameter value (parameter number '1') (Column does not belong to collection)",
    )
}

fn may_be_number(cell: &Value) -> bool {
    matches!(cell, Value::String(s) if s.to_string_lossy().chars().any(char::is_numeric))
}

pub(crate) fn tabular_value(
    ex: &mut Execution,
    app: &Arc<Application>,
    r: RefValue,
    tab: usize,
) -> CallResult<Value> {
    tabular_value_with_live(ex, app, r, tab, 0)
}

pub(crate) fn tabular_value_with_live(
    ex: &mut Execution,
    app: &Arc<Application>,
    r: RefValue,
    tab: usize,
    live: u64,
) -> CallResult<Value> {
    let wrapper =
        crate::read_budget::rc_size::<ReadTab>() + crate::read_budget::rc_size::<Vec<Vec<Value>>>();
    crate::read_budget::reserve(ex, live.saturating_add(wrapper))?;
    let rows = Rc::new(read_tabular(ex, app, r, tab, live.saturating_add(wrapper))?);
    let bytes = wrapper.saturating_add(crate::read_budget::rows(&rows, rows.capacity()));
    let types = app
        .types()
        .ok_or_else(|| internal("the types are not registered"))?;
    let (Some(ty), Some(row_ty)) = (
        types.tabular_type(r.obj, tab, false),
        types.tabular_type(r.obj, tab, true),
    ) else {
        return Err(internal("no tabular section type").into());
    };
    Ok(Value::Object(Rc::new(ReadTab {
        app: app.clone(),
        obj: r.obj,
        tab,
        ty,
        row_ty,
        rows,
        bytes,
    })))
}

fn internal(text: &str) -> HostError {
    HostError::text(&format!("internal: {text}"), &format!("internal: {text}"))
}

struct ReadTab {
    app: Arc<Application>,
    obj: ObjId,
    tab: usize,
    ty: TypeId,
    row_ty: TypeId,
    rows: Rc<Vec<Vec<Value>>>,
    bytes: u64,
}

pub(crate) fn is_section(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.as_any().is::<ReadTab>())
}

impl ReadTab {
    fn def(&self) -> Option<&TabDef> {
        self.app.model().obj(self.obj).tabular.get(self.tab)
    }

    fn row(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.rows.get(i).ok_or_else(off_bound)?;
        crate::read_budget::reserve(
            ex,
            self.bytes
                .saturating_add(crate::read_budget::rc_size::<ReadTabRow>()),
        )?;
        Ok(Value::Object(Rc::new(ReadTabRow {
            app: self.app.clone(),
            obj: self.obj,
            tab: self.tab,
            ty: self.row_ty,
            rows: self.rows.clone(),
            at: i,
            bytes: self.bytes,
        })))
    }

    fn type_name(&self) -> String {
        self.def()
            .map_or_else(String::new, |t| format!("ТабличнаяЧасть.{}", t.name))
    }

    fn view(&self) -> TabView<'_> {
        TabView {
            app: &self.app,
            obj: self.obj,
            tab: self.tab,
            rows: &self.rows,
            bytes: self.bytes,
        }
    }

    fn total(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        self.view().total(ex, args)
    }

    fn find(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        match self.view().find_index(ex, args)? {
            Some(i) => self.row(ex, i),
            None => Ok(Value::Undefined),
        }
    }

    fn unload(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        self.view().unload(ex, args)
    }
}

pub(crate) struct TabView<'a> {
    pub app: &'a Arc<Application>,
    pub obj: ObjId,
    pub tab: usize,
    pub rows: &'a [Vec<Value>],
    pub bytes: u64,
}

impl TabView<'_> {
    fn def(&self) -> Option<&TabDef> {
        self.app.model().obj(self.obj).tabular.get(self.tab)
    }

    fn type_name(&self) -> String {
        self.def()
            .map_or_else(String::new, |t| format!("ТабличнаяЧасть.{}", t.name))
    }

    fn refuse(&self, method: &str, form: &str) -> HostError {
        HostError::not_implemented(&self.type_name(), &format!("{method}: {form}"))
    }

    fn set_columns(&self, ex: &mut Execution) -> CallResult<Arc<SetColumns>> {
        let key = (self.obj, self.tab);
        let kept = || {
            self.app
                .section_types
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        };
        if let Some(found) = kept().get(&key) {
            return Ok(found.clone());
        }
        let model = self.app.model();
        let (object, def) = (model.obj(self.obj).md, self.def());
        let section = model
            .config
            .objects
            .iter()
            .find(|o| o.id == object)
            .and_then(|o| o.children.iter().find(|c| Some(c.id) == def.map(|t| t.md)));
        let mut columns = SetColumns::new();
        for (at, f) in def.iter().flat_map(|t| t.fields.iter().enumerate()) {
            let route_point = |a: &TypeAtom| matches!(a, TypeAtom::Platform(n) if n == "BusinessProcessRoutePointRef");
            if f.std.is_some() || f.types.atoms.is_empty() || f.types.atoms.iter().any(route_point)
            {
                continue;
            }
            let Some(td) = section
                .and_then(|t| t.children.iter().find(|c| Some(c.id) == f.md))
                .and_then(|c| c.type_desc())
                .filter(|td| td.types.iter().any(|t| t.set))
            else {
                continue;
            };
            match crate::values::typedesc::metadata_description(self.app, ex, td) {
                Ok(description) => {
                    columns.insert(at, description);
                }
                Err(CallError::Host(_)) => {}
                Err(e) => return Err(e),
            }
        }
        let columns = Arc::new(columns);
        kept().insert(key, columns.clone());
        Ok(columns)
    }

    fn atoms(&self, at: usize) -> &[TypeAtom] {
        self.def()
            .and_then(|def| def.fields.get(at))
            .map_or(&[], |f| f.types.atoms.as_slice())
    }

    fn attributes(&self) -> impl Iterator<Item = usize> {
        self.def().into_iter().flat_map(|def| {
            def.fields
                .iter()
                .enumerate()
                .filter(|(_, f)| f.std != Some(StdAttr::LineNumber))
                .map(|(i, _)| i)
        })
    }

    fn column(&self, method: &str, name: &str) -> Result<usize, HostError> {
        let def = self.def().ok_or_else(|| internal("no such section"))?;
        match column_index(def, name) {
            Some(i)
                if def
                    .fields
                    .get(i)
                    .is_some_and(|f| f.std != Some(StdAttr::LineNumber)) =>
            {
                Ok(i)
            }
            Some(_) => Err(self.refuse(method, "колонка НомерСтроки")),
            None => Err(self.refuse(method, "колонка не найдена")),
        }
    }

    pub(crate) fn unload_column(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let at = match crate::meta::arg_value(ex, args, 0)? {
            Value::String(name) => self.column("ВыгрузитьКолонку", &name.to_string_lossy())?,
            _ => {
                return Err(self
                    .refuse("ВыгрузитьКолонку", "колонка задана не именем")
                    .into());
            }
        };
        ex.charge(self.rows.len() as u64)?;
        let values: Vec<Value> = self
            .rows
            .iter()
            .map(|row| row.get(at).cloned().unwrap_or(Value::Undefined))
            .collect();
        let bytes = values.iter().fold(
            crate::read_budget::slots::<Value>(values.len()).saturating_add(256),
            |n, v| n.saturating_add(crate::read_budget::value_heap(v)),
        );
        crate::read_budget::reserve(ex, bytes)?;
        Ok(bsl_stdlib::new_array(values))
    }

    pub(crate) fn unload_columns(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let list = crate::meta::arg_value(ex, args, 0)?;
        self.unload(
            ex,
            &[Arg::Val(bsl_stdlib::new_array(Vec::new())), Arg::Val(list)],
        )
    }

    pub(crate) fn total(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let at = match crate::meta::arg_value(ex, args, 0)? {
            Value::String(name) => {
                let name = name.to_string_lossy();
                let known = self.def().and_then(|def| column_index(def, &name));
                if !name.is_empty() && (known.is_none() || is_line_number(&name)) {
                    return Err(no_column().into());
                }
                self.column("Итог", &name)?
            }
            Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating())
                .ok()
                .filter(|_| n.is_integer())
                .and_then(|i| self.attributes().nth(i))
                .ok_or_else(|| self.refuse("Итог", "колонка задана не именем"))?,
            _ => return Err(self.refuse("Итог", "колонка задана не именем").into()),
        };
        ex.charge(self.rows.len() as u64)?;
        let cells = self.rows.iter().filter_map(|row| row.get(at));
        let mut sum = Number::from_i64(0);
        match self.atoms(at) {
            [TypeAtom::Ref(_)] => {}
            [TypeAtom::String] if !cells.clone().any(may_be_number) => {}
            [TypeAtom::Number] => {
                for cell in cells {
                    if let Value::Number(n) = cell {
                        sum = sum.add(n);
                    }
                }
            }
            _ => return Err(self.refuse("Итог", "колонка не числового типа").into()),
        }
        Ok(Value::Number(sum))
    }

    fn single(&self, name: &str, needle: &Value) -> Result<usize, HostError> {
        match self.def().and_then(|def| column_index(def, name)) {
            None if !name.is_empty() => Err(HostError::key("core85:IDS_VT_COLUMNCODE_ERROR")),
            Some(at) if is_line_number(name) && matches!(needle, Value::Number(_)) => Ok(at),
            _ => self.column("Найти", name),
        }
    }

    pub(crate) fn find_index(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Option<usize>> {
        let needle = crate::meta::arg_value(ex, args, 0)?;
        let names = match crate::meta::arg_value(ex, args, 1)? {
            Value::Undefined => String::new(),
            Value::String(s) => s.to_string_lossy(),
            _ => return Err(crate::meta::type_mismatch(2).into()),
        };
        let columns: Vec<usize> = if names.is_empty() {
            let written = !matches!(args.get(1), None | Some(Arg::Omitted));
            if written && matches!(needle, Value::Number(_)) {
                return Err(self.refuse("Найти", "число среди всех колонок").into());
            }
            self.attributes().collect()
        } else {
            let names: Vec<&str> = names
                .split(',')
                .map(|name| name.trim_matches(blank))
                .collect();
            match names.as_slice() {
                [name] => vec![self.single(name, &needle)?],
                _ => names
                    .iter()
                    .map(|name| self.column("Найти", name))
                    .collect::<Result<_, _>>()?,
            }
        };
        for (i, row) in self.rows.iter().enumerate() {
            ex.charge(1)?;
            for cell in columns.iter().filter_map(|&c| row.get(c)) {
                bsl_vm::ops::charge_equal(ex, cell, &needle)?;
                if same_value(cell, &needle) {
                    return Ok(Some(i));
                }
            }
        }
        Ok(None)
    }

    pub(crate) fn find_rows(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Vec<usize>> {
        let filter = crate::meta::arg_value(ex, args, 0)?;
        self.matching(ex, &filter)
    }

    fn matching(&self, ex: &mut Execution, filter: &Value) -> CallResult<Vec<usize>> {
        let fields =
            row_filter::filter_fields(filter).ok_or_else(|| crate::meta::type_mismatch(1))?;
        let def = self.def().ok_or_else(|| internal("no such section"))?;
        let mut wanted = Vec::with_capacity(fields.len());
        for (name, value) in &fields {
            wanted.push((column_index(def, name).ok_or_else(wrong_name)?, value));
        }
        let none = |&(at, _): &(usize, &Value)| {
            def.fields
                .get(at)
                .is_some_and(|f| f.std == Some(StdAttr::LineNumber))
        };
        if wanted.is_empty() || wanted.iter().any(none) {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        'rows: for (i, row) in self.rows.iter().enumerate() {
            ex.charge(1)?;
            for (c, value) in &wanted {
                match row.get(*c) {
                    Some(cell) if row_filter::holds(ex, cell, value)? => {}
                    _ => continue 'rows,
                }
            }
            found.push(i);
        }
        Ok(found)
    }

    pub(crate) fn listed_columns(&self, ex: &mut Execution, list: Value) -> CallResult<Vec<usize>> {
        let def = self.def().ok_or_else(|| internal("no such section"))?;
        let list = match list {
            Value::Undefined | Value::Null => String::new(),
            Value::String(s) => s.to_string_lossy(),
            other => match ex.call_global("Строка", &mut [Arg::Val(other)])? {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            },
        };
        if list.is_empty() {
            return Ok((0..def.fields.len()).collect());
        }
        let mut columns = Vec::new();
        for name in row_filter::listed_names(&list) {
            let at = column_index(def, name).ok_or_else(wrong_name)?;
            if !columns.contains(&at) {
                columns.push(at);
            }
        }
        Ok(columns)
    }

    pub(crate) fn unload(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let first = crate::meta::arg_value(ex, args, 0)?;
        let array = is_plain(&first, "Массив")
            .then(|| bsl_stdlib::array_items(&first))
            .flatten();
        let lines = match (&first, &array) {
            (Value::Undefined, _) => Lines::Own((0..self.rows.len()).collect()),
            (_, Some(items)) => Lines::Given(items),
            _ => Lines::Own(self.matching(ex, &first)?),
        };
        let list = crate::meta::arg_value(ex, args, 1)?;
        let columns = self.listed_columns(ex, list)?;
        if let Lines::Given(items) = &lines
            && !items.iter().all(is_line)
        {
            return Err(HostError::text(
                "Недопустимое значение параметра (параметр номер '1')",
                "Invalid parameter value (parameter number '1')",
            )
            .into());
        }
        let def = self.def().ok_or_else(|| internal("no such section"))?;
        let picked: Vec<(usize, &FieldDef)> = columns
            .iter()
            .filter_map(|&at| Some((at, def.fields.get(at)?)))
            .collect();
        let line_number = TypeSet::number(0, 0, false);
        let mut types = Vec::with_capacity(picked.len());
        let sets = self.set_columns(ex)?;
        for (at, f) in &picked {
            let ty = if let Some(description) = sets.get(at) {
                Ok(bsl_stdlib::new_type_description(description.clone()))
            } else if f.std == Some(StdAttr::LineNumber) {
                crate::values::typedesc::from_standard(self.app, ex, &line_number)
            } else {
                crate::values::typedesc::from_standard(self.app, ex, &f.types)
            };
            match ty {
                Err(CallError::Host(_)) => {
                    let form = format!("тип колонки {}", f.name);
                    return Err(self.refuse("Выгрузить", &form).into());
                }
                other => types.push(other?),
            }
        }
        let count = match &lines {
            Lines::Own(_) => self.rows.len(),
            Lines::Given(items) => items.len(),
        };
        let cells = (count as u64).saturating_mul(picked.len() as u64);
        ex.reserve(
            self.bytes
                .saturating_mul(2)
                .saturating_add(cells.saturating_mul(128)),
        )?;
        let table_type = platform_catalog::catalog()
            .find_type("ValueTable")
            .ok_or_else(|| internal("no value table type"))?;
        let table = ex.construct(table_type, &mut [])?;
        let table_columns = ex.get_member(&table, "Columns")?;
        for ((_, f), ty) in picked.iter().zip(types) {
            let mut add = [
                Arg::Val(Value::from(f.name.as_str())),
                Arg::Val(ty),
                Arg::Val(Value::from(column_title(f).as_str())),
                Arg::Val(Value::from(10i64)),
            ];
            ex.call_method(&table_columns, "Add", &mut add, true)?;
        }
        let put = |ex: &mut Execution, cells: Vec<Option<Value>>| -> CallResult<()> {
            ex.charge(1)?;
            let line = ex.call_method(&table, "Add", &mut [], true)?;
            for (i, cell) in cells.into_iter().enumerate() {
                if let Some(cell) = cell {
                    let key = Value::from(i64::try_from(i).unwrap_or(i64::MAX));
                    ex.index_set(&line, &key, cell)?;
                }
            }
            Ok(())
        };
        match lines {
            Lines::Own(found) => {
                for row in found.iter().filter_map(|&at| self.rows.get(at)) {
                    let cells = picked.iter().map(|(at, _)| row.get(*at).cloned()).collect();
                    put(ex, cells)?;
                }
            }
            Lines::Given(items) => {
                for item in items {
                    let gone = crate::objtab::is_deleted_line(item);
                    let mut cells = Vec::with_capacity(picked.len());
                    for (_, f) in &picked {
                        let known = !gone
                            && item
                                .as_object()
                                .is_some_and(|o| o.find_member(&f.name).is_some());
                        cells.push(if known {
                            Some(ex.get_member(item, &f.name)?)
                        } else {
                            None
                        });
                    }
                    put(ex, cells)?;
                }
            }
        }
        Ok(table)
    }
}

enum Lines<'a> {
    Own(Vec<usize>),
    Given(&'a [Value]),
}

fn is_line(v: &Value) -> bool {
    let line = |o: &bsl_vm::ObjRef| {
        let any = o.as_any();
        any.is::<crate::objtab::ObjTabRow>() || any.is::<ReadTabRow>()
    };
    v.as_object().is_some_and(line) || is_plain(v, "СтрокаТаблицыЗначений")
}

pub(crate) fn set_column_title(f: &FieldDef) -> String {
    match f.std {
        Some(StdAttr::LineNumber) => "Номер строки".into(),
        Some(StdAttr::RecordType) => "Вид движения".into(),
        _ => f.name.clone(),
    }
}

fn column_title(f: &FieldDef) -> String {
    if f.std == Some(StdAttr::LineNumber) {
        return "N".into();
    }
    f.synonym
        .0
        .iter()
        .find(|(lang, _)| lang == "ru")
        .or_else(|| f.synonym.0.first())
        .map(|(_, s)| s.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| f.name.clone())
}

fn wrong_name() -> HostError {
    HostError::key("core85:IDS_VT_COLUMNCODE_ERROR")
}

fn is_plain(v: &Value, name: &str) -> bool {
    platform_catalog::catalog()
        .find_type(name)
        .is_some_and(|idx| v.type_id() == TypeId::of_catalog(idx))
}

pub(crate) fn column_index(def: &TabDef, name: &str) -> Option<usize> {
    let n = fold_name(name);
    def.fields.iter().position(|f| {
        fold_name(&f.name) == n
            || f.std.is_some_and(|a| {
                let (ru, en) = a.names();
                fold_name(ru) == n || fold_name(en) == n
            })
            || (def.std_list == Some(ibschema::storage::StdList::ExtDimensionTypes)
                && EXT_DIMENSION_TYPES_FIELDS.iter().any(|(ru, en)| {
                    let (ru, en) = (fold_name(ru), fold_name(en));
                    let own = fold_name(&f.name);
                    (own == ru || own == en) && (n == ru || n == en)
                }))
    })
}

pub(crate) const EXT_DIMENSION_TYPES_FIELDS: [(&str, &str); 3] = [
    ("ВидСубконто", "ExtDimensionType"),
    ("Предопределенное", "Predefined"),
    ("ТолькоОбороты", "TurnoversOnly"),
];

fn index_arg(args: &[Arg], ex: &mut Execution) -> CallResult<usize> {
    let v = crate::meta::arg_value(ex, args, 0)?;
    let Value::Number(n) = &v else {
        return Err(crate::meta::type_mismatch(1).into());
    };
    usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| off_bound().into())
}

impl HostObject for ReadTab {
    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        crate::read_budget::visit_rows(&self.rows, visit)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        if self
            .app
            .model()
            .obj(self.obj)
            .tabular
            .get(self.tab)
            .is_some_and(|t| t.std_list.is_some())
        {
            return Ok(Some(bsl_prim::Str::from(
                ex.runtime().types().name(self.ty, ex.script_variant()),
            )));
        }
        Ok(None)
    }

    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(internal("a tabular section has no properties").into())
    }

    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(read_only().into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let method = if let Some(i) = m.0.checked_sub(METHOD_BASE) {
            METHODS.get(i as usize)
        } else {
            let template = ex
                .runtime()
                .types()
                .app_type(self.ty)
                .and_then(|t| t.template);
            let name =
                template.and_then(|t| crate::meta::member_name(platform_catalog::catalog(), t, m));
            match name {
                Some((true, ru, _)) => {
                    let method = METHODS.iter().find(|method| method.ru == ru);
                    if method.is_none() {
                        return Err(HostError::not_implemented(&self.type_name(), ru).into());
                    }
                    method
                }
                _ => None,
            }
        };
        let Some(method) = method else {
            return Err(internal("unknown method of a tabular section").into());
        };
        match method.op {
            Op::Count => Ok(Value::from(
                i64::try_from(self.rows.len()).unwrap_or(i64::MAX),
            )),
            Op::Get => {
                let i = index_arg(args, ex)?;
                self.row(ex, i)
            }
            Op::IndexOf => {
                let v = crate::meta::arg_value(ex, args, 0)?;
                let at = v
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<ReadTabRow>())
                    .filter(|r| Rc::ptr_eq(&r.rows, &self.rows))
                    .map_or(-1, |r| i64::try_from(r.at).unwrap_or(-1));
                Ok(Value::from(at))
            }
            Op::Write => Err(read_only().into()),
            Op::Total => self.total(ex, args),
            Op::Find => self.find(ex, args),
            Op::Unload => self.unload(ex, args),
            Op::UnloadColumn => self.view().unload_column(ex, args),
            Op::UnloadColumns => self.view().unload_columns(ex, args),
            Op::FindRows => {
                let mut lines = Vec::new();
                for at in self.view().find_rows(ex, args)? {
                    lines.push(self.row(ex, at)?);
                }
                Ok(bsl_stdlib::new_array(lines))
            }
            Op::Later => Err(HostError::not_implemented(&self.type_name(), method.ru).into()),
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
        Some(self.rows.len())
    }

    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.row(ex, i)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let Value::Number(n) = key else {
            return Err(crate::meta::type_mismatch(1).into());
        };
        let i = usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| off_bound())?;
        self.row(ex, i)
    }

    fn index_set(&self, _: &mut Execution, _: &Value, _: Value) -> CallResult<()> {
        Err(read_only().into())
    }
}

struct ReadTabRow {
    app: Arc<Application>,
    obj: ObjId,
    tab: usize,
    ty: TypeId,
    rows: Rc<Vec<Vec<Value>>>,
    at: usize,
    bytes: u64,
}

impl HostObject for ReadTabRow {
    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        crate::read_budget::visit_rows(&self.rows, visit)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        if self
            .app
            .model()
            .obj(self.obj)
            .tabular
            .get(self.tab)
            .is_some_and(|t| t.std_list.is_some())
        {
            return Ok(Some(bsl_prim::Str::from(
                ex.runtime().types().name(self.ty, ex.script_variant()),
            )));
        }
        Ok(None)
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let own = if m.0 >= COLUMN_BASE {
            Some(m)
        } else {
            ex.runtime()
                .types()
                .app_type(self.ty)
                .and_then(|t| t.template)
                .and_then(|t| crate::meta::member_name(platform_catalog::catalog(), t, m))
                .and_then(|(method, ru, _)| (!method).then(|| self.find_member(ru)).flatten())
        };
        let Some(i) = own
            .and_then(|m| m.0.checked_sub(COLUMN_BASE))
            .map(|i| i as usize)
        else {
            return Err(internal("no such column").into());
        };
        let value = self
            .rows
            .get(self.at)
            .and_then(|r| r.get(i))
            .ok_or_else(|| internal("no such column"))?;
        crate::read_budget::reserve(
            ex,
            self.bytes
                .saturating_add(crate::read_budget::value_heap(value)),
        )?;
        Ok(value.clone())
    }

    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(read_only().into())
    }

    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(internal("a row has no methods").into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let def = self.app.model().obj(self.obj).tabular.get(self.tab)?;
        column_index(def, name)
            .and_then(|i| u32::try_from(i).ok())
            .map(|i| MemberId(COLUMN_BASE + i))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m.0 >= COLUMN_BASE).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
}
