use super::{AllowedLength, AllowedSign, DateParts, TypeDescription};
use crate::bind::parse_number;
use bsl_prim::{BslDate, Number, RoundMode, Str};
use bsl_vm::{Exception, Execution, TypeId, Value};

pub fn cast_value(ex: &mut Execution, td: &TypeDescription, v: Value) -> Result<Value, Exception> {
    if td.types.is_empty() || (td.keeps_undefined && matches!(v, Value::Undefined)) {
        return Ok(v);
    }
    let value = if td.contains(v.type_id()) {
        v
    } else if let Some(refused) = v.as_object().and_then(|o| o.cast_check()) {
        return Err(ex.error(refused));
    } else if is_point_in_time_only(td) && becomes_empty_point(&v) {
        return crate::values::moment::new_point_in_time(ex, BslDate::EMPTY, &Value::Undefined);
    } else if td.types.len() > 1 {
        if matches!(v, Value::Undefined | Value::Null) {
            return Ok(Value::Undefined);
        }
        let string = td.types.contains(&TypeId::STRING).then_some(TypeId::STRING);
        let mut converted = None;
        for t in string.iter().chain(&td.types) {
            converted = convert(ex, *t, &v)?;
            if converted.is_some() {
                break;
            }
        }
        match converted {
            Some(v) => v,
            None => return Ok(Value::Undefined),
        }
    } else {
        let [t] = td.types[..] else {
            return Ok(v);
        };
        let converted = match &v {
            Value::Undefined => None,
            v => convert(ex, t, v)?,
        };
        match converted {
            Some(v) => v,
            None => default(ex, t)?,
        }
    };
    match value {
        Value::Number(n) => {
            let q = td.number();
            if q.sign == AllowedSign::Nonnegative && n.is_negative() {
                return Ok(Value::Number(Number::zero()));
            }
            if q.digits == 0 {
                return Ok(Value::Number(n));
            }
            ex.reserve(n.size_hint_limbs().saturating_mul(32).saturating_add(256))?;
            let digits = q.digits.min(64);
            let fraction = q.fraction.min(digits);
            let mut n = n.round(i64::from(fraction), RoundMode::HalfAwayFromZero);
            let whole = digits - fraction;
            let mut maximum = if whole == 0 {
                "0".to_owned()
            } else {
                "9".repeat(whole as usize)
            };
            if fraction != 0 {
                maximum.push('.');
                maximum.push_str(&"9".repeat(fraction as usize));
            }
            let bound = Number::parse(&maximum).unwrap_or_else(Number::zero);
            if n.abs() > bound {
                n = if n.is_negative() { bound.neg() } else { bound };
            }
            Ok(Value::Number(n))
        }
        Value::String(s) => {
            let q = td.string();
            if q.length == 0 {
                return Ok(Value::String(s));
            }
            let limit = q.length as usize;
            let len = if q.allowed == AllowedLength::Fixed {
                limit
            } else {
                limit.min(s.len())
            };
            let mut units = adjusted_vec(ex, len)?;
            units.extend_from_slice(&s.units()[..s.len().min(limit)]);
            units.resize(len, u16::from(b' '));
            Ok(Value::String(Str::from_vec(units)))
        }
        Value::Date(d) => {
            let day = BslDate::TICKS_PER_SECOND * 86400;
            let ticks = match td.date().parts {
                DateParts::DateTime => d.ticks(),
                DateParts::Date => d.ticks() / day * day,
                DateParts::Time => d.ticks() % day,
            };
            Ok(Value::Date(
                BslDate::from_ticks(ticks).unwrap_or(BslDate::EMPTY),
            ))
        }
        v => {
            if let Some(bytes) = crate::values::binary_data_bytes(&v) {
                let q = td.binary();
                if q.length != 0 {
                    let limit = q.length as usize;
                    let len = if q.allowed == AllowedLength::Fixed {
                        limit
                    } else {
                        limit.min(bytes.len())
                    };
                    let mut adjusted = adjusted_vec(ex, len)?;
                    adjusted.extend_from_slice(&bytes[..bytes.len().min(limit)]);
                    adjusted.resize(len, 0);
                    return Ok(crate::values::new_binary_data(adjusted));
                }
            }
            Ok(v)
        }
    }
}

fn is_point_in_time_only(td: &TypeDescription) -> bool {
    td.types[..] == [TypeId::of_catalog(super::idx("PointInTime"))]
}

fn becomes_empty_point(v: &Value) -> bool {
    match v {
        Value::Undefined | Value::Number(_) | Value::String(_) | Value::Date(_) => true,
        Value::Object(_) => crate::values::boundary::is_boundary_of_date(v),
        _ => false,
    }
}

fn adjusted_vec<T>(ex: &mut Execution, len: usize) -> Result<Vec<T>, Exception> {
    const MAX_ADJUSTED_BYTES: u64 = 1 << 28;
    let bytes = (len as u64).saturating_mul(std::mem::size_of::<T>() as u64);
    if bytes > MAX_ADJUSTED_BYTES {
        return Err(ex.out_of_memory());
    }
    ex.reserve(bytes)?;
    ex.charge(bytes / 64)?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(|_| ex.out_of_memory())?;
    Ok(out)
}

fn convert(ex: &mut Execution, t: TypeId, v: &Value) -> Result<Option<Value>, Exception> {
    Ok(match (t, v) {
        (TypeId::STRING, _) => Some(Value::String(ex.present(v)?)),
        (TypeId::NUMBER, Value::String(s)) => parse_number(ex, s.units()).map(Value::Number),
        (TypeId::NUMBER, Value::Bool(b)) => Some(Value::Number(Number::from_u64(u64::from(*b)))),
        (TypeId::BOOL, Value::Number(n)) => Some(Value::Bool(!n.is_zero())),
        (TypeId::BOOL, Value::String(s)) => {
            let text = bsl_prim::fold_name(&s.to_string_lossy());
            match text.as_str() {
                "истина" | "true" | "да" | "yes" => Some(Value::Bool(true)),
                "ложь" | "false" | "нет" | "no" => Some(Value::Bool(false)),
                _ => None,
            }
        }
        (TypeId::DATE, Value::String(s)) => {
            bsl_intl::parse_date::date_from_string(s.units(), crate::bind::session_locale(ex))
                .ok()
                .map(Value::Date)
        }
        _ => None,
    })
}
fn default(ex: &mut Execution, t: TypeId) -> Result<Value, Exception> {
    let app = ex
        .runtime()
        .types()
        .app_type(t)
        .and_then(|a| a.default_value.clone());
    if let Some(v) = app {
        return v.to_value(ex);
    }
    Ok(match t {
        TypeId::NUMBER => Value::Number(Number::zero()),
        TypeId::STRING => Value::String(Str::from("")),
        TypeId::DATE => Value::Date(BslDate::EMPTY),
        TypeId::BOOL => Value::Bool(false),
        TypeId::NULL => Value::Null,
        TypeId::TYPE => Value::Type(TypeId::UNDEFINED),
        _ if t == TypeId::of_catalog(crate::collections::types().uuid) => {
            crate::values::new_uuid([0; 16])
        }
        _ if t == TypeId::of_catalog(crate::collections::types().binary) => {
            crate::values::new_binary_data(Vec::new())
        }
        _ => match instance_kind(ex, t) {
            Some(kind) => return new_instance(ex, kind),
            None => crate::enums::unfilled_value(t).unwrap_or(Value::Undefined),
        },
    })
}

#[derive(Clone, Copy)]
pub(crate) enum InstanceKind {
    Constructed(&'static str),
    Fixed(&'static str, &'static str),
    Settings(&'static str),
    Storage,
    Black,
    Refused(&'static str),
}

pub(crate) fn instance_kind(ex: &mut Execution, t: TypeId) -> Option<InstanceKind> {
    let idx = ex.runtime().types().catalog_type(t)?;
    let name = platform_catalog::catalog()
        .types()
        .get(usize::from(idx.0))?
        .name_ru
        .as_str();
    Some(match name {
        "Массив" => InstanceKind::Constructed("Массив"),
        "Структура" => InstanceKind::Constructed("Структура"),
        "Соответствие" => InstanceKind::Constructed("Соответствие"),
        "ТаблицаЗначений" => InstanceKind::Constructed("ТаблицаЗначений"),
        "СписокЗначений" => InstanceKind::Constructed("СписокЗначений"),
        "ДеревоЗначений" => InstanceKind::Constructed("ДеревоЗначений"),
        "ФиксированнаяСтруктура" => {
            InstanceKind::Constructed("ФиксированнаяСтруктура")
        }
        "ОписаниеТипов" => InstanceKind::Constructed("ОписаниеТипов"),
        "СтандартныйПериод" => InstanceKind::Constructed("СтандартныйПериод"),
        "Запрос" => InstanceKind::Constructed("Запрос"),
        "ТекстовыйДокумент" => InstanceKind::Constructed("ТекстовыйДокумент"),
        "Картинка" => InstanceKind::Constructed("Картинка"),
        "ТабличныйДокумент" => InstanceKind::Constructed("ТабличныйДокумент"),
        "ЧтениеXML" => InstanceKind::Constructed("ЧтениеXML"),
        "ЗаписьXML" => InstanceKind::Constructed("ЗаписьXML"),
        "ЗаписьJSON" => InstanceKind::Constructed("ЗаписьJSON"),
        "ГенераторСлучайныхЧисел" => {
            InstanceKind::Constructed("ГенераторСлучайныхЧисел")
        }
        "ФиксированныйМассив" => {
            InstanceKind::Fixed("ФиксированныйМассив", "Массив")
        }
        "ФиксированноеСоответствие" => {
            InstanceKind::Fixed("ФиксированноеСоответствие", "Соответствие")
        }
        "ХранилищеЗначения" => InstanceKind::Storage,
        "НастройкиКомпоновкиДанных" => {
            InstanceKind::Constructed("НастройкиКомпоновкиДанных")
        }
        "ОтборКомпоновкиДанных" => {
            InstanceKind::Constructed("ОтборКомпоновкиДанных")
        }
        "ПорядокКомпоновкиДанных" => InstanceKind::Settings("Порядок"),
        "ВыбранныеПоляКомпоновкиДанных" => {
            InstanceKind::Settings("Выбор")
        }
        "УсловноеОформлениеКомпоновкиДанных" => {
            InstanceKind::Settings("УсловноеОформление")
        }
        "ЗначенияПараметровДанныхКомпоновкиДанных" => {
            InstanceKind::Settings("ПараметрыДанных")
        }
        "Цвет" => InstanceKind::Black,
        "Шрифт" => InstanceKind::Refused("Шрифт"),
        "Граница" => InstanceKind::Refused("Граница"),
        "КлючИЗначение" => InstanceKind::Refused("КлючИЗначение"),
        _ => return None,
    })
}

pub(crate) fn new_instance(ex: &mut Execution, kind: InstanceKind) -> Result<Value, Exception> {
    match kind {
        InstanceKind::Constructed(name) => ex.construct_by_name(name, &mut []),
        InstanceKind::Fixed(fixed, mutable) => {
            let empty = ex.construct_by_name(mutable, &mut [])?;
            ex.construct_by_name(fixed, &mut [bsl_vm::Arg::Val(empty)])
        }
        InstanceKind::Settings(part) => {
            let settings = ex.construct_by_name("НастройкиКомпоновкиДанных", &mut [])?;
            ex.get_member(&settings, part)
        }
        InstanceKind::Storage => ex.construct_by_name(
            "ХранилищеЗначения",
            &mut [bsl_vm::Arg::Val(Value::Undefined)],
        ),
        InstanceKind::Black => {
            let zero = || bsl_vm::Arg::Val(Value::from(0i64));
            ex.construct_by_name("Цвет", &mut [zero(), zero(), zero()])
        }
        InstanceKind::Refused(name) => Err(ex.error(bsl_vm::HostError::not_implemented(
            name,
            "ЗначениеПоУмолчанию",
        ))),
    }
}

pub(crate) fn single_instance_kind(
    ex: &mut Execution,
    td: &TypeDescription,
) -> Option<InstanceKind> {
    match td.types[..] {
        [t] if !td.keeps_undefined => instance_kind(ex, t),
        _ => None,
    }
}

pub(crate) fn lazy_instance(
    ex: &mut Execution,
    td: &TypeDescription,
    value: &Value,
) -> Option<InstanceKind> {
    single_instance_kind(ex, td).filter(|_| !td.types.contains(&value.type_id()))
}
