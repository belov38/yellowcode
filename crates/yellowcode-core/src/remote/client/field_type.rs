use bsl_stdlib::{
    AllowedLength, AllowedSign, DateParts, DateQualifiers, NumberQualifiers, StringQualifiers,
    TypeDescription, cast_value,
};
use bsl_vm::{Arg, CallError, CallResult, Execution, HostError, TypeId, Value};
use onec_client::{FieldType, FormField, TypeName, Value as Sent};

use super::Shared;
use super::values::{from_vm, has_text, to_vm};

const SIMPLE: [(&str, TypeId); 4] = [
    ("9b6abf8b-0173-48e5-b0a0-83b21fcf63c5", TypeId::STRING),
    ("b0be78f2-0ee6-4d31-a3bb-77dd32ba5bec", TypeId::NUMBER),
    ("5d4125ad-f6e7-4313-be32-f71d0ab60915", TypeId::BOOL),
    ("aae38c48-a877-411c-a6d3-fbaa1f83c4bd", TypeId::DATE),
];

pub(super) fn reference_types(
    bridge: &Shared,
    k: usize,
    field: &FormField,
) -> Option<Vec<TypeName>> {
    let ids: Vec<&str> = field
        .ty
        .ids
        .iter()
        .filter(|id| simple(id).is_none())
        .map(String::as_str)
        .collect();
    bridge.borrow().run_at(k)?.reference_types(&ids)
}

pub(super) fn to_field(
    ex: &mut Execution,
    field: &FormField,
    refs: Option<&[TypeName]>,
    server: TypeId,
    v: Value,
) -> CallResult<Value> {
    let ids = &field.ty.ids;
    if ids.is_empty() {
        return Ok(v);
    }
    let types: Vec<TypeId> = ids.iter().filter_map(|id| simple(id)).collect();
    let object = matches!(v, Value::Object(_));
    if refs.is_none() && (types.is_empty() || object || matches!(v, Value::Type(_))) {
        return Ok(v);
    }
    let refs = refs.unwrap_or_default();
    let several = ids.len() > 1;
    if matches!(v, Value::Undefined | Value::Null) && several {
        return Ok(Value::Undefined);
    }
    if object {
        let of = match from_vm(ex, &v) {
            Ok(Sent::Ref(r)) => Some(r.type_name().clone()),
            Ok(Sent::EnumRef(e)) => Some(e.type_name().clone()),
            _ => None,
        };
        if of.is_some_and(|t| refs.contains(&t)) {
            return Ok(v);
        }
        if types.contains(&TypeId::STRING) {
            if !has_text(ex, &v) {
                let name = field.name_ru.as_deref().or(field.name.as_deref());
                let t = format!(
                    "{} (the presentation of a value the client did not read)",
                    name.unwrap_or(&field.id)
                );
                return Err(CallError::Exc(super::stop(ex, &t, false)));
            }
            let text = ex
                .call_global("Строка", &mut [Arg::Val(v)])
                .map_err(CallError::Exc)?;
            return fitted(ex, &field.ty, TypeId::STRING, text);
        }
    }
    for (t, how) in order(&v) {
        if !types.contains(t) {
            continue;
        }
        let given = match how {
            None => Ok(v.clone()),
            Some(name) => ex.call_global(name, &mut [Arg::Val(v.clone())]),
        };
        if let Ok(given) = given {
            return fitted(ex, &field.ty, *t, given);
        }
    }
    match (&types[..], refs) {
        _ if several => Ok(Value::Undefined),
        ([one], _) => fitted(ex, &field.ty, *one, Value::Undefined),
        (_, [one]) => empty_reference(ex, one, server),
        _ => Ok(Value::Undefined),
    }
}

fn empty_reference(ex: &Execution, t: &TypeName, server: TypeId) -> CallResult<Value> {
    let v = if t.local().starts_with("EnumRef.") {
        onec_client::EnumRef::new(t.clone(), "").map(Sent::EnumRef)
    } else {
        onec_client::Ref::new(t.clone(), onec_client::Uuid::from_bytes([0; 16])).map(Sent::Ref)
    };
    let v = v.map_err(|e| HostError::text(&e.to_string(), &e.to_string()))?;
    Ok(to_vm(ex, &v, server))
}

fn simple(id: &str) -> Option<TypeId> {
    SIMPLE
        .iter()
        .find(|(u, _)| u.eq_ignore_ascii_case(id))
        .map(|(_, t)| *t)
}

fn order(v: &Value) -> &'static [(TypeId, Option<&'static str>)] {
    match v {
        Value::Bool(_) => &[
            (TypeId::BOOL, None),
            (TypeId::STRING, Some("Строка")),
            (TypeId::NUMBER, Some("Число")),
        ],
        Value::Number(_) => &[
            (TypeId::NUMBER, None),
            (TypeId::STRING, Some("Строка")),
            (TypeId::BOOL, Some("Булево")),
        ],
        Value::String(_) => &[
            (TypeId::STRING, None),
            (TypeId::DATE, Some("Дата")),
            (TypeId::NUMBER, Some("Число")),
            (TypeId::BOOL, Some("Булево")),
        ],
        Value::Date(_) => &[(TypeId::DATE, None), (TypeId::STRING, Some("Строка"))],
        Value::Type(_) => &[(TypeId::STRING, Some("Строка"))],
        Value::Undefined | Value::Null | Value::Object(_) => &[],
    }
}

fn fitted(ex: &mut Execution, ty: &FieldType, t: TypeId, v: Value) -> CallResult<Value> {
    let td = TypeDescription::new(
        &[t],
        Some(NumberQualifiers {
            digits: ty.digits.unwrap_or(0),
            fraction: ty.fraction.unwrap_or(0),
            sign: if ty.nonnegative {
                AllowedSign::Nonnegative
            } else {
                AllowedSign::Any
            },
        }),
        Some(StringQualifiers {
            length: ty.length.unwrap_or(0),
            allowed: AllowedLength::Variable,
        }),
        Some(DateQualifiers {
            parts: match ty.date_fraction.as_deref() {
                Some("Date") => DateParts::Date,
                Some("Time") => DateParts::Time,
                _ => DateParts::DateTime,
            },
        }),
        None,
        ex.runtime(),
    );
    cast_value(ex, &td, v).map_err(CallError::Exc)
}
