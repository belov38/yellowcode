use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use std::ops::Bound;

use query_ir::lower::{
    BalanceAreaExactL, BalanceAreasL, BalanceBuf, BalanceExt1L, BalanceFieldCheckL,
    BalanceTableAreasL, BalanceValueCheckL, RegisterRowsKindL, RegisterRowsL,
};
use query_ir::{AggL, ExecError, PExpr, QBytes, QShared, QStr, QValue, ValueSet};

use ibschema::storage::{FieldId, IndexId, TableId};

use crate::model::{row_model, rows_model};
use crate::ops::{BoxOp, Cx, Op};
use crate::plan::Plan;
use crate::source::Row;

const ENTRY_MAX_BYTES: u64 = 8 << 20;
const TOTAL_MAX_BYTES: u64 = 64 << 20;

const KEY_MIN_BYTES: u64 = 1 << 10;

struct Entry {
    plan: VtPlan,
    epoch: u64,
    rows: Arc<Vec<Row>>,
    bytes: u64,
    used: u64,
}

#[derive(Default)]
struct Entries {
    map: HashMap<String, Vec<Entry>>,
    bytes: u64,
    clock: u64,
}

impl Entries {
    fn keep(&mut self, keep: impl Fn(&Entry) -> bool) {
        self.map.retain(|_, list| {
            list.retain(&keep);
            !list.is_empty()
        });
        self.bytes = self.map.values().flatten().map(|x| x.bytes).sum();
    }
}

#[derive(Default)]
pub struct VtCache {
    entries: Mutex<Entries>,
}

impl VtCache {
    pub fn new() -> VtCache {
        VtCache::default()
    }

    fn get(&self, key: &VtKey, epoch: u64) -> Option<Arc<Vec<Row>>> {
        let mut e = self.entries.lock().ok()?;
        e.clock += 1;
        let clock = e.clock;
        let entry = e
            .map
            .get_mut(&key.print)?
            .iter_mut()
            .find(|x| x.epoch == epoch && x.plan == key.plan)?;
        entry.used = clock;
        Some(entry.rows.clone())
    }

    fn put(&self, key: VtKey, epoch: u64, rows: Vec<Row>, bytes: u64) {
        let bytes = bytes.saturating_add(key.bytes());
        let Ok(mut e) = self.entries.lock() else {
            return;
        };
        e.keep(|x| x.epoch == epoch);
        e.keep(|x| x.plan != key.plan);
        while e.bytes.saturating_add(bytes) > TOTAL_MAX_BYTES {
            let Some(lru) = e.map.values().flatten().map(|x| x.used).min() else {
                break;
            };
            e.keep(|x| x.used != lru);
        }
        e.clock += 1;
        let used = e.clock;
        e.bytes = e.bytes.saturating_add(bytes);
        e.map.entry(key.print).or_default().push(Entry {
            plan: key.plan,
            epoch,
            rows: Arc::new(rows),
            bytes,
            used,
        });
    }

    pub fn len(&self) -> usize {
        self.entries
            .lock()
            .map_or(0, |e| e.map.values().map(Vec::len).sum())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Default, Debug)]
pub struct BalanceCounters {
    pub computed: AtomicU64,
    pub hits: AtomicU64,
}

#[derive(Clone)]
pub struct VtCacheView {
    cache: Option<Arc<VtCache>>,
    epoch: u64,
    counters: Option<Arc<BalanceCounters>>,
}

impl VtCacheView {
    pub fn new(
        cache: Option<Arc<VtCache>>,
        epoch: u64,
        counters: Option<Arc<BalanceCounters>>,
    ) -> VtCacheView {
        VtCacheView {
            cache,
            epoch,
            counters,
        }
    }

    pub(crate) fn count_computed(&self) {
        if let Some(c) = &self.counters {
            c.computed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub(crate) struct VtKey {
    print: String,
    plan: VtPlan,
}

impl VtKey {
    fn bytes(&self) -> u64 {
        let print = u64::try_from(self.print.len()).unwrap_or(u64::MAX);
        print.saturating_mul(2).saturating_add(KEY_MIN_BYTES)
    }

    pub(crate) fn is_kept(&self, cx: &Cx<'_>) -> bool {
        if cx.observation.is_some() {
            return false;
        }
        (cx.src.vt_cache())
            .and_then(|view| view.cache?.get(self, view.epoch))
            .is_some()
    }
}

#[derive(PartialEq)]
enum VtPlan {
    Empty,
    Scan {
        table: TableId,
        fields: Vec<FieldId>,
    },
    IdLookup {
        table: TableId,
        ids: Vec<PExpr>,
        fields: Vec<FieldId>,
    },
    IndexRange {
        table: TableId,
        index: IndexId,
        lo: Bound<Vec<PExpr>>,
        hi: Bound<Vec<PExpr>>,
        desc: bool,
        fields: Vec<FieldId>,
        skip: usize,
    },
    IndexPoints {
        table: TableId,
        index: IndexId,
        prefix: Vec<PExpr>,
        values: Vec<PExpr>,
        fields: Vec<FieldId>,
        skip: usize,
    },
    Filter {
        input: Box<VtPlan>,
        pred: PExpr,
    },
    Project {
        input: Box<VtPlan>,
        exprs: Vec<PExpr>,
    },
    Aggregate {
        input: Box<VtPlan>,
        keys: Vec<PExpr>,
        aggs: Vec<AggL>,
    },
    RegisterRows {
        chart: Option<Box<VtPlan>>,
        step: Box<RegisterRowsL>,
        totals: bool,
    },
}

pub(crate) fn key(p: &Plan) -> Option<VtKey> {
    let Plan::Project { input, exprs } = p else {
        return None;
    };
    let (agg, pred): (&Plan, _) = match &**input {
        Plan::Filter { input, pred } => (input, Some(pred)),
        other => (other, None),
    };
    let Plan::Aggregate {
        input,
        keys,
        sets: None,
        aggs,
    } = agg
    else {
        return None;
    };
    if !reads_balances(input) {
        return None;
    }
    let rows = owned_rows(input)?;
    let mut plan = VtPlan::Aggregate {
        input: Box::new(rows),
        keys: owned_all(keys)?,
        aggs: aggs
            .iter()
            .map(|a| {
                let mut a = a.clone();
                a.arg.as_mut().is_none_or(own).then_some(a)
            })
            .collect::<Option<_>>()?,
    };
    if let Some(pred) = pred {
        plan = VtPlan::Filter {
            input: Box::new(plan),
            pred: owned(pred)?,
        };
    }
    Some(VtKey {
        print: format!("{p:?}"),
        plan: VtPlan::Project {
            input: Box::new(plan),
            exprs: owned_all(exprs)?,
        },
    })
}

pub(crate) fn key_below(p: &Plan) -> Option<VtKey> {
    key(p).or_else(|| match p {
        Plan::Filter { input, .. } | Plan::Project { input, .. } => key_below(input),
        _ => None,
    })
}

fn reads_balances(p: &Plan) -> bool {
    match p {
        Plan::Filter { input, .. } | Plan::Project { input, .. } => reads_balances(input),
        Plan::RegisterRows { chart, step, .. } => {
            matches!(
                step.rows,
                RegisterRowsKindL::AccountingBalance(_)
                    | RegisterRowsKindL::AccountingBalanceAndTurnovers(_)
            ) || chart.as_deref().is_some_and(reads_balances)
        }
        _ => false,
    }
}

fn owned_rows(p: &Plan) -> Option<VtPlan> {
    Some(match p {
        Plan::Empty => VtPlan::Empty,
        Plan::Scan {
            table,
            name: _,
            fields,
        } => VtPlan::Scan {
            table: *table,
            fields: fields.clone(),
        },
        Plan::IdLookup {
            table,
            name: _,
            ids,
            fields,
        } => VtPlan::IdLookup {
            table: *table,
            ids: owned_all(ids)?,
            fields: fields.clone(),
        },
        Plan::IndexRange {
            table,
            name: _,
            index,
            index_name: _,
            lo,
            hi,
            desc,
            fields,
            skip,
        } => VtPlan::IndexRange {
            table: *table,
            index: *index,
            lo: owned_bound(lo)?,
            hi: owned_bound(hi)?,
            desc: *desc,
            fields: fields.clone(),
            skip: *skip,
        },
        Plan::IndexPoints {
            table,
            name: _,
            index,
            index_name: _,
            prefix,
            values,
            fields,
            skip,
        } => VtPlan::IndexPoints {
            table: *table,
            index: *index,
            prefix: owned_all(prefix)?,
            values: owned_all(values)?,
            fields: fields.clone(),
            skip: *skip,
        },
        Plan::Filter { input, pred } => VtPlan::Filter {
            input: Box::new(owned_rows(input)?),
            pred: owned(pred)?,
        },
        Plan::Project { input, exprs } => VtPlan::Project {
            input: Box::new(owned_rows(input)?),
            exprs: owned_all(exprs)?,
        },
        Plan::RegisterRows {
            chart,
            step,
            totals,
            observation: None,
        } => {
            let step = owned_step(step)?;
            VtPlan::RegisterRows {
                chart: match chart {
                    Some(c) => Some(Box::new(owned_rows(c)?)),
                    None => None,
                },
                step: Box::new(step),
                totals: *totals,
            }
        }
        _ => return None,
    })
}

fn owned_step(step: &RegisterRowsL) -> Option<RegisterRowsL> {
    let mut step = step.clone();
    let areas = match &mut step.rows {
        RegisterRowsKindL::AccountingBalance(a) if !a.secured && a.chart_input.is_none() => {
            if let Some(ext) = &a.ext1 {
                a.ext1 = Some(QShared::from(Arc::new(owned_ext(ext))));
            }
            &mut a.areas
        }
        RegisterRowsKindL::AccountingBalanceAndTurnovers(a)
            if !a.secured && a.chart_input.is_none() =>
        {
            if !a.bounds.iter_mut().flatten().all(own) {
                return None;
            }
            &mut a.areas
        }
        _ => return None,
    };
    if let BalanceAreasL::Exact(BalanceTableAreasL {
        main,
        options,
        chart,
        section,
        ext_dims,
    }) = areas
    {
        for BalanceAreaExactL {
            common_attribute: _,
            field: _,
            value,
        } in [main, options, chart, section, ext_dims]
            .into_iter()
            .flatten()
        {
            *value = owned_value(value)?;
        }
    }
    Some(step)
}

fn owned_buf<T: Clone>(v: &BalanceBuf<T>) -> BalanceBuf<T> {
    BalanceBuf::Ordinary(v.as_slice().to_vec())
}

fn owned_ext(ext: &BalanceExt1L) -> BalanceExt1L {
    let BalanceExt1L {
        section,
        owner,
        ordinal,
        turnover_only,
        dim_kind,
        kind_ref_table,
        requested_kinds,
        physical_values,
        ed,
        ext_flag_fields,
        slots,
        value_check,
        shared_checks,
    } = ext;
    BalanceExt1L {
        section: *section,
        owner: *owner,
        ordinal: *ordinal,
        turnover_only: *turnover_only,
        dim_kind: *dim_kind,
        kind_ref_table: *kind_ref_table,
        requested_kinds: requested_kinds.as_ref().map(owned_buf),
        physical_values: owned_buf(physical_values),
        ed: *ed,
        ext_flag_fields: owned_buf(ext_flag_fields),
        slots: owned_buf(slots),
        value_check: owned_check(value_check),
        shared_checks: BalanceBuf::Ordinary(
            shared_checks
                .iter()
                .map(|BalanceFieldCheckL { field, value }| BalanceFieldCheckL {
                    field: *field,
                    value: owned_check(value),
                })
                .collect(),
        ),
    }
}

fn owned_check(check: &BalanceValueCheckL) -> BalanceValueCheckL {
    let BalanceValueCheckL {
        nullable,
        undefined,
        boolean,
        number,
        string,
        date,
        uuid,
        reference_tags,
    } = check;
    BalanceValueCheckL {
        nullable: *nullable,
        undefined: *undefined,
        boolean: *boolean,
        number: *number,
        string: *string,
        date: *date,
        uuid: *uuid,
        reference_tags: owned_buf(reference_tags),
    }
}

fn owned_bound(b: &Bound<Vec<PExpr>>) -> Option<Bound<Vec<PExpr>>> {
    Some(match b {
        Bound::Unbounded => Bound::Unbounded,
        Bound::Included(v) => Bound::Included(owned_all(v)?),
        Bound::Excluded(v) => Bound::Excluded(owned_all(v)?),
    })
}

fn owned_all(v: &[PExpr]) -> Option<Vec<PExpr>> {
    v.iter().map(owned).collect()
}

fn owned(e: &PExpr) -> Option<PExpr> {
    let mut e = e.clone();
    own(&mut e).then_some(e)
}

fn own(e: &mut PExpr) -> bool {
    match e {
        PExpr::Outer { .. }
        | PExpr::InQuery { .. }
        | PExpr::SectionAgg { .. }
        | PExpr::Func { .. }
        | PExpr::StoredSize { .. }
        | PExpr::RecordInInterval { .. } => false,
        PExpr::Col(_) | PExpr::Unit(_) => true,
        PExpr::Lit(v) => match owned_value(v) {
            Some(value) => {
                *v = value;
                true
            }
            None => false,
        },
        PExpr::Set(set) => {
            let values: Option<Vec<QValue>> = set.values.iter().map(owned_value).collect();
            match values {
                Some(values) => {
                    *set = Arc::new(ValueSet { values });
                    true
                }
                None => false,
            }
        }
        PExpr::Neg(x) | PExpr::Not(x) => own(x),
        PExpr::Arith { first, steps, .. } => own(first) && steps.iter_mut().all(|(_, x, _)| own(x)),
        PExpr::And(v) | PExpr::Or(v) => v.iter_mut().all(own),
        PExpr::Compare(_, a, b) | PExpr::CompareKept(_, _, a, b) => own(a) && own(b),
        PExpr::PointInTime { date, reference } => own(date) && own(reference),
        PExpr::InList { l, rhs, .. } => l.iter_mut().all(own) && rhs.iter_mut().all(own),
        PExpr::Between { l, lo, hi, .. } => own(l) && own(lo) && own(hi),
        PExpr::IsNull { l, .. } | PExpr::Refs { l, .. } => own(l),
        PExpr::Like { l, pat, .. } => own(l) && own(pat),
        PExpr::Case {
            operand,
            whens,
            else_,
        } => {
            operand.as_deref_mut().is_none_or(own)
                && whens.iter_mut().all(|(w, t)| own(w) && own(t))
                && else_.as_deref_mut().is_none_or(own)
        }
        PExpr::PredefName { x, names } => {
            for (_, name) in names {
                *name = QStr(name.0.as_ref().into());
            }
            own(x)
        }
        PExpr::Cast { x, .. } | PExpr::TypeOf { x, .. } | PExpr::TypeOrder { x, .. } => own(x),
    }
}

fn owned_value(v: &QValue) -> Option<QValue> {
    match v {
        QValue::Binary(b) => Some(QValue::Binary(QBytes::from(&b[..]))),
        other => detached(other),
    }
}

fn detached(v: &QValue) -> Option<QValue> {
    Some(match v {
        QValue::String(s) => QValue::String(QStr(s.0.as_ref().into())),
        QValue::Nested(_) | QValue::Binary(_) | QValue::Storage(_) => return None,
        other => other.clone(),
    })
}

enum State<'a> {
    Start(BoxOp<'a>),
    Replay {
        rows: Arc<Vec<Row>>,
        pos: usize,
    },
    Pass {
        inner: BoxOp<'a>,
        record: Option<Record>,
    },
    Done,
}

struct Record {
    cache: Arc<VtCache>,
    epoch: u64,
    rows: Vec<Row>,
    bytes: u64,
}

pub(crate) struct CachedVt<'a> {
    key: Option<VtKey>,
    state: State<'a>,
}

impl<'a> CachedVt<'a> {
    pub(crate) fn new(key: VtKey, inner: BoxOp<'a>) -> CachedVt<'a> {
        CachedVt {
            key: Some(key),
            state: State::Start(inner),
        }
    }

    fn start(&mut self, cx: &mut Cx<'a>) -> Result<(), ExecError> {
        let State::Start(inner) = std::mem::replace(&mut self.state, State::Done) else {
            return Ok(());
        };
        let view = if cx.observation.is_none() {
            cx.src.vt_cache()
        } else {
            None
        };
        let view = view.and_then(|v| Some((v.cache.clone()?, v)));
        if let Some((cache, view)) = &view
            && let Some(key) = &self.key
            && let Some(rows) = cache.get(key, view.epoch)
        {
            if let Some(c) = &view.counters {
                c.hits.fetch_add(1, Ordering::Relaxed);
            }
            let mut inner = inner;
            inner.close(cx);
            drop(inner);
            cx.mem.grow(rows_model(&rows))?;
            self.state = State::Replay { rows, pos: 0 };
            return Ok(());
        }
        self.state = State::Pass {
            inner,
            record: view.map(|(cache, view)| Record {
                cache,
                epoch: view.epoch,
                rows: Vec::new(),
                bytes: 0,
            }),
        };
        Ok(())
    }
}

impl<'a> Op<'a> for CachedVt<'a> {
    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if matches!(self.state, State::Start(_)) {
            self.start(cx)?;
        }
        match &mut self.state {
            State::Replay { rows, pos } => {
                cx.tick()?;
                let Some(row) = rows.get(*pos) else {
                    return Ok(None);
                };
                *pos += 1;
                cx.mem.grow_scratch(row_model(row))?;
                Ok(Some(row.clone()))
            }
            State::Pass { inner, record } => {
                let next = inner.next(cx);
                let row = match next {
                    Ok(row) => row,
                    Err(e) => {
                        if let Some(r) = record.take() {
                            cx.mem.shrink(r.bytes);
                        }
                        return Err(e);
                    }
                };
                match row {
                    Some(row) => {
                        if let Some(r) = record {
                            let copy: Option<Row> = row.iter().map(detached).collect();
                            let bytes = copy.as_ref().map(|c| row_model(c));
                            match (copy, bytes) {
                                (Some(copy), Some(bytes))
                                    if r.bytes.saturating_add(bytes) <= ENTRY_MAX_BYTES =>
                                {
                                    cx.mem.grow(bytes)?;
                                    r.bytes += bytes;
                                    r.rows.push(copy);
                                }
                                _ => {
                                    cx.mem.shrink(r.bytes);
                                    *record = None;
                                }
                            }
                        }
                        Ok(Some(row))
                    }
                    None => {
                        if let Some(r) = record.take() {
                            cx.mem.shrink(r.bytes);
                            if !cx.totals_refused
                                && let Some(key) = self.key.take()
                            {
                                r.cache.put(key, r.epoch, r.rows, r.bytes);
                            }
                        }
                        Ok(None)
                    }
                }
            }
            State::Start(_) | State::Done => Ok(None),
        }
    }

    fn close(&mut self, cx: &mut Cx<'a>) {
        match std::mem::replace(&mut self.state, State::Done) {
            State::Start(mut inner) => inner.close(cx),
            State::Pass { mut inner, record } => {
                if let Some(r) = record {
                    cx.mem.shrink(r.bytes);
                }
                inner.close(cx);
            }
            State::Replay { .. } | State::Done => {}
        }
    }
}
