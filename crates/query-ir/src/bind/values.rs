use super::{BindCtx, Bound, PBound, ParamValue, ValueRows, ValueSet, ref_id};
use crate::exec_error::{ExecError, RuntimeError};
use crate::fold::{Folded, arith, neg};
use crate::host::PredefinedName;
use crate::ir::{AggCall, Expr, ExprKind, Rel, StmtS};
use crate::schema::{TableKind, ValuePath};
use crate::value::QValue;
use ibschema::storage::TableId;
use query_syntax::ast::BinOp;
use query_syntax::{MsgId, QueryError, with_deep_stack};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(super) fn resolve<'s>(
    stmt: &'s StmtS,
    ctx: &BindCtx<'_>,
    phase: super::PhaseContext<'_>,
) -> Result<Bound<'s>, ExecError> {
    let base_dims = resolve_base_dims(stmt, ctx)?;
    let (tables, constants) = storage_tables(stmt, ctx, phase)?;
    for t in &tables {
        ctx.host.touch_table(*t).map_err(ExecError::Host)?;
    }
    let usage = with_deep_stack(stmt.max_depth, || param_usage(stmt));
    let params = bind_params(stmt, ctx, &usage)?;
    let values = bind_values(stmt, ctx)?;
    with_deep_stack(stmt.max_depth, || fold_stmt(stmt, &params, &values))?;
    let has_separated_constant = stmt.tables.iter().any(|q| {
        let t = ctx.schema.table(*q);
        t.kind == TableKind::Object(mdschema::MdKind::Constant)
            && t.fields
                .iter()
                .any(|f| f.role == crate::schema::FieldRole::Common)
    });
    let constant_separators = if has_separated_constant {
        ctx.security.session.separators().map_err(ExecError::Host)?
    } else {
        Vec::new()
    };
    Ok(Bound {
        security: Default::default(),
        stmt,
        params,
        values,
        tables,
        constants,
        constant_separators,
        base_dims,
    })
}

fn base_arg_later() -> ExecError {
    ExecError::Later {
        what: "Q6d-CalculationBaseArguments",
        stage: "Q6d",
    }
}

fn decode_utf16_str(s: &crate::QStr) -> String {
    char::decode_utf16(s.0.iter().copied())
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn base_dims_compatible(a: &crate::QType, b: &crate::QType) -> bool {
    a == b
        || (a.only_number() && b.only_number())
        || (a.only_string() && b.only_string())
        || (a.only_date() && b.only_date())
        || (a.only_bool() && b.only_bool())
}

fn collect_base_views<'a>(rel: &'a Rel, out: &mut Vec<&'a crate::ir::RegisterVtS>) {
    match rel {
        Rel::RegisterVt(v) if v.kind == crate::VtKind::Base => out.push(v),
        Rel::Subquery { input, .. }
        | Rel::Filter { input, .. }
        | Rel::Aggregate { input, .. }
        | Rel::Project { input, .. }
        | Rel::Distinct(input)
        | Rel::Sort { input, .. }
        | Rel::Top { input, .. }
        | Rel::Hierarchy { input, .. } => collect_base_views(input, out),
        Rel::Join { l, r, .. } => {
            collect_base_views(l, out);
            collect_base_views(r, out);
        }
        Rel::Union { parts, .. } => {
            for p in parts {
                collect_base_views(p, out);
            }
        }
        Rel::Empty
        | Rel::Scan { .. }
        | Rel::TempScan { .. }
        | Rel::ParamScan { .. }
        | Rel::RegisterVt(_)
        | Rel::Slice(_)
        | Rel::RunningBalance(_) => {}
    }
}

fn resolve_base_dims(
    stmt: &StmtS,
    ctx: &BindCtx<'_>,
) -> Result<
    std::collections::HashMap<
        crate::ir::SrcId,
        Vec<(crate::schema::QFieldId, crate::schema::QFieldId)>,
    >,
    ExecError,
> {
    let views = with_deep_stack(stmt.max_depth, || {
        let mut views = Vec::new();
        collect_base_views(&stmt.root, &mut views);
        for rows in stmt.nested.iter().filter_map(|n| n.rows.as_ref()) {
            collect_base_views(&rows.scan, &mut views);
        }
        visit_stmt(stmt, &mut |e, _| match &e.kind {
            ExprKind::InQuery { q, .. } => collect_base_views(q, &mut views),
            ExprKind::SectionAgg { rel, .. } => collect_base_views(rel, &mut views),
            _ => {}
        });
        views
    });
    let mut out = std::collections::HashMap::new();
    for v in views {
        let Some(spec) = v.base.as_ref() else {
            return Err(base_arg_later());
        };
        let facts = ctx
            .schema
            .calculation_base(v.table)
            .ok_or_else(|| ExecError::Fatal("CalculationBase: metadata facts are absent".into()))?;
        let Some(ParamValue::List(main_list)) = ctx.params.get(&spec.main_dims_param) else {
            return Err(base_arg_later());
        };
        let Some(ParamValue::List(base_list)) = ctx.params.get(&spec.base_dims_param) else {
            return Err(base_arg_later());
        };
        if main_list.len() != base_list.len() {
            return Err(base_arg_later());
        }
        let mut pairs = Vec::with_capacity(main_list.len());
        for (mv, bv) in main_list.iter().zip(&base_list) {
            let (QValue::String(ms), QValue::String(bs)) = (mv, bv) else {
                return Err(base_arg_later());
            };
            let m_key = bsl_prim::fold_name(&decode_utf16_str(ms));
            let b_key = bsl_prim::fold_name(&decode_utf16_str(bs));
            let Some(mf) = ctx.schema.find_field_folded(facts.owner, &m_key) else {
                return Err(base_arg_later());
            };
            let Some(bf) = ctx.schema.find_field_folded(facts.base, &b_key) else {
                return Err(base_arg_later());
            };
            let Some(m_info) = ctx.schema.field(facts.owner, mf) else {
                return Err(base_arg_later());
            };
            let Some(b_info) = ctx.schema.field(facts.base, bf) else {
                return Err(base_arg_later());
            };
            if m_info.role != crate::schema::FieldRole::Dimension
                || b_info.role != crate::schema::FieldRole::Dimension
                || !base_dims_compatible(&m_info.ty, &b_info.ty)
            {
                return Err(base_arg_later());
            }
            pairs.push((mf, bf));
        }
        if let Some(bp) = &spec.breakdown_param {
            let Some(ParamValue::List(vs)) = ctx.params.get(bp) else {
                return Err(base_arg_later());
            };
            if !vs.iter().all(|v| matches!(v, QValue::String(_))) {
                return Err(base_arg_later());
            }
        }
        out.insert(v.src, pairs);
    }
    Ok(out)
}

fn unbound(ctx: &BindCtx<'_>, t: crate::schema::QTableId) -> ExecError {
    ExecError::Fatal(format!(
        "таблица {} не привязана к хранению",
        ctx.schema.table(t).name_ru
    ))
}

fn storage_tables(
    stmt: &StmtS,
    ctx: &BindCtx<'_>,
    phase: super::PhaseContext<'_>,
) -> Result<(Vec<TableId>, Vec<TableId>), ExecError> {
    let mut out = Vec::new();
    let mut constants = Vec::new();
    let mut seen = HashSet::new();
    for q in &stmt.tables {
        let mut dependency = None;
        let t = ctx.schema.table(*q);
        let ids: Vec<TableId> = if t.kind == TableKind::Constants {
            if constants.is_empty() {
                constants = constant_tables(stmt, ctx, *q)?;
            }
            constants.clone()
        } else if crate::lower::is_accounting_balance(ctx.schema, *q) {
            let inputs = crate::lower::balance_inputs(ctx.schema, ctx.storage, ctx.map, *q)?;
            let mut ids = vec![inputs.main, inputs.options];
            if let Some(section) = phase.section(stmt, ctx.schema, *q) {
                dependency = Some(
                    ctx.storage
                        .table(section)
                        .ok_or_else(|| unbound(ctx, section))?,
                );
                if let Some(ed_table) = crate::lower::balance_ext_ed_table(ctx.schema, ctx.map, *q)?
                {
                    ids.push(ed_table);
                }
            }
            ids
        } else if crate::lower::is_accounting_balance_and_turnovers(ctx.schema, *q) {
            let (inputs, _) =
                crate::lower::accounting_bt_inputs(ctx.schema, ctx.storage, ctx.map, *q)?;
            let mut ids = vec![inputs.main, inputs.options];
            if crate::lower::accounting_bt_uses_ext_dims(stmt, ctx.schema, *q) {
                if let Some(section) =
                    crate::lower::accounting_bt_ext_section_identity(ctx.schema, *q)
                {
                    dependency = Some(
                        ctx.storage
                            .table(section)
                            .ok_or_else(|| unbound(ctx, section))?,
                    );
                }
                if let Some(ed_table) =
                    crate::lower::accounting_bt_ext_ed_table(ctx.schema, ctx.map, *q)?
                {
                    ids.push(ed_table);
                }
            }
            ids
        } else if crate::lower::is_accounting_turnovers(ctx.schema, *q) {
            let resolver = crate::lower::turnovers_inputs(ctx.schema, ctx.storage, ctx.map, *q);
            let inputs = resolver.resolve()?;
            let mut ids = vec![inputs.main, inputs.options];
            if crate::lower::turnovers_uses_ext_dims(stmt, ctx.schema, *q) {
                if let Some(section) = crate::lower::turnovers_ext_section_identity(ctx.schema, *q)
                {
                    dependency = Some(
                        ctx.storage
                            .table(section)
                            .ok_or_else(|| unbound(ctx, section))?,
                    );
                }
                if let Some(ed) = resolver.acc_rg_ed_table(&inputs)? {
                    ids.push(ed);
                }
            }
            ids
        } else if t.kind == TableKind::Virtual(crate::VtKind::DrCrTurnovers) {
            let inputs =
                crate::lower::drcr_inputs(ctx.schema, ctx.storage, ctx.map, *q).resolve()?;
            vec![inputs.main, inputs.ct, inputs.options]
        } else if t.kind == TableKind::Virtual(crate::VtKind::ScheduleData) {
            crate::lower::schedule_inputs(ctx.schema, ctx.storage, ctx.map, *q)?
                .tables()
                .to_vec()
        } else if t.kind == TableKind::Virtual(crate::VtKind::Base) {
            crate::lower::base_inputs(ctx.schema, ctx.storage, ctx.map, *q)?.tables()
        } else if t.kind == TableKind::Virtual(crate::VtKind::ActualActionPeriod) {
            let (main, act) = crate::lower::actual_inputs(ctx.schema, ctx.storage, ctx.map, *q)?;
            vec![main, act]
        } else if ctx.schema.is_unstored(*q) {
            Vec::new()
        } else {
            vec![ctx.storage.table(*q).ok_or_else(|| unbound(ctx, *q))?]
        };
        for id in ids.into_iter().chain(dependency) {
            if seen.insert(id) {
                out.push(id);
            }
        }
    }
    if !stmt.present.is_empty() || crate::lower::has_inline_present(stmt) {
        for t in crate::lower::present_targets(stmt, ctx.schema, ctx.storage, ctx.map) {
            if !t.route_point && seen.insert(t.storage) {
                out.push(t.storage);
            }
        }
    }
    Ok((out, constants))
}

fn constant_tables(
    stmt: &StmtS,
    ctx: &BindCtx<'_>,
    all: crate::schema::QTableId,
) -> Result<Vec<TableId>, ExecError> {
    let mut v = Vec::new();
    let mut used = HashSet::new();
    visit_stmt(stmt, &mut |e, _| {
        if let ExprKind::Col {
            src,
            col: crate::ir::ColSel::Field(field),
        } = &e.kind
            && stmt
                .sources
                .get(src.0 as usize)
                .is_some_and(|s| s.kind == crate::ir::SrcKind::Table(all))
        {
            used.insert(*field);
        }
    });
    for (i, f) in ctx.schema.table(all).fields.iter().enumerate() {
        if !u16::try_from(i)
            .ok()
            .is_some_and(|i| used.contains(&crate::schema::QFieldId(i)))
        {
            continue;
        }
        let Some(md) = f.md else { continue };
        let obj = ctx.map.object(md).ok_or_else(|| {
            ExecError::Fatal(format!(
                "таблица Константы не привязана к хранению: константа {}",
                f.name_ru
            ))
        })?;
        v.push(obj.main);
    }
    Ok(v)
}

#[derive(Clone, Copy, Default)]
struct Usage {
    set: bool,
    other: bool,
    source: bool,
    base_list: bool,
}

fn param_usage(stmt: &StmtS) -> Vec<Usage> {
    let mut u = vec![Usage::default(); stmt.params.len()];
    let mut scans = Vec::new();
    visit_scans(&stmt.root, &mut |p| scans.push(p));
    for p in scans {
        if let Some(s) = u.get_mut(usize::from(p)) {
            s.source = true;
        }
    }
    let mut sub_scans = Vec::new();
    let mut base_views = Vec::new();
    collect_base_views(&stmt.root, &mut base_views);
    for rows in stmt.nested.iter().filter_map(|n| n.rows.as_ref()) {
        collect_base_views(&rows.scan, &mut base_views);
    }
    visit_stmt(stmt, &mut |e, in_set| {
        if let ExprKind::InQuery { q: rel, .. } | ExprKind::SectionAgg { rel, .. } = &e.kind {
            visit_scans(rel, &mut |p| sub_scans.push(p));
            collect_base_views(rel, &mut base_views);
        }
        if let ExprKind::Param(i) = &e.kind
            && let Some(s) = u.get_mut(usize::from(*i))
        {
            if in_set {
                s.set = true;
            } else {
                s.other = true;
            }
        }
    });
    for p in sub_scans {
        if let Some(s) = u.get_mut(usize::from(p)) {
            s.source = true;
        }
    }
    for v in base_views {
        if let Some(spec) = &v.base {
            for pname in [&spec.main_dims_param, &spec.base_dims_param]
                .into_iter()
                .chain(spec.breakdown_param.iter())
            {
                let folded = bsl_prim::fold_name(pname);
                for (idx, stored) in stmt.params.iter().enumerate() {
                    if bsl_prim::fold_name(stored) == folded
                        && let Some(s) = u.get_mut(idx)
                    {
                        s.base_list = true;
                    }
                }
            }
        }
    }
    u
}

fn not_set(_name: &str) -> ExecError {
    ExecError::Runtime(RuntimeError::sql(QueryError::new(
        MsgId::DBERROR_SQLPARAMETERNOTSET,
        None,
    )))
}

fn moment_like(v: &ParamValue) -> bool {
    let is = |x: &QValue| matches!(x, QValue::PointInTime(_) | QValue::Boundary(_));
    match v {
        ParamValue::Value(x) => is(x),
        ParamValue::List(xs) => xs.iter().any(is),
        ParamValue::Table { rows, .. } => rows.iter().flatten().any(is),
    }
}

fn boundary_like(v: &ParamValue) -> bool {
    let is = |x: &QValue| matches!(x, QValue::Boundary(_));
    match v {
        ParamValue::Value(x) => is(x),
        ParamValue::List(xs) => xs.iter().any(is),
        ParamValue::Table { rows, .. } => rows.iter().flatten().any(is),
    }
}

#[derive(Default)]
struct BoundParamUsage {
    bounds: HashSet<u16>,
    outside: HashMap<u16, u32>,
    compared: HashSet<u16>,
}

fn moment_operands(e: &Expr, compared: &mut Vec<u16>, tested: &mut Vec<u16>) {
    let param = |x: &Expr| match x.kind {
        ExprKind::Param(i) => Some(i),
        _ => None,
    };
    let moment =
        |x: &Expr| param(x).is_none() && x.ty.others.contains(&crate::types::Other::PointInTime);
    match &e.kind {
        ExprKind::Compare(_, l, r) => {
            compared.extend(param(l).filter(|_| moment(r)));
            compared.extend(param(r).filter(|_| moment(l)));
        }
        ExprKind::Between { l, lo, hi, .. } => {
            if moment(l) {
                compared.extend(param(lo).into_iter().chain(param(hi)));
            } else if moment(lo) && moment(hi) {
                compared.extend(param(l));
            }
        }
        ExprKind::InList {
            l,
            hierarchy: false,
            rhs,
            ..
        } if matches!(l.as_slice(), [x] if moment(x)) => {
            compared.extend(rhs.iter().filter_map(param));
        }
        ExprKind::IsNull { l, .. } => tested.extend(param(l)),
        _ => {}
    }
}

fn vt_bound_expr_params(e: &Expr, in_bound: bool, out: &mut BoundParamUsage) {
    let (mut compared, mut tested) = (Vec::new(), Vec::new());
    crate::ir::visit_expr_in_place(e, false, &mut |e| {
        moment_operands(e, &mut compared, &mut tested);
        match &e.kind {
            ExprKind::Param(i) => {
                if in_bound {
                    out.bounds.insert(*i);
                } else {
                    *out.outside.entry(*i).or_default() += 1;
                }
            }
            ExprKind::InQuery { q, .. } => vt_bound_params(q, out),
            ExprKind::SectionAgg { rel, .. } => vt_bound_params(rel, out),
            _ => {}
        }
    });
    if !in_bound {
        for i in compared.iter().chain(&tested) {
            if let Some(n) = out.outside.get_mut(i) {
                *n = n.saturating_sub(1);
            }
        }
        out.compared.extend(compared);
    }
}
fn vt_bound_params(r: &Rel, out: &mut BoundParamUsage) {
    match r {
        Rel::RegisterVt(v) | Rel::RunningBalance(v) | Rel::Slice(v) => {
            for b in v.bounds.iter().flatten() {
                vt_bound_expr_params(b, true, out);
            }
            if let Some(e) = &v.cond {
                vt_bound_expr_params(e, false, out);
            }
            if let Some(e) = &v.ext_dims_arg {
                vt_bound_expr_params(e, false, out);
            }
            if let Some(k) = &v.order {
                vt_bound_expr_params(&k.expr, false, out);
            }
        }
        Rel::ParamScan { param, .. } => {
            *out.outside.entry(*param).or_default() += 1;
        }
        Rel::Empty | Rel::Scan { .. } | Rel::TempScan { .. } => {}
        Rel::Subquery { input, .. } | Rel::Distinct(input) | Rel::Top { input, .. } => {
            vt_bound_params(input, out)
        }
        Rel::Filter { input, pred } => {
            vt_bound_params(input, out);
            vt_bound_expr_params(pred, false, out);
        }
        Rel::Join { l, r, on, .. } => {
            vt_bound_params(l, out);
            vt_bound_params(r, out);
            vt_bound_expr_params(on, false, out);
        }
        Rel::Aggregate {
            input, keys, aggs, ..
        } => {
            vt_bound_params(input, out);
            for e in keys {
                vt_bound_expr_params(e, false, out);
            }
            for e in aggs.iter().filter_map(|a| a.arg.as_ref()) {
                vt_bound_expr_params(e, false, out);
            }
        }
        Rel::Project { input, exprs } => {
            vt_bound_params(input, out);
            for e in exprs {
                vt_bound_expr_params(e, false, out);
            }
        }
        Rel::Sort { input, keys } | Rel::Hierarchy { input, keys, .. } => {
            vt_bound_params(input, out);
            for k in keys {
                vt_bound_expr_params(&k.expr, false, out);
            }
        }
        Rel::Union { parts, .. } => {
            for r in parts {
                vt_bound_params(r, out);
            }
        }
    }
}

fn ordinary_total_params(e: &crate::totals::TotalsExpr, out: &mut HashSet<u16>) {
    use crate::totals::TotalsExpr;
    let mut pending = vec![e];
    while let Some(e) = pending.pop() {
        match e {
            TotalsExpr::Param(i) => {
                out.insert(*i);
            }
            TotalsExpr::Neg(x) | TotalsExpr::Not(x) => pending.push(x.as_ref()),
            TotalsExpr::Bin(_, l, r) | TotalsExpr::Cmp(_, l, r) | TotalsExpr::IsNull(l, r) => {
                pending.push(r.as_ref());
                pending.push(l.as_ref());
            }
            TotalsExpr::And(xs) | TotalsExpr::Or(xs) => pending.extend(xs.iter().rev()),
            TotalsExpr::Case { whens, otherwise } => {
                if let Some(x) = otherwise {
                    pending.push(x.as_ref());
                }
                for (condition, value) in whens.iter().rev() {
                    pending.push(value);
                    pending.push(condition);
                }
            }
            TotalsExpr::Agg(_) | TotalsExpr::Column(_) | TotalsExpr::Const(_) => {}
        }
    }
}

fn bind_params(stmt: &StmtS, ctx: &BindCtx<'_>, usage: &[Usage]) -> Result<Vec<PBound>, ExecError> {
    let mut out = Vec::with_capacity(stmt.params.len());
    let mut vt_bounds = BoundParamUsage::default();
    let mut ordinary = HashSet::new();
    with_deep_stack(stmt.max_depth, || {
        vt_bound_params(&stmt.root, &mut vt_bounds);
        if let Some(totals) = &stmt.totals {
            for (e, _) in &totals.items {
                ordinary_total_params(e, &mut ordinary);
            }
            for periods in totals.points.iter().filter_map(|p| p.periods.as_ref()) {
                for e in periods.begin.iter().chain(&periods.end) {
                    vt_bound_expr_params(e, false, &mut vt_bounds);
                }
            }
        }
        for rows in stmt.nested.iter().filter_map(|n| n.rows.as_ref()) {
            vt_bound_params(&rows.scan, &mut vt_bounds);
            vt_bound_expr_params(&rows.owner, false, &mut vt_bounds);
            vt_bound_expr_params(&rows.number, false, &mut vt_bounds);
            for e in &rows.exprs {
                vt_bound_expr_params(e, false, &mut vt_bounds);
            }
        }
    });
    for (i, name) in stmt.params.iter().enumerate() {
        let u = usage.get(i).copied().unwrap_or_default();
        let session = stmt.qr8.iter().find_map(|p| match p {
            crate::ir::Qr8Param::Session { slot, name } if usize::from(*slot) == i => Some(name),
            crate::ir::Qr8Param::Session { .. } => None,
        });
        let v = match session {
            Some(Some(name)) => ParamValue::Value(
                ctx.security
                    .session
                    .session_param(name)
                    .map_err(ExecError::Host)?,
            ),
            Some(None) => ParamValue::Value(QValue::Undefined),
            None => ctx.params.get(name).ok_or_else(|| not_set(name))?,
        };
        let slot = i as u16;
        if moment_like(&v)
            && (ordinary.contains(&slot)
                || vt_bounds.outside.get(&slot).is_some_and(|n| *n > 0)
                || (vt_bounds.compared.contains(&slot) && boundary_like(&v)))
        {
            return Err(ExecError::Later {
                what: "МоментВремени вне параметров виртуальной таблицы",
                stage: "Q5",
            });
        }
        let b = match v {
            ParamValue::Value(x) if u.set && !u.other => PBound::Set(set_of(vec![x])),
            ParamValue::Value(x) => PBound::Value(x),
            ParamValue::List(xs) if u.set || (u.base_list && !u.other && !u.source) => {
                PBound::Set(set_of(xs))
            }
            ParamValue::Table { columns, rows } if u.source || u.set => {
                if u.other {
                    return Err(ExecError::Fatal(format!(
                        "параметр {name}: таблица значений вне В (..) и ИЗ"
                    )));
                }
                let stored = stored_rows(&columns, rows);
                if u.source || stored.width != 1 {
                    PBound::Rows(Arc::new(stored))
                } else {
                    let xs = stored
                        .rows
                        .into_iter()
                        .map(|mut r| {
                            if r.is_empty() {
                                QValue::Null
                            } else {
                                r.swap_remove(0)
                            }
                        })
                        .collect();
                    PBound::Set(set_of(xs))
                }
            }
            ParamValue::List(_) | ParamValue::Table { .. } => {
                return Err(ExecError::Fatal(format!(
                    "параметр {name}: массив или таблица значений вне В (..)"
                )));
            }
        };
        out.push(b);
    }
    Ok(out)
}

fn stored_rows(columns: &[crate::temp::TempColumn], rows: Vec<Vec<QValue>>) -> ValueRows {
    let scales: Vec<Option<usize>> = columns
        .iter()
        .map(|c| {
            c.ty.as_ref().and_then(|t| t.number).map(|q| {
                if q.digits == 0 {
                    9
                } else {
                    usize::from(q.scale)
                }
            })
        })
        .collect();
    let rows = rows
        .into_iter()
        .map(|r| {
            r.into_iter()
                .enumerate()
                .map(|(i, v)| match (v, scales.get(i)) {
                    (QValue::Number(n), Some(Some(s))) => QValue::Number(cut_scale(&n, *s)),
                    (v, _) => v,
                })
                .collect()
        })
        .collect();
    ValueRows {
        width: columns.len(),
        rows,
    }
}

fn cut_scale(n: &bsl_prim::Number, scale: usize) -> bsl_prim::Number {
    let frac = n.frac_digits();
    if frac.len() <= scale {
        return n.clone();
    }
    let cut = frac.get(..scale).unwrap_or("");
    let text = format!(
        "{}{}.{}",
        if n.is_negative() { "-" } else { "" },
        n.int_digits(),
        if cut.is_empty() { "0" } else { cut }
    );
    bsl_prim::Number::parse(&text).unwrap_or_else(|| n.clone())
}

fn set_of(xs: Vec<QValue>) -> Arc<ValueSet> {
    Arc::new(ValueSet { values: xs })
}

fn bind_values(stmt: &StmtS, ctx: &BindCtx<'_>) -> Result<Vec<QValue>, ExecError> {
    let ref_of = |t: crate::schema::QTableId| -> Result<u32, ExecError> {
        ctx.schema
            .table(t)
            .reference
            .and_then(|r| ctx.storage.ref_number(r))
            .ok_or_else(|| unbound(ctx, t))
    };
    let mut out = Vec::with_capacity(stmt.values.len());
    for v in &stmt.values {
        out.push(match v {
            ValuePath::Enum { table, value } => QValue::Ref {
                table: ref_of(*table)?,
                id: ref_id(*value),
            },
            ValuePath::EmptyRef(t) => QValue::Ref {
                table: ref_of(*t)?,
                id: [0; 16],
            },
            ValuePath::SysEnum(t, i) => QValue::SysEnum(*t, *i),
            ValuePath::Predefined { table, name } => ctx
                .host
                .predefined_ref(&PredefinedName {
                    table: *table,
                    name: name.clone(),
                })
                .map_err(ExecError::Host)?,
            ValuePath::BusinessProcessPoint { .. } => {
                return Err(ExecError::Later {
                    what: "Q7d-RoutePointIdentity",
                    stage: "Q7d",
                });
            }
            ValuePath::TypeRef(t) => {
                let mut code = vec![8u8];
                code.extend(ref_of(*t)?.to_be_bytes());
                QValue::Binary(std::sync::Arc::<[u8]>::from(code).into())
            }
            ValuePath::Unknown => {
                return Err(ExecError::Fatal("ЗНАЧЕНИЕ: неизвестное значение".into()));
            }
        });
    }
    Ok(out)
}

fn fold_stmt(stmt: &StmtS, params: &[PBound], values: &[QValue]) -> Result<(), ExecError> {
    let mut err = None;
    visit_stmt(stmt, &mut |e, _| {
        if err.is_none()
            && let ExprKind::Arith { .. } = &e.kind
            && let Err(x) = const_value(e, params, values)
        {
            err = Some(x);
        }
    });
    err.map_or(Ok(()), Err)
}

fn div_zero() -> ExecError {
    ExecError::Runtime(
        RuntimeError::sql(QueryError::new(MsgId::DBERROR_SQLDIVISIONBYZERO, None))
            .with_tail(QueryError::new(MsgId::NUMERROR_DIVIDEBYZERO, None)),
    )
}

pub(crate) fn const_value(
    e: &Expr,
    params: &[PBound],
    values: &[QValue],
) -> Result<Option<QValue>, ExecError> {
    Ok(match &e.kind {
        ExprKind::Lit(v) => Some(v.clone()),
        ExprKind::Param(i) => match params.get(usize::from(*i)) {
            Some(PBound::Value(v)) => Some(v.clone()),
            _ => None,
        },
        ExprKind::Value(i) => values.get(usize::from(*i)).cloned(),
        ExprKind::Neg(x) => const_value(x, params, values)?.and_then(|v| neg(&v)),
        ExprKind::Arith { first, steps } => {
            let Some(first) = const_value(first, params, values)? else {
                return Ok(None);
            };
            let mut rest = Vec::with_capacity(steps.len());
            for (op, rhs, _) in steps {
                let Some(r) = const_value(rhs, params, values)? else {
                    return Ok(None);
                };
                rest.push((*op, r));
            }
            fold_chain(first, &rest)?
        }
        _ => None,
    })
}

pub(crate) fn fold_chain(
    first: QValue,
    steps: &[(BinOp, QValue)],
) -> Result<Option<QValue>, ExecError> {
    let mut acc = first;
    for (op, r) in steps {
        if *op == BinOp::Div
            && let (QValue::Number(_), QValue::Number(d)) = (&acc, r)
            && d.is_zero()
        {
            return Err(div_zero());
        }
        match arith(*op, &acc, r) {
            Ok(Folded::Value(v)) => acc = v,
            Ok(Folded::Runtime) | Err(_) => return Ok(None),
        }
    }
    Ok(Some(acc))
}

fn visit_scans(r: &Rel, f: &mut dyn FnMut(u16)) {
    if let Rel::ParamScan { param, .. } = r {
        f(*param);
    }
    let mut next = |c: &Rel| visit_scans(c, f);
    match r {
        Rel::Empty | Rel::Scan { .. } | Rel::TempScan { .. } | Rel::ParamScan { .. } => {}
        Rel::Subquery { input, .. }
        | Rel::Distinct(input)
        | Rel::Top { input, .. }
        | Rel::Filter { input, .. }
        | Rel::Aggregate { input, .. }
        | Rel::Project { input, .. }
        | Rel::Sort { input, .. }
        | Rel::Hierarchy { input, .. } => next(input),
        Rel::Join { l, r, .. } => {
            next(l);
            next(r);
        }
        Rel::Union { parts, .. } => parts.iter().for_each(next),
        Rel::RegisterVt(_) | Rel::RunningBalance(_) | Rel::Slice(_) => {}
    }
}

pub(crate) fn visit_stmt<'e>(stmt: &'e StmtS, f: &mut dyn FnMut(&'e Expr, bool)) {
    visit_rel(&stmt.root, f);
    for r in stmt.nested.iter().filter_map(|n| n.rows.as_ref()) {
        visit_rel(&r.scan, f);
        visit_expr(&r.owner, false, f);
        visit_expr(&r.number, false, f);
        r.exprs.iter().for_each(|e| visit_expr(e, false, f));
    }
}

pub(crate) fn visit_rel<'e>(r: &'e Rel, f: &mut dyn FnMut(&'e Expr, bool)) {
    match r {
        Rel::Empty | Rel::Scan { .. } | Rel::TempScan { .. } | Rel::ParamScan { .. } => {}
        Rel::RegisterVt(v) | Rel::RunningBalance(v) | Rel::Slice(v) => {
            v.bounds
                .iter()
                .flatten()
                .for_each(|b| visit_expr(b, false, f));
            v.cond
                .iter()
                .chain(v.area.iter().map(|a| &a.pred))
                .chain(v.access.iter())
                .chain(v.order.iter().map(|k| &k.expr))
                .for_each(|c| visit_expr(c, false, f));
            if let Some(ext) = &v.ext_dims_arg {
                visit_expr(ext, true, f);
            }
        }
        Rel::Subquery { input, .. } | Rel::Distinct(input) | Rel::Top { input, .. } => {
            visit_rel(input, f)
        }
        Rel::Join { l, r, on, .. } => {
            visit_rel(l, f);
            visit_rel(r, f);
            visit_expr(on, false, f);
        }
        Rel::Filter { input, pred } => {
            visit_rel(input, f);
            visit_expr(pred, false, f);
        }
        Rel::Aggregate {
            input, keys, aggs, ..
        } => {
            visit_rel(input, f);
            keys.iter().for_each(|k| visit_expr(k, false, f));
            for AggCall { arg, .. } in aggs {
                if let Some(a) = arg {
                    visit_expr(a, false, f);
                }
            }
        }
        Rel::Project { input, exprs } => {
            visit_rel(input, f);
            exprs.iter().for_each(|e| visit_expr(e, false, f));
        }
        Rel::Sort { input, keys } | Rel::Hierarchy { input, keys, .. } => {
            visit_rel(input, f);
            keys.iter().for_each(|k| visit_expr(&k.expr, false, f));
        }
        Rel::Union { parts, .. } => parts.iter().for_each(|p| visit_rel(p, f)),
    }
}

pub(crate) fn visit_expr<'e>(e: &'e Expr, in_set: bool, f: &mut dyn FnMut(&'e Expr, bool)) {
    f(e, in_set);
    match &e.kind {
        ExprKind::Col { .. }
        | ExprKind::Lit(_)
        | ExprKind::Param(_)
        | ExprKind::Value(_)
        | ExprKind::KeyRef(_)
        | ExprKind::LocalKey { .. }
        | ExprKind::AggRef(_)
        | ExprKind::OuterKey { .. }
        | ExprKind::Out(_)
        | ExprKind::Unit(_) => {}
        ExprKind::Deref { base: x, .. }
        | ExprKind::Neg(x)
        | ExprKind::Not(x)
        | ExprKind::IsNull { l: x, .. }
        | ExprKind::Refs { l: x, .. }
        | ExprKind::Cast { x, .. } => visit_expr(x, false, f),
        ExprKind::Arith { first, steps } => {
            visit_expr(first, false, f);
            steps.iter().for_each(|(_, x, _)| visit_expr(x, false, f));
        }
        ExprKind::And(xs) | ExprKind::Or(xs) | ExprKind::Func { args: xs, .. } => {
            xs.iter().for_each(|x| visit_expr(x, false, f))
        }
        ExprKind::Compare(_, a, b) => {
            visit_expr(a, false, f);
            visit_expr(b, false, f);
        }
        ExprKind::InList { l, rhs, .. } => {
            l.iter().for_each(|x| visit_expr(x, false, f));
            rhs.iter().for_each(|x| visit_expr(x, true, f));
        }
        ExprKind::InQuery { l, q, .. } => {
            l.iter().for_each(|x| visit_expr(x, false, f));
            visit_rel(q, f);
        }
        ExprKind::SectionAgg { owner, rel, .. } => {
            visit_expr(owner, false, f);
            visit_rel(rel, f);
        }
        ExprKind::Between { l, lo, hi, .. } => {
            visit_expr(l, false, f);
            visit_expr(lo, false, f);
            visit_expr(hi, false, f);
        }
        ExprKind::Like { l, pat, .. } => {
            visit_expr(l, false, f);
            visit_expr(pat, false, f);
        }
        ExprKind::Case {
            operand,
            whens,
            else_,
        } => {
            if let Some(o) = operand {
                visit_expr(o, false, f);
            }
            for (w, t) in whens {
                visit_expr(w, false, f);
                visit_expr(t, false, f);
            }
            if let Some(x) = else_ {
                visit_expr(x, false, f);
            }
        }
    }
}
