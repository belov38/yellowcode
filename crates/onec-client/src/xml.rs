mod tabular;

use roxmltree::{Document, Node};

use crate::value::{
    Array, Date, Decimal, EnumRef, Map, NS_CONFIG, NS_CORE, NS_XS, Ref, Structure, TypeName,
    UiPart, Uuid, Value, ValueError, config_ref_class, fits_depth,
};

const NS_APP: &str = "http://v8.1c.ru/8.2/managed-application/core";
const NS_ENTERPRISE: &str = "http://v8.1c.ru/8.1/data/enterprise";
const CALL_ENUMS: &[CallEnum] = &[
    CallEnum {
        ns: NS_APP,
        local: "ErrorReportingMode",
        prefix: "app",
        values: None,
    },
    CallEnum {
        ns: NS_ENTERPRISE,
        local: "FoldersAndItemsUse",
        prefix: "d3p1",
        values: Some(&["Items"]),
    },
    CallEnum {
        ns: "http://v8.1c.ru/8.2/managed-application/logform",
        local: "ChoiceDataGetModeOnInputByString",
        prefix: "lf",
        values: Some(&["Directly"]),
    },
    CallEnum {
        ns: "http://v8.1c.ru/8.2/managed-application/logform",
        local: "ButtonRepresentation",
        prefix: "lf",
        values: None,
    },
    CallEnum {
        ns: NS_ENTERPRISE,
        local: "ComparisonType",
        prefix: "d3p1",
        values: None,
    },
    CallEnum {
        ns: "http://v8.1c.ru/8.1/data-composition-system/settings",
        local: "DataCompositionComparisonType",
        prefix: "dcsset",
        values: None,
    },
];

struct CallEnum {
    ns: &'static str,
    local: &'static str,
    prefix: &'static str,
    values: Option<&'static [&'static str]>,
}

pub fn call_enum(local: &str, name: &str) -> Option<TypeName> {
    CALL_ENUMS
        .iter()
        .find(|e| e.local == local && e.values.is_none_or(|v| v.contains(&name)))
        .map(|e| TypeName::new(e.ns, e.local))
}
const WRITE_ENUMS: [(&str, &[&str]); 2] = [
    ("DocumentWriteMode", &["Write", "Posting", "UndoPosting"]),
    ("DocumentPostingMode", &["Regular", "RealTime"]),
];

pub fn write_enum(local: &str, name: &str) -> Option<TypeName> {
    WRITE_ENUMS
        .iter()
        .find(|(l, names)| *l == local && names.contains(&name))
        .map(|(l, _)| TypeName::new(NS_ENTERPRISE, l))
}
const NS_STYLE: &str = "http://v8.1c.ru/8.1/data/ui/style";
const NS_SYS_FONTS: &str = "http://v8.1c.ru/8.1/data/ui/fonts/system";
const NS_MODULES: &str = "http://v8.1c.ru/8.2/managed-application/modules";
pub(crate) const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

#[derive(Debug, thiserror::Error)]
pub enum XmlError {
    #[error("XML parse error: {0}")]
    Parse(String),
    #[error("missing field {0} in login response")]
    MissingLoginField(&'static str),
    #[error("unsupported value type {0} in call result")]
    UnsupportedType(String),
    #[error("unsupported {0} in call result")]
    UnsupportedPart(String),
    #[error("bad collection in call result: {0}")]
    Shape(String),
    #[error("collections nested deeper than {MAX_DEPTH}")]
    TooDeep,
    #[error("bad value in call result: {0}")]
    Value(#[from] ValueError),
}

impl From<roxmltree::Error> for XmlError {
    fn from(e: roxmltree::Error) -> Self {
        XmlError::Parse(e.to_string())
    }
}

pub use crate::value::MAX_DEPTH;

#[derive(Debug, Clone, Default)]
pub struct LoginInfo {
    pub info_base_instance_id: Option<String>,
    pub info_base_alias: Option<String>,
    pub config: Option<String>,
    pub assembly_version: Option<String>,
    pub types: Option<String>,
    pub user: Option<String>,
    pub seance: Option<String>,
    pub seance_no: Option<String>,
    pub roles_id: Option<String>,
    pub compatibility_mode: Option<u32>,
    pub compatibility_live: Option<u32>,
}

fn strip_bom(body: &[u8]) -> &[u8] {
    body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)
}

fn text_by_local(doc: &Document, ns: &str, local: &str) -> Option<String> {
    doc.descendants()
        .find(|n| {
            n.is_element() && n.tag_name().name() == local && n.tag_name().namespace() == Some(ns)
        })
        .and_then(|n| n.text())
        .map(|s| s.to_string())
}

pub fn parse_login(body: &[u8]) -> Result<LoginInfo, XmlError> {
    let text = String::from_utf8_lossy(strip_bom(body));
    let doc = xml_tree::parse(&text)?;
    let g = |local| text_by_local(&doc, NS_APP, local);
    let info = LoginInfo {
        info_base_instance_id: g("infoBaseInstanceID"),
        info_base_alias: g("infoBaseAlias"),
        config: g("config"),
        assembly_version: g("assemblyVersion"),
        types: g("types"),
        user: g("user"),
        seance: g("seance"),
        seance_no: g("seanceNo"),
        roles_id: g("rolesID"),
        compatibility_mode: g("compatibilityMode").and_then(|t| t.trim().parse().ok()),
        compatibility_live: g("compatibilityModeLive").and_then(|t| t.trim().parse().ok()),
    };
    if info.config.is_none() {
        return Err(XmlError::MissingLoginField("config"));
    }
    Ok(info)
}

pub fn parse_server_modules(body: &[u8]) -> Result<Vec<(String, String)>, XmlError> {
    let text = String::from_utf8_lossy(strip_bom(body));
    let doc = xml_tree::parse(&text)?;
    let mut out = Vec::new();
    for n in doc.descendants() {
        if n.is_element()
            && n.tag_name().name() == "server"
            && n.tag_name().namespace() == Some(NS_MODULES)
            && let (Some(code), Some(id)) = (n.attribute("code"), n.attribute("id"))
        {
            out.push((code.to_string(), id.to_string()));
        }
    }
    Ok(out)
}

pub fn parse_module_members(body: &[u8]) -> Result<Vec<String>, XmlError> {
    let text = String::from_utf8_lossy(strip_bom(body));
    let doc = xml_tree::parse(&text)?;
    let mut out = Vec::new();
    for n in doc.descendants() {
        if n.is_element()
            && matches!(n.tag_name().name(), "func" | "proc")
            && n.tag_name().namespace() == Some(NS_MODULES)
            && let Some(name) = n.attribute("name")
        {
            out.push(name.to_string());
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallValues {
    pub ret: Option<Value>,
    pub raw_ret: Option<RawValue>,
    pub params: Vec<Value>,
    pub not_returned: Vec<usize>,
}

pub(crate) fn plain_text(body: &[u8]) -> String {
    String::from_utf8_lossy(strip_bom(body)).into_owned()
}

pub(crate) fn value_text(body: &[u8]) -> String {
    let raw = String::from_utf8_lossy(strip_bom(body));
    keep_carriage_returns(&raw).into_owned()
}

pub(crate) fn typed_value(n: Node, implied: Option<&TypeName>) -> Result<Value, XmlError> {
    value_in(n, 0, implied)
}

pub(crate) fn has_xsi_type(n: Node) -> bool {
    n.attribute((NS_XSI, "type")).is_some() || n.attribute((NS_XSI, "nil")).is_some()
}

pub fn parse_call_answer(body: &[u8]) -> Result<CallValues, XmlError> {
    let text = value_text(body);
    let doc = xml_tree::parse(&text)?;
    let root = doc.root_element().tag_name();
    if root.namespace() != Some(crate::answer::NS_WS) || root.name() != "response" {
        return Err(XmlError::Parse(format!(
            "the answer is <{}>, not a response",
            root.name()
        )));
    }
    call_values(&doc)
}

pub fn parse_call_result(body: &[u8]) -> Result<CallValues, XmlError> {
    let text = value_text(body);
    call_values(&xml_tree::parse(&text)?)
}

fn call_values(doc: &Document<'_>) -> Result<CallValues, XmlError> {
    let mut out = CallValues::default();
    for n in doc.root_element().children() {
        if !n.is_element() || n.tag_name().namespace() != Some(NS_MODULES) {
            continue;
        }
        match n.tag_name().name() {
            "ret" if out.ret.is_some() || out.raw_ret.is_some() => {
                return Err(XmlError::Parse(
                    "several m:ret in a call result".to_string(),
                ));
            }
            "ret" => match value_of(n) {
                Ok(v) => out.ret = Some(v),
                Err(_) if library_pictures_only(n) => out.raw_ret = Some(raw_value_of(n)),
                Err(_) if spreadsheet(n) && n.has_children() => {
                    out.raw_ret = Some(RawValue::SpreadsheetDocument(as_form_value(doc, n)))
                }
                Err(e) => return Err(e),
            },
            "param" if n.attributes().len() == 0 && !n.has_children() => {
                out.not_returned.push(out.params.len());
                out.params.push(Value::Undefined);
            }
            "param" => out.params.push(value_of(n)?),
            _ => {}
        }
    }
    Ok(out)
}

fn keep_carriage_returns(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\r') {
        return std::borrow::Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len() + 16);
    let mut depth = 0usize;
    let mut i = 0;
    let copy_until = |out: &mut String, from: usize, pat: &str| -> usize {
        let end = text[from..]
            .find(pat)
            .map_or(text.len(), |k| from + k + pat.len());
        out.push_str(&text[from..end]);
        end
    };
    while i < b.len() {
        let rest = &text[i..];
        if rest.starts_with("<!--") {
            i = copy_until(&mut out, i, "-->");
        } else if rest.starts_with("<![CDATA[") {
            i = copy_until(&mut out, i, "]]>");
        } else if rest.starts_with("<?") {
            i = copy_until(&mut out, i, "?>");
        } else if rest.starts_with("<!") {
            i = copy_until(&mut out, i, ">");
        } else if b[i] == b'<' {
            let mut j = i + 1;
            let mut quote = None;
            while j < b.len() {
                match (quote, b[j]) {
                    (None, b'"' | b'\'') => quote = Some(b[j]),
                    (Some(q), c) if c == q => quote = None,
                    (None, b'>') => break,
                    _ => {}
                }
                j += 1;
            }
            let end = (j + 1).min(b.len());
            let tag = &text[i..end];
            if tag.starts_with("</") {
                depth = depth.saturating_sub(1);
            } else if !tag.ends_with("/>") {
                depth += 1;
            }
            out.push_str(tag);
            i = end;
        } else {
            let end = rest.find('<').map_or(text.len(), |k| i + k);
            let chunk = &text[i..end];
            if depth > 0 {
                out.push_str(&chunk.replace('\r', "&#13;"));
            } else {
                out.push_str(chunk);
            }
            i = end;
        }
    }
    std::borrow::Cow::Owned(out)
}

pub(crate) fn value_of(n: Node) -> Result<Value, XmlError> {
    value_at(n, 0)
}

fn value_at(n: Node, depth: usize) -> Result<Value, XmlError> {
    value_in(n, depth, None)
}

fn value_in(n: Node, depth: usize, implied: Option<&TypeName>) -> Result<Value, XmlError> {
    let local = n.tag_name().name();
    if let Some(a) = n
        .attributes()
        .find(|a| a.namespace() != Some(NS_XSI) || !matches!(a.name(), "type" | "nil"))
    {
        if let Some(ty) = n
            .attribute((NS_XSI, "type"))
            .and_then(|q| resolve_qname(n, q))
            .filter(|t| t.ns() == crate::tabular::NS_UI)
        {
            match ty.local() {
                "Font" => return font_of(n, &ty),
                "Border" => return border_of(n),
                "Picture" => return library_picture_of(n),
                _ => {}
            }
        }
        return Err(XmlError::Shape(format!(
            "attribute {} on <{local}>",
            a.name()
        )));
    }
    if is_nil(n) {
        let content = n
            .children()
            .any(|c| c.is_element() || (c.is_text() && !c.text().unwrap_or("").is_empty()));
        if content || n.attribute((NS_XSI, "type")).is_some() {
            return Err(XmlError::Shape(format!(
                "nil <{local}> with a type or content"
            )));
        }
        return Ok(Value::Undefined);
    }
    let ty = match n.attribute((NS_XSI, "type")) {
        Some(qname) => {
            resolve_qname(n, qname).ok_or_else(|| XmlError::UnsupportedType(qname.to_string()))?
        }
        None => implied
            .cloned()
            .ok_or_else(|| XmlError::UnsupportedType("(no xsi:type)".to_string()))?,
    };
    if ty.ns() == crate::value::NS_LOGFORM_EXCEPTION && ty.local() == "BSLExceptionValue" {
        let exception = n
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "exception")
            .map(|c| raw_text(c).to_string());
        return Ok(Value::ErrorInfo(exception));
    }
    value_of_type(n, &ty, depth)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawValue {
    Value(Value),
    Structure {
        fixed: bool,
        fields: Vec<(String, RawValue)>,
    },
    Array {
        fixed: bool,
        items: Vec<RawValue>,
    },
    Map {
        fixed: bool,
        pairs: Vec<(RawValue, RawValue)>,
    },
    DcsId(String),
    Other(String),
    SpreadsheetDocument(String),
}

const NS_SPREADSHEET: &str = "http://v8.1c.ru/8.2/data/spreadsheet";
const NS_DCS_CORE: &str = "http://v8.1c.ru/8.1/data-composition-system/core";

fn spreadsheet(n: Node) -> bool {
    n.attribute((NS_XSI, "type"))
        .and_then(|q| resolve_qname(n, q))
        .is_some_and(|t| t.ns() == NS_SPREADSHEET && t.local() == "SpreadsheetDocument")
}

const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";

fn settings_composer(n: Node) -> bool {
    n.attribute((NS_XSI, "type"))
        .and_then(|q| resolve_qname(n, q))
        .is_some_and(|t| t.ns() == NS_DCS_SETTINGS && t.local() == "SettingsComposer")
}

fn form_data(n: Node) -> bool {
    n.attribute((NS_XSI, "type"))
        .and_then(|q| resolve_qname(n, q))
        .is_some_and(|t| {
            t.ns() == "http://v8.1c.ru/8.2/uobjects" && t.local() == "FormDataStructure"
        })
}

fn as_form_value(doc: &Document<'_>, n: Node) -> String {
    let text = &doc.input_text()[n.range()];
    let content = match (text.find('>'), text.rfind("</")) {
        (Some(a), Some(b)) if a < b => &text[a + 1..b],
        _ => "",
    };
    let mut out = String::from("<uo:v");
    for ns in n.namespaces() {
        let uri = ns.uri().replace('&', "&amp;").replace('"', "&quot;");
        match ns.name() {
            Some("xml") => continue,
            Some(p) => out.push_str(&format!(" xmlns:{p}=\"{uri}\"")),
            None => out.push_str(&format!(" xmlns=\"{uri}\"")),
        }
    }
    out.push('>');
    out.push_str(content);
    out.push_str("</uo:v>");
    out
}

fn library_pictures_only(n: Node) -> bool {
    let mut found = false;
    pictures_at(n, 0, &mut found) && found
}

fn pictures_at(n: Node, depth: usize, found: &mut bool) -> bool {
    if value_of(n).is_ok() {
        return true;
    }
    if depth >= RAW_DEPTH {
        return false;
    }
    let written = n.attribute((NS_XSI, "type")).unwrap_or("");
    let Some(ty) = resolve_qname(n, written) else {
        return false;
    };
    if ty.ns() == crate::tabular::NS_UI && ty.local() == "Picture" {
        *found = true;
        return depth > 0
            && !n.has_children()
            && n.attribute("t") == Some("false")
            && n.attribute("ref").is_some()
            && n.attributes().len() == 3;
    }
    if ty.ns() != NS_CORE
        || !matches!(
            ty.local(),
            "Structure" | "FixedStructure" | "Array" | "FixedArray"
        )
    {
        return false;
    }
    let structure = ty.local().ends_with("Structure");
    let core = |c: &Node, name: &str| {
        c.is_element() && c.tag_name().namespace() == Some(NS_CORE) && c.tag_name().name() == name
    };
    let blank = |c: &Node| c.is_text() && c.text().unwrap_or("").trim().is_empty();
    n.children().filter(|c| !blank(c)).all(|c| {
        if !structure {
            return core(&c, "Value") && pictures_at(c, depth + 1, found);
        }
        let values: Vec<Node> = c.children().filter(|v| !blank(v)).collect();
        core(&c, "Property")
            && c.attribute("name").is_some()
            && values.len() == 1
            && values
                .first()
                .is_some_and(|v| core(v, "Value") && pictures_at(*v, depth + 1, found))
    })
}

const RAW_DEPTH: usize = 64;

pub(crate) fn raw_value_of(n: Node) -> RawValue {
    raw_at(n, 0)
}

fn raw_at(n: Node, depth: usize) -> RawValue {
    if let Ok(v) = value_of(n) {
        return RawValue::Value(v);
    }
    let written = n.attribute((NS_XSI, "type")).unwrap_or("");
    let ty = resolve_qname(n, written);
    if let Some(t) = &ty
        && t.ns() == NS_DCS_CORE
        && t.local() == "ID"
    {
        return RawValue::DcsId(n.text().unwrap_or("").trim().to_string());
    }
    let local = match &ty {
        Some(t) if t.ns() == NS_CORE && depth < RAW_DEPTH => t.local(),
        _ => return RawValue::Other(written.to_string()),
    };
    let fixed = local.starts_with("Fixed");
    let children = || n.children().filter(|c| c.is_element());
    let core = |c: &Node, name: &str| {
        c.tag_name().namespace() == Some(NS_CORE) && c.tag_name().name() == name
    };
    match local {
        "Structure" | "FixedStructure" => {
            let mut fields = Vec::new();
            for c in children() {
                let (Some(name), true) = (c.attribute("name"), core(&c, "Property")) else {
                    return RawValue::Other(written.to_string());
                };
                let v = c
                    .children()
                    .find(|v| v.is_element() && core(v, "Value"))
                    .map_or_else(|| RawValue::Other(String::new()), |v| raw_at(v, depth + 1));
                fields.push((name.to_string(), v));
            }
            RawValue::Structure { fixed, fields }
        }
        "Array" | "FixedArray" => {
            let mut items = Vec::new();
            for c in children() {
                if !core(&c, "Value") {
                    return RawValue::Other(written.to_string());
                }
                items.push(raw_at(c, depth + 1));
            }
            RawValue::Array { fixed, items }
        }
        "Map" | "FixedMap" => {
            let mut pairs = Vec::new();
            for c in children() {
                if !core(&c, "pair") {
                    return RawValue::Other(written.to_string());
                }
                let mut key = None;
                let mut val = None;
                for p in c.children().filter(|p| p.is_element()) {
                    if core(&p, "Key") && key.is_none() {
                        key = Some(p);
                    } else if core(&p, "Value") && val.is_none() {
                        val = Some(p);
                    } else {
                        return RawValue::Other(written.to_string());
                    }
                }
                let (Some(k), Some(v)) = (key, val) else {
                    return RawValue::Other(written.to_string());
                };
                pairs.push((raw_at(k, depth + 1), raw_at(v, depth + 1)));
            }
            RawValue::Map { fixed, pairs }
        }
        _ => RawValue::Other(written.to_string()),
    }
}

fn raw_text<'a>(n: Node<'a, '_>) -> &'a str {
    n.document().input_text().get(n.range()).unwrap_or_default()
}

fn library_picture_of(n: Node) -> Result<Value, XmlError> {
    let bad = |what: &str| XmlError::UnsupportedPart(format!("{what} of a picture"));
    if n.children().any(|c| !c.is_comment()) || n.attribute("t") != Some("false") {
        return Err(bad("the data"));
    }
    if let Some(a) = n
        .attributes()
        .find(|a| a.namespace().is_none() && !matches!(a.name(), "t" | "ref"))
    {
        return Err(bad(&format!("the attribute {}", a.name())));
    }
    let Some(name) = n.attribute("ref") else {
        return Ok(Value::Picture(String::new()));
    };
    resolve_type_text(n, name)
        .filter(|t| t.ns() == crate::tabular::NS_UI)
        .map(|t| Value::Picture(t.local().to_string()))
        .ok_or_else(|| bad(&format!("the name {name}")))
}

fn resolve_type_text(n: Node, text: &str) -> Option<TypeName> {
    match text.strip_prefix('{').and_then(|r| r.split_once('}')) {
        Some((ns, local)) if !local.is_empty() => Some(TypeName::new(ns, local)),
        Some(_) => None,
        None => resolve_qname(n, text),
    }
}

fn is_nil(n: Node) -> bool {
    matches!(n.attribute((NS_XSI, "nil")), Some("true" | "1"))
}

fn resolve_qname(n: Node, qname: &str) -> Option<TypeName> {
    let (prefix, local) = match qname.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, qname),
    };
    if local.is_empty() || local.contains(':') {
        return None;
    }
    let ns = n.lookup_namespace_uri(prefix)?;
    Some(TypeName::new(ns, local))
}

fn leaf_text<'a>(n: Node<'a, '_>) -> Result<std::borrow::Cow<'a, str>, XmlError> {
    if n.children().any(|c| c.is_element()) {
        return Err(XmlError::Shape(format!(
            "an element inside <{}> of a simple type",
            n.tag_name().name()
        )));
    }
    let mut texts = n
        .children()
        .filter(|c| c.is_text())
        .map(|c| c.text().unwrap_or(""));
    Ok(match (texts.next(), texts.next()) {
        (None, _) => std::borrow::Cow::Borrowed(""),
        (Some(one), None) => std::borrow::Cow::Borrowed(one),
        (Some(a), Some(b)) => {
            let mut all = String::from(a);
            all.push_str(b);
            texts.for_each(|t| all.push_str(t));
            std::borrow::Cow::Owned(all)
        }
    })
}

const FONT_ATTRS: &[&str] = &[
    "ref",
    "faceName",
    "height",
    "bold",
    "italic",
    "underline",
    "strikeout",
    "kind",
    "scale",
];

const COLOR_NAMESPACES: &[&str] = &[
    "http://v8.1c.ru/8.1/data/ui/colors/web",
    NS_STYLE,
    "http://v8.1c.ru/8.1/data/ui/colors/palette",
    "http://v8.1c.ru/8.1/data/ui/colors/windows",
];

fn font_of(n: Node, ty: &TypeName) -> Result<Value, XmlError> {
    if n.children().any(|c| c.is_element() || c.is_text()) {
        return Err(XmlError::Shape(format!(
            "content in a font <{}>",
            n.tag_name().name()
        )));
    }
    let mut attrs = Vec::new();
    for a in n.attributes() {
        if a.namespace() == Some(NS_XSI) && a.name() == "type" {
            continue;
        }
        if a.namespace().is_some() || !FONT_ATTRS.contains(&a.name()) {
            return Err(XmlError::UnsupportedType(format!(
                "{{{}}}{} with the attribute {}",
                ty.ns(),
                ty.local(),
                a.name()
            )));
        }
        let part = if a.name() == "ref" {
            match resolve_qname(n, a.value()) {
                Some(t) if matches!(t.ns(), NS_STYLE | NS_SYS_FONTS) && a.value().contains(':') => {
                    UiPart::Name {
                        ns: t.ns().to_string(),
                        local: t.local().to_string(),
                    }
                }
                _ => {
                    return Err(XmlError::UnsupportedType(format!(
                        "{{{}}}{} with ref {:?}",
                        ty.ns(),
                        ty.local(),
                        a.value()
                    )));
                }
            }
        } else {
            UiPart::Plain(a.value().to_string())
        };
        attrs.push((a.name().to_string(), part));
    }
    Ok(Value::Ui {
        local: "Font".into(),
        attrs,
        text: None,
    })
}

fn border_of(n: Node) -> Result<Value, XmlError> {
    let bad = |what: &str| {
        XmlError::UnsupportedType(format!("{{{}}}Border with {what}", crate::tabular::NS_UI))
    };
    let mut attrs = Vec::new();
    for a in n.attributes() {
        if a.namespace() == Some(NS_XSI) && a.name() == "type" {
            continue;
        }
        if a.namespace().is_some() || a.name() != "width" {
            return Err(bad(&format!("the attribute {}", a.name())));
        }
        attrs.push(("width".to_string(), UiPart::Plain(a.value().to_string())));
    }
    let mut style = None;
    for c in n.children() {
        if c.is_text() && c.text().unwrap_or("").trim().is_empty() {
            continue;
        }
        let of_style = c.is_element()
            && c.tag_name().namespace() == Some(crate::tabular::NS_UI)
            && c.tag_name().name() == "style"
            && c.attributes()
                .all(|a| a.namespace() == Some(NS_XSI) && a.name() == "type")
            && c.attribute((NS_XSI, "type"))
                .and_then(|q| resolve_qname(c, q))
                .is_some_and(|t| {
                    t.ns() == crate::tabular::NS_UI && t.local() == "ControlBorderType"
                });
        if !of_style || style.is_some() {
            return Err(bad("content not seen"));
        }
        let text = leaf_text(c)?;
        if text.is_empty() {
            return Err(bad("an empty style"));
        }
        style = Some(UiPart::Name {
            ns: crate::tabular::NS_UI.to_string(),
            local: text.into_owned(),
        });
    }
    let style = style.ok_or_else(|| bad("no style"))?;
    Ok(Value::Ui {
        local: "Border".into(),
        attrs,
        text: Some(style),
    })
}

fn color_of(n: Node) -> Result<Value, XmlError> {
    let text = leaf_text(n)?;
    let rgb = text.len() == 7
        && text.starts_with('#')
        && text[1..]
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase());
    let part = if rgb {
        UiPart::Plain(text.into_owned())
    } else {
        match resolve_qname(n, &text) {
            Some(t) if text.contains(':') && COLOR_NAMESPACES.contains(&t.ns()) => UiPart::Name {
                ns: t.ns().to_string(),
                local: t.local().to_string(),
            },
            _ => {
                return Err(XmlError::UnsupportedType(format!(
                    "{{{}}}Color {text:?}",
                    crate::tabular::NS_UI
                )));
            }
        }
    };
    Ok(Value::Ui {
        local: "Color".into(),
        attrs: Vec::new(),
        text: Some(part),
    })
}

fn value_of_type(n: Node, ty: &TypeName, depth: usize) -> Result<Value, XmlError> {
    let (ns, local) = (ty.ns(), ty.local());
    let unsupported = || XmlError::UnsupportedType(format!("{{{ns}}}{local}"));
    if ns == NS_CONFIG {
        let class = config_ref_class(ty).ok_or_else(unsupported)?;
        let text = leaf_text(n)?;
        return Ok(if class {
            Value::EnumRef(EnumRef::new(ty.clone(), &text)?)
        } else {
            Value::Ref(Ref::new(ty.clone(), Uuid::parse(&text)?)?)
        });
    }
    if ns == crate::tabular::NS_UI && local == "Font" {
        return font_of(n, ty);
    }
    if ns == crate::tabular::NS_UI && local == "Color" {
        return color_of(n);
    }
    if CALL_ENUMS.iter().any(|e| e.ns == ns) {
        let mode = ns == NS_ENTERPRISE && WRITE_ENUMS.iter().any(|(l, _)| *l == local);
        if !mode && !CALL_ENUMS.iter().any(|e| (e.ns, e.local) == (ns, local)) {
            return Err(unsupported());
        }
        let name = leaf_text(n)?.into_owned();
        if mode && write_enum(local, &name).is_some() {
            return Ok(Value::SysEnum(ty.clone(), name));
        }
        if call_enum(local, &name).is_none() {
            return Err(XmlError::UnsupportedType(format!("{{{ns}}}{local} {name}")));
        }
        return Ok(Value::SysEnum(ty.clone(), name));
    }
    let collection = matches!(
        (ns, local),
        (
            NS_CORE,
            "Array"
                | "FixedArray"
                | "Structure"
                | "FixedStructure"
                | "Map"
                | "FixedMap"
                | "ValueTable"
                | "ValueTree"
                | "ValueListType"
        )
    );
    if collection {
        if depth >= MAX_DEPTH {
            return Err(XmlError::TooDeep);
        }
        return match local {
            "ValueTable" => tabular::table_of(n, depth + 1).map(Value::ValueTable),
            "ValueTree" => tabular::tree_of(n, depth + 1).map(Value::ValueTree),
            "ValueListType" => tabular::list_of(n, depth + 1).map(Value::ValueList),
            _ => collection_of(n, local, depth + 1),
        };
    }
    if (ns, local) == (NS_CORE, "Type") {
        let text = leaf_text(n)?;
        return resolve_type_text(n, text.trim())
            .map(Value::Type)
            .ok_or_else(|| XmlError::Shape(format!("the type {text:?}")));
    }
    if (ns, local) == (NS_CORE, "TypeDescription") {
        return tabular::type_description(n);
    }
    let primitive = matches!(
        (ns, local),
        (NS_XS, "string" | "decimal" | "boolean" | "dateTime")
            | (NS_CORE, "UUID" | "Null" | "ValueStorage")
    );
    if !primitive {
        return Err(unsupported());
    }
    let text = leaf_text(n)?;
    let text = text.as_ref();
    Ok(match (ns, local) {
        (NS_XS, "string") => Value::String(text.to_string()),
        (NS_XS, "decimal") => Value::Number(Decimal::parse(text)?),
        (NS_XS, "boolean") => match text {
            "true" | "1" => Value::Bool(true),
            "false" | "0" => Value::Bool(false),
            _ => return Err(ValueError::Bool(text.to_string()).into()),
        },
        (NS_XS, "dateTime") => Value::Date(Date::parse_xsd(text)?),
        (NS_CORE, "UUID") => Value::Uuid(Uuid::parse(text)?),
        (NS_CORE, "Null") => Value::Null,
        (NS_CORE, "ValueStorage") => Value::ValueStorage(text.to_string()),
        _ => return Err(unsupported()),
    })
}

fn elements<'a, 'i>(n: Node<'a, 'i>) -> Result<Vec<Node<'a, 'i>>, XmlError> {
    let mut out = Vec::new();
    for c in n.children() {
        if c.is_element() {
            out.push(c);
        } else if c.is_text() && !c.text().unwrap_or("").trim().is_empty() {
            return Err(XmlError::Shape(format!(
                "text inside <{}>",
                n.tag_name().name()
            )));
        }
    }
    Ok(out)
}

fn expect_core(n: Node, local: &str) -> Result<(), XmlError> {
    if n.tag_name().namespace() == Some(NS_CORE) && n.tag_name().name() == local {
        return Ok(());
    }
    Err(XmlError::Shape(format!(
        "expected core <{local}>, found <{}>{}",
        n.tag_name().name(),
        n.tag_name()
            .namespace()
            .map(|ns| format!(" in {ns}"))
            .unwrap_or_default()
    )))
}

fn single_core<'a, 'i>(n: Node<'a, 'i>, local: &str) -> Result<Node<'a, 'i>, XmlError> {
    match elements(n)?.as_slice() {
        [c] => {
            expect_core(*c, local)?;
            Ok(*c)
        }
        other => Err(XmlError::Shape(format!(
            "<{}> holds {} elements, expected one <{local}>",
            n.tag_name().name(),
            other.len()
        ))),
    }
}

fn collection_of(n: Node, local: &str, depth: usize) -> Result<Value, XmlError> {
    let fixed = local.starts_with("Fixed");
    let children = elements(n)?;
    Ok(match local {
        "Array" | "FixedArray" => {
            let mut items = Vec::with_capacity(children.len());
            for c in children {
                expect_core(c, "Value")?;
                items.push(value_at(c, depth)?);
            }
            Value::Array(Array { fixed, items })
        }
        "Structure" | "FixedStructure" => {
            let mut st = if fixed {
                Structure::new_fixed()
            } else {
                Structure::new()
            };
            for c in children {
                expect_core(c, "Property")?;
                let Some(name) = c.attribute("name") else {
                    return Err(XmlError::Shape("<Property> without name".to_string()));
                };
                let v = value_at(single_core(c, "Value")?, depth)?;
                if st.insert(name, v)?.is_some() {
                    return Err(XmlError::Shape(format!("repeated structure key {name:?}")));
                }
            }
            Value::Structure(st)
        }
        _ => {
            let mut m = if fixed { Map::new_fixed() } else { Map::new() };
            for c in children {
                expect_core(c, "pair")?;
                let [k, v] = elements(c)?[..] else {
                    return Err(XmlError::Shape(
                        "<pair> must hold <Key> and <Value>".to_string(),
                    ));
                };
                expect_core(k, "Key")?;
                expect_core(v, "Value")?;
                let key = value_at(k, depth)?;
                let shown = format!("{key:?}");
                if m.insert(key, value_at(v, depth)?)?.is_some() {
                    return Err(XmlError::Shape(format!("repeated map key {shown}")));
                }
            }
            Value::Map(m)
        }
    })
}

pub(crate) fn is_exception(body: &[u8]) -> bool {
    let text = value_text(body);
    xml_tree::parse(&text).is_ok_and(|d| {
        let r = d.root_element();
        r.tag_name().name() == "exception"
            && r.tag_name().namespace() == Some(crate::answer::NS_VRS)
    })
}

pub fn parse_exception(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(strip_bom(body));
    let doc = match xml_tree::parse(&text) {
        Ok(d) => d,
        Err(_) => return text.chars().take(200).collect(),
    };
    let reason = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "exception")
        .and_then(|n| n.attribute("reason"))
        .unwrap_or("");
    let descr = text_by_local(&doc, NS_CORE, "descr").unwrap_or_default();
    if reason.is_empty() {
        return descr.trim().to_string();
    }
    format!("{reason}: {descr}").trim().to_string()
}

pub fn exception_causes(body: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(strip_bom(body));
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    let core = |n: &roxmltree::Node, local: &str| {
        n.is_element() && n.tag_name().name() == local && n.tag_name().namespace() == Some(NS_CORE)
    };
    let Some(mut at) = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "exception")
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    while let Some(inner) = at.children().find(|c| core(c, "inner")) {
        if let Some(d) = inner
            .children()
            .find(|c| core(c, "descr"))
            .and_then(|d| d.text())
        {
            out.push(d.trim().to_string());
        }
        at = inner;
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionInfo {
    pub brief: String,
    pub friendly: Option<String>,
    pub can_create_report: bool,
    pub category: Option<usize>,
    pub helper_text: Option<String>,
    pub detail: String,
}

impl Default for ExceptionInfo {
    fn default() -> Self {
        Self {
            brief: String::new(),
            friendly: None,
            can_create_report: true,
            category: None,
            helper_text: None,
            detail: String::new(),
        }
    }
}

const UI_HELPER_STORED_DATA: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";

const UI_HELPER_RIGHTS: &str = "f0a73adb-f073-43ba-9bc9-b00ecc8938bd";
const UI_HELPER_DELEGATE: &str = "dc462b67-5a44-43ea-bcc7-06664710ac71";
const UI_HELPER_NAVIGATION: &str = "2373684d-5ded-4b49-bf12-ad29337e4510";
const UI_HELPER_DCS: &str = "26508d18-84f5-44c5-87bf-0092afc1cb8a";
const UI_HELPER_DCS_MARK: &str = "5cca6f74-04f3-4616-ac55-9af1878381b2";
const CLSID_LOG_FORM_EXCEPTION: &str = "afd2b550-0d52-4e03-b448-15ed68d87ac5";

const STORED_DATA_BITS: [(usize, Option<bool>); 18] = [
    (0, Some(false)),
    (1, Some(false)),
    (2, Some(true)),
    (3, Some(true)),
    (11, None),
    (8, Some(false)),
    (12, None),
    (13, None),
    (15, None),
    (16, None),
    (17, None),
    (22, None),
    (18, None),
    (23, Some(true)),
    (25, None),
    (19, None),
    (20, None),
    (24, Some(false)),
];

pub fn error_category(name: &str) -> Option<usize> {
    const NAMES: [&str; 26] = [
        "AccessViolation",
        "LocalFileAccessError",
        "NetworkError",
        "PrinterError",
        "ScriptCompileError",
        "ScriptRuntimeError",
        "ScriptUseError",
        "ExceptionRaisedFromScript",
        "CollaborationSystemError",
        "DataCompositionSettingsError",
        "SessionError",
        "StoredDataError",
        "FullTextSearchError",
        "ExternalDataSourceError",
        "GotoURLError",
        "DatabaseCopyError",
        "NoPermissionToUseFunctionality",
        "MultimediaToolsError",
        "DocumentConversionError",
        "InvalidPassword",
        "SignatureVerificationError",
        "ConfigurationError",
        "DatabaseTablespaceError",
        "SpeechProcessingError",
        "ForcedShutdown",
        "UnsupportedFormat",
    ];
    match name {
        "OtherError" => Some(27),
        "AllErrors" => Some(28),
        _ => NAMES.iter().position(|n| *n == name),
    }
}

const CLSID_BSL_RUNTIME: &str = "8d366056-4d5a-4d88-a207-0ae535b7d28e";
const UI_HELPER_BSL_RUNTIME: &str = "0e0832cd-62d9-46f9-8635-3173f9cf7bba";

fn can_create_report_for_category(category: usize, is_unrecoverable: bool) -> bool {
    match category {
        0..=2 | 7 | 8 | 10 | 14 | 19 | 20 => false,
        9 | 11..=13 | 15..=18 | 22 | 23 | 25 => is_unrecoverable,
        _ => true,
    }
}

fn category_bit(bits: &str, bit: usize) -> bool {
    let bytes = bits.trim().as_bytes();
    bit < bytes.len() && bytes[bytes.len() - 1 - bit] == b'1'
}

pub fn parse_exception_info(body: &[u8]) -> ExceptionInfo {
    let text = String::from_utf8_lossy(strip_bom(body));
    let Ok(doc) = xml_tree::parse(&text) else {
        return ExceptionInfo::default();
    };
    let core = |n: &roxmltree::Node, local: &str| {
        n.is_element() && n.tag_name().name() == local && n.tag_name().namespace() == Some(NS_CORE)
    };
    let Some(root) = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "exception")
    else {
        return ExceptionInfo::default();
    };

    let mut chain = Vec::new();
    let mut cur = Some(root);
    while let Some(node) = cur {
        chain.push(node);
        cur = node.children().find(|c| core(c, "inner"));
    }

    let bsl_message = |node: &roxmltree::Node| -> Option<String> {
        node.children()
            .find(|c| c.is_element() && c.tag_name().name() == "message")
            .and_then(|c| c.text())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let node_descr = |node: &roxmltree::Node| -> Option<String> {
        node.children()
            .find(|c| core(c, "descr"))
            .and_then(|c| c.text())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let mut last_descr = String::new();
    for node in &chain {
        if let Some(d) = node_descr(node) {
            last_descr = d;
        }
    }
    let brief = match chain.last() {
        Some(innermost)
            if innermost
                .attribute("clsid")
                .is_some_and(|c| c.eq_ignore_ascii_case(CLSID_BSL_RUNTIME)) =>
        {
            bsl_message(innermost).unwrap_or(last_descr)
        }
        _ => last_descr,
    };

    let mut friendly = None;
    for node in &chain {
        if node_helper(node).eq_ignore_ascii_case(UI_HELPER_BSL_RUNTIME)
            && node
                .attribute("clsid")
                .is_some_and(|c| c.eq_ignore_ascii_case(CLSID_BSL_RUNTIME))
            && node.attribute("reason") == Some("36")
            && let Some(msg) = bsl_message(node)
        {
            if !category_bit(node_bits(node), 21) {
                friendly = Some(msg);
            }
            break;
        }
    }
    let taken = ui_helper(&chain, false);
    let detail = chain
        .iter()
        .filter_map(node_descr)
        .collect::<Vec<_>>()
        .join("\nпо причине:\n");
    ExceptionInfo {
        brief,
        friendly,
        can_create_report: taken.as_ref().is_none_or(|t| t.2),
        category: taken.as_ref().map(|t| t.0),
        helper_text: taken.map(|t| t.1),
        detail,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerError {
    pub description: String,
    pub module: String,
    pub line: u32,
    pub source: String,
    pub code: String,
    pub additional: String,
    pub categories: Vec<usize>,
    pub stack: Vec<(String, u32, String)>,
    pub cause: Option<Box<ServerError>>,
}

pub fn parse_server_error(body: &[u8]) -> Option<ServerError> {
    let text = value_text(body);
    let doc = xml_tree::parse(&text).ok()?;
    let root = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "exception")?;
    let mut chain = vec![root];
    while let Some(inner) = chain.last().and_then(|n| node_core(n, "inner")) {
        chain.push(inner);
    }
    let mut out = None;
    for node in chain.iter().rev() {
        let mut error = one_error(node);
        error.cause = out.take().map(Box::new);
        out = Some(error);
    }
    out
}

pub fn error_info_error(exception: &str) -> Option<ServerError> {
    let text = format!(
        "<v xmlns:lfexc=\"{}\" xmlns:v8=\"{NS_CORE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{exception}</v>",
        crate::value::NS_LOGFORM_EXCEPTION
    );
    parse_server_error(text.as_bytes())
}

const RAISED: [usize; 2] = [5, 7];

fn one_error(node: &roxmltree::Node<'_, '_>) -> ServerError {
    let bsl = |n: &roxmltree::Node<'_, '_>, name: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
            .map(|c| c.text().unwrap_or_default().to_string())
    };
    let place = |n: &roxmltree::Node<'_, '_>| {
        (
            n.attribute("module").unwrap_or_default().to_string(),
            n.attribute("line")
                .and_then(|l| l.parse().ok())
                .unwrap_or_default(),
            bsl(n, "source").unwrap_or_default().trim().to_string(),
        )
    };
    let (module, line, source) = place(node);
    let mut stack: Vec<_> = node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "stackTraceElement")
        .map(|c| place(&c))
        .collect();
    stack.reverse();
    let categories = match node_core(node, "category") {
        Some(_) => {
            let bits = node_bits(node);
            (0..bits.len()).filter(|n| category_bit(bits, *n)).collect()
        }
        None if node.attribute("reason") == Some("36")
            && node
                .attribute("clsid")
                .is_some_and(|c| c.eq_ignore_ascii_case(CLSID_BSL_RUNTIME)) =>
        {
            RAISED.to_vec()
        }
        None => Vec::new(),
    };
    ServerError {
        description: bsl(node, "message").unwrap_or_else(|| node_descr(node).unwrap_or_default()),
        module,
        line,
        source,
        code: bsl(node, "code").unwrap_or_default(),
        additional: bsl(node, "additionalInfo").unwrap_or_default(),
        categories,
        stack,
        cause: None,
    }
}

fn node_core<'a, 'i>(
    node: &roxmltree::Node<'a, 'i>,
    local: &str,
) -> Option<roxmltree::Node<'a, 'i>> {
    node.children().find(|c| {
        c.is_element() && c.tag_name().name() == local && c.tag_name().namespace() == Some(NS_CORE)
    })
}

fn node_descr(node: &roxmltree::Node<'_, '_>) -> Option<String> {
    node_core(node, "descr")
        .and_then(|c| c.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn node_helper<'a>(node: &roxmltree::Node<'a, '_>) -> &'a str {
    node_core(node, "uiHelperUUID")
        .and_then(|c| c.text())
        .map(str::trim)
        .unwrap_or("")
}

fn node_bits<'a>(node: &roxmltree::Node<'a, '_>) -> &'a str {
    node_core(node, "category")
        .and_then(|c| c.text())
        .unwrap_or("")
}

fn ui_helper(
    chain: &[roxmltree::Node<'_, '_>],
    unrecoverable: bool,
) -> Option<(usize, String, bool)> {
    chain
        .iter()
        .enumerate()
        .find_map(|(i, node)| helper_fill(chain, i, node, unrecoverable))
}

fn helper_fill(
    chain: &[roxmltree::Node<'_, '_>],
    at: usize,
    node: &roxmltree::Node<'_, '_>,
    unrecoverable: bool,
) -> Option<(usize, String, bool)> {
    let helper = node_helper(node);
    let bits = node_bits(node);
    let has_inner = at + 1 < chain.len();
    let descr = || node_descr(node).unwrap_or_default();
    let is = |uuid: &str| helper.eq_ignore_ascii_case(uuid);
    if is(UI_HELPER_RIGHTS) {
        let lf = node
            .attribute("clsid")
            .is_some_and(|c| c.eq_ignore_ascii_case(CLSID_LOG_FORM_EXCEPTION));
        return (lf && category_bit(bits, 0)).then(|| (0, descr(), false));
    }
    if is(UI_HELPER_STORED_DATA) || (is(UI_HELPER_DELEGATE) && !has_inner) {
        return STORED_DATA_BITS
            .iter()
            .find(|(bit, _)| category_bit(bits, *bit))
            .map(|(bit, report)| (*bit, descr(), report.unwrap_or(unrecoverable)));
    }
    if is(UI_HELPER_BSL_RUNTIME) {
        if !node
            .attribute("clsid")
            .is_some_and(|c| c.eq_ignore_ascii_case(CLSID_BSL_RUNTIME))
            || node.attribute("reason") != Some("36")
        {
            return None;
        }
        let msg = node
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "message")
            .and_then(|c| c.text())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;
        if category_bit(bits, 21) {
            return Some((21, UNEXPECTED_ERROR.to_string(), true));
        }
        return Some(
            match (0..26).find(|&i| i != 5 && i != 7 && category_bit(bits, i)) {
                Some(i) => (i, msg, can_create_report_for_category(i, unrecoverable)),
                None => (7, msg, false),
            },
        );
    }
    if is(UI_HELPER_NAVIGATION) {
        return (!has_inner && category_bit(bits, 14))
            .then(|| (14, NAVIGATION_ERROR.to_string(), false));
    }
    if is(UI_HELPER_DCS) {
        if !category_bit(bits, 9) {
            return None;
        }
        if has_inner && ui_helper(&chain[at + 1..], unrecoverable).is_some() {
            return None;
        }
        let text = chain[at + 1..]
            .iter()
            .find(|n| node_helper(n).eq_ignore_ascii_case(UI_HELPER_DCS_MARK))
            .and_then(node_descr)
            .unwrap_or_else(descr);
        return Some((9, text, unrecoverable));
    }
    None
}

pub const UNEXPECTED_ERROR: &str = "Непредвиденная ошибка";
const NAVIGATION_ERROR: &str = "Ошибка перехода по навигационной ссылке";

pub fn build_call_request(name: &str, params: &[Value]) -> Result<Vec<u8>, XmlError> {
    if !params.iter().all(fits_depth) {
        return Err(XmlError::TooDeep);
    }
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" ",
    );
    r.push_str(&format!("name=\"{}\"", escape_attr(name)));
    if params.is_empty() {
        r.push_str("/>");
    } else {
        r.push('>');
        for p in params {
            push_param(&mut r, p);
        }
        r.push_str("</request>");
    }
    Ok(r.into_bytes())
}

pub fn parse_call_request(body: &[u8]) -> Result<(String, Vec<Option<Value>>), XmlError> {
    let (name, params) = parse_call_request_parts(body)?;
    let mut out = Vec::with_capacity(params.len());
    for p in params {
        out.push(match p {
            CallParam::Value(v) => v,
            CallParam::SpreadsheetDocument(_) => {
                return Err(XmlError::UnsupportedType(format!(
                    "{{{NS_SPREADSHEET}}}SpreadsheetDocument"
                )));
            }
            CallParam::SettingsComposer(_) => {
                return Err(XmlError::UnsupportedType(format!(
                    "{{{NS_DCS_SETTINGS}}}SettingsComposer"
                )));
            }
            CallParam::FormData(_) => {
                return Err(XmlError::UnsupportedType(
                    "{http://v8.1c.ru/8.2/uobjects}FormDataStructure".to_string(),
                ));
            }
        });
    }
    Ok((name, out))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallParam {
    Value(Option<Value>),
    SpreadsheetDocument(String),
    SettingsComposer(String),
    FormData(String),
}

pub fn parse_call_request_parts(body: &[u8]) -> Result<(String, Vec<CallParam>), XmlError> {
    let text = value_text(body);
    let doc = xml_tree::parse(&text)?;
    let root = doc.root_element();
    if root.tag_name().name() != "request" {
        return Err(XmlError::Parse(format!(
            "call request root <{}>",
            root.tag_name().name()
        )));
    }
    let name = root
        .attribute("name")
        .filter(|n| !n.is_empty())
        .ok_or_else(|| XmlError::Parse("call request without a method name".to_string()))?;
    let mut params = Vec::new();
    for n in root.children().filter(|n| n.is_element()) {
        if n.tag_name().namespace() != Some(NS_MODULES) || n.tag_name().name() != "param" {
            return Err(XmlError::Shape(format!(
                "<{}> in a call request",
                n.tag_name().name()
            )));
        }
        let omitted = n.attributes().len() == 0 && !n.has_children();
        params.push(if omitted {
            CallParam::Value(None)
        } else if spreadsheet(n) {
            CallParam::SpreadsheetDocument(as_form_value(&doc, n))
        } else if settings_composer(n) {
            CallParam::SettingsComposer(as_form_value(&doc, n))
        } else if form_data(n) {
            CallParam::FormData(as_form_value(&doc, n))
        } else {
            CallParam::Value(Some(value_of(n)?))
        });
    }
    Ok((name.to_string(), params))
}

pub fn build_call_response(
    name: &str,
    ret: Option<&Value>,
    params: &[Option<Value>],
) -> Result<Vec<u8>, XmlError> {
    let params: Vec<Option<CallPart<'_>>> = params
        .iter()
        .map(|p| p.as_ref().map(CallPart::Value))
        .collect();
    build_call_response_parts(name, ret.map(CallPart::Value), &params)
}

thread_local! {
    static SERVER_WRITES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct ServerWrites(bool);

impl ServerWrites {
    fn enter() -> Self {
        Self(SERVER_WRITES.with(|w| w.replace(true)))
    }
}

impl Drop for ServerWrites {
    fn drop(&mut self) {
        SERVER_WRITES.with(|w| w.set(self.0));
    }
}

#[derive(Debug, Clone, Copy)]
pub enum CallPart<'a> {
    Value(&'a Value),
    Raw(&'a str),
}

pub fn build_call_response_parts(
    name: &str,
    ret: Option<CallPart<'_>>,
    params: &[Option<CallPart<'_>>],
) -> Result<Vec<u8>, XmlError> {
    let fits = |p: &CallPart<'_>| match p {
        CallPart::Value(v) => fits_depth(v),
        CallPart::Raw(_) => true,
    };
    if !ret.as_ref().is_none_or(fits) || !params.iter().flatten().all(fits) {
        return Err(XmlError::TooDeep);
    }
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" \
xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" ",
    );
    r.push_str(&format!("name=\"{}\"", escape_attr(name)));
    if ret.is_none() && params.is_empty() {
        r.push_str("/>");
        return Ok(r.into_bytes());
    }
    r.push('>');
    let _server = ServerWrites::enter();
    match ret {
        Some(CallPart::Value(v)) => push_value(&mut r, "m:ret", v),
        Some(CallPart::Raw(x)) => r.push_str(x),
        None => {}
    }
    for p in params {
        match p {
            Some(CallPart::Value(v)) => push_param(&mut r, v),
            Some(CallPart::Raw(x)) => r.push_str(x),
            None => r.push_str("<m:param/>"),
        }
    }
    r.push_str("</response>");
    Ok(r.into_bytes())
}

pub(crate) fn params_xml(params: &[Value]) -> Result<String, XmlError> {
    if !params.iter().all(fits_depth) {
        return Err(XmlError::TooDeep);
    }
    let mut r = String::new();
    for p in params {
        push_param(&mut r, p);
    }
    Ok(r)
}

pub(crate) fn value_list_of(n: Node) -> Result<crate::tabular::ValueList, XmlError> {
    tabular::list_of(n, 0)
}

pub(crate) fn value_list_content(l: &crate::tabular::ValueList) -> String {
    let mut r = String::new();
    tabular::push_list(&mut r, l);
    r
}

pub fn value_element(elem: &str, v: &Value) -> Result<String, XmlError> {
    if !fits_depth(v) {
        return Err(XmlError::TooDeep);
    }
    let mut r = String::new();
    push_value(&mut r, elem, v);
    Ok(r)
}

fn root_namespaces() -> String {
    format!(
        "xmlns:cfg=\"{NS_CONFIG}\" xmlns:v8=\"{NS_CORE}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\""
    )
}

pub fn value_document(v: &Value) -> Result<String, XmlError> {
    let _server = ServerWrites::enter();
    let text = value_element("value", v)?;
    Ok(text.replacen("<value", &format!("<value {}", root_namespaces()), 1))
}

pub fn parse_value_document(xml: &str) -> Result<Value, XmlError> {
    let doc = crate::xml_tree::parse(xml).map_err(|e| XmlError::Parse(e.to_string()))?;
    value_of(doc.root_element())
}

pub(crate) fn value_element_as(
    elem: &str,
    v: &Value,
    implied: Option<&TypeName>,
) -> Result<String, XmlError> {
    if !fits_depth(v) {
        return Err(XmlError::TooDeep);
    }
    let mut r = String::new();
    push_value_as(&mut r, elem, v, implied);
    Ok(r)
}

fn push_param(r: &mut String, v: &Value) {
    push_value(r, "m:param", v);
}

fn push_value(r: &mut String, elem: &str, v: &Value) {
    push_value_as(r, elem, v, None);
}

fn push_value_as(r: &mut String, elem: &str, v: &Value, implied: Option<&TypeName>) {
    if matches!(v, Value::Omitted) {
        r.push_str(&format!("<{elem}/>"));
        return;
    }
    let Some(ty) = v.type_name() else {
        r.push_str(&format!("<{elem} xsi:nil=\"true\"/>"));
        return;
    };
    if let Value::ErrorInfo(exception) = v {
        let head = format!(
            "<{elem} xmlns:lfexc=\"{}\" xsi:type=\"lfexc:BSLExceptionValue\"",
            crate::value::NS_LOGFORM_EXCEPTION
        );
        match exception {
            Some(x) => r.push_str(&format!("{head}>{x}</{elem}>")),
            None => r.push_str(&format!("{head}/>")),
        }
        return;
    }
    if let Value::Picture(name) = v {
        let (decl, qname) = qname_of(&ty, "d3p1");
        if name.is_empty() {
            r.push_str(&format!("<{elem}{decl} xsi:type=\"{qname}\" t=\"false\"/>"));
            return;
        }
        let reference = if SERVER_WRITES.with(std::cell::Cell::get) {
            format!("{}:{name}", qname.split_once(':').map_or("", |(p, _)| p))
        } else {
            format!("{{{}}}{name}", ty.ns())
        };
        r.push_str(&format!(
            "<{elem}{decl} xsi:type=\"{qname}\" t=\"false\" ref=\"{}\"/>",
            escape_attr(&reference)
        ));
        return;
    }
    if let Value::Ui {
        local,
        attrs,
        text: Some(UiPart::Name { ns, local: style }),
    } = v
        && local == "Border"
        && ns == crate::tabular::NS_UI
    {
        let attrs: String = attrs
            .iter()
            .map(|(k, a)| match a {
                UiPart::Plain(t) => format!(" {k}=\"{}\"", escape_attr(t)),
                UiPart::Name { local, .. } => format!(" {k}=\"{}\"", escape_attr(local)),
            })
            .collect();
        r.push_str(&format!(
            "<{elem} xmlns:d3p1=\"{}\" xsi:type=\"d3p1:Border\"{attrs}><d3p1:style \
xsi:type=\"d3p1:ControlBorderType\">{}</d3p1:style></{elem}>",
            crate::tabular::NS_UI,
            escape_text(style)
        ));
        return;
    }
    if let Value::Ui { local, attrs, text } = v {
        let mut prefixes: Vec<(String, String)> = Vec::new();
        let mut lexical = |part: &UiPart, attr: bool| -> String {
            match part {
                UiPart::Plain(t) => t.clone(),
                UiPart::Name { ns, local } => {
                    let own = match ns.as_str() {
                        NS_STYLE if attr => Some("style"),
                        NS_SYS_FONTS if attr => Some("sys"),
                        _ => None,
                    };
                    let named = |p: &str| p == "style" || p == "sys";
                    let found = prefixes.iter().find(|(n, p)| {
                        n == ns && (Some(p.as_str()) == own || (own.is_none() && !named(p)))
                    });
                    let prefix = match found {
                        Some((_, p)) => p.clone(),
                        None => {
                            let p = if let Some(own) = own {
                                own.to_string()
                            } else {
                                let others = prefixes.iter().filter(|(_, p)| !named(p)).count();
                                format!("d3p{}", others + 2)
                            };
                            prefixes.push((ns.clone(), p.clone()));
                            p
                        }
                    };
                    format!("{prefix}:{local}")
                }
            }
        };
        let attrs: String = attrs
            .iter()
            .map(|(k, a)| format!(" {k}=\"{}\"", escape_attr(&lexical(a, true))))
            .collect();
        let text = text.as_ref().map(|t| lexical(t, false));
        let decls: String = prefixes
            .iter()
            .map(|(ns, p)| format!(" xmlns:{p}=\"{}\"", escape_attr(ns)))
            .collect();
        let head = format!(
            "<{elem} xmlns:d3p1=\"{}\"{decls} xsi:type=\"d3p1:{local}\"{attrs}",
            crate::tabular::NS_UI
        );
        match text {
            Some(t) => r.push_str(&format!("{head}>{}</{elem}>", escape_text(&t))),
            None => r.push_str(&format!("{head}/>")),
        }
        return;
    }
    let attr = if implied == Some(&ty) {
        String::new()
    } else {
        let prefix = match v {
            Value::SysEnum(..) => CALL_ENUMS
                .iter()
                .find(|e| (ty.ns(), ty.local()) == (e.ns, e.local))
                .map_or(
                    if ty.ns() == NS_ENTERPRISE {
                        "d5p1"
                    } else {
                        "app"
                    },
                    |e| e.prefix,
                ),
            _ => "d3p1",
        };
        let (decl, qname) = qname_of(&ty, prefix);
        format!("{decl} xsi:type=\"{qname}\"")
    };
    if let Value::Type(t) = v {
        let (decl, qname) = qname_of(t, "d3p1");
        r.push_str(&format!(
            "<{elem}{decl}{attr}>{}</{elem}>",
            escape_text(&qname)
        ));
        return;
    }
    if let Value::TypeDescription { description, sets } = v {
        tabular::push_type_description(r, elem, &attr, description, sets);
        return;
    }
    let text = v.lexical().unwrap_or_default();
    let empty = match v {
        Value::Array(a) => a.items.is_empty(),
        Value::Structure(st) => st.is_empty(),
        Value::Map(m) => m.is_empty(),
        Value::ValueTable(t) => t.is_empty(),
        Value::ValueTree(t) => t.is_empty(),
        Value::ValueList(_) => false,
        _ => text.is_empty(),
    };
    if empty {
        r.push_str(&format!("<{elem}{attr}/>"));
        return;
    }
    r.push_str(&format!("<{elem}{attr}>"));
    match v {
        Value::Array(a) => {
            for item in &a.items {
                push_value(r, "v8:Value", item);
            }
        }
        Value::Structure(st) => {
            for (key, item) in st.props() {
                r.push_str(&format!("<v8:Property name=\"{}\">", escape_attr(key)));
                push_value(r, "v8:Value", item);
                r.push_str("</v8:Property>");
            }
        }
        Value::Map(m) => {
            for (key, item) in m.pairs() {
                r.push_str("<v8:pair>");
                push_value(r, "v8:Key", key);
                push_value(r, "v8:Value", item);
                r.push_str("</v8:pair>");
            }
        }
        Value::ValueTable(t) => tabular::push_table(r, t),
        Value::ValueTree(t) => tabular::push_tree(r, t),
        Value::ValueList(l) => tabular::push_list(r, l),
        _ => r.push_str(&escape_text(&text)),
    }
    r.push_str(&format!("</{elem}>"));
}

fn qname_of(ty: &TypeName, prefix: &str) -> (String, String) {
    match ty.known_prefix() {
        Some(p) => (String::new(), format!("{p}:{}", ty.local())),
        None => (
            format!(" xmlns:{prefix}=\"{}\"", escape_attr(ty.ns())),
            format!("{prefix}:{}", ty.local()),
        ),
    }
}

pub fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\r', "&#13;")
}

pub(crate) fn escape_attr(s: &str) -> String {
    escape_text(s)
        .replace('"', "&quot;")
        .replace('\n', "&#10;")
        .replace('\t', "&#9;")
}
