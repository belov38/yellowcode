use crate::Application;
use crate::model::ObjId;
use bsl_vm::HostError;
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::storage::{FieldId, IndexId, SeparatorInfo, StorageMap, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn, RowHandle, StoreResult, WriteTxn};
use std::collections::HashMap;
use std::ops::Bound;

struct Totals {
    table: TableId,
    from: Vec<usize>,
    period: usize,
    dims: Vec<usize>,
    index: IndexId,
    alone: bool,
    key: Vec<usize>,
    direction: Direction,
}

struct Settings {
    table: TableId,
    using: usize,
    areas: Vec<(usize, usize)>,
}

pub(crate) struct Slices {
    main: TableId,
    index: IndexId,
    key: Vec<usize>,
    period: usize,
    by_position: bool,
    active: Option<usize>,
    area: Vec<usize>,
    settings: Option<Settings>,
    collation: bsl_prim::IcuCollation,
    totals: Vec<Totals>,
}

fn separator(info: &TableInfo, of: &SeparatorInfo) -> Option<usize> {
    (info.separators.iter())
        .find(|s| s.common_attribute == of.common_attribute)
        .map(|s| usize::from(s.field.0))
}

fn by_dims(info: &TableInfo, keyed: &[usize], period: FieldId) -> Option<(IndexId, Vec<usize>)> {
    info.indexes.iter().enumerate().find_map(|(i, ix)| {
        let rest = ix.fields.get(ix.prefix..)?;
        let dims = rest.get(..keyed.len())?;
        let whole = !ix.absent
            && ix.prefix == info.separators.len()
            && rest.get(keyed.len()) == Some(&period)
            && (dims.iter()).all(|f| keyed.contains(&usize::from(f.0)));
        let fields = ix.fields.get(..ix.prefix + keyed.len())?;
        whole.then_some(())?;
        let index = IndexId::Named(u16::try_from(i).ok()?);
        Some((index, fields.iter().map(|f| usize::from(f.0)).collect()))
    })
}

impl Slices {
    pub(crate) fn of(app: &Application, reg: ObjId) -> Result<Option<Slices>, HostError> {
        let model = app.model();
        let def = model.obj(reg);
        let Some(st) = model.storage_of(reg) else {
            return Ok(None);
        };
        let table = |name: &str| (st.service.iter().find(|(p, _)| p == name)).map(|(_, t)| *t);
        let tables = [
            (role::TOTALS_SLICE_LAST, Direction::Backward),
            (role::TOTALS_SLICE_FIRST, Direction::Forward),
        ];
        let tables: Vec<(TableId, Direction)> = (tables.into_iter())
            .filter_map(|(name, d)| Some((table(name)?, d)))
            .collect();
        if tables.is_empty() {
            return Ok(None);
        }
        let map: &StorageMap = app.store().storage();
        let refuse = |what: &str| {
            HostError::not_implemented(
                "РегистрСведенийНаборЗаписей",
                &format!("Записать: итоги среза {}: {what}", def.name),
            )
        };
        let main = map.table(st.main);
        let period = main
            .field_by_std(StdField::Period)
            .ok_or_else(|| refuse("регистр без периода"))?;
        let dims: Vec<usize> = (def.fields.iter().zip(&st.fields))
            .filter(|(f, _)| f.role == crate::model::FieldRole::Dimension)
            .map(|(_, f)| f.map(|f| usize::from(f.0)))
            .collect::<Option<_>>()
            .ok_or_else(|| refuse("измерение без поля"))?;
        let (index, key) =
            by_dims(main, &dims, period).ok_or_else(|| refuse("нет индекса по измерениям"))?;
        let same = |info: &TableInfo, i: usize| -> Option<usize> {
            if let Some(s) = (info.separators.iter()).find(|s| usize::from(s.field.0) == i) {
                return separator(main, s);
            }
            let f = info.fields.get(i)?;
            main.fields.iter().position(|m| match (f.std, f.md) {
                (Some(std), _) => m.std == Some(std),
                (None, Some(md)) => m.md == Some(md) && m.std.is_none(),
                (None, None) => false,
            })
        };
        let mut totals = Vec::with_capacity(tables.len());
        for (t, direction) in tables {
            let info = map.table(t);
            let from: Vec<usize> = (0..info.fields.len())
                .map(|i| same(info, i))
                .collect::<Option<_>>()
                .ok_or_else(|| refuse("поле таблицы не из регистра"))?;
            let period = info
                .field_by_std(StdField::Period)
                .ok_or_else(|| refuse("таблица без периода"))?;
            let own: Vec<usize> = (from.iter().enumerate())
                .filter(|(_, m)| dims.contains(m))
                .map(|(i, _)| i)
                .collect();
            let with_period = by_dims(info, &own, period);
            let alone = with_period.is_none();
            let found = with_period
                .or_else(|| only_dims(info, &own))
                .filter(|_| own.len() == dims.len());
            let (index, fields) = found.ok_or_else(|| refuse("нет индекса таблицы"))?;
            let key = (fields.iter())
                .map(|i| from.get(*i).copied())
                .collect::<Option<_>>()
                .ok_or_else(|| refuse("ключ таблицы"))?;
            totals.push(Totals {
                table: t,
                from,
                period: usize::from(period.0),
                dims: own,
                index,
                alone,
                key,
                direction,
            });
        }
        let settings = match table(role::INFORMATION_REGISTER_TOTALS_OPTIONS) {
            None => None,
            Some(t) => {
                let info = map.table(t);
                let using = info
                    .field_by_std(StdField::SliceUsing)
                    .ok_or_else(|| refuse("настройка использования"))?;
                let areas = (info.separators.iter())
                    .map(|s| Some((usize::from(s.field.0), separator(main, s)?)))
                    .collect::<Option<_>>()
                    .ok_or_else(|| refuse("разделитель настроек"))?;
                Some(Settings {
                    table: t,
                    using: usize::from(using.0),
                    areas,
                })
            }
        };
        Ok(Some(Slices {
            main: st.main,
            index,
            key,
            period: usize::from(period.0),
            by_position: def.behavior.periodicity
                == Some(crate::model::Periodicity::RecorderPosition),
            active: (main.field_by_std(StdField::Active)).map(|f| usize::from(f.0)),
            area: (main.separators.iter())
                .map(|s| usize::from(s.field.0))
                .collect(),
            settings,
            collation: bsl_prim::IcuCollation::new(&app.options().locale),
            totals,
        }))
    }

    fn used(&self, txn: &dyn ReadTxn, row: &Row) -> StoreResult<bool> {
        let Some(Settings {
            table,
            using,
            areas,
        }) = &self.settings
        else {
            return Ok(true);
        };
        for item in txn.scan(*table)? {
            let (_, own) = item?;
            if areas.iter().all(|(a, b)| own.get(*a) == row.get(*b)) {
                return Ok(own.get(*using) != Some(&FieldValue::Bool(false)));
            }
        }
        Ok(true)
    }

    pub(crate) fn refresh<'r>(
        &self,
        w: &mut dyn WriteTxn,
        removed: impl Iterator<Item = &'r Row>,
        added: impl Iterator<Item = &'r Row>,
    ) -> StoreResult<()> {
        let mut keys: HashMap<Vec<Vec<u8>>, usize> = HashMap::new();
        let mut touched: Vec<(&Row, Vec<&FieldValue>)> = Vec::new();
        for (row, out) in removed.map(|r| (r, true)).chain(added.map(|r| (r, false))) {
            let key = (cells(row, &self.key).iter())
                .map(|v| crate::recordset::store::key_part(&self.collation, v))
                .collect();
            let at = *(keys.entry(key)).or_insert_with(|| {
                touched.push((row, Vec::new()));
                touched.len() - 1
            });
            if out
                && self.is_active(row)
                && let (Some((_, periods)), Some(p)) = (touched.get_mut(at), row.get(self.period))
            {
                periods.push(p);
            }
        }
        let mut used: HashMap<String, bool> = HashMap::new();
        for (row, gone) in touched {
            let area = format!("{:?}", cells(row, &self.area));
            let used = match used.get(&area) {
                Some(used) => *used,
                None => {
                    let now = self.used(&*w, row)?;
                    used.insert(area, now);
                    now
                }
            };
            if !used {
                continue;
            }
            for t in &self.totals {
                let mut last = self.last(&*w, row, t)?;
                let own = cells(row, &t.key);
                let at = bound(&own);
                let stored = w
                    .range(t.table, t.index, at, at, Direction::Forward)?
                    .collect::<StoreResult<Vec<(RowHandle, Row)>>>()?;
                let again = (stored.iter())
                    .any(|(_, old)| old.get(t.period).is_some_and(|p| gone.contains(&p)));
                if let ([(h, old)], [fresh]) = (stored.as_slice(), last.as_slice()) {
                    let mut fresh = fresh.clone();
                    for d in t.dims.iter().filter(|_| !again) {
                        if let (Some(new), Some(old)) = (fresh.get_mut(*d), old.get(*d)) {
                            new.clone_from(old);
                        }
                    }
                    if fresh != *old {
                        w.update(t.table, *h, &fresh)?;
                    }
                    continue;
                }
                let same = |a: &Row, b: &Row| {
                    (a.iter().zip(b).enumerate())
                        .all(|(i, (a, b))| a == b || !again && t.dims.contains(&i))
                };
                let mut left = last.clone();
                let whole = !stored.is_empty()
                    && stored.iter().all(|(_, old)| {
                        let at = left.iter().position(|x| same(x, old));
                        at.map(|i| left.remove(i)).is_some()
                    });
                if whole && (left.is_empty() || !again) {
                    continue;
                }
                if t.alone {
                    last.truncate(1);
                }
                for (h, _) in &stored {
                    w.delete(t.table, *h)?;
                }
                for fresh in &last {
                    w.insert(t.table, fresh)?;
                }
            }
        }
        Ok(())
    }

    fn is_active(&self, row: &Row) -> bool {
        (self.active).is_none_or(|a| row.get(a) == Some(&FieldValue::Bool(true)))
    }

    fn last(&self, txn: &dyn ReadTxn, row: &Row, t: &Totals) -> StoreResult<Vec<Row>> {
        let key = cells(row, &self.key);
        let at = bound(&key);
        let mut out: Vec<Row> = Vec::new();
        let mut period = None;
        for item in txn.range(self.main, self.index, at, at, t.direction)? {
            let (_, row) = item?;
            if !self.is_active(&row) {
                continue;
            }
            let own = row.get(self.period).cloned();
            if !out.is_empty() && own != period {
                break;
            }
            period = own;
            out.push(cells(&row, &t.from));
            if self.by_position {
                break;
            }
        }
        if t.direction == Direction::Backward {
            out.reverse();
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceDifference {
    pub register: String,
    pub first: bool,
    pub keys: u64,
}

impl Slices {
    fn differences(
        &self,
        txn: &dyn ReadTxn,
        t: &Totals,
        width: usize,
        mut on: impl FnMut(Row),
    ) -> StoreResult<()> {
        let mut used: HashMap<String, bool> = HashMap::new();
        let mut is_used = |row: &Row| -> StoreResult<bool> {
            let area = format!("{:?}", cells(row, &self.area));
            if let Some(used) = used.get(&area) {
                return Ok(*used);
            }
            let now = self.used(txn, row)?;
            used.insert(area, now);
            Ok(now)
        };
        let any = Bound::Unbounded;
        let kept: Vec<usize> = (self.key.iter().chain(&t.key).chain(&self.area).copied()).collect();
        let slim = |row: Row| -> Row {
            (row.into_iter().enumerate())
                .map(|(i, v)| {
                    if kept.contains(&i) {
                        v
                    } else {
                        FieldValue::Null
                    }
                })
                .collect()
        };
        let mut before: Option<Vec<Vec<u8>>> = None;
        for item in txn.range(self.main, self.index, any, any, Direction::Forward)? {
            let (_, row) = item?;
            let key = (cells(&row, &self.key).iter())
                .map(|v| crate::recordset::store::key_part(&self.collation, v))
                .collect();
            if before.as_ref() == Some(&key) {
                continue;
            }
            before = Some(key);
            if is_used(&row)? && self.differs(txn, &row, t)? {
                on(slim(row));
            }
        }
        for item in txn.scan(t.table)? {
            let (_, own) = item?;
            let mut row: Row = vec![FieldValue::Null; width];
            for (value, at) in own.into_iter().zip(&t.from) {
                if let Some(slot) = row.get_mut(*at) {
                    *slot = value;
                }
            }
            if is_used(&row)? && self.last(txn, &row, t)?.is_empty() {
                on(slim(row));
            }
        }
        Ok(())
    }

    fn differs(&self, txn: &dyn ReadTxn, row: &Row, t: &Totals) -> StoreResult<bool> {
        let plain = |mut row: Row| {
            for d in &t.dims {
                if let Some(v) = row.get_mut(*d) {
                    *v = FieldValue::Null;
                }
            }
            row
        };
        let mut left: Vec<Row> = self.last(txn, row, t)?.into_iter().map(plain).collect();
        if left.is_empty() {
            return Ok(false);
        }
        let own = cells(row, &t.key);
        let at = bound(&own);
        let mut stored = 0;
        for item in txn.range(t.table, t.index, at, at, Direction::Forward)? {
            let old = plain(item?.1);
            let Some(i) = left.iter().position(|x| *x == old) else {
                return Ok(true);
            };
            left.remove(i);
            stored += 1;
        }
        Ok(stored == 0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SliceReport {
    pub found: Vec<SliceDifference>,
    pub refused: Vec<(String, String)>,
    pub written: Vec<String>,
}

pub fn slice_differences(app: &Application) -> SliceReport {
    of_every(app, |report, name, slices, width| {
        let txn = app
            .store()
            .read()
            .map_err(|e| crate::read::store_error(&e))?;
        for t in &slices.totals {
            let mut keys = 0;
            slices
                .differences(&*txn, t, width, |_| keys += 1)
                .map_err(|e| crate::read::store_error(&e))?;
            if keys > 0 {
                report.found.push(difference(name, t, keys));
            }
        }
        Ok(())
    })
}

pub fn repair_slices(app: &Application) -> SliceReport {
    of_every(app, |report, name, slices, width| {
        for t in &slices.totals {
            let mut rows = Vec::new();
            {
                let txn = app
                    .store()
                    .read()
                    .map_err(|e| crate::read::store_error(&e))?;
                slices
                    .differences(&*txn, t, width, |row| rows.push(row))
                    .map_err(|e| crate::read::store_error(&e))?;
            }
            if rows.is_empty() {
                continue;
            }
            let table = app.store().storage().table(t.table).phys.clone();
            report.written.push(table);
            for part in rows.chunks(REPAIRED_AT_ONCE) {
                slices
                    .rebuild(app, t, part)
                    .map_err(|e| crate::read::store_error(&e))?;
            }
            let keys = u64::try_from(rows.len()).unwrap_or(u64::MAX);
            report.found.push(difference(name, t, keys));
        }
        Ok(())
    })
}

fn told(e: &HostError) -> String {
    let mut text = match &e.msg {
        bsl_vm::error::MsgRef::Text { ru, .. } => ru.clone(),
        bsl_vm::error::MsgRef::Key(k) => format!("{} {}{}", k.key, k.args.join(", "), k.suffix),
    };
    if let Some(arg) = &e.arg {
        text.push_str(&format!(" ({arg})"));
    }
    if let Some(bsl_vm::error::Cause::Host(cause)) = &e.cause {
        text.push_str(&format!(": {}", told(cause)));
    }
    text
}

const REPAIRED_AT_ONCE: usize = 10_000;

impl Slices {
    fn rebuild(&self, app: &Application, t: &Totals, keys: &[Row]) -> StoreResult<()> {
        let mut w = app.store().write(std::time::Duration::ZERO)?;
        for row in keys {
            let mut last = self.last(&*w, row, t)?;
            if t.alone {
                last.truncate(1);
            }
            let own = cells(row, &t.key);
            let at = bound(&own);
            let stored = w
                .range(t.table, t.index, at, at, Direction::Forward)?
                .map(|x| x.map(|(h, _)| h))
                .collect::<StoreResult<Vec<RowHandle>>>()?;
            for h in stored {
                w.delete(t.table, h)?;
            }
            for fresh in &last {
                w.insert(t.table, fresh)?;
            }
        }
        w.commit()
    }
}

fn of_every(
    app: &Application,
    mut on: impl FnMut(&mut SliceReport, &str, &Slices, usize) -> Result<(), HostError>,
) -> SliceReport {
    let mut report = SliceReport::default();
    for def in app
        .model()
        .of_kind(crate::model::ObjKind::InformationRegister)
    {
        let done = match Slices::of(app, def.id) {
            Ok(None) => continue,
            Ok(Some(slices)) => {
                let width = app.store().storage().table(slices.main).fields.len();
                on(&mut report, &def.name, &slices, width)
            }
            Err(e) => Err(e),
        };
        if let Err(e) = done {
            report.refused.push((def.name.clone(), told(&e)));
        }
    }
    report
}

fn difference(name: &str, t: &Totals, keys: u64) -> SliceDifference {
    SliceDifference {
        register: name.to_string(),
        first: t.direction == Direction::Forward,
        keys,
    }
}

fn cells(row: &Row, fields: &[usize]) -> Vec<FieldValue> {
    (fields.iter())
        .map(|i| row.get(*i).cloned().unwrap_or(FieldValue::Null))
        .collect()
}

fn bound(key: &[FieldValue]) -> Bound<&[FieldValue]> {
    match key {
        [] => Bound::Unbounded,
        key => Bound::Included(key),
    }
}

fn only_dims(info: &TableInfo, keyed: &[usize]) -> Option<(IndexId, Vec<usize>)> {
    info.indexes.iter().enumerate().find_map(|(i, ix)| {
        let dims = ix.fields.get(ix.prefix..)?;
        let whole = !ix.absent
            && ix.prefix == info.separators.len()
            && dims.len() == keyed.len()
            && dims.iter().all(|f| keyed.contains(&usize::from(f.0)));
        whole.then_some(())?;
        let index = IndexId::Named(u16::try_from(i).ok()?);
        Some((index, ix.fields.iter().map(|f| usize::from(f.0)).collect()))
    })
}
