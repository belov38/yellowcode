use roxmltree::{Document, Node};

use crate::tabular::ValueList;
use crate::value::{NS_CONFIG, NS_CORE, NS_XS, Value, fits_depth};
use crate::xml::{
    XmlError, escape_text, value_element, value_list_content, value_list_of, value_of, value_text,
};

const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_DL: &str = "http://v8.1c.ru/8.2/managed-application/dynamic-list";
const NS_US: &str = "http://v8.1c.ru/8.2/managed-application/user-settings";
const NS_APP: &str = "http://v8.1c.ru/8.2/managed-application/core";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSearchHistoryItem {
    pub path: String,
    pub comp: i64,
    pub value: SearchValue,
    pub pres: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchValue {
    Value(Value),
    Type { ns: String, name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireSetting {
    Value(Value),
    SearchHistory(Vec<WireSearchHistoryItem>),
    WindowSettings(Vec<(String, String)>),
    HelpSettings {
        ih: Box<ValueList>,
        sh: Box<ValueList>,
    },
    ClientSettings {
        flags: u32,
        debug_server_http: String,
        main_style: Option<String>,
    },
    GlobalSearchHistory(Vec<String>),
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
        let mut value = SearchValue::Value(Value::Undefined);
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
                "value" if resolve_xsi_type(f) == Some((Some(NS_CORE), "Type")) => {
                    value = type_of(f)?;
                }
                "value" => value = SearchValue::Value(value_of(f)?),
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

fn parse_help_settings(node: Node<'_, '_>) -> Result<WireSetting, XmlError> {
    let (mut ih, mut sh) = (None, None);
    for child in node.children().filter(|c| c.is_element()) {
        let slot = match (child.tag_name().namespace(), child.tag_name().name()) {
            (Some(NS_US), "ih") => &mut ih,
            (Some(NS_US), "sh") => &mut sh,
            (_, other) => {
                return Err(XmlError::UnsupportedPart(format!(
                    "us:HelpSettings element {other}"
                )));
            }
        };
        if slot.is_some() {
            return Err(XmlError::Shape(format!(
                "us:HelpSettings: us:{} twice",
                child.tag_name().name()
            )));
        }
        *slot = Some(value_list_of(child)?);
    }
    match (ih, sh) {
        (Some(ih), Some(sh)) => Ok(WireSetting::HelpSettings {
            ih: Box::new(ih),
            sh: Box::new(sh),
        }),
        _ => Err(XmlError::UnsupportedPart(
            "us:HelpSettings without us:ih or us:sh".to_owned(),
        )),
    }
}

fn parse_client_settings(node: Node<'_, '_>) -> Result<WireSetting, XmlError> {
    let (mut flags, mut debug, mut style) = (None, None, None);
    for child in node.children().filter(|c| c.is_element()) {
        let text = child.text().unwrap_or("");
        match (child.tag_name().namespace(), child.tag_name().name()) {
            (Some(NS_US), "flags") if flags.is_none() => {
                flags = Some(text.trim().parse::<u32>().map_err(|_| {
                    XmlError::Shape(format!("us:ClientSettings: us:flags {text:?}"))
                })?);
            }
            (Some(NS_US), "debugServerHTTP") if debug.is_none() => debug = Some(text.to_owned()),
            (Some(NS_US), "mainStyle") if style.is_none() => style = Some(text.to_owned()),
            (_, other) => {
                return Err(XmlError::UnsupportedPart(format!(
                    "us:ClientSettings element {other}"
                )));
            }
        }
    }
    let flags = flags.ok_or_else(|| {
        XmlError::UnsupportedPart("us:ClientSettings without us:flags".to_owned())
    })?;
    Ok(WireSetting::ClientSettings {
        flags,
        debug_server_http: debug.unwrap_or_default(),
        main_style: style,
    })
}

fn parse_global_search_history(node: Node<'_, '_>) -> Result<WireSetting, XmlError> {
    let mut items = Vec::new();
    for item in node.children().filter(|c| c.is_element()) {
        if item.tag_name().namespace() != Some(NS_APP) || item.tag_name().name() != "item" {
            return Err(XmlError::UnsupportedPart(format!(
                "app:GlobalSearchHistory element {}",
                item.tag_name().name()
            )));
        }
        let mut search = String::new();
        for f in item.children().filter(|c| c.is_element()) {
            if f.tag_name().namespace() != Some(NS_APP) || f.tag_name().name() != "searchString" {
                return Err(XmlError::UnsupportedPart(format!(
                    "app:GlobalSearchHistory item element {}",
                    f.tag_name().name()
                )));
            }
            search = f.text().unwrap_or("").to_owned();
        }
        items.push(search);
    }
    Ok(WireSetting::GlobalSearchHistory(items))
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
        if ns == Some(NS_US) && local == "HelpSettings" {
            return parse_help_settings(node);
        }
        if ns == Some(NS_US) && local == "ClientSettings" {
            return parse_client_settings(node);
        }
        if ns == Some(NS_APP) && local == "GlobalSearchHistory" {
            return parse_global_search_history(node);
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

fn type_of(node: Node<'_, '_>) -> Result<SearchValue, XmlError> {
    let text = node.text().unwrap_or_default().trim();
    let bad = || XmlError::Shape(format!("bad v8:Type {text:?}"));
    let (ns, name) = if let Some(rest) = text.strip_prefix('{') {
        let (ns, name) = rest.split_once('}').ok_or_else(bad)?;
        (ns.to_owned(), name.to_owned())
    } else if let Some((prefix, name)) = text.split_once(':') {
        let ns = node.lookup_namespace_uri(Some(prefix)).ok_or_else(bad)?;
        (ns.to_owned(), name.to_owned())
    } else {
        let ns = node.lookup_namespace_uri(None).unwrap_or_default();
        (ns.to_owned(), text.to_owned())
    };
    if name.is_empty() {
        return Err(bad());
    }
    Ok(SearchValue::Type { ns, name })
}

fn search_value_element(value: &SearchValue) -> Result<String, XmlError> {
    match value {
        SearchValue::Value(v) => value_element("dl:value", v),
        SearchValue::Type { ns, name } => {
            let (decl, prefix) = match ns.as_str() {
                NS_CONFIG => (String::new(), "cfg"),
                NS_CORE => (String::new(), "v8"),
                NS_XS => (String::new(), "xs"),
                "" => (String::new(), ""),
                other => (format!(" xmlns:d3p2=\"{}\"", escape_text(other)), "d3p2"),
            };
            let qname = if prefix.is_empty() {
                escape_text(name)
            } else {
                format!("{prefix}:{}", escape_text(name))
            };
            Ok(format!(
                "<dl:value{decl} xsi:type=\"v8:Type\">{qname}</dl:value>"
            ))
        }
    }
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
                r.push_str(&search_value_element(&item.value)?);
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
        WireSetting::HelpSettings { ih, sh } => {
            let mut r = format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<response xmlns=\"{NS_WS}\" xmlns:us=\"{NS_US}\" xmlns:v8=\"{NS_CORE}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\" xsi:type=\"us:HelpSettings\">"
            );
            for (name, l) in [("ih", ih), ("sh", sh)] {
                r.push_str(&format!("<us:{name}>{}</us:{name}>", value_list_content(l)));
            }
            r.push_str("</response>");
            Ok(r.into_bytes())
        }
        WireSetting::ClientSettings {
            flags,
            debug_server_http,
            main_style,
        } => {
            let mut r = format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<response xmlns=\"{NS_WS}\" xmlns:us=\"{NS_US}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" \
xsi:type=\"us:ClientSettings\"><us:flags>{flags}</us:flags>"
            );
            if !debug_server_http.is_empty() {
                r.push_str(&format!(
                    "<us:debugServerHTTP>{}</us:debugServerHTTP>",
                    escape_text(debug_server_http)
                ));
            }
            if let Some(style) = main_style {
                r.push_str(&format!(
                    "<us:mainStyle>{}</us:mainStyle>",
                    escape_text(style)
                ));
            }
            r.push_str("</response>");
            Ok(r.into_bytes())
        }
        WireSetting::GlobalSearchHistory(items) => {
            let mut r = format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<response xmlns=\"{NS_WS}\" xmlns:app=\"{NS_APP}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" \
xsi:type=\"app:GlobalSearchHistory\">"
            );
            for item in items {
                r.push_str(&format!(
                    "<app:item><app:searchString>{}</app:searchString></app:item>",
                    escape_text(item)
                ));
            }
            r.push_str("</response>");
            Ok(r.into_bytes())
        }
    }
}
