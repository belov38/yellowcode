use bsl_stdlib::{TypeDescription, cast_value};
use bsl_vm::{Arg, Exception, Execution, TypeId, Value};

pub(crate) fn to_field_type(
    ex: &mut Execution,
    td: &TypeDescription,
    v: Value,
) -> Result<Value, Exception> {
    if td.types().is_empty() {
        return Ok(v);
    }
    let has = |t: TypeId| td.types().contains(&t);
    if let Value::Object(o) = &v
        && !has(v.type_id())
        && let Some(refused) = o.cast_check()
    {
        return Err(ex.error(refused));
    }
    let converted = match &v {
        Value::Undefined => None,
        Value::Null => has(TypeId::NULL).then_some(v.clone()),
        Value::Bool(_) => first(
            ex,
            &v,
            &[
                (has(TypeId::BOOL), Kind::Same),
                (has(TypeId::STRING), Kind::Str),
                (has(TypeId::NUMBER), Kind::Num),
            ],
        )?,
        Value::Number(_) => first(
            ex,
            &v,
            &[
                (has(TypeId::NUMBER), Kind::Same),
                (has(TypeId::STRING), Kind::Str),
                (has(TypeId::BOOL), Kind::Bool),
            ],
        )?,
        Value::String(_) => first(
            ex,
            &v,
            &[
                (has(TypeId::STRING), Kind::Same),
                (has(TypeId::DATE), Kind::Date),
                (has(TypeId::NUMBER), Kind::Num),
                (has(TypeId::BOOL), Kind::Bool),
            ],
        )?,
        Value::Date(_) => first(
            ex,
            &v,
            &[
                (has(TypeId::DATE), Kind::Same),
                (has(TypeId::STRING), Kind::Str),
            ],
        )?,
        Value::Type(_) => first(
            ex,
            &v,
            &[
                (has(TypeId::TYPE), Kind::Same),
                (has(TypeId::STRING), Kind::Str),
            ],
        )?,
        Value::Object(_) => first(
            ex,
            &v,
            &[
                (has(v.type_id()), Kind::Same),
                (has(TypeId::STRING), Kind::Str),
            ],
        )?,
    };
    cast_value(ex, td, converted.unwrap_or(Value::Undefined))
}

#[derive(Clone, Copy)]
enum Kind {
    Same,
    Str,
    Num,
    Bool,
    Date,
}

fn first(
    ex: &mut Execution,
    v: &Value,
    kinds: &[(bool, Kind)],
) -> Result<Option<Value>, Exception> {
    for (on, kind) in kinds {
        if !on {
            continue;
        }
        let name = match kind {
            Kind::Same => return Ok(Some(v.clone())),
            Kind::Str => "Строка",
            Kind::Num => "Число",
            Kind::Bool => "Булево",
            Kind::Date => "Дата",
        };
        if let Ok(c) = ex.call_global(name, &mut [Arg::Val(v.clone())]) {
            return Ok(Some(c));
        }
    }
    Ok(None)
}
