use std::collections::BTreeSet;

use roxmltree::Node;

use crate::answer::NS_WS;
use crate::formdescr::{FormData, FormField, NS_UO, Slot};
use crate::metadata::{MdKind, MdType};
use crate::object::{Cell, ObjectError, cell, implied_type, uo_children};
use crate::session::{RandomSource, Session, SessionError};
use crate::value::{NS_CONFIG, Value};
use crate::write::{
    Answer, Applied, Assign, Input, Outcome, RawForm, WriteMode, WriteRequest, WriteResult,
    change_error, field_value, named, raw_form, read_answer, same_name, settable, value_xml,
};
use crate::xml::{self, escape_attr, escape_text};

#[derive(Debug, Clone, PartialEq)]
pub struct RecordAddress {
    pub register: String,
    pub key: Vec<Assign>,
}

pub fn register_of(name: &str) -> Option<(MdKind, &str)> {
    let (kind, rest) = name.split_once('.')?;
    let kind = MdKind::of_ru(kind).unwrap_or_else(|| MdKind::of_stem(kind));
    let register = matches!(
        kind,
        MdKind::InformationRegister | MdKind::AccumulationRegister
    ) || matches!(&kind, MdKind::Other(k) if k.ends_with("Register") || k.starts_with("Регистр"));
    (register && !rest.is_empty() && !rest.contains(['.', '(', ')'])).then_some((kind, rest))
}

pub fn writable_register(name: &str) -> Result<&str, String> {
    match register_of(name) {
        Some((MdKind::InformationRegister, n)) => Ok(n),
        Some(_) => Err(format!(
            "{name}: the records of this register are written by their recorder (a document): only the records of \
             an information register are written through its record form"
        )),
        None => Err(format!(
            "not a register: {name:?} (РегистрСведений.<Имя> or InformationRegister.<Name>)"
        )),
    }
}

fn split_parts(inner: &str) -> Result<Vec<&str>, String> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut start = 0;
    for (i, c) in inner.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| format!("an unpaired ')' in {inner:?}"))?;
            }
            ';' if !quoted && depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if quoted {
        return Err(format!("an unclosed '\"' in {inner:?}"));
    }
    if depth != 0 {
        return Err(format!("an unclosed '(' in {inner:?}"));
    }
    parts.push(&inner[start..]);
    Ok(parts)
}

fn part_value(v: &str) -> Result<String, String> {
    let v = v.trim();
    let Some(body) = v.strip_prefix('"') else {
        return Ok(v.to_string());
    };
    let body = body
        .strip_suffix('"')
        .ok_or_else(|| format!("a value in quotes ends without a quote: {v:?}"))?;
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' && chars.next_if_eq(&'"').is_none() {
            return Err(format!("a single quote inside a value in quotes: {v:?}"));
        }
        out.push(c);
    }
    Ok(out)
}

fn quoted(v: &str) -> String {
    let mut depth = 0i64;
    let balanced = v.chars().all(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth >= 0
    }) && depth == 0;
    let plain = balanced && !v.contains([';', '"']) && v.trim() == v;
    if plain {
        v.to_string()
    } else {
        format!("\"{}\"", v.replace('"', "\"\""))
    }
}

impl RecordAddress {
    pub fn parse(text: &str) -> Result<RecordAddress, String> {
        let bad = || {
            format!(
                "not a record: {text:?} (<Вид>.<Имя>(<Поле>=<значение>; …), e.g. \
                 РегистрСведений.Имя(Период=2026-11-28; Измерение=значение))"
            )
        };
        let (register, rest) = text.split_once('(').ok_or_else(bad)?;
        let inner = rest.strip_suffix(')').ok_or_else(bad)?;
        let register = register.trim();
        register_of(register).ok_or_else(bad)?;
        if inner.trim().is_empty() {
            return Err(format!(
                "{text}: a record is given by the parts of its key (the period, the dimensions)"
            ));
        }
        let mut key = Vec::new();
        {
            for part in split_parts(inner)? {
                let (name, value) = part
                    .split_once('=')
                    .ok_or_else(|| format!("not a part of a key: {part:?} (Поле=значение)"))?;
                let name = name.trim();
                if name.is_empty() {
                    return Err(format!("a part of a key without a name: {part:?}"));
                }
                if key.iter().any(|a: &Assign| same_name(&a.name, name)) {
                    return Err(format!("the part {name} of the key is given twice"));
                }
                key.push(Assign {
                    name: name.to_string(),
                    input: Input::Text(part_value(value)?),
                });
            }
        }
        Ok(RecordAddress {
            register: register.to_string(),
            key,
        })
    }

    pub fn text(&self) -> String {
        let parts: Vec<String> = self
            .key
            .iter()
            .map(|a| match &a.input {
                Input::Text(t) => format!("{}={}", a.name, quoted(t)),
                Input::Value(v) => format!("{}={}", a.name, quoted(&input_text(v, true))),
                Input::Xml(x) => format!("{}={}", a.name, quoted(x)),
            })
            .collect();
        format!("{}({})", self.register, parts.join("; "))
    }
}

fn input_text(v: &Value, single: bool) -> String {
    let text = v.lexical().unwrap_or_default();
    match v {
        Value::Ref(r) if r.is_empty() && single => String::new(),
        Value::Ref(r) => format!("{}({})", r.type_name(), r.uuid()),
        _ if single => text,
        Value::Undefined => "undef".to_string(),
        Value::String(_) => format!("s:{text}"),
        Value::Number(_) => format!("n:{text}"),
        Value::Bool(_) => format!("b:{text}"),
        Value::Date(_) => format!("d:{text}"),
        Value::Uuid(_) => format!("u:{text}"),
        _ => text,
    }
}

fn record_form_key(kind: &MdKind, name: &str) -> String {
    format!("{}.{name}.ФормаЗаписи", kind.ru())
}

pub(crate) fn manager_of(body: &[u8]) -> Result<(String, Option<String>), ObjectError> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| ObjectError::Shape(e.to_string()))?;
    let m = doc
        .root_element()
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "cd")
        .and_then(|cd| {
            cd.children()
                .find(|c| c.is_element() && c.tag_name().name() == "m")
        });
    let text_of = |local: &str| {
        m.and_then(|m| {
            m.children()
                .find(|c| c.is_element() && c.tag_name().name() == local)
        })
        .and_then(|n| n.text())
        .map(str::to_string)
    };
    match text_of("ccn") {
        Some(c) => Ok((c, text_of("kpn"))),
        None => Err(ObjectError::Shape(
            "the form names no record manager (cd/m ccn): not a record form".to_string(),
        )),
    }
}

fn subordinate(data: &FormData) -> bool {
    data.fields
        .iter()
        .any(|f| f.name.as_deref() == Some("Recorder") && f.id.starts_with('-'))
}

const RECORD_TABLE: &str = "517176aa-fa82-48ec-a728-487a8ef8c8c2";

fn delete_body(name: &str, key: &str) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><form>00000000-0000-0000-0000-000000000000</form>\
         <table>{RECORD_TABLE}</table><current xsi:type=\"cfg:InformationRegisterRecordKey.{}\">{key}</current>\
         <mark>false</mark><newMark>true</newMark><needBlock>false</needBlock></request>",
        escape_attr(name)
    )
}

fn delete_answer(
    status: u16,
    body: &[u8],
) -> Result<Result<String, (Option<String>, String)>, ObjectError> {
    if crate::xml::is_exception(body) {
        return match read_answer(status, body)? {
            Answer::Exception { reason, text } => Ok(Err((reason, text))),
            Answer::Done { .. } => Err(ObjectError::WriteAnswer("not an exception".into())),
        };
    }
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text)
        .map_err(|e| ObjectError::WriteAnswer(format!("misc/delete: {e}")))?;
    let root = doc.root_element();
    if status != 200 || root.tag_name().name() != "request" {
        return Err(ObjectError::WriteAnswer(format!(
            "misc/delete: HTTP {status}, <{}> is not the answer of a delete",
            root.tag_name().name()
        )));
    }
    Ok(Ok(root
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "item")
        .and_then(|n| n.text())
        .unwrap_or("")
        .to_string()))
}

const INFO_RECORD_MANAGER: &str = "infoRecordManager";

struct Layout {
    key_slot: usize,
    own: Vec<FormField>,
}

fn layout_of(data: &FormData, key_property: &str) -> Result<Layout, ObjectError> {
    if data.layout.iter().any(|s| !matches!(s, Slot::Field(_))) {
        return Err(ObjectError::Shape(
            "the record of the form has a tabular section".to_string(),
        ));
    }
    let key_slot = data
        .layout
        .iter()
        .position(|s| matches!(s, Slot::Field(i) if data.fields[*i].name.as_deref() == Some(key_property)))
        .ok_or_else(|| {
            ObjectError::Shape(format!("the record has no key field {key_property}"))
        })?;
    Ok(Layout {
        key_slot,
        own: Vec::new(),
    })
}

fn field_at(data: &FormData, slot: usize) -> Option<&FormField> {
    match data.layout.get(slot) {
        Some(Slot::Field(i)) => data.fields.get(*i),
        _ => None,
    }
}

fn part_xml(name: &str, v: &Value, typed: bool) -> Result<String, ObjectError> {
    let x = value_xml(v, typed)?;
    let inner = x
        .strip_prefix("<uo:v")
        .ok_or_else(|| ObjectError::Shape("a value without uo:v".to_string()))?;
    let tag = format!("cfg:{name}");
    Ok(match inner.strip_suffix("/>") {
        Some(attrs) => format!("<{tag}{attrs}/>"),
        None => {
            let inner = inner
                .strip_suffix("</uo:v>")
                .ok_or_else(|| ObjectError::Shape("a value without its end".to_string()))?;
            format!("<{tag}{inner}</{tag}>")
        }
    })
}

fn key_parts(
    data: &FormData,
    layout: &Layout,
    asked: &[Assign],
    types: &[MdType],
) -> Result<Vec<(usize, Value)>, ObjectError> {
    let mut parts: Vec<(usize, Value)> = Vec::new();
    for a in asked {
        let path = format!("key {}", a.name);
        let slot = (0..data.layout.len())
            .find(|s| {
                *s != layout.key_slot && field_at(data, *s).is_some_and(|f| named(f, &a.name))
            })
            .ok_or_else(|| change_error(&path, "no such field of the record"))?;
        let f = field_at(data, slot).ok_or_else(|| change_error(&path, "no such field"))?;
        if parts.iter().any(|(s, _)| *s == slot) {
            return Err(change_error(&path, "the part is given twice"));
        }
        let v = field_value(&a.input, f, types).map_err(|e| change_error(&path, e))?;
        parts.push((slot, v));
    }
    parts.sort_by_key(|(s, _)| *s);
    Ok(parts)
}

pub fn record_key_prm(
    name: &str,
    register: &str,
    parts: &[(String, Value, bool)],
) -> Result<String, ObjectError> {
    let mut x = String::new();
    for (xdto, v, typed) in parts {
        x.push_str(&part_xml(xdto, v, *typed)?);
    }
    Ok(format!(
        "<prm><name>{}</name><val xsi:type=\"cfg:InformationRegisterRecordKey.{}\">{x}</val></prm>",
        escape_text(name),
        escape_attr(register)
    ))
}

fn key_prms(
    name: &str,
    data: &FormData,
    parts: &[(usize, Value)],
    types: &[MdType],
) -> Result<String, ObjectError> {
    let mut x = String::new();
    for (slot, v) in parts {
        let f = field_at(data, *slot).ok_or_else(|| ObjectError::Shape("no field".into()))?;
        let xdto = f
            .name
            .as_deref()
            .ok_or_else(|| ObjectError::Shape(format!("the field {} has no name", f.id)))?;
        x.push_str(&part_xml(xdto, v, implied_type(&f.ty, types).is_none())?);
    }
    Ok(format!(
        "<prms><prm><name>Ключ</name><val xsi:type=\"cfg:InformationRegisterRecordKey.{}\">{x}</val></prm></prms>",
        escape_attr(name)
    ))
}

fn open_request(key: &str, prms: &str) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" \
         xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
         <key>{}</key>{prms}<mw>0</mw><mh>0</mh><pres>false</pres><trdata>false</trdata></request>",
        escape_text(key)
    )
}

fn shown_key(
    n: Node,
    data: &FormData,
    layout: &Layout,
    types: &[MdType],
) -> Result<Vec<(usize, Value)>, ObjectError> {
    let mut parts = Vec::new();
    for c in n.children().filter(|c| c.is_element()) {
        let local = c.tag_name().name();
        let slot = (0..data.layout.len())
            .find(|s| {
                *s != layout.key_slot
                    && field_at(data, *s).is_some_and(|f| f.name.as_deref() == Some(local))
            })
            .ok_or_else(|| {
                ObjectError::Shape(format!(
                    "the key of the record names {local}, no field of the record"
                ))
            })?;
        let f = field_at(data, slot).ok_or_else(|| ObjectError::Shape("no field".into()))?;
        let v = xml::typed_value(c, implied_type(&f.ty, types).as_ref()).map_err(|error| {
            ObjectError::Value {
                field: f.display_name().to_string(),
                error,
            }
        })?;
        parts.push((slot, v));
    }
    Ok(parts)
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a.type_name(), b.type_name()) {
        (Some(x), Some(y)) => {
            x.ns() == y.ns() && same_name(x.local(), y.local()) && a.lexical() == b.lexical()
        }
        (None, None) => true,
        _ => false,
    }
}

fn address_of(
    register: &str,
    data: &FormData,
    parts: &[(usize, Value)],
    types: &[MdType],
) -> RecordAddress {
    RecordAddress {
        register: register.to_string(),
        key: parts
            .iter()
            .filter_map(|(slot, v)| {
                let f = field_at(data, *slot)?;
                Some(Assign {
                    name: f.display_name().to_string(),
                    input: Input::Text(input_text(v, implied_type(&f.ty, types).is_some())),
                })
            })
            .collect(),
    }
}

struct Shown {
    cells: Vec<Option<Cell>>,
    key: Vec<(usize, Value)>,
    read_only: bool,
    title: Option<String>,
    form_id: String,
}

fn read_shown(
    body: &[u8],
    data: &FormData,
    layout: &Layout,
    types: &[MdType],
) -> Result<Shown, ObjectError> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| ObjectError::Shape(e.to_string()))?;
    let root = doc.root_element();
    fn ws<'a, 'i>(root: Node<'a, 'i>, local: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
        root.children().filter(move |c| {
            c.is_element()
                && c.tag_name().namespace() == Some(NS_WS)
                && c.tag_name().name() == local
        })
    }
    let form_id = ws(root, "id")
        .next()
        .and_then(|n| n.text())
        .ok_or_else(|| ObjectError::Shape("no id".into()))?
        .to_string();
    let title = ws(root, "dd")
        .next()
        .and_then(|dd| {
            dd.descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "attl")
        })
        .and_then(|n| n.text().map(str::to_string));
    let read_only = ws(root, "elchs").any(|e| {
        e.descendants().any(|n| {
            n.is_element()
                && n.tag_name().name() == "main"
                && n.attribute("readOnly") == Some("true")
        })
    });
    let properties: Vec<Node> = ws(root, "property").collect();
    let props = ws(root, "props")
        .next()
        .ok_or_else(|| ObjectError::Shape("no props".into()))?;
    let main = crate::object::main_of(&properties, props)?;
    let values: Vec<Node> = uo_children(main).collect();
    if values.len() != data.layout.len() {
        return Err(ObjectError::Shape(format!(
            "{} values for {} fields of the description",
            values.len(),
            data.layout.len()
        )));
    }
    let mut cells = Vec::with_capacity(values.len());
    let mut key = Vec::new();
    for (slot, v) in values.iter().enumerate() {
        if slot == layout.key_slot {
            key = shown_key(*v, data, layout, types)?;
            cells.push(None);
            continue;
        }
        let f = field_at(data, slot).ok_or_else(|| ObjectError::Shape("no field".into()))?;
        cells.push(Some(cell(*v, f, implied_type(&f.ty, types).as_ref())?));
    }
    Ok(Shown {
        cells,
        key,
        read_only,
        title,
        form_id,
    })
}

fn own_attributes(body: &[u8]) -> Result<Vec<FormField>, crate::answer::AnswerError> {
    crate::answer::read(
        "logForm/dataDescrWMethods",
        body,
        NS_WS,
        &[],
        &mut Vec::new(),
        |r| {
            let descr = r.one(NS_WS, "descr")?.ok_or_else(|| r.missing("descr"))?;
            let is_uo = |n: &Node, local: &str| {
                n.is_element()
                    && n.tag_name().namespace() == Some(NS_UO)
                    && n.tag_name().name() == local
            };
            let root = descr
                .children()
                .find(|n| is_uo(n, "structure") && n.attribute("name") == Some("root"))
                .ok_or_else(|| r.missing("structure root"))?;
            root.children()
                .filter(|f| is_uo(f, "field"))
                .filter(|f| crate::formdescr::object_of(*f).is_none())
                .map(|f| crate::formdescr::field(r, f))
                .collect()
        },
    )
}

const RECORD_PARAMS: &str = "<m:param xsi:type=\"v8:Structure\"/><m:param xsi:type=\"xs:string\"/>";

fn record_plan(
    raw: &RawForm,
    data: &FormData,
    shown: &Shown,
    types: &[MdType],
    own: &[FormField],
    set: &[Assign],
) -> Result<(String, Vec<Applied>), ObjectError> {
    let mut values = raw.values.clone();
    let mut seen = BTreeSet::new();
    let mut seen_own = BTreeSet::new();
    let mut changes = Vec::new();
    let mut parts: Vec<(usize, String)> = Vec::new();
    for a in set {
        let slot =
            (0..data.layout.len()).find(|s| field_at(data, *s).is_some_and(|f| named(f, &a.name)));
        let Some(slot) = slot else {
            let f = own.iter().find(|f| named(f, &a.name)).ok_or_else(|| {
                change_error(
                    &a.name,
                    "no such field of the record or attribute of the form",
                )
            })?;
            settable(f, &a.name)?;
            let place = raw
                .property_ids
                .iter()
                .position(|id| *id == f.id)
                .ok_or_else(|| {
                    change_error(
                        &a.name,
                        "the attribute is not among the attributes of the opened form",
                    )
                })?;
            if !seen_own.insert(place) {
                return Err(change_error(&a.name, "the attribute is set twice"));
            }
            let v = field_value(&a.input, f, types).map_err(|e| change_error(&a.name, e))?;
            let implied = implied_type(&f.ty, types);
            let old = raw
                .property_values
                .as_ref()
                .and_then(|all| all.get(place))
                .and_then(|text| {
                    let wrapped = format!("<r xmlns:uo=\"{NS_UO}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:cfg=\"{NS_CONFIG}\">{text}</r>");
                    let doc = xml_tree::parse(&wrapped).ok()?;
                    let n = doc.root_element().first_element_child()?;
                    cell(n, f, implied.as_ref()).ok()
                });
            parts.push((place, value_xml(&v, implied.is_none())?));
            changes.push(Applied {
                path: f.display_name().to_string(),
                old,
                new: Some(Cell::Value(v)),
            });
            continue;
        };
        let f = field_at(data, slot).ok_or_else(|| change_error(&a.name, "no such field"))?;
        settable(f, &a.name)?;
        if !seen.insert(slot) {
            return Err(change_error(&a.name, "the field is set twice"));
        }
        let v = field_value(&a.input, f, types).map_err(|e| change_error(&a.name, e))?;
        values[slot] = value_xml(&v, implied_type(&f.ty, types).is_none())?;
        changes.push(Applied {
            path: f.display_name().to_string(),
            old: shown.cells.get(slot).cloned().flatten(),
            new: Some(Cell::Value(v)),
        });
    }
    parts.push((raw.main_at(), format!("<uo:v>{}</uo:v>", values.concat())));
    let body = raw.call_body_parts(RECORD_PARAMS, 0, &parts);
    Ok((body, changes))
}

fn answer_slot<'a, 'i>(root: Node<'a, 'i>, slot: usize) -> Option<Node<'a, 'i>> {
    let child = |n: Node<'a, 'i>, ns: &str, local: &str| {
        n.children().find(|c| {
            c.is_element() && c.tag_name().namespace() == Some(ns) && c.tag_name().name() == local
        })
    };
    let v = child(
        child(child(root, NS_WS, "pchs")?, NS_UO, "structure")?,
        NS_UO,
        "v",
    )?;
    let fields: Option<Vec<usize>> = v.attribute("fields").map(|f| {
        f.split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect()
    });
    let at = match fields {
        Some(f) => f.iter().position(|x| *x == slot)?,
        None => slot,
    };
    uo_children(v).nth(at)
}

fn written_key(
    body: &[u8],
    data: &FormData,
    layout: &Layout,
    types: &[MdType],
) -> Result<Option<Vec<(usize, Value)>>, ObjectError> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| ObjectError::WriteAnswer(e.to_string()))?;
    match answer_slot(doc.root_element(), layout.key_slot) {
        Some(n) => shown_key(n, data, layout, types).map(Some),
        None => Ok(None),
    }
}

fn sent_key(
    shown: &[(usize, Value)],
    data: &FormData,
    types: &[MdType],
    set: &[Assign],
) -> Vec<(usize, Value)> {
    shown
        .iter()
        .map(|(slot, v)| {
            let changed = field_at(data, *slot).and_then(|f| {
                set.iter()
                    .find(|a| named(f, &a.name))
                    .and_then(|a| field_value(&a.input, f, types).ok())
            });
            (*slot, changed.unwrap_or_else(|| v.clone()))
        })
        .collect()
}

enum Asked<'a> {
    New(&'a str),
    At(&'a RecordAddress),
}

impl<R: RandomSource> Session<R> {
    pub(crate) fn write_record(&mut self, w: &WriteRequest) -> Result<WriteResult, SessionError> {
        let asked = match &w.target {
            crate::write::Target::New(name) => Asked::New(name),
            crate::write::Target::Record(a) => Asked::At(a),
            crate::write::Target::Existing(_) | crate::write::Target::RecordSet(_) => {
                return Err(ObjectError::Change("not a record".into()).into());
            }
        };
        let register = match asked {
            Asked::New(n) => n,
            Asked::At(a) => &a.register,
        };
        let name = writable_register(register).map_err(ObjectError::Change)?;
        if w.mode != WriteMode::Default {
            return Err(ObjectError::Change(
                "a record of a register is not posted, started or executed".to_string(),
            )
            .into());
        }
        if !w.change.tables.is_empty() {
            return Err(ObjectError::Change(
                "a record of a register has no tabular sections".to_string(),
            )
            .into());
        }
        match (&asked, w.delete) {
            (Asked::New(_), true) => {
                return Err(
                    ObjectError::Change("only a record at its key is deleted".to_string()).into(),
                );
            }
            (Asked::At(_), true) if !w.change.set.is_empty() => {
                return Err(ObjectError::Change(
                    "a record deleted is not changed: --set with --delete-record".to_string(),
                )
                .into());
            }
            (Asked::At(_), false) if w.change.set.is_empty() => {
                return Err(ObjectError::Change("nothing to change".to_string()).into());
            }
            _ => {}
        }
        let conf = self.prologue(true)?.conf;
        let types = self.session_types("the types of the values of the record")?;
        let name = types
            .iter()
            .find(|t| t.kind == MdKind::InformationRegister && same_name(&t.name, name))
            .map(|t| t.name.clone())
            .ok_or_else(|| {
                ObjectError::Change(format!(
                    "{register}: no such information register among the types of the session"
                ))
            })?;
        let canonical = format!("{}.{name}", MdKind::InformationRegister.ru());
        let key = record_form_key(&MdKind::InformationRegister, &name);
        let (fid, answer) = self.open_record_form(&key, "")?;
        let described = self
            .form_description(&conf, &answer)
            .and_then(|body| {
                let mut data = FormData::from_answer(&body, &mut Vec::new()).map_err(ObjectError::from)?;
                crate::formdescr::apply_opened_changes(&mut data, &answer).map_err(ObjectError::from)?;
                let own = own_attributes(&body).map_err(ObjectError::from)?;
                let (class, kpn) = manager_of(&answer)?;
                if subordinate(&data) {
                    return Err(ObjectError::Change(format!(
                        "{canonical} is subordinate to a recorder: its records are written by the recorder (a \
                         document), not through the record form"
                    ))
                    .into());
                }
                let kpn = match kpn {
                    Some(k) if class == INFO_RECORD_MANAGER => k,
                    _ => {
                        return Err(ObjectError::Shape(format!(
                            "the form {key} is not the record form of an information register (its manager is {class})"
                        ))
                        .into());
                    }
                };
                let mut layout = layout_of(&data, &kpn)?;
                layout.own = own;
                Ok((data, layout))
            });
        let (data, layout) = match described {
            Ok(d) => d,
            Err(e) => return self.closing(&fid, Err(e)),
        };
        let (fid, answer, parts) = match asked {
            Asked::New(_) => (fid, answer, Vec::new()),
            Asked::At(a) => {
                let prms = key_parts(&data, &layout, &a.key, &types)
                    .and_then(|parts| Ok((key_prms(&name, &data, &parts, &types)?, parts)));
                let (prms, parts) = match prms {
                    Ok(p) => p,
                    Err(e) => return self.closing(&fid, Err(e.into())),
                };
                self.close_form(&fid)?;
                let (fid, answer) = match self.open_record_form(&key, &prms) {
                    Ok(f) => f,
                    Err(SessionError::Step {
                        status: 400,
                        message,
                        ..
                    }) if message.starts_with("-43") => {
                        return Err(ObjectError::Change(format!(
                            "no record {} ({message}): the key names the period and every dimension",
                            address_of(&canonical, &data, &parts, &types).text()
                        ))
                        .into());
                    }
                    Err(e) => return Err(e),
                };
                (fid, answer, parts)
            }
        };
        let work =
            self.write_in_record_form(&answer, &data, &layout, &types, &canonical, &parts, w);
        match work {
            Ok(mut result) => {
                if let Err(e) = self.close_form(&fid) {
                    result
                        .warnings
                        .push(format!("the form was not closed: {e}"));
                }
                Ok(result)
            }
            Err(SessionError::Object(ObjectError::WriteSent(m))) => {
                let m = match self.close_form(&fid) {
                    Ok(()) => m,
                    Err(c) => format!("{m}; the form was not closed either: {c}"),
                };
                Err(ObjectError::WriteSent(m).into())
            }
            Err(e) => self.closing(&fid, Err(e)),
        }
    }

    pub(crate) fn open_record_form(
        &mut self,
        key: &str,
        prms: &str,
    ) -> Result<(String, Vec<u8>), SessionError> {
        let req = crate::body::zstd_compress(open_request(key, prms).as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "logForm/query",
            "POST",
            "/e1cib/logForm?cmd=query",
            &h,
            &req,
            &[200],
        )?;
        let answer = Self::decoded(&resp)?;
        let fid = crate::object::opened(&answer).map_err(ObjectError::from)?;
        Ok((fid, answer))
    }

    fn delete_in_record_form(
        &mut self,
        data: &FormData,
        types: &[MdType],
        register: &str,
        shown: &Shown,
        dry_run: bool,
    ) -> Result<WriteResult, SessionError> {
        let name = register.split_once('.').map_or(register, |(_, n)| n);
        let mut key = String::new();
        for (slot, v) in &shown.key {
            let f = field_at(data, *slot).ok_or_else(|| ObjectError::Shape("no field".into()))?;
            let xdto = f
                .name
                .as_deref()
                .ok_or_else(|| ObjectError::Shape(format!("the field {} has no name", f.id)))?;
            key.push_str(&part_xml(xdto, v, implied_type(&f.ty, types).is_none())?);
        }
        let body = delete_body(name, &key);
        let record = address_of(register, data, &shown.key, types);
        let mut result = WriteResult {
            form_id: shown.form_id.clone(),
            title: shown.title.clone(),
            document_mode: None,
            changes: Vec::new(),
            outcome: Outcome::DryRun { body: body.clone() },
            not_applied: Vec::new(),
            messages: Vec::new(),
            warnings: Vec::new(),
        };
        if dry_run {
            return Ok(result);
        }
        let sent = |e: String| SessionError::from(ObjectError::WriteSent(e));
        let req = crate::body::zstd_compress(body.as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self
            .step_once(
                "misc/delete",
                "POST",
                "/e1cib/misc?cmd=delete",
                &h,
                &req,
                &[200, 400, 500],
            )
            .map_err(|e| sent(e.to_string()))?;
        let status = resp.status;
        if ![200, 400, 500].contains(&status) {
            return Err(sent(format!("HTTP {status}")));
        }
        let decoded = Self::decoded(&resp).map_err(|e| sent(e.to_string()))?;
        result.outcome = match delete_answer(status, &decoded).map_err(|e| sent(e.to_string()))? {
            Ok(link) => Outcome::RecordDeleted { record, link },
            Err((reason, text)) => Outcome::Refused { reason, text },
        };
        match self.user_messages() {
            Ok(m) => result.messages = m,
            Err(e) => result
                .warnings
                .push(format!("the messages to the user were not read: {e}")),
        }
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    fn write_in_record_form(
        &mut self,
        answer: &[u8],
        data: &FormData,
        layout: &Layout,
        types: &[MdType],
        register: &str,
        asked: &[(usize, Value)],
        w: &WriteRequest,
    ) -> Result<WriteResult, SessionError> {
        let shown = read_shown(answer, data, layout, types)?;
        if matches!(w.target, crate::write::Target::Record(_)) {
            let same = shown.key.len() == asked.len()
                && shown
                    .key
                    .iter()
                    .zip(asked)
                    .all(|((s1, v1), (s2, v2))| s1 == s2 && same_value(v1, v2));
            if shown.key.is_empty() {
                return Err(ObjectError::Change(format!(
                    "no record {}: the form opened a new record",
                    address_of(register, data, asked, types).text()
                ))
                .into());
            }
            if !same {
                return Err(ObjectError::Change(format!(
                    "the form shows the record {}, not the one asked {}: give every part of the key (the period \
                     and the dimensions)",
                    address_of(register, data, &shown.key, types).text(),
                    address_of(register, data, asked, types).text()
                ))
                .into());
            }
        }
        if shown.read_only {
            return Err(ObjectError::Change(
                "the form is read only: closed by the rights of the user or by the code of the form".to_string(),
            )
            .into());
        }
        if w.delete {
            return self.delete_in_record_form(data, types, register, &shown, w.dry_run);
        }
        let raw = raw_form(answer, data)?;
        let (body, changes) = record_plan(&raw, data, &shown, types, &layout.own, &w.change.set)?;
        let mut result = WriteResult {
            form_id: shown.form_id.clone(),
            title: shown.title.clone(),
            document_mode: None,
            changes,
            outcome: Outcome::DryRun { body: body.clone() },
            not_applied: Vec::new(),
            messages: Vec::new(),
            warnings: Vec::new(),
        };
        if w.dry_run {
            return Ok(result);
        }
        let sent = |e: String| SessionError::from(ObjectError::WriteSent(e));
        let (status, decoded) = self.send_write(&body)?;
        let reply = read_answer(status, &decoded).map_err(|e| sent(e.to_string()))?;
        let asked_messages = match &reply {
            Answer::Done { .. } => true,
            Answer::Exception { reason, .. } => reason.as_deref() == Some("-52"),
        };
        result.outcome = match reply {
            Answer::Exception { reason, text } => Outcome::Refused { reason, text },
            Answer::Done { ret: false, .. } => Outcome::Refused {
                reason: None,
                text: "the server did not write the record (see the messages)".to_string(),
            },
            Answer::Done { presentation, .. } => {
                let key = match written_key(&decoded, data, layout, types)
                    .map_err(|e| sent(e.to_string()))?
                {
                    Some(k) => k,
                    None => {
                        result.warnings.push(
                            "the answer of the write has no key of the record: the key shown is the one sent"
                                .to_string(),
                        );
                        sent_key(&shown.key, data, types, &w.change.set)
                    }
                };
                Outcome::RecordWritten {
                    record: address_of(register, data, &key, types),
                    presentation,
                }
            }
        };
        if asked_messages {
            match self.user_messages() {
                Ok(m) => result.messages = m,
                Err(e) => result
                    .warnings
                    .push(format!("the messages to the user were not read: {e}")),
            }
        }
        Ok(result)
    }
}
