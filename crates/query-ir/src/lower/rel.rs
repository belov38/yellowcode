use super::deref::{Chain, NodeKey, Plan, Sf};
use super::expr::{one_plain_value, true_lit};
use super::layout::{Offsets, R, Row, fatal, internal, later, p16};
use super::records::Rows;
use super::{AggL, HierSeeds, HierTable, NestedL, NestedRowsL, PExpr, RelL};
use crate::bind::ValueRows;
use crate::bind::{Bound, visit_expr, visit_stmt};
use crate::ir::{ColSel, Expr, ExprKind, NestedRows, RegisterVtS, Rel, SrcId, SrcKind, StmtS};
use crate::schema::{
    FieldRole, Periodicity, QFieldId, QTableId, QuerySchema, StorageBinding, TableKind,
};
use crate::value::QValue;
use ibschema::names::StdField;
use ibschema::storage::{StorageMap, TableId};
use query_syntax::ast::{CmpOp, JoinKind};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

pub(super) struct Lower<'a> {
    pub schema: &'a QuerySchema,
    pub phase: crate::bind::PhaseContext<'a>,
    pub storage: &'a StorageBinding,
    pub map: &'a StorageMap,
    pub b: &'a Bound<'a>,
    pub predef_names: HashMap<QTableId, Vec<([u8; 16], String)>>,
    pub predef_wanted: Vec<QTableId>,
    pub hier_policies: Vec<super::HierPolicy>,
    pub stmt: &'a StmtS,
    pub plans: HashMap<(QTableId, QFieldId), Rc<Plan>>,
    pub scan_cols: Vec<Vec<Sf>>,
    pub scan_idx: Vec<HashMap<Sf, u16>>,
    pub offs: Offsets,
    pub src_level: Vec<u32>,
    pub param_srcs: Vec<SrcId>,
    pub level: u32,
    pub min_ref: Vec<u32>,
    pub nodes: HashMap<NodeKey, u32>,
    pub next_node: u32,
    pub chains: HashMap<u32, Chain>,
    pub chain_log: Option<Vec<(u32, Option<Chain>)>>,
    pub frozen: bool,
    pub decides: bool,
    pub added: u32,
    pub agg_decs: Vec<super::Dec>,
    pub vt_used: Vec<Vec<QFieldId>>,
    pub slice_cols: HashMap<SrcId, Vec<QFieldId>>,
    pub vt_raw_cols: HashMap<SrcId, Vec<Option<QFieldId>>>,
    pub slice_extra: HashMap<SrcId, usize>,
    pub inner: u32,
    pub membership: bool,
    pub list_of_values: bool,
    pub requires_calculation_admission: bool,
    pub policy_depth: u32,
    pub applied_security: std::collections::HashSet<SrcId>,
    pub balance_top: Option<SrcId>,
    pub slice_top: Option<(SrcId, u64)>,
    pub slice_sought: Option<SrcId>,
    pub part_slice: Option<(SrcId, u64)>,
}

fn grouped(r: &Rel) -> bool {
    match r {
        Rel::Project { input, .. } | Rel::Filter { input, .. } => grouped(input),
        Rel::Aggregate { keys, sets, .. } => !keys.is_empty() || sets.is_some(),
        _ => false,
    }
}

const LEFT: u8 = 1;
const RIGHT: u8 = 2;

struct Semi<'e> {
    l: &'e [Expr],
    not: bool,
    src: SemiSrc<'e>,
}

enum SemiSrc<'e> {
    Query(&'e Rel),
    HierList(&'e [Expr]),
    HierQuery(&'e Rel),
}

fn unordered_registers<'r>(r: &'r Rel, out: &mut Vec<&'r RegisterVtS>) {
    match r {
        Rel::RegisterVt(v) => out.push(v),
        Rel::Subquery { input, .. }
        | Rel::Project { input, .. }
        | Rel::Filter { input, .. }
        | Rel::Distinct(input)
        | Rel::Top { input, .. } => unordered_registers(input, out),
        Rel::Aggregate {
            input, keys, sets, ..
        } => {
            if !keys.is_empty() || sets.is_some() {
                unordered_registers(input, out);
            }
        }
        Rel::Join { l, r, .. } => {
            unordered_registers(l, out);
            unordered_registers(r, out);
        }
        Rel::Union { parts, .. } => parts.iter().for_each(|p| unordered_registers(p, out)),
        Rel::Sort { .. }
        | Rel::Hierarchy { .. }
        | Rel::Empty
        | Rel::Scan { .. }
        | Rel::TempScan { .. }
        | Rel::ParamScan { .. }
        | Rel::Slice(_)
        | Rel::RunningBalance(_) => {}
    }
}

fn read_by_dimensions(v: &RegisterVtS, lower: &Lower<'_>) -> bool {
    let shape = super::vt::vt_shape(lower.schema, v.table);
    lower.vt_used.get(v.src.0 as usize).is_some_and(|used| {
        shape
            .dims
            .iter()
            .chain(shape.period.iter().map(|(field, _)| field))
            .any(|field| used.contains(field))
    })
}

fn unordered_balance_rows(r: &Rel, lower: &Lower<'_>) -> bool {
    let mut tables = Vec::new();
    unordered_registers(r, &mut tables);
    tables
        .iter()
        .any(|v| v.kind == crate::schema::VtKind::Balance && read_by_dimensions(v, lower))
}

fn balance_top_in_index_order(r: &Rel) -> Option<SrcId> {
    match r {
        Rel::RegisterVt(v) => {
            if v.kind != crate::schema::VtKind::Balance {
                return None;
            }
            Some(v.src)
        }
        Rel::Subquery { input, .. } | Rel::Project { input, .. } | Rel::Filter { input, .. } => {
            balance_top_in_index_order(input)
        }
        _ => None,
    }
}

fn top_leaf(r: &Rel) -> &Rel {
    match r {
        Rel::Subquery { input, .. } | Rel::Project { input, .. } | Rel::Filter { input, .. } => {
            top_leaf(input)
        }
        other => other,
    }
}

fn undated_slice(r: &Rel) -> Option<SrcId> {
    match top_leaf(r) {
        Rel::Slice(v) if v.bounds.iter().all(Option::is_none) => Some(v.src),
        _ => None,
    }
}

fn tells_rows_apart(part: &Rel, keys: &[crate::ir::SortKey]) -> bool {
    let mut rel = part;
    let exprs = loop {
        match rel {
            Rel::Project { exprs, .. } => break exprs,
            Rel::Distinct(input) => rel = input,
            _ => return false,
        }
    };
    exprs.iter().enumerate().all(|(i, e)| {
        let key =
            |k: &crate::ir::SortKey| matches!(k.expr.kind, ExprKind::Out(o) if usize::from(o) == i);
        e.ty.string.is_none() && keys.iter().any(key)
    })
}

impl<'a> Lower<'a> {
    pub fn new(
        schema: &'a QuerySchema,
        storage: &'a StorageBinding,
        map: &'a StorageMap,
        b: &'a Bound<'a>,
        predef_names: HashMap<QTableId, Vec<([u8; 16], String)>>,
        phase: crate::bind::PhaseContext<'a>,
    ) -> Lower<'a> {
        let n = b.stmt.sources.len();
        Lower {
            phase,
            schema,
            storage,
            map,
            b,
            predef_names,
            predef_wanted: Vec::new(),
            hier_policies: Vec::new(),
            stmt: b.stmt,
            plans: HashMap::new(),
            scan_cols: vec![Vec::new(); n],
            scan_idx: vec![HashMap::new(); n],
            offs: Offsets::new(n),
            src_level: vec![u32::MAX; n],
            param_srcs: Vec::new(),
            level: 0,
            min_ref: vec![0],
            nodes: HashMap::new(),
            next_node: 0,
            chains: HashMap::new(),
            chain_log: None,
            decides: false,
            frozen: false,
            added: 0,
            agg_decs: Vec::new(),
            vt_used: vec![Vec::new(); n],
            slice_cols: HashMap::new(),
            vt_raw_cols: HashMap::new(),
            slice_extra: HashMap::new(),
            inner: 0,
            membership: false,
            list_of_values: false,
            requires_calculation_admission: false,
            policy_depth: 0,
            applied_security: Default::default(),
            balance_top: None,
            slice_top: None,
            slice_sought: None,
            part_slice: None,
        }
    }

    pub fn added_depth(&self) -> u32 {
        self.added
    }

    pub fn run(&mut self) -> R<RelL> {
        self.collect_scan_columns()?;
        let stmt = self.stmt;
        let to = match stmt.to_temp {
            true => Rows::Temp,
            false => Rows::Caller,
        };
        self.records_in_known_order(&stmt.root, to)?;
        Ok(self.rel(&stmt.root)?.checked().rel)
    }

    pub fn run_nested(&mut self) -> R<Vec<NestedL>> {
        let stmt = self.stmt;
        let mut out = Vec::with_capacity(stmt.nested.len());
        for nt in &stmt.nested {
            let Some(columns) = stmt
                .columns
                .get(usize::from(nt.col))
                .and_then(|c| c.nested.clone())
            else {
                return internal("a nested table over a column without nested columns");
            };
            let rows = match &nt.rows {
                None => None,
                Some(r) => Some(self.nested_rows(r)?),
            };
            out.push(NestedL {
                col: nt.col,
                columns,
                rows,
            });
        }
        Ok(out)
    }

    fn nested_rows(&mut self, r: &NestedRows) -> R<NestedRowsL> {
        let parent = std::mem::take(&mut self.requires_calculation_admission);
        let result = self.nested_rows_input(r);
        self.requires_calculation_admission = parent;
        result
    }

    fn nested_rows_input(&mut self, r: &NestedRows) -> R<NestedRowsL> {
        let (scan, pred) = match &r.scan {
            Rel::Filter { input, pred } => (&**input, Some(pred)),
            scan => (scan, None),
        };
        let mut row = self.rel(scan)?;
        let PExpr::Col(ref_col) = self.expr(&r.owner, &mut row)? else {
            return internal("the owner of a tabular section is not a column");
        };
        let w = row.width;
        let outer = r.outer.as_ref().map_or(&[][..], |o| &o.columns);
        let width = match outer.len() {
            0 => 1,
            n => n + 2,
        };
        let owners = Arc::new(ValueRows {
            width,
            rows: Vec::new(),
        });
        let on = PExpr::Compare(
            CmpOp::Eq,
            Box::new(PExpr::Col(ref_col)),
            Box::new(PExpr::Col(p16(w as i64)?)),
        );
        self.added += 1;
        row.rel = RelL::Join {
            kind: JoinKind::Inner,
            l: row.take(),
            r: Box::new(RelL::Values {
                rows: owners.clone(),
            }),
            on,
            eq: vec![(PExpr::Col(ref_col), PExpr::Col(0))],
            by_id: false,
        };
        if let (Some(o), Some(rep)) = (&r.outer, row.rep) {
            self.set_level(o.src);
            row.rep = Some(self.offs.merge(rep, w, o.src, width, true));
        }
        row.width = w + width;
        if let Some(pred) = pred {
            row = self.filter_row(row, pred)?;
        }
        let mut exprs = vec![PExpr::Col(ref_col), self.expr(&r.number, &mut row)?];
        let columns = r.exprs.len().saturating_sub(r.order.len());
        for (i, e) in r.exprs.iter().enumerate() {
            exprs.push(match i < columns {
                true => self.expr(e, &mut row)?,
                false => self.sort_key(e, &mut row)?,
            });
        }
        if !outer.is_empty() {
            exprs.push(PExpr::Col(p16((w + width - 1) as i64)?));
        }
        let mut row = row.checked();
        Ok(NestedRowsL {
            requires_calculation_admission: self.requires_calculation_admission,
            rel: RelL::Project {
                input: row.take(),
                exprs,
            },
            owners,
            order: r.order.clone(),
            outer: outer.to_vec(),
        })
    }

    fn collect_scan_columns(&mut self) -> R<()> {
        let stmt = self.stmt;
        let mut err = None;
        visit_stmt(stmt, &mut |e: &Expr, _| {
            if err.is_some() {
                return;
            }
            if let ExprKind::Col {
                src,
                col: ColSel::Field(f),
            } = &e.kind
                && let Err(x) = self.need(*src, *f)
            {
                err = Some(x);
            }
            if let ExprKind::Deref { base, .. } = &e.kind
                && let ExprKind::Col { src, .. } = &base.kind
                && let Err(x) = self.need_separators(*src)
            {
                err = Some(x);
            }
        });
        if let Some(err) = err {
            return Err(err);
        }
        let conditions: Vec<_> = self.b.security.conditions.values().collect();
        for e in conditions {
            let mut fields = Vec::new();
            visit_expr(e, false, &mut |e, _| {
                if let ExprKind::Col {
                    src,
                    col: ColSel::Field(f),
                } = e.kind
                {
                    fields.push((src, f));
                }
            });
            for (src, field) in fields {
                if !matches!(
                    self.stmt.sources.get(src.0 as usize).map(|s| &s.kind),
                    Some(SrcKind::Virtual { .. })
                ) {
                    self.need(src, field)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn separators_of(&self, src: SrcId) -> Vec<Sf> {
        let Some(SrcKind::Table(qt)) = self.stmt.sources.get(src.0 as usize).map(|s| &s.kind)
        else {
            return Vec::new();
        };
        let Some(tid) = self.storage.table(*qt) else {
            return Vec::new();
        };
        self.map
            .try_table(tid)
            .map(|t| t.separators.iter().map(|s| (tid, s.field)).collect())
            .unwrap_or_default()
    }

    fn need_separators(&mut self, src: SrcId) -> R<()> {
        let seps = self.separators_of(src);
        let (Some(list), Some(idx)) = (
            self.scan_cols.get_mut(src.0 as usize),
            self.scan_idx.get_mut(src.0 as usize),
        ) else {
            return Ok(());
        };
        for c in seps {
            if let std::collections::hash_map::Entry::Vacant(v) = idx.entry(c) {
                let Ok(i) = u16::try_from(list.len()) else {
                    return fatal("слишком много колонок источника");
                };
                v.insert(i);
                list.push(c);
            }
        }
        Ok(())
    }

    fn need(&mut self, src: SrcId, f: QFieldId) -> R<()> {
        if let Some(SrcKind::Virtual { .. }) =
            self.stmt.sources.get(src.0 as usize).map(|s| &s.kind)
        {
            if let Some(u) = self.vt_used.get_mut(src.0 as usize)
                && !u.contains(&f)
            {
                u.push(f);
            }
            return Ok(());
        }
        let Some(SrcKind::Table(qt)) = self.stmt.sources.get(src.0 as usize).map(|s| &s.kind)
        else {
            return internal("a field of a source that is not a table");
        };
        let plan = self.plan(*qt, f)?;
        let mut cols = Vec::new();
        plan.needs(&mut cols);
        let (Some(list), Some(idx)) = (
            self.scan_cols.get_mut(src.0 as usize),
            self.scan_idx.get_mut(src.0 as usize),
        ) else {
            return internal("a source out of range");
        };
        for c in cols {
            if let std::collections::hash_map::Entry::Vacant(v) = idx.entry(c) {
                let Ok(i) = u16::try_from(list.len()) else {
                    return fatal("слишком много колонок источника");
                };
                v.insert(i);
                list.push(c);
            }
        }
        Ok(())
    }

    pub(super) fn rel(&mut self, r: &Rel) -> R<Row> {
        let list = std::mem::take(&mut self.list_of_values);
        match r {
            Rel::Empty => Ok(Row::empty()),
            Rel::Scan { src, table } => self.scan(*src, *table),
            Rel::TempScan { src, name } => self.temp_scan(*src, name),
            Rel::ParamScan { src, param } => self.param_scan(*src, *param),
            Rel::RegisterVt(v) if v.kind == crate::VtKind::RecordsWithExtDimensions => {
                self.records(v)
            }
            Rel::RegisterVt(v) if v.kind == crate::VtKind::ActualActionPeriod => {
                self.actual_action_period(v)
            }
            Rel::RegisterVt(v) if v.kind == crate::VtKind::ScheduleData => self.schedule_data(v),
            Rel::RegisterVt(v) if v.kind == crate::VtKind::Base => self.calculation_base(v),
            Rel::RegisterVt(v) if v.kind == crate::VtKind::DrCrTurnovers => self.drcr(v),
            Rel::RegisterVt(v) if super::is_accounting_balance(self.schema, v.table) => {
                self.accounting_balance(v)
            }
            Rel::RegisterVt(v) if super::is_accounting_turnovers(self.schema, v.table) => {
                self.accounting_turnovers(v)
            }
            Rel::RegisterVt(v)
                if super::is_accounting_balance_and_turnovers(self.schema, v.table) =>
            {
                self.accounting_balance_and_turnovers(v)
            }
            Rel::RegisterVt(v) | Rel::RunningBalance(v) => self.register_vt(v),
            Rel::Slice(v) => self.slice(v),
            Rel::Subquery { src, input } => {
                self.inner += 1;
                let inner = self.rel(input);
                self.inner -= 1;
                let inner = inner?;
                self.set_level(*src);
                Ok(Row {
                    signal: inner.signal,
                    rel: inner.rel,
                    width: inner.width,
                    rep: Some(*src),
                    keys: None,
                })
            }
            Rel::Join { kind, l, r, on } => self.join(*kind, l, r, on),
            Rel::Filter { input, pred } => self.filter(input, pred),
            Rel::Aggregate {
                input,
                keys,
                sets,
                aggs,
            } => {
                let mut row = self.rel(input)?;
                let k = self.exprs(keys, &mut row)?;
                let mut a = Vec::with_capacity(aggs.len());
                let mut decs = Vec::with_capacity(aggs.len());
                for x in aggs {
                    let arg = match &x.arg {
                        Some(e) => Some(self.expr(e, &mut row)?),
                        None => None,
                    };
                    let arg_dec = match (&x.arg, &arg) {
                        (Some(e), Some(p)) => self.dec_of_expr(e, p),
                        _ => super::Dec::UNKNOWN,
                    };
                    decs.push(super::agg_dec(x.f, arg_dec));
                    a.push(AggL {
                        f: x.f,
                        distinct: x.distinct,
                        arg,
                        ty: x.ty.clone(),
                        arg_dec,
                    });
                }
                self.agg_decs = decs;
                if self.membership && row.signal.is_some() {
                    row = row.checked();
                    self.added += 1;
                }
                let signal = row
                    .signal
                    .map(|signal| {
                        a.push(super::security::min(signal));
                        k.len() + a.len() - 1
                    })
                    .map(|i| p16(i as i64))
                    .transpose()?;
                let width = k.len() + a.len();
                let nkeys = k.len();
                Ok(Row {
                    signal,
                    rel: RelL::Aggregate {
                        input: row.take(),
                        keys: k,
                        sets: sets.clone(),
                        aggs: a,
                    },
                    width,
                    rep: None,
                    keys: Some(nkeys),
                })
            }
            Rel::Project { input, exprs } => {
                let mut row = self.rel(input)?;
                let mut ps = Vec::with_capacity(exprs.len());
                for e in exprs {
                    let code = if self.inner == 0 {
                        self.type_code_param(e)?
                    } else {
                        None
                    };
                    ps.push(match code {
                        Some(code) => code,
                        None => self.expr(e, &mut row)?,
                    });
                }
                let signal = row
                    .signal
                    .map(|_| {
                        let i = ps.len();
                        ps.push(row.signal_expr());
                        p16(i as i64)
                    })
                    .transpose()?;
                Ok(Row {
                    signal,
                    width: ps.len(),
                    rel: RelL::Project {
                        input: row.take(),
                        exprs: ps,
                    },
                    rep: None,
                    keys: None,
                })
            }
            Rel::Distinct(x) => {
                let row = self.rel(x)?;
                Self::distinct(row)
            }
            Rel::Sort { input, keys } => {
                let mut row = self.rel(input)?;
                let mut ks = Vec::with_capacity(keys.len());
                for k in keys {
                    ks.push((self.sort_key(&k.expr, &mut row)?, k.desc));
                }
                if self.membership
                    && let Some(signal) = row.signal
                {
                    row.rel = RelL::CheckAccess {
                        input: row.take(),
                        signal,
                    };
                    self.added += 1;
                }
                row.rel = RelL::Sort {
                    input: row.take(),
                    keys: ks,
                };
                Ok(row)
            }
            Rel::Hierarchy {
                input,
                id,
                parent,
                keys,
            } => {
                let mut row = self.rel(input)?;
                if usize::from(*id) >= row.width || usize::from(*parent) >= row.width {
                    return internal("hierarchy column out of range");
                }
                let mut ks = Vec::with_capacity(keys.len());
                for k in keys {
                    ks.push((self.sort_key(&k.expr, &mut row)?, k.desc));
                }
                row.rel = RelL::HierarchyOrder {
                    input: row.take(),
                    id: *id,
                    parent: *parent,
                    keys: ks,
                };
                Ok(row)
            }
            Rel::Top { input, n } => {
                let index_order = match *n > 0 {
                    true => self.top_over_registers(input)?,
                    false => None,
                };
                let slice_top = match *n > 0 {
                    true => undated_slice(input).map(|src| (src, *n)),
                    false => None,
                }
                .or(self.part_slice.take());
                let outer = std::mem::replace(&mut self.balance_top, index_order);
                let outer_slice = std::mem::replace(&mut self.slice_top, slice_top);
                let row = self.rel(input);
                self.balance_top = outer;
                self.slice_top = outer_slice;
                let mut row = row?;
                if list
                    && *n > 1
                    && !matches!(
                        **input,
                        Rel::Sort { .. } | Rel::Hierarchy { .. } | Rel::Distinct(_)
                    )
                    && !grouped(input)
                {
                    row = Self::distinct(row.checked_columns()?)?;
                }
                row.rel = RelL::Top {
                    input: row.take(),
                    n: *n,
                };
                Ok(row)
            }
            Rel::Union { parts, all } => {
                let mut rows = Vec::with_capacity(parts.len());
                for p in parts {
                    if let Rel::Top { input, n: n @ 1.. } = p
                        && let Rel::Sort { input, keys } = &**input
                        && !tells_rows_apart(input, keys)
                    {
                        if self.top_over_registers(input)?.is_some() {
                            return later(
                                "Q5c-BalanceTopUnordered: ПЕРВЫЕ части объединения над Остатки",
                                "Q5d",
                            );
                        }
                        self.part_slice = undated_slice(input).map(|src| (src, *n));
                    }
                    self.list_of_values = list;
                    rows.push(self.rel(p)?);
                }
                let secured = rows.iter().any(|r| r.signal.is_some());
                let mut rels = Vec::with_capacity(rows.len());
                let width = rows
                    .first()
                    .map(|r| r.width - usize::from(r.signal.is_some()))
                    .unwrap_or(0);
                for row in &mut rows {
                    if secured {
                        let signal = row.signal_expr();
                        let mut exprs = (0..p16(width as i64)?).map(PExpr::Col).collect::<Vec<_>>();
                        exprs.push(signal);
                        row.rel = RelL::Project {
                            input: row.take(),
                            exprs,
                        };
                    }
                    rels.push(std::mem::replace(&mut row.rel, RelL::Empty));
                }
                let signal = secured.then(|| p16(width as i64)).transpose()?;
                let rel = if let Some(signal) = signal {
                    let last = all.iter().rposition(|a| !*a);
                    if let Some(last) = last {
                        let rest = rels.split_off((last + 2).min(rels.len()));
                        let head = RelL::Aggregate {
                            input: Box::new(RelL::Union {
                                all: vec![true; rels.len().saturating_sub(1)],
                                parts: rels,
                            }),
                            keys: (0..signal).map(PExpr::Col).collect(),
                            sets: None,
                            aggs: vec![super::security::min(signal)],
                        };
                        let parts = std::iter::once(head).chain(rest).collect::<Vec<_>>();
                        RelL::Union {
                            all: vec![true; parts.len().saturating_sub(1)],
                            parts,
                        }
                    } else {
                        RelL::Union {
                            parts: rels,
                            all: all.clone(),
                        }
                    }
                } else {
                    RelL::Union {
                        parts: rels,
                        all: all.clone(),
                    }
                };
                Ok(Row {
                    signal,
                    rel,
                    width: width + usize::from(secured),
                    rep: None,
                    keys: None,
                })
            }
        }
    }

    fn distinct(mut row: Row) -> R<Row> {
        if let Some(signal) = row.signal {
            let keys = (0..p16(row.width as i64)?)
                .filter(|i| *i != signal)
                .map(PExpr::Col)
                .collect::<Vec<_>>();
            row.signal = Some(p16(keys.len() as i64)?);
            row.rel = RelL::Aggregate {
                input: row.take(),
                keys,
                sets: None,
                aggs: vec![super::security::min(signal)],
            };
        } else {
            row.rel = RelL::Distinct(row.take());
        }
        Ok(row)
    }

    fn type_code_param(&self, e: &Expr) -> R<Option<PExpr>> {
        let ExprKind::Param(i) = &e.kind else {
            return Ok(None);
        };
        let Some(crate::bind::PBound::Value(QValue::Type(t))) = self.b.params.get(usize::from(*i))
        else {
            return Ok(None);
        };
        let Some(code) = self.type_code(t) else {
            return later("тип-параметр в поле, код типа неизвестен", "Q3");
        };
        Ok(Some(PExpr::Lit(QValue::Binary(
            Arc::<[u8]>::from(code).into(),
        ))))
    }

    fn type_code(&self, t: &crate::QType) -> Option<Vec<u8>> {
        let short = |c: u8| Some(vec![c, 0, 0, 0, 0]);
        let atoms = usize::from(t.null)
            + usize::from(t.boolean)
            + usize::from(t.number.is_some())
            + usize::from(t.string.is_some())
            + usize::from(t.date.is_some())
            + t.refs.len()
            + t.others.len();
        if atoms > 1 {
            return None;
        }
        if atoms == 0 {
            return short(1);
        }
        if t.null {
            return short(0);
        }
        if t.boolean {
            return short(2);
        }
        if t.number.is_some() {
            return short(3);
        }
        if t.date.is_some() {
            return short(4);
        }
        if t.string.is_some() {
            return short(5);
        }
        if let [r] = t.refs.as_slice() {
            let mut code = vec![8u8];
            code.extend(self.storage.ref_number(*r)?.to_be_bytes());
            return Some(code);
        }
        let (g, _) = self.schema.atom_uuid(t).into_iter().next()?;
        let mut code = vec![0xFFu8];
        code.extend(g.to_bytes_le());
        Some(code)
    }

    pub(super) fn set_level(&mut self, src: SrcId) {
        if let Some(l) = self.src_level.get_mut(src.0 as usize) {
            *l = self.level;
        }
    }

    fn temp_scan(&mut self, src: SrcId, name: &str) -> R<Row> {
        self.set_level(src);
        let Some(SrcKind::Temp { columns, .. }) =
            self.stmt.sources.get(src.0 as usize).map(|s| &s.kind)
        else {
            return internal("a temporary table scan of a source that is not one");
        };
        let width = p16(columns.len() as i64)?;
        Ok(Row {
            signal: None,
            width: usize::from(width),
            rel: RelL::TempScan {
                name: bsl_prim::fold_name(name),
                width,
            },
            rep: Some(src),
            keys: None,
        })
    }

    fn param_scan(&mut self, src: SrcId, param: u16) -> R<Row> {
        self.set_level(src);
        self.param_srcs.push(src);
        let Some(crate::bind::PBound::Rows(rows)) = self.b.params.get(usize::from(param)) else {
            return internal("a value table scan of a parameter that is not one");
        };
        Ok(Row {
            signal: None,
            width: rows.width,
            rel: RelL::Values { rows: rows.clone() },
            rep: Some(src),
            keys: None,
        })
    }

    pub(super) fn scan(&mut self, src: SrcId, table: QTableId) -> R<Row> {
        self.set_level(src);
        let t = self.schema.table(table);
        let cols = self
            .scan_cols
            .get(src.0 as usize)
            .cloned()
            .unwrap_or_default();
        if t.kind == TableKind::Constants {
            return self.constants(src, cols);
        }
        if self.schema.is_unstored(table) {
            return Ok(Row {
                signal: None,
                width: 0,
                rel: RelL::Top {
                    input: Box::new(RelL::Empty),
                    n: 0,
                },
                rep: Some(src),
                keys: None,
            });
        }
        let Some(tid) = self.storage.table(table) else {
            return fatal(format!("таблица {} не привязана к хранению", t.name_ru));
        };
        let mut rel = RelL::Scan {
            table: tid,
            fields: cols.iter().map(|c| c.1).collect(),
        };
        if t.kind == TableKind::Object(mdschema::MdKind::Constant) {
            let default_row = self.constant_default_row(table, &cols)?;
            rel = RelL::DefaultIfEmpty {
                input: Box::new(rel),
                row: default_row,
            };
            self.added += 1;
        }
        let row = Row {
            signal: None,
            width: cols.len(),
            rel,
            rep: Some(src),
            keys: None,
        };
        self.secure_row(row, src)
    }

    fn constant_default_row(&self, table: QTableId, cols: &[Sf]) -> R<Arc<[QValue]>> {
        let t = self.schema.table(table);
        let mut out = Vec::with_capacity(cols.len());
        for (_, fid) in cols {
            let schema_field = t.fields.iter().enumerate().find(|(i, _)| {
                u16::try_from(*i)
                    .ok()
                    .and_then(|k| self.storage.field(table, QFieldId(k)))
                    == Some(*fid)
            });
            let val = match schema_field {
                Some((_, fld)) => {
                    if let Some(md) = fld.md
                        && let Some(sep) = self
                            .b
                            .constant_separators
                            .iter()
                            .find(|s| s.common_attribute == md)
                    {
                        sep.value.clone()
                    } else {
                        self.default_value_for_type(&fld.ty)?
                    }
                }
                None => QValue::Undefined,
            };
            out.push(val);
        }
        Ok(Arc::from(out))
    }

    fn default_value_for_type(&self, ty: &crate::types::QType) -> R<QValue> {
        const EMPTY_VALUE_STORAGE: [u8; 18] = [
            0x01, 0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xEF, 0xBB, 0xBF, 0x7B,
            0x22, 0x55, 0x22, 0x7D,
        ];
        if ty.atom_count() != 1 {
            return Ok(QValue::Undefined);
        }
        if ty.boolean {
            return Ok(QValue::Bool(false));
        }
        if ty.number.is_some() {
            return Ok(QValue::Number(bsl_prim::Number::zero()));
        }
        if let Some(s) = ty.string {
            return if s.fixed {
                let Ok(len) = usize::try_from(s.len) else {
                    return fatal("длина фиксированной строки константы превышает предел");
                };
                Ok(QValue::String(crate::QStr(
                    vec![u16::from(b' '); len].into(),
                )))
            } else {
                Ok(QValue::String(crate::QStr::from_str("")))
            };
        }
        if ty.date.is_some() {
            return Ok(QValue::Date(bsl_prim::BslDate::EMPTY));
        }
        if let [atom] = ty.refs.as_slice() {
            let Some(table) = self.storage.ref_number(*atom) else {
                return fatal(format!(
                    "ссылочный тип {} не привязан к хранению",
                    self.schema.ref_info(*atom).xml_name
                ));
            };
            return Ok(QValue::Ref { table, id: [0; 16] });
        }
        if let [other] = ty.others.as_slice() {
            return match other {
                crate::types::Other::Uuid => Ok(QValue::Uuid([0; 16])),
                crate::types::Other::Storage => Ok(QValue::Storage(
                    Arc::<[u8]>::from(&EMPTY_VALUE_STORAGE[..]).into(),
                )),
                crate::types::Other::RoutePoint(atom) => {
                    let Some((table, _)) = self
                        .storage
                        .route_point_refs()
                        .into_iter()
                        .find(|(_, a)| a == atom)
                    else {
                        return fatal(format!(
                            "точка маршрута {} не привязана к хранению",
                            self.schema.ref_info(*atom).xml_name
                        ));
                    };
                    Ok(QValue::Ref { table, id: [0; 16] })
                }
                _ => Ok(QValue::Undefined),
            };
        }
        Ok(QValue::Undefined)
    }

    fn constants(&mut self, src: SrcId, cols: Vec<Sf>) -> R<Row> {
        let mut order: Vec<TableId> = Vec::new();
        let mut by_table: HashMap<TableId, Vec<Sf>> = HashMap::new();
        for c in cols {
            if !by_table.contains_key(&c.0) {
                order.push(c.0);
            }
            by_table.entry(c.0).or_default().push(c);
        }
        let mut rel = RelL::Empty;
        let mut flat: Vec<Sf> = Vec::new();
        for t in order {
            let cs = by_table.remove(&t).unwrap_or_default();
            rel = RelL::Join {
                kind: JoinKind::Left,
                l: Box::new(rel),
                r: Box::new(RelL::Scan {
                    table: t,
                    fields: cs.iter().map(|c| c.1).collect(),
                }),
                on: true_lit(),
                eq: Vec::new(),
                by_id: false,
            };
            self.added += 1;
            flat.extend(cs);
        }
        let mut idx = HashMap::with_capacity(flat.len());
        for (i, c) in flat.iter().enumerate() {
            let Ok(i) = u16::try_from(i) else {
                return fatal("слишком много колонок источника");
            };
            idx.insert(*c, i);
        }
        if let Some(m) = self.scan_idx.get_mut(src.0 as usize) {
            *m = idx;
        }
        Ok(Row {
            signal: None,
            width: flat.len(),
            rel,
            rep: Some(src),
            keys: None,
        })
    }

    fn side_mask(&mut self, e: &Expr, l: SrcId, r: SrcId) -> R<u8> {
        let mut mask = 0u8;
        let mut bad = false;
        visit_expr(e, false, &mut |x: &Expr, _| {
            if let ExprKind::Col { src, .. } = &x.kind {
                if self.src_level.get(src.0 as usize).copied() != Some(self.level) {
                    return;
                }
                if self.offs.same(*src, l) {
                    mask |= LEFT;
                } else if self.offs.same(*src, r) {
                    mask |= RIGHT;
                } else {
                    bad = true;
                }
            }
        });
        if bad {
            return internal("a column of ПО outside both inputs");
        }
        Ok(mask)
    }

    fn sought_slice(&self, r: &Rel, on: &Expr) -> Option<SrcId> {
        let Rel::Slice(v) = r else {
            return None;
        };
        let fields = &self.schema.table(v.table).fields;
        let first = fields.iter().position(|f| f.role == FieldRole::Dimension)?;
        let is_first = |e: &Expr| {
            matches!(e.kind, ExprKind::Col { src, col: ColSel::Field(f) }
                if src == v.src && usize::from(f.0) == first)
        };
        conjuncts(on)
            .into_iter()
            .any(|c| {
                matches!(&c.kind, ExprKind::Compare(CmpOp::Eq, a, b) if is_first(a) || is_first(b))
            })
            .then_some(v.src)
    }

    fn join(&mut self, kind: JoinKind, l: &Rel, r: &Rel, on: &Expr) -> R<Row> {
        let sought = match kind {
            JoinKind::Left => self.sought_slice(r, on),
            JoinKind::Right => self.sought_slice(l, on),
            _ => None,
        };
        let outer = std::mem::replace(&mut self.slice_sought, sought);
        let rows = self.rel(l).and_then(|lr| Ok((lr, self.rel(r)?)));
        self.slice_sought = outer;
        let (mut lr, mut rr) = rows?;
        let (Some(lrep), Some(rrep)) = (lr.rep, rr.rep) else {
            return internal("a join input without a source");
        };
        let mut derefs: Vec<&Expr> = Vec::new();
        crate::ir::visit_expr_in_place(on, false, &mut |x| {
            if matches!(x.kind, ExprKind::Deref { .. }) {
                derefs.push(x);
            }
        });
        let mut cross: Vec<&Expr> = Vec::new();
        for d in derefs {
            let ExprKind::Deref { base, steps } = &d.kind else {
                continue;
            };
            let side = self.side_mask(base, lrep, rrep)?;
            if side == LEFT | RIGHT {
                if kind == JoinKind::Left
                    && self.prepare_case_on(base, steps, [(l, &mut lr), (r, &mut rr)])?
                {
                    continue;
                }
                if kind != JoinKind::Inner {
                    return later("разыменование выражения из двух источников в ПО", "Q3");
                }
                cross.push(d);
                continue;
            }
            let row = if side == RIGHT { &mut rr } else { &mut lr };
            self.deref_chain(row, base, steps)?;
        }
        let (keep, post): (Vec<&Expr>, Vec<&Expr>) = if cross.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            conjuncts(on).into_iter().partition(|c| {
                let mut hit = false;
                visit_expr(c, false, &mut |x, _| {
                    hit |= cross.iter().any(|d| std::ptr::eq(*d, x));
                });
                !hit
            })
        };
        self.frozen = true;
        let res = if cross.is_empty() {
            self.join_fixed(kind, on, lr, rr, lrep, rrep)
        } else {
            let rest = Expr {
                kind: match keep.as_slice() {
                    [] => ExprKind::Lit(QValue::Bool(true)),
                    [one] => one.kind.clone(),
                    many => ExprKind::And(many.iter().map(|c| (*c).clone()).collect()),
                },
                ty: on.ty.clone(),
            };
            self.join_fixed(kind, &rest, lr, rr, lrep, rrep)
        };
        self.frozen = false;
        let mut row = res?;
        if cross.is_empty() {
            return Ok(row);
        }
        for d in &cross {
            if let ExprKind::Deref { base, steps } = &d.kind {
                self.deref_chain(&mut row, base, steps)?;
            }
        }
        let mut ps = Vec::with_capacity(post.len());
        for c in post {
            ps.push(self.condition(c, &mut row)?);
        }
        let pred = if ps.len() == 1 {
            ps.pop().unwrap_or_else(true_lit)
        } else {
            PExpr::And(ps)
        };
        row.rel = RelL::Filter {
            input: row.take(),
            pred,
        };
        Ok(row)
    }

    fn join_fixed(
        &mut self,
        kind: JoinKind,
        on: &Expr,
        lr: Row,
        rr: Row,
        lrep: SrcId,
        rrep: SrcId,
    ) -> R<Row> {
        let (mut lr, mut rr) = (lr, rr);
        let mut raw: Vec<(PExpr, PExpr)> = Vec::new();
        for c in conjuncts(on) {
            let ExprKind::Compare(CmpOp::Eq, a, b) = &c.kind else {
                continue;
            };
            if has_in_query(a) || has_in_query(b) {
                continue;
            }
            let (ma, mb) = (
                self.side_mask(a, lrep, rrep)?,
                self.side_mask(b, lrep, rrep)?,
            );
            if ma == LEFT && mb == RIGHT {
                raw.push((self.expr(a, &mut lr)?, self.expr(b, &mut rr)?));
            } else if ma == RIGHT && mb == LEFT {
                raw.push((self.expr(b, &mut lr)?, self.expr(a, &mut rr)?));
            }
        }
        let swap = kind == JoinKind::Right;
        let root = self.offs.merge(lrep, lr.width, rrep, rr.width, !swap);
        let width = lr.width + rr.width;
        let (first, second, eq) = if swap {
            (rr, lr, raw.into_iter().map(|(a, b)| (b, a)).collect())
        } else {
            (lr, rr, raw)
        };
        let mut row = Row {
            signal: None,
            rel: RelL::Empty,
            width,
            rep: Some(root),
            keys: None,
        };
        let on = self.condition(on, &mut row)?;
        let joined_signal = if first.signal.is_some() || second.signal.is_some() {
            let a = first.signal_expr();
            let b = second
                .signal
                .map(|i| p16(i64::from(i) + first.width as i64).map(super::security::neutral))
                .transpose()?
                .unwrap_or(PExpr::Lit(QValue::Bool(true)));
            Some(PExpr::And(vec![a, b]))
        } else {
            None
        };
        let (mut first, mut second) = (first, second);
        row.rel = RelL::Join {
            kind: if swap { JoinKind::Left } else { kind },
            l: first.take(),
            r: second.take(),
            on,
            eq,
            by_id: false,
        };
        if let Some(signal) = joined_signal {
            row.append_signal(signal)?;
        }
        Ok(row)
    }

    fn filter(&mut self, input: &Rel, pred: &Expr) -> R<Row> {
        let row = self.rel(input)?;
        self.filter_row(row, pred)
    }

    pub(super) fn filter_row(&mut self, mut row: Row, pred: &Expr) -> R<Row> {
        let mut plain: Vec<&Expr> = Vec::new();
        let mut semis: Vec<(Semi<'_>, Vec<HierTable>)> = Vec::new();
        for c in conjuncts(pred) {
            match as_semi(c) {
                Some(s) => {
                    let tables = match s.src {
                        SemiSrc::Query(_) => Vec::new(),
                        _ => self.hier_tables(s.l),
                    };
                    match s.src {
                        SemiSrc::HierList(_) if tables.is_empty() => plain.push(c),
                        SemiSrc::HierList(_) if s.not && s.l.iter().any(|x| x.ty.null) => {
                            plain.push(c);
                        }
                        SemiSrc::HierQuery(q) if tables.is_empty() => semis.push((
                            Semi {
                                src: SemiSrc::Query(q),
                                ..s
                            },
                            tables,
                        )),
                        _ => semis.push((s, tables)),
                    }
                }
                None => plain.push(c),
            }
        }
        if !plain.is_empty() {
            let mut ps = Vec::with_capacity(plain.len());
            for c in plain {
                ps.push(self.condition(c, &mut row)?);
            }
            let pred = if ps.len() == 1 {
                ps.pop().unwrap_or_else(true_lit)
            } else {
                PExpr::And(ps)
            };
            row.rel = RelL::Filter {
                input: row.take(),
                pred,
            };
        }
        for (s, tables) in semis {
            let l = self.exprs(s.l, &mut row)?;
            let (q, correlated) = match s.src {
                SemiSrc::Query(q) => {
                    self.list_of_values = one_plain_value(s.l, q);
                    self.semi_query(q, true)?
                }
                SemiSrc::HierQuery(q) => {
                    let (q, correlated) = self.semi_query(q, true)?;
                    let seeds = HierSeeds::Rel(Box::new(q));
                    (self.closure(tables, seeds), correlated)
                }
                SemiSrc::HierList(rhs) => {
                    let seeds = self.hier_values(rhs, &mut row)?;
                    (self.closure(tables, seeds), false)
                }
            };
            self.added += 1;
            row.rel = RelL::SemiJoin {
                input: row.take(),
                l,
                q: Box::new(q),
                not: s.not,
                correlated,
            };
        }
        Ok(row)
    }
}

impl Lower<'_> {
    fn top_over_registers(&mut self, input: &Rel) -> R<Option<SrcId>> {
        self.records_in_known_order(input, Rows::First)?;
        let mut tables = Vec::new();
        unordered_registers(input, &mut tables);
        for v in tables {
            let by_periods = !matches!(v.periodicity, Periodicity::Absent | Periodicity::Auto);
            if (by_periods || read_by_dimensions(v, self)) && self.accounting_order_unknown(v)? {
                return Err(super::accounting_balance::balance_later(
                    "Q6a-AccountingTopUnordered: ПЕРВЫЕ без порядка над остатками регистра бухгалтерии",
                ));
            }
        }
        if !unordered_balance_rows(input, self) {
            return Ok(None);
        }
        let index_order = balance_top_in_index_order(input);
        if index_order.is_none() {
            return later(
                "Q5c-BalanceTopUnordered: ПЕРВЫЕ без порядка над Остатки",
                "Q5d",
            );
        }
        Ok(index_order)
    }

    pub(super) fn expr_query(&mut self, q: &Rel, membership: bool) -> R<(RelL, bool)> {
        let frozen = std::mem::replace(&mut self.frozen, false);
        let outer_log = self.chain_log.replace(Vec::new());
        let res = self.semi_query(q, membership);
        let log = std::mem::replace(&mut self.chain_log, outer_log).unwrap_or_default();
        for (node, old) in log.into_iter().rev() {
            match old {
                Some(c) => {
                    self.chains.insert(node, c);
                }
                None => {
                    self.chains.remove(&node);
                }
            }
        }
        self.frozen = frozen;
        res
    }

    pub(super) fn semi_query(&mut self, q: &Rel, membership: bool) -> R<(RelL, bool)> {
        self.level += 1;
        self.min_ref.push(self.level);
        let outer_decs = self.agg_decs.clone();
        self.inner += 1;
        let outer_membership = std::mem::replace(&mut self.membership, membership);
        let q = self.rel(q);
        self.membership = outer_membership;
        self.inner -= 1;
        self.agg_decs = outer_decs;
        let correlated = self.min_ref.pop().is_some_and(|m| m < self.level);
        self.level -= 1;
        let q = q?;
        let signal = q.signal;
        let width = p16(q.width as i64)?;
        let mut q = q.checked();
        if let Some(signal) = signal {
            q.rel = RelL::Project {
                input: q.take(),
                exprs: (0..width)
                    .filter(|i| *i != signal)
                    .map(PExpr::Col)
                    .collect(),
            };
        }
        Ok((q.rel, correlated))
    }

    pub(super) fn closure(&self, tables: Vec<HierTable>, seeds: HierSeeds) -> RelL {
        let policies = (self.hier_policies.iter())
            .filter(|p| tables.iter().any(|t| t.table == p.table))
            .cloned()
            .collect();
        RelL::HierarchyClosure {
            tables,
            seeds,
            policies,
        }
    }

    pub(super) fn hier_tables(&self, l: &[Expr]) -> Vec<HierTable> {
        let mut out: Vec<HierTable> = Vec::new();
        for atom in l.iter().flat_map(|x| x.ty.refs.iter()) {
            let Some(qt) = self.schema.hierarchical_table(*atom) else {
                continue;
            };
            let (Some(number), Some(table)) =
                (self.storage.ref_number(*atom), self.storage.table(qt))
            else {
                continue;
            };
            if self.schema.is_unstored(qt) || out.iter().any(|t| t.number == number) {
                continue;
            }
            let Some(info) = self.map.try_table(table) else {
                continue;
            };
            if let (Some(id), Some(parent)) = (
                info.field_by_std(StdField::Id),
                info.field_by_std(StdField::ParentId),
            ) {
                out.push(HierTable {
                    number,
                    table,
                    id,
                    parent,
                });
            }
        }
        out
    }
}

fn has_in_query(e: &Expr) -> bool {
    let mut hit = false;
    visit_expr(e, false, &mut |x, _| {
        hit |= matches!(x.kind, ExprKind::InQuery { .. });
    });
    hit
}

fn conjuncts(e: &Expr) -> Vec<&Expr> {
    let mut out = Vec::new();
    let mut stack = vec![e];
    while let Some(x) = stack.pop() {
        match &x.kind {
            ExprKind::And(v) => stack.extend(v.iter().rev()),
            _ => out.push(x),
        }
    }
    out
}

fn as_semi(mut e: &Expr) -> Option<Semi<'_>> {
    let mut flip = false;
    loop {
        match &e.kind {
            ExprKind::Not(x) => {
                flip = !flip;
                e = x;
            }
            ExprKind::InQuery {
                l,
                not,
                hierarchy,
                q,
            } => {
                return Some(Semi {
                    l,
                    not: *not != flip,
                    src: if *hierarchy {
                        SemiSrc::HierQuery(q)
                    } else {
                        SemiSrc::Query(q)
                    },
                });
            }
            ExprKind::InList {
                l,
                not,
                hierarchy: true,
                rhs,
            } => {
                return Some(Semi {
                    l,
                    not: *not != flip,
                    src: SemiSrc::HierList(rhs),
                });
            }
            _ => return None,
        }
    }
}
