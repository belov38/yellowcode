use roxmltree::{Document, Node};

use crate::value::{NS_CONFIG, NS_CORE, NS_XS, Value, fits_depth};
use crate::xml::{XmlError, escape_text, value_element, value_of, value_text};

const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_DL: &str = "http://v8.1c.ru/8.2/managed-application/dynamic-list";
const NS_US: &str = "http://v8.1c.ru/8.2/managed-application/user-settings";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSearchHistoryItem {
    pub path: String,
    pub comp: i64,
    pub value: Value,
    pub pres: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireSetting {
    Value(Value),
    SearchHistory(Vec<WireSearchHistoryItem>),
    WindowSettings(Vec<(String, String)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSaveArrayItem {
    pub storage_kind: Option<u64>,
    pub object_key: String,
    pub settings_key: String,
    pub user: Option<String>,
    pub value: WireSetting,
}

fn resolve_xsi_type<'a>(node: Node<'a, 'a>) -> Option<(Option<&'a str>, &'a str)> {
    let raw = node.attribute((NS_XSI, "type"))?;
    match raw.split_once(':') {
        Some((prefix, local)) => Some((node.lookup_namespace_uri(Some(prefix)), local)),
        None => Some((node.lookup_namespace_uri(None), raw)),
    }
}

fn parse_search_history(node: Node<'_, '_>) -> Result<Vec<WireSearchHistoryItem>, XmlError> {
    let mut items = Vec::new();
    for child in node.children().filter(|c| c.is_element()) {
        if child.tag_name().namespace() != Some(NS_DL) || child.tag_name().name() != "item" {
            return Err(XmlError::Shape(format!(
                "unexpected <{}> in dl:SearchHistory",
                child.tag_name().name()
            )));
        }
        let mut path = String::new();
        let mut comp: Option<i64> = None;
        let mut value = Value::Undefined;
        let mut pres = String::new();
        for f in child.children().filter(|c| c.is_element()) {
            if f.tag_name().namespace() != Some(NS_DL) {
                return Err(XmlError::Shape(format!(
                    "unexpected <{}> in dl:item",
                    f.tag_name().name()
                )));
            }
            match f.tag_name().name() {
                "path" => path = f.text().unwrap_or_default().to_owned(),
                "comp" => {
                    let t = f.text().unwrap_or_default().trim();
                    comp = Some(
                        t.parse::<i64>()
                            .map_err(|_| XmlError::Shape(format!("bad dl:comp {t:?}")))?,
                    );
                }
                "value" => value = value_of(f)?,
                "pres" => pres = f.text().unwrap_or_default().to_owned(),
                other => {
                    return Err(XmlError::Shape(format!(
                        "unexpected <dl:{other}> in dl:item"
                    )));
                }
            }
        }
        let comp = comp.ok_or_else(|| XmlError::Shape("dl:item without dl:comp".to_owned()))?;
        items.push(WireSearchHistoryItem {
            path,
            comp,
            value,
            pres,
        });
    }
    Ok(items)
}

fn parse_window_settings(node: Node<'_, '_>) -> Result<Vec<(String, String)>, XmlError> {
    let mut entries = Vec::new();
    let mut pending_key: Option<String> = None;
    for child in node.children().filter(|c| c.is_element()) {
        if child.tag_name().namespace() != Some(NS_US) {
            return Err(XmlError::Shape(format!(
                "unexpected <{}> in us:WindowSettings",
                child.tag_name().name()
            )));
        }
        match child.tag_name().name() {
            "viewKey" => {
                if pending_key.is_some() {
                    return Err(XmlError::Shape(
                        "consecutive us:viewKey without us:viewElement".to_owned(),
                    ));
                }
                pending_key = Some(child.text().unwrap_or_default().to_owned());
            }
            "viewElement" => {
                let k = pending_key.take().ok_or_else(|| {
                    XmlError::Shape("us:viewElement without preceding us:viewKey".to_owned())
                })?;
                entries.push((k, child.text().unwrap_or_default().to_owned()));
            }
            other => {
                return Err(XmlError::UnsupportedPart(format!(
                    "us:WindowSettings element us:{other}"
                )));
            }
        }
    }
    if pending_key.is_some() {
        return Err(XmlError::Shape(
            "trailing us:viewKey without us:viewElement".to_owned(),
        ));
    }
    Ok(entries)
}

fn parse_setting_node(node: Node<'_, '_>) -> Result<WireSetting, XmlError> {
    if node.attribute((NS_XSI, "nil")) == Some("true") {
        return Ok(WireSetting::Value(Value::Undefined));
    }
    if let Some((ns, local)) = resolve_xsi_type(node) {
        if ns == Some(NS_DL) && local == "SearchHistory" {
            return parse_search_history(node).map(WireSetting::SearchHistory);
        }
        if ns == Some(NS_US) && local == "WindowSettings" {
            return parse_window_settings(node).map(WireSetting::WindowSettings);
        }
    }
    value_of(node).map(WireSetting::Value)
}

pub fn parse_user_setting(body: &[u8]) -> Result<WireSetting, XmlError> {
    let text = value_text(body);
    let doc = Document::parse(&text)?;
    let root = doc.root_element();
    if root.attribute((NS_XSI, "type")).is_none()
        && root.attribute((NS_XSI, "nil")).is_none()
        && !root.has_children()
    {
        return Ok(WireSetting::Value(Value::Undefined));
    }
    parse_setting_node(root)
}

pub fn parse_user_settings_array(body: &[u8]) -> Result<Vec<WireSaveArrayItem>, XmlError> {
    let text = value_text(body);
    let doc = Document::parse(&text)?;
    let root = doc.root_element();
    if root.tag_name().namespace() != Some(NS_WS) || root.tag_name().name() != "request" {
        return Err(XmlError::Shape(format!(
            "saveArray root <{}>, expected <request>",
            root.tag_name().name()
        )));
    }
    let list = root
        .children()
        .find(|c| {
            c.is_element()
                && c.tag_name().namespace() == Some(NS_US)
                && c.tag_name().name() == "settingsList"
        })
        .ok_or_else(|| XmlError::Shape("saveArray without <us:settingsList>".to_owned()))?;
    let is_array = matches!(resolve_xsi_type(list), Some((Some(NS_CORE), "Array")));
    if !is_array {
        return Err(XmlError::Shape(
            "saveArray <us:settingsList> is not v8:Array".to_owned(),
        ));
    }
    let mut out = Vec::new();
    for item in list.children().filter(|c| c.is_element()) {
        if item.tag_name().namespace() != Some(NS_CORE) || item.tag_name().name() != "Value" {
            return Err(XmlError::Shape(format!(
                "unexpected <{}> in saveArray settingsList",
                item.tag_name().name()
            )));
        }
        if !matches!(resolve_xsi_type(item), Some((Some(NS_CORE), "Structure"))) {
            continue;
        }
        let mut storage_kind: Option<u64> = None;
        let mut object_key = String::new();
        let mut settings_key = String::new();
        let mut user: Option<String> = None;
        let mut value = WireSetting::Value(Value::Undefined);
        for prop in item.children().filter(|c| c.is_element()) {
            if prop.tag_name().namespace() != Some(NS_CORE) || prop.tag_name().name() != "Property"
            {
                return Err(XmlError::Shape(format!(
                    "unexpected <{}> in saveArray item Structure",
                    prop.tag_name().name()
                )));
            }
            let Some(name) = prop.attribute("name") else {
                return Err(XmlError::Shape(
                    "v8:Property without name in saveArray".to_owned(),
                ));
            };
            let Some(val_node) = prop.children().find(|c| {
                c.is_element()
                    && c.tag_name().namespace() == Some(NS_CORE)
                    && c.tag_name().name() == "Value"
            }) else {
                continue;
            };
            match name {
                "settingsStorageKind" => {
                    if let Value::Number(d) = value_of(val_node)? {
                        storage_kind = d.as_str().parse::<u64>().ok();
                    }
                }
                "ObjectKey" => {
                    if let Value::String(s) = value_of(val_node)? {
                        object_key = s;
                    }
                }
                "SettingKey" => {
                    if let Value::String(s) = value_of(val_node)? {
                        settings_key = s;
                    }
                }
                "User" => {
                    if let Value::String(s) = value_of(val_node)? {
                        user = Some(s);
                    }
                }
                "SettingValue" => {
                    value = parse_setting_node(val_node)?;
                }
                _ => {}
            }
        }
        out.push(WireSaveArrayItem {
            storage_kind,
            object_key,
            settings_key,
            user,
            value,
        });
    }
    Ok(out)
}

pub fn build_user_setting_response(setting: &WireSetting) -> Result<Vec<u8>, XmlError> {
    match setting {
        WireSetting::Value(v) => {
            if !fits_depth(v) {
                return Err(XmlError::TooDeep);
            }
            let elem = value_element("response", v)?;
            let rest = elem.strip_prefix("<response").unwrap_or(&elem);
            let out = format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" xmlns:v8=\"{NS_CORE}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"{rest}"
            );
            Ok(out.into_bytes())
        }
        WireSetting::SearchHistory(items) => {
            let mut r = format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" xmlns:dl=\"{NS_DL}\" \
xmlns:v8=\"{NS_CORE}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" \
xsi:type=\"dl:SearchHistory\""
            );
            if items.is_empty() {
                r.push_str("/>");
                return Ok(r.into_bytes());
            }
            r.push('>');
            for item in items {
                r.push_str("<dl:item><dl:path>");
                r.push_str(&escape_text(&item.path));
                r.push_str("</dl:path><dl:comp>");
                r.push_str(&item.comp.to_string());
                r.push_str("</dl:comp>");
                r.push_str(&value_element("dl:value", &item.value)?);
                r.push_str("<dl:pres>");
                r.push_str(&escape_text(&item.pres));
                r.push_str("</dl:pres></dl:item>");
            }
            r.push_str("</response>");
            Ok(r.into_bytes())
        }
        WireSetting::WindowSettings(entries) => {
            let mut r = format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<response xmlns=\"{NS_WS}\" xmlns:us=\"{NS_US}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\" xsi:type=\"us:WindowSettings\""
            );
            if entries.is_empty() {
                r.push_str("/>");
                return Ok(r.into_bytes());
            }
            r.push('>');
            for (k, v) in entries {
                r.push_str("<us:viewKey>");
                r.push_str(&escape_text(k));
                r.push_str("</us:viewKey><us:viewElement>");
                r.push_str(&escape_text(v));
                r.push_str("</us:viewElement>");
            }
            r.push_str("</response>");
            Ok(r.into_bytes())
        }
    }
}
