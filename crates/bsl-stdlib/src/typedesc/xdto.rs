use super::{
    AllowedLength, AllowedSign, BinaryQualifiers, DateParts, DateQualifiers, NumberQualifiers,
    StringQualifiers, TypeDescription, idx, new_type_description, qualifiers::Qualifier,
};
use crate::xdto::{XdtoCodec, XdtoCtx, XdtoData, core, type_from_qname, type_qname};
use bsl_lib::xdto::QName;
use bsl_vm::{Arg, Exception, Execution, ObjRef, TypeId, TypeIdx, Value};
use std::{mem::size_of, sync::Arc};

struct Description;
struct Qualifiers(&'static str);

pub(crate) fn codecs() -> Vec<(TypeIdx, Arc<dyn XdtoCodec>)> {
    let mut codecs: Vec<(TypeIdx, Arc<dyn XdtoCodec>)> =
        vec![(idx("TypeDescription"), Arc::new(Description))];
    for name in [
        "NumberQualifiers",
        "StringQualifiers",
        "DateQualifiers",
        "BinaryDataQualifiers",
    ] {
        codecs.push((idx(name), Arc::new(Qualifiers(name))));
    }
    codecs
}

fn write_admission(
    ex: &mut Execution,
    td: &TypeDescription,
    s: &mut XdtoCtx,
) -> Result<(), Exception> {
    ex.charge(td.types().len() as u64)?;
    let mut bytes = (td.types().len() as u64)
        .saturating_mul(1024)
        .saturating_add(8192);
    for &ty in td.types() {
        let names = if let Some(app) = ex.runtime().types().app_type(ty) {
            app.xdto.as_ref().map_or(app.name_en.len(), |q| {
                q.namespace.len().saturating_add(q.name.len())
            })
        } else if let Some(index) = ex.runtime().types().catalog_type(ty) {
            let info = platform_catalog::catalog().type_info(index);
            info.xdto.as_ref().map_or(info.name_en.len(), |q| {
                q.namespace.len().saturating_add(q.name.len())
            })
        } else {
            0
        };
        bytes = bytes.saturating_add((names as u64).saturating_mul(4));
    }
    s.account(ex, bytes)
}

pub(crate) const UNKNOWN: &str = "{#}";
pub(crate) const NS_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

const REF_KINDS: [&str; 10] = [
    "CatalogRef",
    "DocumentRef",
    "EnumRef",
    "ChartOfCharacteristicTypesRef",
    "ChartOfAccountsRef",
    "ChartOfCalculationTypesRef",
    "ExchangePlanRef",
    "BusinessProcessRef",
    "BusinessProcessRoutePointRef",
    "TaskRef",
];

enum SetName<'a> {
    Kinds(&'a [&'static str]),
    Object(&'static str, &'a str),
}

fn set_name(clark: &str) -> Option<(SetName<'_>, String)> {
    let (ns, local) = clark.strip_prefix('{')?.split_once('}')?;
    if ns != NS_CONFIG {
        return None;
    }
    if matches!(local, "AnyRef" | "AnyIBRef") {
        return Some((SetName::Kinds(&REF_KINDS), format!("{{{NS_CONFIG}}}AnyRef")));
    }
    let name = if let Some(kind) = REF_KINDS.iter().position(|k| *k == local) {
        SetName::Kinds(&REF_KINDS[kind..=kind])
    } else if let Some(name) = local.strip_prefix("Characteristic.") {
        SetName::Object("ПланыВидовХарактеристик", name)
    } else {
        SetName::Object("ОпределяемыеТипы", local.strip_prefix("DefinedType.")?)
    };
    Some((name, clark.to_owned()))
}

fn unexpanded_platform_set(clark: &str) -> bool {
    clark
        .strip_prefix('{')
        .and_then(|c| c.split_once('}'))
        .is_some_and(|(ns, local)| {
            ns == NS_CONFIG
                && !local.contains('.')
                && ["Object", "RecordSet", "ValueManager"]
                    .iter()
                    .any(|suffix| local.ends_with(suffix))
        })
}

struct SetTypes {
    name: String,
    types: Vec<TypeId>,
    pattern: Option<TypeDescription>,
}

fn set_types(ex: &mut Execution, clark: &str) -> Result<Option<SetTypes>, Exception> {
    let Some((set, name)) = set_name(clark) else {
        return Ok(None);
    };
    match set {
        SetName::Kinds(kinds) => {
            let types = ex.runtime().types();
            let mut found = Vec::new();
            for n in 0.. {
                let t = TypeId(100_000 + n);
                let Some(app) = types.app_type(t) else { break };
                let Some(xdto) = app.xdto.as_ref().filter(|x| x.namespace == NS_CONFIG) else {
                    continue;
                };
                let Some((prefix, _)) = xdto.name.split_once('.') else {
                    continue;
                };
                if kinds.contains(&prefix) {
                    found.push(t);
                }
            }
            Ok(Some(SetTypes {
                name,
                types: found,
                pattern: None,
            }))
        }
        SetName::Object(collection, object) => {
            Ok(object_type(ex, collection, object)?.map(|td| SetTypes {
                name,
                types: td.types().to_vec(),
                pattern: Some(td),
            }))
        }
    }
}

pub(crate) fn types_of_set_entry(
    ex: &mut Execution,
    clark: &str,
) -> Result<Vec<TypeId>, Exception> {
    let local = clark.rsplit_once('}').map_or(clark, |(_, l)| l);
    if local.contains('.')
        && let Some(ty) = type_from_qname(ex, clark)
    {
        return Ok(vec![ty]);
    }
    Ok(set_types(ex, clark)?.map_or_else(Vec::new, |set| set.types))
}

pub fn types_of_set(ex: &mut Execution, name: &str) -> Result<Option<Vec<TypeId>>, Exception> {
    let set = set_types(ex, &format!("{{{NS_CONFIG}}}{name}"))?;
    Ok(set.map(|s| s.types))
}

fn object_type(
    ex: &mut Execution,
    collection: &str,
    name: &str,
) -> Result<Option<TypeDescription>, Exception> {
    if name.is_empty() || !ex.runtime().has_global_prop("Метаданные") {
        return Ok(None);
    }
    let md = ex.global_property("Метаданные")?;
    let objects = ex.get_member(&md, collection)?;
    let object = ex.call_method(&objects, "Найти", &mut [Arg::Val(Value::from(name))], true)?;
    if matches!(object, Value::Undefined) {
        return Ok(None);
    }
    let ty = ex.get_member(&object, "Тип")?;
    match super::type_description_of(&ty) {
        Some(td) => Ok(Some(td)),
        None => Err(ex.error(bsl_vm::HostError::not_implemented(
            "ОписаниеТипов",
            &format!("набор типов {collection}.{name}: Тип объекта не описание типов"),
        ))),
    }
}

impl XdtoCodec for Description {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        value: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(td) = value.as_any().downcast_ref::<TypeDescription>() else {
            return Err(s.mismatch(ex));
        };
        write_admission(ex, td, s)?;
        if td.sets().iter().any(|set| set.starts_with(UNKNOWN)) {
            return Err(ex.error(bsl_vm::HostError::not_implemented(
                "ОписаниеТипов",
                "XDTO описания с неизвестным набором типов",
            )));
        }
        let mut props = Vec::with_capacity(6);
        let mut types = Vec::with_capacity(td.types().len());
        ex.charge(td.types().len() as u64)?;
        for &ty in td.written_types() {
            if ty != TypeId::UNDEFINED {
                types.push(XdtoData::Value {
                    projection: None,
                    ty: QName::new(crate::xdto::XS, "QName"),
                    lexical: type_qname(ex, ty).clark(),
                    value: Value::Type(ty),
                });
            }
        }
        if !types.is_empty() {
            props.push(("Type".into(), types));
        }
        if !td.sets().is_empty() {
            let sets = td
                .sets()
                .iter()
                .map(|clark| {
                    let (ns, local) = clark
                        .strip_prefix('{')
                        .and_then(|c| c.split_once('}'))
                        .unwrap_or(("", clark));
                    XdtoData::Value {
                        projection: None,
                        ty: QName::new(crate::xdto::XS, "QName"),
                        lexical: clark.clone(),
                        value: crate::values::xml_expanded_name::new_expanded_name(ns, local),
                    }
                })
                .collect();
            props.push(("TypeSet".into(), sets));
        }
        let (number, string, date, binary) = td.written_qualifiers();
        for (ty, q) in [
            (
                TypeId::NUMBER,
                Qualifier::Number(number.unwrap_or_default()),
            ),
            (
                TypeId::STRING,
                Qualifier::String(string.unwrap_or_default()),
            ),
            (TypeId::DATE, Qualifier::Date(date.unwrap_or_default())),
            (
                TypeId::of_catalog(idx("BinaryData")),
                Qualifier::Binary(binary.unwrap_or_default()),
            ),
        ] {
            if td.written_types().contains(&ty) {
                props.push((q.id().into(), vec![qualifier_data(q)]));
            }
        }
        Ok(XdtoData::Object {
            ty: core("TypeDescription"),
            props,
        })
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        data: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        let XdtoData::Object { props, .. } = data else {
            return Err(s.mismatch(ex));
        };
        ex.charge(props.len() as u64)?;
        let entries = prop(props, "Type").unwrap_or_default();
        ex.charge(entries.len() as u64)?;
        let mut input_bytes = 0u64;
        for entry in entries {
            if let XdtoData::Value { lexical, .. } = entry {
                input_bytes = input_bytes.saturating_add(lexical.len() as u64);
            }
        }
        s.account(ex, input_bytes.saturating_mul(2).saturating_add(256))?;
        let n = entries.len() as u64;
        ex.charge(n.saturating_mul(u64::from(n.max(1).ilog2()) + 1))?;
        ex.reserve(
            n.saturating_mul(4 * size_of::<TypeId>() as u64)
                .saturating_add(crate::collections::retained_rc_size::<TypeDescription>()),
        )?;
        let mut types = Vec::new();
        types
            .try_reserve_exact(entries.len())
            .map_err(|_| ex.out_of_memory())?;
        for entry in entries {
            let XdtoData::Value { lexical, .. } = entry else {
                return Err(s.mismatch(ex));
            };
            let ty = type_from_qname(ex, lexical)
                .ok_or_else(|| s.conversion_error(ex, lexical, &core("TypeDescription")))?;
            types.push(ty);
        }
        let direct = types.len();
        let mut beside = types.clone();
        let set_entries = prop(props, "TypeSet").unwrap_or_default();
        ex.charge(set_entries.len() as u64)?;
        let mut sets = Vec::new();
        let mut patterns = Vec::new();
        for entry in set_entries {
            let XdtoData::Value { lexical, .. } = entry else {
                return Err(s.mismatch(ex));
            };
            let local = lexical
                .rsplit_once('}')
                .map_or(lexical.as_str(), |(_, l)| l);
            if let Some(ty) = local
                .contains('.')
                .then(|| type_from_qname(ex, lexical))
                .flatten()
            {
                types.try_reserve(1).map_err(|_| ex.out_of_memory())?;
                types.push(ty);
                beside.push(ty);
                continue;
            }
            if let Some(set) = set_types(ex, lexical)? {
                ex.charge(set.types.len() as u64)?;
                s.account(
                    ex,
                    (set.types.len() as u64).saturating_mul(size_of::<TypeId>() as u64),
                )?;
                types
                    .try_reserve(set.types.len())
                    .map_err(|_| ex.out_of_memory())?;
                types.extend(set.types);
                if !sets.contains(&set.name) {
                    sets.push(set.name);
                }
                patterns.extend(set.pattern);
                continue;
            }
            if unexpanded_platform_set(lexical)
                || (!lexical.starts_with(&format!("{{{NS_CONFIG}}}"))
                    && type_from_qname(ex, lexical).is_some())
            {
                return Err(ex.error(bsl_vm::HostError::not_implemented(
                    "ОписаниеТипов",
                    &format!("набор типов {lexical} (нативно не снят)"),
                )));
            }
            let detail = crate::xdto::text_for(
                ex,
                crate::bind::msg::XDTO_MAPPING_MISSING,
                std::slice::from_ref(lexical),
            );
            let e = crate::xdto::headed(crate::bind::msg::XDTO_TYPE_MAPPING, &detail);
            return Err(s.fail(e));
        }
        let mut number = None;
        let mut string = None;
        let mut date = None;
        let mut binary = None;
        for (name, target) in [
            ("NumberQualifiers", &mut number),
            ("StringQualifiers", &mut string),
            ("DateQualifiers", &mut date),
            ("BinaryDataQualifiers", &mut binary),
        ] {
            if let Some(values) = prop(props, name) {
                if values.len() > 1 {
                    return Err(s.mismatch(ex));
                }
                if let Some(data) = values.first() {
                    *target = Some(read_qualifier(ex, data, name, s)?);
                }
            }
        }
        let own = (
            number.and_then(|q| match q {
                Qualifier::Number(q) => Some(q),
                _ => None,
            }),
            string.and_then(|q| match q {
                Qualifier::String(q) => Some(q),
                _ => None,
            }),
            date.and_then(|q| match q {
                Qualifier::Date(q) => Some(q),
                _ => None,
            }),
            binary.and_then(|q| match q {
                Qualifier::Binary(q) => Some(q),
                _ => None,
            }),
        );
        let (number, string, date, binary) = widened(&types[..direct], &patterns, own);
        Ok(new_type_description(
            TypeDescription::new(&types, number, string, date, binary, ex.runtime())
                .with_sets(sets, &beside, own),
        ))
    }

    fn xdto_type(&self) -> QName {
        core("TypeDescription")
    }
}

pub(crate) fn with_type_sets(
    ex: &mut Execution,
    mut types: Vec<TypeId>,
    sets: Vec<String>,
    own: Quals,
) -> Result<TypeDescription, Exception> {
    let direct = types.len();
    let mut names = Vec::new();
    let mut patterns = Vec::new();
    for clark in sets {
        let Some(set) = set_types(ex, &clark)? else {
            names.push(clark);
            continue;
        };
        ex.charge(set.types.len() as u64)?;
        ex.reserve((set.types.len() as u64).saturating_mul(4 * size_of::<TypeId>() as u64))?;
        types.extend(set.types);
        names.push(set.name);
        patterns.extend(set.pattern);
    }
    let beside = types.get(..direct).unwrap_or_default();
    let (number, string, date, binary) = widened(beside, &patterns, own);
    let td = TypeDescription::new(&types, number, string, date, binary, ex.runtime());
    Ok(td.with_sets(names, beside, own))
}

pub type Quals = (
    Option<NumberQualifiers>,
    Option<StringQualifiers>,
    Option<DateQualifiers>,
    Option<BinaryQualifiers>,
);

fn widened(direct: &[TypeId], patterns: &[TypeDescription], read: Quals) -> Quals {
    use super::qualifiers::{widen_date, widen_length, widen_number};
    let binary = TypeId::of_catalog(idx("BinaryData"));
    fn fold<Q: Copy>(
        own: Option<Q>,
        direct: bool,
        sets: impl Iterator<Item = Q>,
        widen: impl Fn(Q, Q) -> Q,
        default: Q,
    ) -> Option<Q> {
        let mut acc = direct.then(|| own.unwrap_or(default));
        for q in sets {
            acc = Some(acc.map_or(q, |a| widen(a, q)));
        }
        acc.or(own)
    }
    let of = |t: TypeId| patterns.iter().filter(move |p| p.types().contains(&t));
    let length = |a: StringQualifiers, b: StringQualifiers| {
        let (length, allowed) = widen_length((a.length, a.allowed), (b.length, b.allowed));
        StringQualifiers { length, allowed }
    };
    let blength = |a: BinaryQualifiers, b: BinaryQualifiers| {
        let (length, allowed) = widen_length((a.length, a.allowed), (b.length, b.allowed));
        BinaryQualifiers { length, allowed }
    };
    (
        fold(
            read.0,
            direct.contains(&TypeId::NUMBER),
            of(TypeId::NUMBER).map(TypeDescription::number),
            widen_number,
            NumberQualifiers::default(),
        ),
        fold(
            read.1,
            direct.contains(&TypeId::STRING),
            of(TypeId::STRING).map(TypeDescription::string),
            length,
            StringQualifiers::default(),
        ),
        fold(
            read.2,
            direct.contains(&TypeId::DATE),
            of(TypeId::DATE).map(TypeDescription::date),
            widen_date,
            DateQualifiers::default(),
        ),
        fold(
            read.3,
            direct.contains(&binary),
            of(binary).map(TypeDescription::binary),
            blength,
            BinaryQualifiers::default(),
        ),
    )
}

fn prop<'a>(props: &'a [(String, Vec<XdtoData>)], name: &str) -> Option<&'a [XdtoData]> {
    props
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, values)| values.as_slice())
}

fn scalar(ty: QName, lexical: &str, value: Value) -> XdtoData {
    XdtoData::Value {
        projection: None,
        ty,
        lexical: lexical.into(),
        value,
    }
}

fn decimal(value: u32) -> XdtoData {
    scalar(
        QName::new(crate::xdto::XS, "decimal"),
        &value.to_string(),
        Value::from(i64::from(value)),
    )
}

fn enumeration(ty: &str, lexical: &str) -> XdtoData {
    scalar(core(ty), lexical, Value::Undefined)
}

fn field(name: &str, value: XdtoData) -> (String, Vec<XdtoData>) {
    (name.into(), vec![value])
}

fn qualifier_data(q: Qualifier) -> XdtoData {
    let props = match q {
        Qualifier::Number(q) => vec![
            field("Digits", decimal(q.digits)),
            field("FractionDigits", decimal(q.fraction)),
            field(
                "AllowedSign",
                enumeration(
                    "AllowedSign",
                    if q.sign == AllowedSign::Any {
                        "Any"
                    } else {
                        "Nonnegative"
                    },
                ),
            ),
        ],
        Qualifier::String(StringQualifiers { length, allowed })
        | Qualifier::Binary(BinaryQualifiers { length, allowed }) => vec![
            field("Length", decimal(length)),
            field(
                "AllowedLength",
                enumeration(
                    "AllowedLength",
                    if allowed == AllowedLength::Variable {
                        "Variable"
                    } else {
                        "Fixed"
                    },
                ),
            ),
        ],
        Qualifier::Date(q) => vec![field(
            "DateFractions",
            enumeration(
                "DateFractions",
                match q.parts {
                    DateParts::Date => "Date",
                    DateParts::Time => "Time",
                    DateParts::DateTime => "DateTime",
                },
            ),
        )],
    };
    XdtoData::Object {
        ty: core(q.id()),
        props,
    }
}

fn read_qualifier(
    ex: &mut Execution,
    data: &XdtoData,
    name: &str,
    s: &mut XdtoCtx,
) -> Result<Qualifier, Exception> {
    let XdtoData::Object { props, .. } = data else {
        return Err(s.mismatch(ex));
    };
    ex.charge(props.len() as u64)?;
    let text = |name| match prop(props, name).and_then(|values| values.first()) {
        Some(XdtoData::Value { lexical, .. }) => Some(lexical.as_str()),
        _ => None,
    };
    let number = |name| {
        text(name)
            .filter(|text| text.len() <= 10)
            .and_then(|text| text.parse::<u32>().ok())
    };
    let q = match name {
        "NumberQualifiers" => {
            let (Some(digits), Some(fraction), Some(sign)) = (
                number("Digits"),
                number("FractionDigits"),
                text("AllowedSign"),
            ) else {
                return Err(s.mismatch(ex));
            };
            if digits > 64 || fraction > digits {
                return Err(s.mismatch(ex));
            }
            Qualifier::Number(NumberQualifiers {
                digits,
                fraction,
                sign: match sign {
                    "Any" => AllowedSign::Any,
                    "Nonnegative" => AllowedSign::Nonnegative,
                    _ => return Err(s.mismatch(ex)),
                },
            })
        }
        "StringQualifiers" | "BinaryDataQualifiers" => {
            let (Some(length), Some(allowed)) = (number("Length"), text("AllowedLength")) else {
                return Err(s.mismatch(ex));
            };
            let allowed = match allowed {
                "Variable" => AllowedLength::Variable,
                "Fixed" => AllowedLength::Fixed,
                _ => return Err(s.mismatch(ex)),
            };
            if name == "StringQualifiers" {
                Qualifier::String(StringQualifiers { length, allowed })
            } else {
                Qualifier::Binary(BinaryQualifiers { length, allowed })
            }
        }
        "DateQualifiers" => Qualifier::Date(DateQualifiers {
            parts: match text("DateFractions") {
                Some("Date") => DateParts::Date,
                Some("Time") => DateParts::Time,
                Some("DateTime") => DateParts::DateTime,
                _ => return Err(s.mismatch(ex)),
            },
        }),
        _ => return Err(s.mismatch(ex)),
    };
    Ok(q)
}

impl XdtoCodec for Qualifiers {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        value: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(&q) = value.as_any().downcast_ref::<Qualifier>() else {
            return Err(s.mismatch(ex));
        };
        s.account(ex, 4096)?;
        Ok(qualifier_data(q))
    }
    fn from_xdto(
        &self,
        ex: &mut Execution,
        data: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        let q = read_qualifier(ex, data, self.0, s)?;
        ex.reserve(crate::collections::retained_rc_size::<Qualifier>())?;
        Ok(q.value())
    }
    fn xdto_type(&self) -> QName {
        core(self.0)
    }
}
