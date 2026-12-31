mod accounting;
pub(crate) use accounting::drcr_inputs;
mod accounting_balance;
mod accounting_balance_and_turnovers;
pub use accounting_balance_and_turnovers::{
    AccountingBalanceAndTurnoversAccRgEdL, AccountingBalanceAndTurnoversExtL,
    AccountingBalanceAndTurnoversExtSlotL, AccountingBalanceAndTurnoversL,
};
pub(crate) use accounting_balance_and_turnovers::{
    accounting_bt_bind_areas, accounting_bt_chart, accounting_bt_ext_ed_table,
    accounting_bt_ext_section_identity, accounting_bt_inputs, accounting_bt_uses_ext_dims,
    is_accounting_balance_and_turnovers,
};
pub(crate) mod accounting_balance_payload;
pub use accounting_balance_payload::{
    BalanceBuf, BalanceExt1L, BalanceExtEdL, BalanceExtSlotL, BalanceFieldCheckL,
    BalanceValueCheckL,
};
mod accounting_security;
pub use accounting_balance::{
    AccountingChartLayoutL, AccountsReadL, BalanceAreaExactL, BalanceAreaFieldL, BalanceAreasL,
    BalanceDimL, BalanceEndL, BalanceInputsL, BalanceResourceL, BalanceRowsL, BalanceTableAreasL,
    KEPT_KIND,
};
pub(crate) use accounting_balance::{
    balance_bind_areas, balance_chart, balance_dims, balance_ext_ed_table,
    balance_ext1_section_identity, balance_ext1_static_inputs, balance_form, balance_inputs,
    balance_resources, balance_validate_areas_static, is_accounting_balance,
    is_balance_ext_dimension,
};
mod accounting_turnovers;
mod accounting_turnovers_payload;
pub use accounting_turnovers::{
    AccountingTurnoversDimensionL, AccountingTurnoversInputsL, AccountingTurnoversL,
    AccountingTurnoversRecorderL, AccountingTurnoversResourceL, TurnoversAreasL,
};
pub(crate) use accounting_turnovers::{
    is_accounting_turnovers, turnovers_ext_section_identity, turnovers_inputs,
    turnovers_uses_ext_dims,
};
pub use accounting_turnovers_payload::{
    TurnoversAccRgEdL, TurnoversExtDimSlotL, TurnoversExtDimsL, TurnoversValueCheckL,
};
mod calculation;
mod calculation_base;
mod calculation_security;
mod dec;
mod depth;
mod deref;
pub(crate) use deref::moment_roles;
mod expr;
mod layout;
mod print;
mod records;
mod rel;
mod running;
mod schedule;
mod security;
mod slice;
pub use running::RunningBalanceL;
mod totals;
pub use slice::{SliceL, SliceOrder};
pub(crate) mod vt;

pub(crate) use calculation::actual_inputs;
pub(crate) use calculation_base::base_inputs;
pub use dec::{
    ArithDec, Dec, MAX_DIGITS, MIN_DIV_SCALE, MIN_MUL_SCALE, Opd, agg_dec, dec_add, dec_div,
    dec_mul, dec_mul_floor, dec_of, dec_of_lit, dec_op, dec_op_k, mul_floor, opd_of,
};
pub use print::print;
pub(crate) use schedule::schedule_inputs;
pub(crate) use vt::vt_shape;
pub use vt::{
    AccountingRowsL, AccumulationRowsL, DrCrAccountL, DrCrExtDimL, DrCrInputsL, DrCrResourceL,
    DrCrSideL, RegisterRowsKindL, RegisterRowsL, StoredTotals,
};

use crate::bind::{BindCtx, Bound};
use crate::exec_error::ExecError;
use crate::schema::{FieldRole, QTableId, StdRole, TableKind, VtKind};
use crate::types::{NumQ, QType, RefAtom};
use crate::value::QValue;
use crate::{ColumnInfo, ValueSet};
use ibschema::storage::{FieldId, TableId};
use mdschema::MdKind;
use query_syntax::ast::{BinOp, CmpOp, JoinKind};
use query_syntax::{Func, INLINE_DEPTH, Kw, with_deep_stack};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct StmtL {
    pub requires_calculation_admission: bool,
    pub root: RelL,
    pub auto_number: Option<u16>,
    pub columns: Vec<ColumnInfo>,
    pub touched: Vec<TableId>,
    pub nested: Vec<NestedL>,
    pub present: Vec<u16>,
    pub present_null: Vec<u16>,
    pub present_inline: Vec<u16>,
    pub has_inline_present: bool,
    pub present_targets: Vec<PresentTarget>,
    pub totals: Option<crate::totals::TotalsSpec>,
    pub week_start: Option<u32>,
    pub max_depth: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresentTarget {
    pub number: u32,
    pub table: Option<QTableId>,
    pub storage: TableId,
    pub route_point: bool,
    pub fields: Vec<(StdRole, FieldId)>,
    pub restrictions: Vec<PresentRestriction>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresentRestriction {
    pub allowed: bool,
    pub denied: Option<String>,
    pub predicates: Vec<Arc<crate::AccessPredicate>>,
    pub params: std::collections::HashMap<String, QValue>,
}

fn restrict_present_targets(
    l: &mut StmtL,
    b: &Bound<'_>,
    ctx: &BindCtx<'_>,
) -> Result<(), ExecError> {
    for (table, restriction) in &b.security.presentations {
        let target = (l.present_targets.iter_mut())
            .find(|t| t.table == Some(*table))
            .ok_or_else(|| ExecError::Fatal("a restricted presentation without a target".into()))?;
        target.restrictions.push(restriction.clone());
        for predicate in &restriction.predicates {
            let bound = restriction.bind(predicate, Some(&[]), ctx, None)?;
            for t in &bound.touched {
                if !l.touched.contains(t) {
                    l.touched.push(*t);
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
struct HierPolicies {
    policies: Vec<HierPolicy>,
    touched: Vec<TableId>,
    week_start: Option<u32>,
}

fn hier_policies(b: &Bound<'_>, ctx: &BindCtx<'_>) -> Result<HierPolicies, ExecError> {
    let mut out = HierPolicies::default();
    for (table, restriction) in &b.security.hierarchies {
        let table = (ctx.storage.table(*table))
            .ok_or_else(|| ExecError::Fatal("a restricted hierarchy without storage".into()))?;
        let mut visible = Vec::with_capacity(restriction.predicates.len());
        for predicate in &restriction.predicates {
            let mut bound = restriction.bind(predicate, None, ctx, None)?;
            if out.policies.iter().any(|p| p.table == table)
                || bound.requires_calculation_admission
                || bound.has_inline_present
                || !bound.nested.is_empty()
            {
                return Err(ExecError::Later {
                    what: "Q7b-DeferredSecurityRead",
                    stage: "Q7c",
                });
            }
            for t in &bound.touched {
                if !out.touched.contains(t) {
                    out.touched.push(*t);
                }
            }
            out.week_start = out.week_start.or(bound.week_start);
            visible.push(std::mem::replace(&mut bound.root, RelL::Empty));
        }
        out.policies.push(HierPolicy {
            table,
            allowed: restriction.allowed,
            visible,
        });
    }
    Ok(out)
}

impl PresentRestriction {
    pub fn denied_error(&self) -> Option<ExecError> {
        (self.denied.as_deref()).map(crate::bind::security::denied_table)
    }

    pub fn bind(
        &self,
        predicate: &crate::AccessPredicate,
        refs: Option<&[QValue]>,
        ctx: &BindCtx<'_>,
        accounting_memory: Option<&memory_budget::RequestMemory>,
    ) -> Result<StmtL, ExecError> {
        let ctx = BindCtx {
            params: self,
            schema: ctx.schema,
            storage: ctx.storage,
            map: ctx.map,
            host: ctx.host,
            security: ctx.security,
        };
        predicate.bind_visible(&ctx, refs, accounting_memory)
    }
}

impl crate::ParamValues for PresentRestriction {
    fn get(&self, name: &str) -> Option<crate::ParamValue> {
        (self.params.get(&bsl_prim::fold_name(name)).cloned()).map(crate::ParamValue::Value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NestedL {
    pub col: u16,
    pub columns: Vec<ColumnInfo>,
    pub rows: Option<NestedRowsL>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NestedRowsL {
    pub requires_calculation_admission: bool,
    pub rel: RelL,
    pub owners: Arc<crate::bind::ValueRows>,
    pub order: Vec<bool>,
    pub outer: Vec<u16>,
}

impl Drop for StmtL {
    fn drop(&mut self) {
        if self.max_depth > INLINE_DEPTH {
            let root = std::mem::replace(&mut self.root, RelL::Empty);
            let nested = std::mem::take(&mut self.nested);
            with_deep_stack(self.max_depth, move || drop((root, nested)));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RelL {
    Empty,
    Scan {
        table: TableId,
        fields: Vec<FieldId>,
    },
    DefaultIfEmpty {
        input: Box<RelL>,
        row: Arc<[QValue]>,
    },
    TempScan {
        name: String,
        width: u16,
    },
    Values {
        rows: Arc<crate::bind::ValueRows>,
    },
    Join {
        kind: JoinKind,
        l: Box<RelL>,
        r: Box<RelL>,
        on: PExpr,
        eq: Vec<(PExpr, PExpr)>,
        by_id: bool,
    },
    CheckAccess {
        input: Box<RelL>,
        signal: u16,
    },
    Filter {
        input: Box<RelL>,
        pred: PExpr,
    },
    Project {
        input: Box<RelL>,
        exprs: Vec<PExpr>,
    },
    Aggregate {
        input: Box<RelL>,
        keys: Vec<PExpr>,
        sets: Option<Vec<Vec<u16>>>,
        aggs: Vec<AggL>,
    },
    Distinct(Box<RelL>),
    Sort {
        input: Box<RelL>,
        keys: Vec<(PExpr, bool)>,
    },
    Top {
        input: Box<RelL>,
        n: u64,
    },
    Union {
        parts: Vec<RelL>,
        all: Vec<bool>,
    },
    SemiJoin {
        input: Box<RelL>,
        l: Vec<PExpr>,
        q: Box<RelL>,
        not: bool,
        correlated: bool,
    },
    HierarchyClosure {
        tables: Vec<HierTable>,
        seeds: HierSeeds,
        policies: Vec<HierPolicy>,
    },
    RegisterRows(Box<RegisterRowsL>),
    Slice {
        input: Box<RelL>,
        totals: Option<Box<RelL>>,
        step: Box<SliceL>,
    },
    RunningBalance {
        input: Box<RelL>,
        step: Box<RunningBalanceL>,
    },
    HierarchyOrder {
        input: Box<RelL>,
        id: u16,
        parent: u16,
        keys: Vec<(PExpr, bool)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HierTable {
    pub number: u32,
    pub table: TableId,
    pub id: FieldId,
    pub parent: FieldId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HierPolicy {
    pub table: TableId,
    pub allowed: bool,
    pub visible: Vec<RelL>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HierSeeds {
    Values(Vec<PExpr>),
    Rel(Box<RelL>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AggL {
    pub f: Func,
    pub distinct: bool,
    pub arg: Option<PExpr>,
    pub ty: QType,
    pub arg_dec: Dec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kinds {
    None,
    Stored { left_null: bool, right_null: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PExpr {
    Col(u16),
    Outer {
        depth: u16,
        col: u16,
    },
    Lit(QValue),
    Set(Arc<ValueSet>),
    Neg(Box<PExpr>),
    Not(Box<PExpr>),
    Arith {
        first: Box<PExpr>,
        first_dec: Dec,
        steps: Vec<(BinOp, PExpr, QType)>,
        decs: Vec<ArithDec>,
    },
    And(Vec<PExpr>),
    Or(Vec<PExpr>),
    Compare(CmpOp, Box<PExpr>, Box<PExpr>),
    CompareKept(CmpOp, Kinds, Box<PExpr>, Box<PExpr>),
    InList {
        l: Vec<PExpr>,
        not: bool,
        rhs: Vec<PExpr>,
    },
    InQuery {
        l: Vec<PExpr>,
        not: bool,
        q: Arc<RelL>,
        correlated: bool,
    },
    SectionAgg {
        owner: Box<PExpr>,
        rel: Arc<RelL>,
        empty: QValue,
    },
    Between {
        l: Box<PExpr>,
        not: bool,
        lo: Box<PExpr>,
        hi: Box<PExpr>,
    },
    IsNull {
        l: Box<PExpr>,
        not: bool,
    },
    Refs {
        l: Box<PExpr>,
        number: u32,
    },
    Like {
        l: Box<PExpr>,
        not: bool,
        pat: Box<PExpr>,
        esc: Option<char>,
    },
    Case {
        operand: Option<Box<PExpr>>,
        whens: Vec<(PExpr, PExpr)>,
        else_: Option<Box<PExpr>>,
    },
    Cast {
        x: Box<PExpr>,
        to: QType,
        num: Option<NumQ>,
        ref_tables: Vec<u32>,
        load: bool,
    },
    Func {
        f: Func,
        args: Vec<PExpr>,
        ty: QType,
        arg_dec: Dec,
    },
    TypeOf {
        x: Box<PExpr>,
        refs: Vec<(u32, RefAtom)>,
        route_points: Vec<(u32, RefAtom)>,
    },
    TypeOrder {
        x: Box<PExpr>,
        numbers: Arc<crate::value::type_order::TypeNumbers>,
    },
    PredefName {
        x: Box<PExpr>,
        names: Vec<([u8; 16], crate::QStr)>,
    },
    PointInTime {
        date: Box<PExpr>,
        reference: Box<PExpr>,
    },
    StoredSize {
        x: Box<PExpr>,
        kind: SizeKind,
    },
    RecordInInterval {
        period: Box<PExpr>,
        recorder: Box<PExpr>,
        bounds: [crate::value::register_bounds::Bnd; 2],
    },
    Unit(Kw),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeKind {
    Fixed(u32),
    VarString,
    Composite,
}

pub(crate) fn lower(
    b: &Bound<'_>,
    ctx: &BindCtx<'_>,
    phase: crate::bind::PhaseContext<'_>,
) -> Result<StmtL, ExecError> {
    let (schema, storage, map) = (ctx.schema, ctx.storage, ctx.map);
    let mut names = std::collections::HashMap::new();
    let hierarchies = hier_policies(b, ctx)?;
    loop {
        let (out, wanted) = with_deep_stack(b.stmt.max_depth, || {
            let mut l = rel::Lower::new(schema, storage, map, b, names.clone(), phase);
            l.hier_policies.clone_from(&hierarchies.policies);
            let root = l.run().and_then(|root| {
                let requires_calculation_admission = l.requires_calculation_admission;
                let nested = l.run_nested()?;
                if b.security
                    .conditions
                    .keys()
                    .any(|src| !l.applied_security.contains(src))
                {
                    return Err(ExecError::Later {
                        what: "Q7b-DeferredSecurityRead",
                        stage: "Q7c",
                    });
                }
                Ok((root, nested, requires_calculation_admission))
            });
            let wanted = std::mem::take(&mut l.predef_wanted);
            let max_depth = b
                .stmt
                .max_depth
                .saturating_add(l.added_depth())
                .saturating_add(4);
            let out = root.map(|(root, nested, requires_calculation_admission)| {
                let max_depth = max_depth.max(depth::relation(&root)).max(
                    nested
                        .iter()
                        .filter_map(|n| n.rows.as_ref())
                        .map(|r| depth::relation(&r.rel))
                        .max()
                        .unwrap_or(0),
                );
                StmtL {
                    requires_calculation_admission,
                    root,
                    nested,
                    auto_number: b.stmt.auto_number,
                    columns: b.stmt.columns.clone(),
                    touched: b.tables.clone(),
                    present: Vec::new(),
                    present_null: Vec::new(),
                    present_inline: Vec::new(),
                    has_inline_present: false,
                    present_targets: Vec::new(),
                    totals: None,
                    week_start: None,
                    max_depth,
                }
            });
            (out, wanted)
        });
        if wanted.is_empty() {
            let mut l = out?;
            let inline_present = has_inline_present(b.stmt);
            l.has_inline_present = inline_present;
            l.present_inline = b.stmt.present_inline.clone();
            if !b.stmt.present.is_empty() || inline_present {
                let alone = |col: u16| {
                    presentation_exprs(b.stmt, col)
                        .is_some_and(|parts| parts.iter().all(|e| schema.references_alone(&e.ty)))
                };
                l.present = b.stmt.present.clone();
                l.present_null = b
                    .stmt
                    .present
                    .iter()
                    .copied()
                    .filter(|c| alone(*c))
                    .collect();
                l.present_targets = present_targets(b.stmt, schema, storage, map);
                restrict_present_targets(&mut l, b, ctx)?;
            }
            for t in &hierarchies.touched {
                if !l.touched.contains(t) {
                    l.touched.push(*t);
                }
            }
            l.week_start = hierarchies.week_start;
            if crate::ir::uses_week(b.stmt, schema) {
                l.week_start = Some(ctx.host.week_start().map_err(ExecError::Host)?);
            }
            if let Some(t) = &b.stmt.totals {
                l.totals = Some(totals::lower_totals(
                    t,
                    b,
                    schema,
                    storage,
                    map,
                    l.week_start,
                )?);
            }
            return Ok(l);
        }
        for q in wanted {
            let n = ctx.host.predefined_names(q).map_err(ExecError::Host)?;
            names.insert(q, n);
        }
    }
}

pub(crate) fn presentation_exprs(
    stmt: &crate::ir::StmtS,
    col: u16,
) -> Option<Vec<&crate::ir::Expr>> {
    let mut rel = &stmt.root;
    loop {
        match rel {
            crate::ir::Rel::Project { exprs, .. } => {
                return exprs.get(usize::from(col)).map(|expr| vec![expr]);
            }
            crate::ir::Rel::Union { parts, all } => {
                if parts.len() < 2 || all.len() != parts.len() - 1 || all.iter().any(|all| !all) {
                    return None;
                }
                let mut exprs = Vec::with_capacity(parts.len());
                for part in parts {
                    let mut arm = part;
                    let expr = loop {
                        match arm {
                            crate::ir::Rel::Project { exprs, .. } => {
                                break exprs.get(usize::from(col))?;
                            }
                            crate::ir::Rel::Top { input, .. }
                            | crate::ir::Rel::Sort { input, .. } => arm = input,
                            _ => return None,
                        }
                    };
                    exprs.push(expr);
                }
                let first = *exprs.first()?;
                if crate::ir::is_pure_ref_type(&first.ty) {
                    return exprs
                        .iter()
                        .skip(1)
                        .all(|expr| crate::ir::is_pure_ref_type(&expr.ty))
                        .then_some(exprs);
                }
                if !matches!(first.ty.others.as_slice(), [crate::Other::SysEnum(_)]) {
                    return None;
                }
                for expr in &exprs {
                    if expr.ty.atom_count() != 1
                        || expr.ty.others != first.ty.others
                        || !matches!(
                            expr.kind,
                            crate::ir::ExprKind::Col {
                                col: crate::ir::ColSel::Field(_),
                                ..
                            }
                        )
                    {
                        return None;
                    }
                }
                return Some(exprs);
            }
            crate::ir::Rel::Sort { input, .. }
            | crate::ir::Rel::Top { input, .. }
            | crate::ir::Rel::Hierarchy { input, .. }
            | crate::ir::Rel::Distinct(input) => rel = input,
            _ => return None,
        }
    }
}

pub(crate) fn unconstrained_presentation(stmt: &crate::ir::StmtS, e: &crate::ir::Expr) -> bool {
    if !stmt.static_analysis || e.ty != crate::QType::default() {
        return false;
    }
    let mut unresolved = false;
    crate::bind::visit_expr(e, false, &mut |x, _| {
        unresolved |= matches!(
            x.kind,
            crate::ir::ExprKind::Param(_)
                | crate::ir::ExprKind::Col {
                    col: crate::ir::ColSel::Column(_),
                    ..
                }
        );
    });
    unresolved
}

pub(crate) fn presentation_roles(kind: MdKind) -> &'static [StdRole] {
    match kind {
        MdKind::Catalog
        | MdKind::ChartOfCharacteristicTypes
        | MdKind::ChartOfAccounts
        | MdKind::ChartOfCalculationTypes
        | MdKind::ExchangePlan => &[StdRole::Description, StdRole::Code],
        MdKind::Document | MdKind::BusinessProcess | MdKind::Task => {
            &[StdRole::Number, StdRole::Date]
        }
        MdKind::Enum => &[StdRole::Order],
        _ => &[],
    }
}

pub(crate) fn inline_presentation_exprs<'s>(
    stmt: &'s crate::ir::StmtS,
) -> Vec<(&'s crate::ir::Expr, bool)> {
    let mut out: Vec<(&'s crate::ir::Expr, bool)> = Vec::new();
    let mut look = |e: &'s crate::ir::Expr| {
        if let crate::ir::ExprKind::Func {
            f: Func::Presentation | Func::RefPresentation,
            args,
        } = &e.kind
        {
            out.extend(args.first().map(|a| (a, args.len() > 1)));
        }
    };
    with_deep_stack(stmt.max_depth, || {
        crate::ir::visit_rel(&stmt.root, &mut look);
        for rows in stmt.nested.iter().filter_map(|n| n.rows.as_ref()) {
            crate::ir::visit_rel(&rows.scan, &mut look);
            for e in &rows.exprs {
                crate::ir::visit_expr_in_place(e, true, &mut look);
            }
        }
    });
    out
}

pub(crate) fn inline_present_makes_rows(stmt: &crate::ir::StmtS) -> bool {
    use crate::ir::Rel;
    fn presents(r: &Rel) -> bool {
        let mut found = false;
        crate::ir::visit_rel(r, &mut |e| {
            found |= matches!(
                e.kind,
                crate::ir::ExprKind::Func {
                    f: Func::Presentation | Func::RefPresentation,
                    ..
                }
            );
        });
        found
    }
    with_deep_stack(stmt.max_depth, || {
        if stmt.to_temp || stmt.totals.is_some() {
            return presents(&stmt.root);
        }
        let mut todo = vec![&stmt.root];
        while let Some(r) = todo.pop() {
            match r {
                Rel::Distinct(input) | Rel::Aggregate { input, .. } if presents(input) => {
                    return true;
                }
                Rel::Union { all, .. } if all.contains(&false) && presents(r) => return true,
                Rel::Subquery { input, .. }
                | Rel::Distinct(input)
                | Rel::Top { input, .. }
                | Rel::Filter { input, .. }
                | Rel::Aggregate { input, .. }
                | Rel::Project { input, .. }
                | Rel::Sort { input, .. }
                | Rel::Hierarchy { input, .. } => todo.push(input),
                Rel::Join { l, r, .. } => todo.extend([&**l, &**r]),
                Rel::Union { parts, .. } => todo.extend(parts),
                Rel::Empty
                | Rel::Scan { .. }
                | Rel::TempScan { .. }
                | Rel::ParamScan { .. }
                | Rel::RegisterVt(_)
                | Rel::Slice(_)
                | Rel::RunningBalance(_) => {}
            }
        }
        false
    })
}

pub(crate) fn has_inline_present(stmt: &crate::ir::StmtS) -> bool {
    !inline_presentation_exprs(stmt).is_empty()
}

pub(crate) fn present_targets(
    stmt: &crate::ir::StmtS,
    schema: &crate::QuerySchema,
    storage: &crate::StorageBinding,
    map: &ibschema::storage::StorageMap,
) -> Vec<PresentTarget> {
    let mut exprs: Vec<&crate::ir::Expr> = stmt
        .present
        .iter()
        .filter_map(|i| presentation_exprs(stmt, *i))
        .flatten()
        .collect();
    exprs.extend(inline_presentation_exprs(stmt).into_iter().map(|(e, _)| e));
    let mut out = Vec::new();
    for (number, atom) in storage.ref_atoms() {
        let info = schema.ref_info(atom);
        if !exprs
            .iter()
            .any(|e| e.ty.refs.contains(&atom) || unconstrained_presentation(stmt, e))
        {
            continue;
        }
        let roles = presentation_roles(info.kind);
        let Some(storage_table) = storage.table(info.table) else {
            continue;
        };
        let fields = roles
            .iter()
            .filter_map(|role| {
                let t = schema.table(info.table);
                let i = t
                    .fields
                    .iter()
                    .position(|f| f.role == FieldRole::Std(*role))?;
                let f =
                    storage.field(info.table, crate::schema::QFieldId(u16::try_from(i).ok()?))?;
                Some((*role, f))
            })
            .collect();
        out.push(PresentTarget {
            number,
            table: Some(info.table),
            storage: storage_table,
            route_point: false,
            fields,
            restrictions: Vec::new(),
        });
    }
    for (i, t) in schema.tables().iter().enumerate() {
        if t.kind != TableKind::Virtual(VtKind::BusinessProcessPoints) {
            continue;
        }
        let wanted = exprs.iter().any(|e| {
            unconstrained_presentation(stmt, e)
                || e.ty.others.iter().any(|o| {
                    matches!(o, crate::types::Other::RoutePoint(atom) if t.owner.is_some_and(|owner| schema.table(owner).reference == Some(*atom)))
                })
        });
        if !wanted {
            continue;
        }
        let Some(storage_table) = u32::try_from(i)
            .ok()
            .and_then(|i| storage.table(QTableId(i)))
        else {
            continue;
        };
        if let Some(number) = map.ref_number(storage_table) {
            out.push(PresentTarget {
                number,
                table: None,
                storage: storage_table,
                route_point: true,
                fields: Vec::new(),
                restrictions: Vec::new(),
            });
        }
    }
    out
}
