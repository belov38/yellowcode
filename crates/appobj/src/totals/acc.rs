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
    pub off: Vec<u64>,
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

#[derive(Clone, Copy)]
struct Calculated {
    first: DateTime,
    last: DateTime,
}

fn settings(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
) -> Result<Option<Calculated>, HostError> {
    let name = &def.name;
    let map = app.store().storage();
    let t = service(app, def, role::ACCOUNT_REGISTER_TOTALS_OPTIONS)
        .ok_or_else(|| refusal(name, "нет таблицы настроек итогов"))?;
    let info = map.table(t);
    let (_, row) = super::accum::settings_row(app, view, def, t, &|what| refusal(name, what))?
        .ok_or_else(|| refusal(name, "нет строки настроек итогов"))?;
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
    let first = match std_value(info, &row, StdField::MinCalculatedPeriod) {
        Some(FieldValue::Date(d)) if *d == DateTime::EMPTY || *d == month_start(*d) => *d,
        Some(FieldValue::Null) | None => DateTime::EMPTY,
        Some(_) => return Err(refusal(name, "первый рассчитанный период не начало месяца")),
    };
    match std_value(info, &row, StdField::UseSplitter) {
        Some(FieldValue::Bool(false)) | None => {}
        Some(FieldValue::Bool(true))
            if app.model().config.data_lock_control_mode()
                != md_model::DataLockControlMode::Managed =>
        {
            return Err(refusal(
                name,
                "разделение итогов без управляемых блокировок конфигурации",
            ));
        }
        Some(FieldValue::Bool(true)) => {}
        Some(_) => return Err(refusal(name, "разделение итогов")),
    }
    Ok(calculated.map(|last| Calculated { first, last }))
}

pub(crate) fn check(app: &Application, view: &dyn ReadTxn, def: &ObjDef) -> Result<(), HostError> {
    let period = |d: DateTime| [d].into_iter();
    let off = super::off::plan(
        app,
        view,
        def,
        role::ACCOUNT_REGISTER_TOTALS_OPTIONS,
        def.behavior.correspondence.then_some("корреспонденция"),
        std::iter::empty(),
        period(CURRENT_TOTALS_PERIOD),
        &|what| refusal(&def.name, what),
    )?;
    if off.is_none() {
        settings(app, view, def)?;
    }
    Ok(())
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
                .all(|f| same_key(row.get(usize::from(f.0)), probe.get(usize::from(f.0))));
            if !same {
                return Err(refusal(name, "строка итогов с ключом, равным по индексу"));
            }
            if !self
                .full
                .iter()
                .all(|f| same_key(row.get(usize::from(f.0)), probe.get(usize::from(f.0))))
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

fn same_key(a: Option<&FieldValue>, b: Option<&FieldValue>) -> bool {
    match (a, b) {
        (Some(FieldValue::Number(a)), Some(FieldValue::Number(b))) => {
            number_to_q(a) == number_to_q(b)
        }
        (a, b) => a == b,
    }
}

fn same_keys(a: &Row, b: &Row) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_key(Some(a), Some(b)))
}

#[derive(PartialEq)]
enum KeyPart {
    Number(bsl_prim::Number),
    Other(FieldValue),
}

fn by_value(v: &FieldValue) -> KeyPart {
    match v {
        FieldValue::Number(n) => KeyPart::Number(number_to_q(n)),
        v => KeyPart::Other(v.clone()),
    }
}

const ONE_BY_ONE: usize = 10;

struct Masks {
    of: Vec<[u64; 2]>,
    rows: Vec<u64>,
}

impl Masks {
    fn new(side: &AccSide, k: usize) -> Masks {
        if k == 0 {
            return Masks {
                of: vec![[0; 2]; side.res.len()],
                rows: vec![0],
            };
        }
        let bits = |on: &dyn Fn(usize) -> bool| {
            let kinds = (0..k.min(64)).zip(0u32..);
            kinds.fold(0u64, |mask, (i, bit)| mask | u64::from(on(i)) << bit)
        };
        let all = bits(&|_| true);
        let only = bits(&|i| side.values.get(i) != side.turnover_values.get(i));
        let off = side.off.iter().map(|off| all & !off);
        let of: Vec<[u64; 2]> = off.map(|on| [on, on & !only]).collect();
        let mut rows = Vec::new();
        for mask in of.iter().map(|m| m[0]).chain(of.iter().map(|m| m[1])) {
            if !rows.contains(&mask) {
                rows.push(mask);
            }
        }
        Masks { of, rows }
    }

    fn values(side: &AccSide, k: usize, mask: u64) -> Vec<FieldValue> {
        let kinds = side.turnover_values.iter().take(k).zip(0u32..64);
        kinds
            .map(|(v, bit)| match mask >> bit & 1 {
                0 => FieldValue::Null,
                _ => v.clone(),
            })
            .collect()
    }
}

type Cells = [Option<Numeric>; 4];

struct Sums {
    table: usize,
    account: [u8; 16],
    probe: Row,
    cells: Vec<[Option<Option<Numeric>>; 4]>,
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
                    .all(|f| same_key(p.row.get(usize::from(f.0)), probe.get(usize::from(f.0))))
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

    fn create(&mut self, map: &StorageMap, lay: &Layout, probe: &Row, cells: &[Cells]) {
        let mut row = probe.clone();
        row.resize(map.table(lay.table).fields.len(), FieldValue::Null);
        for ((f, _, _, turnovers), cells) in lay.res.iter().zip(cells) {
            for (field, v) in std::iter::once(f).chain(turnovers).zip(cells) {
                let v = v.clone().map_or(FieldValue::Null, FieldValue::Number);
                Layout::put(&mut row, *field, v);
            }
        }
        self.pending.push(Pending {
            table: lay.table,
            stored: None,
            row,
        });
    }

    fn update(
        &mut self,
        lay: &Layout,
        at: usize,
        i: usize,
        delta: &Cells,
        one_by_one: bool,
    ) -> Result<(), HostError> {
        let name = self.name;
        let (Some((f, _, _, turnovers)), Some(p)) = (lay.res.get(i), self.pending.get_mut(at))
        else {
            return Err(refusal(name, "строка итогов"));
        };
        for (field, d) in std::iter::once(f).chain(turnovers).zip(delta) {
            let now = match p.row.get(usize::from(field.0)) {
                Some(FieldValue::Number(n)) => Some(n.clone()),
                _ => None,
            };
            let sum = match (now, d) {
                (Some(now), Some(d)) => lay.sum(name, i, &now, d)?,
                (None, Some(d)) if one_by_one => d.clone(),
                (None, _) => continue,
                (Some(_), None) if one_by_one => continue,
                (Some(_), None) => {
                    Layout::put(&mut p.row, *field, FieldValue::Null);
                    continue;
                }
            };
            Layout::put(&mut p.row, *field, FieldValue::Number(sum));
        }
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
}

struct Between {
    fields: Vec<(FieldId, FieldId, bool)>,
    period: FieldId,
    splitter: Option<FieldId>,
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
        let splitter = info.field_by_std(StdField::Splitter);
        let period = info
            .field_by_std(StdField::Period)
            .ok_or_else(|| refusal(name, "обороты между счетами без периода"))?;
        let mut fields = Vec::new();
        for (i, f) in info.fields.iter().enumerate() {
            let id = FieldId(u16::try_from(i).map_err(|_| refusal(name, "поле оборотов"))?);
            if id == period || Some(id) == splitter || area.iter().any(|(a, _)| *a == id) {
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
            splitter,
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

pub(crate) fn has_rows(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    k: usize,
    side: &AccSide,
) -> Result<bool, HostError> {
    let name = &def.name;
    let n = u32::try_from(k).map_err(|_| refusal(name, "число субконто"))?;
    let table = service(app, def, &role::totals_by_accounts(n))
        .ok_or_else(|| refusal(name, &format!("нет таблицы итогов AT{k}")))?;
    let calculated = settings(app, view, def)?;
    let layout = Layout::new(app, def, table, k)?;
    let masks = Masks::new(side, k);
    let month = month_start(side.period);
    let mut periods = calculated.map_or_else(Vec::new, |c| months(month.max(c.first), c.last));
    let several = !periods.is_empty();
    periods.push(CURRENT_TOTALS_PERIOD);
    for p in periods.into_iter().filter(|p| *p >= month) {
        for &mask in &masks.rows {
            let cells = batched(name, side, &masks, mask, p, several)?;
            let mut sums = cells.iter().flatten().flatten();
            if sums.all(|n| number_to_q(n).is_zero()) {
                continue;
            }
            let probe = layout.probe(side, p, &Masks::values(side, k, mask));
            if layout.find(view, name, &probe)?.is_none() {
                return Ok(false);
            }
        }
    }
    Ok(true)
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
    let sides: Vec<(bool, usize, AccSide)> = all.collect();
    for (_, k, _) in &sides {
        for k in [0, *k] {
            if !layouts.iter().any(|(n, _)| *n == k) {
                let n = u32::try_from(k).map_err(|_| refusal(name, "число субконто"))?;
                let table = service(app, def, &role::totals_by_accounts(n))
                    .ok_or_else(|| refusal(name, &format!("нет таблицы итогов AT{k}")))?;
                layouts.push((k, Layout::new(app, def, table, k)?));
            }
        }
    }
    layouts.sort_by_key(|(k, _)| (*k == 0, *k));
    let layout = |k: usize| {
        let found = layouts.iter().position(|(n, _)| *n == k);
        found.ok_or_else(|| refusal(name, "таблица итогов"))
    };
    let small = added.records.len() <= ONE_BY_ONE;
    let batch = |removed: bool| sides.iter().filter(move |(undo, ..)| *undo == removed);
    let mut passes = vec![batch(true).collect::<Vec<_>>()];
    if !small {
        passes.push(batch(false).collect());
    }
    for pass in passes {
        let mut sums: Vec<Sums> = Vec::new();
        let Some(earliest) = pass.iter().map(|(_, _, s)| month_start(s.period)).min() else {
            continue;
        };
        let mut periods =
            calculated.map_or_else(Vec::new, |c| months(earliest.max(c.first), c.last));
        let several = !periods.is_empty();
        periods.push(CURRENT_TOTALS_PERIOD);
        for (_, k, side) in pass {
            let masks = Masks::new(side, *k);
            let month = month_start(side.period);
            for p in periods.iter().filter(|p| **p >= month) {
                for &mask in &masks.rows {
                    let cells = batched(name, side, &masks, mask, *p, several)?;
                    let values = Masks::values(side, *k, mask);
                    if *k != 0 {
                        let table = layout(*k)?;
                        add_sums(name, &mut sums, &layouts, table, side, *p, &values, &cells)?;
                    }
                    add_sums(name, &mut sums, &layouts, layout(0)?, side, *p, &[], &cells)?;
                }
            }
        }
        sums.sort_by_key(|s| (s.table, s.account));
        for sum in sums {
            let Some((_, lay)) = layouts.get(sum.table) else {
                continue;
            };
            let cells: Vec<Cells> = sum
                .cells
                .into_iter()
                .map(|c| c.map(Option::flatten))
                .collect();
            match rows.find(lay, &sum.probe)? {
                Some(at) => {
                    for (i, delta) in cells.iter().enumerate() {
                        rows.update(lay, at, i, delta, false)?;
                    }
                }
                None => rows.create(map, lay, &sum.probe, &cells),
            }
        }
    }
    for (_, k, side) in batch(false).filter(|_| small) {
        let month = month_start(side.period);
        let mut periods = calculated.map_or_else(Vec::new, |c| months(month.max(c.first), c.last));
        periods.push(CURRENT_TOTALS_PERIOD);
        for p in periods {
            for k in if *k == 0 { vec![0] } else { vec![*k, 0] } {
                let Some((_, lay)) = layouts.get(layout(k)?) else {
                    continue;
                };
                let masks = Masks::new(side, k);
                for &mask in &masks.rows {
                    let probe = lay.probe(side, p, &Masks::values(side, k, mask));
                    let deltas = alone(name, side, &masks, mask, p == month)?;
                    if deltas.iter().flatten().all(Option::is_none) {
                        continue;
                    }
                    match rows.find(lay, &probe)? {
                        Some(at) => {
                            for (i, delta) in deltas.iter().enumerate() {
                                rows.update(lay, at, i, delta, true)?;
                            }
                        }
                        None => {
                            let zero = || Some(Numeric::from_i64(0));
                            let filled = deltas.into_iter().zip(&side.res);
                            let cells: Vec<Cells> = filled
                                .map(|(d, v)| {
                                    d.map(|d| d.or_else(|| v.as_ref().and_then(|_| zero())))
                                })
                                .collect();
                            rows.create(map, lay, &probe, &cells);
                        }
                    }
                }
            }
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
        let key = |r: &Row| {
            ct.fields
                .iter()
                .filter(|(_, _, res)| !res)
                .map(|(f, _, _)| r.get(usize::from(f.0)).map(by_value))
                .chain(
                    [Some(ct.period), ct.splitter].map(|f| r.get(usize::from(f?.0)).map(by_value)),
                )
                .collect::<Vec<_>>()
        };
        let add = |into: &mut Row, from: &Row, skip: bool| -> Result<(), HostError> {
            for (f, _, res) in &ct.fields {
                if !res {
                    continue;
                }
                let i = usize::from(f.0);
                match (into.get(i).cloned(), from.get(i)) {
                    (Some(FieldValue::Number(a)), Some(FieldValue::Number(b))) => {
                        let s = number_from_q(&number_to_q(&a).add(&number_to_q(b)))
                            .ok_or_else(|| refusal(name, "переполнение оборотов между счетами"))?;
                        Layout::put(into, *f, FieldValue::Number(s));
                    }
                    (Some(FieldValue::Null), Some(v)) if skip => Layout::put(into, *f, v.clone()),
                    (Some(FieldValue::Number(_)), Some(FieldValue::Null)) if skip => {}
                    _ => Layout::put(into, *f, FieldValue::Null),
                }
            }
            Ok(())
        };
        let mut changes: Vec<(Option<bool>, Row)> = Vec::new();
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
            let one_by_one = !undo && small;
            if calculated.is_none_or(|c| period > c.last || one_by_one && period < c.first) {
                continue;
            }
            Layout::put(&mut row, ct.period, FieldValue::Date(period));
            if let Some(f) = ct.splitter {
                Layout::put(&mut row, f, FieldValue::Number(Numeric::from_i64(0)));
            }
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
            let of_batch = changes
                .iter_mut()
                .filter(|_| !one_by_one)
                .find(|(of, r)| *of == Some(undo) && key(r) == key(&row));
            match of_batch {
                Some((_, r)) => add(r, &row, true)?,
                None => changes.push(((!one_by_one).then_some(undo), row)),
            }
        }
        for (_, row) in changes {
            let period = match row.get(usize::from(ct.period.0)) {
                Some(FieldValue::Date(d)) => *d,
                _ => return Err(refusal(name, "оборот без периода")),
            };
            let mine = key(&row);
            if let Some(r) = new_rows.iter_mut().find(|r| key(r) == mine) {
                add(r, &row, false)?;
                continue;
            }
            if let Some(p) = rows
                .pending
                .iter_mut()
                .find(|p| p.table == table && key(&p.row) == mine)
            {
                add(&mut p.row, &row, false)?;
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
                    add(&mut r, &row, false)?;
                    rows.pending.push(Pending {
                        table,
                        stored: Some(h),
                        row: r,
                    });
                }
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

fn turnover(name: &str, side: &AccSide, v: &Numeric) -> Result<[Numeric; 2], HostError> {
    let zero = Numeric::from_i64(0);
    Ok(if side.debit {
        [v.clone(), zero]
    } else {
        [zero, negated(name, v)?]
    })
}

fn alone(
    name: &str,
    side: &AccSide,
    masks: &Masks,
    mask: u64,
    month: bool,
) -> Result<Vec<Cells>, HostError> {
    let resources = side.res.iter().zip(&masks.of);
    resources
        .map(|(v, [turnovers, balance])| {
            let own = |m: &u64| v.as_ref().filter(|_| *m == mask);
            if !month {
                return Ok([own(balance).cloned(), None, None, None]);
            }
            let sides = own(turnovers)
                .map(|v| turnover(name, side, v))
                .transpose()?;
            let [dt, ct] = match sides {
                Some([dt, _]) if side.debit => [Some(dt), None],
                Some([_, ct]) => [None, Some(ct)],
                None => [None, None],
            };
            Ok([None, dt, ct, own(balance).cloned()])
        })
        .collect()
}

fn batched(
    name: &str,
    side: &AccSide,
    masks: &Masks,
    mask: u64,
    p: DateTime,
    several: bool,
) -> Result<Vec<Cells>, HostError> {
    let month = month_start(side.period);
    let zero = || Some(Numeric::from_i64(0));
    let resources = side.res.iter().zip(&masks.of);
    resources
        .map(|(v, [turnovers, balance])| {
            let before = !several || month < p;
            let (of_balance, of_turnovers) = (*balance == mask, *turnovers == mask);
            let now = several && month == p;
            let start = if before && of_balance {
                v.clone()
            } else {
                zero()
            };
            let [dt, ct] = match v {
                _ if !(now && of_turnovers) => [zero(), zero()],
                Some(v) => turnover(name, side, v)?.map(Some),
                None if side.debit => [None, zero()],
                None => [zero(), None],
            };
            let difference = if now && of_balance { v.clone() } else { zero() };
            Ok([start, dt, ct, difference])
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn add_sums(
    name: &str,
    sums: &mut Vec<Sums>,
    layouts: &[(usize, Layout)],
    table: usize,
    side: &AccSide,
    period: DateTime,
    values: &[FieldValue],
    cells: &[Cells],
) -> Result<(), HostError> {
    let (_, lay) = layouts
        .get(table)
        .ok_or_else(|| refusal(name, "таблица итогов"))?;
    let probe = lay.probe(side, period, values);
    let at = match sums
        .iter()
        .position(|s| s.table == table && same_keys(&s.probe, &probe))
    {
        Some(at) => at,
        None => {
            sums.push(Sums {
                table,
                account: match &side.account {
                    FieldValue::Ref { id, .. } => id.0,
                    _ => [0; 16],
                },
                probe,
                cells: vec![Default::default(); cells.len()],
            });
            sums.len() - 1
        }
    };
    let Some(sum) = sums.get_mut(at) else {
        return Ok(());
    };
    for (i, (into, from)) in sum.cells.iter_mut().zip(cells).enumerate() {
        for (into, v) in into.iter_mut().zip(from) {
            *into = Some(match (into.take().flatten(), v) {
                (Some(a), Some(b)) => Some(lay.sum(name, i, &a, b)?),
                (a, b) => a.or_else(|| b.clone()),
            });
        }
    }
    Ok(())
}
