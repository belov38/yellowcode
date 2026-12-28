use std::collections::VecDeque;
use std::rc::Rc;

use bsl_prim::{BslDate, Number};
use ibschema::storage::{FieldId, IndexId, TableId, TableInfo};
use query_ir::ir::raw_layout as raw;
use query_ir::lower::{AccumulationRowsL, RegisterRowsKindL, RegisterRowsL, StoredTotals};
use query_ir::schema::VtKind;
use query_ir::{ExecError, QValue};
use std::ops::Bound;

use super::accounting::{self, DrCrSelection};
use super::dbeng_hash::{
    BalanceHashSpec, DbengHashTable, RegOrder, StagedSpec, field_hash_supported, hash_field,
};
use super::{
    Cx, MemBudget, Op, accounting_balance, accounting_balance_and_turnovers, accounting_turnovers,
};
use crate::key::{Key, try_key_of};
use crate::model::row_model;
use crate::register::{RegisterKind, RegisterSettings};
use crate::source::{Row, RowIter};

fn fatal(s: impl Into<String>) -> ExecError {
    ExecError::Fatal(s.into())
}

use query_ir::value::register_bounds::{
    Bnd, Point, Rec, after_start, before_end, bound_of, in_balance,
};

fn date_of(b: Bnd) -> Option<BslDate> {
    match b {
        Bnd::None => None,
        Bnd::Date(d) | Bnd::Moment(d, _) => Some(d),
        Bnd::Incl(Point::Date(d) | Point::Moment(d, _))
        | Bnd::Excl(Point::Date(d) | Point::Moment(d, _)) => Some(d),
    }
}

fn month_start(d: BslDate) -> Option<BslDate> {
    let p = d.parts();
    BslDate::from_parts(p.year, p.month, 1, 0, 0, 0)
}

fn next_month(d: BslDate) -> Option<BslDate> {
    let p = d.parts();
    if p.month >= 12 {
        BslDate::from_parts(p.year + 1, 1, 1, 0, 0, 0)
    } else {
        BslDate::from_parts(p.year, p.month + 1, 1, 0, 0, 0)
    }
}

fn plus_second(d: BslDate) -> Option<BslDate> {
    let p = d.parts();
    let base = BslDate::from_parts(p.year, p.month, p.day, 0, 0, 0)?;
    let one = BslDate::from_parts(p.year, p.month, p.day, 0, 0, 1)?;
    BslDate::from_ticks(d.ticks() + (one.ticks() - base.ticks()))
}

fn end_point(end: Bnd, adjusted: bool) -> Option<BslDate> {
    match end {
        Bnd::Date(d) | Bnd::Incl(Point::Date(d)) if adjusted => Some(d),
        Bnd::Date(d) | Bnd::Incl(Point::Date(d)) => plus_second(d),
        Bnd::Excl(Point::Date(d)) => Some(d),
        _ => None,
    }
}

fn accounting_point(settings: &RegisterSettings) -> Option<BslDate> {
    settings.calculated.and_then(next_month)
}

fn calculated_months(start: Bnd, end: Bnd, calculated: Option<BslDate>, adjusted: bool) -> bool {
    let start = match start {
        Bnd::Date(d) | Bnd::Incl(Point::Date(d)) => Some(d),
        Bnd::Excl(Point::Date(d)) => plus_second(d),
        _ => None,
    };
    let whole = |d: Option<BslDate>| d.filter(|d| month_start(*d) == Some(*d));
    match (whole(start), whole(end_point(end, adjusted)), calculated) {
        (Some(_), Some(end), Some(calculated)) => end.ticks() <= calculated.ticks(),
        _ => false,
    }
}

fn has_calculated_month(
    dates: [Option<BslDate>; 2],
    calculated: Option<BslDate>,
    adjusted: bool,
) -> bool {
    let [start, end] = dates.map(|d| d.filter(|d| *d != BslDate::EMPTY));
    let Some(calculated) = calculated else {
        return false;
    };
    let Some(start) = start else {
        return true;
    };
    let month = month_start(start).and_then(|m| if m == start { Some(m) } else { next_month(m) });
    month.and_then(next_month).is_some_and(|after| {
        after.ticks() <= calculated.ticks()
            && end.is_none_or(|end| {
                let end = if adjusted {
                    Some(end)
                } else {
                    plus_second(end)
                };
                end.is_some_and(|end| after.ticks() <= end.ticks())
            })
    })
}

pub(super) fn current_point() -> Option<BslDate> {
    BslDate::from_parts(3999, 11, 1, 0, 0, 0)
}

fn first_point_after(b: Bnd) -> Option<Option<BslDate>> {
    match b {
        Bnd::None => Some(None),
        Bnd::Date(d) | Bnd::Excl(Point::Date(d)) => Some(Some(d)),
        Bnd::Moment(d, _)
        | Bnd::Incl(Point::Date(d) | Point::Moment(d, _))
        | Bnd::Excl(Point::Moment(d, _)) => plus_second(d).map(Some),
    }
}

fn prev_month(d: BslDate) -> Option<BslDate> {
    let p = d.parts();
    if p.month <= 1 {
        BslDate::from_parts(p.year - 1, 12, 1, 0, 0, 0)
    } else {
        BslDate::from_parts(p.year, p.month - 1, 1, 0, 0, 0)
    }
}

#[derive(Clone, Debug)]
enum Part {
    Movements {
        keep: Keep,
        balance: bool,
        neg: bool,
    },
    Totals {
        at: BslDate,
    },
    Turnovers {
        lo: Option<BslDate>,
        hi: Option<BslDate>,
    },
}

#[derive(Clone, Copy, Debug)]
enum Keep {
    InBalance(Bnd),
    InBalanceFrom(Bnd, BslDate),
    OutBalanceBefore(Bnd, BslDate),
    Window {
        start: Bnd,
        end: Bnd,
        months: Option<(Option<BslDate>, Option<BslDate>)>,
    },
}

#[derive(Debug)]
pub(crate) struct SelectedRegister {
    pub(crate) bounds: [Option<QValue>; 2],
    pub(crate) settings: RegisterSettings,
    parts: SelectedParts,
    _charge: Option<super::OwnedCharge>,
}

#[derive(Debug)]
enum SelectedParts {
    Accumulation(Vec<Part>),
    Accounting(DrCrSelection),
    AccountingTurnoversMain,
    AccountingBalance,
    AccountingBalanceAndTurnovers,
}

impl SelectedRegister {
    pub(crate) fn metadata_bytes(&self) -> usize {
        let values = self
            .bounds
            .iter()
            .flatten()
            .map(crate::model::value_model)
            .sum::<u64>();
        std::mem::size_of::<Self>()
            .saturating_add(16)
            .saturating_add(match &self.parts {
                SelectedParts::Accumulation(parts) => {
                    parts.capacity().saturating_mul(std::mem::size_of::<Part>())
                }
                SelectedParts::Accounting(_)
                | SelectedParts::AccountingTurnoversMain
                | SelectedParts::AccountingBalance
                | SelectedParts::AccountingBalanceAndTurnovers => 0,
            })
            .saturating_add(usize::try_from(values).unwrap_or(usize::MAX))
    }

    pub(crate) fn tables(&self, step: &RegisterRowsL) -> impl Iterator<Item = TableId> + '_ {
        let (movements, totals, turnovers) = match &step.rows {
            RegisterRowsKindL::Accumulation(a) => (
                Some(a.movements),
                a.totals.as_ref().map(|t| t.table),
                a.turnovers.as_ref().map(|t| t.table),
            ),
            RegisterRowsKindL::Accounting(_)
            | RegisterRowsKindL::AccountingTurnovers(_)
            | RegisterRowsKindL::AccountingBalance(_)
            | RegisterRowsKindL::AccountingBalanceAndTurnovers(_) => (None, None, None),
        };
        let (parts, accounting) = match &self.parts {
            SelectedParts::Accumulation(parts) => (parts.as_slice(), [None, None, None, None]),
            SelectedParts::AccountingTurnoversMain => {
                let tables = match &step.rows {
                    RegisterRowsKindL::AccountingTurnovers(a) => [
                        Some(a.inputs.main),
                        a.ext_dims.as_ref().map(|e| e.section),
                        a.ext_dims
                            .as_ref()
                            .and_then(|e| e.acc_rg_ed.as_ref())
                            .map(|ed| ed.table),
                        None,
                    ],
                    _ => [None, None, None, None],
                };
                (&[][..], tables)
            }
            SelectedParts::AccountingBalance => {
                let tables = match &step.rows {
                    RegisterRowsKindL::AccountingBalance(a) => [
                        Some(a.inputs.main),
                        Some(a.inputs.chart),
                        a.ext1.as_ref().map(|e| e.section),
                        a.ext1.as_ref().and_then(|e| e.ed.map(|ed| ed.table)),
                    ],
                    _ => [None, None, None, None],
                };
                (&[][..], tables)
            }
            SelectedParts::AccountingBalanceAndTurnovers => {
                let tables = match &step.rows {
                    RegisterRowsKindL::AccountingBalanceAndTurnovers(a) => [
                        Some(a.inputs.main),
                        Some(a.inputs.chart),
                        a.ext_dims.as_ref().map(|e| e.section),
                        a.ext_dims
                            .as_ref()
                            .and_then(|e| e.acc_rg_ed.as_ref())
                            .map(|ed| ed.table),
                    ],
                    _ => [None, None, None, None],
                };
                (&[][..], tables)
            }
            SelectedParts::Accounting(mode) => {
                let tables = match (&step.rows, mode) {
                    (RegisterRowsKindL::Accounting(a), DrCrSelection::Main) => {
                        [Some(a.inputs.main), None, None, None]
                    }
                    (RegisterRowsKindL::Accounting(a), DrCrSelection::CtAndMain { .. }) => {
                        [Some(a.inputs.ct), Some(a.inputs.main), None, None]
                    }
                    _ => [None, None, None, None],
                };
                (&[][..], tables)
            }
        };
        parts
            .iter()
            .filter_map(move |part| match part {
                Part::Movements { .. } => movements,
                Part::Totals { .. } => totals,
                Part::Turnovers { .. } => turnovers,
            })
            .chain(accounting.into_iter().flatten())
    }
}

pub struct RegisterRows<'a> {
    step: RegisterRowsL,
    chart: Option<super::BoxOp<'a>>,
    balance_hash: Option<BalanceHashSpec>,
    staged: Option<StagedSpec>,
    sorted: Option<super::sorted_table::SortedSpec>,
    buffered: Option<VecDeque<Row>>,
    buffered_bytes: u64,
    selected: Option<Rc<SelectedRegister>>,
    cursor: usize,
    observation: Option<crate::observe::RegisterObservation>,
    totals: bool,
    cur: Option<(Part, RowIter<'a>)>,
    accounting: Option<accounting::Cursor<'a>>,
    turnovers: Option<accounting_turnovers::Cursor<'a>>,
    balance: Option<accounting_balance::Cursor<'a>>,
    balance_and_turnovers: Option<accounting_balance_and_turnovers::Cursor<'a>>,
}

impl<'a> RegisterRows<'a> {
    pub(crate) fn with_chart(mut self, chart: Option<super::BoxOp<'a>>) -> Self {
        self.chart = chart;
        self
    }

    pub(crate) fn with_totals(mut self, totals: bool) -> Self {
        self.totals = totals;
        self
    }

    pub(crate) fn with_order(mut self, order: Option<RegOrder>) -> Self {
        match order {
            Some(RegOrder::Balance(b)) => self.balance_hash = Some(b),
            Some(RegOrder::Staged(t)) => self.staged = Some(t),
            Some(RegOrder::Sorted(t)) => self.sorted = Some(t),
            None => {}
        }
        self
    }

    pub fn new(step: RegisterRowsL) -> RegisterRows<'a> {
        Self::observed(step, None)
    }

    pub(crate) fn observed(
        step: RegisterRowsL,
        observation: Option<crate::observe::RegisterObservation>,
    ) -> RegisterRows<'a> {
        RegisterRows {
            step,
            chart: None,
            balance_hash: None,
            staged: None,
            sorted: None,
            buffered: None,
            buffered_bytes: 0,
            selected: None,
            cursor: 0,
            observation,
            totals: false,
            cur: None,
            accounting: None,
            turnovers: None,
            balance: None,
            balance_and_turnovers: None,
        }
    }

    fn release_buffered(&mut self, mem: &MemBudget<'_>) {
        self.buffered = None;
        let bytes = std::mem::take(&mut self.buffered_bytes);
        if bytes > 0 {
            mem.shrink(bytes);
        }
    }
}

fn select_parts(
    st: &RegisterRowsL,
    bounds: &[Option<QValue>; 2],
    s: &RegisterSettings,
) -> Result<Vec<Part>, ExecError> {
    let RegisterRowsKindL::Accumulation(stored) = &st.rows else {
        return Err(fatal("accounting DrCrTurnovers: execution is not enabled"));
    };
    let b0 = bound_of(bounds[0].as_ref());
    let b1 = bound_of(bounds[1].as_ref());
    let mut parts = Vec::new();
    let balance_at = |b: Bnd, parts: &mut Vec<Part>| -> Result<(), ExecError> {
        balance_parts(stored, s, b, parts)
    };
    match st.kind {
        VtKind::Balance => balance_at(b0, &mut parts)?,
        VtKind::BalanceAndTurnovers => {
            if b0 != Bnd::None {
                balance_at(opening_bound(b0), &mut parts)?;
            }
            parts.push(Part::Movements {
                keep: Keep::Window {
                    start: b0,
                    end: b1,
                    months: None,
                },
                balance: false,
                neg: false,
            });
        }
        _ => {
            let table = turnover_months(stored, s, b0, b1);
            let months = table.map(|(lo, hi, _)| (lo, hi));
            if let Some((lo, hi)) = months {
                parts.push(Part::Turnovers { lo, hi });
            }
            if table.is_none_or(|(_, _, edges)| edges) {
                parts.push(Part::Movements {
                    keep: Keep::Window {
                        start: b0,
                        end: b1,
                        months,
                    },
                    balance: false,
                    neg: false,
                });
            }
        }
    }
    Ok(parts)
}

fn opening_bound(b: Bnd) -> Bnd {
    match b {
        Bnd::None => Bnd::None,
        Bnd::Date(d) => Bnd::Date(d),
        Bnd::Moment(d, r) => Bnd::Moment(d, r),
        Bnd::Incl(p) => Bnd::Excl(p),
        Bnd::Excl(p) => Bnd::Incl(p),
    }
}

fn lacks_needed_dims(st: &AccumulationRowsL, t: &StoredTotals) -> bool {
    st.needed_dims
        .iter()
        .zip(&t.dims)
        .any(|(need, d)| *need && d.is_none())
}

fn balance_parts(
    st: &AccumulationRowsL,
    s: &RegisterSettings,
    b: Bnd,
    parts: &mut Vec<Part>,
) -> Result<(), ExecError> {
    let movements = |keep| Part::Movements {
        keep,
        balance: true,
        neg: false,
    };
    if st.totals.as_ref().is_none_or(|t| lacks_needed_dims(st, t)) {
        parts.push(movements(Keep::InBalance(b)));
        return Ok(());
    }
    let current = if s.current { current_point() } else { None };
    let last_monthly = s.calculated.and_then(|c| {
        if c.ticks() < s.min_period.ticks() {
            Some(c)
        } else {
            prev_month(s.min_period)
        }
    });
    let want = first_point_after(b).ok_or_else(|| fatal("register boundary out of range"))?;
    let after = match want {
        None => current,
        Some(p) => {
            let m = match month_start(p) {
                Some(x) if x.ticks() == p.ticks() => Some(p),
                _ => next_month(p),
            };
            match (m, last_monthly) {
                (Some(m), Some(last)) if m.ticks() <= last.ticks() => Some(m),
                _ => current,
            }
        }
    };
    if let Some(at) = after {
        parts.push(Part::Totals { at });
        let empty_correction = matches!(b, Bnd::Date(d) | Bnd::Excl(Point::Date(d)) if d == at);
        if want.is_some() && !empty_correction {
            parts.push(Part::Movements {
                keep: Keep::OutBalanceBefore(b, at),
                balance: true,
                neg: true,
            });
        }
        return Ok(());
    }
    match last_monthly {
        Some(last) => {
            parts.push(Part::Totals { at: last });
            parts.push(movements(Keep::InBalanceFrom(b, last)));
        }
        None => parts.push(movements(Keep::InBalance(b))),
    }
    Ok(())
}

fn one_point_in_index_order(
    src: &dyn crate::source::DataSource,
    st: &AccumulationRowsL,
    s: &RegisterSettings,
    parts: &[Part],
) -> Result<bool, ExecError> {
    if s.use_splitter || !matches!(parts, [Part::Totals { .. }]) {
        return Ok(false);
    }
    let Some(t) = st.totals.as_ref() else {
        return Ok(false);
    };
    let Some((i, prefix)) = by_dims(src.map(), t) else {
        return Ok(false);
    };
    single_area(src, t.table, i, prefix)
}

fn single_area(
    src: &dyn crate::source::DataSource,
    table: TableId,
    index: IndexId,
    prefix: usize,
) -> Result<bool, ExecError> {
    if prefix == 0 {
        return Ok(true);
    }
    Ok(src
        .index_prefixes(table, index, prefix, 1)?
        .is_some_and(|p| p.tuples.len() <= 1))
}

fn area_key(
    src: &dyn crate::source::DataSource,
    table: TableId,
    index: IndexId,
    prefix: usize,
) -> Result<Option<Vec<QValue>>, ExecError> {
    if prefix == 0 {
        return Ok(Some(Vec::new()));
    }
    let Some(areas) = src.index_prefixes(table, index, prefix, 1)? else {
        return Ok(None);
    };
    Ok(match areas.tuples.as_slice() {
        [one] if one.len() == prefix && !one.iter().any(|v| matches!(v, QValue::Null)) => {
            Some(one.clone())
        }
        _ => None,
    })
}

fn has_nonzero_selected(row: &Row, nd: usize, selected_resources: &[usize]) -> bool {
    selected_resources.iter().any(|&r| {
        row.get(raw::component(nd, r, raw::BALANCE))
            .is_some_and(|v| !num(v).is_zero())
    })
}

fn add_balance_row(dst: &mut Row, src: &Row, nd: usize, nr: usize) {
    for r in 0..nr {
        let pos_bal = raw::component(nd, r, raw::BALANCE);
        let pos_cls = raw::component(nd, r, raw::CLOSING);
        let delta = src.get(pos_bal).map_or_else(Number::zero, num);
        let sum = dst.get(pos_bal).map_or_else(Number::zero, num).add(&delta);
        if let Some(slot) = dst.get_mut(pos_bal) {
            *slot = QValue::Number(sum.clone());
        }
        if let Some(slot) = dst.get_mut(pos_cls) {
            *slot = QValue::Number(sum);
        }
    }
}

struct BalanceHashCtx<'a> {
    dim_order: &'a [usize],
    table_info: &'a TableInfo,
    dim_fields: &'a [FieldId],
    nd: usize,
    nr: usize,
}

fn feed_balance_hash(
    ht: &mut DbengHashTable<Row>,
    row: Row,
    hcx: &BalanceHashCtx<'_>,
    cx: &Cx<'_>,
) -> Result<(), ExecError> {
    let mut hash = 0u32;
    let mut keys = Vec::with_capacity(hcx.dim_order.len());
    let mut keys_bytes = 0u64;
    for &d in hcx.dim_order {
        let val = row.get(raw::DIMS + d).unwrap_or(&QValue::Null);
        let field = *hcx
            .dim_fields
            .get(d)
            .ok_or_else(|| fatal("balance hash: dimension field out of range"))?;
        hash = hash_field(hash, hcx.table_info, field, val)
            .ok_or_else(|| fatal("balance hash: unsupported dimension column"))?;
        let k = try_key_of(val, cx.coll)?;
        keys_bytes = keys_bytes
            .saturating_add(std::mem::size_of::<Key>() as u64)
            .saturating_add(k.0.len() as u64);
        keys.push(k);
    }
    if let Some(existing) = ht.get_mut(hash, &keys) {
        add_balance_row(existing, &row, hcx.nd, hcx.nr);
        return Ok(());
    }
    let extra_bytes = keys_bytes.saturating_add(row_model(&row));
    ht.insert_new(hash, keys, row, extra_bytes, &cx.mem)
}

fn cond_holds(cond: &[query_ir::PExpr], row: &Row, cx: &Cx<'_>) -> Result<bool, ExecError> {
    for pred in cond {
        if crate::eval::truth(&super::eval(pred, row, cx)?) != Some(true) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn turnover_months(
    st: &AccumulationRowsL,
    s: &RegisterSettings,
    b0: Bnd,
    b1: Bnd,
) -> Option<(Option<BslDate>, Option<BslDate>, bool)> {
    let tn = st.turnovers.as_ref()?;
    if s.agg_mode || !st.coarse || st.dims.is_empty() || lacks_needed_dims(st, tn) {
        return None;
    }
    let (lo, left) = match b0 {
        Bnd::None => (None, false),
        Bnd::Date(d) | Bnd::Incl(Point::Date(d)) => {
            let m = month_start(d)?;
            if m.ticks() == d.ticks() {
                (Some(m), false)
            } else {
                (Some(next_month(d)?), true)
            }
        }
        Bnd::Excl(Point::Date(d)) => {
            let lo = next_month(d)?;
            (Some(lo), lo.ticks() != plus_second(d)?.ticks())
        }
        _ => (Some(next_month(date_of(b0)?)?), true),
    };
    let (hi, right) = match b1 {
        Bnd::None => (None, false),
        Bnd::Date(d) | Bnd::Incl(Point::Date(d)) => {
            let end = plus_second(d)?;
            let hi = month_start(end)?;
            (Some(hi), hi.ticks() != end.ticks())
        }
        Bnd::Excl(Point::Date(d)) => {
            let hi = month_start(d)?;
            (Some(hi), hi.ticks() != d.ticks())
        }
        _ => (Some(month_start(date_of(b1)?)?), true),
    };
    if let (Some(l), Some(h)) = (lo, hi)
        && h.ticks() <= l.ticks()
    {
        return None;
    }
    Some((lo, hi, left || right))
}

fn get(row: &Row, f: FieldId) -> &QValue {
    row.get(usize::from(f.0)).unwrap_or(&QValue::Null)
}

fn num(v: &QValue) -> Number {
    match v {
        QValue::Number(n) => n.clone(),
        _ => Number::zero(),
    }
}

fn rec(v: &QValue) -> Rec {
    match v {
        QValue::Ref { table, id } => (*table, *id),
        _ => (0, [0; 16]),
    }
}

impl<'a> RegisterRows<'a> {
    fn width(&self) -> usize {
        self.step.raw_width()
    }

    fn base(&self, period: QValue, recorder: QValue, line: QValue, dims: Vec<QValue>) -> Row {
        let mut out = Vec::with_capacity(self.width());
        out.push(period);
        out.push(recorder);
        out.push(line);
        out.extend(dims);
        out.resize(self.width(), QValue::Number(Number::zero()));
        out
    }

    fn set(&self, row: &mut Row, r: usize, c: usize, v: Number) {
        if let Some(x) = row.get_mut(raw::component(
            match &self.step.rows {
                RegisterRowsKindL::Accumulation(a) => a.dims.len(),
                RegisterRowsKindL::Accounting(a) => a.keys.len() + a.ext_dims.len(),
                RegisterRowsKindL::AccountingTurnovers(a) => {
                    usize::from(a.account) + a.ext_dims.as_ref().map_or(0, |e| e.slots.len())
                }
                RegisterRowsKindL::AccountingBalance(a) => 2 + a.ext_count(),
                RegisterRowsKindL::AccountingBalanceAndTurnovers(a) => {
                    2 + a.dims.len() + a.ext_count()
                }
            },
            r,
            c,
        )) {
            *x = QValue::Number(v);
        }
    }

    fn movement(&self, part: &Part, m: &Row) -> Option<Row> {
        let RegisterRowsKindL::Accumulation(st) = &self.step.rows else {
            return None;
        };
        let Part::Movements { keep, balance, neg } = part else {
            return None;
        };
        if !matches!(get(m, st.active), QValue::Bool(true)) {
            return None;
        }
        let QValue::Date(t) = *get(m, st.period) else {
            return None;
        };
        let r = rec(get(m, st.recorder));
        let take = match *keep {
            Keep::InBalance(b) => in_balance(t, r, b),
            Keep::InBalanceFrom(b, from) => in_balance(t, r, b) && t.ticks() >= from.ticks(),
            Keep::OutBalanceBefore(b, to) => !in_balance(t, r, b) && t.ticks() < to.ticks(),
            Keep::Window { start, end, months } => {
                after_start(t, r, start)
                    && before_end(t, r, end)
                    && !months.is_some_and(|(lo, hi)| {
                        lo.is_none_or(|l| t.ticks() >= l.ticks())
                            && hi.is_none_or(|h| t.ticks() < h.ticks())
                    })
            }
        };
        if !take {
            return None;
        }
        let expense = st.record_kind.is_some_and(|k| match get(m, k) {
            QValue::Number(n) => *n != Number::zero(),
            QValue::SysEnum(_, i) => *i != 0,
            _ => false,
        });
        let dims = st.dims.iter().map(|f| get(m, *f).clone()).collect();
        let mut out = self.base(
            QValue::Date(t),
            get(m, st.recorder).clone(),
            get(m, st.line).clone(),
            dims,
        );
        if *balance && st.periodic && self.step.kind == VtKind::BalanceAndTurnovers {
            if let Some(period) = out.get_mut(raw::PERIOD) {
                *period = QValue::Null;
            }
        }
        for (i, f) in st.resources.iter().enumerate() {
            let q = num(get(m, *f));
            if *balance {
                let mut v = if expense { q.neg() } else { q };
                if *neg {
                    v = v.neg();
                }
                self.set(&mut out, i, raw::BALANCE, v.clone());
                self.set(&mut out, i, raw::CLOSING, v);
            } else {
                let (p, e) = if expense {
                    (Number::zero(), q)
                } else {
                    (q, Number::zero())
                };
                let o = p.sub(&e);
                self.set(&mut out, i, raw::RECEIPT, p);
                self.set(&mut out, i, raw::EXPENSE, e);
                self.set(&mut out, i, raw::TURNOVER, o.clone());
                self.set(&mut out, i, raw::CLOSING, o);
            }
        }
        Some(out)
    }

    fn stored(&self, part: &Part, t: &StoredTotals, row: &Row) -> Option<Row> {
        let QValue::Date(p) = *get(row, t.period) else {
            return None;
        };
        let turnover = match part {
            Part::Totals { at } if p.ticks() == at.ticks() => false,
            Part::Turnovers { lo, hi }
                if lo.is_none_or(|l| p.ticks() >= l.ticks())
                    && hi.is_none_or(|h| p.ticks() < h.ticks()) =>
            {
                true
            }
            _ => return None,
        };
        let dims = t
            .dims
            .iter()
            .map(|f| f.map_or(QValue::Null, |f| get(row, f).clone()))
            .collect();
        let mut out = self.base(
            if turnover {
                QValue::Date(p)
            } else {
                QValue::Null
            },
            QValue::Null,
            QValue::Null,
            dims,
        );
        for (i, f) in t.resources.iter().enumerate() {
            let v = num(get(row, *f));
            if turnover {
                self.set(&mut out, i, raw::RECEIPT, v.clone());
                self.set(&mut out, i, raw::TURNOVER, v.clone());
            } else {
                self.set(&mut out, i, raw::BALANCE, v.clone());
            }
            self.set(&mut out, i, raw::CLOSING, v);
        }
        Some(out)
    }

    fn open(&self, part: &Part, cx: &Cx<'a>) -> Result<RowIter<'a>, ExecError> {
        let RegisterRowsKindL::Accumulation(st) = &self.step.rows else {
            return Err(fatal(
                "accounting DrCrTurnovers: invalid accumulation cursor",
            ));
        };
        let src = cx.src;
        match part {
            Part::Movements {
                keep: Keep::Window { start, end, .. },
                ..
            } if self.step.kind == VtKind::Turnovers
                && st.balance_register
                && (*start != Bnd::None || *end != Bnd::None)
                && let Some((idx, prefix)) = by_period(src.map(), st) =>
            {
                self.open_movements_by_period(part, st, idx, prefix, cx)
            }
            Part::Movements { .. } => {
                let mut fields = vec![st.period, st.recorder, st.line, st.active];
                fields.extend(st.record_kind);
                fields.extend(st.dims.iter().copied());
                fields.extend(st.resources.iter().copied());
                src.scan_fields(st.movements, &fields)
            }
            Part::Totals { at } => {
                let t = st.totals.as_ref().ok_or_else(|| fatal("no totals table"))?;
                match by_dims(src.map(), t) {
                    Some((i, prefix)) => {
                        let key = area_key(src, t.table, i, prefix)?.map(|mut k| {
                            k.push(QValue::Date(*at));
                            k
                        });
                        let bound = key
                            .as_ref()
                            .map_or(Bound::Unbounded, |k| Bound::Included(&k[..]));
                        src.range_fields(t.table, i, bound, bound, false, &stored_fields(t))
                    }
                    None => src.scan_fields(t.table, &stored_fields(t)),
                }
            }
            Part::Turnovers { .. } => {
                let t = st
                    .turnovers
                    .as_ref()
                    .ok_or_else(|| fatal("no turnover table"))?;
                src.scan_fields(t.table, &stored_fields(t))
            }
        }
    }
    fn open_movements_by_period(
        &self,
        part: &Part,
        st: &AccumulationRowsL,
        idx: IndexId,
        prefix: usize,
        cx: &Cx<'a>,
    ) -> Result<RowIter<'a>, ExecError> {
        let mut fields = vec![st.period, st.recorder, st.line, st.active];
        fields.extend(st.record_kind);
        fields.extend(st.dims.iter().copied());
        fields.extend(st.resources.iter().copied());
        let (mut lo, mut hi) = (Bound::Unbounded, Bound::Unbounded);
        if let Some(area) = area_key(cx.src, st.movements, idx, prefix)?
            && let Part::Movements { keep, .. } = part
        {
            let at = |d: BslDate| {
                let mut key = area.clone();
                key.push(QValue::Date(d));
                key
            };
            match keep {
                Keep::InBalanceFrom(_, from) => lo = Bound::Included(at(*from)),
                Keep::OutBalanceBefore(_, to) => hi = Bound::Excluded(at(*to)),
                Keep::Window { start, end, .. } => {
                    if let Some(d) = date_of(*start) {
                        lo = Bound::Included(at(d));
                    }
                    if let Some(d) = date_of(*end) {
                        hi = Bound::Included(at(d));
                    }
                }
                Keep::InBalance(_) => {}
            }
        }
        cx.src.range_fields(
            st.movements,
            idx,
            lo.as_ref().map(Vec::as_slice),
            hi.as_ref().map(Vec::as_slice),
            false,
            &fields,
        )
    }

    fn build_balance_hash_rows(
        &self,
        st: &AccumulationRowsL,
        s: &RegisterSettings,
        parts: &[Part],
        spec: &BalanceHashSpec,
        cx: &mut Cx<'a>,
    ) -> Result<Option<Vec<Row>>, ExecError> {
        let Some(dim_order) = spec.dim_order.as_ref() else {
            return Ok(None);
        };
        let nd = st.dims.len();
        let nr = st.resources.len();
        if dim_order.iter().any(|&d| d >= nd) {
            return Ok(None);
        }
        let selected = &spec.selected_resources;

        struct TotalsInput<'t> {
            stored: &'t StoredTotals,
            info: &'t TableInfo,
            dim_fields: Vec<FieldId>,
        }

        let check_totals = || -> Result<Option<TotalsInput<'_>>, ExecError> {
            let Some(t) = st.totals.as_ref() else {
                return Ok(None);
            };
            let Some((idx, prefix)) = by_dims(cx.src.map(), t) else {
                return Ok(None);
            };
            if !single_area(cx.src, t.table, idx, prefix)? {
                return Ok(None);
            }
            let Some(info) = cx.src.map().try_table(t.table) else {
                return Ok(None);
            };
            let mut dim_fields = Vec::with_capacity(nd);
            for (d, slot) in t.dims.iter().enumerate() {
                if let Some(f) = *slot {
                    if dim_order.contains(&d) && !field_hash_supported(info, f) {
                        return Ok(None);
                    }
                    dim_fields.push(f);
                } else {
                    if dim_order.contains(&d) {
                        return Ok(None);
                    }
                    dim_fields.push(FieldId(0));
                }
            }
            Ok(Some(TotalsInput {
                stored: t,
                info,
                dim_fields,
            }))
        };

        let check_movements = || -> Result<Option<(IndexId, usize, &TableInfo)>, ExecError> {
            let Some((idx, prefix)) = by_period(cx.src.map(), st) else {
                return Ok(None);
            };
            if !single_area(cx.src, st.movements, idx, prefix)? {
                return Ok(None);
            }
            let Some(info) = cx.src.map().try_table(st.movements) else {
                return Ok(None);
            };
            for &d in dim_order {
                let Some(&f) = st.dims.get(d) else {
                    return Ok(None);
                };
                if !field_hash_supported(info, f) {
                    return Ok(None);
                }
            }
            Ok(Some((idx, prefix, info)))
        };

        match parts {
            [part @ Part::Totals { .. }] => {
                let Some(tot) = check_totals()? else {
                    return Ok(None);
                };
                let t_hcx = BalanceHashCtx {
                    dim_order,
                    table_info: tot.info,
                    dim_fields: &tot.dim_fields,
                    nd,
                    nr,
                };
                let mut ht = DbengHashTable::new(&cx.mem)?;
                let run = (|| -> Result<(), ExecError> {
                    for row in self.open(part, cx)? {
                        cx.tick()?;
                        let row = row?;
                        let Some(raw_row) = self.stored(part, tot.stored, &row) else {
                            continue;
                        };
                        if !selected.is_empty() && !has_nonzero_selected(&raw_row, nd, selected) {
                            continue;
                        }
                        if !cond_holds(&spec.cond, &raw_row, cx)? {
                            continue;
                        }
                        feed_balance_hash(&mut ht, raw_row, &t_hcx, cx)?;
                    }
                    Ok(())
                })();
                if let Err(e) = run {
                    ht.free(&cx.mem);
                    return Err(e);
                }
                let out = ht
                    .into_values_ordered(&cx.mem)
                    .into_iter()
                    .filter(|r| selected.is_empty() || has_nonzero_selected(r, nd, selected))
                    .collect();
                Ok(Some(out))
            }
            [part @ Part::Movements { .. }] => {
                let Some((mv_idx, mv_prefix, mv_info)) = check_movements()? else {
                    return Ok(None);
                };
                let mv_hcx = BalanceHashCtx {
                    dim_order,
                    table_info: mv_info,
                    dim_fields: &st.dims,
                    nd,
                    nr,
                };
                let mut ht = DbengHashTable::new(&cx.mem)?;
                let run = (|| -> Result<(), ExecError> {
                    for row in self.open_movements_by_period(part, st, mv_idx, mv_prefix, cx)? {
                        cx.tick()?;
                        let row = row?;
                        let Some(raw_row) = self.movement(part, &row) else {
                            continue;
                        };
                        if !cond_holds(&spec.cond, &raw_row, cx)? {
                            continue;
                        }
                        feed_balance_hash(&mut ht, raw_row, &mv_hcx, cx)?;
                    }
                    Ok(())
                })();
                if let Err(e) = run {
                    ht.free(&cx.mem);
                    return Err(e);
                }
                let out = ht
                    .into_values_ordered(&cx.mem)
                    .into_iter()
                    .filter(|r| selected.is_empty() || has_nonzero_selected(r, nd, selected))
                    .collect();
                Ok(Some(out))
            }
            [p_tot @ Part::Totals { .. }, p_mov @ Part::Movements { .. }] => {
                let Some(tot) = check_totals()? else {
                    return Ok(None);
                };
                let Some((mv_idx, mv_prefix, mv_info)) = check_movements()? else {
                    return Ok(None);
                };
                let t_hcx = BalanceHashCtx {
                    dim_order,
                    table_info: tot.info,
                    dim_fields: &tot.dim_fields,
                    nd,
                    nr,
                };
                let mv_hcx = BalanceHashCtx {
                    dim_order,
                    table_info: mv_info,
                    dim_fields: &st.dims,
                    nd,
                    nr,
                };
                let mut h_out = DbengHashTable::new(&cx.mem)?;
                let run = (|| -> Result<(), ExecError> {
                    if s.use_splitter || dim_order.len() != nd {
                        let mut h1 = DbengHashTable::new(&cx.mem)?;
                        let r1 = (|| -> Result<(), ExecError> {
                            for row in self.open(p_tot, cx)? {
                                cx.tick()?;
                                let row = row?;
                                let Some(raw_row) = self.stored(p_tot, tot.stored, &row) else {
                                    continue;
                                };
                                if !selected.is_empty()
                                    && !has_nonzero_selected(&raw_row, nd, selected)
                                {
                                    continue;
                                }
                                if !cond_holds(&spec.cond, &raw_row, cx)? {
                                    continue;
                                }
                                feed_balance_hash(&mut h1, raw_row, &t_hcx, cx)?;
                            }
                            Ok(())
                        })();
                        if let Err(e) = r1 {
                            h1.free(&cx.mem);
                            return Err(e);
                        }
                        for row in h1.into_values_ordered(&cx.mem) {
                            cx.tick()?;
                            if !selected.is_empty() && !has_nonzero_selected(&row, nd, selected) {
                                continue;
                            }
                            feed_balance_hash(&mut h_out, row, &mv_hcx, cx)?;
                        }
                    } else {
                        for row in self.open(p_tot, cx)? {
                            cx.tick()?;
                            let row = row?;
                            let Some(raw_row) = self.stored(p_tot, tot.stored, &row) else {
                                continue;
                            };
                            if !selected.is_empty() && !has_nonzero_selected(&raw_row, nd, selected)
                            {
                                continue;
                            }
                            if !cond_holds(&spec.cond, &raw_row, cx)? {
                                continue;
                            }
                            feed_balance_hash(&mut h_out, raw_row, &mv_hcx, cx)?;
                        }
                    }

                    let mut h2 = DbengHashTable::new(&cx.mem)?;
                    let r2 = (|| -> Result<(), ExecError> {
                        for row in
                            self.open_movements_by_period(p_mov, st, mv_idx, mv_prefix, cx)?
                        {
                            cx.tick()?;
                            let row = row?;
                            let Some(raw_row) = self.movement(p_mov, &row) else {
                                continue;
                            };
                            if !cond_holds(&spec.cond, &raw_row, cx)? {
                                continue;
                            }
                            feed_balance_hash(&mut h2, raw_row, &mv_hcx, cx)?;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r2 {
                        h2.free(&cx.mem);
                        return Err(e);
                    }
                    for row in h2.into_values_ordered(&cx.mem) {
                        cx.tick()?;
                        if !selected.is_empty() && !has_nonzero_selected(&row, nd, selected) {
                            continue;
                        }
                        feed_balance_hash(&mut h_out, row, &mv_hcx, cx)?;
                    }
                    Ok(())
                })();
                if let Err(e) = run {
                    h_out.free(&cx.mem);
                    return Err(e);
                }
                let out = h_out
                    .into_values_ordered(&cx.mem)
                    .into_iter()
                    .filter(|r| selected.is_empty() || has_nonzero_selected(r, nd, selected))
                    .collect();
                Ok(Some(out))
            }
            _ => Ok(None),
        }
    }
}

struct Stage<'s> {
    spec: &'s StagedSpec,
    info: &'s TableInfo,
    nd: usize,
    nr: usize,
}

impl Stage<'_> {
    fn feed(&self, ht: &mut DbengHashTable<Row>, row: Row, cx: &Cx<'_>) -> Result<bool, ExecError> {
        let mut vals = Vec::with_capacity(self.spec.keys.len());
        for k in &self.spec.keys {
            vals.push(super::eval(k, &row, cx)?);
        }
        let Some(hash) = self.spec.order.hash(self.info, &vals) else {
            return Ok(false);
        };
        let mut keys = Vec::with_capacity(vals.len());
        let mut keys_bytes = 0u64;
        for v in &vals {
            let k = try_key_of(v, cx.coll)?;
            keys_bytes = keys_bytes
                .saturating_add(std::mem::size_of::<Key>() as u64)
                .saturating_add(k.0.len() as u64);
            keys.push(k);
        }
        if let Some(existing) = ht.get_mut(hash, &keys) {
            for r in 0..self.nr {
                for c in 0..raw::PER_RESOURCE {
                    let pos = raw::component(self.nd, r, c);
                    let add = row.get(pos).map_or_else(Number::zero, num);
                    if let Some(slot) = existing.get_mut(pos) {
                        let sum = num(slot).add(&add);
                        *slot = QValue::Number(sum);
                    }
                }
            }
            return Ok(true);
        }
        let extra = keys_bytes.saturating_add(row_model(&row));
        ht.insert_new(hash, keys, row, extra, &cx.mem)?;
        Ok(true)
    }

    fn run(
        &self,
        rows: &mut dyn Iterator<Item = Result<Row, ExecError>>,
        cx: &mut Cx<'_>,
    ) -> Result<Option<Vec<Row>>, ExecError> {
        let mut ht = DbengHashTable::new(&cx.mem)?;
        let r = (|| -> Result<bool, ExecError> {
            for row in rows {
                cx.tick()?;
                if !self.feed(&mut ht, row?, cx)? {
                    return Ok(false);
                }
            }
            Ok(true)
        })();
        match r {
            Ok(true) => Ok(Some(ht.into_values_ordered(&cx.mem))),
            Ok(false) => {
                ht.free(&cx.mem);
                Ok(None)
            }
            Err(e) => {
                ht.free(&cx.mem);
                Err(e)
            }
        }
    }

    fn having(&self, row: &Row, comps: &[usize]) -> bool {
        let checked: Vec<(usize, usize)> = if self.spec.components.is_empty() {
            (0..self.nr)
                .flat_map(|r| comps.iter().map(move |c| (r, *c)))
                .collect()
        } else {
            self.spec
                .components
                .iter()
                .copied()
                .filter(|(_, c)| comps.contains(c))
                .collect()
        };
        checked.iter().any(|&(r, c)| {
            row.get(raw::component(self.nd, r, c))
                .is_some_and(|v| !num(v).is_zero())
        })
    }

    fn read_resources(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self.spec.components.iter().map(|(r, _)| *r).collect();
        out.sort_unstable();
        out.dedup();
        if out.is_empty() {
            out.extend(0..self.nr);
        }
        out
    }
}

const TURNOVER_COMPONENTS: [usize; 4] = [raw::RECEIPT, raw::EXPENSE, raw::TURNOVER, raw::CLOSING];

impl<'a> RegisterRows<'a> {
    fn staged_movements(
        &self,
        st: &AccumulationRowsL,
        part: &Part,
        cond: &[query_ir::PExpr],
        cx: &Cx<'a>,
    ) -> Result<Vec<Row>, ExecError> {
        let bounded = matches!(part, Part::Movements { keep: Keep::Window { start, end, .. }, .. }
            if *start != Bnd::None || *end != Bnd::None)
            || matches!(
                part,
                Part::Movements {
                    keep: Keep::InBalanceFrom(..) | Keep::OutBalanceBefore(..),
                    ..
                }
            );
        let it = match (bounded, by_period(cx.src.map(), st)) {
            (true, Some((idx, prefix))) => {
                self.open_movements_by_period(part, st, idx, prefix, cx)?
            }
            _ => self.open(part, cx)?,
        };
        let mut out = Vec::new();
        for row in it {
            let row = row?;
            if let Some(raw_row) = self.movement(part, &row)
                && cond_holds(cond, &raw_row, cx)?
            {
                out.push(raw_row);
            }
        }
        Ok(out)
    }

    fn build_staged_rows(
        &self,
        st: &AccumulationRowsL,
        s: &RegisterSettings,
        parts: &[Part],
        spec: &StagedSpec,
        cx: &mut Cx<'a>,
    ) -> Result<Option<Vec<Row>>, ExecError> {
        let Some(info) = cx.src.map().try_table(st.movements) else {
            return Ok(None);
        };
        if !spec.order.supported(info) {
            return Ok(None);
        }
        let stage = Stage {
            spec,
            info,
            nd: st.dims.len(),
            nr: st.resources.len(),
        };
        match self.step.kind {
            VtKind::Turnovers => self.staged_turnovers(st, parts, &stage, cx),
            VtKind::BalanceAndTurnovers => {
                self.staged_balance_and_turnovers(st, s, parts, &stage, cx)
            }
            _ => Ok(None),
        }
    }

    fn staged_turnovers(
        &self,
        st: &AccumulationRowsL,
        parts: &[Part],
        stage: &Stage<'_>,
        cx: &mut Cx<'a>,
    ) -> Result<Option<Vec<Row>>, ExecError> {
        let mut branches: Vec<Vec<Row>> = Vec::new();
        let mut months = None;
        for part in parts {
            match part {
                Part::Turnovers { lo, hi } => {
                    months = Some((*lo, *hi));
                    let Some(t) = st.turnovers.as_ref() else {
                        return Ok(None);
                    };
                    let it = match by_dims(cx.src.map(), t) {
                        Some((i, 0)) if lo.is_some() || hi.is_some() => {
                            let l = lo.map(|d| [QValue::Date(d)]);
                            let h = hi.map(|d| [QValue::Date(d)]);
                            cx.src.range_fields(
                                t.table,
                                i,
                                l.as_ref()
                                    .map_or(Bound::Unbounded, |k| Bound::Included(&k[..])),
                                h.as_ref()
                                    .map_or(Bound::Unbounded, |k| Bound::Excluded(&k[..])),
                                false,
                                &stored_fields(t),
                            )?
                        }
                        _ => cx.src.scan_fields(t.table, &stored_fields(t))?,
                    };
                    let read = stage.read_resources();
                    let mut rows = Vec::new();
                    for row in it {
                        let row = row?;
                        let Some(raw_row) = self.stored(part, t, &row) else {
                            continue;
                        };
                        let nonzero = read.iter().any(|&r| {
                            raw_row
                                .get(raw::component(stage.nd, r, raw::TURNOVER))
                                .is_some_and(|v| !num(v).is_zero())
                        });
                        if nonzero && cond_holds(&stage.spec.cond, &raw_row, cx)? {
                            rows.push(raw_row);
                        }
                    }
                    let Some(list) = stage.run(&mut rows.into_iter().map(Ok), cx)? else {
                        return Ok(None);
                    };
                    branches.push(list);
                }
                Part::Movements { .. } => {
                    let rows = self.staged_movements(st, part, &stage.spec.cond, cx)?;
                    let (left, right): (Vec<Row>, Vec<Row>) = match months {
                        Some((lo, _)) => rows.into_iter().partition(|r| {
                            matches!((r.get(raw::PERIOD), lo), (Some(QValue::Date(t)), Some(l)) if t.ticks() < l.ticks())
                        }),
                        None => (rows, Vec::new()),
                    };
                    let edges = if months.is_some() {
                        vec![left, right]
                    } else {
                        vec![left]
                    };
                    for edge in edges {
                        if edge.is_empty() && months.is_some() {
                            continue;
                        }
                        let Some(list) = stage.run(&mut edge.into_iter().map(Ok), cx)? else {
                            return Ok(None);
                        };
                        branches.push(list);
                    }
                }
                Part::Totals { .. } => return Ok(None),
            }
        }
        if branches.len() == 1 && months.is_none_or(|_| parts.len() == 1) {
            return Ok(branches.pop());
        }
        let mut all = Vec::new();
        for b in branches {
            all.extend(
                b.into_iter()
                    .filter(|r| stage.having(r, &TURNOVER_COMPONENTS)),
            );
        }
        stage.run(&mut all.into_iter().map(Ok), cx)
    }

    fn staged_balance_and_turnovers(
        &self,
        st: &AccumulationRowsL,
        s: &RegisterSettings,
        parts: &[Part],
        stage: &Stage<'_>,
        cx: &mut Cx<'a>,
    ) -> Result<Option<Vec<Row>>, ExecError> {
        let Some((window, opening)) = parts.split_last() else {
            return Ok(None);
        };
        if !matches!(window, Part::Movements { balance: false, .. }) {
            return Ok(None);
        }
        let rows = self.staged_movements(st, window, &stage.spec.cond, cx)?;
        let Some(turn) = stage.run(&mut rows.into_iter().map(Ok), cx)? else {
            return Ok(None);
        };
        let comps = &stage.spec.components;
        let need_open = comps.is_empty()
            || comps
                .iter()
                .any(|(_, c)| *c == raw::BALANCE || *c == raw::CLOSING);
        if !need_open {
            return Ok(Some(turn));
        }
        let mut all: Vec<Row> = turn
            .into_iter()
            .filter(|r| stage.having(r, &TURNOVER_COMPONENTS))
            .collect();
        if !opening.is_empty() {
            let mut dim_order = Vec::with_capacity(stage.spec.keys.len());
            for k in &stage.spec.keys {
                let query_ir::PExpr::Col(c) = *k else {
                    return Ok(None);
                };
                let Some(d) = usize::from(c).checked_sub(raw::DIMS) else {
                    return Ok(None);
                };
                dim_order.push(d);
            }
            let mut selected: Vec<usize> = comps
                .iter()
                .filter(|(_, c)| *c == raw::BALANCE || *c == raw::CLOSING)
                .map(|(r, _)| *r)
                .collect();
            selected.sort_unstable();
            selected.dedup();
            if selected.is_empty() {
                selected.extend(0..stage.nr);
            }
            let all_dims = dim_order.len() == stage.nd;
            let bspec = BalanceHashSpec {
                dim_order: Some(dim_order),
                selected_resources: selected.clone(),
                cond: stage.spec.cond.clone(),
            };
            let open_rows = if all_dims && one_point_in_index_order(cx.src, st, s, opening)? {
                let [part @ Part::Totals { .. }] = opening else {
                    return Ok(None);
                };
                let Some(t) = st.totals.as_ref() else {
                    return Ok(None);
                };
                let mut out = Vec::new();
                for row in self.open(part, cx)? {
                    let row = row?;
                    if let Some(raw_row) = self.stored(part, t, &row)
                        && has_nonzero_selected(&raw_row, stage.nd, &selected)
                        && cond_holds(&stage.spec.cond, &raw_row, cx)?
                    {
                        out.push(raw_row);
                    }
                }
                out
            } else {
                match self.build_balance_hash_rows(st, s, opening, &bspec, cx)? {
                    Some(rows) => rows,
                    None => return Ok(None),
                }
            };
            all.extend(open_rows);
        }
        stage.run(&mut all.into_iter().map(Ok), cx)
    }
}

fn by_dims(map: &ibschema::storage::StorageMap, t: &StoredTotals) -> Option<(IndexId, usize)> {
    let info = map.try_table(t.table)?;
    let k = info.indexes.iter().position(|x| {
        x.name == ibschema::names::purpose::BY_DIMS
            && !x.absent
            && x.fields.get(x.prefix) == Some(&t.period)
    })?;
    let prefix = info.indexes.get(k)?.prefix;
    Some((IndexId::Named(u16::try_from(k).ok()?), prefix))
}

fn by_period(
    map: &ibschema::storage::StorageMap,
    st: &AccumulationRowsL,
) -> Option<(IndexId, usize)> {
    let info = map.try_table(st.movements)?;
    let k = info.indexes.iter().position(|x| {
        x.name == "ByPeriod" && !x.absent && x.fields.get(x.prefix) == Some(&st.period)
    })?;
    let prefix = info.indexes.get(k)?.prefix;
    Some((IndexId::Named(u16::try_from(k).ok()?), prefix))
}

fn stored_fields(t: &StoredTotals) -> Vec<FieldId> {
    let mut f = vec![t.period];
    f.extend(t.dims.iter().flatten().copied());
    f.extend(t.resources.iter().copied());
    f
}

fn invalid_period() -> ExecError {
    ExecError::Runtime(query_ir::RuntimeError {
        chain: vec![query_syntax::QueryError::new(
            query_syntax::MsgId::INVALID_PERIOD,
            None,
        )],
    })
}

pub(crate) fn totals_off() -> ExecError {
    ExecError::Runtime(query_ir::RuntimeError {
        chain: vec![query_syntax::QueryError::new(
            query_syntax::MsgId::USE_TOTALS_SWITCH_OFF,
            None,
        )],
    })
}

impl<'a> RegisterRows<'a> {
    fn build_sorted_rows(
        &self,
        parts: &[Part],
        spec: &super::sorted_table::SortedSpec,
        cx: &Cx<'a>,
    ) -> Result<Option<Vec<Row>>, ExecError> {
        use super::sorted_table::plan;
        let [
            part @ Part::Movements {
                keep:
                    Keep::Window {
                        start: Bnd::None,
                        end: Bnd::None,
                        months: None,
                    },
                balance: false,
                neg: false,
            },
        ] = parts
        else {
            return Ok(None);
        };
        let RegisterRowsKindL::Accumulation(st) = &self.step.rows else {
            return Ok(None);
        };
        if self.step.kind != VtKind::Turnovers {
            return Ok(None);
        }
        let Some(read) = plan(spec, cx)? else {
            return Ok(None);
        };
        let mut held = 0u64;
        let read = self.read_sorted(part, st, spec, read, &mut held, cx);
        cx.mem.shrink(held);
        read.map(Some)
    }

    fn read_sorted(
        &self,
        part: &Part,
        st: &AccumulationRowsL,
        spec: &super::sorted_table::SortedSpec,
        read: super::sorted_table::Read,
        held: &mut u64,
        cx: &Cx<'a>,
    ) -> Result<Vec<Row>, ExecError> {
        use super::sorted_table::{Read, passes, sort_runs};
        let mut rows = Vec::new();
        let mut keep = |r: Row, rows: &mut Vec<Row>| -> Result<(), ExecError> {
            let b = super::row_bytes(&r);
            cx.mem.grow(b)?;
            *held = held.saturating_add(b);
            rows.push(r);
            Ok(())
        };
        match read {
            Read::Sorted(lead) => {
                for m in self.open(part, cx)? {
                    if let Some(r) = self.movement(part, &m?) {
                        keep(r, &mut rows)?;
                    }
                }
                sort_runs(rows, spec, &lead, cx)
            }
            Read::ByIndex(index, lead) => {
                let mut fields = vec![st.period, st.recorder, st.line, st.active];
                fields.extend(st.record_kind);
                fields.extend(st.dims.iter().copied());
                fields.extend(st.resources.iter().copied());
                for v in &lead {
                    let key = [v.clone()];
                    for m in cx.src.range_fields(
                        st.movements,
                        index,
                        Bound::Included(&key[..]),
                        Bound::Included(&key[..]),
                        false,
                        &fields,
                    )? {
                        if let Some(r) = self.movement(part, &m?)
                            && passes(spec, &r, cx)?
                        {
                            keep(r, &mut rows)?;
                        }
                    }
                }
                Ok(rows)
            }
        }
    }
}

impl<'a> Op<'a> for RegisterRows<'a> {
    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if matches!(
            &self.step.rows,
            RegisterRowsKindL::AccountingBalanceAndTurnovers(_)
        ) {
            return self.next_balance_and_turnovers(cx);
        }
        if matches!(&self.step.rows, RegisterRowsKindL::AccountingBalance(_)) {
            return self.next_balance(cx);
        }
        if matches!(&self.step.rows, RegisterRowsKindL::AccountingTurnovers(_)) {
            return self.next_turnovers(cx);
        }
        if matches!(&self.step.rows, RegisterRowsKindL::Accounting(_)) {
            return self.next_accounting(cx);
        }
        if self.selected.is_none() {
            let mut bounds = [None, None];
            for (slot, b) in bounds.iter_mut().zip(self.step.bounds()) {
                *slot = match b {
                    Some(e) => Some(super::eval(e, &[], cx)?),
                    None => None,
                };
            }
            let s = crate::register::read_register_settings_with_observation(
                cx.src,
                self.step.register,
                RegisterKind::Accumulation,
                cx.observation.as_ref(),
            )?;
            if !s.use_totals {
                return Err(totals_off());
            }
            let parts = select_parts(&self.step, &bounds, &s)?;
            let selected = Rc::new(SelectedRegister {
                bounds: bounds.clone(),
                settings: s.clone(),
                parts: SelectedParts::Accumulation(parts.clone()),
                _charge: None,
            });
            if let (Some(observation), Some(session)) = (&self.observation, &cx.observation) {
                observation.publish(session, &self.step, selected.clone());
            }
            self.selected = Some(selected);
            let hashed = match &self.step.rows {
                RegisterRowsKindL::Accumulation(st) if st.index_order => {
                    let Some(order) = self
                        .balance_hash
                        .as_ref()
                        .and_then(|b| b.dim_order.as_ref())
                    else {
                        return Err(ExecError::Later {
                            what: "Q5c-BalanceTopUnordered: ПЕРВЫЕ без порядка над Остатки не из одной точки итогов",
                            stage: "Q5d",
                        });
                    };
                    order.len() != st.dims.len()
                        || !one_point_in_index_order(cx.src, st, &s, &parts)?
                }
                RegisterRowsKindL::Accumulation(st) if self.step.kind == VtKind::Balance => {
                    match self
                        .balance_hash
                        .as_ref()
                        .and_then(|b| b.dim_order.as_ref())
                    {
                        Some(order) => {
                            order.len() != st.dims.len()
                                || !one_point_in_index_order(cx.src, st, &s, &parts)?
                        }
                        None => false,
                    }
                }
                _ => false,
            };
            if let RegisterRowsKindL::Accumulation(st) = &self.step.rows
                && hashed
            {
                let spec = self
                    .balance_hash
                    .clone()
                    .unwrap_or_else(|| BalanceHashSpec {
                        dim_order: None,
                        selected_resources: Vec::new(),
                        cond: Vec::new(),
                    });
                let rows = match self.build_balance_hash_rows(st, &s, &parts, &spec, cx)? {
                    Some(rows) => Some(rows),
                    None if st.index_order => {
                        return Err(ExecError::Later {
                            what: "Q5c-BalanceTopUnordered: ПЕРВЫЕ без порядка над Остатки не из одной точки итогов",
                            stage: "Q5d",
                        });
                    }
                    None => None,
                };
                if let Some(rows) = rows {
                    let bytes: u64 = rows
                        .iter()
                        .fold(0u64, |acc, r| acc.saturating_add(row_model(r)));
                    if bytes > 0 {
                        cx.mem.grow(bytes)?;
                    }
                    self.buffered = Some(VecDeque::from(rows));
                    self.buffered_bytes = bytes;
                }
            }
            if self.buffered.is_none()
                && let Some(spec) = self.staged.clone()
                && let RegisterRowsKindL::Accumulation(st) = &self.step.rows
                && let Some(rows) = self.build_staged_rows(st, &s, &parts, &spec, cx)?
            {
                let bytes: u64 = rows
                    .iter()
                    .fold(0u64, |acc, r| acc.saturating_add(row_model(r)));
                if bytes > 0 {
                    cx.mem.grow(bytes)?;
                }
                self.buffered = Some(VecDeque::from(rows));
                self.buffered_bytes = bytes;
            }
            if self.buffered.is_none()
                && let Some(spec) = self.sorted.clone()
                && let Some(rows) = self.build_sorted_rows(&parts, &spec, cx)?
            {
                let bytes: u64 = rows
                    .iter()
                    .fold(0u64, |acc, r| acc.saturating_add(row_model(r)));
                if bytes > 0 {
                    cx.mem.grow(bytes)?;
                }
                self.buffered = Some(VecDeque::from(rows));
                self.buffered_bytes = bytes;
            }
        }
        if let Some(buf) = self.buffered.as_mut() {
            if let Some(row) = buf.pop_front() {
                return Ok(Some(row));
            }
            self.release_buffered(&cx.mem);
            return Ok(None);
        }
        loop {
            if self.cur.is_none() {
                let Some(part) = self
                    .selected
                    .as_ref()
                    .and_then(|s| match &s.parts {
                        SelectedParts::Accumulation(parts) => parts.get(self.cursor),
                        SelectedParts::Accounting(_)
                        | SelectedParts::AccountingTurnoversMain
                        | SelectedParts::AccountingBalance
                        | SelectedParts::AccountingBalanceAndTurnovers => None,
                    })
                    .cloned()
                else {
                    return Ok(None);
                };
                self.cursor += 1;
                let it = self.open(&part, cx)?;
                self.cur = Some((part, it));
            }
            let Some((part, it)) = self.cur.as_mut() else {
                continue;
            };
            cx.tick()?;
            let Some(row) = it.next() else {
                self.cur = None;
                continue;
            };
            let row = row?;
            let part = part.clone();
            let out = match &part {
                Part::Movements { .. } => self.movement(&part, &row),
                Part::Totals { .. } => match &self.step.rows {
                    RegisterRowsKindL::Accumulation(st) => match &st.totals {
                        Some(t) => self.stored(&part, t, &row),
                        None => None,
                    },
                    RegisterRowsKindL::Accounting(_)
                    | RegisterRowsKindL::AccountingTurnovers(_)
                    | RegisterRowsKindL::AccountingBalance(_)
                    | RegisterRowsKindL::AccountingBalanceAndTurnovers(_) => None,
                },
                Part::Turnovers { .. } => match &self.step.rows {
                    RegisterRowsKindL::Accumulation(st) => match &st.turnovers {
                        Some(t) => self.stored(&part, t, &row),
                        None => None,
                    },
                    RegisterRowsKindL::Accounting(_)
                    | RegisterRowsKindL::AccountingTurnovers(_)
                    | RegisterRowsKindL::AccountingBalance(_)
                    | RegisterRowsKindL::AccountingBalanceAndTurnovers(_) => None,
                },
            };
            if let Some(out) = out {
                return Ok(Some(out));
            }
        }
    }

    fn close(&mut self, cx: &mut Cx<'a>) {
        self.release_buffered(&cx.mem);
        if let Some(mut chart) = self.chart.take() {
            chart.close(cx);
        }
        if let Some(cursor) = self.balance.as_mut() {
            cursor.close(cx);
        }
        if let Some(cursor) = self.balance_and_turnovers.as_mut() {
            cursor.close(cx);
        }
        if matches!(
            &self.step.rows,
            RegisterRowsKindL::AccountingBalance(_)
                | RegisterRowsKindL::AccountingBalanceAndTurnovers(_)
        ) {
            self.selected = None;
        }
        if let Some(cursor) = self.turnovers.as_mut() {
            cursor.close();
            self.selected = None;
        }
        if let Some(cursor) = self.accounting.as_mut() {
            cursor.close(cx);
        }
    }
}

impl<'a> RegisterRows<'a> {
    fn next_balance_and_turnovers(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        let RegisterRowsKindL::AccountingBalanceAndTurnovers(step) = &self.step.rows else {
            return Err(fatal("accounting BalanceAndTurnovers: missing payload"));
        };
        if step.chart_input.is_some()
            || (self.selected.is_none() && step.chart_layout.is_some() != self.chart.is_some())
        {
            return Err(fatal(
                "accounting BalanceAndTurnovers: inconsistent chart child",
            ));
        }
        if self.step.kind != VtKind::BalanceAndTurnovers || step.resources.is_empty() {
            return Err(fatal(
                "accounting BalanceAndTurnovers: invalid kind or resource layout",
            ));
        }
        if self.selected.is_none() {
            accounting::check_cancel(cx.env)?;
            let mut bounds = [None, None];
            for (slot, b) in bounds.iter_mut().zip(&step.bounds) {
                *slot = match b {
                    Some(e) => Some(super::eval(e, &[], cx)?),
                    None => None,
                };
            }
            let start = bound_of(bounds[0].as_ref());
            let end = bound_of(bounds[1].as_ref());
            if let (Some(s), Some(e)) = (date_of(start), date_of(end))
                && s.ticks() > e.ticks()
            {
                return Err(invalid_period());
            }
            let (settings, observed_areas) = crate::register::read_accounting_balance_settings(
                cx.src,
                self.step.register,
                &step.areas,
                cx.observation.as_ref(),
            )?;
            accounting::check_cancel(cx.env)?;
            if !settings.use_totals {
                return Err(totals_off());
            }
            let adjusted = accounting::adjustment_field(cx, step.inputs.main).is_some();
            if adjusted && step.periodic && matches!(start, Bnd::Excl(Point::Date(_))) {
                return Err(ExecError::Later {
                    what: "Q6c-AccountingBalanceAndTurnoversAdjustedStart",
                    stage: "Q6c",
                });
            }
            let end_of_months = end_point(end, adjusted).or_else(|| date_of(end));
            let by_totals = step.months_of_totals
                && matches!(
                    (accounting_point(&settings), end_of_months),
                    (Some(calculated), Some(end)) if calculated.ticks() > end.ticks()
                );
            if by_totals && step.turnovers_read.is_none() {
                return Err(ExecError::Later {
                    what: "Q6c-AccountingBalanceAndTurnoversMonthsOfTotals",
                    stage: "Q6c",
                });
            }
            let bound_values = bounds
                .iter()
                .flatten()
                .map(crate::model::value_model)
                .try_fold(0u64, crate::model::size_add)?;
            let base_bytes = u64::try_from(
                std::mem::size_of::<SelectedRegister>()
                    .checked_add(2 * std::mem::size_of::<usize>())
                    .ok_or_else(|| fatal("accounting BalanceAndTurnovers: selection overflow"))?,
            )
            .map_err(|_| fatal("accounting BalanceAndTurnovers: selection overflow"))?;
            let charge = cx
                .mem
                .hold_owned(crate::model::size_add(base_bytes, bound_values)?)?;
            let selected = Rc::new(SelectedRegister {
                bounds,
                settings,
                parts: SelectedParts::AccountingBalanceAndTurnovers,
                _charge: Some(charge),
            });
            if let Some(view) = cx.src.vt_cache() {
                view.count_computed();
            }
            let mut cursor = accounting_balance_and_turnovers::Cursor::new(
                step,
                start,
                end,
                observed_areas,
                cx,
            )?;
            cursor.turnovers_read = step.turnovers_read.filter(|_| by_totals);
            cursor.totals_alone =
                calculated_months(start, end, accounting_point(&selected.settings), adjusted);
            if let (Some(observation), Some(session)) = (&self.observation, &cx.observation) {
                observation.publish(session, &self.step, selected.clone());
            }
            self.selected = Some(selected);
            self.balance_and_turnovers = Some(cursor);
        }
        self.balance_and_turnovers
            .as_mut()
            .ok_or_else(|| fatal("accounting BalanceAndTurnovers: missing cursor"))?
            .next(step, &mut self.chart, cx)
    }

    fn next_balance(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        let RegisterRowsKindL::AccountingBalance(step) = &self.step.rows else {
            return Err(fatal("accounting Balance: missing payload"));
        };
        if step.chart_input.is_some()
            || (self.selected.is_none() && step.chart_layout.is_some() != self.chart.is_some())
        {
            return Err(fatal(
                "accounting Balance: inconsistent secured chart child",
            ));
        }
        if self.step.kind != VtKind::Balance || step.resources.is_empty() {
            return Err(fatal("accounting Balance: invalid kind or resource layout"));
        }
        if self.selected.is_none() {
            accounting::check_cancel(cx.env)?;
            let (settings, observed_areas) = crate::register::read_accounting_balance_settings(
                cx.src,
                self.step.register,
                &step.areas,
                cx.observation.as_ref(),
            )?;
            accounting::check_cancel(cx.env)?;
            if !settings.use_totals {
                return Err(totals_off());
            }
            let bytes = std::mem::size_of::<SelectedRegister>()
                .checked_add(2 * std::mem::size_of::<usize>())
                .ok_or_else(|| fatal("accounting Balance: selection model overflow"))?;
            let charge = cx.mem.hold_owned(
                u64::try_from(bytes)
                    .map_err(|_| fatal("accounting Balance: selection model overflow"))?,
            )?;
            let selected = Rc::new(SelectedRegister {
                bounds: [step.date.map(QValue::Date), None],
                settings,
                parts: SelectedParts::AccountingBalance,
                _charge: Some(charge),
            });
            let mut cursor = accounting_balance::Cursor::new(step, observed_areas, cx)?;
            let whole = step.end.is_none()
                && step.date.is_none_or(|d| {
                    let calculated = accounting_point(&selected.settings);
                    month_start(d) == Some(d) && calculated.is_some_and(|c| d.ticks() <= c.ticks())
                });
            cursor.totals_alone(whole);
            let current = RegisterSettings::defaults().min_period;
            if self.totals {
                let kept = selected.settings.current && selected.settings.min_period == current;
                if !kept || !cursor.read_totals(step, self.step.register, current, cx)? {
                    cx.totals_refused = true;
                    return Ok(None);
                }
            } else if let Some(view) = cx.src.vt_cache() {
                view.count_computed();
            }
            if let (Some(observation), Some(session)) = (&self.observation, &cx.observation) {
                observation.publish(session, &self.step, selected.clone());
            }
            self.selected = Some(selected);
            self.balance = Some(cursor);
        }
        self.balance
            .as_mut()
            .ok_or_else(|| fatal("accounting Balance: missing cursor"))?
            .next(step, &mut self.chart, cx)
    }

    fn next_turnovers(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        let RegisterRowsKindL::AccountingTurnovers(step) = &self.step.rows else {
            return Err(fatal("accounting Turnovers: missing payload"));
        };
        if self.step.kind != VtKind::Turnovers || step.resources.is_empty() {
            return Err(fatal("accounting Turnovers: invalid kind or resources"));
        }
        if self.selected.is_none() {
            accounting::check_cancel(cx.env)?;
            let (settings, initial_areas) = crate::register::read_accounting_turnovers_settings(
                cx.src,
                self.step.register,
                step.areas.as_ref(),
                cx.observation.as_ref(),
            )?;
            accounting::check_cancel(cx.env)?;
            if !settings.use_totals {
                return Err(totals_off());
            }
            let bytes = std::mem::size_of::<SelectedRegister>()
                .checked_add(2 * std::mem::size_of::<usize>())
                .ok_or_else(|| fatal("accounting Turnovers: selection model overflow"))?;
            let charge = cx.mem.hold_owned(
                u64::try_from(bytes)
                    .map_err(|_| fatal("accounting Turnovers: selection model overflow"))?,
            )?;
            let selected = Rc::new(SelectedRegister {
                bounds: step.dates.map(|date| date.map(QValue::Date)),
                settings,
                parts: SelectedParts::AccountingTurnoversMain,
                _charge: Some(charge),
            });
            if let (Some(observation), Some(session)) = (&self.observation, &cx.observation) {
                observation.publish(session, &self.step, selected.clone());
            }
            let calculated = accounting_point(&selected.settings);
            self.selected = Some(selected);
            if step.zero_row {
                let main = cx.src.map().try_table(step.inputs.main);
                let adjusted = main.is_some_and(|t| {
                    t.field_by_std(ibschema::names::StdField::PeriodAdjustment)
                        .is_some()
                });
                return Ok(has_calculated_month(step.dates, calculated, adjusted).then(Row::new));
            }
            self.turnovers = Some(accounting_turnovers::Cursor::new(step, initial_areas, cx)?);
        }
        if step.zero_row {
            return Ok(None);
        }
        self.turnovers
            .as_mut()
            .ok_or_else(|| fatal("accounting Turnovers: missing cursor"))?
            .next(step, cx)
    }

    fn next_accounting(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        let RegisterRowsKindL::Accounting(step) = &self.step.rows else {
            return Err(fatal(
                "accounting DrCrTurnovers: missing accounting payload",
            ));
        };
        let invalid_ext_dims = step.ext_dims.iter().enumerate().any(|(i, ext)| {
            ext.index == 0
                || step
                    .ext_dims
                    .iter()
                    .take(i)
                    .any(|prev| prev.side == ext.side && prev.index == ext.index)
        });
        if self.step.kind != VtKind::DrCrTurnovers
            || step.resources.is_empty()
            || invalid_ext_dims
            || !matches!(
                step.keys.as_slice(),
                [] | [query_ir::lower::DrCrSideL::Dr]
                    | [query_ir::lower::DrCrSideL::Cr]
                    | [
                        query_ir::lower::DrCrSideL::Dr,
                        query_ir::lower::DrCrSideL::Cr
                    ]
            )
        {
            return Err(fatal(
                "accounting DrCrTurnovers: invalid kind or raw layout",
            ));
        }
        if self.selected.is_none() {
            accounting::check_cancel(cx.env)?;
            let settings = crate::register::read_register_settings_with_observation(
                cx.src,
                self.step.register,
                RegisterKind::Accounting,
                cx.observation.as_ref(),
            )?;
            accounting::check_cancel(cx.env)?;
            if !settings.use_totals {
                return Err(totals_off());
            }
            if let [Some(start), Some(end)] = step.date_bounds
                && end != BslDate::EMPTY
                && start.ticks() > end.ticks()
            {
                return Err(invalid_period());
            }
            let mode = accounting::selection(
                &settings,
                step.date_bounds.iter().any(Option::is_some),
                !step.ext_dims.is_empty(),
            )?;
            let bytes = std::mem::size_of::<SelectedRegister>()
                .checked_add(2 * std::mem::size_of::<usize>())
                .ok_or_else(|| fatal("accounting DrCrTurnovers: selection model overflow"))?;
            let charge =
                cx.mem
                    .hold_owned(u64::try_from(bytes).map_err(|_| {
                        fatal("accounting DrCrTurnovers: selection model overflow")
                    })?)?;
            let selected = Rc::new(SelectedRegister {
                bounds: step.date_bounds.map(|date| date.map(QValue::Date)),
                settings,
                parts: SelectedParts::Accounting(mode),
                _charge: Some(charge),
            });
            if let (Some(observation), Some(session)) = (&self.observation, &cx.observation) {
                observation.publish(session, &self.step, selected.clone());
            }
            self.selected = Some(selected);
            self.accounting = Some(accounting::Cursor::new(step, cx)?);
            if step.keys.is_empty()
                && step.ext_dims.is_empty()
                && matches!(mode, DrCrSelection::CtAndMain { .. })
            {
                let sums = query_ir::ir::raw_layout::DIMS;
                let width = query_ir::ir::raw_layout::width(0, step.resources.len());
                let mut row = vec![QValue::Null; width];
                for cell in row.iter_mut().skip(sums) {
                    *cell = QValue::Number(bsl_prim::Number::zero());
                }
                cx.mem.grow_scratch(crate::model::row_cap_model(&row))?;
                return Ok(Some(row));
            }
        }
        let mode = match self.selected.as_ref().map(|s| &s.parts) {
            Some(SelectedParts::Accounting(mode)) => *mode,
            _ => return Err(fatal("accounting DrCrTurnovers: invalid selection owner")),
        };
        let cursor = self
            .accounting
            .as_mut()
            .ok_or_else(|| fatal("accounting DrCrTurnovers: missing cursor"))?;
        cursor.next(step, mode, cx)
    }
}

pub fn tables_read(step: &RegisterRowsL, s: &RegisterSettings) -> Vec<TableId> {
    if let RegisterRowsKindL::AccountingBalanceAndTurnovers(a) = &step.rows {
        return if s.use_totals {
            let mut out = vec![a.inputs.main, a.inputs.chart];
            if let Some(ext) = &a.ext_dims {
                out.push(ext.section);
                if let Some(ed) = &ext.acc_rg_ed {
                    out.push(ed.table);
                }
            }
            out
        } else {
            Vec::new()
        };
    }
    if let RegisterRowsKindL::AccountingBalance(a) = &step.rows {
        return if s.use_totals {
            let mut out = vec![a.inputs.main, a.inputs.chart];
            if let Some(ext) = &a.ext1 {
                out.push(ext.section);
                if let Some(ed) = ext.ed {
                    out.push(ed.table);
                }
            }
            out
        } else {
            Vec::new()
        };
    }
    if let RegisterRowsKindL::AccountingTurnovers(a) = &step.rows {
        return if s.use_totals {
            match &a.ext_dims {
                None => vec![a.inputs.main],
                Some(ext) => match &ext.acc_rg_ed {
                    None => vec![a.inputs.main, ext.section],
                    Some(ed) => vec![a.inputs.main, ext.section, ed.table],
                },
            }
        } else {
            Vec::new()
        };
    }
    let RegisterRowsKindL::Accumulation(a) = &step.rows else {
        let RegisterRowsKindL::Accounting(a) = &step.rows else {
            return Vec::new();
        };
        if !s.use_totals {
            return Vec::new();
        }
        return match accounting::selection(
            s,
            a.date_bounds.iter().any(Option::is_some),
            !a.ext_dims.is_empty(),
        ) {
            Ok(DrCrSelection::Main) => vec![a.inputs.main],
            Ok(DrCrSelection::CtAndMain { .. }) => vec![a.inputs.ct, a.inputs.main],
            Err(_) => Vec::new(),
        };
    };
    let mut bounds = [None, None];
    for (slot, b) in bounds.iter_mut().zip(step.bounds()) {
        if let Some(query_ir::PExpr::Lit(v)) = b {
            *slot = Some(v.clone());
        }
    }
    let mut out = vec![a.movements];
    if let Ok(parts) = select_parts(step, &bounds, s) {
        for p in parts {
            match p {
                Part::Totals { .. } => out.extend(a.totals.as_ref().map(|t| t.table)),
                Part::Turnovers { .. } => out.extend(a.turnovers.as_ref().map(|t| t.table)),
                Part::Movements { .. } => {}
            }
        }
    }
    out.dedup();
    out
}
