use super::idx;
use crate::bind::{arg_number_or_mismatch, arg_value, type_mismatch};
use crate::collections::{not_implemented, property_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostObject, MemberId, Registry, SharedObject,
    SharedValue, TypeId, TypeImpl, Value,
};
use std::{any::Any, rc::Rc, sync::Arc};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AllowedSign {
    #[default]
    Any,
    Nonnegative,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AllowedLength {
    #[default]
    Variable,
    Fixed,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateParts {
    Date,
    Time,
    #[default]
    DateTime,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NumberQualifiers {
    pub digits: u32,
    pub fraction: u32,
    pub sign: AllowedSign,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StringQualifiers {
    pub length: u32,
    pub allowed: AllowedLength,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateQualifiers {
    pub parts: DateParts,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BinaryQualifiers {
    pub length: u32,
    pub allowed: AllowedLength,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Qualifier {
    Number(NumberQualifiers),
    String(StringQualifiers),
    Date(DateQualifiers),
    Binary(BinaryQualifiers),
}
impl Qualifier {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Number(_) => "NumberQualifiers",
            Self::String(_) => "StringQualifiers",
            Self::Date(_) => "DateQualifiers",
            Self::Binary(_) => "BinaryDataQualifiers",
        }
    }
    pub(super) fn value(self) -> Value {
        Value::Object(Rc::new(self))
    }
    pub(super) fn of(v: &Value) -> Option<&Self> {
        v.as_object()?.as_any().downcast_ref()
    }
}
fn enumeration(ty: &str, name: &str) -> Value {
    crate::enums::enum_value(idx(ty), name).unwrap_or_default()
}
impl HostObject for Qualifier {
    fn session_edges(&self, _: &mut dyn bsl_vm::SessionEdges) -> bool {
        true
    }
    fn session_transfer_supported(&self) -> bool {
        true
    }
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
    fn session_transfer(
        &self,
        out: &mut dyn bsl_vm::SessionExport,
    ) -> Result<Option<Box<dyn bsl_vm::SessionObject>>, Exception> {
        out.reserve(std::mem::size_of::<crate::session::Leaf<Self>>() as u64)?;
        Ok(Some(Box::new(crate::session::Leaf {
            value: *self,
            restore_bytes: crate::collections::retained_rc_size::<Self>(),
        })))
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(idx(self.id()))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let p = property_name(idx(self.id()), m);
        Ok(match (self, p) {
            (Self::Number(n), Some("Digits")) => Value::from(i64::from(n.digits)),
            (Self::Number(n), Some("FractionDigits")) => Value::from(i64::from(n.fraction)),
            (Self::Number(n), Some("AllowedSign")) => enumeration(
                "AllowedSign",
                if n.sign == AllowedSign::Any {
                    "Любой"
                } else {
                    "Неотрицательный"
                },
            ),
            (Self::String(s), Some("Length")) => Value::from(i64::from(s.length)),
            (Self::Binary(b), Some("Length")) => Value::from(i64::from(b.length)),
            (
                Self::String(StringQualifiers { allowed, .. })
                | Self::Binary(BinaryQualifiers { allowed, .. }),
                Some("AllowedLength"),
            ) => enumeration(
                "AllowedLength",
                if *allowed == AllowedLength::Fixed {
                    "Фиксированная"
                } else {
                    "Переменная"
                },
            ),
            (Self::Date(d), Some("DateFractions")) => enumeration(
                "DateFractions",
                match d.parts {
                    DateParts::Date => "Дата",
                    DateParts::Time => "Время",
                    DateParts::DateTime => "ДатаВремя",
                },
            ),
            _ => return Err(not_implemented(idx(self.id()), m).into()),
        })
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(idx(self.id()), m).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(idx(self.id()), m).into())
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<Self>()
                .is_some_and(|o| o == self),
        )
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(match self {
            Self::Number(n) => n
                .digits
                .wrapping_mul(37)
                .wrapping_add(n.fraction)
                .wrapping_mul(2)
                .wrapping_add(n.sign as u32) as i32,
            Self::String(s) => s.length.wrapping_mul(2).wrapping_add(s.allowed as u32) as i32,
            Self::Date(d) => d.parts as i32,
            Self::Binary(b) => b.length.wrapping_mul(2).wrapping_add(b.allowed as u32) as i32,
        })
    }
    fn to_shared(&self) -> Option<SharedValue> {
        Some(SharedValue::Object(Arc::new(*self)))
    }
}
impl SharedObject for Qualifier {
    fn to_value(&self, _: &mut Execution) -> Result<Value, Exception> {
        Ok(self.value())
    }
}
fn absent(ex: &mut Execution, args: &[Arg], pos: usize) -> CallResult<bool> {
    let Some(a) = args.get(pos) else {
        return Ok(true);
    };
    if matches!(arg_value(ex, Some(a))?, Value::Undefined) {
        return Err(type_mismatch(pos + 1).into());
    }
    Ok(false)
}

fn integer(ex: &mut Execution, args: &[Arg], pos: usize) -> CallResult<i64> {
    if absent(ex, args, pos)? {
        return Ok(0);
    }
    Ok(arg_number_or_mismatch(ex, args.get(pos), pos + 1)?.trunc_to_i64_saturating())
}
fn enum_name(
    ex: &mut Execution,
    args: &[Arg],
    pos: usize,
    ty: &str,
) -> CallResult<Option<&'static str>> {
    if absent(ex, args, pos)? {
        return Ok(None);
    }
    let v = arg_value(ex, args.get(pos))?;
    let e = crate::enums::as_enum_value(&v)
        .filter(|e| e.type_idx() == idx(ty))
        .ok_or_else(|| type_mismatch(pos + 1))?;
    Ok(Some(e.name_en()))
}
pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        idx("NumberQualifiers"),
        TypeImpl {
            ctor: Some(Arc::new(|ex, args| {
                let digits = integer(ex, args, 0)?.clamp(0, 64) as u32;
                let fraction = integer(ex, args, 1)?.clamp(0, i64::from(digits)) as u32;
                let sign = match enum_name(ex, args, 2, "AllowedSign")? {
                    None | Some("Any") => AllowedSign::Any,
                    Some(_) => AllowedSign::Nonnegative,
                };
                Ok(Qualifier::Number(NumberQualifiers {
                    digits,
                    fraction,
                    sign,
                })
                .value())
            })),
        },
    );
    for (id, binary) in [("StringQualifiers", false), ("BinaryDataQualifiers", true)] {
        reg.type_impl(
            idx(id),
            TypeImpl {
                ctor: Some(Arc::new(move |ex, args| {
                    let length = integer(ex, args, 0)?.max(0) as u64 as u32;
                    let allowed = match enum_name(ex, args, 1, "AllowedLength")? {
                        Some("Fixed") => AllowedLength::Fixed,
                        _ => AllowedLength::Variable,
                    };
                    Ok(if binary {
                        Qualifier::Binary(BinaryQualifiers { length, allowed })
                    } else {
                        Qualifier::String(StringQualifiers { length, allowed })
                    }
                    .value())
                })),
            },
        );
    }
    reg.type_impl(
        idx("DateQualifiers"),
        TypeImpl {
            ctor: Some(Arc::new(|ex, args| {
                let parts = match enum_name(ex, args, 0, "DateFractions")? {
                    Some("Date") => DateParts::Date,
                    Some("Time") => DateParts::Time,
                    _ => DateParts::DateTime,
                };
                Ok(Qualifier::Date(DateQualifiers { parts }).value())
            })),
        },
    );
}

pub(super) fn widen_number(a: NumberQualifiers, b: NumberQualifiers) -> NumberQualifiers {
    if a.digits == 0 || b.digits == 0 {
        return NumberQualifiers {
            digits: 0,
            fraction: 0,
            sign: widen_sign(a.sign, b.sign),
        };
    }
    let fraction = a.fraction.max(b.fraction);
    let int = (a.digits.saturating_sub(a.fraction)).max(b.digits.saturating_sub(b.fraction));
    let digits = int.saturating_add(fraction).min(64);
    NumberQualifiers {
        digits,
        fraction: fraction.min(64).min(digits),
        sign: widen_sign(a.sign, b.sign),
    }
}

fn widen_sign(a: AllowedSign, b: AllowedSign) -> AllowedSign {
    if a == AllowedSign::Nonnegative && b == AllowedSign::Nonnegative {
        AllowedSign::Nonnegative
    } else {
        AllowedSign::Any
    }
}

pub(super) fn widen_length(
    a: (u32, AllowedLength),
    b: (u32, AllowedLength),
) -> (u32, AllowedLength) {
    if a.0 == 0 || b.0 == 0 {
        return (0, AllowedLength::Variable);
    }
    let allowed = if a.1 == AllowedLength::Variable || b.1 == AllowedLength::Variable {
        AllowedLength::Variable
    } else {
        AllowedLength::Fixed
    };
    (a.0.max(b.0), allowed)
}

pub(super) fn widen_date(a: DateQualifiers, b: DateQualifiers) -> DateQualifiers {
    let bits = |p: DateParts| match p {
        DateParts::Date => 1u8,
        DateParts::Time => 2,
        DateParts::DateTime => 3,
    };
    DateQualifiers {
        parts: match bits(a.parts) | bits(b.parts) {
            1 => DateParts::Date,
            2 => DateParts::Time,
            _ => DateParts::DateTime,
        },
    }
}
