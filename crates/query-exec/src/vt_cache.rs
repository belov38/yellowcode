use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use query_ir::lower::RegisterRowsKindL;
use query_ir::{ExecError, PExpr, QStr, QValue};

use crate::model::{row_model, rows_model};
use crate::ops::{BoxOp, Cx, Op};
use crate::plan::Plan;
use crate::source::Row;

const ENTRY_MAX_BYTES: u64 = 8 << 20;
const TOTAL_MAX_BYTES: u64 = 64 << 20;

struct Entry {
    epoch: u64,
    rows: Arc<Vec<Row>>,
    bytes: u64,
    used: u64,
}

#[derive(Default)]
struct Entries {
    map: HashMap<String, Entry>,
    bytes: u64,
    clock: u64,
}

#[derive(Default)]
pub struct VtCache {
    entries: Mutex<Entries>,
}

impl VtCache {
    pub fn new() -> VtCache {
        VtCache::default()
    }

    fn get(&self, key: &str, epoch: u64) -> Option<Arc<Vec<Row>>> {
        let mut e = self.entries.lock().ok()?;
        e.clock += 1;
        let clock = e.clock;
        let entry = e.map.get_mut(key)?;
        if entry.epoch != epoch {
            return None;
        }
        entry.used = clock;
        Some(entry.rows.clone())
    }

    fn put(&self, key: String, epoch: u64, rows: Vec<Row>, bytes: u64) {
        let Ok(mut e) = self.entries.lock() else {
            return;
        };
        e.map.retain(|_, x| x.epoch == epoch);
        e.bytes = e.map.values().map(|x| x.bytes).sum();
        if let Some(old) = e.map.remove(&key) {
            e.bytes = e.bytes.saturating_sub(old.bytes);
        }
        while e.bytes.saturating_add(bytes) > TOTAL_MAX_BYTES {
            let Some(lru) = e
                .map
                .iter()
                .min_by_key(|(_, x)| x.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(old) = e.map.remove(&lru) {
                e.bytes = e.bytes.saturating_sub(old.bytes);
            }
        }
        e.clock += 1;
        let used = e.clock;
        e.bytes = e.bytes.saturating_add(bytes);
        e.map.insert(
            key,
            Entry {
                epoch,
                rows: Arc::new(rows),
                bytes,
                used,
            },
        );
    }

    pub fn len(&self) -> usize {
        self.entries.lock().map_or(0, |e| e.map.len())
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

pub(crate) fn key(p: &Plan) -> Option<String> {
    let Plan::Project { input, exprs } = p else {
        return None;
    };
    let agg: &Plan = match &**input {
        Plan::Filter { input, pred } => {
            if !pure(pred) {
                return None;
            }
            input
        }
        other => other,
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
    let exprs_pure = exprs.iter().chain(keys.iter()).all(pure)
        && aggs.iter().filter_map(|a| a.arg.as_ref()).all(pure);
    let mut balances = false;
    (exprs_pure && rows_pure(input, &mut balances) && balances).then(|| format!("{p:?}"))
}

fn rows_pure(p: &Plan, balances: &mut bool) -> bool {
    match p {
        Plan::Empty | Plan::Scan { .. } => true,
        Plan::IdLookup { ids, .. } => ids.iter().all(pure),
        Plan::IndexRange { lo, hi, .. } => bound_pure(lo) && bound_pure(hi),
        Plan::IndexPoints { prefix, values, .. } => prefix.iter().chain(values).all(pure),
        Plan::Filter { input, pred } => pure(pred) && rows_pure(input, balances),
        Plan::Project { input, exprs } => exprs.iter().all(pure) && rows_pure(input, balances),
        Plan::RegisterRows {
            chart,
            step,
            observation,
        } => {
            let unsecured = match &step.rows {
                RegisterRowsKindL::AccountingBalance(a) => !a.secured && a.chart_input.is_none(),
                RegisterRowsKindL::AccountingBalanceAndTurnovers(a) => {
                    !a.secured && a.chart_input.is_none()
                }
                _ => false,
            };
            *balances |= unsecured;
            unsecured
                && observation.is_none()
                && chart.as_deref().is_none_or(|c| rows_pure(c, balances))
        }
        _ => false,
    }
}

fn bound_pure(b: &std::ops::Bound<Vec<PExpr>>) -> bool {
    match b {
        std::ops::Bound::Unbounded => true,
        std::ops::Bound::Included(v) | std::ops::Bound::Excluded(v) => v.iter().all(pure),
    }
}

fn pure(e: &PExpr) -> bool {
    let mut ok = true;
    crate::plan::walk(e, &mut |x| {
        if matches!(
            x,
            PExpr::Outer { .. }
                | PExpr::InQuery { .. }
                | PExpr::SectionAgg { .. }
                | PExpr::Func { .. }
                | PExpr::StoredSize { .. }
                | PExpr::RecordInInterval { .. }
        ) {
            ok = false;
        }
    });
    ok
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
    key: String,
    state: State<'a>,
}

impl<'a> CachedVt<'a> {
    pub(crate) fn new(key: String, inner: BoxOp<'a>) -> CachedVt<'a> {
        CachedVt {
            key,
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
            && let Some(rows) = cache.get(&self.key, view.epoch)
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
                            r.cache
                                .put(std::mem::take(&mut self.key), r.epoch, r.rows, r.bytes);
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
