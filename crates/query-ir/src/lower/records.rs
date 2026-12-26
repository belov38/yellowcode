use super::deref::{Plan, plan_expr};
use super::layout::{R, Row, internal, p16};
use super::rel::Lower;
use super::{PExpr, RelL};
use crate::bind::{PBound, const_value};
use crate::ir::{
    ColSel, Expr, ExprKind, RegisterVtS, Rel, SortKey, SrcId, visit_expr_in_place as visit_expr,
    visit_rel,
};
use crate::schema::{FieldRole, QFieldId, StdRole};
use crate::value::register_bounds::{Bnd, Point, bound_of};
use crate::{QType, QValue};
use bsl_prim::BslDate;
use query_syntax::Func;
use query_syntax::ast::CmpOp;

fn adjusted_interval(
    bounds: [Bnd; 2],
    period: &PExpr,
    adjustment: &PExpr,
    within: impl Fn([Bnd; 2]) -> PExpr,
) -> PExpr {
    let compare = |op, a: &PExpr, b| PExpr::Compare(op, Box::new(a.clone()), Box::new(b));
    let lit = |v| PExpr::Lit(v);
    let of_second = |at: BslDate| compare(CmpOp::Eq, period, lit(QValue::Date(at)));
    let zero = || lit(QValue::Number(bsl_prim::Number::zero()));
    let [start, end] = bounds;
    let mut all = Vec::new();
    if start != Bnd::None {
        let inside = within([start, Bnd::None]);
        all.push(match second_of(start) {
            Some(at) => PExpr::Or(vec![
                inside,
                PExpr::And(vec![of_second(at), compare(CmpOp::Gt, adjustment, zero())]),
            ]),
            None => inside,
        });
    }
    if end != Bnd::None {
        all.push(within([Bnd::None, end]));
        if let Some(at) = second_of(end) {
            all.push(PExpr::Or(vec![
                compare(CmpOp::Ne, period, lit(QValue::Date(at))),
                compare(CmpOp::Eq, adjustment, zero()),
            ]));
        }
    }
    PExpr::And(all)
}

fn second_of(bound: Bnd) -> Option<BslDate> {
    match bound {
        Bnd::None => None,
        Bnd::Date(d) | Bnd::Moment(d, _) => Some(d),
        Bnd::Incl(Point::Date(d) | Point::Moment(d, _))
        | Bnd::Excl(Point::Date(d) | Point::Moment(d, _)) => Some(d),
    }
}

const OF_PERIOD: [StdRole; 4] = [
    StdRole::Period,
    StdRole::PeriodAdjustment,
    StdRole::Recorder,
    StdRole::LineNumber,
];

const ORDER: &str = "Q6a-RecordsWithExtDimensionsAreasOrder";
const NAMES: &str = "Q6a-RecordsWithExtDimensionsNames";
const TOP: &str = "Q6a-RecordsWithExtDimensionsAreasTop";

fn later(what: &'static str) -> crate::ExecError {
    crate::ExecError::Later { what, stage: "Q7c" }
}

struct InOrder<'r> {
    v: &'r RegisterVtS,
    grouped: bool,
    sorted: bool,
    joined: bool,
}

#[derive(Clone, Copy, Default)]
struct Above {
    grouped: bool,
    sorted: bool,
    joined: bool,
}

fn read_in_order<'r>(r: &'r Rel, above: Above, out: &mut Vec<InOrder<'r>>) {
    let sorted = Above {
        sorted: true,
        ..above
    };
    match r {
        Rel::RegisterVt(v) if v.kind == crate::VtKind::RecordsWithExtDimensions => {
            out.push(InOrder {
                v,
                grouped: above.grouped,
                sorted: above.sorted,
                joined: above.joined,
            });
        }
        Rel::Sort { input, keys } if !sorts_every_column(input, keys) => {
            read_in_order(input, sorted, out);
        }
        Rel::Hierarchy { input, .. } => read_in_order(input, sorted, out),
        Rel::Subquery { input, .. }
        | Rel::Project { input, .. }
        | Rel::Filter { input, .. }
        | Rel::Distinct(input)
        | Rel::Top { input, .. } => read_in_order(input, above, out),
        Rel::Aggregate {
            input, keys, sets, ..
        } => {
            if !keys.is_empty() || sets.is_some() {
                let above = Above {
                    grouped: true,
                    ..above
                };
                read_in_order(input, above, out);
            }
        }
        Rel::Join { l, r, .. } => {
            let above = Above {
                joined: true,
                ..above
            };
            read_in_order(l, above, out);
            read_in_order(r, above, out);
        }
        Rel::Union { parts, .. } => {
            for part in parts {
                read_in_order(part, above, out);
            }
        }
        Rel::RegisterVt(_)
        | Rel::Sort { .. }
        | Rel::Empty
        | Rel::Scan { .. }
        | Rel::TempScan { .. }
        | Rel::ParamScan { .. }
        | Rel::Slice(_)
        | Rel::RunningBalance(_) => {}
    }
}

fn sorts_every_column(input: &Rel, keys: &[SortKey]) -> bool {
    let columns = match input {
        Rel::Distinct(input) => input,
        input => input,
    };
    let Rel::Project { exprs, .. } = columns else {
        return false;
    };
    (0..exprs.len()).all(|i| {
        keys.iter()
            .any(|k| matches!(k.expr.kind, ExprKind::Out(c) if usize::from(c) == i))
    })
}

type ExtName = (Side, u8);

fn ext_name(role: FieldRole) -> Option<(Side, u8, bool)> {
    let FieldRole::Std(role) = role else {
        return None;
    };
    Some(match role {
        StdRole::ExtDimension(n) => (Side::Both, n, false),
        StdRole::ExtDimensionType(n) => (Side::Both, n, true),
        StdRole::ExtDimensionDr(n) => (Side::Dr, n, false),
        StdRole::ExtDimensionTypeDr(n) => (Side::Dr, n, true),
        StdRole::ExtDimensionCr(n) => (Side::Cr, n, false),
        StdRole::ExtDimensionTypeCr(n) => (Side::Cr, n, true),
        _ => return None,
    })
}

const MAX_TAKEN: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Both,
    Dr,
    Cr,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Named {
    One,
    Several,
    Type,
    Other,
}

#[derive(Default)]
struct Said {
    start: bool,
    end: bool,
    recorder: Option<Named>,
    lists: Vec<(QFieldId, bool)>,
    periods: bool,
    ext: bool,
    kind: bool,
    unknown: bool,
}

impl Said {
    fn compare(&mut self, field: QFieldId, role: FieldRole, op: CmpOp) {
        match role {
            FieldRole::Std(StdRole::Period) => {
                self.start |= matches!(op, CmpOp::Eq | CmpOp::Gt | CmpOp::Ge);
                self.end |= matches!(op, CmpOp::Eq | CmpOp::Lt | CmpOp::Le);
            }
            FieldRole::Std(StdRole::Recorder) if op != CmpOp::Ne => {
                let named = match op {
                    CmpOp::Eq => Named::One,
                    _ => Named::Other,
                };
                self.recorder = self.recorder.max(Some(named));
            }
            FieldRole::Std(
                StdRole::ExtDimension(_) | StdRole::ExtDimensionDr(_) | StdRole::ExtDimensionCr(_),
            ) if op == CmpOp::Eq => self.ext = true,
            FieldRole::Std(
                StdRole::ExtDimensionType(_)
                | StdRole::ExtDimensionTypeDr(_)
                | StdRole::ExtDimensionTypeCr(_),
            ) if op == CmpOp::Eq => self.kind = true,
            FieldRole::Std(_) | FieldRole::Dimension | FieldRole::Common
                if !matches!(op, CmpOp::Eq | CmpOp::Ne) =>
            {
                self.lists.push((field, true));
            }
            _ => {}
        }
    }
}

fn flipped(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Ge => CmpOp::Le,
        CmpOp::Eq | CmpOp::Ne => op,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Value,
    True,
    False,
}

type Given = [(Expr, Option<Option<bool>>)];

const MAX_GIVEN: usize = 3;

fn row_free<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &e.kind {
        ExprKind::And(parts) | ExprKind::Or(parts) => {
            parts.iter().for_each(|e| row_free(e, out));
        }
        ExprKind::Not(x) => row_free(x, out),
        ExprKind::Case {
            operand: None,
            whens,
            else_,
        } => {
            for (when, then) in whens {
                row_free(when, out);
                row_free(then, out);
            }
            else_.iter().for_each(|e| row_free(e, out));
        }
        ExprKind::Lit(_) => {}
        _ if reads_no_row(e) => out.push(e),
        _ => visit_expr(e, false, &mut |x| {
            if let ExprKind::Case {
                operand: None,
                whens,
                ..
            } = &x.kind
            {
                whens.iter().for_each(|(when, _)| row_free(when, out));
            }
        }),
    }
}

enum Early {
    No,
    Yes,
    WhenTrue,
    WhenFalse,
    Unknown,
}

fn early(e: &Expr) -> Early {
    let mut form = match &e.kind {
        ExprKind::Like { .. } | ExprKind::Refs { .. } | ExprKind::InList { .. } => {
            return Early::No;
        }
        ExprKind::Compare(..) | ExprKind::Between { .. } => Early::Yes,
        _ => return Early::Unknown,
    };
    visit_expr(e, true, &mut |x| {
        let of = match &x.kind {
            ExprKind::Compare(..)
            | ExprKind::Between { .. }
            | ExprKind::Lit(_)
            | ExprKind::Param(_)
            | ExprKind::Value(_)
            | ExprKind::Unit(_)
            | ExprKind::Neg(_)
            | ExprKind::Arith { .. } => {
                if x.ty.string.is_some() {
                    Early::No
                } else {
                    Early::Yes
                }
            }
            ExprKind::Cast { .. } => Early::No,
            ExprKind::Func {
                f:
                    Func::BeginOfPeriod
                    | Func::EndOfPeriod
                    | Func::DateAdd
                    | Func::DateDiff
                    | Func::Year
                    | Func::Quarter
                    | Func::Month
                    | Func::DayOfYear
                    | Func::Day
                    | Func::Week
                    | Func::WeekDay
                    | Func::Hour
                    | Func::Minute
                    | Func::Second,
                ..
            } => Early::Yes,
            ExprKind::Func {
                f:
                    Func::Substring
                    | Func::StringLength
                    | Func::TrimL
                    | Func::TrimR
                    | Func::TrimAll
                    | Func::Left
                    | Func::Right
                    | Func::StrFind
                    | Func::Upper
                    | Func::Lower
                    | Func::StrReplace,
                ..
            } => Early::WhenTrue,
            ExprKind::Func {
                f: Func::IsNull, ..
            } => Early::WhenFalse,
            _ => Early::Unknown,
        };
        form = match (&form, of) {
            (Early::Unknown, _) | (_, Early::Unknown) => Early::Unknown,
            (Early::WhenTrue, Early::WhenFalse) | (Early::WhenFalse, Early::WhenTrue) => {
                Early::Unknown
            }
            (Early::WhenTrue, _) | (_, Early::WhenTrue) => Early::WhenTrue,
            (Early::WhenFalse, _) | (_, Early::WhenFalse) => Early::WhenFalse,
            (Early::No, _) | (_, Early::No) => Early::No,
            _ => Early::Yes,
        };
    });
    form
}

fn is_plain(v: &QValue) -> bool {
    matches!(
        v,
        QValue::Undefined
            | QValue::Bool(_)
            | QValue::Number(_)
            | QValue::Date(_)
            | QValue::String(_)
            | QValue::Ref { .. }
    )
}

fn same_value(a: &QValue, b: &QValue) -> Option<Option<bool>> {
    Some(match (a, b) {
        (QValue::Null, _) | (_, QValue::Null) => None,
        (QValue::Undefined, QValue::Undefined) => Some(true),
        (QValue::String(a), QValue::String(b)) if a == b => Some(true),
        (QValue::Bool(a), QValue::Bool(b)) => Some(a == b),
        (QValue::Number(a), QValue::Number(b)) => Some(a == b),
        (QValue::Date(a), QValue::Date(b)) => Some(a.ticks() == b.ticks()),
        (QValue::Ref { .. }, QValue::Ref { .. }) => Some(a == b),
        (QValue::String(_), QValue::String(_)) => return None,
        _ if is_plain(a) && is_plain(b) => Some(false),
        _ => return None,
    })
}

fn reads_no_row(e: &Expr) -> bool {
    let mut fixed = true;
    visit_expr(e, true, &mut |x| {
        fixed &= !matches!(
            x.kind,
            ExprKind::Col { .. }
                | ExprKind::KeyRef(_)
                | ExprKind::LocalKey { .. }
                | ExprKind::AggRef(_)
                | ExprKind::OuterKey { .. }
                | ExprKind::Out(_)
                | ExprKind::InQuery { .. }
                | ExprKind::SectionAgg { .. }
        );
    });
    fixed
}

#[derive(Clone, Copy)]
pub(super) enum Rows {
    Caller,
    Temp,
    First,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Period,
    Recorder,
    Unknown,
}

impl Lower<'_> {
    pub(super) fn records_in_known_order(&mut self, r: &Rel, to: Rows) -> R<()> {
        let mut read = Vec::new();
        read_in_order(r, Above::default(), &mut read);
        for InOrder {
            v,
            grouped,
            sorted,
            joined,
        } in read
        {
            let known = match grouped {
                true => match to {
                    Rows::Caller => sorted,
                    Rows::Temp => true,
                    Rows::First => false,
                },
                false => {
                    !self.records_are_separated(v)
                        || (!joined && self.reading(v)? != Reading::Unknown)
                }
            };
            if !known && self.records_are_separated(v) {
                return Err(later(ORDER));
            }
        }
        Ok(())
    }

    fn records_are_separated(&self, v: &RegisterVtS) -> bool {
        self.storage
            .table(v.table)
            .is_some_and(|main| !self.map.table(main).separators.is_empty())
    }

    fn reading(&mut self, v: &RegisterVtS) -> R<Reading> {
        let said = self.said(v)?;
        if said.unknown {
            return Ok(Reading::Unknown);
        }
        let both = said.start && said.end;
        if let Some(recorder) = said.recorder {
            return Ok(match recorder {
                Named::One if said.ext => Reading::Period,
                Named::One if !both => Reading::Recorder,
                Named::Several | Named::Type if !both && !said.ext && !said.kind => {
                    Reading::Recorder
                }
                _ => Reading::Unknown,
            });
        }
        if said.periods && !both {
            return Ok(Reading::Unknown);
        }
        for (f, values) in &said.lists {
            let role = (self.schema.table(v.table).fields)
                .get(usize::from(f.0))
                .map(|f| f.role);
            if said.ext
                && *values
                && matches!(
                    role,
                    Some(FieldRole::Std(StdRole::AccountDr | StdRole::AccountCr))
                )
            {
                continue;
            }
            let ext = role.is_some_and(|role| ext_name(role).is_some());
            let led = match both {
                true => self.leads(v, *f, true)?,
                false => ext || self.leads(v, *f, false)?,
            };
            if led {
                return Ok(Reading::Unknown);
            }
        }
        Ok(Reading::Period)
    }

    fn leads(&mut self, v: &RegisterVtS, field: QFieldId, period: bool) -> R<bool> {
        let vt = self.schema.table(v.table);
        let at = (vt.fields.iter())
            .position(|f| f.role == FieldRole::Std(StdRole::Period))
            .ok_or_else(|| crate::ExecError::Fatal("records without a period".into()))?;
        let at = QFieldId(p16(at as i64)?);
        let (Plan::Col((_, field)), Plan::Col((_, at))) =
            (&*self.plan(v.table, field)?, &*self.plan(v.table, at)?)
        else {
            return Ok(!period);
        };
        let Some(main) = self.storage.table(v.table) else {
            return internal("accounting records without main storage");
        };
        let key = [*field, *at];
        let key = key.get(..if period { 2 } else { 1 }).unwrap_or(&[]);
        let indexes = &self.map.table(main).indexes;
        Ok(indexes.iter().any(|ix| {
            ix.fields
                .get(ix.prefix..)
                .is_some_and(|f| f.starts_with(key))
        }))
    }

    fn said(&self, v: &RegisterVtS) -> R<Said> {
        let bounded = |e: &Option<Expr>| -> R<bool> {
            let Some(e) = e else { return Ok(false) };
            let value = const_value(e, &self.b.params, &self.b.values)?;
            Ok(value.is_none() || bound_of(value.as_ref()) != Bnd::None)
        };
        let [start, end] = &v.bounds;
        let mut said = Said {
            start: bounded(start)?,
            end: bounded(end)?,
            ..Said::default()
        };
        let fields = &self.schema.table(v.table).fields;
        let column = |e: &Expr| match &e.kind {
            ExprKind::Col {
                src,
                col: ColSel::Field(f),
            } if *src == v.inner => fields.get(usize::from(f.0)).map(|q| (*f, q.role)),
            _ => None,
        };
        let named = |e: &Expr| {
            let mut found = false;
            visit_expr(e, true, &mut |x| {
                found |= matches!(
                    column(x),
                    Some((_, FieldRole::Std(StdRole::Period | StdRole::Recorder)))
                );
            });
            found
        };
        let plain = |role: FieldRole, e: &Expr| -> R<bool> {
            Ok(role != FieldRole::Std(StdRole::Period)
                || const_value(e, &self.b.params, &self.b.values)?
                    .is_none_or(|v| matches!(v, QValue::Date(_))))
        };
        let apart = |e: &Expr| match &e.kind {
            ExprKind::Compare(_, a, b) => {
                column(a).is_some() && self.count_of(b).is_some()
                    || column(b).is_some() && self.count_of(a).is_some()
            }
            ExprKind::InList {
                l,
                hierarchy: false,
                rhs,
                ..
            } => {
                l.len() == 1
                    && l.iter().all(|l| column(l).is_some())
                    && rhs.iter().all(|e| self.count_of(e).is_some())
            }
            ExprKind::IsNull { l, .. } => column(l).is_some(),
            _ => false,
        };
        let cond = v
            .cond
            .as_ref()
            .map(|e| self.settled(e, Place::True, &[]))
            .transpose()?;
        let mut all: Vec<&Expr> = cond.iter().collect();
        let settled = |e: &Expr| {
            let mut free = Vec::new();
            row_free(e, &mut free);
            free.is_empty() || reads_no_row(e)
        };
        let by_ext = |e: &Expr| {
            matches!(&e.kind, ExprKind::Compare(CmpOp::Eq, a, b)
                if self.count_of(b).is_some()
                    && column(a).is_some_and(|(_, role)| ext_name(role).is_some()))
        };
        let mut open = false;
        while let Some(e) = all.pop() {
            match &e.kind {
                ExprKind::And(parts) => all.extend(parts),
                ExprKind::Compare(op, a, b) => match (column(a), column(b)) {
                    (Some((field, role)), None) if self.count_of(b).is_some() => {
                        said.unknown |= !plain(role, b)?;
                        said.compare(field, role, *op);
                    }
                    (None, Some((field, role))) if self.count_of(a).is_some() => {
                        said.unknown |= !plain(role, a)?;
                        said.compare(field, role, flipped(*op));
                    }
                    _ => {
                        said.unknown |= named(e);
                        for x in [a, b] {
                            if let ExprKind::Func { args, .. } = &x.kind
                                && let [x] = args.as_slice()
                                && let Some((field, role)) = column(x)
                                && ext_name(role).is_some()
                            {
                                said.lists.push((field, false));
                            }
                        }
                    }
                },
                ExprKind::Between {
                    l,
                    not: false,
                    lo,
                    hi,
                } if self.count_of(lo).is_some() && self.count_of(hi).is_some() => {
                    if let Some((field, role)) = column(l) {
                        said.unknown |= !plain(role, lo)? || !plain(role, hi)?;
                        said.compare(field, role, CmpOp::Ge);
                        said.compare(field, role, CmpOp::Le);
                    } else {
                        said.unknown |= named(l);
                    }
                }
                ExprKind::InList {
                    l,
                    not: false,
                    hierarchy,
                    rhs,
                } => {
                    said.unknown |= rhs.iter().any(named);
                    let [l] = l.as_slice() else {
                        said.unknown |= l.iter().any(named);
                        continue;
                    };
                    let Some((field, role)) = column(l) else {
                        said.unknown |= named(l);
                        continue;
                    };
                    let count = (rhs.iter())
                        .map(|e| self.count_of(e))
                        .sum::<Option<usize>>()
                        .filter(|_| !hierarchy);
                    match (count, role) {
                        (Some(0 | 1), _) => said.compare(field, role, CmpOp::Eq),
                        (Some(_), FieldRole::Std(StdRole::Recorder)) => {
                            said.recorder = said.recorder.max(Some(Named::Several));
                        }
                        (None, FieldRole::Std(StdRole::Recorder)) => {
                            said.recorder = said.recorder.max(Some(Named::Other));
                        }
                        (_, FieldRole::Std(StdRole::Period)) => said.periods = true,
                        _ => said.lists.push((field, count.is_some() || *hierarchy)),
                    }
                }
                ExprKind::InQuery {
                    l, not: false, q, ..
                } => {
                    visit_rel(q, &mut |x| said.unknown |= named(x));
                    let [l] = l.as_slice() else {
                        said.unknown |= l.iter().any(named);
                        continue;
                    };
                    match column(l) {
                        Some((_, FieldRole::Std(StdRole::Recorder))) => {
                            said.recorder = said.recorder.max(Some(Named::Other));
                        }
                        Some((_, FieldRole::Std(StdRole::Period))) => said.periods = true,
                        Some((field, _)) => said.lists.push((field, true)),
                        None => said.unknown |= named(l),
                    }
                }
                ExprKind::Refs { l, .. } => match column(l) {
                    Some((_, FieldRole::Std(StdRole::Recorder))) => {
                        said.recorder = said.recorder.max(Some(Named::Type));
                    }
                    Some((field, _)) => said.lists.push((field, false)),
                    None => said.unknown |= named(l),
                },
                ExprKind::Or(parts) => {
                    said.unknown |= parts.iter().all(named) && !parts.iter().all(&apart)
                        || !settled(e) && !parts.iter().all(|e| reads_no_row(e) || by_ext(e));
                    open |= !settled(e);
                }
                ExprKind::Not(x) => said.unknown |= named(x) && !apart(x) || !settled(x),
                ExprKind::InList { not: true, .. } | ExprKind::IsNull { not: true, .. } => {
                    said.unknown |= named(e) && !apart(e);
                }
                _ => said.unknown |= named(e) || !settled(e),
            }
        }
        said.unknown |= open && said.recorder.is_some();
        Ok(said)
    }

    fn settled(&self, e: &Expr, place: Place, given: &Given) -> R<Expr> {
        let bool_lit = |v: bool| Expr {
            kind: ExprKind::Lit(QValue::Bool(v)),
            ty: QType::boolean().with_null(),
        };
        if place != Place::Value
            && let Some(v) = self.truth(e, given)?
        {
            return Ok(bool_lit(v.unwrap_or(place == Place::False)));
        }
        let told = |e: &Expr| match &e.kind {
            ExprKind::Lit(QValue::Bool(b)) => Some(*b),
            _ => None,
        };
        let value = |e: &Expr| self.settled(e, Place::Value, given).map(Box::new);
        let kind = match &e.kind {
            ExprKind::And(parts) | ExprKind::Or(parts) if place != Place::Value => {
                let or = matches!(e.kind, ExprKind::Or(_));
                let mut left = Vec::with_capacity(parts.len());
                for part in parts {
                    let part = self.settled(part, place, given)?;
                    match told(&part) {
                        Some(v) if v == or => return Ok(bool_lit(or)),
                        Some(_) => {}
                        None => left.push(part),
                    }
                }
                match <[Expr; 1]>::try_from(left) {
                    Ok([one]) => return Ok(one),
                    Err(left) if left.is_empty() => return Ok(bool_lit(!or)),
                    Err(left) if or => ExprKind::Or(left),
                    Err(left) => ExprKind::And(left),
                }
            }
            ExprKind::Not(x) if place != Place::Value => {
                let under = match place {
                    Place::False => Place::True,
                    _ => Place::False,
                };
                let x = self.settled(x, under, given)?;
                match told(&x) {
                    Some(v) => return Ok(bool_lit(!v)),
                    None => ExprKind::Not(Box::new(x)),
                }
            }
            ExprKind::Compare(op, a, b) => ExprKind::Compare(*op, value(a)?, value(b)?),
            ExprKind::IsNull { l, not } => ExprKind::IsNull {
                l: value(l)?,
                not: *not,
            },
            ExprKind::Case {
                operand: Some(x),
                whens,
                else_,
            } if reads_no_row(x) => {
                let whens = whens.iter().map(|(when, then)| {
                    let when = Expr {
                        kind: ExprKind::Compare(CmpOp::Eq, x.clone(), Box::new(when.clone())),
                        ty: QType::boolean().with_null(),
                    };
                    (when, then.clone())
                });
                let e = Expr {
                    kind: ExprKind::Case {
                        operand: None,
                        whens: whens.collect(),
                        else_: else_.clone(),
                    },
                    ty: e.ty.clone(),
                };
                return self.settled(&e, place, given);
            }
            ExprKind::Case {
                operand,
                whens,
                else_,
            } => {
                let mut left = Vec::with_capacity(whens.len());
                let mut other = else_.as_deref();
                for (when, then) in whens {
                    let when = match operand {
                        None => self.settled(when, Place::True, given)?,
                        Some(_) => when.clone(),
                    };
                    match told(&when).filter(|_| operand.is_none()) {
                        Some(true) => {
                            other = Some(then);
                            break;
                        }
                        Some(false) => {}
                        None => left.push((when, self.settled(then, place, given)?)),
                    }
                }
                let other = match (other, place) {
                    (Some(x), _) => Some(self.settled(x, place, given)?),
                    (None, Place::Value) => None,
                    (None, place) => Some(bool_lit(place == Place::False)),
                };
                if left.is_empty() {
                    return Ok(other.unwrap_or(Expr {
                        kind: ExprKind::Lit(QValue::Null),
                        ty: e.ty.clone(),
                    }));
                }
                ExprKind::Case {
                    operand: operand.clone(),
                    whens: left,
                    else_: other.map(Box::new),
                }
            }
            _ => return Ok(e.clone()),
        };
        let settled = Expr {
            kind,
            ty: e.ty.clone(),
        };
        Ok(match self.truth(&settled, given)? {
            Some(v) if place != Place::Value => bool_lit(v.unwrap_or(place == Place::False)),
            _ => settled,
        })
    }

    fn truth(&self, e: &Expr, given: &Given) -> R<Option<Option<bool>>> {
        if let Some((_, v)) = given.iter().find(|(x, _)| x == e) {
            return Ok(*v);
        }
        let all = |parts: &[Expr], or: bool| -> R<Option<Option<bool>>> {
            let mut value = Some(Some(!or));
            for part in parts {
                match self.truth(part, given)? {
                    Some(Some(v)) if v == or => return Ok(Some(Some(or))),
                    Some(Some(_)) => {}
                    Some(None) => value = value.map(|_| None),
                    None => value = None,
                }
            }
            Ok(value)
        };
        Ok(match &e.kind {
            ExprKind::And(parts) => all(parts, false)?,
            ExprKind::Or(parts) => all(parts, true)?,
            ExprKind::Not(x) => self.truth(x, given)?.map(|v| v.map(|v| !v)),
            ExprKind::IsNull { l, not } => const_value(l, &self.b.params, &self.b.values)?
                .map(|v| Some((v == QValue::Null) != *not)),
            ExprKind::Compare(CmpOp::Eq, a, b) => self.same(a, b)?,
            ExprKind::Compare(CmpOp::Ne, a, b) => self.same(a, b)?.map(|v| v.map(|v| !v)),
            ExprKind::Compare(op, a, b) => self.ordered(*op, a, b)?.map(Some),
            ExprKind::Between { l, not, lo, hi } => {
                let (from, to) = (
                    self.ordered(CmpOp::Ge, l, lo)?,
                    self.ordered(CmpOp::Le, l, hi)?,
                );
                from.zip(to).map(|(a, b)| Some((a && b) != *not))
            }
            _ => match const_value(e, &self.b.params, &self.b.values)? {
                Some(QValue::Bool(v)) => Some(Some(v)),
                Some(QValue::Null) => Some(None),
                _ => None,
            },
        })
    }

    fn same(&self, a: &Expr, b: &Expr) -> R<Option<Option<bool>>> {
        for (a, b) in [(a, b), (b, a)] {
            if let (
                ExprKind::Func {
                    f: Func::ValueType,
                    args,
                },
                ExprKind::Lit(QValue::Type(ty)),
            ) = (&a.kind, &b.kind)
            {
                let [arg] = args.as_slice() else {
                    return Ok(None);
                };
                let Some(value) = const_value(arg, &self.b.params, &self.b.values)? else {
                    return Ok(None);
                };
                let of = match ty.refs.as_slice() {
                    [] => None,
                    [of] => match self.storage.ref_number(*of) {
                        Some(of) => Some(of),
                        None => return Ok(None),
                    },
                    _ => return Ok(None),
                };
                return Ok(match value {
                    QValue::Ref { table, .. } => Some(Some(of == Some(table))),
                    QValue::Undefined if !ty.refs.is_empty() => Some(Some(false)),
                    QValue::Bool(_) => Some(Some(ty.boolean)),
                    QValue::Number(_) => Some(Some(ty.number.is_some())),
                    QValue::String(_) => Some(Some(ty.string.is_some())),
                    QValue::Date(_) => Some(Some(ty.date.is_some())),
                    _ => None,
                });
            }
        }
        Ok(
            match (
                const_value(a, &self.b.params, &self.b.values)?,
                const_value(b, &self.b.params, &self.b.values)?,
            ) {
                (Some(a), Some(b)) => same_value(&a, &b),
                _ => None,
            },
        )
    }

    fn early_by_values(&self, e: &Expr) -> R<Early> {
        let string = |e: &Expr| -> R<Option<bool>> {
            Ok(const_value(e, &self.b.params, &self.b.values)?
                .map(|v| matches!(v, QValue::String(_))))
        };
        Ok(match &e.kind {
            ExprKind::Compare(_, a, b) => match (string(a)?, string(b)?) {
                (Some(true), Some(false)) | (Some(false), Some(true)) => Early::Yes,
                _ => early(e),
            },
            ExprKind::Between { l, lo, hi, .. } => match (string(l)?, string(lo)?, string(hi)?) {
                (Some(l), Some(lo), Some(hi)) if l != lo || l != hi => Early::Unknown,
                _ => early(e),
            },
            _ => early(e),
        })
    }

    fn ordered(&self, op: CmpOp, a: &Expr, b: &Expr) -> R<Option<bool>> {
        let order = match (
            const_value(a, &self.b.params, &self.b.values)?,
            const_value(b, &self.b.params, &self.b.values)?,
        ) {
            (Some(QValue::Date(a)), Some(QValue::Date(b))) => a.ticks().cmp(&b.ticks()),
            (Some(QValue::Number(a)), Some(QValue::Number(b))) => a.cmp(&b),
            (Some(QValue::String(a)), Some(QValue::String(b))) if a == b => {
                std::cmp::Ordering::Equal
            }
            _ => return Ok(None),
        };
        Ok(Some(match op {
            CmpOp::Lt => order.is_lt(),
            CmpOp::Le => order.is_le(),
            CmpOp::Gt => order.is_gt(),
            CmpOp::Ge => order.is_ge(),
            CmpOp::Eq => order.is_eq(),
            CmpOp::Ne => order.is_ne(),
        }))
    }

    fn count_of(&self, e: &Expr) -> Option<usize> {
        match &e.kind {
            ExprKind::Lit(_) | ExprKind::Value(_) => Some(1),
            ExprKind::Param(slot) => match self.b.params.get(usize::from(*slot))? {
                PBound::Set(s) => Some(s.values.len()),
                PBound::Rows(r) => Some(r.rows.len()),
                PBound::Value(_) => Some(1),
            },
            _ => reads_no_row(e).then_some(1),
        }
    }

    fn over_any_ext(&self, v: &RegisterVtS, cond: &Expr, given: &Given) -> R<Expr> {
        let fields = &self.schema.table(v.table).fields;
        let name_of = |src: SrcId, col: &ColSel| match col {
            ColSel::Field(f) if src == v.inner => fields
                .get(usize::from(f.0))
                .and_then(|q| ext_name(q.role))
                .map(|(side, n, kind)| ((side, n), kind)),
            _ => None,
        };
        let mut parts = Vec::new();
        let cond = self.settled(cond, Place::True, given)?;
        let reads_ext = |e: &Expr| {
            let mut found = false;
            visit_expr(e, true, &mut |x| {
                found |=
                    matches!(&x.kind, ExprKind::Col { src, col } if name_of(*src, col).is_some());
            });
            found
        };
        let mut free = Vec::new();
        match &cond.kind {
            ExprKind::And(parts) => parts.iter().filter(|e| reads_ext(e)).for_each(|e| {
                row_free(e, &mut free);
            }),
            _ if reads_ext(&cond) => row_free(&cond, &mut free),
            _ => {}
        }
        for x in free {
            if given.iter().any(|(e, _)| e == x) {
                continue;
            }
            let form = self.early_by_values(x)?;
            let values = match form {
                Early::No => continue,
                Early::Yes => [Some(Some(true)), Some(Some(false)), Some(None)],
                Early::WhenTrue if !self.records_are_separated(v) => {
                    [Some(Some(true)), None, Some(None)]
                }
                Early::WhenFalse if !self.records_are_separated(v) => {
                    [None, Some(Some(false)), Some(None)]
                }
                _ => return Err(later(NAMES)),
            };
            if given.len() >= MAX_GIVEN {
                return Err(later(NAMES));
            }
            let mut any = Vec::new();
            for (i, value) in values.into_iter().enumerate() {
                let told = match i {
                    0 => x.kind.clone(),
                    1 => ExprKind::Not(Box::new(x.clone())),
                    _ => ExprKind::IsNull {
                        l: Box::new(x.clone()),
                        not: false,
                    },
                };
                let told = Expr {
                    kind: told,
                    ty: QType::boolean().with_null(),
                };
                let mut given = given.to_vec();
                given.push((x.clone(), value));
                any.push(Expr {
                    kind: ExprKind::And(vec![told, self.over_any_ext(v, &cond, &given)?]),
                    ty: QType::boolean().with_null(),
                });
            }
            return Ok(Expr {
                kind: ExprKind::Or(any),
                ty: QType::boolean().with_null(),
            });
        }
        let mut all = vec![&cond];
        while let Some(e) = all.pop() {
            match &e.kind {
                ExprKind::And(both) => all.extend(both),
                _ => parts.push(e.clone()),
            }
        }
        let mut groups: Vec<(Vec<ExtName>, Vec<Expr>)> = Vec::new();
        let mut out = Vec::new();
        for mut part in parts.into_iter().rev() {
            let mut inside = false;
            visit_expr(&part, true, &mut |x| {
                if let ExprKind::InQuery { q: rel, .. } | ExprKind::SectionAgg { rel, .. } = &x.kind
                {
                    visit_rel(rel, &mut |x| {
                        inside |= matches!(&x.kind, ExprKind::Col { src, col } if name_of(*src, col).is_some());
                    });
                }
            });
            if inside {
                return Err(later(NAMES));
            }
            let mut names = Vec::new();
            part.columns_mut(&mut |src, col| {
                if let Some((name, _)) = name_of(src, col)
                    && !names.contains(&name)
                {
                    names.push(name);
                }
            });
            if names.is_empty() {
                out.push(part);
                continue;
            }
            let mut group = (names, vec![part]);
            let (same, other): (Vec<_>, Vec<_>) = groups
                .into_iter()
                .partition(|(g, _): &(Vec<ExtName>, _)| g.iter().any(|n| group.0.contains(n)));
            groups = other;
            for (names, parts) in same {
                for name in names {
                    if !group.0.contains(&name) {
                        group.0.push(name);
                    }
                }
                group.1.splice(0..0, parts);
            }
            groups.push(group);
        }
        let field = |side, n, kind| {
            fields
                .iter()
                .position(|q| ext_name(q.role) == Some((side, n, kind)))
                .and_then(|i| u16::try_from(i).ok())
                .map(QFieldId)
        };
        for (names, parts) in groups {
            let mut taken = vec![Vec::new()];
            for (side, _) in &names {
                let numbers: Vec<u8> = (1..=u8::MAX)
                    .take_while(|n| field(*side, *n, true).is_some())
                    .collect();
                if taken.len().saturating_mul(numbers.len()) > MAX_TAKEN {
                    return Err(later(NAMES));
                }
                taken = taken
                    .iter()
                    .flat_map(|t: &Vec<u8>| {
                        numbers.iter().map(move |n| {
                            let mut t = t.clone();
                            t.push(*n);
                            t
                        })
                    })
                    .collect();
            }
            let mut any = Vec::new();
            for numbers in taken {
                let given = |name: ExtName| {
                    let i = names.iter().position(|n| *n == name)?;
                    numbers.get(i).copied()
                };
                let mut whole = Vec::new();
                for (side, n) in &names {
                    let kind = given((*side, *n))
                        .and_then(|n| field(*side, n, true))
                        .and_then(|f| Some((f, fields.get(usize::from(f.0))?)));
                    let Some((f, q)) = kind else {
                        return internal("an ext dimension without its kind");
                    };
                    whole.push(Expr {
                        kind: ExprKind::IsNull {
                            l: Box::new(Expr {
                                kind: ExprKind::Col {
                                    src: v.inner,
                                    col: ColSel::Field(f),
                                },
                                ty: q.ty.clone().with_null(),
                            }),
                            not: true,
                        },
                        ty: QType::boolean(),
                    });
                }
                for part in &parts {
                    let mut part = part.clone();
                    part.columns_mut(&mut |src, col| {
                        let to = name_of(src, col)
                            .and_then(|(name, kind)| field(name.0, given(name)?, kind));
                        if let Some(f) = to {
                            *col = ColSel::Field(f);
                        }
                    });
                    whole.push(part);
                }
                any.push(Expr {
                    kind: ExprKind::And(whole),
                    ty: QType::boolean().with_null(),
                });
            }
            out.push(Expr {
                kind: ExprKind::Or(any),
                ty: QType::boolean().with_null(),
            });
        }
        Ok(match <[Expr; 1]>::try_from(out) {
            Ok([one]) => one,
            Err(out) => Expr {
                kind: ExprKind::And(out),
                ty: QType::boolean().with_null(),
            },
        })
    }

    pub(super) fn records(&mut self, v: &RegisterVtS) -> R<Row> {
        self.added = self.added.saturating_add(6);
        let Some(table) = self.storage.table(v.table) else {
            return internal("accounting records without main storage");
        };
        if v.top.is_some()
            && self.records_are_separated(v)
            && (v.order.is_some() || self.reading(v)? == Reading::Unknown)
        {
            return Err(later(TOP));
        }
        let vt = self.schema.table(v.table);
        let mut cond = (v.cond.as_ref())
            .map(|cond| self.over_any_ext(v, cond, &[]))
            .transpose()?;
        let mut needed = std::collections::HashSet::new();
        if let Some(cond) = &mut cond {
            cond.columns_mut(&mut |src, col| {
                if let ColSel::Field(f) = col
                    && src == v.inner
                {
                    needed.insert(*f);
                }
            });
        }
        for src in [v.src, v.inner] {
            needed.extend(
                self.vt_used
                    .get(src.0 as usize)
                    .into_iter()
                    .flatten()
                    .copied(),
            );
        }
        let order: &[StdRole] = match self.records_are_separated(v) {
            true => match self.reading(v)? {
                Reading::Period => &OF_PERIOD,
                Reading::Recorder => &[StdRole::Recorder, StdRole::LineNumber],
                Reading::Unknown => &[],
            },
            false => &[],
        };
        if !order.is_empty() {
            for (i, f) in vt.fields.iter().enumerate() {
                if matches!(f.role, FieldRole::Std(role) if order.contains(&role)) {
                    needed.insert(QFieldId(p16(i as i64)?));
                }
            }
        }
        if v.bounds.iter().any(Option::is_some) {
            for (i, f) in vt.fields.iter().enumerate() {
                if matches!(
                    f.role,
                    FieldRole::Std(StdRole::Period | StdRole::PeriodAdjustment | StdRole::Recorder)
                ) {
                    needed.insert(QFieldId(p16(i as i64)?));
                }
            }
        }
        let required: Vec<_> = (0..vt.fields.len())
            .filter_map(|i| u16::try_from(i).ok().map(QFieldId))
            .filter(|f| needed.contains(f))
            .collect();
        self.slice_cols.insert(v.src, required.clone());
        self.slice_cols.insert(v.inner, required.clone());
        let mut stored = Vec::new();
        let mut plans = Vec::with_capacity(required.len());
        for f in &required {
            let plan = self.plan(v.table, *f)?;
            let mut fields = Vec::new();
            plan.needs(&mut fields);
            for (input, field) in fields {
                if input != table {
                    return internal("accounting record field in another storage input");
                }
                if !stored.contains(&field) {
                    stored.push(field);
                }
            }
            plans.push(plan);
        }
        let mut projection = Vec::with_capacity(plans.len());
        for plan in &plans {
            projection.push(plan_expr(plan, &mut |(_, field)| {
                stored
                    .iter()
                    .position(|f| *f == field)
                    .ok_or_else(|| crate::ExecError::Fatal("record scan field missing".into()))
                    .and_then(|i| p16(i as i64).map(PExpr::Col))
            })?);
        }
        let mut row = Row {
            signal: None,
            rel: RelL::Project {
                input: Box::new(RelL::Scan {
                    table,
                    fields: stored,
                }),
                exprs: projection,
            },
            width: required.len(),
            rep: Some(v.inner),
            keys: None,
        };
        self.set_level(v.inner);
        self.inner += 1;
        let result = (|| {
            let mut bounds = [Bnd::None; 2];
            for (out, e) in bounds.iter_mut().zip(&v.bounds) {
                if let Some(e) = e {
                    if !matches!(e.kind, ExprKind::Lit(_) | ExprKind::Param(_)) {
                        return internal("deferred accounting bound reached lowering");
                    }
                    let value =
                        const_value(e, &self.b.params, &self.b.values)?.ok_or_else(|| {
                            crate::ExecError::Fatal("record boundary is not a bound scalar".into())
                        })?;
                    *out = bound_of(Some(&value));
                }
            }
            if bounds != [Bnd::None; 2] {
                let column = |role| {
                    required
                        .iter()
                        .position(|f| {
                            vt.fields
                                .get(usize::from(f.0))
                                .is_some_and(|f| f.role == FieldRole::Std(role))
                        })
                        .ok_or_else(|| {
                            crate::ExecError::Fatal("record boundary field missing".into())
                        })
                        .and_then(|i| p16(i as i64).map(PExpr::Col))
                };
                let (period, recorder) = (column(StdRole::Period)?, column(StdRole::Recorder)?);
                let within = |bounds| PExpr::RecordInInterval {
                    period: Box::new(period.clone()),
                    recorder: Box::new(recorder.clone()),
                    bounds,
                };
                let adjusted = vt
                    .fields
                    .iter()
                    .any(|f| f.role == FieldRole::Std(StdRole::PeriodAdjustment));
                let pred = if adjusted {
                    adjusted_interval(bounds, &period, &column(StdRole::PeriodAdjustment)?, within)
                } else {
                    within(bounds)
                };
                row.rel = RelL::Filter {
                    input: row.take(),
                    pred,
                };
            }
            if let Some(condition) = &cond {
                row = self.filter_row(row, condition)?;
            }
            if !order.is_empty() {
                let mut keys = Vec::new();
                for role in order {
                    let at = required.iter().position(|f| {
                        vt.fields
                            .get(usize::from(f.0))
                            .is_some_and(|f| f.role == FieldRole::Std(*role))
                    });
                    if let Some(at) = at {
                        keys.push((PExpr::Col(p16(at as i64)?), false));
                    }
                }
                row.rel = RelL::Sort {
                    input: row.take(),
                    keys,
                };
                self.added = self.added.saturating_add(1);
            }
            if let Some(order) = &v.order {
                let key = self.expr(&order.expr, &mut row)?;
                if self.membership
                    && let Some(signal) = row.signal
                {
                    row.rel = RelL::CheckAccess {
                        input: row.take(),
                        signal,
                    };
                    self.added = self.added.saturating_add(1);
                }
                row.rel = RelL::Sort {
                    input: row.take(),
                    keys: vec![(key, order.desc)],
                };
            }
            if let Some(n) = v.top {
                row.rel = RelL::Top {
                    input: row.take(),
                    n,
                };
            }
            let mut exprs = (0..required.len())
                .map(|i| p16(i as i64).map(PExpr::Col))
                .collect::<R<Vec<_>>>()?;
            let signal = row
                .signal
                .map(|_| {
                    let i = exprs.len();
                    exprs.push(row.signal_expr());
                    p16(i as i64)
                })
                .transpose()?;
            row.width = exprs.len();
            row.rel = RelL::Project {
                input: row.take(),
                exprs,
            };
            row.signal = signal;
            row.rep = Some(v.src);
            self.set_level(v.src);
            Ok(row)
        })();
        self.inner -= 1;
        result
    }
}
