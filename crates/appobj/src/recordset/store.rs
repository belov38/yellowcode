use super::filter::Filter;
use super::record::{Record, Slot, opaque};
use super::{Column, RecordSet, SetCore, Source, column_type};
use crate::Application;
use crate::errors::{self, keys};
use crate::events::{self, Event, Owner, Param};
use crate::fo_version::Area;
use crate::meta::{arg_value, type_mismatch};
use crate::model::{FieldDef, FieldRole, InfoRegWriteMode, Periodicity, StdAttr};
use crate::read_budget as budget;
use crate::row_check::{self, RowRights};
use crate::session::internal;
use crate::txn::{CallTxn, Commit};
use crate::values::field::{from_field, to_field};
use bsl_prim::fold_name;
use bsl_vm::{Arg, CallResult, Category, CategorySet, Execution, HostError, ObjRef, Place, Value};
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::storage::{FieldId, IndexId, TableId, TableInfo};
use ibschema::store::{Direction, RowHandle, StoreError, StoreResult};
use platform_catalog::messages::Lang;
use std::ops::Bound;
use std::rc::Rc;

struct Plan<'a> {
    core: &'a SetCore,
    app: &'a Application,
    cols: Rc<Vec<Column>>,
    table: TableId,
    ti: &'a TableInfo,
    fields: Vec<FieldId>,
    index: Option<IndexId>,
    dims: Vec<usize>,
    area_prefix: bool,
    periodic: bool,
    by_second: bool,
    key: Vec<usize>,
    by_recorder: Option<ByRecorder>,
}

#[derive(Clone, Copy)]
struct ByRecorder {
    recorder: usize,
    line: usize,
    period: Option<usize>,
}

impl<'a> Plan<'a> {
    fn new(core: &'a SetCore, what: &str, write: bool) -> Result<Plan<'a>, HostError> {
        let app: &'a Application = &core.app;
        let def = core.def();
        let refuse = |why: &str| core.refusal(&format!("{what}: {why}"));
        let subordinate = def.behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate);
        let periodicity = def.behavior.periodicity.unwrap_or_default();
        let by_position = periodicity == Periodicity::RecorderPosition;
        if !subordinate && by_position {
            return Err(refuse("периодичность регистра"));
        }
        let by_second = periodicity == Periodicity::Second;
        let cols = core.cols()?;
        let separated_cols: Vec<usize> = cols
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c.source, Source::Separator(_)))
            .map(|(i, _)| i)
            .collect();
        if !separated_cols.is_empty() && app.options().read_only_scope.is_some() {
            return Err(refuse("разделитель в записях набора"));
        }
        if write && app.options().read_only_scope.is_some() {
            return Err(refuse("приложение только для чтения (read_scope)"));
        }
        let st = app
            .model()
            .storage_of(core.obj)
            .ok_or_else(|| internal("the register has no storage"))?;
        let ti = app
            .store()
            .storage()
            .try_table(st.main)
            .ok_or_else(|| internal("no main table of the register"))?;
        let fields = column_fields(core, &cols, ti)?;
        let all_in_set = ti.separators.iter().all(|s| {
            separated_cols
                .iter()
                .any(|&c| fields.get(c) == Some(&s.field))
        });
        if !ti.separators.is_empty() && app.options().area().is_none() && !all_in_set {
            return Err(refuse("данные разделены, область данных не задана"));
        }
        let periodic = periodicity != Periodicity::Nonperiodical;
        if subordinate {
            if !separated_cols.is_empty() {
                return Err(refuse("набор движений: разделитель"));
            }
            return Plan::by_recorder(
                core,
                app,
                cols,
                st.main,
                ti,
                fields,
                periodic,
                by_second,
                by_position,
                &refuse,
            );
        }
        let dims: Vec<usize> = cols
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                core.field(c).is_some_and(|f| {
                    (f.std.is_none() && f.role == FieldRole::Dimension)
                        || (periodic && f.std == Some(StdAttr::Period))
                })
            })
            .map(|(i, _)| i)
            .collect();
        let mut dims = dims;
        dims.sort_by_key(|&i| {
            !cols
                .get(i)
                .and_then(|c| core.field(c))
                .is_some_and(|f| f.std == Some(StdAttr::Period))
        });
        if dims.is_empty() {
            return Ok(Plan {
                core,
                app,
                cols,
                table: st.main,
                ti,
                fields,
                index: None,
                key: separated_cols,
                dims,
                area_prefix: false,
                periodic,
                by_second,
                by_recorder: None,
            });
        }
        let dim_fields: Vec<FieldId> = dims
            .iter()
            .filter_map(|i| fields.get(*i).copied())
            .collect();
        let found =
            ti.indexes.iter().enumerate().find(|(_, ix)| {
                ix.unique && ix.fields.get(ix.prefix..) == Some(dim_fields.as_slice())
            });
        let Some((pos, ix)) = found else {
            return Err(refuse("нет уникального индекса измерений"));
        };
        let mut key = Vec::with_capacity(dims.len() + separated_cols.len());
        if !separated_cols.is_empty() {
            for fid in ix.fields.get(..ix.prefix).unwrap_or_default() {
                let Some(&c) = separated_cols.iter().find(|&&c| fields.get(c) == Some(fid)) else {
                    return Err(refuse("разделитель индекса не колонка набора"));
                };
                key.push(c);
            }
        }
        key.extend(dims.iter().copied());
        let area_prefix = ix.prefix != 0 && separated_cols.is_empty();
        Ok(Plan {
            core,
            app,
            cols,
            table: st.main,
            ti,
            fields,
            index: Some(IndexId::Named(
                u16::try_from(pos).map_err(|_| internal("index number"))?,
            )),
            key,
            dims,
            area_prefix,
            periodic,
            by_second,
            by_recorder: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn by_recorder(
        core: &'a SetCore,
        app: &'a Application,
        cols: Rc<Vec<Column>>,
        table: TableId,
        ti: &'a TableInfo,
        fields: Vec<FieldId>,
        periodic: bool,
        by_second: bool,
        by_position: bool,
        refuse: &dyn Fn(&str) -> HostError,
    ) -> Result<Plan<'a>, HostError> {
        let std_col = |a: StdAttr| {
            cols.iter()
                .position(|c| core.field(c).is_some_and(|f| f.std == Some(a)))
        };
        let (Some(recorder), Some(line)) =
            (std_col(StdAttr::Recorder), std_col(StdAttr::LineNumber))
        else {
            return Err(refuse("нет регистратора или номера строки"));
        };
        let period = if periodic {
            std_col(StdAttr::Period)
        } else {
            None
        };
        let mut dims: Vec<usize> = period.into_iter().collect();
        if by_position {
            dims.push(recorder);
        }
        dims.extend(cols.iter().enumerate().filter_map(|(i, c)| {
            core.field(c)
                .is_some_and(|f| f.std.is_none() && f.role == FieldRole::Dimension)
                .then_some(i)
        }));
        let (Some(rf), Some(lf)) = (fields.get(recorder).copied(), fields.get(line).copied())
        else {
            return Err(internal("a column without storage"));
        };
        let found = ti.indexes.iter().enumerate().find(|(_, ix)| {
            ix.unique
                && ix
                    .fields
                    .get(ix.prefix..)
                    .is_some_and(|f| f.starts_with(&[rf, lf]))
        });
        let Some((pos, ix)) = found else {
            return Err(refuse("нет уникального индекса регистратора"));
        };
        Ok(Plan {
            core,
            app,
            cols,
            table,
            ti,
            fields,
            index: Some(IndexId::Named(
                u16::try_from(pos).map_err(|_| internal("index number"))?,
            )),
            dims,
            area_prefix: ix.prefix != 0,
            periodic,
            by_second: by_second || by_position,
            key: vec![recorder],
            by_recorder: Some(ByRecorder {
                recorder,
                line,
                period,
            }),
        })
    }

    fn field(&self, col: usize) -> Result<&FieldDef, HostError> {
        let core: &'a SetCore = self.core;
        self.cols
            .get(col)
            .and_then(|c| core.field(c))
            .ok_or_else(|| internal("no field of the column"))
    }

    fn area(&self) -> Result<Vec<FieldValue>, HostError> {
        if !self.area_prefix {
            return Ok(Vec::new());
        }
        let scope = self
            .app
            .options()
            .area()
            .ok_or_else(|| internal("separated table without an area"))?;
        scope
            .area(self.ti)
            .map_err(|_| internal("invalid bound data area"))
    }

    fn filter_scope(&self, filter: &Filter, what: &str) -> Result<Scope, HostError> {
        if filter.items.iter().any(|it| it.use_unknown()) {
            return Err(self
                .core
                .refusal(&format!("{what}: отбор: Значение без Использование")));
        }
        let mut scope = Scope {
            key: self.area()?,
            rest: Vec::new(),
        };
        let mut gap = false;
        for &col in &self.key {
            let used = filter
                .items
                .iter()
                .find(|it| it.col == col)
                .and_then(|it| it.used_value());
            match used {
                Some(v) if !gap => scope.key.push(to_field(self.app, self.field(col)?, &v)?),
                Some(v) => {
                    let cell = to_field(self.app, self.field(col)?, &v)?;
                    if let FieldValue::String(s) = &cell
                        && !s.chars().all(compared)
                    {
                        return Err(self
                            .core
                            .refusal(&format!("{what}: отбор по строке не по первым измерениям")));
                    }
                    let fid = self.fields.get(col).ok_or_else(|| internal("no field"))?;
                    scope.rest.push((usize::from(fid.0), cell));
                }
                None => gap = true,
            }
        }
        Ok(scope)
    }

    fn row_key(&self, row: &Row) -> Result<Vec<FieldValue>, HostError> {
        let mut key = self.area()?;
        for &col in &self.key {
            let fid = self.fields.get(col).ok_or_else(|| internal("no field"))?;
            key.push(
                row.get(usize::from(fid.0))
                    .cloned()
                    .ok_or_else(|| internal("no cell"))?,
            );
        }
        Ok(key)
    }

    fn rows<'t>(
        &self,
        txn: &'t dyn ibschema::store::ReadTxn,
        key: &[FieldValue],
    ) -> StoreResult<ibschema::store::RowIter<'t>> {
        let Some(index) = self.index else {
            let shown: Vec<(usize, FieldValue)> = (self.key.iter().zip(key))
                .filter_map(|(&col, v)| Some((usize::from(self.fields.get(col)?.0), v.clone())))
                .collect();
            return Ok(Box::new(txn.scan(self.table)?.filter(move |item| {
                match item {
                    Ok((_, row)) => shown
                        .iter()
                        .all(|(at, v)| row.get(*at).is_some_and(|cell| same(cell, v))),
                    Err(_) => true,
                }
            })));
        };
        let bound = if key.is_empty() {
            Bound::Unbounded
        } else {
            Bound::Included(key)
        };
        txn.range(self.table, index, bound, bound, Direction::Forward)
    }

    fn unique_in(&self, txn: &dyn ibschema::store::ReadTxn) -> StoreResult<bool> {
        match self.index {
            Some(index) => txn.enforces_unique(self.table, index),
            None => Ok(false),
        }
    }
}

pub(super) fn column_fields(
    core: &SetCore,
    cols: &[Column],
    ti: &TableInfo,
) -> Result<Vec<FieldId>, HostError> {
    let model = core.app.model();
    let st = model
        .storage_of(core.obj)
        .ok_or_else(|| internal("the register has no storage"))?;
    let mut fields = Vec::with_capacity(cols.len());
    for c in cols {
        let fid = match c.source {
            Source::Field(i) => st.fields.get(i).copied().flatten(),
            Source::Separator(i) => {
                let ca = model.config.objects.get(i).map(|o| o.id);
                ti.separators
                    .iter()
                    .find(|s| Some(s.common_attribute) == ca)
                    .map(|s| s.field)
            }
        };
        fields.push(fid.ok_or_else(|| internal("a column without storage"))?);
    }
    Ok(fields)
}

fn slot(core: &SetCore, c: &Column, cell: &FieldValue) -> Result<Slot, HostError> {
    if opaque(core, c) {
        return Ok(Slot::Stored(Some(cell.clone())));
    }
    let f = core
        .field(c)
        .ok_or_else(|| internal("no field of the column"))?;
    Ok(Slot::Value(from_field(&core.app, f, cell)?))
}

pub(super) fn record_of(
    ex: &mut Execution,
    core: &Rc<SetCore>,
    cols: &Rc<Vec<Column>>,
    fields: &[FieldId],
    row: &Row,
) -> CallResult<Rc<Record>> {
    let mut cells = Vec::with_capacity(cols.len());
    for (c, fid) in cols.iter().zip(fields) {
        let cell = row
            .get(usize::from(fid.0))
            .ok_or_else(|| internal("no cell of the row"))?;
        cells.push(slot(core, c, cell)?);
    }
    let rec = Record::new(ex, core, cols.clone(), cells)?;
    rec.read.set(true);
    Ok(rec)
}

struct Scope {
    key: Vec<FieldValue>,
    rest: Vec<(usize, FieldValue)>,
}

impl Scope {
    fn holds(&self, row: &Row) -> bool {
        self.rest.iter().all(|(i, v)| {
            row.get(*i).is_some_and(|c| match (c, v) {
                (FieldValue::String(a), FieldValue::String(b)) => same_text(a, b),
                _ => same(c, v),
            })
        })
    }
}

fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_end_matches(' '), b.trim_end_matches(' '));
    a.chars().map(fold).eq(b.chars().map(fold))
}

fn compared(c: char) -> bool {
    c.is_ascii() || ('А'..='я').contains(&c) || c == 'Ё' || c == 'ё'
}

fn fold(c: char) -> char {
    match c {
        'А'..='Я' => char::from_u32(u32::from(c) + 0x20).unwrap_or(c),
        'Ё' => 'ё',
        _ => c.to_ascii_lowercase(),
    }
}

fn same(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Number(x), FieldValue::Number(y)) => x.eq_value(y),
        _ => a == b,
    }
}

pub(super) fn stored_error(ru: String, en: String) -> HostError {
    let mut e = HostError::text(&ru, &en);
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::StoredDataError,
    ]));
    e
}

pub(super) fn other_error(ru: String, en: String) -> HostError {
    let mut e = HostError::text(&ru, &en);
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::ScriptRuntimeError,
        Category::OtherError,
    ]));
    e
}

fn record_place(ex: &mut Execution, plan: &Plan<'_>, rec: &Record) -> CallResult<String> {
    let def = plan.core.def();
    let mut parts = Vec::with_capacity(plan.dims.len());
    for (k, &col) in plan.dims.iter().enumerate() {
        let v = rec.value(col)?;
        if plan.periodic
            && k == 0
            && let Value::Date(d) = &v
        {
            let p = d.parts();
            let mut text = format!("{:02}.{:02}.{:04}", p.day, p.month, p.year);
            if plan.by_second {
                text.push_str(&format!(" {}:{:02}:{:02}", p.hour, p.minute, p.second));
            }
            parts.push(text);
            continue;
        }
        let text = ex.present(&v)?.to_string_lossy();
        parts.push(match v {
            Value::String(_) => text.trim_end_matches(' ').to_string(),
            _ => text,
        });
    }
    let code = &plan.app.model().lang_code;
    let head = crate::types::localized(&def.record_presentation, code)
        .filter(|s| !s.is_empty())
        .unwrap_or(&def.name);
    if parts.is_empty() {
        return Ok(head.to_string());
    }
    Ok(format!("{head}: {}", parts.join(", ")))
}

fn record_source(plan: &Plan<'_>, line: Option<usize>, field: Option<&str>, lang: Lang) -> String {
    let def = plan.core.def();
    let mut s = format!(
        "({}: {}",
        errors::render(keys::INFOREG_CLASS, &[], lang),
        crate::types::synonym(&def.synonym, &def.name, &plan.app.model().lang_code)
    );
    if let Some(n) = line.filter(|_| !plan.core.by_manager.get()) {
        s.push_str(&format!(
            "; {}: {n}",
            errors::render(keys::RECORD_LINE_NUMBER, &[], lang)
        ));
    }
    if let Some(f) = field {
        s.push_str(&format!(
            "; {}: {f}",
            errors::render(keys::FIELD_WORD, &[], lang)
        ));
    }
    s.push(')');
    s
}

fn duplicate(
    ex: &mut Execution,
    plan: &Plan<'_>,
    rec: &Record,
    line: Option<usize>,
) -> CallResult<HostError> {
    let place = record_place(ex, plan, rec)?;
    let text = |lang| {
        format!(
            "{} : {place} {}",
            errors::render(keys::RECORD_KEY_NOT_UNIQUE, &[], lang),
            record_source(plan, line, None, lang)
        )
    };
    Ok(plan_error(plan, text(Lang::Ru), text(Lang::En)))
}

fn plan_error(plan: &Plan<'_>, ru: String, en: String) -> HostError {
    if plan.by_recorder.is_some() {
        stored_error(ru, en)
    } else {
        other_error(ru, en)
    }
}

fn while_loading(plan: &Plan<'_>) -> HostError {
    let text = |lang| {
        format!(
            "{} - '{}'",
            errors::render(keys::LOAD_INCOMPATIBLE, &[], lang),
            record_source(plan, None, None, lang)
        )
    };
    stored_error(text(Lang::Ru), text(Lang::En))
}

fn other_activity(plan: &Plan<'_>, line: usize) -> HostError {
    let text = |lang| {
        format!(
            "{} {} {}",
            errors::render(keys::RECORD_INVALID, &[], lang),
            errors::render(keys::RECORD_ACTIVITY, &[], lang),
            record_source(plan, Some(line), None, lang)
        )
    };
    stored_error(text(Lang::Ru), text(Lang::En))
}

fn outside_filter(
    ex: &mut Execution,
    plan: &Plan<'_>,
    rec: &Record,
    line: Option<usize>,
    field: &str,
) -> CallResult<HostError> {
    let place = record_place(ex, plan, rec)?;
    let text = |lang| {
        format!(
            "{} {}: {place} {}",
            errors::render(keys::RECORD_INVALID, &[], lang),
            errors::render(keys::RECORD_OUTSIDE_FILTER, &[], lang),
            record_source(plan, line, Some(field), lang)
        )
    };
    Ok(other_error(text(Lang::Ru), text(Lang::En)))
}

fn empty_field(
    ex: &mut Execution,
    plan: &Plan<'_>,
    rec: &Record,
    line: Option<usize>,
    field: &str,
) -> CallResult<HostError> {
    let place = record_place(ex, plan, rec)?;
    let text = |lang| {
        format!(
            "{} {}: {place} {}",
            errors::render(keys::RECORD_INVALID, &[], lang),
            errors::render(keys::FIELD_EMPTY, &[], lang).replacen('&', field, 1),
            record_source(plan, line, None, lang)
        )
    };
    Ok(plan_error(plan, text(Lang::Ru), text(Lang::En)))
}

fn empty_period(
    ex: &mut Execution,
    plan: &Plan<'_>,
    rec: &Record,
    line: usize,
) -> CallResult<HostError> {
    let place = record_place(ex, plan, rec)?;
    let text = |lang| {
        format!(
            "{} {}: {place} {}",
            errors::render(keys::RECORD_INVALID, &[], lang),
            errors::render(keys::EMPTY_PERIOD, &[], lang),
            record_source(plan, Some(line), None, lang)
        )
    };
    Ok(stored_error(text(Lang::Ru), text(Lang::En)))
}

pub(super) fn cancelled(core: &SetCore) -> HostError {
    let def = core.def();
    let synonym = crate::types::synonym(&def.synonym, &def.name, &core.app.model().lang_code);
    let text = |lang| {
        format!(
            "{}: \"{synonym}\"!",
            errors::render(keys::INFOREG_CANT_SAVE, &[], lang)
        )
    };
    let mut e = HostError::text(&text(Lang::Ru), &text(Lang::En));
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::StoredDataError,
        Category::OtherError,
    ]));
    e
}

pub(super) fn admit_user_read(
    ex: &mut Execution,
    app: &Application,
    obj: crate::model::ObjId,
    manager_get: bool,
) -> CallResult<()> {
    let def = app.model().obj(obj);
    let read = match def.kind {
        crate::model::ObjKind::InformationRegister if manager_get => {
            crate::rights::data_read_register_get(ex, app, def.md)?
        }
        crate::model::ObjKind::InformationRegister => {
            crate::rights::data_read_conditions(ex, app, def.md)?.0
        }
        crate::model::ObjKind::AccumulationRegister | crate::model::ObjKind::Sequence => {
            crate::rights::data_read(ex, app, def.md)?
        }
        _ => return crate::read::admit_data_read(ex).map_err(Into::into),
    };
    match read {
        crate::rights::DataRead::Allowed => Ok(()),
        crate::rights::DataRead::Denied => Err(crate::rights::access_violation().into()),
    }
}

pub(super) fn read(ex: &mut Execution, set: &RecordSet) -> CallResult<Value> {
    let core = &set.core;
    let is_checked_reg = matches!(
        core.def().kind,
        crate::model::ObjKind::InformationRegister | crate::model::ObjKind::AccumulationRegister
    );
    if is_checked_reg {
        admit_user_read(ex, &core.app, core.obj, false)?;
    }
    if no_recorder_filter(ex, set)? {
        set.replace_records(Vec::new());
        core.modified.set(false);
        return Ok(Value::Undefined);
    }
    let plan = Plan::new(core, "Прочитать", false)?;
    if !is_checked_reg {
        crate::read::admit_data_read(ex)?;
    }
    let filter = set.filter(ex)?;
    let scope = plan.filter_scope(&filter, "Прочитать")?;
    let rights = if core.def().kind == crate::model::ObjKind::InformationRegister {
        RowRights::of(ex, &core.app, core.def().md, &["Read"])?
    } else {
        None
    };
    let txn = CallTxn::of_call(ex);
    let rows: Vec<Row> = {
        let mut view = crate::read::read_view(ex, txn.as_deref(), plan.app)?;
        let rd = view.txn();
        let iter = plan
            .rows(&*rd, &scope.key)
            .map_err(|e| crate::read::store_call_error(ex, e))?;
        let mut rows = Vec::new();
        let mut bytes = 0u64;
        for item in iter {
            let (_, row) = item.map_err(|e| crate::read::store_call_error(ex, e))?;
            if !scope.holds(&row) {
                continue;
            }
            bytes = bytes.saturating_add(budget::stored_row(&row));
            budget::reserve(ex, bytes)?;
            rows.push(row);
        }
        row_check::admit(rights.as_ref(), &*rd, plan.table, &rows)?;
        rows
    };
    let mut records = Vec::with_capacity(rows.len());
    for row in &rows {
        ex.charge(1)?;
        records.push(record_of(ex, core, &plan.cols, &plan.fields, row)?);
    }
    set.replace_records(records);
    core.modified.set(false);
    Ok(Value::Undefined)
}

pub(super) fn get_record(
    ex: &mut Execution,
    core: &Rc<SetCore>,
    values: &[(usize, Value)],
) -> CallResult<Option<Rc<Record>>> {
    admit_user_read(ex, &core.app, core.obj, true)?;
    if !core
        .def()
        .fields
        .iter()
        .any(|f| f.role == FieldRole::Resource)
    {
        return Ok(None);
    }
    let plan = Plan::new(core, "Получить", false)?;
    let mut key = plan.area()?;
    for &col in &plan.dims {
        let v = values
            .iter()
            .find(|(c, _)| *c == col)
            .map(|(_, v)| v)
            .ok_or_else(|| internal("no value of a dimension"))?;
        key.push(to_field(plan.app, plan.field(col)?, v)?);
    }
    let txn = CallTxn::of_call(ex);
    let row: Option<Row> = {
        let mut view = crate::read::read_view(ex, txn.as_deref(), plan.app)?;
        let rd = view.txn();
        let mut iter = plan
            .rows(&*rd, &key)
            .map_err(|e| crate::read::store_call_error(ex, e))?;
        match iter.next() {
            None => None,
            Some(item) => {
                let (_, row) = item.map_err(|e| crate::read::store_call_error(ex, e))?;
                budget::reserve(ex, budget::stored_row(&row))?;
                Some(row)
            }
        }
    };
    let Some(row) = row else {
        return Ok(None);
    };
    record_of(ex, core, &plan.cols, &plan.fields, &row).map(Some)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Replace,
    Append,
    Merge,
    Delete,
    Update,
}

fn replace_mode(ex: &mut Execution, core: &SetCore, args: &[Arg]) -> CallResult<(Mode, Value)> {
    let v = arg_value(ex, args, 0)?;
    let mode = match &v {
        Value::Undefined => return Ok((Mode::Replace, Value::Bool(true))),
        Value::Bool(true) => Mode::Replace,
        Value::Bool(false) => Mode::Append,
        other => match bsl_stdlib::enums::as_enum_value(other) {
            Some(e)
                if platform_catalog::catalog().find_type("РежимЗамещения")
                    == Some(e.type_idx()) =>
            {
                match e.name_en() {
                    "Replace" => Mode::Replace,
                    "Append" => Mode::Append,
                    "Merge" => Mode::Merge,
                    "Delete" => Mode::Delete,
                    "Update" => Mode::Update,
                    _ => {
                        return Err(core
                            .refusal(&format!("Записать: режим замещения {}", e.name_ru()))
                            .into());
                    }
                }
            }
            _ => return Err(type_mismatch(1).into()),
        },
    };
    if matches!(mode, Mode::Merge | Mode::Delete | Mode::Update)
        && core.def().behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate)
    {
        return Err(core
            .refusal("Записать: режим замещения подчинённого регистратору регистра")
            .into());
    }
    Ok((mode, v))
}

fn no_record(
    ex: &mut Execution,
    plan: &Plan<'_>,
    rec: &Record,
    line: usize,
) -> CallResult<HostError> {
    let place = record_place(ex, plan, rec)?;
    let text = |lang| {
        format!(
            "{} {}: {place} {}",
            errors::render(keys::RECORD_INVALID, &[], lang),
            errors::render(keys::NO_CORRESPONDING_RECORD, &[], lang),
            record_source(plan, Some(line), None, lang)
        )
    };
    Ok(other_error(text(Lang::Ru), text(Lang::En)))
}

pub(super) fn admit_user_write(
    ex: &mut Execution,
    app: &Application,
    obj: crate::model::ObjId,
    mode: Mode,
    non_empty: bool,
) -> CallResult<()> {
    let def = app.model().obj(obj);
    let supported = matches!(
        def.kind,
        crate::model::ObjKind::InformationRegister
            | crate::model::ObjKind::AccumulationRegister
            | crate::model::ObjKind::Sequence
    );
    match crate::write::data_write_by_rows(ex, app, def.md, &["Update"]) {
        Ok(crate::write::DataWrite::NoUsers | crate::write::DataWrite::Privileged) => Ok(()),
        _ if !supported => {
            Err(HostError::not_implemented("P6", "application write security provider").into())
        }
        Ok(crate::write::DataWrite::Allowed) => {
            if def.kind == crate::model::ObjKind::AccumulationRegister
                && (non_empty || !matches!(mode, Mode::Replace))
                && crate::rights::data_read(ex, app, def.md)? == crate::rights::DataRead::Denied
            {
                return Err(crate::rights::access_violation().into());
            }
            Ok(())
        }
        Ok(crate::write::DataWrite::Denied) => Err(crate::rights::access_violation().into()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn write(
    ex: &mut Execution,
    set: &Rc<RecordSet>,
    args: &[Arg],
    privileged: bool,
    log: bool,
) -> CallResult<Value> {
    let core = set.core.clone();
    let app = core.app.clone();
    let replace = replace_mode(ex, &core, args)?;
    if no_recorder_filter(ex, set)? || new_document(ex, set)? {
        let def = core.def();
        let synonym = crate::types::synonym(&def.synonym, &def.name, &core.app.model().lang_code);
        let text = |lang| {
            format!(
                "{} {} ({}: {synonym})",
                errors::render(keys::WRITE_ERROR, &[], lang),
                errors::render(keys::NO_RECORDER_FILTER, &[], lang),
                errors::render(keys::INFOREG_CLASS, &[], lang)
            )
        };
        return Err(stored_error(text(Lang::Ru), text(Lang::En)).into());
    }
    let plan = Plan::new(&core, "Записать", true)?;
    let past = privileged && !ex.effective_flags().safe_mode;
    if !past {
        admit_user_write(ex, &app, core.obj, replace.0, !set.records().is_empty())?;
    }
    let txn =
        CallTxn::of_call(ex).ok_or_else(|| internal("the write of a record set outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    let modified = core.modified.get();
    txn.begin();
    let ended = match steps(ex, &plan, &txn, set, replace, past).and_then(|()| {
        if !log {
            txn.no_data_event();
            return Ok(());
        }
        let recorder = filter_recorder(ex, set)?;
        crate::event_log::records_written(ex, &app, core.obj, recorder)
    }) {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    if !matches!(ended, Ok(Commit::Committed | Commit::Inner)) {
        core.modified.set(modified);
    }
    ended.map(|_| Value::Undefined)
}

enum Stored {
    Done,
    Duplicate { record: usize, line: Option<usize> },
    Taken { record: usize },
    Absent { record: usize },
    Refused(HostError),
}

fn steps(
    ex: &mut Execution,
    plan: &Plan<'_>,
    txn: &Rc<CallTxn>,
    set: &Rc<RecordSet>,
    (mode, replacing): (Mode, Value),
    past_rights: bool,
) -> CallResult<()> {
    let core = &set.core;
    let app = plan.app;
    let exchange = set.exchange()?;
    let auto_before = exchange.auto_fill();
    let source: ObjRef = set.clone();
    let owner = Owner {
        app,
        def: core.def(),
        module: set.module(),
        source: Value::Object(source),
        category: "RecordSet",
    };
    let replacing = Place::temp(replacing);
    let cancel = Place::temp(Value::Bool(false));
    let params = [Param::Ref(cancel.clone()), Param::Ref(replacing.clone())];
    if events::run_for(ex, &owner, Event::BeforeWrite, &params, Some(&cancel))? {
        return Err(cancelled(core).into());
    }
    let filter = set.filter(ex)?;
    let records = set.records();
    if let Some(by) = plan.by_recorder {
        let last = if mode == Mode::Append {
            if exchange.loading() {
                return Err(while_loading(plan).into());
            }
            last_line(ex, plan, txn, by, &filter)?
        } else {
            0
        };
        by_recorder(ex, plan, by, &filter, &records, last, exchange.loading())?;
    }
    let rows = rows_of(
        ex,
        plan,
        &filter,
        &records,
        matches!(mode, Mode::Replace | Mode::Append),
        exchange.loading(),
    )?;
    if let Some(area) = app.options().area() {
        let area = area.area(plan.ti).map_err(|e| internal(&e.to_string()))?;
        let shown = |field: FieldId| {
            (plan.cols.iter().zip(&plan.fields))
                .any(|(c, f)| matches!(c.source, Source::Separator(_)) && *f == field)
        };
        let mut cells = (plan.ti.separators.iter().zip(&area)).filter(|(s, _)| shown(s.field));
        if cells.any(|(s, want)| {
            rows.iter()
                .filter_map(|r| r.get(usize::from(s.field.0)))
                .any(|have| !same(have, want))
        }) {
            return Err(core.refusal("Записать: разделитель другой области").into());
        }
    }
    let scope = plan.filter_scope(&filter, "Записать")?;
    let keys = rows
        .iter()
        .map(|r| plan.row_key(r))
        .collect::<Result<Vec<_>, _>>()?;
    let bytes = rows
        .iter()
        .fold(0u64, |n, r| n.saturating_add(budget::stored_row(r)));
    budget::reserve(ex, bytes.saturating_mul(2))?;
    if crate::data_lock::lock_for_write(app, txn, core.def()).is_err() {
        return Err(crate::data_lock::conflict().into());
    }
    let registration =
        crate::changes::Registration::for_write(ex, app, core.obj, &exchange, auto_before)?;
    if !past_rights && !ex.effective_flags().privileged {
        crate::write::plans_read(ex, app, core.obj, auto_before)?;
    }
    let queue = crate::history::Queue::for_write(ex, app, txn, core.obj)?;
    let slices = crate::totals::Slices::of(app, core.obj)?;
    let rights = if past_rights {
        None
    } else {
        RowRights::of(ex, app, core.def().md, &["Update"])?
    };
    if rights.is_some() && !matches!(mode, Mode::Replace | Mode::Append) {
        let what = "ограничение на уровне записей: режим замещения набора";
        return Err(crate::write::user_refusal(what).into());
    }
    let mut removed: Vec<Row> = Vec::new();
    let mut replaced: Vec<Row> = Vec::new();
    let taken = match plan.by_recorder {
        Some(by) if !exchange.loading() => Some((by, Taken::new(plan)?)),
        _ => None,
    };
    let stored = txn.with_write(app, |w| -> StoreResult<Stored> {
        let found = if mode == Mode::Replace {
            plan.rows(&*w, &scope.key)?
                .filter(|item| !matches!(item, Ok((_, row)) if !scope.holds(row)))
                .collect::<StoreResult<Vec<(RowHandle, Row)>>>()?
        } else {
            Vec::new()
        };
        let strict = |(_, v): &(usize, FieldValue)| matches!(v, FieldValue::String(_));
        let in_base =
            !exchange.loading() && (mode == Mode::Append || scope.rest.iter().any(strict));
        if matches!(mode, Mode::Replace | Mode::Append)
            && plan.by_recorder.is_none()
            && !plan.unique_in(&*w)?
            && let Some(taken) = duplicate_key(plan, &*w, &rows, &keys, &found, in_base)?
        {
            return Ok(taken);
        }
        let stored = found.iter().map(|(_, row)| row);
        if let Err(e) = row_check::admit(rights.as_ref(), &*w, plan.table, stored) {
            return Ok(Stored::Refused(e));
        }
        if mode == Mode::Replace {
            for (h, row) in found {
                if queue.is_some() {
                    replaced.push(row.clone());
                }
                w.delete(plan.table, h)?;
                if registration.is_some() || slices.is_some() {
                    removed.push(row);
                }
            }
        }
        if let Some((_, taken)) = &taken {
            for (i, row) in rows.iter().enumerate() {
                if taken.holds(plan, &*w, row)? {
                    return Ok(Stored::Taken { record: i });
                }
            }
        }
        let mut inserted = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            if matches!(mode, Mode::Merge | Mode::Delete | Mode::Update) {
                let key = keys.get(i).map_or(&[][..], Vec::as_slice);
                let found = plan
                    .rows(&*w, key)?
                    .collect::<StoreResult<Vec<(RowHandle, Row)>>>()?;
                if found.iter().any(|(h, _)| inserted.contains(h)) {
                    return Ok(Stored::Duplicate {
                        record: i,
                        line: Some(i + 1),
                    });
                }
                if mode == Mode::Update && found.is_empty() {
                    return Ok(Stored::Absent { record: i });
                }
                if let Some(q) = queue.as_ref().filter(|_| !found.is_empty()) {
                    q.replaced();
                }
                for (h, old) in found {
                    w.delete(plan.table, h)?;
                    if registration.is_some() || slices.is_some() {
                        removed.push(old);
                    }
                }
                if mode == Mode::Delete {
                    continue;
                }
            }
            match w.insert(plan.table, row) {
                Ok(h) => inserted.push(h),
                Err(StoreError::UniqueViolation { .. }) => {
                    let taken = plan
                        .rows(&*w, keys.get(i).map_or(&[][..], Vec::as_slice))?
                        .map(|item| item.map(|(h, _)| h))
                        .collect::<StoreResult<Vec<RowHandle>>>()?;
                    let line = taken
                        .iter()
                        .find_map(|h| inserted.iter().position(|x| x == h))
                        .map(|_| i + 1);
                    return Ok(Stored::Duplicate { record: i, line });
                }
                Err(e) => return Err(e),
            }
        }
        if let Err(e) = row_check::admit(rights.as_ref(), &*w, plan.table, &rows) {
            return Ok(Stored::Refused(e));
        }
        if let Some(slices) = &slices {
            slices.refresh(w, removed.iter(), rows.iter())?;
        }
        if let Some(q) = queue.as_ref().filter(|_| mode != Mode::Delete) {
            let same_key = |a: &Row, b: &Row| {
                plan.dims.iter().all(|&col| {
                    plan.fields
                        .get(col)
                        .is_some_and(|fid| a.get(usize::from(fid.0)) == b.get(usize::from(fid.0)))
                })
            };
            for row in &rows {
                match replaced.iter().find(|old| same_key(old, row)) {
                    Some(old) if old == row => {}
                    Some(_) => q.record_changed(w, row)?,
                    None => q.record(w, row)?,
                }
            }
            for old in &replaced {
                if !rows.iter().any(|row| same_key(old, row)) {
                    q.record_deleted(w, old)?;
                }
            }
        }
        Ok(Stored::Done)
    });
    match stored {
        Ok(Stored::Done) => {
            if let Some(q) = queue {
                q.finish(txn);
            }
        }
        Ok(Stored::Taken { record }) => {
            let rec = records
                .get(record)
                .ok_or_else(|| internal("no such record"))?;
            let line = match taken
                .as_ref()
                .map(|(by, _)| rec.value(by.line))
                .transpose()?
            {
                Some(Value::Number(n)) => n.to_i64().and_then(|n| usize::try_from(n + 1).ok()),
                _ => None,
            };
            return Err(duplicate(ex, plan, rec, line)?.into());
        }
        Ok(Stored::Absent { record }) => {
            let rec = records
                .get(record)
                .ok_or_else(|| internal("no such record"))?;
            return Err(no_record(ex, plan, rec, record + 1)?.into());
        }
        Ok(Stored::Duplicate { record, line }) => {
            let rec = records
                .get(record)
                .ok_or_else(|| internal("no such record"))?;
            let line = line.filter(|_| !plan.dims.is_empty());
            return Err(duplicate(ex, plan, rec, line)?.into());
        }
        Ok(Stored::Refused(e)) => return Err(e.into()),
        Err(e) => return Err(e.call_error(ex)),
    }
    if let Some(reg) = &registration {
        let keys = change_keys(plan, reg, &filter, &rows, &removed)?;
        let mut nodes = Vec::new();
        let done = txn.with_write(app, |w| {
            nodes = reg.nodes(&*w)?;
            for k in &keys {
                reg.apply(w, &nodes, k)?;
            }
            Ok(())
        });
        done.map_err(|e| e.call_error(ex))?;
        reg.done(&nodes);
    }
    crate::commit_guard::guard_area(app, txn, core.obj, |separators| {
        option_area(plan, &records, mode, separators)
    })?;
    core.modified.set(false);
    if plan.by_recorder.is_some() && mode == Mode::Append {
        set.replace_records(Vec::new());
    }
    let cancel = Place::temp(Value::Bool(false));
    let params = [Param::Ref(cancel.clone()), Param::Ref(replacing)];
    if events::run_for(ex, &owner, Event::OnWrite, &params, Some(&cancel))? {
        return Err(cancelled(core).into());
    }
    Ok(())
}

fn duplicate_key(
    plan: &Plan<'_>,
    txn: &dyn ibschema::store::ReadTxn,
    rows: &[Row],
    keys: &[Vec<FieldValue>],
    replaced: &[(RowHandle, Row)],
    in_base: bool,
) -> StoreResult<Option<Stored>> {
    let collation = bsl_prim::IcuCollation::new(&plan.app.options().locale);
    let whole = |row: &Row| -> Vec<Vec<u8>> {
        let fields = plan.key.iter().filter_map(|&c| plan.fields.get(c));
        fields
            .map(|f| {
                row.get(usize::from(f.0))
                    .map_or_else(Vec::new, |v| key_part(&collation, v))
            })
            .collect()
    };
    let replaced: std::collections::HashSet<RowHandle> = replaced.iter().map(|(h, _)| *h).collect();
    let mut seen = std::collections::HashSet::with_capacity(rows.len());
    for (record, (row, key)) in rows.iter().zip(keys).enumerate() {
        let mine = whole(row);
        if in_base {
            for item in plan.rows(txn, key)? {
                let (h, stored) = item?;
                if !replaced.contains(&h) && whole(&stored) == mine {
                    return Ok(Some(Stored::Duplicate { record, line: None }));
                }
            }
        }
        if !seen.insert(mine) {
            let line = Some(record + 1);
            return Ok(Some(Stored::Duplicate { record, line }));
        }
    }
    Ok(None)
}

fn change_keys(
    plan: &Plan<'_>,
    reg: &crate::changes::Registration<'_>,
    filter: &Filter,
    rows: &[Row],
    removed: &[Row],
) -> Result<Vec<Vec<(usize, FieldValue)>>, HostError> {
    let changes = &reg.changes;
    let sources = changes.key_sources(plan.ti)?;
    let mut probe: Row = vec![FieldValue::Null; plan.ti.fields.len()];
    let mut full = true;
    for src in &sources {
        let item = filter.items.iter().find_map(|it| {
            let fid = plan.fields.get(it.col)?;
            (fid == src)
                .then(|| it.used_value().map(|v| (it.col, v)))
                .flatten()
        });
        match item {
            Some((col, v)) => {
                if let Some(slot) = probe.get_mut(usize::from(src.0)) {
                    *slot = to_field(plan.app, plan.field(col)?, &v)?;
                }
            }
            None => full = false,
        }
    }
    if full {
        return Ok(vec![changes.key_of_row(plan.ti, &probe)?]);
    }
    let mut keys: Vec<Vec<(usize, FieldValue)>> = Vec::with_capacity(rows.len());
    for row in rows {
        let k = changes.key_of_row(plan.ti, row)?;
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    for row in removed {
        let k = changes.key_of_row(plan.ti, row)?;
        if !keys.contains(&k) {
            return Err(plan
                .core
                .refusal("Записать: регистрация удалённых записей при неполном отборе"));
        }
    }
    Ok(keys)
}

fn fill_check(
    ex: &mut Execution,
    plan: &Plan<'_>,
    rec: &Record,
    line: Option<usize>,
) -> CallResult<()> {
    for &col in &plan.dims {
        let Some(f) = plan
            .core
            .field(plan.cols.get(col).ok_or_else(|| internal("a column"))?)
        else {
            continue;
        };
        if f.role != crate::model::FieldRole::Dimension || !f.deny_incomplete {
            continue;
        }
        let v = rec.value(col)?;
        if !crate::events::filled(ex, &v) {
            let code = &plan.app.model().lang_code;
            let name = crate::types::synonym(&f.synonym, &f.name, code);
            return Err(empty_field(ex, plan, rec, line, &name)?.into());
        }
    }
    Ok(())
}

fn by_recorder(
    ex: &mut Execution,
    plan: &Plan<'_>,
    by: ByRecorder,
    filter: &Filter,
    records: &[Rc<Record>],
    last: i64,
    loading: bool,
) -> CallResult<()> {
    if filter
        .items
        .iter()
        .any(|it| it.col != by.recorder && it.used_value().is_some())
    {
        return Err(plan
            .core
            .refusal("Записать: отбор набора движений не только по регистратору")
            .into());
    }
    let recorder = filter
        .items
        .iter()
        .find(|it| it.col == by.recorder)
        .and_then(|it| it.used_value())
        .ok_or_else(|| {
            plan.core
                .refusal("Записать: отбор по регистратору не используется")
        })?;
    let active = plan.cols.iter().position(|c| {
        plan.core
            .field(c)
            .is_some_and(|f| f.std == Some(StdAttr::Active))
    });
    let collation = bsl_prim::IcuCollation::new(&plan.app.options().locale);
    let mut keys = std::collections::HashSet::with_capacity(records.len());
    if let Some(col) = active {
        let mut first: Option<bool> = None;
        for (i, rec) in records.iter().enumerate() {
            ex.charge(1)?;
            if let Value::Bool(is) = rec.value(col)?
                && *first.get_or_insert(is) != is
            {
                return Err(other_activity(plan, i + 1).into());
            }
        }
    }
    for (i, rec) in records.iter().enumerate() {
        ex.charge(1)?;
        let line = i64::try_from(i + 1)
            .ok()
            .and_then(|n| n.checked_add(last))
            .ok_or_else(|| internal("a line number"))?;
        let shown = usize::try_from(line).map_err(|_| internal("a line number"))?;
        rec.put(by.line, Value::from(line));
        rec.put(by.recorder, recorder.clone());
        if !loading {
            fill_check(ex, plan, rec, Some(shown))?;
        }
        if let Some(col) = by.period {
            match rec.value(col)? {
                Value::Date(d) if d != bsl_prim::BslDate::EMPTY => {
                    let f = plan.field(col)?;
                    rec.put(
                        col,
                        super::record_period(plan.core.def(), f, Value::Date(d)),
                    );
                }
                _ if loading => {}
                _ => return Err(empty_period(ex, plan, rec, shown)?.into()),
            }
        }
        let mut key = Vec::with_capacity(plan.dims.len());
        for &col in &plan.dims {
            let cell = to_field(plan.app, plan.field(col)?, &rec.value(col)?)?;
            key.push(key_part(&collation, &cell));
        }
        if !keys.insert(key) {
            return Err(duplicate(ex, plan, rec, Some(shown))?.into());
        }
    }
    Ok(())
}

pub(crate) fn key_part(collation: &bsl_prim::IcuCollation, cell: &FieldValue) -> Vec<u8> {
    use bsl_prim::Collation;
    match cell {
        FieldValue::String(s) => {
            let units: Vec<u16> = s.encode_utf16().collect();
            let mut part = vec![0];
            part.extend(collation.sort_key_for_sorting(&units));
            part
        }
        FieldValue::Number(n) => {
            let (int, frac) = n
                .digits()
                .split_at(n.digits().len().saturating_sub(n.scale() as usize));
            let int = int.iter().skip_while(|d| **d == 0).copied();
            let end = frac.iter().rposition(|d| *d != 0).map_or(0, |i| i + 1);
            let mut part = vec![1, u8::from(n.is_negative())];
            part.extend(int);
            part.push(10);
            part.extend(frac.iter().take(end));
            if part.len() == 3 {
                part = vec![1, 0, 10];
            }
            part
        }
        other => format!("{other:?}").into_bytes(),
    }
}

fn last_line(
    ex: &mut Execution,
    plan: &Plan<'_>,
    txn: &Rc<CallTxn>,
    by: ByRecorder,
    filter: &Filter,
) -> CallResult<i64> {
    let scope = plan.filter_scope(filter, "Записать")?;
    let fid = *plan
        .fields
        .get(by.line)
        .ok_or_else(|| internal("no field"))?;
    let mut last = 0;
    let mut view = crate::read::read_view(ex, Some(&**txn), plan.app)?;
    let rd = view.txn();
    for item in plan
        .rows(&*rd, &scope.key)
        .map_err(|e| crate::read::store_call_error(ex, e))?
    {
        let (_, row) = item.map_err(|e| crate::read::store_call_error(ex, e))?;
        if let Some(cell) = row.get(usize::from(fid.0))
            && let Value::Number(n) = from_field(plan.app, plan.field(by.line)?, cell)?
        {
            last = last.max(n.to_i64().unwrap_or(0));
        }
    }
    Ok(last)
}

struct Taken {
    collation: bsl_prim::IcuCollation,
    index: IndexId,
    known: usize,
    area: Vec<FieldValue>,
    fields: Vec<FieldId>,
}

impl Taken {
    fn new(plan: &Plan<'_>) -> Result<Taken, HostError> {
        let key: Vec<FieldId> = plan
            .dims
            .iter()
            .filter_map(|&c| plan.fields.get(c).copied())
            .collect();
        let known = |ix: &ibschema::storage::IndexInfo| {
            ix.fields
                .get(ix.prefix..)
                .unwrap_or_default()
                .iter()
                .take_while(|f| key.contains(f))
                .count()
        };
        let (pos, ix) = plan
            .ti
            .indexes
            .iter()
            .enumerate()
            .filter(|(_, ix)| !ix.absent && (ix.prefix != 0) == plan.area_prefix)
            .max_by_key(|(i, ix)| (known(ix), std::cmp::Reverse(*i)))
            .ok_or_else(|| plan.core.refusal("Записать: нет индекса измерений"))?;
        let n = known(ix);
        let mut fields: Vec<FieldId> = ix
            .fields
            .get(ix.prefix..)
            .unwrap_or_default()
            .iter()
            .take(n)
            .copied()
            .collect();
        for f in key {
            if !fields.contains(&f) {
                fields.push(f);
            }
        }
        Ok(Taken {
            collation: bsl_prim::IcuCollation::new(&plan.app.options().locale),
            index: IndexId::Named(u16::try_from(pos).map_err(|_| internal("index number"))?),
            known: n,
            area: plan.area()?,
            fields,
        })
    }

    fn holds(
        &self,
        plan: &Plan<'_>,
        txn: &dyn ibschema::store::ReadTxn,
        row: &Row,
    ) -> StoreResult<bool> {
        let cell = |r: &Row, f: &FieldId| r.get(usize::from(f.0)).cloned();
        let mut key = self.area.clone();
        key.extend(
            self.fields
                .iter()
                .take(self.known)
                .filter_map(|f| cell(row, f)),
        );
        let bound = if key.is_empty() {
            Bound::Unbounded
        } else {
            Bound::Included(key.as_slice())
        };
        let part = |r: &Row, f: &FieldId| cell(r, f).map(|v| key_part(&self.collation, &v));
        let want: Vec<_> = self.fields.iter().map(|f| part(row, f)).collect();
        for item in txn.range(plan.table, self.index, bound, bound, Direction::Forward)? {
            let (_, found) = item?;
            if self
                .fields
                .iter()
                .zip(&want)
                .all(|(f, w)| part(&found, f) == *w)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn full_filter(plan: &Plan<'_>, filter: &Filter) -> bool {
    plan.by_recorder.is_none()
        && !filter.items.is_empty()
        && filter.items.iter().all(|it| it.used_value().is_some())
}

fn option_area(
    plan: &Plan<'_>,
    records: &[Rc<Record>],
    mode: Mode,
    separators: &[ibschema::values::Uuid16],
) -> CallResult<Area> {
    let Some(rec) = records.first().filter(|_| mode != Mode::Delete) else {
        return Ok(Area::of_no_records(separators.len()));
    };
    let objects = &plan.app.model().config.objects;
    let mut values = Vec::with_capacity(separators.len());
    for id in separators {
        let col = plan.cols.iter().position(|c| {
            matches!(c.source, Source::Separator(i) if objects.get(i).is_some_and(|o| o.id == *id))
        });
        values.push(col.map(|c| rec.value(c)).transpose()?);
    }
    Ok(Area::Given(values))
}

fn rows_of(
    ex: &mut Execution,
    plan: &Plan<'_>,
    filter: &Filter,
    records: &[Rc<Record>],
    lines: bool,
    loading: bool,
) -> CallResult<Vec<Row>> {
    let hints = hints_of(plan.core, &plan.cols, &plan.fields, plan.ti)?;
    let full = full_filter(plan, filter);
    let mut rows = Vec::with_capacity(records.len());
    for (i, rec) in records.iter().enumerate() {
        ex.charge(1)?;
        let line = (!full).then_some(i + 1);
        if !loading && !rec.read.get() && plan.by_recorder.is_none() {
            fill_check(ex, plan, rec, line)?;
        }
        if plan.periodic
            && plan.by_recorder.is_none()
            && let Some(&col) = plan.dims.first()
            && matches!(rec.value(col)?, Value::Date(d) if d == bsl_prim::BslDate::EMPTY)
        {
            return Err(empty_period(ex, plan, rec, i + 1)?.into());
        }
        if plan.periodic
            && !plan.by_second
            && plan.by_recorder.is_none()
            && let Some(&col) = plan.dims.first()
        {
            match rec.value(col)? {
                Value::Date(d) => {
                    let p = d.parts();
                    if (p.hour, p.minute, p.second) != (0, 0, 0) {
                        return Err(plan.core.refusal("Записать: период со временем").into());
                    }
                }
                _ => return Err(plan.core.refusal("Записать: пустой период").into()),
            }
        }
        for item in &filter.items {
            let Some(want) = item.used_value() else {
                continue;
            };
            let f = plan.field(item.col)?;
            let have = rec.value(item.col)?;
            if !same(
                &to_field(plan.app, f, &want)?,
                &to_field(plan.app, f, &have)?,
            ) {
                if f.std == Some(StdAttr::Period) {
                    return Err(plan
                        .core
                        .refusal("Записать: отбор по периоду не совпадает с периодом записи")
                        .into());
                }
                let name = plan.cols.get(item.col).map_or("", |c| c.name.as_str());
                return Err(outside_filter(ex, plan, rec, line.filter(|_| lines), name)?.into());
            }
        }
        rows.push(row_of(
            plan.core,
            plan.ti,
            &plan.cols,
            &plan.fields,
            &hints,
            rec,
        )?);
    }
    Ok(rows)
}

pub(super) fn hints_of<'c>(
    core: &'c SetCore,
    cols: &'c [Column],
    fields: &[FieldId],
    ti: &TableInfo,
) -> Result<Vec<Option<&'c FieldDef>>, HostError> {
    let mut hints: Vec<Option<&FieldDef>> = vec![None; ti.fields.len()];
    for (c, fid) in cols.iter().zip(fields) {
        if let Some(slot) = hints.get_mut(usize::from(fid.0)) {
            *slot = Some(
                core.field(c)
                    .ok_or_else(|| internal("no field of the column"))?,
            );
        }
    }
    Ok(hints)
}

pub(super) fn row_of(
    core: &SetCore,
    ti: &TableInfo,
    cols: &[Column],
    fields: &[FieldId],
    hints: &[Option<&FieldDef>],
    rec: &Record,
) -> Result<Row, HostError> {
    let app = &core.app;
    let mut row = crate::predefined::blank_row(app, ti, hints);
    crate::values::field::empty_storages(&mut row, hints);
    for (col, (c, fid)) in cols.iter().zip(fields).enumerate() {
        let f = core
            .field(c)
            .ok_or_else(|| internal("no field of the column"))?;
        let value = match rec.stored(col) {
            Some(Some(stored)) => stored,
            Some(None) => continue,
            None => to_field(app, f, &rec.value(col)?)?,
        };
        if ibschema::fields::encode(ti, *fid, &value).is_err() {
            return Err(core.refusal(&format!(
                "Записать: значение поля {} не для его колонки",
                f.name
            )));
        }
        if let Some(slot) = row.get_mut(usize::from(fid.0)) {
            *slot = value;
        }
    }
    Ok(row)
}

pub(crate) fn number_or_place(number: Value, place: usize) -> Value {
    match (&number, i64::try_from(place)) {
        (Value::Number(n), Ok(place)) if n.is_zero() => Value::from(place + 1),
        _ => number,
    }
}

struct Picked {
    which: Vec<usize>,
    point: bool,
}

pub(crate) fn listed_names(
    ex: &mut Execution,
    args: &[Arg],
    n: usize,
) -> CallResult<Option<Vec<String>>> {
    match arg_value(ex, args, n)? {
        Value::Undefined => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        v => match ex.call_global("Строка", &mut [Arg::Val(v)])? {
            Value::String(s) => Ok(Some(
                s.to_string_lossy()
                    .split([',', ' '])
                    .map(str::to_string)
                    .collect(),
            )),
            _ => Err(internal("a text of a value").into()),
        },
    }
}

fn picked(
    ex: &mut Execution,
    core: &SetCore,
    cols: &[Column],
    args: &[Arg],
    n: usize,
) -> CallResult<Picked> {
    let list = listed_names(ex, args, n)?;
    let named = |name: &str| list.as_ref().is_none_or(|l| l.iter().any(|x| x == name));
    Ok(Picked {
        which: (0..cols.len())
            .filter(|i| cols.get(*i).is_some_and(|c| named(&c.name)))
            .collect(),
        point: core.def().behavior.periodicity == Some(Periodicity::RecorderPosition)
            && named("МоментВремени"),
    })
}

fn table(
    ex: &mut Execution,
    core: &SetCore,
    cols: &[Column],
    Picked { which, point }: &Picked,
    records: &[(usize, Rc<Record>)],
) -> CallResult<Value> {
    let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
    let list = ex.get_member(&table, "Колонки")?;
    for &c in which {
        ex.charge(1)?;
        let col = cols.get(c).ok_or_else(|| internal("no column"))?;
        let ty = column_type(&core.app, ex, core.obj, col)?;
        let title = core
            .field(col)
            .map_or_else(|| col.name.clone(), crate::readtab::set_column_title);
        let mut add = [
            Arg::Val(Value::from(col.name.as_str())),
            Arg::Val(ty),
            Arg::Val(Value::from(title.as_str())),
            Arg::Val(Value::from(10i64)),
        ];
        ex.call_method(&list, "Добавить", &mut add, true)?;
    }
    if *point {
        let mut a = [Arg::Val(Value::from("МоментВремени"))];
        let moment = ex.construct_by_name("ОписаниеТипов", &mut a)?;
        let mut a = [
            Arg::Val(Value::from("МоментВремени")),
            Arg::Val(moment),
            Arg::Val(Value::from("Момент времени")),
            Arg::Val(Value::from(10i64)),
        ];
        ex.call_method(&list, "Добавить", &mut a, true)?;
    }
    for (place, rec) in records {
        let row = ex.call_method(&table, "Добавить", &mut [], true)?;
        for &c in which {
            let col = cols.get(c).ok_or_else(|| internal("no column"))?;
            let mut v = rec.value(c)?;
            if is_line_number(core, col) {
                v = number_or_place(v, *place);
            }
            ex.set_member(&row, &col.name, v)?;
        }
        if *point {
            let empty = bsl_stdlib::api::new_point_in_time(
                ex,
                bsl_prim::BslDate::EMPTY,
                &Value::Undefined,
            )?;
            ex.set_member(&row, "МоментВремени", empty)?;
        }
    }
    Ok(table)
}

fn is_line_number(core: &SetCore, col: &Column) -> bool {
    core.field(col)
        .is_some_and(|f| f.std == Some(StdAttr::LineNumber))
}

pub(super) fn unload(ex: &mut Execution, set: &RecordSet, args: &[Arg]) -> CallResult<Value> {
    let core = &set.core;
    let cols = core.cols()?;
    let records = match arg_value(ex, args, 0)? {
        Value::Undefined => set.records().into_iter().enumerate().collect(),
        v => {
            let Some(items) = bsl_stdlib::array_items(&v) else {
                return Err(type_mismatch(1).into());
            };
            let own = set.records();
            let mut chosen = Vec::with_capacity(items.len());
            for item in &items {
                let found = own.iter().enumerate().find(|(_, r)| {
                    item.as_object()
                        .and_then(|o| o.as_any().downcast_ref::<Record>())
                        .is_some_and(|x| std::ptr::eq(x, &***r))
                });
                match found {
                    Some((place, r)) => chosen.push((place, r.clone())),
                    None => return Err(core.refusal("Выгрузить: строка не запись набора").into()),
                }
            }
            chosen
        }
    };
    let columns = picked(ex, core, &cols, args, 1)?;
    table(ex, core, &cols, &columns, &records)
}

fn no_recorder_filter(ex: &mut Execution, set: &RecordSet) -> CallResult<bool> {
    let core = &set.core;
    if core.movements.get()
        || core.def().behavior.write_mode != Some(InfoRegWriteMode::RecorderSubordinate)
    {
        return Ok(false);
    }
    let filter = set.filter(ex)?;
    let cols = core.cols()?;
    Ok(!filter.items.iter().any(|it| {
        it.used_value().is_some()
            && cols
                .get(it.col)
                .and_then(|c| core.field(c))
                .is_some_and(|f| f.std == Some(StdAttr::Recorder))
    }))
}

fn filter_recorder(
    ex: &mut Execution,
    set: &RecordSet,
) -> CallResult<Option<crate::values::refs::RefValue>> {
    let core = &set.core;
    if core.def().behavior.write_mode != Some(InfoRegWriteMode::RecorderSubordinate) {
        return Ok(None);
    }
    let filter = set.filter(ex)?;
    let cols = core.cols()?;
    Ok(filter.items.iter().find_map(|it| {
        cols.get(it.col)
            .and_then(|c| core.field(c))
            .filter(|f| f.std == Some(StdAttr::Recorder))?;
        crate::values::refs::as_ref(&it.used_value()?)
    }))
}

fn new_document(ex: &mut Execution, set: &RecordSet) -> CallResult<bool> {
    let core = &set.core;
    if core.def().behavior.write_mode != Some(InfoRegWriteMode::RecorderSubordinate) {
        return Ok(false);
    }
    let filter = set.filter(ex)?;
    let cols = core.cols()?;
    Ok(filter.items.iter().any(|it| {
        cols.get(it.col)
            .and_then(|c| core.field(c))
            .is_some_and(|f| f.std == Some(StdAttr::Recorder))
            && it
                .used_value()
                .is_some_and(|v| crate::values::refs::as_ref(&v).is_none_or(|r| r.is_empty()))
    }))
}

pub(super) fn unload_column(
    ex: &mut Execution,
    set: &RecordSet,
    args: &[Arg],
) -> CallResult<Value> {
    let core = &set.core;
    let cols = core.cols()?;
    let Value::String(name) = arg_value(ex, args, 0)? else {
        return Err(core.refusal("ВыгрузитьКолонку: колонка не строкой").into());
    };
    let wanted = fold_name(&name.to_string_lossy());
    let Some(col) = cols.iter().position(|c| fold_name(&c.name) == wanted) else {
        return Err(crate::select::value_mismatch(1).into());
    };
    let records = set.records();
    let mut values = Vec::with_capacity(records.len());
    let number = cols.get(col).is_some_and(|c| is_line_number(core, c));
    for (place, rec) in records.iter().enumerate() {
        ex.charge(1)?;
        let v = rec.value(col)?;
        values.push(if number { number_or_place(v, place) } else { v });
    }
    let bytes = values.iter().fold(256u64, |n, v| {
        n.saturating_add(budget::value_heap(v)).saturating_add(16)
    });
    budget::reserve(ex, bytes)?;
    Ok(bsl_stdlib::new_array(values))
}

pub(super) fn unload_columns(
    ex: &mut Execution,
    set: &RecordSet,
    args: &[Arg],
) -> CallResult<Value> {
    let core = &set.core;
    let cols = core.cols()?;
    let columns = picked(ex, core, &cols, args, 0)?;
    table(ex, core, &cols, &columns, &[])
}

pub(super) fn load(ex: &mut Execution, set: &RecordSet, args: &[Arg]) -> CallResult<Value> {
    let core = &set.core;
    let cols = core.cols()?;
    let table = arg_value(ex, args, 0)?;
    let is_table = platform_catalog::catalog()
        .find_type("ТаблицаЗначений")
        .is_some_and(|t| table.type_id() == bsl_vm::TypeId::of_catalog(t));
    if !is_table {
        return Err(type_mismatch(1).into());
    }
    let list = ex.get_member(&table, "Колонки")?;
    let count = |ex: &mut Execution, v: &Value| -> CallResult<usize> {
        match ex.call_method(v, "Количество", &mut [], true)? {
            Value::Number(n) => Ok(usize::try_from(n.trunc_to_i64_saturating()).unwrap_or(0)),
            _ => Err(internal("a count that is not a number").into()),
        }
    };
    let mut matched: Vec<(String, usize)> = Vec::new();
    for i in 0..count(ex, &list)? {
        let mut at = [Arg::Val(Value::from(i64::try_from(i).unwrap_or(i64::MAX)))];
        let column = ex.call_method(&list, "Получить", &mut at, true)?;
        let Value::String(name) = ex.get_member(&column, "Имя")? else {
            continue;
        };
        let name = name.to_string_lossy();
        let wanted = fold_name(&name);
        if let Some(c) = cols
            .iter()
            .position(|c| fold_name(&c.name) == wanted && c.std != Some(StdAttr::LineNumber))
        {
            matched.push((name, c));
        }
    }
    let mut records = Vec::new();
    for r in 0..count(ex, &table)? {
        let mut at = [Arg::Val(Value::from(i64::try_from(r).unwrap_or(i64::MAX)))];
        let row = ex.call_method(&table, "Получить", &mut at, true)?;
        let rec = Record::blank(ex, core, cols.clone())?;
        for (name, c) in &matched {
            let v = ex.get_member(&row, name)?;
            let active = (cols.get(*c)).is_some_and(|c| c.std == Some(StdAttr::Active));
            let v = if active {
                crate::regread::loaded_activity(&v)
            } else {
                v
            };
            rec.assign(ex, *c, v)?;
        }
        records.push(rec);
    }
    set.replace_records(records);
    core.modified.set(true);
    Ok(Value::Undefined)
}
