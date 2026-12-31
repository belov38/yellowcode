use crate::process::ProcessError;
use bsl_vm::{Arg, Exception, Execution, TypeId, Value};
use md_model::{Configuration, MdKind};
use yellowcode_core::service::thin as w;

pub type Converted<T> = Result<Result<T, String>, ProcessError>;

fn fatal<T>(r: Result<T, Exception>) -> Result<Result<T, String>, ProcessError> {
    match r {
        Ok(v) => Ok(Ok(v)),
        Err(e @ Exception::Fatal(_)) => Err(e.into()),
        Err(_) => Ok(Err("a value that does not convert to its XML form".into())),
    }
}

pub(super) fn applied_name(ex: &Execution, t: TypeId) -> Option<String> {
    ex.runtime().types().app_type(t)?;
    ex.runtime()
        .app()
        .serializer()?
        .xdto_type(t)
        .map(|x| x.name)
}

fn is_reference(name: &str) -> bool {
    super::model::CALL_REF_KINDS
        .iter()
        .map(|(_, set)| *set)
        .chain([
            "ChartOfCharacteristicTypesRef",
            "ChartOfAccountsRef",
            "ChartOfCalculationTypesRef",
            "ExchangePlanRef",
            "BusinessProcessRef",
            "TaskRef",
        ])
        .any(|set| name.strip_prefix(set).is_some_and(|r| r.starts_with('.')))
}

fn type_name(ex: &mut Execution, v: &Value) -> String {
    match ex.present(&Value::Type(v.type_id())) {
        Ok(s) => s.to_string_lossy(),
        Err(_) => "?".into(),
    }
}

pub fn to_wire(ex: &mut Execution, cfg: &Configuration, v: &Value) -> Converted<w::Value> {
    to_wire_at(ex, cfg, v, 0, None)
}

pub fn to_wire_in(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
    place: &super::raised::Place<'_>,
) -> Converted<w::Value> {
    to_wire_at(ex, cfg, v, 0, Some(place))
}

fn to_wire_at(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
    depth: usize,
    place: Option<&super::raised::Place<'_>>,
) -> Converted<w::Value> {
    Ok(Ok(match v {
        Value::Undefined => w::Value::Undefined,
        Value::Null => w::Value::Null,
        Value::Bool(b) => w::Value::Bool(*b),
        Value::String(s) => w::Value::String(s.to_string_lossy()),
        Value::Number(_) => {
            let text = match fatal(bsl_stdlib::to_xml_string(ex, v))? {
                Ok(t) => t,
                Err(e) => return Ok(Err(e)),
            };
            match w::Decimal::parse(&text) {
                Ok(d) => w::Value::Number(d),
                Err(_) => return Ok(Err(format!("the number {text}"))),
            }
        }
        Value::Date(_) => {
            let text = match fatal(bsl_stdlib::to_xml_string(ex, v))? {
                Ok(t) => t,
                Err(e) => return Ok(Err(e)),
            };
            match w::Date::parse(&text) {
                Ok(d) => w::Value::Date(d),
                Err(_) => return Ok(Err(format!("the date {text}"))),
            }
        }
        Value::Type(_) => return serialized_to_wire(ex, v),
        Value::Object(_) => return object_to_wire(ex, cfg, v, depth, place),
    }))
}

fn object_to_wire(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
    depth: usize,
    place: Option<&super::raised::Place<'_>>,
) -> Converted<w::Value> {
    if let (Some(info), Some(place)) = (bsl_vm::error_info_of(v), place) {
        return Ok(Ok(w::Value::ErrorInfo(Some(super::raised::value(
            &info, place,
        )))));
    }
    let collection = bsl_stdlib::array_items(v).is_some()
        || bsl_stdlib::structure_fields(v).is_some()
        || bsl_stdlib::map_pairs(v).is_some()
        || bsl_stdlib::value_list_items(v).is_some();
    if collection && depth >= w::MAX_DEPTH {
        return Ok(Err(format!(
            "collections nested deeper than {}",
            w::MAX_DEPTH
        )));
    }
    let depth = depth + 1;
    if let Some(items) = bsl_stdlib::value_list_items(v) {
        let mut out = w::WireValueList::default();
        for (val, pres, check) in items {
            let wire_val = match to_wire_at(ex, cfg, &val, depth, place)? {
                Ok(x) => x,
                Err(e) => return Ok(Err(e)),
            };
            let mut item = w::WireListItem::new(wire_val);
            item.presentation = pres;
            item.check = check;
            if out.push(item).is_err() {
                return Ok(Err("СписокЗначений with too many items".into()));
            }
        }
        return Ok(Ok(w::Value::ValueList(out)));
    }
    if let Some(items) = bsl_stdlib::array_items(v) {
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            match to_wire_at(ex, cfg, item, depth, place)? {
                Ok(x) => out.push(x),
                Err(e) => return Ok(Err(e)),
            }
        }
        return Ok(Ok(w::Value::Array(if bsl_stdlib::is_fixed_array(v) {
            w::Array::fixed(out)
        } else {
            w::Array::new(out)
        })));
    }
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        let mut out = if bsl_stdlib::is_fixed_structure(v) {
            w::Structure::new_fixed()
        } else {
            w::Structure::new()
        };
        for (key, item) in &fields {
            let item = match to_wire_at(ex, cfg, item, depth, place)? {
                Ok(x) => x,
                Err(e) => return Ok(Err(e)),
            };
            if out.insert(key, item).is_err() {
                return Ok(Err(format!("the structure key {key}")));
            }
        }
        return Ok(Ok(w::Value::Structure(out)));
    }
    if let Some(pairs) = bsl_stdlib::map_pairs(v) {
        let mut out = if bsl_stdlib::is_fixed_map(v) {
            w::Map::new_fixed()
        } else {
            w::Map::new()
        };
        for (key, item) in &pairs {
            let (key, item) = match (
                to_wire_at(ex, cfg, key, depth, place)?,
                to_wire_at(ex, cfg, item, depth, place)?,
            ) {
                (Ok(k), Ok(i)) => (k, i),
                (Err(e), _) | (_, Err(e)) => return Ok(Err(e)),
            };
            if out.insert(key, item).is_err() {
                return Ok(Err("a key of a map that is not a primitive value".into()));
            }
        }
        return Ok(Ok(w::Value::Map(out)));
    }
    if let Some((ty, name)) = bsl_stdlib::api::system_enum_names(v) {
        return Ok(match w::call_enum(ty, name) {
            Some(t) => Ok(w::Value::SysEnum(t, name.to_owned())),
            None => Err(format!("the value {name} of the system enumeration {ty}")),
        });
    }
    if let Some((local, attrs, text)) = bsl_stdlib::api::ui_wire_parts(v) {
        return Ok(Ok(w::Value::Ui {
            local: local.to_owned(),
            attrs: attrs
                .into_iter()
                .map(|(k, a)| (k.to_owned(), ui_part(a)))
                .collect(),
            text: text.map(ui_part),
        }));
    }
    if ex.runtime().types().by_name("ValueStorage") == Some(v.type_id()) {
        return Ok(fatal(bsl_stdlib::to_xml_string(ex, v))?.map(w::Value::ValueStorage));
    }
    if ex.runtime().types().by_name("UUID") == Some(v.type_id()) {
        let text = match fatal(bsl_stdlib::to_xml_string(ex, v))? {
            Ok(t) => t,
            Err(e) => return Ok(Err(e)),
        };
        return Ok(match w::Uuid::parse(&text) {
            Ok(u) => Ok(w::Value::Uuid(u)),
            Err(_) => Err(format!("the unique identifier {text}")),
        });
    }
    if let Some(name) = applied_name(ex, v.type_id()).filter(|n| n.starts_with("EnumRef.")) {
        let text = match fatal(bsl_stdlib::to_xml_string(ex, v))? {
            Ok(t) => t,
            Err(e) => return Ok(Err(e)),
        };
        return Ok(match w::EnumRef::new(w::TypeName::config(&name), &text) {
            Ok(e) => Ok(w::Value::EnumRef(e)),
            Err(_) => Err(format!("the value {text} of {name}")),
        });
    }
    if let Some(name) = applied_name(ex, v.type_id()).filter(|n| is_reference(n)) {
        let text = match fatal(bsl_stdlib::to_xml_string(ex, v))? {
            Ok(t) => t,
            Err(e) => return Ok(Err(e)),
        };
        let reference = w::Uuid::parse(&text)
            .ok()
            .and_then(|u| w::Ref::new(w::TypeName::config(&name), u).ok());
        return Ok(match reference {
            Some(r) => Ok(w::Value::Ref(r)),
            None => Err(format!("the reference {name} {text}")),
        });
    }
    if ex.runtime().types().by_name("TypeDescription") == Some(v.type_id()) {
        return serialized_to_wire(ex, v);
    }
    if let Ok(library) = fatal(ex.global_property("БиблиотекаКартинок"))? {
        let mut picture = false;
        for o in cfg.of_kind(MdKind::CommonPicture) {
            let Ok(common) = fatal(ex.get_member(&library, &o.name))? else {
                continue;
            };
            if common.type_id() != v.type_id() {
                break;
            }
            picture = true;
            if bsl_vm::ops::equal(v, &common) {
                return Ok(Ok(w::Value::Picture(o.name.clone())));
            }
        }
        if picture || ex.runtime().types().by_name("Picture") == Some(v.type_id()) {
            return Ok(serialized_to_wire(ex, v)?
                .map_err(|_| "a picture that is not a picture of the library".into()));
        }
    }
    Ok(Err(format!("a value of the type {}", type_name(ex, v))))
}

fn serialized_to_wire(ex: &mut Execution, v: &Value) -> Converted<w::Value> {
    let text = match fatal(serialize(ex, v))? {
        Ok(Value::String(s)) => s.to_string_lossy(),
        _ => return Ok(Err(format!("a value of the type {}", type_name(ex, v)))),
    };
    Ok(w::parse_value_document(&text)
        .map_err(|e| format!("a value of the type {}: {e}", type_name(ex, v))))
}

fn serialize(ex: &mut Execution, v: &Value) -> Result<Value, Exception> {
    let explicit = bsl_stdlib::api::system_enum_value("НазначениеТипаXML", "Явное")
        .unwrap_or(Value::Undefined);
    let writer = ex.construct_by_name("ЗаписьXML", &mut [])?;
    ex.call_method(&writer, "УстановитьСтроку", &mut [], false)?;
    let serializer = ex.global_property("СериализаторXDTO")?;
    let args = &mut [
        Arg::Val(writer.clone()),
        Arg::Val(v.clone()),
        Arg::Val(explicit),
    ];
    ex.call_method(&serializer, "ЗаписатьXML", args, false)?;
    ex.call_method(&writer, "Закрыть", &mut [], true)
}

fn serialized_from_wire(ex: &mut Execution, v: &w::Value) -> Converted<Value> {
    let read = |ex: &mut Execution, text: &str| {
        let reader = ex.construct_by_name("ЧтениеXML", &mut [])?;
        let args = &mut [Arg::Val(Value::from(text))];
        ex.call_method(&reader, "УстановитьСтроку", args, false)?;
        ex.call_method(&reader, "Прочитать", &mut [], true)?;
        let serializer = ex.global_property("СериализаторXDTO")?;
        ex.call_method(&serializer, "ПрочитатьXML", &mut [Arg::Val(reader)], true)
    };
    let text = match w::value_document(v) {
        Ok(t) => t,
        Err(e) => return Ok(Err(e.to_string())),
    };
    Ok(fatal(read(ex, &text))?.map_err(|_| format!("the value {text}")))
}

fn ui_part(p: bsl_stdlib::api::WirePart) -> w::UiPart {
    match p {
        bsl_stdlib::api::WirePart::Plain(t) => w::UiPart::Plain(t),
        bsl_stdlib::api::WirePart::Name(ns, local) => w::UiPart::Name {
            ns: ns.to_owned(),
            local: local.to_owned(),
        },
    }
}

pub fn from_wire(ex: &mut Execution, v: &w::Value) -> Converted<Value> {
    Ok(Ok(match v {
        w::Value::Undefined => Value::Undefined,
        w::Value::Null => Value::Null,
        w::Value::Bool(b) => Value::Bool(*b),
        w::Value::String(s) => Value::from(s.as_str()),
        w::Value::Number(n) => {
            return fatal(bsl_stdlib::from_xml_string(ex, TypeId::NUMBER, n.as_str()));
        }
        w::Value::Date(d) => {
            return fatal(bsl_stdlib::from_xml_string(
                ex,
                TypeId::DATE,
                &d.to_string(),
            ));
        }
        w::Value::Ref(r) => {
            let name = r.type_name().local();
            let t = ex
                .runtime()
                .types()
                .by_name(name)
                .filter(|t| applied_name(ex, *t).as_deref() == Some(name));
            return match t {
                Some(t) => fatal(bsl_stdlib::from_xml_string(ex, t, &r.uuid().to_string())),
                None => Ok(Err(format!("the reference type {name}"))),
            };
        }
        w::Value::ValueList(l) => {
            let mut items = Vec::with_capacity(l.items().len());
            for item in l.items() {
                let val = match from_wire(ex, &item.value)? {
                    Ok(x) => x,
                    Err(e) => return Ok(Err(e)),
                };
                items.push((val, item.presentation.clone(), item.check));
            }
            bsl_stdlib::new_value_list(items)
        }
        w::Value::Array(a) => {
            let mut items = Vec::with_capacity(a.items.len());
            for item in &a.items {
                match from_wire(ex, item)? {
                    Ok(x) => items.push(x),
                    Err(e) => return Ok(Err(e)),
                }
            }
            if a.fixed {
                bsl_stdlib::new_fixed_array_of(items)
            } else {
                bsl_stdlib::new_array(items)
            }
        }
        w::Value::Structure(s) => {
            let mut fields = Vec::with_capacity(s.len());
            for (key, item) in s.props() {
                match from_wire(ex, item)? {
                    Ok(x) => fields.push((key.as_str(), x)),
                    Err(e) => return Ok(Err(e)),
                }
            }
            if s.is_fixed() {
                bsl_stdlib::new_fixed_structure_of(fields)
            } else {
                bsl_stdlib::new_structure(fields)
            }
        }
        w::Value::Map(m) => {
            let mut pairs = Vec::with_capacity(m.len());
            for (key, item) in m.pairs() {
                match (from_wire(ex, key)?, from_wire(ex, item)?) {
                    (Ok(k), Ok(i)) => pairs.push((k, i)),
                    (Err(e), _) | (_, Err(e)) => return Ok(Err(e)),
                }
            }
            if m.is_fixed() {
                bsl_stdlib::new_fixed_map(ex, pairs)
            } else {
                let map = bsl_stdlib::new_map();
                for (k, i) in pairs {
                    if let Err(e) = bsl_stdlib::map_put(ex, &map, k, i) {
                        return fatal(Err(ex.call_error(e)));
                    }
                }
                map
            }
        }
        w::Value::Uuid(u) => {
            return match ex.runtime().types().by_name("UUID") {
                Some(t) => fatal(bsl_stdlib::from_xml_string(ex, t, &u.to_string())),
                None => Ok(Err("the type UUID".into())),
            };
        }
        w::Value::ValueStorage(text) => {
            return match ex.runtime().types().by_name("ValueStorage") {
                Some(t) => fatal(bsl_stdlib::from_xml_string(ex, t, text)),
                None => Ok(Err("the type ValueStorage".into())),
            };
        }
        w::Value::EnumRef(e) => {
            let name = e.type_name().local();
            let t = ex
                .runtime()
                .types()
                .by_name(name)
                .filter(|t| applied_name(ex, *t).as_deref() == Some(name));
            return match t {
                Some(t) => fatal(bsl_stdlib::from_xml_string(ex, t, e.name())),
                None => Ok(Err(format!("the enumeration type {name}"))),
            };
        }
        w::Value::SysEnum(t, name) if w::call_enum(t.local(), name).as_ref() == Some(t) => {
            return Ok(bsl_stdlib::api::system_enum_value(t.local(), name)
                .ok_or_else(|| format!("the value {name} of {}", t.local())));
        }
        w::Value::Type(_) | w::Value::TypeDescription { .. } | w::Value::Picture(_) => {
            return serialized_from_wire(ex, v);
        }
        other => return Ok(Err(format!("a value of the kind {:?}", other.kind()))),
    }))
}
