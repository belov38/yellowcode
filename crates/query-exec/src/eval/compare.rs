use std::cmp::Ordering;

use bsl_prim::Collation;
use query_ir::{Kinds, PExpr, QValue};
use query_syntax::Func;
use query_syntax::ast::CmpOp;

use crate::coll::{ExecCollation, Keys, infallible};
use crate::key::key_with;
use query_ir::ExecError;

pub fn rank(v: &QValue) -> u8 {
    match v {
        QValue::Null => 0,
        QValue::Undefined => 1,
        QValue::Bool(_) => 2,
        QValue::Number(_) => 3,
        QValue::Date(_) => 4,
        QValue::String(_) => 5,
        QValue::Uuid(_) => 6,
        QValue::Type(_) => 7,
        QValue::Ref { .. } => 8,
        QValue::SysEnum(..) => 9,
        QValue::Binary(_) => 10,
        QValue::Storage(_) => 11,
        QValue::Nested(_) => 12,
        QValue::PointInTime(_) => 13,
        QValue::Boundary(_) => 14,
    }
}

pub const UNKNOWN_CELL: &[u8] = b"\0cell of no query type\0";
pub const BY_TYPE: u8 = b'?';
pub const BY_VALUE: u8 = b'=';
pub const IN_ORDER: u8 = b'<';

pub(crate) fn unknown_cells(a: &QValue, b: &QValue) -> bool {
    matches!((a, b), (QValue::Storage(x), QValue::Storage(y)) if same_by_type(x, y))
}

pub(crate) fn unordered_cells(op: CmpOp, a: &QValue, b: &QValue) -> bool {
    matches!((a, b), (QValue::Storage(x), QValue::Storage(y)) if no_order(op, x, y))
}

pub(crate) fn no_order(op: CmpOp, x: &[u8], y: &[u8]) -> bool {
    let kind = |v: &[u8]| Some(*v.strip_prefix(UNKNOWN_CELL)?.first()?);
    !matches!(op, CmpOp::Eq | CmpOp::Ne)
        && x != y
        && kind(x)
            .zip(kind(y))
            .is_some_and(|kinds| kinds != (IN_ORDER, IN_ORDER))
}

pub(crate) fn same_by_type(x: &[u8], y: &[u8]) -> bool {
    x.strip_prefix(UNKNOWN_CELL)
        .is_some_and(|rest| rest.first() == Some(&BY_TYPE))
        && x == y
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ListTruth {
    unknown: bool,
    null: bool,
    alike: bool,
}

impl ListTruth {
    pub(crate) fn null_of_row(&mut self) {
        self.unknown = true;
    }

    pub(crate) fn unequal(&mut self, left: u8, item: u8) {
        self.unknown |= left == 0;
        self.null |= item == 0;
        self.alike |= item == left && (2..=5).contains(&item);
    }

    pub(crate) fn truth(self) -> Option<bool> {
        if self.unknown || (self.null && self.alike) {
            None
        } else {
            Some(false)
        }
    }
}

pub(crate) fn known_null(x: &PExpr) -> bool {
    match x {
        PExpr::Lit(v) => matches!(v, QValue::Null),
        PExpr::Neg(x) => known_null(x),
        PExpr::Arith { first, steps, .. } => {
            known_null(first) || steps.iter().any(|(_, x, _)| known_null(x))
        }
        PExpr::Func {
            f: Func::IsNull,
            args,
            ..
        } => args.iter().all(known_null),
        PExpr::Case {
            operand: None,
            whens,
            else_,
        } => {
            for (condition, value) in whens {
                match condition {
                    PExpr::Lit(QValue::Bool(true)) => return known_null(value),
                    PExpr::Lit(QValue::Bool(false)) => {}
                    _ => return false,
                }
            }
            else_.as_deref().is_none_or(known_null)
        }
        _ => false,
    }
}

pub fn cmp(a: &QValue, b: &QValue, c: &dyn Collation) -> Ordering {
    infallible(compare_cmp_with(a, b, c))
}

pub fn try_cmp(a: &QValue, b: &QValue, c: ExecCollation<'_>) -> Result<Ordering, ExecError> {
    compare_cmp_with(a, b, c)
}

pub(crate) fn compare_cmp_with<C: Keys>(
    a: &QValue,
    b: &QValue,
    c: C,
) -> Result<Ordering, C::Error> {
    Ok(match (a, b) {
        (QValue::Bool(x), QValue::Bool(y)) => x.cmp(y),
        (QValue::Number(x), QValue::Number(y)) => x.cmp(y),
        (QValue::Date(x), QValue::Date(y)) => x.ticks().cmp(&y.ticks()),
        (QValue::PointInTime(x), QValue::PointInTime(y)) => x
            .date
            .ticks()
            .cmp(&y.date.ticks())
            .then_with(|| x.reference.cmp(&y.reference)),
        _ => match rank(a).cmp(&rank(b)) {
            Ordering::Equal if rank(a) == 0 || rank(a) == 1 => Ordering::Equal,
            Ordering::Equal => key_with(a, c)?.cmp(&key_with(b, c)?),
            order => order,
        },
    })
}

pub fn eq3(a: &QValue, b: &QValue, c: &dyn Collation) -> Option<bool> {
    infallible(eq3_with(a, b, c))
}

pub fn try_eq3(a: &QValue, b: &QValue, c: ExecCollation<'_>) -> Result<Option<bool>, ExecError> {
    eq3_with(a, b, c)
}

fn eq3_with<C: Keys>(a: &QValue, b: &QValue, c: C) -> Result<Option<bool>, C::Error> {
    if matches!(a, QValue::Null) || matches!(b, QValue::Null) {
        return Ok(None);
    }
    Ok(Some(
        rank(a) == rank(b) && compare_cmp_with(a, b, c)? == Ordering::Equal,
    ))
}

pub fn compare(op: CmpOp, a: &QValue, b: &QValue, c: &dyn Collation) -> Option<bool> {
    infallible(compare_with(op, a, b, c))
}

pub(crate) enum Kept {
    Null,
    Undefined,
    Date(i64),
    Moment(query_ir::value::Moment),
}

impl Kept {
    fn of(v: &QValue) -> Kept {
        match v {
            QValue::PointInTime(m) => Kept::Moment(**m),
            QValue::Date(d) => Kept::Date(d.ticks()),
            QValue::Undefined => Kept::Undefined,
            _ => Kept::Null,
        }
    }

    fn date(&self) -> Option<i64> {
        match self {
            Kept::Moment(m) => Some(m.date.ticks()),
            Kept::Date(ticks) => Some(*ticks),
            Kept::Null | Kept::Undefined => None,
        }
    }
}

pub(crate) fn compare_kept(op: CmpOp, kinds: Kinds, left: &Kept, right: &Kept) -> Option<bool> {
    use Ordering::{Equal, Greater, Less};
    let moment = |v: &Kept| matches!(v, Kept::Moment(_));
    let undefined = |a: &Kept, b: &Kept| matches!(a, Kept::Undefined) && moment(b);
    let moments = match (left, right) {
        (Kept::Moment(a), Kept::Moment(b)) => Some(a.compare(b)),
        _ => None,
    };
    let dates = match (left.date(), right.date()) {
        (Some(a), Some(b)) => Some(a.cmp(&b)),
        _ => None,
    };
    let kinds_differ = match kinds {
        Kinds::None => false,
        Kinds::Stored {
            left_null,
            right_null,
        } => {
            let has_kind = |v: &Kept, null| null || !matches!(v, Kept::Null);
            moment(left) != moment(right)
                && has_kind(left, left_null)
                && has_kind(right, right_null)
        }
    };
    let equal = match (moments, dates) {
        _ if undefined(left, right) || undefined(right, left) => Some(false),
        _ if kinds_differ => Some(false),
        (Some(order), _) => Some(order == Equal),
        (None, Some(Less | Greater)) => Some(false),
        (None, _) => None,
    };
    let order = match (left, right) {
        (Kept::Undefined, Kept::Moment(_)) => Some(Less),
        (Kept::Moment(_), Kept::Undefined) => Some(Greater),
        _ => moments.or(dates.filter(|d| *d != Equal)),
    };
    match op {
        CmpOp::Eq => equal,
        CmpOp::Ne => equal.map(|e| !e),
        CmpOp::Lt => order.map(|o| o == Less),
        CmpOp::Gt => order.map(|o| o == Greater),
        CmpOp::Le => order.map(|o| o != Greater),
        CmpOp::Ge => order.map(|o| o != Less),
    }
}

pub(crate) fn compare_kept_values(
    op: CmpOp,
    kinds: Kinds,
    left: &QValue,
    right: &QValue,
) -> Option<bool> {
    compare_kept(op, kinds, &Kept::of(left), &Kept::of(right))
}

pub fn try_compare(
    op: CmpOp,
    a: &QValue,
    b: &QValue,
    c: ExecCollation<'_>,
) -> Result<Option<bool>, ExecError> {
    compare_with(op, a, b, c)
}

fn compare_with<C: Keys>(
    op: CmpOp,
    a: &QValue,
    b: &QValue,
    c: C,
) -> Result<Option<bool>, C::Error> {
    if matches!(a, QValue::Null) || matches!(b, QValue::Null) {
        return Ok(None);
    }
    let o = match (a, b) {
        (QValue::PointInTime(x), QValue::PointInTime(y)) => x.compare(y),
        _ => compare_cmp_with(a, b, c)?,
    };
    Ok(Some(match op {
        CmpOp::Eq => o == Ordering::Equal,
        CmpOp::Ne => o != Ordering::Equal,
        CmpOp::Lt => o == Ordering::Less,
        CmpOp::Gt => o == Ordering::Greater,
        CmpOp::Le => o != Ordering::Greater,
        CmpOp::Ge => o != Ordering::Less,
    }))
}
