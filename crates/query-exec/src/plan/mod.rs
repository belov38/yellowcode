mod access;
pub(crate) mod balance;
mod joins;
mod late;
mod led;
mod listed;
mod temp;

use std::fmt::Write as _;
use std::ops::Bound;
use std::sync::Arc;

use ibschema::names::StdField;
use ibschema::storage::{FieldId, IndexId, StorageMap, TableId};
use query_ir::{AggL, ExecError, PExpr, StmtL};
use query_syntax::Func;
use query_syntax::ast::{CmpOp, JoinKind};

use crate::ops::{
    BoxOp, DefaultIfEmpty, Distinct, Empty, Filter, HashAggregate, HashJoin, HierarchyClosure,
    HierarchyOrder, IndexJoin, IndexLookup, IndexRange, Limit, NestedLoopJoin, Project, Scan,
    SemiJoin, Sort, TempRange, TempScan, TopN, ValuesScan, union,
};
use crate::source::DataSource;
use crate::temp::{TempTableId, TempTables};

pub use access::{IdLookup, IndexPoints};

#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanOptions {
    pub force: Option<Force>,
}

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Force {
    Scan,
    Index,
    Hash,
    NestedLoop,
    Written,
}

#[derive(Clone, Debug)]
pub enum ClosureSeeds {
    Values(Vec<PExpr>),
    Plan(Box<Plan>),
}

#[derive(Clone, Debug)]
pub struct ClosurePolicy {
    pub table: ibschema::storage::TableId,
    pub allowed: bool,
    pub visible: Vec<Plan>,
}

#[derive(Clone, Debug)]
pub enum Lookup {
    Id(PExpr),
    Prefix {
        index: IndexId,
        index_name: String,
        keys: Vec<PExpr>,
        skip: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubqueryId(u64);

impl SubqueryId {
    fn next() -> SubqueryId {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        SubqueryId(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

#[derive(Clone, Debug)]
pub enum Plan {
    Empty,
    Scan {
        table: TableId,
        name: String,
        fields: Vec<FieldId>,
    },
    DefaultIfEmpty {
        input: Box<Plan>,
        row: Arc<[query_ir::QValue]>,
    },
    IdLookup {
        table: TableId,
        name: String,
        ids: Vec<PExpr>,
        fields: Vec<FieldId>,
    },
    IndexRange {
        table: TableId,
        name: String,
        index: IndexId,
        index_name: String,
        lo: Bound<Vec<PExpr>>,
        hi: Bound<Vec<PExpr>>,
        desc: bool,
        fields: Vec<FieldId>,
        skip: usize,
    },
    IndexPoints {
        table: TableId,
        name: String,
        index: IndexId,
        index_name: String,
        prefix: Vec<PExpr>,
        values: Vec<PExpr>,
        fields: Vec<FieldId>,
        skip: usize,
    },
    Values {
        rows: Arc<query_ir::ValueRows>,
    },
    RegisterRows {
        chart: Option<Box<Plan>>,
        step: Box<query_ir::lower::RegisterRowsL>,
        totals: bool,
        #[doc(hidden)]
        observation: Option<crate::observe::RegisterObservation>,
    },
    Slice {
        input: Box<Plan>,
        totals: Option<Box<Plan>>,
        step: Box<query_ir::lower::SliceL>,
        observation: Option<crate::observe::RegisterObservation>,
    },
    RunningBalance {
        input: Box<Plan>,
        step: Box<query_ir::lower::RunningBalanceL>,
    },
    TempScan {
        table: TempTableId,
        name: String,
    },
    TempIndexRange {
        table: TempTableId,
        name: String,
        index: usize,
        index_name: String,
        lo: Bound<Vec<PExpr>>,
        hi: Bound<Vec<PExpr>>,
    },
    CheckAccess {
        input: Box<Plan>,
        signal: u16,
    },
    Filter {
        input: Box<Plan>,
        pred: PExpr,
    },
    Project {
        input: Box<Plan>,
        exprs: Vec<PExpr>,
    },
    Aggregate {
        input: Box<Plan>,
        keys: Vec<PExpr>,
        sets: Option<Vec<Vec<u16>>>,
        aggs: Vec<AggL>,
    },
    Distinct(Box<Plan>),
    Sort {
        input: Box<Plan>,
        keys: Vec<(PExpr, bool)>,
    },
    TopN {
        input: Box<Plan>,
        keys: Vec<(PExpr, bool)>,
        n: u64,
    },
    Limit {
        input: Box<Plan>,
        n: u64,
    },
    Union {
        parts: Vec<Plan>,
        all: Vec<bool>,
    },
    SemiJoin {
        input: Box<Plan>,
        l: Vec<PExpr>,
        q: Box<Plan>,
        not: bool,
        correlated: bool,
        id: SubqueryId,
    },
    Hierarchy {
        input: Box<Plan>,
        id: u16,
        parent: u16,
        keys: Vec<(PExpr, bool)>,
    },
    FromTotals {
        fast: Box<Plan>,
        plain: Box<Plan>,
    },
    OneGroup {
        row: Box<Plan>,
        input: Box<Plan>,
        values: Vec<PExpr>,
        on: PExpr,
        plain: Box<Plan>,
    },
    Portion {
        fast: Box<Plan>,
        slow: Box<Plan>,
        keys: Vec<(PExpr, bool)>,
        n: u64,
    },
    HierarchyClosure {
        tables: Vec<query_ir::HierTable>,
        seeds: ClosureSeeds,
        policies: Vec<ClosurePolicy>,
        index: bool,
    },
    NestedLoopJoin {
        kind: JoinKind,
        l: Box<Plan>,
        r: Box<Plan>,
        on: PExpr,
        lw: usize,
        rw: usize,
    },
    HashJoin {
        kind: JoinKind,
        l: Box<Plan>,
        r: Box<Plan>,
        lk: Vec<PExpr>,
        rk: Vec<PExpr>,
        on: PExpr,
        lw: usize,
        rw: usize,
    },
    IndexJoin {
        kind: JoinKind,
        l: Box<Plan>,
        table: TableId,
        name: String,
        lookup: Lookup,
        fields: Vec<FieldId>,
        on: PExpr,
    },
    ValuesIndexJoin {
        values: Box<Plan>,
        table: TableId,
        name: String,
        index: IndexId,
        index_name: String,
        keys: Vec<PExpr>,
        skip: usize,
        fields: Vec<FieldId>,
        on: PExpr,
        vw: usize,
    },
    TempIndexJoin {
        kind: JoinKind,
        l: Box<Plan>,
        table: TempTableId,
        name: String,
        index: usize,
        index_name: String,
        keys: Vec<PExpr>,
        width: u16,
        on: PExpr,
    },
}

pub(crate) fn fatal(what: &str) -> ExecError {
    ExecError::Fatal(format!("plan: {what}"))
}

pub fn plan(stmt: &StmtL, src: &dyn DataSource) -> Result<Plan, ExecError> {
    plan_with(stmt, src, PlanOptions::default())
}

#[doc(hidden)]
pub fn plan_with(stmt: &StmtL, src: &dyn DataSource, opts: PlanOptions) -> Result<Plan, ExecError> {
    plan_temps(stmt, src, None, opts)
}

#[doc(hidden)]
pub fn plan_temps(
    stmt: &StmtL,
    src: &dyn DataSource,
    temps: Option<&TempTables>,
    opts: PlanOptions,
) -> Result<Plan, ExecError> {
    plan_rel(&stmt.root, stmt.max_depth, src, temps, opts)
}

#[doc(hidden)]
pub fn plan_rel(
    rel: &query_ir::RelL,
    max_depth: u32,
    src: &dyn DataSource,
    temps: Option<&TempTables>,
    opts: PlanOptions,
) -> Result<Plan, ExecError> {
    let (map, collated) = (src.map(), src.collated_indexes());
    let one_area = listed::single_areas(rel, src)?;
    query_syntax::with_deep_stack(max_depth, move || {
        Planner {
            map,
            temps,
            opts,
            drive_values: false,
            collated,
            one_area,
        }
        .statement(rel)
    })
}

pub(crate) fn plan_rel_driven(
    rel: &query_ir::RelL,
    max_depth: u32,
    src: &dyn DataSource,
    temps: Option<&TempTables>,
    opts: PlanOptions,
) -> Result<Plan, ExecError> {
    let (map, collated) = (src.map(), src.collated_indexes());
    let one_area = listed::single_areas(rel, src)?;
    query_syntax::with_deep_stack(max_depth, move || {
        Planner {
            map,
            temps,
            opts,
            drive_values: true,
            collated,
            one_area,
        }
        .statement(rel)
    })
}

pub fn explain(stmt: &StmtL, src: &dyn DataSource) -> String {
    explain_with(stmt, src, PlanOptions::default())
}

#[doc(hidden)]
pub fn explain_with(stmt: &StmtL, src: &dyn DataSource, opts: PlanOptions) -> String {
    explain_temps(stmt, src, None, opts)
}

pub fn explain_temps(
    stmt: &StmtL,
    src: &dyn DataSource,
    temps: Option<&TempTables>,
    opts: PlanOptions,
) -> String {
    let planned = plan_temps(stmt, src, temps, opts);
    query_syntax::with_deep_stack(stmt.max_depth, move || match planned {
        Ok(p) => {
            let mut s = String::new();
            p.show(0, &mut s);
            s
        }
        Err(e) => format!("error: {e:?}"),
    })
}

pub(crate) struct Planner<'m> {
    pub(crate) map: &'m StorageMap,
    pub(crate) temps: Option<&'m TempTables>,
    pub(crate) opts: PlanOptions,
    pub(crate) drive_values: bool,
    pub(crate) collated: bool,
    pub(crate) one_area: std::collections::HashSet<TableId>,
}

impl Planner<'_> {
    fn statement(&self, r: &query_ir::RelL) -> Result<Plan, ExecError> {
        match self.opts.force {
            Some(Force::Written) => self.rel(r, false, Vec::new()),
            _ => self.rel(&self.led(&late::late(r)), false, Vec::new()),
        }
    }

    fn led<'r>(&self, r: &'r query_ir::RelL) -> std::borrow::Cow<'r, query_ir::RelL> {
        match self.opts.force {
            None | Some(Force::Index) => led::led(r, &|t, f| self.begins_an_index(t, f)),
            _ => std::borrow::Cow::Borrowed(r),
        }
    }

    fn own_reference(
        &self,
        input: &query_ir::RelL,
        exprs: &[PExpr],
        pending: Vec<PExpr>,
    ) -> (Vec<PExpr>, Vec<PExpr>) {
        if self.opts.force == Some(Force::Written) {
            return (Vec::new(), pending);
        }
        if !role_signal(exprs) {
            return (Vec::new(), pending);
        }
        let of_input = |e: &PExpr| {
            let PExpr::Compare(CmpOp::Eq, l, r) = e else {
                return None;
            };
            let (col, value) = match (&**l, &**r) {
                (PExpr::Col(c), v) | (v, PExpr::Col(c)) if access::eq_const(v) => (*c, v),
                _ => return None,
            };
            let PExpr::Col(at) = exprs.get(usize::from(col))? else {
                return None;
            };
            let (table, field) = scanned(input, *at)?;
            let id = self.map.try_table(table)?.field_by_std(StdField::Id)?;
            (field == id).then(|| {
                PExpr::Compare(
                    CmpOp::Eq,
                    Box::new(PExpr::Col(*at)),
                    Box::new(value.clone()),
                )
            })
        };
        let (mut below, mut above) = (Vec::new(), Vec::new());
        for e in pending {
            match of_input(&e) {
                Some(moved) => below.push(moved),
                None => above.push(e),
            }
        }
        (below, above)
    }

    fn rel(&self, r: &query_ir::RelL, rep: bool, pending: Vec<PExpr>) -> Result<Plan, ExecError> {
        use query_ir::RelL as R;
        Ok(match r {
            R::Empty => wrap(Plan::Empty, pending),
            R::Scan { table, fields } => self.access(*table, fields, rep, pending)?,
            R::DefaultIfEmpty { input, row } => wrap(
                Plan::DefaultIfEmpty {
                    input: Box::new(self.rel(input, rep, Vec::new())?),
                    row: row.clone(),
                },
                pending,
            ),
            R::TempScan { name, .. } => self.temp_access(name, pending)?,
            R::Values { rows } => wrap(Plan::Values { rows: rows.clone() }, pending),
            R::Slice {
                input,
                totals,
                step,
            } => wrap(
                Plan::Slice {
                    input: Box::new(self.rel(input, false, Vec::new())?),
                    totals: totals
                        .as_ref()
                        .map(|t| self.rel(t, false, Vec::new()).map(Box::new))
                        .transpose()?,
                    step: step.clone(),
                    observation: None,
                },
                pending,
            ),
            R::RegisterRows(step) => wrap(
                Plan::RegisterRows {
                    chart: step
                        .chart_input()
                        .map(|r| self.rel(r, false, Vec::new()).map(Box::new))
                        .transpose()?,
                    step: Box::new(crate::accounting_inputs::clone_register_step_without_chart(
                        step,
                    )),
                    totals: false,
                    observation: None,
                },
                pending,
            ),
            R::RunningBalance { input, step } => wrap(
                Plan::RunningBalance {
                    input: Box::new(self.rel(input, false, Vec::new())?),
                    step: step.clone(),
                },
                pending,
            ),
            R::CheckAccess { input, signal } => wrap(
                Plan::CheckAccess {
                    input: Box::new(self.rel(input, rep, Vec::new())?),
                    signal: *signal,
                },
                pending,
            ),
            R::Filter { input, pred } => {
                let mut p = pending;
                let mut last = Vec::new();
                if self.opts.force == Some(Force::Written) {
                    conjuncts(pred, &mut p);
                } else {
                    let mut own = Vec::new();
                    conjuncts(pred, &mut own);
                    (p, last) = late::in_order(p, own);
                }
                let plan = match self.one_balance(input, &p)? {
                    Some(plan) => plan,
                    None => self.rel(input, rep, p)?,
                };
                wrap(plan, last)
            }
            R::Join {
                kind,
                l,
                r,
                on,
                eq,
                by_id,
            } => self.join(*kind, l, r, on, eq, *by_id, rep, pending)?,
            R::Project { input, exprs } => {
                let (below, above) = self.own_reference(input, exprs, pending);
                wrap(
                    Plan::Project {
                        input: Box::new(self.rel(input, rep, below)?),
                        exprs: exprs.clone(),
                    },
                    above,
                )
            }
            R::Aggregate {
                input,
                keys,
                sets,
                aggs,
            } => {
                let picks =
                    !keys.is_empty() || aggs.iter().any(|a| matches!(a.f, Func::Min | Func::Max));
                wrap(
                    Plan::Aggregate {
                        input: Box::new(self.rel(input, picks, Vec::new())?),
                        keys: keys.clone(),
                        sets: sets.clone(),
                        aggs: aggs.clone(),
                    },
                    pending,
                )
            }
            R::Distinct(x) => wrap(
                Plan::Distinct(Box::new(self.rel(x, true, Vec::new())?)),
                pending,
            ),
            R::Sort { input, keys } => {
                let p = if let Some(ordered) = self.ordered_access(input, keys, rep)? {
                    ordered
                } else {
                    Plan::Sort {
                        input: Box::new(self.rel(input, rep, Vec::new())?),
                        keys: keys.clone(),
                    }
                };
                wrap(p, pending)
            }
            R::Top { input, n } => {
                let p = if let R::Sort { input: si, keys } = &**input {
                    if let Some(ordered) = self.ordered_access(si, keys, rep)? {
                        Plan::Limit {
                            input: Box::new(ordered),
                            n: *n,
                        }
                    } else if !rep && let Some(listed) = self.listed(si, keys, *n)? {
                        listed
                    } else {
                        Plan::TopN {
                            input: Box::new(self.rel(si, rep, Vec::new())?),
                            keys: keys.clone(),
                            n: *n,
                        }
                    }
                } else {
                    Plan::Limit {
                        input: Box::new(self.rel(input, rep, Vec::new())?),
                        n: *n,
                    }
                };
                wrap(p, pending)
            }
            R::Union { parts, all } => {
                let rep = rep || all.iter().any(|a| !a);
                let mut ps = Vec::with_capacity(parts.len());
                for p in parts {
                    ps.push(self.rel(p, rep, Vec::new())?);
                }
                wrap(
                    Plan::Union {
                        parts: ps,
                        all: all.clone(),
                    },
                    pending,
                )
            }
            R::SemiJoin {
                input,
                l,
                q,
                not,
                correlated,
            } => Plan::SemiJoin {
                input: Box::new(self.rel(input, rep, pending)?),
                l: l.clone(),
                q: Box::new(self.rel(&self.led(q), false, Vec::new())?),
                not: *not,
                correlated: *correlated,
                id: SubqueryId::next(),
            },
            R::HierarchyClosure {
                tables,
                seeds,
                policies,
            } => {
                let seeds = match seeds {
                    query_ir::HierSeeds::Values(v) => ClosureSeeds::Values(v.clone()),
                    query_ir::HierSeeds::Rel(r) => {
                        ClosureSeeds::Plan(Box::new(self.rel(r, false, Vec::new())?))
                    }
                };
                let mut closed = Vec::with_capacity(policies.len());
                for p in policies {
                    let visible = (p.visible.iter())
                        .map(|r| self.rel(r, false, Vec::new()))
                        .collect::<Result<Vec<_>, _>>()?;
                    closed.push(ClosurePolicy {
                        table: p.table,
                        allowed: p.allowed,
                        visible,
                    });
                }
                wrap(
                    Plan::HierarchyClosure {
                        tables: tables.clone(),
                        seeds,
                        policies: closed,
                        index: self.use_index(),
                    },
                    pending,
                )
            }
            R::HierarchyOrder {
                input,
                id,
                parent,
                keys,
            } => wrap(
                Plan::Hierarchy {
                    input: Box::new(self.rel(input, rep, Vec::new())?),
                    id: *id,
                    parent: *parent,
                    keys: keys.clone(),
                },
                pending,
            ),
        })
    }

    fn begins_an_index(&self, t: TableId, f: FieldId) -> bool {
        self.map.try_table(t).is_some_and(|info| {
            (info.indexes.iter()).any(|ix| !ix.absent && ix.fields.get(ix.prefix) == Some(&f))
        })
    }

    pub(crate) fn use_index(&self) -> bool {
        matches!(self.opts.force, None | Some(Force::Index | Force::Written))
    }

    pub(crate) fn table_name(&self, t: TableId) -> String {
        match self.map.try_table(t) {
            Some(i) if !i.query_name.trim().is_empty() => i.query_name.clone(),
            Some(i) => i.logical.clone(),
            None => format!("table#{}", t.0),
        }
    }
}

fn role_signal(exprs: &[PExpr]) -> bool {
    let is = |e: &PExpr, v: bool| matches!(e, PExpr::Lit(query_ir::QValue::Bool(b)) if *b == v);
    let Some((
        PExpr::Case {
            operand: None,
            whens,
            else_: Some(no),
        },
        row,
    )) = exprs.split_last()
    else {
        return false;
    };
    matches!(whens.as_slice(), [(_, yes)] if is(yes, true))
        && is(no, false)
        && (row.iter().zip(0u16..)).all(|(e, at)| matches!(e, PExpr::Col(c) if *c == at))
}

fn scanned(r: &query_ir::RelL, col: u16) -> Option<(TableId, FieldId)> {
    use query_ir::RelL as R;
    match r {
        R::Scan { table, fields } => Some((*table, *fields.get(usize::from(col))?)),
        R::Filter { input, .. } => scanned(input, col),
        R::Project { input, exprs } => match exprs.get(usize::from(col))? {
            PExpr::Col(c) => scanned(input, *c),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn wrap(p: Plan, mut pending: Vec<PExpr>) -> Plan {
    match pending.len() {
        0 => p,
        1 => Plan::Filter {
            input: Box::new(p),
            pred: pending.remove(0),
        },
        _ => Plan::Filter {
            input: Box::new(p),
            pred: PExpr::And(pending),
        },
    }
}

pub(crate) fn conjuncts(e: &PExpr, out: &mut Vec<PExpr>) {
    match e {
        PExpr::And(v) => v.iter().for_each(|x| conjuncts(x, out)),
        other => out.push(other.clone()),
    }
}

pub(crate) fn walk(e: &PExpr, f: &mut dyn FnMut(&PExpr)) {
    f(e);
    let mut go = |x: &PExpr| walk(x, f);
    match e {
        PExpr::Col(_) | PExpr::Outer { .. } | PExpr::Lit(_) | PExpr::Set(_) | PExpr::Unit(_) => {}
        PExpr::Neg(x) | PExpr::Not(x) => go(x),
        PExpr::Arith { first, steps, .. } => {
            go(first);
            steps.iter().for_each(|(_, x, _)| go(x));
        }
        PExpr::And(v) | PExpr::Or(v) => v.iter().for_each(go),
        PExpr::RecordInInterval {
            period: a,
            recorder: b,
            ..
        }
        | PExpr::Compare(_, a, b)
        | PExpr::CompareKept(_, _, a, b) => {
            go(a);
            go(b);
        }
        PExpr::InList { l, rhs, .. } => {
            l.iter().for_each(&mut go);
            rhs.iter().for_each(go);
        }
        PExpr::InQuery { l, .. } => l.iter().for_each(go),
        PExpr::SectionAgg { owner, .. } => go(owner),
        PExpr::Between { l, lo, hi, .. } => {
            go(l);
            go(lo);
            go(hi);
        }
        PExpr::IsNull { l, .. } | PExpr::Refs { l, .. } => go(l),
        PExpr::Like { l, pat, .. } => {
            go(l);
            go(pat);
        }
        PExpr::PointInTime { date, reference } => {
            go(date);
            go(reference);
        }
        PExpr::Case {
            operand,
            whens,
            else_,
        } => {
            if let Some(o) = operand {
                go(o);
            }
            for (w, t) in whens {
                go(w);
                go(t);
            }
            if let Some(x) = else_ {
                go(x);
            }
        }
        PExpr::Cast { x, .. }
        | PExpr::TypeOf { x, .. }
        | PExpr::TypeOrder { x, .. }
        | PExpr::PredefName { x, .. }
        | PExpr::StoredSize { x, .. } => go(x),
        PExpr::Func { args, .. } => args.iter().for_each(go),
    }
}

pub(crate) fn cols_end(e: &PExpr) -> usize {
    let mut end = 0usize;
    walk(e, &mut |x| match x {
        PExpr::Col(c) => end = end.max(usize::from(*c) + 1),
        PExpr::InQuery {
            correlated: true, ..
        } => end = usize::MAX,
        _ => {}
    });
    end
}

pub(crate) fn width(r: &query_ir::RelL) -> usize {
    use query_ir::RelL as R;
    match r {
        R::Empty => 0,
        R::Scan { fields, .. } => fields.len(),
        R::TempScan { width, .. } => usize::from(*width),
        R::Values { rows } => rows.width,
        R::Join { l, r, .. } => width(l) + width(r),
        R::CheckAccess { input, .. }
        | R::DefaultIfEmpty { input, .. }
        | R::Filter { input, .. }
        | R::Sort { input, .. }
        | R::Top { input, .. }
        | R::SemiJoin { input, .. }
        | R::HierarchyOrder { input, .. } => width(input),
        R::Distinct(x) => width(x),
        R::Project { exprs, .. } => exprs.len(),
        R::Aggregate { keys, aggs, .. } => keys.len() + aggs.len(),
        R::Union { parts, .. } => parts.first().map_or(0, width),
        R::HierarchyClosure { .. } => 1,
        R::RunningBalance { step, .. } => step.width(),
        R::RegisterRows(s) => s.raw_width(),
        R::Slice { step, .. } => step.width,
    }
}

fn skip_text(skip: usize) -> String {
    if skip == 0 {
        String::new()
    } else {
        format!(" skip {skip}")
    }
}

fn extract_balance_hash_spec(input: &Plan) -> Option<crate::ops::dbeng_hash::BalanceHashSpec> {
    use crate::ops::dbeng_hash::BalanceHashSpec;
    use query_ir::ir::raw_layout as raw;
    use query_ir::lower::RegisterRowsKindL;

    enum Step<'a> {
        Filter(&'a PExpr),
        Project,
    }

    let mut steps = Vec::new();
    let mut cond = Vec::new();
    let mut cur = input;
    let (agg_keys, st) = loop {
        match cur {
            Plan::Filter { input, pred } => {
                steps.push(Step::Filter(pred));
                cur = input;
            }
            Plan::Project { input, .. } => {
                steps.push(Step::Project);
                cur = input;
            }
            Plan::Aggregate {
                input,
                keys,
                sets: None,
                ..
            } => {
                let mut inner = &**input;
                while let Plan::Filter { input, pred } = inner {
                    cond.push(pred.clone());
                    inner = input;
                }
                cond.reverse();
                let Plan::RegisterRows { step, .. } = inner else {
                    return None;
                };
                let RegisterRowsKindL::Accumulation(st) = &step.rows else {
                    return None;
                };
                if !st.index_order {
                    return None;
                }
                break (keys.as_slice(), st);
            }
            _ => return None,
        }
    };

    let mut key_dims = Vec::with_capacity(agg_keys.len());
    for k in agg_keys {
        let PExpr::Col(c) = *k else {
            return None;
        };
        let d = usize::from(c).checked_sub(raw::DIMS)?;
        if d >= st.dims.len() {
            return None;
        }
        key_dims.push(d);
    }

    steps.reverse();
    let nk = key_dims.len();
    let nr = st.resources.len();

    let mut selected_resources = Vec::new();
    if let Some(Step::Filter(pred)) = steps.first() {
        walk(pred, &mut |e| {
            if let PExpr::Col(c) = *e
                && let Some(off) = usize::from(c).checked_sub(nk)
            {
                let r = off / raw::PER_RESOURCE;
                if r < nr && !selected_resources.contains(&r) {
                    selected_resources.push(r);
                }
            }
        });
    }
    if selected_resources.is_empty() {
        selected_resources.extend(0..nr);
    }

    let dim_order = Some(key_dims);
    Some(BalanceHashSpec {
        dim_order,
        selected_resources,
        cond,
    })
}

fn balance_group_spec(
    input: &Plan,
    keys: &[PExpr],
    having: Option<&PExpr>,
) -> Option<crate::ops::dbeng_hash::BalanceHashSpec> {
    use crate::ops::dbeng_hash::BalanceHashSpec;
    use query_ir::ir::raw_layout as raw;
    use query_ir::lower::RegisterRowsKindL;
    use query_ir::schema::VtKind;

    let mut cond = Vec::new();
    let mut cur = input;
    let step = loop {
        match cur {
            Plan::Filter { input, pred } => {
                let mut by_period = false;
                walk(pred, &mut |e| {
                    if let PExpr::Col(c) = *e
                        && usize::from(c) < raw::DIMS
                    {
                        by_period = true;
                    }
                });
                if by_period {
                    return None;
                }
                cond.push(pred.clone());
                cur = input;
            }
            Plan::RegisterRows { step, .. } => break step,
            _ => return None,
        }
    };
    cond.reverse();
    if step.kind != VtKind::Balance {
        return None;
    }
    let RegisterRowsKindL::Accumulation(st) = &step.rows else {
        return None;
    };
    if !st.balance_register || st.index_order {
        return None;
    }
    let mut dim_order = Vec::with_capacity(keys.len());
    for k in keys {
        let PExpr::Col(c) = *k else {
            return None;
        };
        let d = usize::from(c).checked_sub(raw::DIMS)?;
        if d >= st.dims.len() || dim_order.contains(&d) {
            return None;
        }
        dim_order.push(d);
    }
    let nk = keys.len();
    let nr = st.resources.len();
    let mut selected_resources = Vec::new();
    if let Some(pred) = having {
        walk(pred, &mut |e| {
            if let PExpr::Col(c) = *e
                && let Some(off) = usize::from(c).checked_sub(nk)
            {
                let r = off / raw::PER_RESOURCE;
                if r < nr && !selected_resources.contains(&r) {
                    selected_resources.push(r);
                }
            }
        });
    }
    if selected_resources.is_empty() {
        selected_resources.extend(0..nr);
    }
    Some(BalanceHashSpec {
        dim_order: Some(dim_order),
        selected_resources,
        cond,
    })
}

fn vt_group_spec(
    input: &Plan,
    keys: &[PExpr],
    having: Option<&PExpr>,
) -> Option<crate::ops::dbeng_hash::RegOrder> {
    use crate::ops::dbeng_hash::RegOrder;
    balance_group_spec(input, keys, having)
        .map(RegOrder::Balance)
        .or_else(|| staged_group_spec(input, keys, having).map(RegOrder::Staged))
}

fn staged_group_spec(
    input: &Plan,
    keys: &[PExpr],
    having: Option<&PExpr>,
) -> Option<crate::ops::dbeng_hash::StagedSpec> {
    use crate::ops::dbeng_hash::StagedSpec;
    use query_ir::ir::raw_layout as raw;
    use query_ir::lower::RegisterRowsKindL;
    use query_ir::schema::VtKind;

    let mut cond = Vec::new();
    let mut cur = input;
    let step = loop {
        match cur {
            Plan::Filter { input, pred } => {
                cond.push(pred.clone());
                cur = input;
            }
            Plan::RegisterRows { step, .. } => break step,
            _ => return None,
        }
    };
    cond.reverse();
    let RegisterRowsKindL::Accumulation(st) = &step.rows else {
        return None;
    };
    match step.kind {
        VtKind::Turnovers if !st.balance_register => {}
        VtKind::BalanceAndTurnovers if !st.periodic => {}
        _ => return None,
    }
    let order = vt_key_hashes(st, keys)?;
    let nk = keys.len();
    let nr = st.resources.len();
    let mut components = Vec::new();
    if let Some(pred) = having {
        walk(pred, &mut |e| {
            if let PExpr::Col(c) = *e
                && let Some(off) = usize::from(c).checked_sub(nk)
            {
                let rc = (off / raw::PER_RESOURCE, off % raw::PER_RESOURCE);
                if rc.0 < nr && !components.contains(&rc) {
                    components.push(rc);
                }
            }
        });
    }
    Some(StagedSpec {
        keys: keys.to_vec(),
        order,
        components,
        cond,
    })
}

fn movements_under(input: &Plan) -> Option<&query_ir::lower::RegisterRowsL> {
    let mut cur = input;
    loop {
        match cur {
            Plan::Filter { input, .. } | Plan::CheckAccess { input, .. } => cur = input,
            Plan::NestedLoopJoin { kind, l, .. }
            | Plan::HashJoin { kind, l, .. }
            | Plan::IndexJoin { kind, l, .. }
            | Plan::TempIndexJoin { kind, l, .. }
                if matches!(kind, JoinKind::Inner | JoinKind::Left) =>
            {
                cur = l;
            }
            Plan::RegisterRows { step, .. } => return Some(step),
            _ => return None,
        }
    }
}

fn turnover_group_order(
    input: &Plan,
    keys: &[PExpr],
) -> Option<crate::ops::dbeng_hash::GroupOrderSpec> {
    use query_ir::lower::RegisterRowsKindL;
    use query_ir::schema::VtKind;

    let step = movements_under(input)?;
    if step.kind != VtKind::Turnovers {
        return None;
    }
    let RegisterRowsKindL::Accumulation(st) = &step.rows else {
        return None;
    };
    if !st.balance_register {
        return None;
    }
    vt_key_hashes(st, keys)
}

fn sorted_table_spec(p: &Plan) -> Option<crate::ops::sorted_table::SortedSpec> {
    use crate::ops::sorted_table::{FieldPred, SortedSpec};
    use query_ir::ir::raw_layout as raw;
    use query_ir::lower::RegisterRowsKindL;
    use query_ir::schema::VtKind;

    fn conjuncts<'p>(e: &'p PExpr, out: &mut Vec<&'p PExpr>) {
        match e {
            PExpr::And(items) => items.iter().for_each(|x| conjuncts(x, out)),
            other => out.push(other),
        }
    }
    fn lit(e: &PExpr) -> Option<query_ir::QValue> {
        match e {
            PExpr::Lit(v) if !matches!(v, query_ir::QValue::Null) => Some(v.clone()),
            _ => None,
        }
    }
    fn tested(c: &PExpr) -> Option<(u16, FieldPred)> {
        match c {
            PExpr::Compare(op, a, b) => {
                let (col, v, op) = match (&**a, &**b) {
                    (PExpr::Col(x), v) => (*x, lit(v)?, *op),
                    (v, PExpr::Col(x)) => (
                        *x,
                        lit(v)?,
                        match op {
                            CmpOp::Lt => CmpOp::Gt,
                            CmpOp::Le => CmpOp::Ge,
                            CmpOp::Gt => CmpOp::Lt,
                            CmpOp::Ge => CmpOp::Le,
                            other => *other,
                        },
                    ),
                    _ => return None,
                };
                match op {
                    CmpOp::Eq => Some((col, FieldPred::In(vec![v]))),
                    CmpOp::Lt | CmpOp::Le | CmpOp::Gt | CmpOp::Ge => {
                        Some((col, FieldPred::Cmp(op, v)))
                    }
                    CmpOp::Ne => None,
                }
            }
            PExpr::InList { l, not: false, rhs } => match l.as_slice() {
                [PExpr::Col(x)] => {
                    let mut v = Vec::new();
                    for item in rhs {
                        match item {
                            PExpr::Set(s) => match s.values.as_slice() {
                                [one] if !matches!(one, query_ir::QValue::Null) => {
                                    v.push(one.clone())
                                }
                                _ => return None,
                            },
                            other => v.push(lit(other)?),
                        }
                    }
                    (!v.is_empty()).then_some((*x, FieldPred::In(v)))
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn bounds(c: &PExpr) -> bool {
        matches!(
            c,
            PExpr::Compare(
                CmpOp::Eq | CmpOp::Lt | CmpOp::Le | CmpOp::Gt | CmpOp::Ge,
                ..
            ) | PExpr::InList { not: false, .. }
                | PExpr::Between { not: false, .. }
                | PExpr::Like { not: false, .. }
                | PExpr::IsNull { not: false, .. }
        )
    }

    let mut preds = Vec::new();
    let (mut levels, mut level) = (Vec::new(), 0usize);
    let mut cur = p;
    let mut join: Option<(TableId, &[FieldId], &PExpr)> = None;
    loop {
        match cur {
            Plan::Filter { input, pred } => {
                level += 1;
                conjuncts(pred, &mut preds);
                levels.resize(preds.len(), level);
                cur = input;
            }
            Plan::IndexJoin {
                kind: JoinKind::Inner | JoinKind::Left,
                l,
                table,
                lookup: Lookup::Id(key),
                fields,
                ..
            } if join.is_none() => {
                join = Some((*table, fields.as_slice(), key));
                cur = l;
                break;
            }
            _ => break,
        }
    }
    let mut own_preds = Vec::new();
    while let Plan::Filter { input, pred } = cur {
        level += 1;
        if join.is_some() {
            let mut lower = Vec::new();
            conjuncts(pred, &mut lower);
            lower.append(&mut own_preds);
            own_preds = lower;
        } else {
            conjuncts(pred, &mut preds);
            levels.resize(preds.len(), level);
        }
        cur = input;
    }
    let (table, columns, scan_fields): (TableId, Vec<Option<FieldId>>, Vec<FieldId>) = match cur {
        Plan::Scan { table, fields, .. } if join.is_some() => (
            *table,
            fields.iter().copied().map(Some).collect(),
            fields.clone(),
        ),
        Plan::RegisterRows { step, .. } => {
            let RegisterRowsKindL::Accumulation(st) = &step.rows else {
                return None;
            };
            if step.kind != VtKind::Turnovers || !st.balance_register {
                return None;
            }
            let mut cols = vec![None; step.raw_width()];
            for (slot, f) in [
                (raw::PERIOD, st.period),
                (raw::RECORDER, st.recorder),
                (raw::LINE, st.line),
            ] {
                if let Some(c) = cols.get_mut(slot) {
                    *c = Some(f);
                }
            }
            for (i, f) in st.dims.iter().enumerate() {
                if let Some(c) = cols.get_mut(raw::DIMS + i) {
                    *c = Some(*f);
                }
            }
            (st.movements, cols, Vec::new())
        }
        _ => return None,
    };
    let lw = columns.len();
    let mut tests: Vec<(usize, FieldPred)> = Vec::new();
    let mut cond = Vec::new();
    let mut cond_fields = Vec::new();
    for (c, level) in preds.into_iter().zip(levels) {
        let mut read = Vec::new();
        let own = late::moved(c, &mut |i| {
            read.push(*columns.get(usize::from(i))?);
            Some(i)
        })
        .is_some();
        let candidate = tested(c).filter(|(col, pred)| match join {
            Some(_) => usize::from(*col) >= lw,
            None => {
                usize::from(*col) >= raw::DIMS
                    && matches!(pred, FieldPred::In(v) if v.iter().all(|x| matches!(x, query_ir::QValue::Ref { .. })))
            }
        });
        if let Some((col, pred)) = candidate {
            tests.push((usize::from(col), pred));
            continue;
        }
        if own {
            if read.iter().any(Option::is_none) {
                return None;
            }
            if bounds(c) {
                cond_fields.extend(read.into_iter().flatten());
            }
            cond.push((level, c.clone()));
        }
    }
    cond.sort_by_key(|(level, _)| std::cmp::Reverse(*level));
    let upper = cond.into_iter().map(|(_, c)| c);
    let mut cond = Vec::new();
    for c in own_preds {
        let mut read = Vec::new();
        late::moved(c, &mut |i| {
            read.push(*columns.get(usize::from(i))?);
            Some(i)
        })?;
        if read.iter().any(Option::is_none) {
            return None;
        }
        if bounds(c) {
            cond_fields.extend(read.into_iter().flatten());
        }
        cond.push(c.clone());
    }
    cond.extend(upper);
    let mut tests = tests.into_iter();
    let (col, pred) = tests.next()?;
    let (key_col, catalog) = match join {
        Some((t, cfields, key)) => {
            if tests.next().is_some() {
                return None;
            }
            let PExpr::Col(k) = *key else {
                return None;
            };
            let f = *cfields.get(col.checked_sub(lw)?)?;
            (usize::from(k), Some((t, f)))
        }
        None => (col, None),
    };
    let key_field = (*columns.get(key_col)?)?;
    let alt = tests
        .map(|(c, pred)| Some((c, (*columns.get(c)?)?, pred)))
        .collect::<Option<Vec<_>>>()?;
    Some(SortedSpec {
        table,
        key_field,
        key_col,
        catalog,
        pred,
        alt,
        cond,
        cond_fields,
        scan_fields,
    })
}

fn vt_key_hashes(
    st: &query_ir::lower::AccumulationRowsL,
    keys: &[PExpr],
) -> Option<crate::ops::dbeng_hash::GroupOrderSpec> {
    use crate::ops::dbeng_hash::{GroupOrderSpec, KeyHash};
    use query_ir::ir::raw_layout as raw;
    let mut out = Vec::with_capacity(keys.len());
    for (pos, k) in keys.iter().enumerate() {
        let hash = match *k {
            PExpr::Col(c) => match usize::from(c) {
                raw::PERIOD => KeyHash::Field(st.period),
                raw::RECORDER => KeyHash::Field(st.recorder),
                raw::LINE => KeyHash::Field(st.line),
                c => KeyHash::Field(*st.dims.get(c.checked_sub(raw::DIMS)?)?),
            },
            PExpr::Func {
                f: Func::BeginOfPeriod,
                ..
            } => KeyHash::Date,
            PExpr::Case {
                operand: None,
                ref else_,
                ..
            } if matches!(
                else_.as_deref(),
                Some(PExpr::Func {
                    f: Func::BeginOfPeriod,
                    ..
                })
            ) =>
            {
                KeyHash::Date
            }
            _ => return None,
        };
        out.push((pos, hash));
    }
    Some(GroupOrderSpec {
        table: st.movements,
        keys: out,
        filtered: Vec::new(),
    })
}

fn select_order(exprs: &[PExpr], nk: usize) -> Vec<usize> {
    let mut out = Vec::with_capacity(nk);
    for e in exprs {
        walk(e, &mut |x| {
            if let PExpr::Col(c) = *x
                && usize::from(c) < nk
                && !out.contains(&usize::from(c))
            {
                out.push(usize::from(c));
            }
        });
    }
    for k in 0..nk {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

fn key_origin(p: &Plan, c: usize) -> Option<(Option<TableId>, crate::ops::dbeng_hash::KeyHash)> {
    use crate::ops::dbeng_hash::KeyHash;
    match p {
        Plan::Project { input, exprs } => expr_origin(input, exprs.get(c)?),
        Plan::Filter { input, .. } | Plan::CheckAccess { input, .. } => key_origin(input, c),
        Plan::Scan { table, fields, .. }
        | Plan::IndexRange { table, fields, .. }
        | Plan::IndexPoints { table, fields, .. } => {
            Some((Some(*table), KeyHash::Field(*fields.get(c)?)))
        }
        Plan::IndexJoin { .. } => {
            let (fields, _) = joined_scan(p)?;
            if c >= fields.len() {
                return None;
            }
            let Plan::IndexJoin { l, .. } = p else {
                return None;
            };
            key_origin(l, c)
        }
        Plan::Aggregate {
            input,
            keys,
            sets: None,
            ..
        } => {
            let k = keys.get(c)?;
            if let Some(step) = movements_under(input)
                && let query_ir::lower::RegisterRowsKindL::Accumulation(st) = &step.rows
            {
                let spec = vt_key_hashes(st, std::slice::from_ref(k))?;
                let (_, h) = spec.keys.into_iter().next()?;
                return Some((Some(st.movements), h));
            }
            expr_origin(input, k)
        }
        _ => None,
    }
}

fn expr_origin(
    input: &Plan,
    e: &PExpr,
) -> Option<(Option<TableId>, crate::ops::dbeng_hash::KeyHash)> {
    use crate::ops::dbeng_hash::KeyHash;
    match e {
        PExpr::Col(c) => key_origin(input, usize::from(*c)),
        PExpr::Func {
            f: Func::BeginOfPeriod,
            ..
        } => Some((None, KeyHash::Date)),
        _ => key_origin(input, usize::from(stored_enum_column(e)?)),
    }
}

fn stored_enum_column(e: &PExpr) -> Option<u16> {
    let PExpr::Case {
        operand: Some(stored),
        whens,
        else_: None,
    } = e
    else {
        return None;
    };
    let PExpr::Col(c) = **stored else {
        return None;
    };
    whens
        .iter()
        .all(|(n, v)| {
            matches!((n, v), (PExpr::Lit(query_ir::QValue::Number(n)), PExpr::Lit(query_ir::QValue::SysEnum(t, i)))
                if n.to_i64() == Some(i64::from(query_ir::value::sys_enum_number(*t, *i))))
        })
        .then_some(c)
}

fn dbeng_ordered(p: &Plan, filtered: &mut Vec<FieldId>) -> Option<TableIdOrVt> {
    match p {
        Plan::Project { input, .. } | Plan::CheckAccess { input, .. } => {
            dbeng_ordered(input, filtered)
        }
        Plan::Filter { .. } if matches!(sorted_table_spec(p), Some(s) if s.catalog.is_some()) => {
            Some(TableIdOrVt::Table)
        }
        Plan::Filter { input, pred } => {
            let scan = match &**input {
                Plan::Scan { fields, .. } => Some(fields.as_slice()),
                other => joined_scan(other).map(|(f, _)| f),
            };
            if let Some(fields) = scan {
                let mut parts = Vec::new();
                conjuncts(pred, &mut parts);
                for part in parts.iter().filter(|c| access::may_lead(c)) {
                    walk(part, &mut |x| {
                        if let PExpr::Col(c) = *x
                            && let Some(f) = fields.get(usize::from(c))
                            && !filtered.contains(f)
                        {
                            filtered.push(*f);
                        }
                    });
                }
            }
            dbeng_ordered(input, filtered)
        }
        Plan::Scan { .. } => Some(TableIdOrVt::Table),
        Plan::IndexRange {
            skip: 0,
            desc: false,
            ..
        }
        | Plan::IndexPoints { skip: 0, .. } => Some(TableIdOrVt::Table),
        Plan::IndexJoin { l, .. } => {
            let (_, key) = joined_scan(p)?;
            if !filtered.contains(&key) {
                filtered.push(key);
            }
            dbeng_ordered(l, filtered)
        }
        Plan::Aggregate {
            input,
            keys,
            sets: None,
            ..
        } => {
            if let Some(step) = movements_under(input)
                && matches!(
                    step.rows,
                    query_ir::lower::RegisterRowsKindL::Accumulation(_)
                )
            {
                return Some(TableIdOrVt::Vt);
            }
            let mut inner = Vec::new();
            dbeng_ordered(input, &mut inner)?;
            (0..keys.len())
                .all(|c| key_origin(p, c).is_some())
                .then_some(TableIdOrVt::Vt)
        }
        _ => None,
    }
}

fn joined_scan(p: &Plan) -> Option<(&[FieldId], FieldId)> {
    let Plan::IndexJoin {
        kind: JoinKind::Inner | JoinKind::Left,
        l,
        lookup: Lookup::Id(PExpr::Col(k)),
        ..
    } = p
    else {
        return None;
    };
    let mut side = &**l;
    while let Plan::Filter { input, .. } = side {
        side = input;
    }
    let Plan::Scan { fields, .. } = side else {
        return None;
    };
    Some((fields.as_slice(), *fields.get(usize::from(*k))?))
}

enum TableIdOrVt {
    Table,
    Vt,
}

fn outer_group_order(
    input: &Plan,
    keys: &[PExpr],
    select: Option<&[usize]>,
) -> Option<crate::ops::dbeng_hash::GroupOrderSpec> {
    let mut filtered = Vec::new();
    dbeng_ordered(input, &mut filtered)?;
    let mut table = None;
    let mut out = Vec::with_capacity(keys.len());
    let order: Vec<usize> = match select {
        Some(s) => s.to_vec(),
        None => (0..keys.len()).collect(),
    };
    for pos in order {
        let (t, h) = expr_origin(input, keys.get(pos)?)?;
        if let Some(t) = t {
            if table.is_some_and(|x| x != t) {
                return None;
            }
            table = Some(t);
        }
        out.push((pos, h));
    }
    Some(crate::ops::dbeng_hash::GroupOrderSpec {
        table: table?,
        keys: out,
        filtered,
    })
}

fn tree_sort_keys(input: &Plan, keys: &[(PExpr, bool)]) -> Option<Vec<(PExpr, bool)>> {
    let Plan::Project { input: p_in, exprs } = input else {
        return None;
    };
    let agg: &Plan = match &**p_in {
        Plan::Filter { input, .. } => input,
        other => other,
    };
    let Plan::Aggregate {
        keys: gkeys,
        sets: None,
        ..
    } = agg
    else {
        return None;
    };
    let mut list: Vec<(usize, bool)> = Vec::new();
    let mut seen = Vec::new();
    for (j, e) in exprs.iter().enumerate() {
        if let PExpr::Col(c) = *e
            && usize::from(c) < gkeys.len()
            && !seen.contains(&c)
        {
            seen.push(c);
            list.push((j, false));
        }
    }
    if keys.is_empty() || keys.len() > list.len() {
        return None;
    }
    for (pos, (e, desc)) in keys.iter().enumerate() {
        let PExpr::Col(c) = *e else {
            return None;
        };
        let j = list
            .iter()
            .skip(pos)
            .position(|(x, _)| *x == usize::from(c))?
            + pos;
        if let Some(item) = list.get_mut(j) {
            item.1 = *desc;
        }
        list.swap(j, pos);
    }
    list.into_iter()
        .map(|(j, desc)| Some((PExpr::Col(u16::try_from(j).ok()?), desc)))
        .collect()
}

fn build_aggregate<'a>(
    p: &Plan,
    balance_hash: Option<&crate::ops::dbeng_hash::RegOrder>,
    select: Option<Vec<usize>>,
) -> BoxOp<'a> {
    let Plan::Aggregate {
        input,
        keys,
        sets,
        aggs,
    } = p
    else {
        return build_with_balance_hash(p, balance_hash);
    };
    let own = match (sets, balance_hash) {
        (None, None) => vt_group_spec(input, keys, None),
        _ => None,
    };
    let order = if sets.is_none() {
        turnover_group_order(input, keys).or_else(|| {
            (movements_under(input).is_none())
                .then(|| outer_group_order(input, keys, select.as_deref()))
                .flatten()
        })
    } else {
        None
    };
    Box::new(
        HashAggregate::new(
            build_with_balance_hash(input, own.as_ref().or(balance_hash)),
            keys.clone(),
            sets.clone(),
            aggs.clone(),
        )
        .with_dbeng_order(order),
    )
}

pub fn build<'a>(p: &Plan) -> BoxOp<'a> {
    build_with_balance_hash(p, None)
}

fn build_with_balance_hash<'a>(
    p: &Plan,
    balance_hash: Option<&crate::ops::dbeng_hash::RegOrder>,
) -> BoxOp<'a> {
    match p {
        Plan::Empty => Box::new(Empty::new()),
        Plan::Scan { table, fields, .. } => Box::new(Scan::new(*table, fields.clone())),
        Plan::DefaultIfEmpty { input, row } => {
            Box::new(DefaultIfEmpty::new(build(input), row.clone()))
        }
        Plan::TempScan { table, .. } => Box::new(TempScan::new(*table)),
        Plan::Values { rows } => Box::new(ValuesScan::new(rows.clone())),
        Plan::Slice {
            input,
            totals,
            step,
            observation,
        } => Box::new(crate::ops::slice::Slice::new(
            (**step).clone(),
            (**input).clone(),
            totals.as_ref().map(|t| (**t).clone()),
            observation.clone(),
        )),
        Plan::RegisterRows {
            step,
            totals,
            observation,
            chart,
        } => Box::new(
            crate::ops::register::RegisterRows::observed(
                crate::accounting_inputs::clone_register_step_without_chart(step),
                observation.clone(),
            )
            .with_chart(chart.as_ref().map(|p| build(p)))
            .with_order(balance_hash.cloned())
            .with_totals(*totals),
        ),
        Plan::TempIndexRange {
            table,
            index,
            lo,
            hi,
            ..
        } => Box::new(TempRange::new(*table, *index, lo.clone(), hi.clone())),
        Plan::IdLookup {
            table, ids, fields, ..
        } => Box::new(IdLookup::new(*table, ids.clone(), fields.clone())),
        Plan::IndexRange {
            table,
            index,
            lo,
            hi,
            desc,
            fields,
            skip,
            ..
        } => Box::new(
            IndexRange::new(
                *table,
                *index,
                lo.clone(),
                hi.clone(),
                *desc,
                fields.clone(),
            )
            .skipping(*skip),
        ),
        Plan::IndexPoints {
            table,
            index,
            prefix,
            values,
            fields,
            skip,
            ..
        } => Box::new(
            IndexPoints::new(
                *table,
                *index,
                prefix.clone(),
                values.clone(),
                fields.clone(),
            )
            .skipping(*skip),
        ),
        Plan::RunningBalance { input, step } => Box::new(crate::ops::running::RunningBalance::new(
            build(input),
            (**step).clone(),
        )),
        Plan::CheckAccess { input, signal } => {
            Box::new(crate::ops::CheckAccess::new(build(input), *signal))
        }
        Plan::Filter { input, pred } => {
            let own = match (&**input, balance_hash) {
                (
                    Plan::Aggregate {
                        input: agg_input,
                        keys,
                        sets: None,
                        ..
                    },
                    None,
                ) => vt_group_spec(agg_input, keys, Some(pred)),
                _ => None,
            };
            let sorted = match (&own, balance_hash) {
                (None, None) => sorted_table_spec(p).map(crate::ops::dbeng_hash::RegOrder::Sorted),
                _ => None,
            };
            Box::new(Filter::new(
                build_with_balance_hash(input, own.as_ref().or(sorted.as_ref()).or(balance_hash)),
                pred.clone(),
            ))
        }
        Plan::Project { input, exprs } => {
            let inner = match &**input {
                agg @ Plan::Aggregate { keys, .. } => {
                    build_aggregate(agg, balance_hash, Some(select_order(exprs, keys.len())))
                }
                Plan::Filter { input: f_in, pred } if matches!(&**f_in, Plan::Aggregate { .. }) => {
                    let nk = match &**f_in {
                        Plan::Aggregate { keys, .. } => keys.len(),
                        _ => 0,
                    };
                    let own = match (&**f_in, balance_hash) {
                        (
                            Plan::Aggregate {
                                input: agg_input,
                                keys,
                                sets: None,
                                ..
                            },
                            None,
                        ) => vt_group_spec(agg_input, keys, Some(pred)),
                        _ => None,
                    };
                    Box::new(Filter::new(
                        build_aggregate(
                            f_in,
                            own.as_ref().or(balance_hash),
                            Some(select_order(exprs, nk)),
                        ),
                        pred.clone(),
                    ))
                }
                _ => build_with_balance_hash(input, balance_hash),
            };
            let op: BoxOp<'a> = Box::new(Project::new(inner, exprs.clone()));
            match balance_hash
                .is_none()
                .then(|| crate::vt_cache::key(p))
                .flatten()
            {
                Some(key) => Box::new(crate::vt_cache::CachedVt::new(key, op)),
                None => op,
            }
        }
        Plan::Aggregate { .. } => build_aggregate(p, balance_hash, None),
        Plan::Distinct(x) => Box::new(Distinct::new(build(x))),
        Plan::Sort { input, keys } => Box::new(Sort::new(
            build(input),
            tree_sort_keys(input, keys).unwrap_or_else(|| keys.clone()),
        )),
        Plan::FromTotals { fast, plain } => Box::new(crate::ops::from_totals::FromTotals::new(
            build(fast),
            build(plain),
            crate::vt_cache::key_below(plain),
        )),
        Plan::OneGroup {
            row,
            input,
            values,
            on,
            plain,
        } => Box::new(crate::ops::one_group::OneGroup::new(
            build(row),
            build(input),
            values.clone(),
            on.clone(),
            build(plain),
        )),
        Plan::Portion {
            fast,
            slow,
            keys,
            n,
        } => Box::new(crate::ops::portion::Portion::new(
            build(fast),
            build(slow),
            keys.clone(),
            usize::try_from(*n).unwrap_or(usize::MAX),
        )),
        Plan::TopN { input, keys, n } if *n > 0 => Box::new(Limit::new(
            Box::new(Sort::new(
                build(input),
                tree_sort_keys(input, keys).unwrap_or_else(|| keys.clone()),
            )),
            *n,
        )),
        Plan::TopN { input, keys, n } => Box::new(TopN::new(build(input), keys.clone(), *n)),
        Plan::Limit { input, n } => {
            let spec = (*n > 0)
                .then(|| extract_balance_hash_spec(input))
                .flatten()
                .map(crate::ops::dbeng_hash::RegOrder::Balance);
            Box::new(Limit::new(
                build_with_balance_hash(input, spec.as_ref()),
                *n,
            ))
        }
        Plan::Union { parts, all } => union(parts.iter().map(build).collect(), all),
        Plan::SemiJoin {
            input,
            l,
            q,
            not,
            correlated,
            id,
        } => {
            if *correlated {
                let q = (**q).clone();
                Box::new(SemiJoin::correlated(
                    build(input),
                    l.clone(),
                    Box::new(move || build(&q)),
                    *not,
                ))
            } else {
                let join = SemiJoin::hashed(build(input), l.clone(), build(q), *not);
                Box::new(join.kept_for(*id))
            }
        }
        Plan::HierarchyClosure {
            tables,
            seeds,
            policies,
            index,
        } => {
            let seeds = match seeds {
                ClosureSeeds::Values(v) => crate::ops::hier::Seeds::Values(v.clone()),
                ClosureSeeds::Plan(p) => crate::ops::hier::Seeds::Rel(Some(build(p))),
            };
            let policies = (policies.iter())
                .map(|p| {
                    let visible = p.visible.iter().map(build).collect();
                    crate::ops::hier::Policy::new(p.table, p.allowed, visible)
                })
                .collect();
            Box::new(HierarchyClosure::new(tables.clone(), *index, seeds).restricted(policies))
        }
        Plan::Hierarchy {
            input,
            id,
            parent,
            keys,
        } => Box::new(HierarchyOrder::new(
            build(input),
            *id,
            *parent,
            keys.clone(),
        )),
        Plan::NestedLoopJoin {
            kind,
            l,
            r,
            on,
            lw,
            rw,
        } => Box::new(NestedLoopJoin::new(
            *kind,
            build(l),
            build(r),
            Some(on.clone()),
            *lw,
            *rw,
        )),
        Plan::HashJoin {
            kind,
            l,
            r,
            lk,
            rk,
            on,
            lw,
            rw,
        } => Box::new(HashJoin::new(
            *kind,
            build(l),
            build(r),
            lk.clone(),
            rk.clone(),
            Some(on.clone()),
            *lw,
            *rw,
        )),
        Plan::TempIndexJoin {
            kind,
            l,
            table,
            index,
            keys,
            width,
            on,
            ..
        } => Box::new(IndexJoin::new(
            *kind,
            build(l),
            IndexLookup::Temp {
                table: *table,
                index: *index,
                keys: keys.clone(),
            },
            (0..*width).map(FieldId).collect(),
            Some(on.clone()),
        )),
        Plan::IndexJoin {
            kind,
            l,
            table,
            lookup,
            fields,
            on,
            ..
        } => {
            let lookup = match lookup {
                Lookup::Id(key) => IndexLookup::Id {
                    table: *table,
                    key: key.clone(),
                },
                Lookup::Prefix {
                    index, keys, skip, ..
                } => IndexLookup::Prefix {
                    table: *table,
                    index: *index,
                    keys: keys.clone(),
                    skip: *skip,
                },
            };
            let l = match balance_hash {
                Some(o @ crate::ops::dbeng_hash::RegOrder::Sorted(spec)) => {
                    let mut side = &**l;
                    while let Plan::Filter { input, .. } = side {
                        side = input;
                    }
                    if matches!(side, Plan::RegisterRows { .. }) {
                        build_with_balance_hash(l, Some(o))
                    } else {
                        Box::new(crate::ops::sorted_table::SortedTable::new(
                            build(l),
                            spec.clone(),
                        ))
                    }
                }
                _ => build(l),
            };
            Box::new(IndexJoin::new(
                *kind,
                l,
                lookup,
                fields.clone(),
                Some(on.clone()),
            ))
        }
        Plan::ValuesIndexJoin {
            values,
            table,
            index,
            keys,
            skip,
            fields,
            on,
            vw,
            ..
        } => Box::new(crate::ops::join::Swapped::new(
            Box::new(IndexJoin::new(
                JoinKind::Inner,
                build(values),
                IndexLookup::Prefix {
                    table: *table,
                    index: *index,
                    keys: keys.clone(),
                    skip: *skip,
                },
                fields.clone(),
                None,
            )),
            *vw,
            on.clone(),
        )),
    }
}

impl Plan {
    fn show(&self, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth);
        let kids: Vec<&Plan>;
        let line = match self {
            Plan::Empty => {
                kids = vec![];
                "empty".to_string()
            }
            Plan::Scan { name, .. } => {
                kids = vec![];
                format!("scan {name}")
            }
            Plan::DefaultIfEmpty { input, .. } => {
                kids = vec![input];
                "default-if-empty".to_string()
            }
            Plan::TempScan { name, .. } => {
                kids = vec![];
                format!("scan {name}")
            }
            Plan::Values { rows } => {
                kids = vec![];
                format!("values {}x{}", rows.rows.len(), rows.width)
            }
            Plan::Slice {
                input,
                totals,
                step,
                ..
            } => {
                kids = std::iter::once(&**input)
                    .chain(totals.iter().map(|t| &**t))
                    .collect();
                format!("slice first={}", step.first)
            }
            Plan::RunningBalance { input, .. } => {
                kids = vec![input];
                "running-balance".to_string()
            }
            Plan::RegisterRows {
                step,
                chart,
                totals,
                ..
            } => {
                kids = chart.iter().map(|r| &**r).collect();
                let source = if *totals { " from totals" } else { "" };
                format!("register-rows {:?}{source}", step.kind)
            }
            Plan::TempIndexRange {
                name, index_name, ..
            } => {
                kids = vec![];
                format!("index-range {index_name} on {name}")
            }
            Plan::TempIndexJoin {
                kind,
                l,
                name,
                index_name,
                keys,
                ..
            } => {
                kids = vec![l];
                format!(
                    "index-join {kind:?} {index_name} of {name} ({} key(s))",
                    keys.len()
                )
            }
            Plan::IdLookup { name, ids, .. } => {
                kids = vec![];
                format!("get-by-id {name} ({} key(s))", ids.len())
            }
            Plan::IndexRange {
                name,
                index_name,
                desc,
                skip,
                ..
            } => {
                kids = vec![];
                let dir = if *desc { " desc" } else { "" };
                format!(
                    "index-range {index_name} on {name}{dir}{}",
                    skip_text(*skip)
                )
            }
            Plan::IndexPoints {
                name,
                index_name,
                prefix,
                values,
                skip,
                ..
            } => {
                kids = vec![];
                format!(
                    "index-range {index_name} on {name} (points: {} prefix, {} value(s)){}",
                    prefix.len(),
                    values.len(),
                    skip_text(*skip)
                )
            }
            Plan::CheckAccess { input, signal } => {
                kids = vec![input];
                format!("check-access hidden={signal}")
            }
            Plan::Filter { input, .. } => {
                kids = vec![input];
                "filter".to_string()
            }
            Plan::Project { input, exprs } => {
                kids = vec![input];
                format!("project {}", exprs.len())
            }
            Plan::Aggregate { input, keys, .. } => {
                kids = vec![input];
                format!("hash-aggregate {} key(s)", keys.len())
            }
            Plan::Distinct(x) => {
                kids = vec![x];
                "distinct".to_string()
            }
            Plan::Sort { input, .. } => {
                kids = vec![input];
                "sort".to_string()
            }
            Plan::FromTotals { fast, .. } => {
                kids = vec![fast];
                "balance in any order".to_string()
            }
            Plan::OneGroup { row, input, .. } => {
                kids = vec![row, input];
                "one-group by the row".to_string()
            }
            Plan::Portion { fast, n, .. } => {
                kids = vec![fast];
                format!("portion {n}")
            }
            Plan::TopN { input, n, .. } => {
                kids = vec![input];
                format!("top-n {n}")
            }
            Plan::Limit { input, n } => {
                kids = vec![input];
                format!("limit {n}")
            }
            Plan::Union { parts, .. } => {
                kids = parts.iter().collect();
                "union".to_string()
            }
            Plan::SemiJoin {
                input,
                q,
                not,
                correlated,
                ..
            } => {
                kids = vec![input, q];
                format!(
                    "semi-join {}{}",
                    if *correlated { "correlated" } else { "hashed" },
                    if *not { " not" } else { "" }
                )
            }
            Plan::Hierarchy { input, .. } => {
                kids = vec![input];
                "hierarchy-order".to_string()
            }
            Plan::HierarchyClosure {
                tables,
                seeds,
                policies,
                ..
            } => {
                let mut inputs: Vec<&Plan> = match seeds {
                    ClosureSeeds::Values(_) => Vec::new(),
                    ClosureSeeds::Plan(p) => vec![p],
                };
                inputs.extend(policies.iter().flat_map(|p| &p.visible));
                kids = inputs;
                let restricted = if policies.is_empty() {
                    ""
                } else {
                    " restricted"
                };
                format!("hierarchy-closure {} table(s){restricted}", tables.len())
            }
            Plan::NestedLoopJoin { kind, l, r, .. } => {
                kids = vec![l, r];
                format!("nested-loop-join {kind:?}")
            }
            Plan::HashJoin { kind, l, r, lk, .. } => {
                kids = vec![l, r];
                format!("hash-join {kind:?} ({} key(s))", lk.len())
            }
            Plan::IndexJoin {
                kind,
                l,
                name,
                lookup,
                ..
            } => {
                kids = vec![l];
                match lookup {
                    Lookup::Id(_) => format!("index-join {kind:?} ID of {name}"),
                    Lookup::Prefix {
                        index_name,
                        keys,
                        skip,
                        ..
                    } => format!(
                        "index-join {kind:?} {index_name} of {name} ({} key(s)){}",
                        keys.len(),
                        skip_text(*skip)
                    ),
                }
            }
            Plan::ValuesIndexJoin {
                values,
                name,
                index_name,
                keys,
                skip,
                ..
            } => {
                kids = vec![values];
                format!(
                    "values-index-join {index_name} of {name} ({} key(s)){}",
                    keys.len(),
                    skip_text(*skip)
                )
            }
        };
        let _ = writeln!(out, "{pad}{line}");
        for k in kids {
            k.show(depth + 1, out);
        }
    }
}
