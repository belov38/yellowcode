use std::collections::HashMap;
use std::sync::Arc;

use super::{Builder, R, SortMeta, internal, later};
use crate::ir::balances::{self, BalancePart, Place, Plan};
use crate::ir::{ColSel, Expr, ExprKind, SrcKind};
use crate::schema::{FieldRole, QFieldId, QTableId, StdRole, TableKind};
use crate::tir::{self, ControlPoint, Query, TExpr, TKind, TotalsHierarchy};
use crate::totals::{
    AggArg, AggFunc, AggSpec, ArithOp, BalanceAgg, Balances, DependentS, HierDepS, HierS,
    HierarchyMode, KeySource, Net, NetKind, OrderKey, PeriodsS, PointS, StoredKind, TotalsExpr,
    TotalsS,
};
use crate::types::QType;
use crate::{QValue, QuerySchema};
use query_syntax::ast::{BinOp, CmpOp};
use query_syntax::{Func, ScriptVariant, Span};

fn hit_spans(t: &tir::Totals) -> HashMap<(u32, u32), usize> {
    t.hits
        .iter()
        .map(|(c, sp)| ((sp.start, sp.end), *c))
        .collect()
}

fn span_key(s: Span) -> (u32, u32) {
    (s.start, s.end)
}

struct HitIntervals {
    starts: Vec<u32>,
    suffix_ends: Vec<u32>,
}

impl HitIntervals {
    fn new(hits: &HashMap<(u32, u32), usize>) -> Self {
        let mut spans: Vec<_> = hits.keys().copied().collect();
        spans.sort_unstable();
        let starts = spans.iter().map(|span| span.0).collect();
        let mut suffix_ends: Vec<_> = spans.iter().map(|span| span.1).collect();
        let mut min = u32::MAX;
        for end in suffix_ends.iter_mut().rev() {
            min = min.min(*end);
            *end = min;
        }
        Self {
            starts,
            suffix_ends,
        }
    }

    fn contains(&self, start: u32, end: u32) -> bool {
        if start > end {
            return false;
        }
        let index = self.starts.partition_point(|value| *value < start);
        self.suffix_ends
            .get(index)
            .is_some_and(|value| *value <= end)
    }

    fn outside_argument(&self, expression: Span, argument: Span) -> bool {
        if argument.start < expression.start || argument.end > expression.end {
            return self.contains(expression.start, expression.end);
        }
        self.contains(expression.start, argument.start)
            || self.contains(argument.end, expression.end)
    }
}

fn number_or_null(ty: &QType) -> bool {
    ty.only_number() || (ty.null && ty.atom_count() == 0)
}

fn between_sources(select: &tir::Select, schema: &QuerySchema) -> Vec<Option<QTableId>> {
    let mut sources = Vec::new();
    let mut pending: Vec<_> = select.sources.iter().rev().collect();
    while let Some(source) = pending.pop() {
        let table = match &source.from {
            tir::From::Table { id, .. }
                if schema
                    .tables()
                    .get(id.0 as usize)
                    .is_some_and(|table| !matches!(table.kind, TableKind::Virtual(_))) =>
            {
                Some(*id)
            }
            _ => None,
        };
        sources.push(table);
        pending.extend(source.joins.iter().rev().map(|join| &join.right));
    }
    sources
}

fn between_dependency(e: &TExpr, sources: &[Option<QTableId>], schema: &QuerySchema) -> bool {
    let mut pending = vec![e];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            TKind::Param(_) | TKind::InQuery { .. } | TKind::Const(QValue::Undefined) => {
                return false;
            }
            TKind::Field {
                level,
                source,
                col,
                derefs,
            } => {
                let tir::Col::Field(field) = col else {
                    return false;
                };
                if *level != 0 || !derefs.is_empty() {
                    return false;
                }
                let Some(table) = sources.get(usize::from(*source)).copied().flatten() else {
                    return false;
                };
                let Some(field) = schema.field(table, *field) else {
                    return false;
                };
                if (field.ty.atom_count() == 0 && !field.ty.null)
                    || (number_or_null(&expression.ty) && !number_or_null(&field.ty))
                {
                    return false;
                }
            }
            _ => pending.extend(kids(expression)),
        }
    }
    true
}

struct TotalsContext {
    hits: HashMap<(u32, u32), usize>,
    intervals: HitIntervals,
    sources: Vec<Option<QTableId>>,
    columns: Vec<bool>,
    single_part: bool,
}

impl TotalsContext {
    fn new(q: &Query, hits: HashMap<(u32, u32), usize>, schema: &QuerySchema) -> Self {
        let sources = q
            .parts
            .first()
            .map(|select| between_sources(select, schema))
            .unwrap_or_default();
        let columns = q
            .parts
            .first()
            .map(|select| {
                select
                    .items
                    .iter()
                    .map(|item| {
                        number_or_null(&item.expr.ty)
                            && between_dependency(&item.expr, &sources, schema)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let intervals = HitIntervals::new(&hits);
        Self {
            hits,
            intervals,
            sources,
            columns,
            single_part: q.parts.len() == 1,
        }
    }

    fn constant(&self, e: &TExpr) -> bool {
        number_or_null(&e.ty)
            && matches!(e.kind, TKind::Const(QValue::Number(_) | QValue::Null))
            && !self.intervals.contains(e.span.start, e.span.end)
    }
}

pub(in crate::ir) fn kids(e: &TExpr) -> Vec<&TExpr> {
    let mut out = Vec::new();
    any_kid(e, &mut |x| {
        out.push(x);
        false
    });
    out
}

fn any_kid<'e>(e: &'e TExpr, f: &mut dyn FnMut(&'e TExpr) -> bool) -> bool {
    match &e.kind {
        TKind::Const(_)
        | TKind::Value(_)
        | TKind::Param(_)
        | TKind::Field { .. }
        | TKind::Unit(_) => false,
        TKind::Neg(x) | TKind::Not(x) => f(x),
        TKind::Arith { first, steps } => f(first) || steps.iter().any(|s| f(&s.rhs)),
        TKind::And(v) | TKind::Or(v) => v.iter().any(f),
        TKind::Compare(_, l, r) => f(l) || f(r),
        TKind::InList { l, rhs, .. } => l.iter().chain(rhs.iter()).any(f),
        TKind::InQuery { l, .. } => l.iter().any(f),
        TKind::Between { l, lo, hi, .. } => f(l) || f(lo) || f(hi),
        TKind::IsNull { l, .. } | TKind::Refs { l, .. } => f(l),
        TKind::Like { l, pattern, .. } => f(l) || f(pattern),
        TKind::Case {
            operand,
            whens,
            else_,
        } => {
            operand.as_deref().is_some_and(&mut *f)
                || whens.iter().any(|(a, b)| f(a) || f(b))
                || else_.as_deref().is_some_and(f)
        }
        TKind::Cast { e, .. } => f(e),
        TKind::Func { args, .. } => args.iter().any(f),
        TKind::Agg { arg, .. } => arg.as_deref().is_some_and(f),
    }
}

pub(super) fn has_field(e: &TExpr) -> bool {
    matches!(e.kind, TKind::Field { .. } | TKind::InQuery { .. }) || any_kid(e, &mut has_field)
}

fn agg_args<'a>(e: &'a TExpr, hits: &HashMap<(u32, u32), usize>, out: &mut Vec<&'a TExpr>) {
    let mut stack = vec![e];
    while let Some(x) = stack.pop() {
        if let TKind::Agg { arg, .. } = &x.kind {
            if let Some(a) = arg
                && !hits.contains_key(&span_key(a.span))
                && has_field(a)
            {
                out.push(a);
            }
            continue;
        }
        stack.extend(kids(x));
    }
}

fn agg_func(f: Func) -> Option<AggFunc> {
    Some(match f {
        Func::Sum => AggFunc::Sum,
        Func::Avg => AggFunc::Avg,
        Func::Count => AggFunc::Count,
        Func::Min => AggFunc::Min,
        Func::Max => AggFunc::Max,
        _ => return None,
    })
}

fn arith_op(op: BinOp) -> R<ArithOp> {
    Ok(match op {
        BinOp::Add => ArithOp::Add,
        BinOp::Sub => ArithOp::Sub,
        BinOp::Mul => ArithOp::Mul,
        BinOp::Div => ArithOp::Div,
        _ => return internal("a logical operator in an arithmetic chain"),
    })
}

fn entity_tables(select: &tir::Select, schema: &QuerySchema) -> Vec<Option<QTableId>> {
    let mut sources = Vec::new();
    let mut pending: Vec<_> = select.sources.iter().rev().collect();
    while let Some(source) = pending.pop() {
        let table = match &source.from {
            tir::From::Table { id, .. } => {
                let info = schema.table(*id);
                (matches!(info.kind, TableKind::Object(_)) && info.reference.is_some())
                    .then_some(*id)
            }
            _ => None,
        };
        sources.push(table);
        pending.extend(source.joins.iter().rev().map(|join| &join.right));
    }
    sources
}

struct PointOrigin<'a> {
    source: u16,
    col: tir::Col,
    derefs: &'a [tir::Deref],
    entity_table: Option<QTableId>,
}

fn deref_step_eq(a: &tir::Deref, b: &tir::Deref) -> bool {
    a.targets == b.targets
        && (!a.targets.is_empty() || bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(&b.name))
}

fn field_depends_on(
    level: u16,
    source: u16,
    col: tir::Col,
    derefs: &[tir::Deref],
    origin: &PointOrigin<'_>,
) -> bool {
    if level != 0 || source != origin.source {
        return false;
    }
    if col == origin.col
        && derefs.len() >= origin.derefs.len()
        && origin
            .derefs
            .iter()
            .zip(derefs)
            .all(|(a, b)| deref_step_eq(a, b))
    {
        return true;
    }
    origin.entity_table.is_some()
}

fn expr_depends_on(expr: &TExpr, origin: &PointOrigin<'_>) -> bool {
    let mut has_leaf = false;
    let mut stack = vec![expr];
    while let Some(cur) = stack.pop() {
        match &cur.kind {
            TKind::InQuery { .. } | TKind::Agg { .. } => return false,
            TKind::Cast { e, derefs, .. } => {
                if !derefs.is_empty() {
                    return false;
                }
                stack.push(e);
            }
            TKind::Field {
                level,
                source,
                col,
                derefs,
            } => {
                if !field_depends_on(*level, *source, *col, derefs, origin) {
                    return false;
                }
                has_leaf = true;
            }
            _ => stack.extend(kids(cur)),
        }
    }
    has_leaf
}

fn hier_dep_for_field(
    expr: &TExpr,
    origin: &PointOrigin<'_>,
    schema: &QuerySchema,
) -> Option<HierDepS> {
    let TKind::Field {
        level: 0,
        source,
        col,
        derefs,
    } = &expr.kind
    else {
        return None;
    };
    if *source != origin.source {
        return None;
    }
    if *col == origin.col
        && derefs.len() >= origin.derefs.len()
        && origin
            .derefs
            .iter()
            .zip(derefs)
            .all(|(a, b)| deref_step_eq(a, b))
    {
        let tail = derefs.get(origin.derefs.len()..).unwrap_or(&[]);
        let steps_slice = if let Some((last, head)) = tail.split_last()
            && !last.targets.is_empty()
            && last
                .targets
                .iter()
                .all(|(t, f)| schema.is_presentation_field(*t, *f))
        {
            head
        } else {
            tail
        };
        if steps_slice.is_empty() {
            return Some(HierDepS::SelfRef);
        }
        return Some(HierDepS::Chain(
            steps_slice.iter().map(|d| d.targets.clone()).collect(),
        ));
    }
    let entity_tid = origin.entity_table?;
    let tir::Col::Field(fid) = col else {
        return None;
    };
    if derefs.is_empty() {
        if schema.is_presentation_field(entity_tid, *fid)
            || schema
                .field(entity_tid, *fid)
                .is_some_and(|fld| fld.role == FieldRole::Std(StdRole::Ref))
        {
            return Some(HierDepS::SelfRef);
        }
        return Some(HierDepS::Chain(vec![vec![(entity_tid, *fid)]]));
    }
    let tail_slice = if let Some((last, head)) = derefs.split_last()
        && !last.targets.is_empty()
        && last
            .targets
            .iter()
            .all(|(t, f)| schema.is_presentation_field(*t, *f))
    {
        head
    } else {
        derefs.as_slice()
    };
    let mut steps: Vec<Vec<(QTableId, QFieldId)>> = Vec::with_capacity(1 + tail_slice.len());
    steps.push(vec![(entity_tid, *fid)]);
    for d in tail_slice {
        steps.push(d.targets.clone());
    }
    Some(HierDepS::Chain(steps))
}

fn hier_dep_for_item(
    expr: &TExpr,
    is_present: bool,
    origin: &PointOrigin<'_>,
    schema: &QuerySchema,
) -> Option<HierDepS> {
    if let TKind::Func {
        f: Func::Presentation | Func::RefPresentation,
        args,
    } = &expr.kind
    {
        if !is_present {
            return None;
        }
        let [arg] = args.as_slice() else {
            return None;
        };
        if arg.ty.refs.is_empty() {
            return None;
        }
        return hier_dep_for_field(arg, origin, schema);
    }
    hier_dep_for_field(expr, origin, schema)
}

fn deref_key(key: &Expr, base: &Expr) -> Option<(Vec<(QTableId, crate::schema::QFieldId)>, bool)> {
    let (inner, not) = match &key.kind {
        ExprKind::Not(x) => (x.as_ref(), true),
        _ => (key, false),
    };
    match &inner.kind {
        ExprKind::Deref { base: b, steps } if b.as_ref() == base && steps.len() == 1 => {
            steps.first().map(|d| (d.targets.clone(), not))
        }
        _ => None,
    }
}

impl<'a> Builder<'a> {
    fn is_presentation_column(&self, c: u16) -> bool {
        self.present.contains(&c) || self.present_inline.contains(&c)
    }

    pub(super) fn totals_prepare(&mut self, q: &'a Query, t: &'a tir::Totals) -> R<()> {
        let hits = hit_spans(t);
        let mut extra: Vec<&'a TExpr> = Vec::new();
        let items = q.parts.first().map(|s| s.items.as_slice()).unwrap_or(&[]);
        for p in &t.points {
            if let ControlPoint::Field(f) = p
                && tir::totals_point_column(f, items).is_none()
            {
                extra.push(&f.expr);
            }
        }
        for (e, _) in &t.items {
            agg_args(e, &hits, &mut extra);
        }
        if q.parts.len() > 1 && !extra.is_empty() {
            return later("ИТОГИ по выражению вне выборки объединения", "Q4");
        }
        if let Some(plan) = self.balances {
            extra.extend(&plan.hidden);
        }
        self.totals_extra = extra;
        self.totals_extra_cols.clear();
        self.totals_extra_built.clear();
        self.root_sort.clear();
        self.totals_open = true;
        Ok(())
    }

    pub(super) fn totals_hidden(&self) -> Vec<&'a TExpr> {
        let of = |plan: &'a Plan| plan.parts.get(self.root_part.checked_sub(1)?);
        match self.balances.and_then(of) {
            Some(hidden) => hidden.iter().collect(),
            None => self.totals_extra.clone(),
        }
    }

    fn extra_col(&self, e: &TExpr) -> R<usize> {
        let at = self
            .totals_extra
            .iter()
            .position(|x| std::ptr::eq(*x, e))
            .and_then(|i| self.totals_extra_cols.get(i));
        match at {
            Some(c) => Ok(usize::from(*c)),
            None => internal("a hidden column of the totals was not built"),
        }
    }

    fn extra_built(&self, e: &TExpr) -> Option<&Expr> {
        self.totals_extra
            .iter()
            .position(|x| std::ptr::eq(*x, e))
            .and_then(|i| self.totals_extra_built.get(i))
    }

    fn hidden_point_name(&self, e: &TExpr) -> String {
        if let TKind::Field { derefs, .. } = &e.kind
            && let Some(d) = derefs.last()
        {
            return d.name.clone();
        }
        if let Some(Expr {
            kind:
                ExprKind::Col {
                    src,
                    col: ColSel::Field(f),
                },
            ..
        }) = self.extra_built(e)
            && let Some(SrcKind::Table(t)) = self.sources.get(src.0 as usize).map(|s| &s.kind)
            && let Some(field) = self.schema.table(*t).fields.get(usize::from(f.0))
        {
            return match self.schema.script() {
                ScriptVariant::Russian => field.name_ru.clone(),
                ScriptVariant::English => field.name_en.clone(),
            };
        }
        String::new()
    }

    pub(super) fn totals_finish(
        &mut self,
        q: &'a Query,
        t: &'a tir::Totals,
        _types: &[crate::types::QType],
    ) -> R<TotalsS> {
        let Some(first) = q.parts.first() else {
            return internal("a query without parts");
        };
        let width = first.items.len();
        let hits = hit_spans(t);
        let entities = entity_tables(first, self.schema);
        let mut points: Vec<PointS> = Vec::with_capacity(t.points.len());
        let mut point_exprs: Vec<Option<&'a TExpr>> = Vec::with_capacity(t.points.len());
        let mut point_origins: Vec<Option<PointOrigin<'a>>> = Vec::with_capacity(t.points.len());
        let mut seen: HashMap<String, usize> = HashMap::new();
        for p in &t.points {
            let ControlPoint::Field(f) = p else {
                points.push(PointS {
                    name: "ОБЩИЕ".to_string(),
                    column: None,
                    hierarchy: HierarchyMode::No,
                    periods: None,
                    hier: Vec::new(),
                    dependent: Vec::new(),
                    skip_null: false,
                });
                point_exprs.push(None);
                point_origins.push(None);
                continue;
            };
            let selected = tir::totals_point_column(f, &first.items);
            let column = match selected {
                Some(c) => {
                    if u16::try_from(c).is_ok_and(|c| self.is_presentation_column(c)) {
                        return later("ИТОГИ по колонке представления", "Q4");
                    }
                    c
                }
                None => self.extra_col(&f.expr)?,
            };
            let base = match (&f.alias, selected) {
                (Some(a), _) => a.clone(),
                (None, Some(_)) if q.parts.len() > 1 && f.col.is_none() => String::new(),
                (None, Some(c)) => self.col_names.get(c).cloned().unwrap_or_default(),
                (None, None) => self.hidden_point_name(&f.expr),
            };
            let n = seen.entry(bsl_prim::fold_name(&base)).or_insert(0);
            let name = if *n == 0 {
                base.clone()
            } else {
                format!("{base}{n}")
            };
            *n += 1;
            let source = match selected {
                Some(c) => first.items.get(c).map(|i| &i.expr),
                None => Some(&f.expr),
            };
            let origin = match source.map(|e| &e.kind) {
                Some(TKind::Field {
                    level: 0,
                    source,
                    col,
                    derefs,
                }) => {
                    let entity_table = if derefs.is_empty()
                        && let tir::Col::Field(fid) = col
                        && let Some(tid) = entities.get(usize::from(*source)).copied().flatten()
                        && self
                            .schema
                            .field(tid, *fid)
                            .is_some_and(|fld| fld.role == FieldRole::Std(StdRole::Ref))
                    {
                        Some(tid)
                    } else {
                        None
                    };
                    Some(PointOrigin {
                        source: *source,
                        col: *col,
                        derefs,
                        entity_table,
                    })
                }
                _ => None,
            };
            let is_field = source.is_some_and(|e| matches!(e.kind, TKind::Field { .. }));
            let hierarchy = match f.hierarchy {
                TotalsHierarchy::Only if !is_field && q.parts.len() == 1 => HierarchyMode::Only,
                _ if !is_field => HierarchyMode::No,
                TotalsHierarchy::No => HierarchyMode::No,
                TotalsHierarchy::All => HierarchyMode::All,
                TotalsHierarchy::Only => HierarchyMode::Only,
            };
            let mut hier: Vec<HierS> = Vec::new();
            if hierarchy != HierarchyMode::No && is_field {
                for atom in &f.expr.ty.refs {
                    if let Some(table) = self.schema.hierarchical_table(*atom)
                        && !hier.iter().any(|h| h.table == table)
                    {
                        self.touch(table);
                        hier.push(HierS {
                            table,
                            atom: *atom,
                            keys: Vec::new(),
                        });
                    }
                }
            }
            let periods = match &f.periods {
                Some(per) => Some(PeriodsS {
                    unit: per.unit,
                    begin: match &per.begin {
                        Some(e) => Some(self.expr(e)?),
                        None => None,
                    },
                    end: match &per.end {
                        Some(e) => Some(self.expr(e)?),
                        None => None,
                    },
                }),
                None => None,
            };
            points.push(PointS {
                name,
                column: Some(column),
                hierarchy,
                periods,
                hier,
                dependent: Vec::new(),
                skip_null: false,
            });
            point_exprs.push(Some(&f.expr));
            point_origins.push(origin);
        }
        for (point, skip) in points
            .iter_mut()
            .zip(balances::skipped_nulls(q, self.schema))
        {
            point.skip_null = skip && point.hierarchy != HierarchyMode::Only;
        }
        let united = q.parts.len() > 1;
        let mut dep_tables: Vec<QTableId> = Vec::new();
        for (c, item) in first.items.iter().enumerate() {
            if item.nested.is_some() {
                continue;
            }
            let is_present = u16::try_from(c).is_ok_and(|col| self.is_presentation_column(col));
            let mut set = false;
            let mut hierarchical = false;
            for (p_idx, point) in points.iter_mut().enumerate() {
                if point.column == Some(c) {
                    set = true;
                    hierarchical |= point.hierarchy != HierarchyMode::No;
                    continue;
                }
                let Some(origin) = point_origins.get(p_idx).and_then(Option::as_ref) else {
                    continue;
                };
                if !expr_depends_on(&item.expr, origin) {
                    continue;
                }
                hierarchical |= point.hierarchy != HierarchyMode::No;
                if set && !hierarchical && !united {
                    continue;
                }
                set = true;
                let hier = if point.hierarchy != HierarchyMode::No {
                    let h = hier_dep_for_item(&item.expr, is_present, origin, self.schema);
                    if let Some(HierDepS::Chain(steps)) = &h {
                        for step in steps {
                            for &(table, _) in step {
                                dep_tables.push(table);
                            }
                        }
                    }
                    h
                } else {
                    None
                };
                point.dependent.push(DependentS {
                    column: c,
                    hier,
                    by_value: united,
                });
            }
        }
        for table in dep_tables {
            self.touch(table);
        }
        let context = TotalsContext::new(q, hits, self.schema);
        let mut aggs: Vec<AggSpec> = Vec::new();
        let mut items = Vec::with_capacity(t.items.len());
        for (e, col) in &t.items {
            let x = self.totals_expr(e, &context, &mut aggs)?;
            items.push((x, *col));
        }
        if t.items.is_empty() {
            let planned = |column: usize| {
                self.balances.is_some_and(|plan| {
                    plan.arguments.iter().any(|a| a.column == Some(column))
                        || plan
                            .nets
                            .iter()
                            .any(|n| n.debit == column || n.credit == column)
                        || plan
                            .partners
                            .iter()
                            .any(|(from, to)| *from == column || *to == column)
                })
            };
            let special = super::kept::special_balances(q, self.schema);
            if !special.into_iter().all(planned) {
                return later(
                    "ИТОГИ без списка по остаткам за периоды или по остаткам Дт и Кт",
                    "Q4",
                );
            }
            for (c, item) in first.items.iter().enumerate() {
                let TKind::Agg {
                    f,
                    distinct,
                    nested: false,
                    ..
                } = &item.expr.kind
                else {
                    continue;
                };
                let Some(f) = agg_func(*f) else {
                    return later("ИТОГИ: агрегатная функция", "Q4");
                };
                if matches!(f, AggFunc::Min | AggFunc::Max)
                    && u16::try_from(c).is_ok_and(|c| self.is_presentation_column(c))
                {
                    return later("ИТОГИ: МИНИМУМ/МАКСИМУМ представления", "Q4");
                }
                aggs.push(AggSpec {
                    f,
                    distinct: *distinct,
                    arg: AggArg::Column(c),
                });
                items.push((TotalsExpr::Agg(aggs.len() - 1), c));
            }
        }
        let balances = match self.balances {
            Some(plan) => Some(Arc::new(
                self.totals_balances(plan, t, &points, &mut aggs, &mut items)?,
            )),
            None => None,
        };
        let items_of = q.parts.iter().flat_map(|part| &part.items);
        let type_keys = (items_of.map(|item| &item.expr))
            .chain(q.order.iter().map(|k| &k.expr))
            .any(|e| e.ty.others.contains(&crate::Other::Type));
        let order = self.totals_order(q, &mut points, &point_exprs, width)?;
        Ok(TotalsS {
            width,
            points,
            aggs,
            items,
            order,
            type_keys,
            balances,
        })
    }

    fn totals_balances(
        &self,
        plan: &'a Plan,
        t: &'a tir::Totals,
        points: &[PointS],
        aggs: &mut Vec<AggSpec>,
        items: &mut Vec<(TotalsExpr, usize)>,
    ) -> R<Balances> {
        for &(from, to) in &plan.partners {
            let Some((e, _)) = items.iter().find(|(_, c)| *c == from) else {
                return internal("a pair of balances without a total");
            };
            let mut e = e.clone();
            e.for_each_agg(&mut |i| {
                if let Some(mut agg) = aggs.get(*i).cloned() {
                    if agg.arg == AggArg::Column(from) {
                        agg.arg = AggArg::Column(to);
                    }
                    aggs.push(agg);
                    *i = aggs.len() - 1;
                }
            });
            items.push((e, to));
        }
        let place = |p: &Place| match *p {
            Place::Item(c) => Ok(c),
            Place::Hidden(i) => match plan.hidden.get(i) {
                Some(e) => self.extra_col(e),
                None => internal("a hidden column of the balances"),
            },
            Place::Point(i) => match points.get(i).and_then(|p| p.column) {
                Some(c) => Ok(c),
                None => internal("a control point of the balances without a column"),
            },
        };
        let hits = hit_spans(t);
        let mut args: Vec<&TExpr> = Vec::new();
        for (e, _) in &t.items {
            agg_args(e, &hits, &mut args);
        }
        let mut found = Vec::new();
        for a in &plan.arguments {
            let columns = match a.column {
                Some(c) => vec![c],
                None => (args.iter().filter(|e| e.span == a.span))
                    .map(|e| self.extra_col(e))
                    .collect::<R<_>>()?,
            };
            let pair = a.pair.as_ref().map(place).transpose()?;
            for column in columns {
                for (agg, spec) in aggs.iter().enumerate() {
                    if spec.arg == AggArg::Column(column) {
                        found.push(BalanceAgg {
                            agg,
                            column,
                            opening: a.part == BalancePart::Opening,
                            pair,
                        });
                    }
                }
            }
        }
        let stored_kind = plan.hidden.iter().find_map(|e| match &e.kind {
            TKind::Field { derefs, .. } => match derefs.last()?.targets.as_slice() {
                &[(table, field)] => (self.schema.field(table, field)?.role
                    == FieldRole::Std(StdRole::Type))
                .then_some(StoredKind::Field(table, field)),
                _ => None,
            },
            _ => None,
        });
        let nets = (plan.nets.iter())
            .map(|n| {
                Ok(Net {
                    debit: n.debit,
                    credit: n.credit,
                    kind: match &n.kind {
                        balances::NetKind::Both => NetKind::Both,
                        balances::NetKind::Condition => NetKind::Condition,
                        balances::NetKind::First(kind) => NetKind::First(place(kind)?),
                        balances::NetKind::Point { kind, point } => NetKind::Account {
                            kind: place(kind)?,
                            account: match points.get(*point).and_then(|p| p.column) {
                                Some(c) => c,
                                None => {
                                    return internal("an account of the balances without a column");
                                }
                            },
                        },
                    },
                })
            })
            .collect::<R<_>>()?;
        Ok(Balances {
            keys: plan.keys.iter().map(place).collect::<R<_>>()?,
            periods: plan.periods.iter().map(place).collect::<R<_>>()?,
            aggs: found,
            nets,
            stored_kind,
            arranged: plan.arranged && !plan.periods.is_empty(),
        })
    }

    fn totals_order(
        &mut self,
        q: &'a Query,
        points: &mut [PointS],
        point_exprs: &[Option<&'a TExpr>],
        width: usize,
    ) -> R<Vec<OrderKey>> {
        if q.parts.len() > 1 {
            let mut keys = Vec::with_capacity(q.order.len());
            for k in &q.order {
                let Some(col) = k.col else {
                    return internal("an order key of a union outside the select list");
                };
                keys.push(OrderKey {
                    source: KeySource::Row(col),
                    desc: matches!(k.dir, query_syntax::ast::OrderDir::Desc),
                });
            }
            return Ok(keys);
        }
        let metas: Vec<SortMeta> = std::mem::take(&mut self.root_sort);
        for p in points.iter_mut() {
            for h in &mut p.hier {
                h.keys = vec![None; metas.len()];
            }
        }
        let mut keys = Vec::with_capacity(metas.len());
        for m in &metas {
            if m.col < width {
                keys.push(OrderKey {
                    source: KeySource::Row(m.col),
                    desc: m.desc,
                });
                continue;
            }
            let point = points
                .iter()
                .enumerate()
                .position(|(i, p)| match (m.base_col, p.column) {
                    (Some(bc), Some(pc)) if bc == pc && pc < width => true,
                    _ => point_exprs
                        .get(i)
                        .copied()
                        .flatten()
                        .and_then(|e| self.extra_built(e))
                        .is_some_and(|b| *b == m.base),
                });
            let source = match point {
                Some(p) if m.key == m.base => KeySource::Point {
                    column: m.col,
                    point: p,
                },
                Some(p) => {
                    if let Some((targets, not)) = deref_key(&m.key, &m.base)
                        && let Some(pt) = points.get_mut(p)
                    {
                        let k = keys.len();
                        for h in &mut pt.hier {
                            if let Some((_, f)) = targets.iter().find(|(t, _)| *t == h.table)
                                && let Some(slot) = h.keys.get_mut(k)
                            {
                                *slot = Some((*f, not));
                            }
                        }
                    }
                    KeySource::FirstRow {
                        column: m.col,
                        point: p,
                    }
                }
                None => KeySource::Null,
            };
            keys.push(OrderKey {
                source,
                desc: m.desc,
            });
        }
        Ok(keys)
    }

    fn between_left(&self, e: &TExpr, context: &TotalsContext) -> R<bool> {
        if !number_or_null(&e.ty) {
            return Ok(false);
        }
        if let Some(column) = context.hits.get(&span_key(e.span)) {
            return Ok(context.columns.get(*column).copied().unwrap_or(false));
        }
        if context.constant(e) {
            return Ok(true);
        }
        let TKind::Agg {
            f,
            arg,
            nested: false,
            ..
        } = &e.kind
        else {
            return Ok(false);
        };
        let Some(func) = agg_func(*f) else {
            return Ok(false);
        };
        let Some(argument) = arg else {
            return Ok(
                func == AggFunc::Count && !context.intervals.contains(e.span.start, e.span.end)
            );
        };
        if context.intervals.outside_argument(e.span, argument.span)
            || !between_dependency(argument, &context.sources, self.schema)
            || (func != AggFunc::Count && !number_or_null(&argument.ty))
        {
            return Ok(false);
        }
        if let Some(column) = context.hits.get(&span_key(argument.span)) {
            return Ok(!matches!(func, AggFunc::Min | AggFunc::Max)
                || !u16::try_from(*column)
                    .is_ok_and(|column| self.is_presentation_column(column)));
        }
        if has_field(argument) {
            let _ = self.extra_col(argument)?;
            if let Some(Expr {
                kind: ExprKind::Col { src, col },
                ..
            }) = self.extra_built(argument)
            {
                let (Some(source), ColSel::Field(field)) = (self.sources.get(src.0 as usize), col)
                else {
                    return Ok(false);
                };
                let SrcKind::Table(table) = &source.kind else {
                    return Ok(false);
                };
                if matches!(self.schema.table(*table).kind, TableKind::Virtual(_))
                    || self.schema.field(*table, *field).is_none()
                {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        Ok(matches!(argument.kind, TKind::Const(_))
            && !context
                .intervals
                .contains(argument.span.start, argument.span.end))
    }

    fn totals_expr(
        &mut self,
        e: &'a TExpr,
        context: &TotalsContext,
        aggs: &mut Vec<AggSpec>,
    ) -> R<TotalsExpr> {
        let hits = &context.hits;
        if let Some(c) = hits.get(&span_key(e.span)) {
            return Ok(TotalsExpr::Column(*c));
        }
        Ok(match &e.kind {
            TKind::Agg {
                f,
                distinct,
                arg,
                nested,
            } => {
                if *nested {
                    return later("ИТОГИ: агрегат по вложенной таблице", "Q4");
                }
                let Some(func) = agg_func(*f) else {
                    return later("ИТОГИ: агрегатная функция", "Q4");
                };
                let arg = match arg {
                    None => AggArg::Star,
                    Some(a) => match hits.get(&span_key(a.span)) {
                        Some(c) => {
                            if matches!(func, AggFunc::Min | AggFunc::Max)
                                && u16::try_from(*c).is_ok_and(|c| self.is_presentation_column(c))
                            {
                                return later("ИТОГИ: МИНИМУМ/МАКСИМУМ представления", "Q4");
                            }
                            AggArg::Column(*c)
                        }
                        None if has_field(a) => AggArg::Column(self.extra_col(a)?),
                        None => match &a.kind {
                            TKind::Const(v) => AggArg::Const(v.clone()),
                            _ => return later("ИТОГИ: агрегат выражения без полей", "Q4"),
                        },
                    },
                };
                aggs.push(AggSpec {
                    f: func,
                    distinct: *distinct,
                    arg,
                });
                TotalsExpr::Agg(aggs.len() - 1)
            }
            TKind::Const(v) => TotalsExpr::Const(v.clone()),
            TKind::Param(name) => TotalsExpr::Param(self.param(name)?),
            TKind::InList {
                l,
                not,
                hierarchy,
                rhs,
            } => {
                let [left] = l.as_slice() else {
                    return later("ИТОГИ: выражение итога", "Q4");
                };
                let Some((last, others)) = rhs.split_last() else {
                    return later("ИТОГИ: выражение итога", "Q4");
                };
                if *hierarchy
                    || !context.single_part
                    || !rhs.iter().all(|value| context.constant(value))
                    || !self.between_left(left, context)?
                {
                    return later("ИТОГИ: выражение итога", "Q4");
                }
                let left = self.totals_expr(left, context, aggs)?;
                let mut comparisons = Vec::with_capacity(rhs.len());
                for value in others {
                    comparisons.push(TotalsExpr::Cmp(
                        CmpOp::Eq,
                        Box::new(left.clone()),
                        Box::new(self.totals_expr(value, context, aggs)?),
                    ));
                }
                comparisons.push(TotalsExpr::Cmp(
                    CmpOp::Eq,
                    Box::new(left),
                    Box::new(self.totals_expr(last, context, aggs)?),
                ));
                let membership = TotalsExpr::Or(comparisons);
                if *not {
                    TotalsExpr::Not(Box::new(membership))
                } else {
                    membership
                }
            }
            TKind::Between { l, not, lo, hi } => {
                if !context.single_part
                    || !context.constant(lo)
                    || !context.constant(hi)
                    || !self.between_left(l, context)?
                {
                    return later("ИТОГИ: выражение итога", "Q4");
                }
                let left = self.totals_expr(l, context, aggs)?;
                let low = self.totals_expr(lo, context, aggs)?;
                let high = self.totals_expr(hi, context, aggs)?;
                let upper = left.clone();
                let range = TotalsExpr::And(vec![
                    TotalsExpr::Cmp(CmpOp::Ge, Box::new(left), Box::new(low)),
                    TotalsExpr::Cmp(CmpOp::Le, Box::new(upper), Box::new(high)),
                ]);
                if *not {
                    TotalsExpr::Not(Box::new(range))
                } else {
                    range
                }
            }
            TKind::Arith { first, steps } => {
                let mut acc = self.totals_expr(first, context, aggs)?;
                for s in steps {
                    let r = self.totals_expr(&s.rhs, context, aggs)?;
                    acc = TotalsExpr::Bin(arith_op(s.op)?, Box::new(acc), Box::new(r));
                }
                acc
            }
            TKind::Neg(x) => TotalsExpr::Neg(Box::new(self.totals_expr(x, context, aggs)?)),
            TKind::Not(x) => TotalsExpr::Not(Box::new(self.totals_expr(x, context, aggs)?)),
            TKind::And(v) => {
                let mut out = Vec::with_capacity(v.len());
                for x in v {
                    out.push(self.totals_expr(x, context, aggs)?);
                }
                TotalsExpr::And(out)
            }
            TKind::Or(v) => {
                let mut out = Vec::with_capacity(v.len());
                for x in v {
                    out.push(self.totals_expr(x, context, aggs)?);
                }
                TotalsExpr::Or(out)
            }
            TKind::Compare(_, l, r) if l.ty.kept_moment() && r.ty.kept_moment() => {
                return later("ИТОГИ: сравнение даты или момента", "Q4");
            }
            TKind::Compare(op, l, r) => TotalsExpr::Cmp(
                *op,
                Box::new(self.totals_expr(l, context, aggs)?),
                Box::new(self.totals_expr(r, context, aggs)?),
            ),
            TKind::Case {
                operand: None,
                whens,
                else_,
            } => {
                let mut out = Vec::with_capacity(whens.len());
                for (c, v) in whens {
                    out.push((
                        self.totals_expr(c, context, aggs)?,
                        self.totals_expr(v, context, aggs)?,
                    ));
                }
                let otherwise = match else_ {
                    Some(x) => Some(Box::new(self.totals_expr(x, context, aggs)?)),
                    None => None,
                };
                TotalsExpr::Case {
                    whens: out,
                    otherwise,
                }
            }
            TKind::Func {
                f: Func::IsNull,
                args,
            } if args.len() == 2 => {
                let (Some(a), Some(b)) = (args.first(), args.get(1)) else {
                    return internal("ЕСТЬNULL without two arguments");
                };
                TotalsExpr::IsNull(
                    Box::new(self.totals_expr(a, context, aggs)?),
                    Box::new(self.totals_expr(b, context, aggs)?),
                )
            }
            _ => return later("ИТОГИ: выражение итога", "Q4"),
        })
    }
}
