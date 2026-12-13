use crate::json::{self, Json};
use crate::value::{Array, Kind, Map, Structure, Value};

const KEY_AND_VALUE: &str = "850AFA6F-5244-482F-9729-D78EC65FF607";
const STRING: &str = "9B6ABF8B-0173-48E5-B0A0-83B21FCF63C5";
const NUMBER: &str = "B0BE78F2-0EE6-4D31-A3BB-77DD32BA5BEC";
const BOOLEAN: &str = "5D4125AD-F6E7-4313-BE32-F71D0AB60915";
const DATE: &str = "AAE38C48-A877-411C-A6D3-FBAA1F83C4BD";
const UUID: &str = "FC01B5DF-97FE-449B-83D4-218A090E681E";
const STRUCTURE: &str = "4238019D-7E49-4FC9-91DB-B6B951D5CF8E";
const MAP: &str = "3D48FEAE-A9C6-4C5A-A099-9EB6477630C6";
const ARRAY: &str = "51E7A0D2-530B-11D4-B98A-008048DA3034";
const NULL: &str = "AF40A278-63BC-478E-91A8-19E0D16B10B5";

#[derive(Debug, Clone, PartialEq)]
pub struct ClientNotification {
    pub key: String,
    pub value: Value,
}

pub fn read_client_notification(body: &[u8]) -> Result<ClientNotification, String> {
    let root = json::parse_1c(body).map_err(|e| format!("{} at {}", e.message, e.offset))?;
    let Json::Object(members) = &root else {
        return Err(format!("a notification of {}", root.kind()));
    };
    let [(name, typed)] = members.as_slice() else {
        return Err("a notification with other members than Value".into());
    };
    if name != "Value" {
        return Err(format!("a notification with the member {name}"));
    }
    let (ty, v) = typed_of(typed)?;
    if ty != Some(KEY_AND_VALUE) {
        return Err(format!(
            "a notification of the type {}",
            ty.unwrap_or("undefined")
        ));
    }
    let Json::Object(kv) = v else {
        return Err(format!("a КлючИЗначение of {}", v.kind()));
    };
    let key = typed_value(member(kv, "#Key"), member(kv, "Key"))?;
    let value = typed_value(member(kv, "#Value"), member(kv, "Value"))?;
    match key {
        Value::String(key) => Ok(ClientNotification { key, value }),
        other => Err(format!("a notification whose key is {:?}", other.kind())),
    }
}

fn member<'a>(members: &'a [(String, Json)], name: &str) -> Option<&'a Json> {
    members.iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

fn typed_of(j: &Json) -> Result<(Option<&str>, &Json), String> {
    let Json::Object(m) = j else {
        return Err(format!("a typed value of {}", j.kind()));
    };
    let ty = match member(m, "#Value") {
        None => None,
        Some(Json::String(t)) => Some(t.as_str()),
        Some(other) => return Err(format!("a type of {}", other.kind())),
    };
    let v = member(m, "Value").ok_or("a typed value without Value")?;
    Ok((ty, v))
}

fn typed_value(ty: Option<&Json>, v: Option<&Json>) -> Result<Value, String> {
    let v = v.ok_or("a value missing")?;
    let ty = match ty {
        None => {
            return match v {
                Json::Undefined => Ok(Value::Undefined),
                other => Err(format!("a value without a type: {}", other.kind())),
            };
        }
        Some(Json::String(t)) => t.as_str(),
        Some(other) => return Err(format!("a type of {}", other.kind())),
    };
    let text = |kind: Kind| match v {
        Json::String(s) => Value::from_lexical(kind, s).map_err(|e| e.to_string()),
        other => Err(format!("{kind:?} of {}", other.kind())),
    };
    match ty.to_ascii_uppercase().as_str() {
        STRING => match v {
            Json::String(s) => Ok(Value::String(s.clone())),
            other => Err(format!("a string of {}", other.kind())),
        },
        NUMBER => match v {
            Json::Number(n) => Value::from_lexical(Kind::Number, n).map_err(|e| e.to_string()),
            _ => text(Kind::Number),
        },
        NULL => match v {
            Json::String(s) if s.is_empty() => Ok(Value::Null),
            other => Err(format!("a Null of {}", other.kind())),
        },
        DATE => text(Kind::Date),
        UUID => text(Kind::Uuid),
        BOOLEAN => match v {
            Json::Bool(b) => Ok(Value::Bool(*b)),
            other => Err(format!("a boolean of {}", other.kind())),
        },
        STRUCTURE => structure(v),
        MAP => map(v),
        ARRAY => array(v),
        other => Err(format!("a value of the type {other}: not observed")),
    }
}

fn structure(v: &Json) -> Result<Value, String> {
    let Json::Object(m) = v else {
        return Err(format!("a structure of {}", v.kind()));
    };
    let mut s = Structure::new();
    if m.is_empty() {
        return Ok(Value::Structure(s));
    }
    let Some(Json::Array(props)) = member(m, "Property") else {
        return Err("a structure without Property".into());
    };
    for p in props {
        let Json::Object(pm) = p else {
            return Err(format!("a property of {}", p.kind()));
        };
        let Some(Json::String(name)) = member(pm, "name") else {
            return Err("a property without a name".into());
        };
        let value = typed_value(member(pm, "#Value"), member(pm, "Value"))?;
        s.insert(name, value).map_err(|e| e.to_string())?;
    }
    Ok(Value::Structure(s))
}

fn map(v: &Json) -> Result<Value, String> {
    let Json::Object(m) = v else {
        return Err(format!("a map of {}", v.kind()));
    };
    let mut out = Map::new();
    if m.is_empty() {
        return Ok(Value::Map(out));
    }
    let Some(Json::Array(pairs)) = member(m, "pair") else {
        return Err("a map without pair".into());
    };
    for p in pairs {
        let Json::Object(pm) = p else {
            return Err(format!("a pair of {}", p.kind()));
        };
        let key = typed_value(member(pm, "#Key"), member(pm, "Key"))?;
        let value = typed_value(member(pm, "#Value"), member(pm, "Value"))?;
        out.insert(key, value).map_err(|e| e.to_string())?;
    }
    Ok(Value::Map(out))
}

fn array(v: &Json) -> Result<Value, String> {
    let Json::Object(m) = v else {
        return Err(format!("an array of {}", v.kind()));
    };
    if m.is_empty() {
        return Ok(Value::Array(Array::new(Vec::new())));
    }
    let (Some(Json::Array(types)), Some(Json::Array(values))) =
        (member(m, "#Value"), member(m, "Value"))
    else {
        return Err("an array without its types and values".into());
    };
    if types.len() != values.len() {
        return Err(format!(
            "an array of {} values with {} types",
            values.len(),
            types.len()
        ));
    }
    let items = types
        .iter()
        .zip(values)
        .map(|(t, v)| typed_value(Some(t), Some(v)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Array(Array::new(items)))
}
