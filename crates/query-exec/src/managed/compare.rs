use super::{
    collation::{CollationError, ManagedCollation},
    key::try_key_of,
};
use crate::eval::Kept;
use memory_budget::MemoryBudget;
use query_ir::Kinds;
use query_ir::managed_value::ValueRef;
use query_syntax::ast::CmpOp;
use std::cmp::Ordering;

pub fn rank(value: ValueRef<'_>) -> u8 {
    match value {
        ValueRef::Null => 0,
        ValueRef::Undefined => 1,
        ValueRef::Bool(_) => 2,
        ValueRef::Number(_) => 3,
        ValueRef::Date(_) => 4,
        ValueRef::String(_) => 5,
        ValueRef::Uuid(_) => 6,
        ValueRef::Ref { .. } => 8,
        ValueRef::Type(_) => 7,
        ValueRef::SysEnum(..) => 9,
        ValueRef::Binary(_) => 10,
        ValueRef::Storage(_) => 11,
        ValueRef::Nested(_) => 12,
        ValueRef::PointInTime(_) => 13,
    }
}

pub fn try_cmp(
    left: ValueRef<'_>,
    right: ValueRef<'_>,
    collator: &ManagedCollation,
    budget: &MemoryBudget,
) -> Result<Ordering, CollationError> {
    collator.check_budget(budget)?;
    match (left, right) {
        (ValueRef::Bool(a), ValueRef::Bool(b)) => return Ok(a.cmp(&b)),
        (ValueRef::Number(a), ValueRef::Number(b)) => return Ok(a.cmp(b)),
        (ValueRef::Date(a), ValueRef::Date(b)) => return Ok(a.ticks().cmp(&b.ticks())),
        (ValueRef::PointInTime(a), ValueRef::PointInTime(b)) => {
            return Ok(a
                .date
                .ticks()
                .cmp(&b.date.ticks())
                .then_with(|| a.reference.cmp(&b.reference)));
        }
        _ => {}
    }
    let left_rank = rank(left);
    let order = left_rank.cmp(&rank(right));
    if order != Ordering::Equal || left_rank <= 1 {
        return Ok(order);
    }
    let left_key = try_key_of(left, collator, budget)?;
    let right_key = try_key_of(right, collator, budget)?;
    Ok(left_key.cmp(&right_key))
}

pub fn try_eq3(
    left: ValueRef<'_>,
    right: ValueRef<'_>,
    collator: &ManagedCollation,
    budget: &MemoryBudget,
) -> Result<Option<bool>, CollationError> {
    collator.check_budget(budget)?;
    if matches!(left, ValueRef::Null) || matches!(right, ValueRef::Null) {
        return Ok(None);
    }
    Ok(Some(
        try_cmp(left, right, collator, budget)? == Ordering::Equal,
    ))
}

pub(crate) fn compare_kept(
    op: CmpOp,
    kinds: Kinds,
    left: ValueRef<'_>,
    right: ValueRef<'_>,
) -> Option<bool> {
    let kept = |v: ValueRef<'_>| match v {
        ValueRef::PointInTime(m) => Kept::Moment(*m),
        ValueRef::Date(d) => Kept::Date(d.ticks()),
        ValueRef::Undefined => Kept::Undefined,
        _ => Kept::Null,
    };
    crate::eval::compare_kept(op, kinds, &kept(left), &kept(right))
}

pub fn try_compare(
    op: CmpOp,
    left: ValueRef<'_>,
    right: ValueRef<'_>,
    collator: &ManagedCollation,
    budget: &MemoryBudget,
) -> Result<Option<bool>, CollationError> {
    collator.check_budget(budget)?;
    if matches!(left, ValueRef::Null) || matches!(right, ValueRef::Null) {
        return Ok(None);
    }
    let order = match (left, right) {
        (ValueRef::PointInTime(a), ValueRef::PointInTime(b)) => a.compare(b),
        _ => try_cmp(left, right, collator, budget)?,
    };
    Ok(Some(match op {
        CmpOp::Eq => order == Ordering::Equal,
        CmpOp::Ne => order != Ordering::Equal,
        CmpOp::Lt => order == Ordering::Less,
        CmpOp::Gt => order == Ordering::Greater,
        CmpOp::Le => order != Ordering::Greater,
        CmpOp::Ge => order != Ordering::Less,
    }))
}
