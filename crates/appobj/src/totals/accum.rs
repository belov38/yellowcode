use super::{Change, Edit, Movement, RecordKind, TotalsPlan, refusal};
use crate::Application;
use crate::model::{AccumRegType, FieldRole, ObjDef, ObjKind};
use crate::read::store_error;
use bsl_prim::Number;
use bsl_vm::HostError;
use ibschema::fields::FieldValue;
use ibschema::logical::TypeCode;
use ibschema::names::{StdField, role};
use ibschema::storage::{FieldId, IndexId, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn, RowHandle};
use ibschema::totals::{
    CURRENT_TOTALS_PERIOD, MIN_PERIOD_INITIAL, OPT_PERIODICITY, OPT_REPETITION_FACTOR,
    SPLITTER_FILE_MODE, USE_TOTALS_ON,
};
use ibschema::values::Uuid16;
use ibschema::{DateTime, Numeric, Row};
use query_ir::convert::{number_from_q, number_to_q};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Bound;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Balance,
    Turnovers,
}

struct Layout {
    table: TableId,
    period: FieldId,
    dims: Vec<FieldId>,
    res: Vec<(FieldId, u32, u32)>,
    splitter: Option<FieldId>,
    hash: Option<DimHash>,
    index: IndexId,
    key: Vec<KeyPart>,
    area: Vec<(FieldId, FieldValue)>,
}

#[derive(Clone, Copy)]
enum KeyPart {
    Period,
    Dim(usize),
    Splitter,
    Hash,
}

struct Touched {
    period: DateTime,
    dims: Vec<FieldValue>,
    key: Vec<FieldValue>,
    found: Option<(RowHandle, Row)>,
    delta: Vec<Number>,
}

fn same_value(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Number(x), FieldValue::Number(y)) => x.eq_value(y),
        _ => a == b,
    }
}

fn same_dims(a: &[FieldValue], b: &[FieldValue]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_value(x, y))
}

#[derive(Default)]
struct Places(HashMap<u64, Vec<usize>>);

impl Places {
    fn hash(period: DateTime, dims: &[FieldValue]) -> u64 {
        let mut h = DefaultHasher::new();
        let date = |d: DateTime, h: &mut DefaultHasher| {
            (d.year, d.month, d.day, d.hour, d.minute, d.second).hash(h);
        };
        date(period, &mut h);
        for v in dims {
            match v {
                FieldValue::Ref { table, id } => (table, id).hash(&mut h),
                FieldValue::String(s) => s.hash(&mut h),
                FieldValue::Date(d) => date(*d, &mut h),
                FieldValue::Bool(b) => b.hash(&mut h),
                FieldValue::Number(n) => {
                    let (int, frac) = n
                        .digits()
                        .split_at(n.digits().len().saturating_sub(n.scale() as usize));
                    let int = int.iter().skip_while(|d| **d == 0);
                    let frac = frac.iter().rev().skip_while(|d| **d == 0);
                    int.for_each(|d| d.hash(&mut h));
                    frac.for_each(|d| d.hash(&mut h));
                }
                _ => {}
            }
        }
        h.finish()
    }

    fn at(
        &mut self,
        period: DateTime,
        dims: &[FieldValue],
        next: usize,
        same: impl Fn(usize) -> bool,
    ) -> (usize, bool) {
        let places = self.0.entry(Places::hash(period, dims)).or_default();
        match places.iter().find(|i| same(**i)) {
            Some(i) => (*i, true),
            None => {
                places.push(next);
                (next, false)
            }
        }
    }
}

pub(crate) fn service(app: &Application, def: &ObjDef, name: &str) -> Option<TableId> {
    app.model()
        .storage_of(def.id)?
        .service
        .iter()
        .find(|(r, _)| r == name)
        .map(|(_, t)| *t)
}

pub(crate) fn std_value<'r>(
    info: &TableInfo,
    row: &'r Row,
    std: StdField,
) -> Option<&'r FieldValue> {
    row.get(usize::from(info.field_by_std(std)?.0))
}

fn put(row: &mut Row, f: FieldId, v: FieldValue) {
    if let Some(slot) = row.get_mut(usize::from(f.0)) {
        *slot = v;
    }
}

fn is_zero(n: &Numeric) -> bool {
    n.digits().iter().all(|d| *d == 0)
}

pub(super) fn settings_row(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    t: TableId,
    refusal: &dyn Fn(&str) -> HostError,
) -> Result<Option<(RowHandle, Row)>, HostError> {
    let map = app.store().storage();
    let info = map.table(t);
    let area = if def.kind == ObjKind::AccountingRegister {
        Vec::new()
    } else {
        super::acc::area_of(app, info, &def.name)
            .map_err(|_| refusal("разделённые настройки без области данных"))?
    };
    let mine = |row: &Row| {
        matches!(std_value(info, row, StdField::RegId), Some(FieldValue::Uuid(u)) if *u == def.md)
            && area
                .iter()
                .all(|(f, v)| row.get(usize::from(f.0)).is_some_and(|x| same_value(x, v)))
    };
    let mut found = None;
    for r in view.scan(t).map_err(|e| store_error(&e))? {
        let (h, row) = r.map_err(|e| store_error(&e))?;
        if mine(&row) {
            if found.is_some() {
                return Err(refusal("несколько строк настроек итогов"));
            }
            found = Some((h, row));
        }
    }
    Ok(found)
}

fn settings(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    kind: Kind,
    splitter: bool,
) -> Result<(Calc, Vec<Edit>), HostError> {
    let map = app.store().storage();
    let name = &def.name;
    let t = service(app, def, role::ACCUMULATION_REGISTER_TOTALS_OPTIONS)
        .ok_or_else(|| refusal(name, "нет таблицы настроек итогов"))?;
    let info = map.table(t);
    let mut made = Vec::new();
    let row = match settings_row(app, view, def, t, &|what| refusal(name, what))? {
        Some((_, row)) => row,
        None if !splitter && info.separators.is_empty() => {
            let row = initial_settings(info, def)?;
            made.push(Edit::Insert {
                table: t,
                values: row.clone(),
            });
            row
        }
        None => return Err(refusal(name, "нет строки настроек итогов")),
    };
    let on = Numeric::from_i64(i64::from(USE_TOTALS_ON));
    if !matches!(std_value(info, &row, StdField::UseTotals), Some(FieldValue::Number(n)) if n.eq_value(&on))
    {
        return Err(refusal(name, "использование итогов выключено"));
    }
    let current = match std_value(info, &row, StdField::ActualPeriod) {
        Some(FieldValue::Bool(true)) => true,
        Some(FieldValue::Bool(false)) if kind == Kind::Balance => false,
        _ => return Err(refusal(name, "нет текущих итогов")),
    };
    let calculated = match std_value(info, &row, StdField::Period) {
        Some(FieldValue::Date(d)) if *d != DateTime::EMPTY => Some(*d),
        Some(FieldValue::Date(_) | FieldValue::Null) | None => None,
        Some(_) => return Err(refusal(name, "период рассчитанных итогов не дата")),
    };
    match (kind, calculated) {
        (Kind::Balance, Some(p)) if p != month_start(p) => {
            return Err(refusal(name, "период рассчитанных итогов не начало месяца"));
        }
        (Kind::Turnovers, Some(_)) => {
            return Err(refusal(name, "рассчитанные итоги оборотов"));
        }
        _ => {}
    }
    let first = match std_value(info, &row, StdField::MinCalculatedPeriod) {
        Some(FieldValue::Date(d)) if *d != DateTime::EMPTY => {
            if *d != month_start(*d) {
                return Err(refusal(name, "первый рассчитанный период не начало месяца"));
            }
            Some(*d)
        }
        Some(FieldValue::Date(_) | FieldValue::Null) | None => None,
        Some(_) => return Err(refusal(name, "первый рассчитанный период не дата")),
    };
    if !current && calculated.is_none() {
        return Err(refusal(name, "нет ни текущих, ни рассчитанных итогов"));
    }
    if let Some(t) = service(app, def, role::ACCUMULATION_REGISTERS_AGGREGATES_OPTIONS) {
        let info = map.table(t);
        match settings_row(app, view, def, t, &|what| refusal(name, what))? {
            Some((_, row))
                if matches!(
                    std_value(info, &row, StdField::AggMode),
                    Some(FieldValue::Bool(false))
                ) => {}
            Some(_) => return Err(refusal(name, "режим агрегатов")),
            None => {
                let area = super::acc::area_of(app, info, name)?;
                made.push(Edit::Insert {
                    table: t,
                    values: initial_aggregates(info, def, &area)?,
                });
            }
        }
    }
    let calc = Calc {
        current,
        last: calculated,
        first,
    };
    Ok((calc, made))
}

fn initial_aggregates(
    info: &TableInfo,
    def: &ObjDef,
    area: &[(FieldId, FieldValue)],
) -> Result<Row, HostError> {
    let number = |n: i64| FieldValue::Number(Numeric::from_i64(n));
    info.fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            if let Some((_, v)) = area.iter().find(|(a, _)| usize::from(a.0) == i) {
                return Ok(v.clone());
            }
            Ok(match f.std {
                Some(StdField::RegId) => FieldValue::Uuid(def.md),
                Some(StdField::AggMode) => FieldValue::Bool(false),
                Some(StdField::EnableUse) => FieldValue::Bool(true),
                Some(StdField::FillStartDate | StdField::FillEndDate) => {
                    FieldValue::Date(DateTime::EMPTY)
                }
                Some(StdField::DeltaPeriodic | StdField::BufferPeriodic) => number(2),
                Some(StdField::State) => number(0),
                _ => return Err(refusal(&def.name, "в настройках агрегатов другие поля")),
            })
        })
        .collect()
}

fn initial_settings(info: &TableInfo, def: &ObjDef) -> Result<Row, HostError> {
    let number = |n: u32| FieldValue::Number(Numeric::from_i64(i64::from(n)));
    info.fields
        .iter()
        .map(|f| {
            Ok(match f.std {
                Some(StdField::RegId) => FieldValue::Uuid(def.md),
                Some(StdField::Period | StdField::MinCalculatedPeriod) => {
                    FieldValue::Date(DateTime::EMPTY)
                }
                Some(StdField::ActualPeriod) => FieldValue::Bool(true),
                Some(StdField::Periodicity) => number(OPT_PERIODICITY),
                Some(StdField::RepetitionFactor) => number(OPT_REPETITION_FACTOR),
                Some(StdField::UseTotals) => number(USE_TOTALS_ON),
                Some(StdField::MinPeriod) => FieldValue::Date(MIN_PERIOD_INITIAL),
                Some(StdField::UseSplitter) => FieldValue::Bool(false),
                _ => return Err(refusal(&def.name, "в настройках итогов другие поля")),
            })
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Calc {
    current: bool,
    last: Option<DateTime>,
    first: Option<DateTime>,
}

pub(super) fn field_by_md(info: &TableInfo, md: Uuid16) -> Option<FieldId> {
    let i = info.fields.iter().position(|f| f.md == Some(md))?;
    Some(FieldId(u16::try_from(i).ok()?))
}

impl Layout {
    fn new(app: &Application, def: &ObjDef, table: TableId) -> Result<Layout, HostError> {
        let name = &def.name;
        let info = app.store().storage().table(table);
        let area = super::acc::area_of(app, info, name)?;
        let period = info
            .field_by_std(StdField::Period)
            .ok_or_else(|| refusal(name, "таблица итогов без периода"))?;
        let splitter = info.field_by_std(StdField::Splitter);
        let mut dims = Vec::new();
        let mut res = Vec::new();
        for f in &def.fields {
            let Some(md) = f.md else { continue };
            match f.role {
                FieldRole::Dimension => {
                    dims.push(field_by_md(info, md).ok_or_else(|| {
                        refusal(name, &format!("измерение {} не в итогах", f.name))
                    })?)
                }
                FieldRole::Resource => {
                    let not_number = || refusal(name, &format!("ресурс {} не число", f.name));
                    let id = field_by_md(info, md)
                        .ok_or_else(|| refusal(name, &format!("ресурс {} не в итогах", f.name)))?;
                    let types = info.field(id).map(|f| f.types.as_slice());
                    let Some([t]) = types else {
                        return Err(not_number());
                    };
                    if t.code != TypeCode::N {
                        return Err(not_number());
                    }
                    res.push((id, t.length, t.precision));
                }
                _ => {}
            }
        }
        let hashed = super::dim_hash::of_totals(info, def)?;
        let hash = info
            .field_by_std(StdField::DimHash)
            .zip(hashed)
            .map(|(field, dims)| DimHash { field, dims });
        let keyed = 1 + dims.len() + usize::from(splitter.is_some()) + usize::from(hash.is_some());
        if info.fields.len() != area.len() + keyed + res.len() {
            return Err(refusal(name, "в таблице итогов другие поля"));
        }
        let part = |f: FieldId| {
            if f == period {
                Some(KeyPart::Period)
            } else if Some(f) == splitter {
                Some(KeyPart::Splitter)
            } else if hash.as_ref().is_some_and(|h| h.field == f) {
                Some(KeyPart::Hash)
            } else {
                dims.iter().position(|d| *d == f).map(KeyPart::Dim)
            }
        };
        let in_key = keyed - hash.as_ref().map_or(0, |h| h.dims.len());
        let index = info.indexes.iter().enumerate().find(|(_, ix)| {
            ix.unique == hash.is_none()
                && !ix.absent
                && ix.prefix == area.len()
                && ix.fields.len() == area.len() + in_key
                && ix.fields.iter().skip(ix.prefix).all(|f| part(*f).is_some())
        });
        let Some((k, ix)) = index else {
            return Err(refusal(name, "нет уникального индекса итогов"));
        };
        let area = ix
            .fields
            .iter()
            .take(ix.prefix)
            .map(|f| area.iter().find(|(a, _)| a == f).cloned())
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| refusal(name, "разделители индекса итогов"))?;
        let key: Vec<KeyPart> = ix.fields.iter().filter_map(|f| part(*f)).collect();
        let splitter_at = key.iter().position(|p| matches!(p, KeyPart::Splitter));
        if splitter_at.is_some_and(|i| i + 1 != key.len()) {
            return Err(refusal(name, "разделитель итогов не последний в индексе"));
        }
        let index = u16::try_from(k)
            .map(IndexId::Named)
            .map_err(|_| refusal(name, "нет уникального индекса итогов"))?;
        Ok(Layout {
            table,
            period,
            dims,
            res,
            splitter,
            hash,
            index,
            key,
            area,
        })
    }

    fn has_months(&self, view: &dyn ReadTxn) -> Result<bool, HostError> {
        let area: Vec<FieldValue> = self.area.iter().map(|(_, v)| v.clone()).collect();
        let whole = if area.is_empty() {
            Bound::Unbounded
        } else {
            Bound::Included(area.as_slice())
        };
        let mut rows = view
            .range(self.table, self.index, whole, whole, Direction::Forward)
            .map_err(|e| store_error(&e))?;
        let Some(first) = rows.next() else {
            return Ok(false);
        };
        let (_, row) = first.map_err(|e| store_error(&e))?;
        Ok(row.get(usize::from(self.period.0)) != Some(&FieldValue::Date(CURRENT_TOTALS_PERIOD)))
    }

    fn in_key(&self, i: usize) -> bool {
        self.key
            .iter()
            .any(|p| matches!(p, KeyPart::Dim(n) if *n == i))
    }

    fn key_dims(
        &self,
        collation: &mut Option<bsl_prim::IcuCollation>,
        locale: &str,
        dims: &[FieldValue],
    ) -> Vec<FieldValue> {
        let part = |(i, v): (usize, &FieldValue)| match v {
            FieldValue::String(_) if self.in_key(i) => {
                let collation =
                    collation.get_or_insert_with(|| bsl_prim::IcuCollation::new(locale));
                let key = crate::recordset::store::key_part(collation, v);
                FieldValue::String(key.into_iter().map(char::from).collect())
            }
            other => other.clone(),
        };
        dims.iter().enumerate().map(part).collect()
    }

    fn find(
        &self,
        view: &dyn ReadTxn,
        name: &str,
        period: DateTime,
        dims: &[FieldValue],
    ) -> Result<Option<(RowHandle, Row)>, HostError> {
        let hash = self.hash_of(name, dims)?;
        let mut prefix: Vec<FieldValue> = self.area.iter().map(|(_, v)| v.clone()).collect();
        prefix.extend(self.key.iter().filter_map(|p| match p {
            KeyPart::Period => Some(FieldValue::Date(period)),
            KeyPart::Dim(i) => dims.get(*i).cloned(),
            KeyPart::Hash => hash.clone(),
            KeyPart::Splitter => None,
        }));
        let rows = view
            .range(
                self.table,
                self.index,
                Bound::Included(&prefix),
                Bound::Included(&prefix),
                Direction::Forward,
            )
            .map_err(|e| store_error(&e))?;
        let mut found = None;
        for r in rows {
            let (h, row) = r.map_err(|e| store_error(&e))?;
            if let Some(hash) = &self.hash
                && !hash.dims.iter().all(|i| {
                    let stored = self.dims.get(*i).and_then(|f| row.get(usize::from(f.0)));
                    stored
                        .zip(dims.get(*i))
                        .is_some_and(|(x, v)| same_value(x, v))
                })
            {
                continue;
            }
            let same = row.get(usize::from(self.period.0)) == Some(&FieldValue::Date(period))
                && self.dims.iter().zip(dims).enumerate().all(|(i, (f, v))| {
                    row.get(usize::from(f.0)).is_some_and(|x| match (x, v) {
                        (FieldValue::String(_), FieldValue::String(_)) => self.in_key(i) || x == v,
                        _ => same_value(x, v),
                    })
                });
            if !same {
                return Err(refusal(name, "строка итогов с ключом, равным по индексу"));
            }
            if let Some(s) = self.splitter
                && !matches!(row.get(usize::from(s.0)), Some(FieldValue::Number(n)) if is_zero(n))
            {
                return Err(refusal(name, "строка итогов с разделителем"));
            }
            if found.is_some() {
                return Err(refusal(name, "две строки итогов одного ключа"));
            }
            found = Some((h, row));
        }
        Ok(found)
    }

    fn resources(&self, name: &str, row: &Row) -> Result<Vec<Number>, HostError> {
        self.res
            .iter()
            .map(|(f, _, _)| match row.get(usize::from(f.0)) {
                Some(FieldValue::Number(n)) => Ok(number_to_q(n)),
                _ => Err(refusal(name, "ресурс итогов не число")),
            })
            .collect()
    }

    fn stored(&self, name: &str, k: usize, v: &Number) -> Result<Numeric, HostError> {
        let overflow = || refusal(name, "переполнение ресурса итогов");
        let (_, length, precision) = self.res.get(k).copied().ok_or_else(overflow)?;
        let n = number_from_q(v).ok_or_else(overflow)?;
        let digits = n.digits();
        let (int, frac) = digits.split_at(digits.len().saturating_sub(n.scale() as usize));
        let int = int.iter().skip_while(|d| **d == 0).count();
        let frac = frac.iter().rposition(|d| *d != 0).map_or(0, |i| i + 1);
        if int > length.saturating_sub(precision) as usize || frac > precision as usize {
            return Err(overflow());
        }
        Ok(n)
    }

    fn new_row(
        &self,
        name: &str,
        info: &TableInfo,
        t: &Touched,
        res: Vec<Numeric>,
    ) -> Result<Row, HostError> {
        let mut row = vec![FieldValue::Null; info.fields.len()];
        put(&mut row, self.period, FieldValue::Date(t.period));
        for (f, v) in &self.area {
            put(&mut row, *f, v.clone());
        }
        for (f, v) in self.dims.iter().zip(&t.dims) {
            put(&mut row, *f, v.clone());
        }
        for ((f, _, _), v) in self.res.iter().zip(res) {
            put(&mut row, *f, FieldValue::Number(v));
        }
        if let Some(s) = self.splitter {
            let zero = Numeric::from_i64(i64::from(SPLITTER_FILE_MODE));
            put(&mut row, s, FieldValue::Number(zero));
        }
        if let (Some(h), Some(v)) = (&self.hash, self.hash_of(name, &t.dims)?) {
            put(&mut row, h.field, v);
        }
        Ok(row)
    }

    fn hash_of(&self, name: &str, dims: &[FieldValue]) -> Result<Option<FieldValue>, HostError> {
        self.hash
            .as_ref()
            .map(|h| super::dim_hash::value(name, &h.dims, dims))
            .transpose()
    }
}

struct DimHash {
    field: FieldId,
    dims: Vec<usize>,
}

fn month_start(d: DateTime) -> DateTime {
    DateTime {
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        ..d
    }
}

fn next_month(d: DateTime) -> DateTime {
    if d.month >= 12 {
        DateTime {
            year: d.year.saturating_add(1),
            month: 1,
            ..d
        }
    } else {
        DateTime {
            month: d.month + 1,
            ..d
        }
    }
}

fn periods(kind: Kind, calc: Calc, period: DateTime) -> Vec<DateTime> {
    let Some(last) = calc.last.filter(|_| kind == Kind::Balance) else {
        return vec![match kind {
            Kind::Balance => CURRENT_TOTALS_PERIOD,
            Kind::Turnovers => month_start(period),
        }];
    };
    let mut out = Vec::new();
    let mut p = next_month(month_start(period));
    if let Some(first) = calc.first {
        p = p.max(first);
    }
    while p <= last {
        out.push(p);
        p = next_month(p);
    }
    if calc.current {
        out.push(CURRENT_TOTALS_PERIOD);
    }
    out
}

fn signed(m: &Movement, removed: bool) -> Vec<Number> {
    let negative = removed != (m.kind == RecordKind::Expense);
    m.res
        .iter()
        .map(|r| {
            let n = number_to_q(r);
            if negative { n.neg() } else { n }
        })
        .collect()
}

fn net(steps: &mut Vec<(&Movement, bool)>) {
    let sums = |by_kind: bool| -> Vec<bool> {
        let mut groups: Vec<(&Movement, Vec<Number>)> = Vec::new();
        let mut places = Places::default();
        let mut of = Vec::with_capacity(steps.len());
        for (m, removed) in steps.iter() {
            let delta = signed(m, *removed);
            let (i, known) = places.at(m.period, &m.dims, groups.len(), |i| {
                groups.get(i).is_some_and(|(g, _)| {
                    g.period == m.period
                        && (!by_kind || g.kind == m.kind)
                        && same_dims(&g.dims, &m.dims)
                })
            });
            of.push(i);
            if !known {
                groups.push((m, delta));
            } else if let Some((_, sum)) = groups.get_mut(i) {
                for (s, d) in sum.iter_mut().zip(&delta) {
                    *s = s.add(d);
                }
            }
        }
        let changed = |i: &usize| {
            groups
                .get(*i)
                .is_some_and(|(_, sum)| sum.iter().any(|n| !n.is_zero()))
        };
        of.iter().map(changed).collect()
    };
    if !sums(false).contains(&true) {
        steps.clear();
        return;
    }
    let mut kept = sums(true).into_iter();
    steps.retain(|_| kept.next().unwrap_or(true));
}

fn check(name: &str, kind: Kind, layout: &Layout, m: &Movement) -> Result<(), HostError> {
    let kind_ok = match kind {
        Kind::Balance => matches!(m.kind, RecordKind::Receipt | RecordKind::Expense),
        Kind::Turnovers => m.kind == RecordKind::Turnover,
    };
    if !kind_ok {
        return Err(refusal(name, "вид движения не регистра"));
    }
    if m.dims.len() != layout.dims.len() || m.res.len() != layout.res.len() {
        return Err(refusal(name, "движение не регистра"));
    }
    Ok(())
}

pub(super) fn plan(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    ch: &Change<'_>,
) -> Result<TotalsPlan, HostError> {
    let name = &def.name;
    let (kind, table) = match (
        service(app, def, role::TOTALS),
        service(app, def, role::TURNOVERS),
    ) {
        (Some(t), None) => (Kind::Balance, t),
        (None, Some(t)) => (Kind::Turnovers, t),
        (None, None) if def.behavior.register_type == Some(AccumRegType::Turnovers) => {
            return without_table(app, view, def, ch);
        }
        _ => return Err(refusal(name, "регистр без таблицы итогов")),
    };
    if kind == Kind::Turnovers && aggregate_mode(app, view, def)? {
        return new_turnovers(app, def, ch);
    }
    if let Some(p) = super::off::plan(
        app,
        view,
        def,
        role::ACCUMULATION_REGISTER_TOTALS_OPTIONS,
        (kind == Kind::Turnovers).then_some("регистр оборотов"),
        ch.removed.iter().map(|m| m.period),
        ch.added.iter().map(|m| m.period),
        &|what| refusal(name, what),
    )? {
        if ch.removed.iter().chain(ch.added).any(|m| !m.active) {
            return Err(refusal(name, "итоги выключены: неактивное движение"));
        }
        return Ok(p);
    }
    let map = app.store().storage();
    let layout = Layout::new(app, def, table)?;
    let (calc, made) = settings(app, view, def, kind, layout.splitter.is_some())?;
    if kind == Kind::Balance && calc.last.is_none() && layout.has_months(view)? {
        return Err(refusal(
            name,
            "месячные строки итогов без рассчитанного периода",
        ));
    }
    let mut touched: Vec<Touched> = Vec::new();
    let mut places = Places::default();
    let mut steps = Vec::with_capacity(ch.removed.len() + ch.added.len());
    let taken = ch.removed.iter().map(|m| (m, true));
    for (m, removed) in taken.chain(ch.added.iter().map(|m| (m, false))) {
        check(name, kind, &layout, m)?;
        if m.active {
            steps.push((m, removed));
        }
    }
    if ch.over {
        net(&mut steps);
    }
    if !steps.is_empty() {
        super::dim_hash::no_strings(app, def, false)?;
    }
    let mut collation = None;
    for (m, removed) in steps {
        let delta = signed(m, removed);
        let key = layout.key_dims(&mut collation, &app.options().locale, &m.dims);
        for p in periods(kind, calc, m.period) {
            let (i, known) = places.at(p, &key, touched.len(), |i| {
                touched
                    .get(i)
                    .is_some_and(|t| t.period == p && same_dims(&t.key, &key))
            });
            if !known {
                let found = layout.find(view, name, p, &m.dims)?;
                touched.push(Touched {
                    period: p,
                    dims: m.dims.clone(),
                    key: key.clone(),
                    found,
                    delta: vec![Number::zero(); layout.res.len()],
                });
            }
            if removed
                && kind == Kind::Turnovers
                && touched.get(i).is_some_and(|t| t.found.is_none())
            {
                return Err(refusal(name, "нет строки итогов снимаемого движения"));
            }
            if let Some(t) = touched.get_mut(i) {
                for (s, d) in t.delta.iter_mut().zip(&delta) {
                    *s = s.add(d);
                }
            }
        }
    }
    let info = map.table(table);
    let mut out = TotalsPlan::default();
    out.edits.extend(made);
    for t in &touched {
        let base = match &t.found {
            Some((_, row)) => layout.resources(name, row)?,
            None => vec![Number::zero(); layout.res.len()],
        };
        let new: Vec<Numeric> = base
            .iter()
            .zip(&t.delta)
            .enumerate()
            .map(|(k, (b, d))| layout.stored(name, k, &b.add(d)))
            .collect::<Result<_, _>>()?;
        match &t.found {
            Some((h, row)) => {
                let mut values = row.clone();
                for ((f, _, _), v) in layout.res.iter().zip(new) {
                    put(&mut values, *f, FieldValue::Number(v));
                }
                out.edits.push(Edit::Update {
                    table,
                    row: *h,
                    values,
                });
            }
            None => {
                out.edits.push(Edit::Insert {
                    table,
                    values: layout.new_row(name, info, t, new)?,
                });
            }
        }
    }
    Ok(out)
}

fn without_table(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    ch: &Change<'_>,
) -> Result<TotalsPlan, HostError> {
    if aggregate_mode(app, view, def)? {
        return new_turnovers(app, def, ch);
    }
    let (_, made) = settings(app, view, def, Kind::Turnovers, true)?;
    Ok(TotalsPlan {
        edits: made,
        ..TotalsPlan::default()
    })
}

fn aggregate_mode(app: &Application, view: &dyn ReadTxn, def: &ObjDef) -> Result<bool, HostError> {
    let name = &def.name;
    let Some(t) = service(app, def, role::ACCUMULATION_REGISTERS_AGGREGATES_OPTIONS) else {
        return Ok(false);
    };
    let map = app.store().storage();
    let Some((_, row)) = settings_row(app, view, def, t, &|what| refusal(name, what))? else {
        return Ok(false);
    };
    let info = map.table(t);
    match (
        std_value(info, &row, StdField::AggMode),
        std_value(info, &row, StdField::EnableUse),
    ) {
        (Some(FieldValue::Bool(false)), _) => Ok(false),
        (Some(FieldValue::Bool(true)), Some(FieldValue::Bool(true))) => Ok(true),
        (Some(FieldValue::Bool(true)), _) => Err(refusal(
            &def.name,
            "режим агрегатов при выключенном использовании",
        )),
        _ => Err(refusal(&def.name, "поле AggMode настроек агрегатов")),
    }
}

fn new_turnovers(
    app: &Application,
    def: &ObjDef,
    ch: &Change<'_>,
) -> Result<TotalsPlan, HostError> {
    let name = &def.name;
    if !ch.removed.is_empty() {
        return Err(refusal(name, "снятие движений в режиме агрегатов"));
    }
    if !ch.added.is_empty() {
        super::dim_hash::no_strings(app, def, true)?;
    }
    let table = service(app, def, role::NEW_TURNOVERS)
        .ok_or_else(|| refusal(name, "нет таблицы новых оборотов"))?;
    let map = app.store().storage();
    let info = map.table(table);
    if !info.separators.is_empty() {
        return Err(refusal(name, "разделённая таблица новых оборотов"));
    }
    let period = info
        .field_by_std(StdField::Period)
        .ok_or_else(|| refusal(name, "новые обороты без периода"))?;
    let mut dims = Vec::new();
    let mut res = Vec::new();
    for f in &def.fields {
        let target = match f.role {
            FieldRole::Dimension => &mut dims,
            FieldRole::Resource => &mut res,
            _ => continue,
        };
        let md =
            f.md.ok_or_else(|| refusal(name, &format!("поле {} без метаданных", f.name)))?;
        let fid = field_by_md(info, md)
            .ok_or_else(|| refusal(name, &format!("{} не в новых оборотах", f.name)))?;
        target.push(fid);
    }
    let mut out = TotalsPlan::default();
    for m in ch.added {
        if !m.active {
            return Err(refusal(name, "неактивное движение"));
        }
        if m.kind != RecordKind::Turnover {
            return Err(refusal(name, "вид движения не регистра"));
        }
        if m.dims.len() != dims.len() || m.res.len() != res.len() {
            return Err(refusal(name, "движение не по полям регистра"));
        }
        let mut row = crate::predefined::blank_row(app, info, &[]);
        put(&mut row, period, FieldValue::Date(m.period));
        for (f, v) in dims.iter().zip(&m.dims) {
            put(&mut row, *f, v.clone());
        }
        for (f, v) in res.iter().zip(&m.res) {
            put(&mut row, *f, FieldValue::Number(v.clone()));
        }
        if let Some(f) = info.field_by_std(StdField::Splitter) {
            put(&mut row, f, FieldValue::Number(Numeric::from_i64(0)));
        }
        out.edits.push(Edit::Insert { table, values: row });
    }
    if out.edits.len() > 1 {
        out.commit_refusal = Some(format!(
            "итоги {name}: несколько новых оборотов в режиме агрегатов"
        ));
    }
    Ok(out)
}
