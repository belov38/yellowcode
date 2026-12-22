use super::{Edit, TotalsPlan};
use crate::Application;
use crate::model::{FieldRole, ObjDef};
use crate::read::store_error;
use bsl_vm::HostError;
use ibschema::fields::FieldValue;
use ibschema::logical::TypeCode;
use ibschema::names::{StdField, role};
use ibschema::storage::{FieldId, IndexId, StorageMap, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn};
use ibschema::totals::{CURRENT_TOTALS_PERIOD, MIN_PERIOD_INITIAL, USE_TOTALS_ON};
use ibschema::{DateTime, Numeric, Row};
use query_ir::convert::{number_from_q, number_to_q};
use std::ops::Bound;

#[derive(Clone, Debug, PartialEq)]
pub struct AccSide {
    pub account: FieldValue,
    pub dims: Vec<FieldValue>,
    pub values: Vec<FieldValue>,
    pub res: Vec<Option<Numeric>>,
    pub period: DateTime,
    pub debit: bool,
    pub turnover_values: Vec<FieldValue>,
}

pub(crate) fn refusal(reg: &str, what: &str) -> HostError {
    HostError::not_implemented(
        "РегистрБухгалтерииНаборЗаписей",
        &format!("Записать: итоги {reg}: {what}"),
    )
}

fn std_value<'r>(info: &TableInfo, row: &'r Row, std: StdField) -> Option<&'r FieldValue> {
    row.get(usize::from(info.field_by_std(std)?.0))
}

fn service(app: &Application, def: &ObjDef, name: &str) -> Option<TableId> {
    super::service(app, def, name)
}

fn settings(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
) -> Result<Option<DateTime>, HostError> {
    let name = &def.name;
    let map = app.store().storage();
    let t = service(app, def, role::ACCOUNT_REGISTER_TOTALS_OPTIONS)
        .ok_or_else(|| refusal(name, "нет таблицы настроек итогов"))?;
    let info = map.table(t);
    let mine = |row: &Row| matches!(std_value(info, row, StdField::RegId), Some(FieldValue::Uuid(u)) if *u == def.md);
    let mut found = None;
    for r in view.scan(t).map_err(|e| store_error(&e))? {
        let (_, row) = r.map_err(|e| store_error(&e))?;
        if mine(&row) {
            if found.is_some() {
                return Err(refusal(name, "несколько строк настроек итогов"));
            }
            found = Some(row);
        }
    }
    let row = found.ok_or_else(|| refusal(name, "нет строки настроек итогов"))?;
    let on = Numeric::from_i64(i64::from(USE_TOTALS_ON));
    if !matches!(std_value(info, &row, StdField::UseTotals), Some(FieldValue::Number(n)) if n.eq_value(&on))
    {
        return Err(refusal(name, "использование итогов выключено"));
    }
    if !matches!(
        std_value(info, &row, StdField::ActualPeriod),
        Some(FieldValue::Bool(true))
    ) {
        return Err(refusal(name, "нет текущих итогов"));
    }
    if !matches!(std_value(info, &row, StdField::MinPeriod), Some(FieldValue::Date(d)) if *d == MIN_PERIOD_INITIAL)
    {
        return Err(refusal(name, "минимальный период итогов не начальный"));
    }
    let calculated = match std_value(info, &row, StdField::Period) {
        Some(FieldValue::Date(d)) if *d != DateTime::EMPTY => {
            if *d != month_start(*d) {
                return Err(refusal(name, "период рассчитанных итогов не начало месяца"));
            }
            Some(*d)
        }
        Some(FieldValue::Date(_) | FieldValue::Null) | None => None,
        Some(_) => return Err(refusal(name, "период рассчитанных итогов не дата")),
    };
    if matches!(std_value(info, &row, StdField::MinCalculatedPeriod), Some(FieldValue::Date(d)) if *d != DateTime::EMPTY)
    {
        return Err(refusal(name, "первый рассчитанный период"));
    }
    match std_value(info, &row, StdField::UseSplitter) {
        Some(FieldValue::Bool(false)) | None => {}
        Some(FieldValue::Bool(true)) if calculated.is_none() => {}
        Some(FieldValue::Bool(true)) => {
            return Err(refusal(
                name,
                "разделение итогов при периоде рассчитанных итогов",
            ));
        }
        Some(_) => return Err(refusal(name, "разделение итогов")),
    }
    Ok(calculated)
}

fn month_start(d: DateTime) -> DateTime {
    DateTime::new(d.year, d.month, 1, 0, 0, 0).unwrap_or(d)
}

fn next_month(d: DateTime) -> DateTime {
    let (y, m) = if d.month >= 12 {
        (d.year.saturating_add(1), 1)
    } else {
        (d.year, d.month + 1)
    };
    DateTime::new(y, m, 1, 0, 0, 0).unwrap_or(CURRENT_TOTALS_PERIOD)
}

fn months(period: DateTime, last: DateTime) -> Vec<DateTime> {
    let mut out = Vec::new();
    let mut p = month_start(period);
    while p <= last && out.len() < 100_000 {
        out.push(p);
        p = next_month(p);
    }
    out
}

struct Layout {
    table: TableId,
    account: FieldId,
    period: FieldId,
    dims: Vec<FieldId>,
    values: Vec<FieldId>,
    splitter: Option<FieldId>,
    res: Vec<(FieldId, u32, u32, [FieldId; 3])>,
    index: IndexId,
    key: Vec<FieldId>,
    full: Vec<FieldId>,
    area: Vec<(FieldId, FieldValue)>,
}

pub(super) fn area_of(
    app: &Application,
    info: &TableInfo,
    name: &str,
) -> Result<Vec<(FieldId, FieldValue)>, HostError> {
    if info.separators.is_empty() {
        return Ok(Vec::new());
    }
    let values = app
        .options()
        .area()
        .ok_or_else(|| refusal(name, "разделённая таблица итогов без области данных"))?
        .area(info)
        .map_err(|_| refusal(name, "область данных таблицы итогов"))?;
    Ok(info
        .separators
        .iter()
        .map(|s| s.field)
        .zip(values)
        .collect())
}

impl Layout {
    fn new(app: &Application, def: &ObjDef, table: TableId, k: usize) -> Result<Layout, HostError> {
        let name = &def.name;
        let map = app.store().storage();
        let info = map.table(table);
        let area = area_of(app, info, name)?;
        let by_std = |s: StdField| {
            info.field_by_std(s)
                .ok_or_else(|| refusal(name, &format!("таблица итогов без поля {}", s.logical())))
        };
        let account = by_std(StdField::Account)?;
        let period = by_std(StdField::Period)?;
        let splitter = info.field_by_std(StdField::Splitter);
        let of_std = |s: StdField| -> Vec<FieldId> {
            info.fields
                .iter()
                .enumerate()
                .filter(|(_, f)| f.std == Some(s))
                .filter_map(|(i, _)| u16::try_from(i).ok().map(FieldId))
                .collect()
        };
        let values = of_std(StdField::Value);
        if values.len() != k {
            return Err(refusal(name, "значения субконто в таблице итогов"));
        }
        let field_of = |md, std: Option<StdField>| {
            info.fields
                .iter()
                .position(|f| f.md == Some(md) && f.std == std)
                .and_then(|i| u16::try_from(i).ok().map(FieldId))
        };
        let mut dims = Vec::new();
        let mut res = Vec::new();
        for f in &def.fields {
            let (Some(md), None) = (f.md, f.std) else {
                continue;
            };
            match f.role {
                FieldRole::Dimension => {
                    dims.push(field_of(md, None).ok_or_else(|| {
                        refusal(name, &format!("измерение {} не в итогах", f.name))
                    })?)
                }
                FieldRole::Resource => {
                    let f_name = &f.name;
                    let id = field_of(md, None)
                        .ok_or_else(|| refusal(name, &format!("ресурс {} не в итогах", f.name)))?;
                    let Some([t]) = info.field(id).map(|f| f.types.as_slice()) else {
                        return Err(refusal(name, &format!("ресурс {} не число", f.name)));
                    };
                    if t.code != TypeCode::N {
                        return Err(refusal(name, &format!("ресурс {} не число", f.name)));
                    }
                    let turn = |k: u16, s: StdField| {
                        let f = FieldId(id.0.saturating_add(k));
                        match info.field(f) {
                            Some(x) if x.std == Some(s) => Ok(f),
                            _ => Err(refusal(
                                name,
                                &format!("обороты ресурса {} не в итогах", f_name),
                            )),
                        }
                    };
                    let turnovers = [
                        turn(1, StdField::TurnoverDt)?,
                        turn(2, StdField::TurnoverCt)?,
                        turn(3, StdField::Turnover)?,
                    ];
                    res.push((id, t.length, t.precision, turnovers));
                }
                _ => {}
            }
        }
        let split = usize::from(splitter.is_some());
        let known = 2 + split + area.len() + dims.len() + values.len() + res.len() * 4;
        if info.fields.len() != known {
            return Err(refusal(name, "в таблице итогов другие поля"));
        }
        let keyed = |f: &FieldId| {
            area.iter().any(|(a, _)| a == f)
                || *f == account
                || *f == period
                || Some(*f) == splitter
                || dims.contains(f)
                || values.contains(f)
        };
        let mut full: Vec<FieldId> = area.iter().map(|(f, _)| *f).collect();
        full.extend([account, period]);
        full.extend(splitter);
        full.extend(&dims);
        full.extend(&values);
        let unique = info.indexes.iter().enumerate().find(|(_, ix)| {
            ix.unique
                && !ix.absent
                && ix.prefix == area.len()
                && ix.fields.len() == full.len()
                && ix.fields.iter().all(keyed)
        });
        let shortened = || {
            info.indexes
                .iter()
                .enumerate()
                .filter(|(_, ix)| {
                    !ix.unique
                        && !ix.absent
                        && ix.prefix == area.len()
                        && ix.fields.iter().all(keyed)
                        && ix.fields.contains(&account)
                        && ix.fields.contains(&period)
                        && splitter.is_none_or(|s| ix.fields.contains(&s))
                        && values.iter().all(|v| ix.fields.contains(v))
                })
                .max_by_key(|(_, ix)| ix.fields.len())
        };
        let Some((i, ix)) = unique.or_else(shortened) else {
            return Err(refusal(name, "нет индекса итогов по ключу"));
        };
        Ok(Layout {
            table,
            account,
            period,
            dims,
            values,
            splitter,
            res,
            index: u16::try_from(i)
                .map(IndexId::Named)
                .map_err(|_| refusal(name, "номер индекса итогов"))?,
            key: ix.fields.clone(),
            full,
            area,
        })
    }

    fn put(row: &mut Row, f: FieldId, v: FieldValue) {
        if let Some(slot) = row.get_mut(usize::from(f.0)) {
            *slot = v;
        }
    }

    fn row_key(&self, side: &AccSide) -> Row {
        let mut row = vec![FieldValue::Null; self.width()];
        Self::put(&mut row, self.account, side.account.clone());
        Self::put(
            &mut row,
            self.period,
            FieldValue::Date(CURRENT_TOTALS_PERIOD),
        );
        for (f, v) in self.dims.iter().zip(&side.dims) {
            Self::put(&mut row, *f, v.clone());
        }
        for (f, v) in self.values.iter().zip(&side.values) {
            Self::put(&mut row, *f, v.clone());
        }
        if let Some(f) = self.splitter {
            Self::put(&mut row, f, FieldValue::Number(Numeric::from_i64(0)));
        }
        for (f, v) in &self.area {
            Self::put(&mut row, *f, v.clone());
        }
        row
    }

    fn width(&self) -> usize {
        let mut fields = vec![self.account, self.period];
        fields.extend(self.splitter);
        fields.extend(self.area.iter().map(|(f, _)| *f));
        fields.extend(&self.dims);
        fields.extend(&self.values);
        for (f, _, _, t) in &self.res {
            fields.push(*f);
            fields.extend(t);
        }
        fields
            .iter()
            .map(|f| usize::from(f.0) + 1)
            .max()
            .unwrap_or(0)
    }

    fn find(
        &self,
        view: &dyn ReadTxn,
        name: &str,
        probe: &Row,
    ) -> Result<Option<(ibschema::store::RowHandle, Row)>, HostError> {
        let key: Vec<FieldValue> = self
            .key
            .iter()
            .map(|f| {
                probe
                    .get(usize::from(f.0))
                    .cloned()
                    .unwrap_or(FieldValue::Null)
            })
            .collect();
        let rows = view
            .range(
                self.table,
                self.index,
                Bound::Included(&key),
                Bound::Included(&key),
                Direction::Forward,
            )
            .map_err(|e| store_error(&e))?;
        let mut found = None;
        for r in rows {
            let (h, row) = r.map_err(|e| store_error(&e))?;
            let same = self
                .key
                .iter()
                .all(|f| row.get(usize::from(f.0)) == probe.get(usize::from(f.0)));
            if !same {
                return Err(refusal(name, "строка итогов с ключом, равным по индексу"));
            }
            if !self
                .full
                .iter()
                .all(|f| row.get(usize::from(f.0)) == probe.get(usize::from(f.0)))
            {
                continue;
            }
            if found.is_some() {
                return Err(refusal(name, "две строки итогов одного ключа"));
            }
            found = Some((h, row));
        }
        Ok(found)
    }

    fn sum(&self, name: &str, k: usize, a: &Numeric, b: &Numeric) -> Result<Numeric, HostError> {
        let overflow = || refusal(name, "переполнение ресурса итогов");
        let (_, length, precision, _) = self.res.get(k).copied().ok_or_else(overflow)?;
        let s = number_to_q(a).add(&number_to_q(b));
        let n = number_from_q(&s).ok_or_else(overflow)?;
        let digits = n.digits();
        let (int, frac) = digits.split_at(digits.len().saturating_sub(n.scale() as usize));
        let int = int.iter().skip_while(|d| **d == 0).count();
        let frac = frac.iter().rposition(|d| *d != 0).map_or(0, |i| i + 1);
        if int > length.saturating_sub(precision) as usize || frac > precision as usize {
            return Err(overflow());
        }
        Ok(n)
    }
}

struct Pending {
    table: TableId,
    stored: Option<ibschema::store::RowHandle>,
    row: Row,
}

struct Rows<'a> {
    view: &'a dyn ReadTxn,
    name: &'a str,
    pending: Vec<Pending>,
}

impl Rows<'_> {
    fn find(&mut self, lay: &Layout, probe: &Row) -> Result<Option<usize>, HostError> {
        let same = |p: &Pending| {
            p.table == lay.table
                && lay
                    .full
                    .iter()
                    .all(|f| p.row.get(usize::from(f.0)) == probe.get(usize::from(f.0)))
        };
        if let Some(i) = self.pending.iter().position(same) {
            return Ok(Some(i));
        }
        Ok(match lay.find(self.view, self.name, probe)? {
            Some((h, row)) => {
                self.pending.push(Pending {
                    table: lay.table,
                    stored: Some(h),
                    row,
                });
                Some(self.pending.len() - 1)
            }
            None => None,
        })
    }

    fn create(&mut self, map: &StorageMap, lay: &Layout, probe: &Row, side: &AccSide) -> usize {
        let mut row = probe.clone();
        row.resize(map.table(lay.table).fields.len(), FieldValue::Null);
        for (i, (f, _, _, turnovers)) in lay.res.iter().enumerate() {
            let v = side
                .res
                .get(i)
                .and_then(|v| v.as_ref())
                .map_or(FieldValue::Null, |_| {
                    FieldValue::Number(Numeric::from_i64(0))
                });
            Layout::put(&mut row, *f, v.clone());
            for t in turnovers {
                Layout::put(&mut row, *t, v.clone());
            }
        }
        self.pending.push(Pending {
            table: lay.table,
            stored: None,
            row,
        });
        self.pending.len() - 1
    }

    fn add(
        &mut self,
        lay: &Layout,
        at: usize,
        k: usize,
        f: FieldId,
        delta: &Numeric,
    ) -> Result<(), HostError> {
        let name = self.name;
        let p = self
            .pending
            .get_mut(at)
            .ok_or_else(|| refusal(name, "строка итогов"))?;
        let now = match p.row.get(usize::from(f.0)) {
            Some(FieldValue::Number(n)) => n.clone(),
            _ => return Err(refusal(name, "ресурс итогов NULL при значении записи")),
        };
        let sum = lay.sum(name, k, &now, delta)?;
        Layout::put(&mut p.row, f, FieldValue::Number(sum));
        Ok(())
    }
}

impl Layout {
    fn probe(&self, side: &AccSide, period: DateTime, values: &[FieldValue]) -> Row {
        let mut probe = side.clone();
        probe.values = values.to_vec();
        let mut row = self.row_key(&probe);
        Self::put(&mut row, self.period, FieldValue::Date(period));
        row
    }

    fn periods(&self, view: &dyn ReadTxn, probe: &Row) -> Result<Vec<DateTime>, HostError> {
        let before: Vec<FieldValue> = self
            .key
            .iter()
            .take_while(|f| **f != self.period)
            .map(|f| {
                probe
                    .get(usize::from(f.0))
                    .cloned()
                    .unwrap_or(FieldValue::Null)
            })
            .collect();
        let rows = view
            .range(
                self.table,
                self.index,
                Bound::Included(&before),
                Bound::Included(&before),
                Direction::Forward,
            )
            .map_err(|e| store_error(&e))?;
        let mut out = Vec::new();
        for r in rows {
            let (_, row) = r.map_err(|e| store_error(&e))?;
            let same = self
                .full
                .iter()
                .filter(|f| **f != self.period && Some(**f) != self.splitter)
                .all(|f| row.get(usize::from(f.0)) == probe.get(usize::from(f.0)));
            if let (true, Some(FieldValue::Date(d))) = (same, row.get(usize::from(self.period.0)))
                && *d != CURRENT_TOTALS_PERIOD
            {
                out.push(*d);
            }
        }
        Ok(out)
    }
}

struct Between {
    fields: Vec<(FieldId, FieldId, bool)>,
    period: FieldId,
    area: Vec<(FieldId, FieldValue)>,
}

impl Between {
    fn new(
        app: &Application,
        def: &ObjDef,
        table: TableId,
        main: TableId,
    ) -> Result<Between, HostError> {
        let name = &def.name;
        let map = app.store().storage();
        let info = map.table(table);
        let minfo = map.table(main);
        let area = area_of(app, info, name)?;
        if info.field_by_std(StdField::Splitter).is_some() {
            return Err(refusal(
                name,
                "разделитель в таблице оборотов между счетами",
            ));
        }
        let period = info
            .field_by_std(StdField::Period)
            .ok_or_else(|| refusal(name, "обороты между счетами без периода"))?;
        let mut fields = Vec::new();
        for (i, f) in info.fields.iter().enumerate() {
            let id = FieldId(u16::try_from(i).map_err(|_| refusal(name, "поле оборотов"))?);
            if id == period || area.iter().any(|(a, _)| *a == id) {
                continue;
            }
            let from = minfo
                .fields
                .iter()
                .position(|m| m.std == f.std && m.md == f.md && m.side == f.side)
                .and_then(|p| u16::try_from(p).ok())
                .map(FieldId)
                .ok_or_else(|| refusal(name, &format!("поле {} оборотов между счетами", f.name)))?;
            let resource = f.md.is_some()
                && def
                    .fields
                    .iter()
                    .any(|d| d.md == f.md && d.role == FieldRole::Resource);
            fields.push((id, from, resource));
        }
        Ok(Between {
            fields,
            period,
            area,
        })
    }
}

#[derive(Clone, Copy, Default)]
pub struct Movements<'a> {
    pub sides: &'a [(usize, AccSide)],
    pub records: &'a [Row],
}

impl Movements<'_> {
    fn is_empty(&self) -> bool {
        self.sides.is_empty() && self.records.is_empty()
    }
}

fn negated(name: &str, n: &Numeric) -> Result<Numeric, HostError> {
    number_from_q(&number_to_q(n).neg()).ok_or_else(|| refusal(name, "оборот"))
}

pub fn plan(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    main: TableId,
    removed: Movements<'_>,
    added: Movements<'_>,
) -> Result<TotalsPlan, HostError> {
    let name = &def.name;
    if removed.is_empty() && added.is_empty() {
        return Ok(TotalsPlan::default());
    }
    if let Some(p) = super::off::plan(
        app,
        view,
        def,
        role::ACCOUNT_REGISTER_TOTALS_OPTIONS,
        def.behavior.correspondence.then_some("корреспонденция"),
        removed.sides.iter().map(|(_, s)| s.period),
        added.sides.iter().map(|(_, s)| s.period),
        &|what| refusal(name, what),
    )? {
        return Ok(p);
    }
    if let Some(f) = crate::regread::acc::ext_flagged(app, def) {
        return Err(refusal(name, &format!("признак учёта субконто поля {f}")));
    }
    let calculated = settings(app, view, def)?;
    let map = app.store().storage();
    let mut layouts: Vec<(usize, Layout)> = Vec::new();
    let mut rows = Rows {
        view,
        name,
        pending: Vec::new(),
    };
    let mut undone = Vec::with_capacity(removed.sides.len());
    for (k, side) in removed.sides {
        let mut side = side.clone();
        for r in side.res.iter_mut().flatten() {
            *r = negated(name, r)?;
        }
        undone.push((true, *k, side));
    }
    let all = undone
        .into_iter()
        .chain(added.sides.iter().map(|(k, s)| (false, *k, s.clone())));
    let missing = || refusal(name, "нет строки итогов снимаемой записи");
    for (undo, k, side) in all {
        let side = &side;
        let monthly = match calculated {
            None => Vec::new(),
            Some(last) if month_start(side.period) > last => {
                return Err(refusal(name, "движение после периода рассчитанных итогов"));
            }
            Some(last) => months(side.period, last),
        };
        let tables: &[usize] = if k == 0 { &[0] } else { &[0, k] };
        for &k in tables {
            if !layouts.iter().any(|(n, _)| *n == k) {
                let n = u32::try_from(k).map_err(|_| refusal(name, "число субконто"))?;
                let table = service(app, def, &role::totals_by_accounts(n))
                    .ok_or_else(|| refusal(name, &format!("нет таблицы итогов AT{k}")))?;
                layouts.push((k, Layout::new(app, def, table, k)?));
            }
            let lay = layouts
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, l)| l)
                .ok_or_else(|| refusal(name, "таблица итогов"))?;
            let values: &[FieldValue] = if k == 0 { &[] } else { &side.values };
            let first = monthly.first().copied();
            let valued = k != 0 && side.turnover_values != side.values;
            if valued && let Some(p) = first {
                let probe = lay.probe(side, p, &side.turnover_values);
                let at = match rows.find(lay, &probe)? {
                    Some(at) => at,
                    None if undo => return Err(missing()),
                    None => rows.create(map, lay, &probe, side),
                };
                turnovers(&mut rows, lay, at, side, true, false)?;
            }
            let current = lay.probe(side, CURRENT_TOTALS_PERIOD, values);
            if let Some(p0) = first {
                let mut found = Vec::with_capacity(monthly.len());
                for p in &monthly {
                    found.push(rows.find(lay, &lay.probe(side, *p, values))?);
                }
                if found.iter().any(Option::is_none) {
                    if undo {
                        return Err(missing());
                    }
                    if found.iter().any(Option::is_some) {
                        return Err(refusal(name, "пропуск месячной строки итогов"));
                    }
                    if rows.find(lay, &current)?.is_some() {
                        return Err(refusal(name, "строка текущих итогов без месячных строк"));
                    }
                    if !lay.periods(view, &current)?.is_empty() {
                        return Err(refusal(name, "месячные строки итогов вне месяцев движения"));
                    }
                    for (slot, p) in found.iter_mut().zip(&monthly) {
                        *slot = Some(rows.create(map, lay, &lay.probe(side, *p, values), side));
                    }
                }
                for (at, p) in found.into_iter().zip(&monthly) {
                    let at = at.ok_or_else(|| refusal(name, "строка итогов"))?;
                    if *p == p0 {
                        turnovers(&mut rows, lay, at, side, !valued, true)?;
                    } else {
                        balance(&mut rows, lay, at, side)?;
                    }
                }
            }
            let at = match rows.find(lay, &current)? {
                Some(at) => at,
                None if undo => return Err(missing()),
                None => {
                    if calculated.is_some() && first.is_none() {
                        return Err(refusal(name, "строка итогов"));
                    }
                    rows.create(map, lay, &current, side)
                }
            };
            balance(&mut rows, lay, at, side)?;
        }
    }
    let records = removed
        .records
        .iter()
        .map(|r| (true, r))
        .chain(added.records.iter().map(|r| (false, r)));
    if calculated.is_some()
        && def.behavior.correspondence
        && !(removed.records.is_empty() && added.records.is_empty())
    {
        let table = service(app, def, role::TOTALS_BETWEEN_ACCOUNTS)
            .ok_or_else(|| refusal(name, "нет таблицы оборотов между счетами"))?;
        let ct = Between::new(app, def, table, main)?;
        let info = map.table(table);
        let mut new_rows: Vec<Row> = Vec::new();
        for (undo, record) in records {
            let mut row = vec![FieldValue::Null; info.fields.len()];
            let period = match record.get(usize::from(
                map.table(main)
                    .field_by_std(StdField::Period)
                    .map_or(0, |f| f.0),
            )) {
                Some(FieldValue::Date(d)) => month_start(*d),
                _ => return Err(refusal(name, "оборот без периода")),
            };
            Layout::put(&mut row, ct.period, FieldValue::Date(period));
            for (f, v) in &ct.area {
                Layout::put(&mut row, *f, v.clone());
            }
            for (to, from, resource) in &ct.fields {
                let v = match record.get(usize::from(from.0)) {
                    Some(FieldValue::Number(n)) if undo && *resource => {
                        FieldValue::Number(negated(name, n)?)
                    }
                    Some(v) => v.clone(),
                    None => FieldValue::Null,
                };
                Layout::put(&mut row, *to, v);
            }
            let key = |r: &Row| {
                ct.fields
                    .iter()
                    .filter(|(_, _, res)| !res)
                    .map(|(f, _, _)| r.get(usize::from(f.0)).cloned())
                    .chain(std::iter::once(r.get(usize::from(ct.period.0)).cloned()))
                    .collect::<Vec<_>>()
            };
            let mine = key(&row);
            let add = |into: &mut Row, from: &Row| -> Result<(), HostError> {
                for (f, _, res) in &ct.fields {
                    if !res {
                        continue;
                    }
                    let i = usize::from(f.0);
                    match (into.get(i).cloned(), from.get(i)) {
                        (Some(FieldValue::Number(a)), Some(FieldValue::Number(b))) => {
                            let s = number_from_q(&number_to_q(&a).add(&number_to_q(b)))
                                .ok_or_else(|| {
                                    refusal(name, "переполнение оборотов между счетами")
                                })?;
                            Layout::put(into, *f, FieldValue::Number(s));
                        }
                        (Some(FieldValue::Null), Some(FieldValue::Null)) => {}
                        _ => return Err(refusal(name, "оборот между счетами NULL при значении")),
                    }
                }
                Ok(())
            };
            if let Some(r) = new_rows.iter_mut().find(|r| key(r) == mine) {
                add(r, &row)?;
                continue;
            }
            if let Some(p) = rows
                .pending
                .iter_mut()
                .find(|p| p.table == table && key(&p.row) == mine)
            {
                add(&mut p.row, &row)?;
                continue;
            }
            let stored = {
                let mut p: Vec<FieldValue> = ct.area.iter().map(|(_, v)| v.clone()).collect();
                p.push(FieldValue::Date(period));
                let ix = info
                    .indexes
                    .iter()
                    .position(|ix| {
                        ix.fields.get(ix.prefix) == Some(&ct.period)
                            && !ix.absent
                            && ix.prefix == ct.area.len()
                    })
                    .and_then(|i| u16::try_from(i).ok())
                    .map(IndexId::Named)
                    .ok_or_else(|| refusal(name, "нет индекса периода оборотов между счетами"))?;
                let mut found = None;
                for r in view
                    .range(
                        table,
                        ix,
                        Bound::Included(&p),
                        Bound::Included(&p),
                        Direction::Forward,
                    )
                    .map_err(|e| store_error(&e))?
                {
                    let (h, r) = r.map_err(|e| store_error(&e))?;
                    if key(&r) == mine {
                        if found.is_some() {
                            return Err(refusal(
                                name,
                                "две строки оборотов между счетами одного ключа",
                            ));
                        }
                        found = Some((h, r));
                    }
                }
                found
            };
            match stored {
                Some((h, mut r)) => {
                    add(&mut r, &row)?;
                    rows.pending.push(Pending {
                        table,
                        stored: Some(h),
                        row: r,
                    });
                }
                None if undo => return Err(missing()),
                None => new_rows.push(row),
            }
        }
        for row in new_rows {
            rows.pending.push(Pending {
                table,
                stored: None,
                row,
            });
        }
    }
    let edits = rows
        .pending
        .into_iter()
        .map(|p| match p.stored {
            Some(row) => Edit::Update {
                table: p.table,
                row,
                values: p.row,
            },
            None => Edit::Insert {
                table: p.table,
                values: p.row,
            },
        })
        .collect();
    Ok(TotalsPlan {
        edits,
        commit_refusal: None,
    })
}

fn balance(rows: &mut Rows<'_>, lay: &Layout, at: usize, side: &AccSide) -> Result<(), HostError> {
    for (i, (f, _, _, _)) in lay.res.iter().enumerate() {
        if let Some(delta) = side.res.get(i).and_then(|v| v.as_ref()) {
            rows.add(lay, at, i, *f, delta)?;
        }
    }
    Ok(())
}

fn turnovers(
    rows: &mut Rows<'_>,
    lay: &Layout,
    at: usize,
    side: &AccSide,
    sides: bool,
    difference: bool,
) -> Result<(), HostError> {
    for (i, (_, _, _, [dt, ct, t])) in lay.res.iter().enumerate() {
        let Some(delta) = side.res.get(i).and_then(|v| v.as_ref()) else {
            continue;
        };
        if sides {
            if side.debit {
                rows.add(lay, at, i, *dt, delta)?;
            } else {
                let amount = number_from_q(&number_to_q(delta).neg())
                    .ok_or_else(|| refusal(rows.name, "оборот"))?;
                rows.add(lay, at, i, *ct, &amount)?;
            }
        }
        if difference {
            rows.add(lay, at, i, *t, delta)?;
        }
    }
    Ok(())
}
