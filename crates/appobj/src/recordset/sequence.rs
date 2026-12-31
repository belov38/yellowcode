use super::filter::Filter;
use super::record::Record;
use super::store::{self, Mode};
use super::{RecordSet, SetCore};
use crate::Application;
use crate::errors::{self, keys};
use crate::events::{self, Event, Owner, Param};
use crate::meta::{arg_value, type_mismatch};
use crate::model::{FieldRole, ObjId, StdAttr};
use crate::read_budget as budget;
use crate::session::internal;
use crate::txn::{CallTxn, Commit};
use crate::values::field::to_field;
use crate::values::refs::as_ref;
use bsl_vm::{Arg, CallResult, Execution, HostError, ObjRef, Place, Value};
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::storage::{FieldId, IndexId, IndexInfo, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn, RowHandle, RowIter, StoreResult};
use ibschema::{DateTime, Row};
use platform_catalog::messages::Lang;
use std::ops::Bound;
use std::rc::Rc;

pub(crate) struct Part {
    pub(crate) main: FieldId,
    pub(crate) bound: FieldId,
    pub(crate) field: Option<usize>,
}

pub(crate) struct Tables<'a> {
    pub(crate) app: &'a Application,
    pub(crate) obj: ObjId,
    pub(crate) main: TableId,
    pub(crate) mi: &'a TableInfo,
    pub(crate) bounds: TableId,
    pub(crate) bi: &'a TableInfo,
    pub(crate) period: FieldId,
    pub(crate) recorder: FieldId,
    pub(crate) bound_period: FieldId,
    pub(crate) bound_recorder: FieldId,
    pub(crate) parts: Vec<Part>,
    pub(crate) area: Vec<FieldValue>,
    collation: bsl_prim::IcuCollation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Moment {
    pub(crate) date: DateTime,
    pub(crate) recorder: Option<(u32, [u8; 16])>,
}

impl Moment {
    pub(crate) const EMPTY: Moment = Moment {
        date: DateTime::EMPTY,
        recorder: None,
    };

    fn of(row: &Row, date: FieldId, recorder: FieldId) -> Option<Moment> {
        let FieldValue::Date(date) = row.get(usize::from(date.0))? else {
            return None;
        };
        let recorder = match row.get(usize::from(recorder.0))? {
            FieldValue::Ref { table, id } => Some((*table, id.0)),
            _ => None,
        };
        Some(Moment::at(*date, recorder))
    }

    pub(crate) fn at(date: DateTime, recorder: Option<(u32, [u8; 16])>) -> Moment {
        let empty = date.year <= 1
            && date.month <= 1
            && date.day <= 1
            && (date.hour, date.minute, date.second) == (0, 0, 0);
        Moment {
            date: if empty { DateTime::EMPTY } else { date },
            recorder,
        }
    }

    pub(crate) fn recorder_cell(&self) -> FieldValue {
        match self.recorder {
            Some((table, id)) => FieldValue::Ref {
                table,
                id: ibschema::values::RefId(id),
            },
            None => FieldValue::Undefined,
        }
    }
}

pub(crate) type Wanted = Vec<(FieldId, FieldValue)>;

impl<'a> Tables<'a> {
    pub(crate) fn of(app: &'a Application, obj: ObjId) -> Result<Tables<'a>, HostError> {
        let model = app.model();
        let def = model.obj(obj);
        let map = app.store().storage();
        let st = model
            .storage_of(obj)
            .ok_or_else(|| internal("the sequence has no storage"))?;
        let mi = map
            .try_table(st.main)
            .ok_or_else(|| internal("no table of the sequence"))?;
        let (bounds, bi) = st
            .service
            .iter()
            .find(|(p, _)| p == role::SEQUENCE_BOUNDARIES)
            .and_then(|(_, t)| Some((*t, map.try_table(*t)?)))
            .ok_or_else(|| internal("no table of the boundaries of the sequence"))?;
        let std = |ti: &TableInfo, f: StdField| {
            ti.field_by_std(f)
                .ok_or_else(|| internal("a standard field of the sequence"))
        };
        let mut parts = Vec::with_capacity(mi.separators.len() + def.fields.len());
        for s in &mi.separators {
            let bound = bi
                .separators
                .iter()
                .find(|b| b.common_attribute == s.common_attribute)
                .ok_or_else(|| internal("a separator the boundaries have not"))?;
            parts.push(Part {
                main: s.field,
                bound: bound.field,
                field: None,
            });
        }
        for (i, f) in def.fields.iter().enumerate() {
            if f.role != FieldRole::Dimension {
                continue;
            }
            let bound = bi
                .fields
                .iter()
                .position(|b| f.md.is_some() && b.md == f.md && !b.implicit)
                .and_then(|k| u16::try_from(k).ok())
                .map(FieldId);
            let (Some(main), Some(bound)) = (st.fields.get(i).copied().flatten(), bound) else {
                return Err(internal("a dimension without storage"));
            };
            parts.push(Part {
                main,
                bound,
                field: Some(i),
            });
        }
        let area = match app.options().area() {
            Some(scope) if !mi.separators.is_empty() => scope
                .area(mi)
                .map_err(|_| internal("invalid bound data area"))?,
            _ => Vec::new(),
        };
        Ok(Tables {
            app,
            obj,
            main: st.main,
            mi,
            bounds,
            bi,
            period: std(mi, StdField::Period)?,
            recorder: std(mi, StdField::Recorder)?,
            bound_period: std(bi, StdField::Period)?,
            bound_recorder: std(bi, StdField::Recorder)?,
            parts,
            area,
            collation: bsl_prim::IcuCollation::new(&app.options().locale),
        })
    }

    pub(crate) fn area_of_records(&self) -> Wanted {
        self.parts
            .iter()
            .zip(&self.area)
            .map(|(p, v)| (p.main, v.clone()))
            .collect()
    }

    pub(crate) fn combination(&self, row: &Row) -> Vec<FieldValue> {
        self.parts
            .iter()
            .map(|p| {
                row.get(usize::from(p.main.0))
                    .cloned()
                    .unwrap_or(FieldValue::Null)
            })
            .collect()
    }

    fn on_records(&self, combination: &[FieldValue]) -> Wanted {
        self.parts
            .iter()
            .zip(combination)
            .map(|(p, v)| (p.main, v.clone()))
            .collect()
    }

    fn on_bounds(&self, combination: &[FieldValue]) -> Wanted {
        self.parts
            .iter()
            .zip(combination)
            .map(|(p, v)| (p.bound, v.clone()))
            .collect()
    }

    pub(crate) fn same(&self, a: &FieldValue, b: &FieldValue) -> bool {
        a == b
            || match (a, b) {
                (FieldValue::String(_), FieldValue::String(_))
                | (FieldValue::Number(_), FieldValue::Number(_)) => {
                    store::key_part(&self.collation, a) == store::key_part(&self.collation, b)
                }
                _ => false,
            }
    }

    pub(crate) fn same_combination(&self, a: &[FieldValue], b: &[FieldValue]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| self.same(x, y))
    }

    fn holds(&self, row: &Row, wanted: &Wanted) -> bool {
        wanted.iter().all(|(f, v)| {
            row.get(usize::from(f.0))
                .is_some_and(|cell| self.same(cell, v))
        })
    }

    pub(crate) fn rows<'t>(
        &'t self,
        r: &'t dyn ReadTxn,
        (table, ti): (TableId, &TableInfo),
        wanted: Wanted,
    ) -> StoreResult<RowIter<'t>> {
        let value = |f: &FieldId| wanted.iter().find(|(w, _)| w == f).map(|(_, v)| v.clone());
        let best = ti
            .indexes
            .iter()
            .enumerate()
            .filter(|(_, ix)| !ix.absent)
            .map(|(i, ix)| (i, ix.fields.iter().map_while(value).collect::<Vec<_>>()))
            .max_by_key(|(i, key)| (key.len(), std::cmp::Reverse(*i)))
            .filter(|(_, key)| !key.is_empty())
            .and_then(|(i, key)| Some((IndexId::Named(u16::try_from(i).ok()?), key)));
        let found = match &best {
            Some((index, key)) => r.range(
                table,
                *index,
                Bound::Included(key.as_slice()),
                Bound::Included(key.as_slice()),
                Direction::Forward,
            )?,
            None => r.scan(table)?,
        };
        Ok(Box::new(found.filter(
            move |item| !matches!(item, Ok((_, row)) if !self.holds(row, &wanted)),
        )))
    }

    pub(crate) fn recorded<'t>(
        &'t self,
        r: &'t dyn ReadTxn,
        recorder: &FieldValue,
    ) -> StoreResult<RowIter<'t>> {
        let mut wanted = self.area_of_records();
        wanted.push((self.recorder, recorder.clone()));
        self.rows(r, (self.main, self.mi), wanted)
    }

    pub(crate) fn bound_row(
        &self,
        r: &dyn ReadTxn,
        combination: &[FieldValue],
    ) -> StoreResult<Option<(RowHandle, Row)>> {
        self.rows(r, (self.bounds, self.bi), self.on_bounds(combination))?
            .next()
            .transpose()
    }

    pub(crate) fn moment(&self, row: &Row) -> Moment {
        Moment::of(row, self.period, self.recorder).unwrap_or(Moment::EMPTY)
    }

    pub(crate) fn bound_moment(&self, row: &Row) -> Moment {
        Moment::of(row, self.bound_period, self.bound_recorder).unwrap_or(Moment::EMPTY)
    }

    fn any_record(&self, r: &dyn ReadTxn, combination: &[FieldValue]) -> StoreResult<bool> {
        Ok(self
            .rows(r, (self.main, self.mi), self.on_records(combination))?
            .next()
            .transpose()?
            .is_some())
    }

    fn by_period(&self, first: &Wanted) -> Option<(IndexId, &IndexInfo)> {
        self.mi.indexes.iter().enumerate().find_map(|(i, ix)| {
            let known = ix.fields.get(..first.len())?;
            (!ix.absent
                && ix.fields.get(first.len()) == Some(&self.period)
                && known.iter().all(|f| first.iter().any(|(w, _)| w == f)))
            .then_some(())?;
            Some((IndexId::Named(u16::try_from(i).ok()?), ix))
        })
    }

    pub(crate) fn between(
        &self,
        r: &dyn ReadTxn,
        wanted: Wanted,
        after: &Moment,
        before: &Moment,
        mut seen: impl FnMut(&Moment) -> StoreResult<bool>,
    ) -> StoreResult<bool> {
        let indexed = self.by_period(&wanted).map(|(index, ix)| {
            let mut lo: Vec<FieldValue> = ix
                .fields
                .iter()
                .map_while(|f| wanted.iter().find(|(w, _)| w == f).map(|(_, v)| v.clone()))
                .collect();
            let mut hi = lo.clone();
            lo.push(FieldValue::Date(after.date));
            hi.push(FieldValue::Date(before.date));
            (index, lo, hi)
        });
        let rows = match &indexed {
            Some((index, lo, hi)) if after.date <= before.date => r.range(
                self.main,
                *index,
                Bound::Included(lo.as_slice()),
                Bound::Included(hi.as_slice()),
                Direction::Forward,
            )?,
            Some(_) => return Ok(false),
            None => self.rows(r, (self.main, self.mi), wanted.clone())?,
        };
        for item in rows {
            let (_, row) = item?;
            let at = self.moment(&row);
            if self.holds(&row, &wanted) && at > *after && at < *before && seen(&at)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn any_between(
        &self,
        r: &dyn ReadTxn,
        combination: &[FieldValue],
        after: &Moment,
        before: &Moment,
        seen: impl FnMut(&Moment) -> StoreResult<bool>,
    ) -> StoreResult<bool> {
        self.between(r, self.on_records(combination), after, before, seen)
    }

    pub(crate) fn put_bound(
        &self,
        w: &mut dyn ibschema::store::WriteTxn,
        combination: &[FieldValue],
        at: &Moment,
    ) -> StoreResult<()> {
        let found = self.bound_row(&*w, combination)?;
        let (handle, mut row) = match found {
            Some((h, row)) => (Some(h), row),
            None => (
                None,
                crate::predefined::blank_row(self.app, self.bi, &vec![None; self.bi.fields.len()]),
            ),
        };
        let cells = self.on_bounds(combination).into_iter().chain([
            (self.bound_period, FieldValue::Date(at.date)),
            (self.bound_recorder, at.recorder_cell()),
        ]);
        for (f, v) in cells {
            if handle.is_some() && f != self.bound_period && f != self.bound_recorder {
                continue;
            }
            if let Some(slot) = row.get_mut(usize::from(f.0)) {
                *slot = v;
            }
        }
        match handle {
            Some(h) => w.update(self.bounds, h, &row),
            None => w.insert(self.bounds, &row).map(drop),
        }
    }
}

fn sequence_error(core: &SetCore, said: &[&str]) -> HostError {
    let def = core.def();
    let synonym = crate::types::synonym(&def.synonym, &def.name, &core.app.model().lang_code);
    let text = |lang| {
        let words: Vec<String> = said.iter().map(|k| errors::render(k, &[], lang)).collect();
        format!(
            "{} ({}: {synonym})",
            words.join(" "),
            errors::render(keys::SEQUENCE_CLASS, &[], lang)
        )
    };
    store::other_error(text(Lang::Ru), text(Lang::En))
}

fn used_recorder(set: &RecordSet) -> Option<Value> {
    set.core
        .filter_recorder()
        .filter(|v| as_ref(v).is_some_and(|r| !r.is_empty()))
}

pub(super) fn recorder(set: &RecordSet) -> CallResult<Value> {
    if let Some(v) = set.core.filter_recorder() {
        return Ok(v);
    }
    let def = set.core.def();
    let f = def
        .fields
        .iter()
        .find(|f| f.std == Some(StdAttr::Recorder))
        .ok_or_else(|| internal("a sequence without a recorder"))?;
    Ok(crate::values::field::default_of(&set.core.app, f)?)
}

fn admit_separators(core: &SetCore, tables: &Tables<'_>, what: &str) -> Result<(), HostError> {
    let cols = core.cols()?;
    let carried = cols
        .iter()
        .filter(|c| matches!(c.source, super::Source::Separator(_)))
        .count();
    if tables.area.is_empty() && carried != tables.mi.separators.len() {
        return Err(core.refusal(&format!(
            "{what}: данные разделены, область данных не задана"
        )));
    }
    if carried != 0 && core.app.options().read_only_scope.is_some() {
        return Err(core.refusal(&format!("{what}: разделитель в записях набора")));
    }
    Ok(())
}

pub(super) fn read(ex: &mut Execution, set: &RecordSet) -> CallResult<Value> {
    let core = &set.core;
    let app = &core.app;
    store::admit_user_read(ex, app, core.obj, false)?;
    let tables = Tables::of(app, core.obj)?;
    admit_separators(core, &tables, "Прочитать")?;
    let cols = core.cols()?;
    let fields = store::column_fields(core, &cols, tables.mi)?;
    let filter: Rc<Filter> = set.filter(ex)?;
    let mut wanted = tables.area_of_records();
    for item in &filter.items {
        let (Some(v), Some(col), Some(fid)) =
            (item.used_value(), cols.get(item.col), fields.get(item.col))
        else {
            continue;
        };
        let f = core
            .field(col)
            .ok_or_else(|| internal("a filter without a field"))?;
        wanted.push((*fid, to_field(app, f, &v)?));
    }
    let mut rows: Vec<Row> = Vec::new();
    if used_recorder(set).is_some() {
        let txn = CallTxn::of_call(ex);
        let mut view = crate::read::read_view(ex, txn.as_deref(), app)?;
        let rd = view.txn();
        let found = tables
            .rows(&*rd, (tables.main, tables.mi), wanted)
            .map_err(|e| crate::read::store_call_error(ex, e))?;
        let mut bytes = 0u64;
        for item in found {
            let (_, row) = item.map_err(|e| crate::read::store_call_error(ex, e))?;
            bytes = bytes.saturating_add(budget::stored_row(&row));
            budget::reserve(ex, bytes)?;
            rows.push(row);
        }
    }
    let mut records = Vec::with_capacity(rows.len());
    for row in &rows {
        ex.charge(1)?;
        records.push(store::record_of(ex, core, &cols, &fields, row)?);
    }
    set.replace_records(records);
    core.modified.set(false);
    Ok(Value::Undefined)
}

pub(super) fn write(ex: &mut Execution, set: &Rc<RecordSet>, args: &[Arg]) -> CallResult<Value> {
    let replace = match arg_value(ex, args, 0)? {
        Value::Undefined => true,
        Value::Bool(b) => b,
        _ => return Err(type_mismatch(1).into()),
    };
    write_as(ex, set, replace, false)?;
    Ok(Value::Undefined)
}

pub(crate) fn write_as(
    ex: &mut Execution,
    set: &Rc<RecordSet>,
    replace: bool,
    privileged: bool,
) -> CallResult<()> {
    let core = set.core.clone();
    let app = core.app.clone();
    if app.options().read_only_scope.is_some() {
        return Err(core
            .refusal("Записать: приложение только для чтения (read_scope)")
            .into());
    }
    let tables = Tables::of(&app, core.obj)?;
    admit_separators(&core, &tables, "Записать")?;
    if !privileged {
        let mode = if replace { Mode::Replace } else { Mode::Append };
        store::admit_user_write(ex, &app, core.obj, mode, false)?;
    }
    let txn =
        CallTxn::of_call(ex).ok_or_else(|| internal("the write of a record set outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    let modified = core.modified.get();
    let held = set.records();
    let at = recorder_column(&core)?;
    let recorders = (held.iter().map(|r| r.value(at))).collect::<Result<Vec<Value>, _>>()?;
    txn.begin();
    let ended = match steps(ex, &tables, &txn, set, replace, privileged) {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    if !matches!(ended, Ok(Commit::Committed | Commit::Inner)) {
        core.modified.set(modified);
        for (rec, v) in held.iter().zip(recorders) {
            rec.put(at, v);
        }
        set.replace_records(held);
    }
    ended.map(drop)
}

fn steps(
    ex: &mut Execution,
    tables: &Tables<'_>,
    txn: &Rc<CallTxn>,
    set: &Rc<RecordSet>,
    replace: bool,
    privileged: bool,
) -> CallResult<()> {
    let core = &set.core;
    let app = tables.app;
    let recorder = used_recorder(set)
        .ok_or_else(|| sequence_error(core, &[keys::WRITE_ERROR, keys::NO_RECORDER_FILTER]))?;
    if crate::data_lock::lock_for_write(app, txn, core.def()).is_err() {
        return Err(crate::data_lock::conflict().into());
    }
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
    let replacing = Place::temp(Value::Bool(replace));
    let handlers = |ex: &mut Execution, event: Event| -> CallResult<()> {
        let cancel = Place::temp(Value::Bool(false));
        let params = [Param::Ref(cancel.clone()), Param::Ref(replacing.clone())];
        if events::run_as(ex, &owner, event, &params, Some(&cancel), privileged)? {
            return Err(store::cancelled(core).into());
        }
        Ok(())
    };
    handlers(ex, Event::BeforeWrite)?;
    if exchange.loading() && !replace {
        return Err(sequence_error(core, &[keys::LOAD_INCOMPATIBLE]).into());
    }
    let at = recorder_column(core)?;
    for rec in set.records() {
        rec.put(at, recorder.clone());
    }
    let recorder = to_field(app, recorder_field(core)?, &recorder)?;
    let rows = take_rows(ex, tables, set)?;
    let bytes = rows
        .iter()
        .fold(0u64, |n, r| n.saturating_add(budget::stored_row(r)));
    budget::reserve(ex, bytes.saturating_mul(2))?;
    let taken = txn
        .with_write(app, |w| -> StoreResult<bool> {
            let old = tables
                .recorded(&*w, &recorder)?
                .collect::<StoreResult<Vec<(RowHandle, Row)>>>()?;
            let new: Vec<Vec<FieldValue>> = rows.iter().map(|r| tables.combination(r)).collect();
            if !replace {
                let old: Vec<_> = old.iter().map(|(_, r)| tables.combination(r)).collect();
                if new
                    .iter()
                    .any(|n| old.iter().any(|o| tables.same_combination(o, n)))
                {
                    return Ok(true);
                }
            } else {
                for (h, _) in &old {
                    w.delete(tables.main, *h)?;
                }
            }
            for row in &rows {
                w.insert(tables.main, row)?;
            }
            if replace && !tables.parts.is_empty() {
                let mut gone: Vec<Vec<FieldValue>> = Vec::new();
                for (_, row) in &old {
                    let c = tables.combination(row);
                    if !new
                        .iter()
                        .chain(&gone)
                        .any(|n| tables.same_combination(n, &c))
                    {
                        gone.push(c);
                    }
                }
                for c in gone {
                    if tables.any_record(&*w, &c)? {
                        continue;
                    }
                    while let Some((h, _)) = tables.bound_row(&*w, &c)? {
                        w.delete(tables.bounds, h)?;
                    }
                }
            }
            Ok(false)
        })
        .map_err(|e| e.call_error(ex))?;
    if taken {
        return Err(sequence_error(core, &[keys::RECORD_KEY_NOT_UNIQUE]).into());
    }
    if !replace {
        set.replace_records(Vec::new());
    }
    core.modified.set(false);
    handlers(ex, Event::OnWrite)?;
    let registration =
        crate::changes::Registration::for_write(ex, app, core.obj, &exchange, auto_before)?;
    if let Some(reg) = &registration {
        let key = reg.changes.key_recorder(&recorder)?;
        let mut nodes = Vec::new();
        txn.with_write(app, |w| {
            nodes = reg.nodes(&*w)?;
            reg.apply(w, &nodes, &key)
        })
        .map_err(|e| e.call_error(ex))?;
        reg.done(&nodes);
    }
    crate::commit_guard::guard(app, txn, core.obj);
    Ok(())
}

fn recorder_field(core: &SetCore) -> Result<&crate::model::FieldDef, HostError> {
    core.def()
        .fields
        .iter()
        .find(|f| f.std == Some(StdAttr::Recorder))
        .ok_or_else(|| internal("a sequence without a recorder"))
}

fn recorder_column(core: &SetCore) -> Result<usize, HostError> {
    (core.cols()?.iter())
        .position(|c| c.std == Some(StdAttr::Recorder))
        .ok_or_else(|| internal("a sequence without a recorder"))
}

fn take_rows(ex: &mut Execution, tables: &Tables<'_>, set: &Rc<RecordSet>) -> CallResult<Vec<Row>> {
    let core = &set.core;
    let cols = core.cols()?;
    let fields = store::column_fields(core, &cols, tables.mi)?;
    let hints = store::hints_of(core, &cols, &fields, tables.mi)?;
    let area = tables.area_of_records();
    let mut rows = Vec::new();
    let mut kept: Vec<Rc<Record>> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for rec in set.records() {
        ex.charge(1)?;
        let mut row = store::row_of(core, tables.mi, &cols, &fields, &hints, &rec)?;
        for (f, v) in &area {
            if let Some(slot) = row.get_mut(usize::from(f.0)) {
                *slot = v.clone();
            }
        }
        let key: Vec<String> = tables
            .combination(&row)
            .iter()
            .map(|v| match v {
                FieldValue::Number(_) | FieldValue::String(_) => {
                    format!("{:?}", store::key_part(&tables.collation, v))
                }
                other => format!("{other:?}"),
            })
            .collect();
        if seen.insert(key) {
            rows.push(row);
            kept.push(rec);
        }
    }
    set.replace_records(kept);
    Ok(rows)
}

pub(crate) fn admit_read(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<()> {
    store::admit_user_read(ex, app, obj, false)
}

pub(crate) fn admit_write(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<()> {
    store::admit_user_write(ex, app, obj, Mode::Replace, false)
}

impl RecordSet {
    pub(crate) fn add_filled(
        &self,
        ex: &mut Execution,
        period: Value,
        cells: Vec<(usize, Value)>,
    ) -> CallResult<()> {
        let cols = self.core.cols()?;
        let rec = Record::blank(ex, &self.core, cols.clone())?;
        for (i, c) in cols.iter().enumerate() {
            if c.std == Some(StdAttr::Period) {
                rec.assign(ex, i, period.clone())?;
            }
            let super::Source::Field(field) = c.source else {
                continue;
            };
            if let Some((_, v)) = cells.iter().find(|(f, _)| *f == field) {
                rec.assign(ex, i, v.clone())?;
            }
        }
        self.state.borrow_mut().records.push(rec);
        Ok(())
    }

    pub(crate) fn set_period(&self, period: &Value) -> Result<(), HostError> {
        let cols = self.core.cols()?;
        let at = cols
            .iter()
            .position(|c| c.std == Some(StdAttr::Period))
            .ok_or_else(|| internal("a sequence without a period"))?;
        for rec in self.records() {
            rec.put(at, period.clone());
        }
        Ok(())
    }
}
