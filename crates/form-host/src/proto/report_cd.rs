use super::dcs::{Field, Kind};
use super::query::QueryError;
use appobj::Application;
use dcs_objects::UserFieldExpr;
use md_model::{Configuration, MdKind};

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const CURRENT_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

fn refuse(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(format!("the class report: {}", what.into()))
}

fn prefix(ns: Option<&str>) -> Result<&'static str, QueryError> {
    Ok(match ns {
        Some("http://v8.1c.ru/8.1/data/core") => "v8:",
        Some("http://www.w3.org/2001/XMLSchema") => "xs:",
        Some(XSI) => "xsi:",
        Some("http://v8.1c.ru/8.1/data-composition-system/schema") | None => "",
        Some(other) => return Err(refuse(format!("the namespace {other}"))),
    })
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

fn content(node: roxmltree::Node, out: &mut String) -> Result<(), QueryError> {
    let elements: Vec<_> = node.children().filter(|c| c.is_element()).collect();
    if elements.is_empty() {
        escape(node.text().unwrap_or(""), out);
        return Ok(());
    }
    for c in elements {
        element(c, c.tag_name().name(), out)?;
    }
    Ok(())
}

fn element(node: roxmltree::Node, name: &str, out: &mut String) -> Result<(), QueryError> {
    let tag = format!("{}{name}", prefix(node.tag_name().namespace())?);
    out.push('<');
    out.push_str(&tag);
    for a in node.attributes() {
        out.push(' ');
        out.push_str(prefix(a.namespace())?);
        out.push_str(a.name());
        out.push_str("=\"");
        escape(a.value(), out);
        out.push('"');
    }
    out.push('>');
    content(node, out)?;
    out.push_str("</");
    out.push_str(&tag);
    out.push('>');
    Ok(())
}

fn title_text(node: roxmltree::Node) -> Option<String> {
    if node.attribute((XSI, "type")) == Some("xs:string") {
        return Some(node.text().unwrap_or("").to_string());
    }
    node.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
        .find(|i| {
            i.children()
                .any(|l| l.tag_name().name() == "lang" && l.text() == Some("ru"))
        })
        .and_then(|i| {
            i.children()
                .find(|c| c.tag_name().name() == "content")
                .map(|c| c.text().unwrap_or("").to_string())
        })
}

fn single_type<'a>(ty: roxmltree::Node<'a, 'a>) -> Option<&'a str> {
    let mut types = ty
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type");
    let first = types.next()?;
    if types.next().is_some() {
        return None;
    }
    first.text()
}

pub(crate) fn ccd_with(
    app: &Application,
    report: &str,
    selection: bool,
    user_fields: &[UserFieldExpr],
) -> Result<String, QueryError> {
    let cfg = &app.model().config;
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Report && o.name == report)
        .ok_or_else(|| refuse(format!("no report {report}")))?;
    let Some(id) = o
        .props
        .iter()
        .find(|p| p.name == "MainDataCompositionSchema")
        .and_then(|p| match &p.value {
            md_model::Value::Ref(r) => r.id,
            _ => None,
        })
    else {
        return Ok(EMPTY.to_string());
    };
    let body = app
        .options()
        .templates
        .as_ref()
        .ok_or_else(|| refuse("the bodies of the templates"))?
        .read(id, false)
        .map_err(refuse)?
        .ok_or_else(|| refuse("the body of the main schema"))?;
    let xml = body
        .files
        .iter()
        .find(|(n, _)| n == "Template.xml")
        .map(|(_, b)| b.clone())
        .ok_or_else(|| refuse("the main schema without Template.xml"))?;
    let mut out = params(&xml)?;
    const TAIL: &str = "</item></item></ccd>";
    const EMPTY_TAIL: &str = "<item/></item></ccd>";
    let mut extra = String::new();
    let cached = |xml: &[u8]| {
        if selection {
            super::report_fields::cached_selection_fields(cfg, xml)
        } else {
            super::report_fields::cached_fields(cfg, xml)
        }
    };
    if let Ok(fields) = cached(&xml) {
        extra.push_str(&fields);
    }
    if !user_fields.is_empty() {
        extra.push_str(&user_field_infos(cfg, &xml, user_fields));
    }
    if !extra.is_empty() {
        if out.ends_with(EMPTY_TAIL) {
            out.truncate(out.len() - EMPTY_TAIL.len());
            out.push_str(&format!("<item>{extra}</item></item></ccd>"));
        } else if out.ends_with(TAIL) {
            out.insert_str(out.len() - TAIL.len(), &extra);
        }
    }
    Ok(out)
}

pub(crate) fn schema_xml(app: &Application, report: &str) -> Result<Option<Vec<u8>>, QueryError> {
    let cfg = &app.model().config;
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Report && o.name == report)
        .ok_or_else(|| refuse(format!("no report {report}")))?;
    let Some(id) = o
        .props
        .iter()
        .find(|p| p.name == "MainDataCompositionSchema")
        .and_then(|p| match &p.value {
            md_model::Value::Ref(r) => r.id,
            _ => None,
        })
    else {
        return Ok(None);
    };
    let body = app
        .options()
        .templates
        .as_ref()
        .ok_or_else(|| refuse("the bodies of the templates"))?
        .read(id, false)
        .map_err(refuse)?
        .ok_or_else(|| refuse("the body of the main schema"))?;
    body.files
        .iter()
        .find(|(n, _)| n == "Template.xml")
        .map(|(_, b)| Some(b.clone()))
        .ok_or_else(|| refuse("the main schema without Template.xml"))
}

pub(crate) fn variants(
    app: &Application,
    report: &str,
) -> Result<Option<Vec<(String, String)>>, QueryError> {
    let Some(xml) = schema_xml(app, report)? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&xml).map_err(|_| refuse("the schema is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = roxmltree::Document::parse(text).map_err(|e| refuse(format!("the schema: {e}")))?;
    let mut out = Vec::new();
    for v in doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "settingsVariant")
    {
        let kid = |name: &str| v.children().find(|c| c.tag_name().name() == name);
        let name = kid("name").and_then(|n| n.text()).unwrap_or("").to_string();
        let presentation = kid("presentation")
            .map(|p| {
                p.descendants()
                    .find(|c| c.tag_name().name() == "content")
                    .and_then(|c| c.text())
                    .or_else(|| p.text())
                    .unwrap_or("")
                    .to_string()
            })
            .unwrap_or_default();
        out.push((name, presentation));
    }
    Ok(Some(out))
}

pub(crate) struct ParameterInfo {
    pub(crate) title: String,
    pub(crate) always: bool,
    pub(crate) mark: bool,
}

pub(crate) fn parameter_info(xml: &[u8], name: &str) -> Result<Option<ParameterInfo>, QueryError> {
    let text = std::str::from_utf8(xml).map_err(|_| refuse("the schema is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = roxmltree::Document::parse(text).map_err(|e| refuse(format!("the schema: {e}")))?;
    let Some(p) = doc.root_element().children().find(|c| {
        c.is_element()
            && c.tag_name().name() == "parameter"
            && c.children()
                .find(|n| n.tag_name().name() == "name")
                .and_then(|n| n.text())
                == Some(name)
    }) else {
        return Ok(None);
    };
    let child = |n: &str| {
        p.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
    };
    let Some(title) = child("title").and_then(title_text) else {
        return Ok(None);
    };
    Ok(Some(ParameterInfo {
        title,
        always: child("use").and_then(|u| u.text()) == Some("Always"),
        mark: child("denyIncompleteValues").and_then(|u| u.text()) == Some("true"),
    }))
}

const EMPTY: &str =
    "<ccd xsi:type=\"DCSAvailableSettingsInfoCache\"><item><setupObject/><item/></item></ccd>";

pub(crate) fn params(xml: &[u8]) -> Result<String, QueryError> {
    let text = std::str::from_utf8(xml).map_err(|_| refuse("the schema is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = roxmltree::Document::parse(text).map_err(|e| refuse(format!("the schema: {e}")))?;
    let mut out =
        String::from("<ccd xsi:type=\"DCSAvailableSettingsInfoCache\"><item><setupObject/>");
    let parameters: Vec<_> = doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "parameter")
        .collect();
    if parameters.is_empty() {
        out.push_str("<item/>");
    } else {
        out.push_str("<item>");
        for p in parameters {
            let child = |name: &str| {
                p.children()
                    .find(|c| c.is_element() && c.tag_name().name() == name)
            };
            for c in p.children().filter(|c| c.is_element()) {
                let n = c.tag_name().name();
                if !matches!(
                    n,
                    "name"
                        | "title"
                        | "valueType"
                        | "value"
                        | "useRestriction"
                        | "expression"
                        | "denyIncompleteValues"
                        | "use"
                        | "availableAsField"
                ) {
                    return Err(refuse(format!("a parameter with {n}")));
                }
            }
            let name = child("name")
                .and_then(|n| n.text())
                .ok_or_else(|| refuse("a parameter without a name"))?;
            let title = child("title")
                .and_then(title_text)
                .ok_or_else(|| refuse(format!("the parameter {name} without a Russian title")))?;
            let ty = child("valueType")
                .ok_or_else(|| refuse(format!("the parameter {name} without valueType")))?;
            let value = child("value")
                .ok_or_else(|| refuse(format!("the parameter {name} without value")))?;
            out.push_str("<parameter><dataPathInt>");
            escape(name, &mut out);
            out.push_str("</dataPathInt><dataPathRus/><title>");
            escape(&title, &mut out);
            out.push_str("</title>");
            let applied = single_type(ty).and_then(|t| {
                let (p, local) = t.split_once(':')?;
                (ty.descendants()
                    .find(|c| c.tag_name().name() == "Type")?
                    .lookup_namespace_uri(Some(p))
                    == Some(CURRENT_CONFIG))
                .then(|| format!("cfg:{local}"))
            });
            match &applied {
                Some(t) if ty.children().filter(|c| c.is_element()).count() == 1 => {
                    out.push_str("<valueType><v8:Type>");
                    escape(t, &mut out);
                    out.push_str("</v8:Type></valueType>");
                }
                Some(_) => {
                    return Err(refuse(format!(
                        "the parameter {name} of a type of the configuration with qualifiers"
                    )));
                }
                None => element(ty, "valueType", &mut out)?,
            }
            if value.attribute((XSI, "nil")) == Some("true") {
                if single_type(ty) == Some("xs:dateTime") {
                    out.push_str(
                        "<defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</defaultValue>",
                    );
                } else if applied
                    .as_deref()
                    .is_some_and(|t| t.starts_with("cfg:DocumentRef."))
                {
                    out.push_str("<defaultValue xsi:nil=\"true\"/>");
                } else if let Some(t) = applied.as_deref().filter(|t| t.contains("Ref.")) {
                    out.push_str("<defaultValue xsi:type=\"");
                    escape(t, &mut out);
                    out.push_str("\">00000000-0000-0000-0000-000000000000</defaultValue>");
                } else {
                    return Err(refuse(format!(
                        "the parameter {name} with a nil value of an unobserved type"
                    )));
                }
            } else if value
                .attribute((XSI, "type"))
                .is_some_and(|t| t.ends_with(":DesignTimeValue"))
            {
                let t = applied
                    .as_deref()
                    .filter(|t| t.starts_with("cfg:EnumRef."))
                    .ok_or_else(|| {
                        refuse(format!(
                            "the parameter {name} with a design time value of another type"
                        ))
                    })?;
                let text = value.text().unwrap_or("");
                let enum_name = t.trim_start_matches("cfg:EnumRef.");
                let v = text
                    .strip_prefix("Перечисление.")
                    .and_then(|r| r.strip_prefix(enum_name))
                    .and_then(|r| r.strip_prefix('.'))
                    .ok_or_else(|| {
                        refuse(format!(
                            "the parameter {name} with the design time value {text}"
                        ))
                    })?;
                out.push_str("<defaultValue xsi:type=\"");
                escape(t, &mut out);
                out.push_str("\">");
                escape(v, &mut out);
                out.push_str("</defaultValue>");
            } else {
                element(value, "defaultValue", &mut out)?;
            }
            if child("denyIncompleteValues").and_then(|u| u.text()) == Some("true") {
                out.push_str("<denyIncompleteValues>true</denyIncompleteValues>");
            }
            match child("use").and_then(|u| u.text()) {
                None => {}
                Some("Always") => out.push_str("<use>Always</use>"),
                Some(other) => {
                    return Err(refuse(format!("the parameter {name} with use {other}")));
                }
            }
            if child("useRestriction").and_then(|u| u.text()) == Some("true") {
                out.push_str("<visible>false</visible>");
            }
            out.push_str("</parameter>");
        }
        out.push_str("</item>");
    }
    out.push_str("</item></ccd>");
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum UfType {
    Str {
        len: u32,
        fixed: bool,
    },
    Num {
        digits: u32,
        fraction: u32,
        nonnegative: bool,
    },
    Date(String),
    Bool,
    Ref(String),
    Uuid,
    Binary(u32),
    SysEnum(String),
    Other(String),
}

struct SchemaParam {
    name: String,
    title: String,
    types: Vec<UfType>,
}

fn schema_params_for_uf(schema: &[u8]) -> Vec<SchemaParam> {
    let Ok(text) = std::str::from_utf8(schema) else {
        return Vec::new();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "parameter")
    {
        let child = |n: &str| {
            p.children()
                .find(|c| c.is_element() && c.tag_name().name() == n)
        };
        let Some(name) = child("name").and_then(|n| n.text()).map(str::trim) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let title = child("title")
            .and_then(title_text)
            .unwrap_or_else(|| name.to_string());
        let types = child("valueType")
            .map(uf_types_from_xml)
            .unwrap_or_default();
        out.push(SchemaParam {
            name: name.to_string(),
            title,
            types,
        });
    }
    out
}

fn uf_types_from_xml(vt: roxmltree::Node) -> Vec<UfType> {
    let child = |n: &str| {
        vt.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
    };
    fn child_text<'a>(p: roxmltree::Node<'a, 'a>, n: &str) -> &'a str {
        p.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
            .and_then(|c| c.text())
            .map(str::trim)
            .unwrap_or("")
    }
    let mut out = Vec::new();
    for t in vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
    {
        let Some(raw) = t.text().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let (prefix, local) = raw.split_once(':').unwrap_or(("", raw));
        let ns = if prefix.is_empty() {
            None
        } else {
            t.lookup_namespace_uri(Some(prefix))
        };
        if raw == "xs:dateTime" || local == "dateTime" {
            let fr = child("DateQualifiers")
                .map(|dq| child_text(dq, "DateFractions"))
                .filter(|s| !s.is_empty())
                .unwrap_or("DateTime")
                .to_string();
            push_uf_type(&mut out, UfType::Date(fr));
        } else if raw == "xs:decimal" || local == "decimal" {
            let (digits, fraction, nonnegative) = if let Some(nq) = child("NumberQualifiers") {
                (
                    child_text(nq, "Digits").parse().unwrap_or(0),
                    child_text(nq, "FractionDigits").parse().unwrap_or(0),
                    child_text(nq, "AllowedSign") == "Nonnegative",
                )
            } else {
                (0, 0, false)
            };
            push_uf_type(
                &mut out,
                UfType::Num {
                    digits,
                    fraction,
                    nonnegative,
                },
            );
        } else if raw == "xs:boolean" || local == "boolean" {
            push_uf_type(&mut out, UfType::Bool);
        } else if raw == "xs:string" || local == "string" {
            let (len, fixed) = if let Some(sq) = child("StringQualifiers") {
                (
                    child_text(sq, "Length").parse().unwrap_or(0),
                    child_text(sq, "AllowedLength") == "Fixed",
                )
            } else {
                (0, false)
            };
            push_uf_type(&mut out, UfType::Str { len, fixed });
        } else if raw == "xs:base64Binary" || local == "base64Binary" {
            push_uf_type(&mut out, UfType::Binary(0));
        } else if local == "UUID" {
            push_uf_type(&mut out, UfType::Uuid);
        } else if ns == Some(CURRENT_CONFIG) || local.contains("Ref.") {
            push_uf_type(&mut out, UfType::Ref(local.to_string()));
        } else {
            push_uf_type(&mut out, UfType::Other(raw.to_string()));
        }
    }
    out
}

fn uf_types_from_kind(kind: &Kind) -> Vec<UfType> {
    match kind {
        Kind::Str(len) => vec![UfType::Str {
            len: *len,
            fixed: false,
        }],
        Kind::Num {
            digits,
            fraction,
            nonnegative,
        } => vec![UfType::Num {
            digits: *digits,
            fraction: *fraction,
            nonnegative: *nonnegative,
        }],
        Kind::Date(fr) => vec![UfType::Date((*fr).to_string())],
        Kind::Bool => vec![UfType::Bool],
        Kind::Ref(r) => vec![UfType::Ref(r.clone())],
        Kind::Refs(rs) => rs.iter().map(|r| UfType::Ref(r.clone())).collect(),
        Kind::RefOrFixedStr(r, len) => vec![
            UfType::Ref(r.clone()),
            UfType::Str {
                len: *len,
                fixed: true,
            },
        ],
        Kind::Uuid => vec![UfType::Uuid],
        Kind::RecordType => vec![UfType::SysEnum("ent:AccumulationRecordType".to_string())],
        Kind::DocType(_) | Kind::Table | Kind::Characteristic(_) => Vec::new(),
    }
}

fn push_uf_type(list: &mut Vec<UfType>, ty: UfType) {
    match &ty {
        UfType::Str { len, fixed } => {
            if let Some(UfType::Str { len: el, fixed: ef }) =
                list.iter_mut().find(|x| matches!(x, UfType::Str { .. }))
            {
                if *el == 0 || *len == 0 {
                    *el = 0;
                    *ef = false;
                } else {
                    *el = (*el).max(*len);
                    *ef = *ef && *fixed;
                }
                return;
            }
        }
        UfType::Num {
            digits,
            fraction,
            nonnegative,
        } => {
            if let Some(UfType::Num {
                digits: ed,
                fraction: ef,
                nonnegative: en,
            }) = list.iter_mut().find(|x| matches!(x, UfType::Num { .. }))
            {
                if *ed == 0 || *digits == 0 {
                    *ed = 0;
                } else {
                    *ed = (*ed).max(*digits);
                }
                *ef = (*ef).max(*fraction);
                *en = *en && *nonnegative;
                return;
            }
        }
        UfType::Date(fr) => {
            if let Some(UfType::Date(ef)) = list.iter_mut().find(|x| matches!(x, UfType::Date(_))) {
                if ef != fr {
                    *ef = "DateTime".to_string();
                }
                return;
            }
        }
        _ => {
            if list.contains(&ty) {
                return;
            }
        }
    }
    list.push(ty);
}

fn merge_uf_types(mut a: Vec<UfType>, b: Vec<UfType>) -> Vec<UfType> {
    for t in b {
        push_uf_type(&mut a, t);
    }
    a
}

fn uf_compare_kinds(types: &[UfType]) -> u32 {
    if types
        .iter()
        .any(|t| matches!(t, UfType::Str { len: 0, .. }))
    {
        return 1_033_280;
    }
    if types.is_empty() {
        return 1_048_575;
    }
    let mut mask = 0u32;
    for t in types {
        match t {
            UfType::Binary(0) => return 0,
            UfType::Ref(_) => mask |= 64_387,
            UfType::Date(_) | UfType::Num { .. } | UfType::SysEnum(_) => mask |= 51_391,
            UfType::Bool => mask |= 49_155,
            UfType::Str { .. } => mask |= 1_035_519,
            UfType::Binary(_) | UfType::Uuid => mask |= 51_331,
            UfType::Other(_) => {}
        }
    }
    mask
}

fn write_uf_value_type(types: &[UfType], out: &mut String) {
    if types.is_empty() {
        return;
    }
    out.push_str("<valueType>");
    for t in types {
        match t {
            UfType::Date(fr) => {
                out.push_str("<v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>");
                escape(fr, out);
                out.push_str("</v8:DateFractions></v8:DateQualifiers>");
            }
            UfType::Num {
                digits,
                fraction,
                nonnegative,
            } => {
                let sign = if *nonnegative { "Nonnegative" } else { "Any" };
                out.push_str(&format!(
                    "<v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>{digits}</v8:Digits>\
                     <v8:FractionDigits>{fraction}</v8:FractionDigits><v8:AllowedSign>{sign}</v8:AllowedSign></v8:NumberQualifiers>"
                ));
            }
            UfType::Bool => {
                out.push_str("<v8:Type>xs:boolean</v8:Type>");
            }
            UfType::Str { len, fixed } => {
                let allowed = if *fixed { "Fixed" } else { "Variable" };
                out.push_str(&format!(
                    "<v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>{len}</v8:Length>\
                     <v8:AllowedLength>{allowed}</v8:AllowedLength></v8:StringQualifiers>"
                ));
            }
            UfType::Ref(r) => {
                out.push_str("<v8:Type>cfg:");
                escape(r, out);
                out.push_str("</v8:Type>");
            }
            UfType::Uuid => {
                out.push_str("<v8:Type>v8:UUID</v8:Type>");
            }
            UfType::Binary(_) => {
                out.push_str("<v8:Type>xs:base64Binary</v8:Type>");
            }
            UfType::SysEnum(name) | UfType::Other(name) => {
                out.push_str("<v8:Type>");
                escape(name, out);
                out.push_str("</v8:Type>");
            }
        }
    }
    out.push_str("</valueType>");
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn format_pres_ident(s: &str) -> String {
    if is_valid_ident(s) {
        s.to_string()
    } else {
        format!("[{s}]")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum UfTok {
    Ident(String),
    Bracket(String),
    Param(String),
    Number(String),
    Str(String),
    Dot,
    Comma,
    LParen,
    RParen,
    Op(String),
}

fn tokenize_uf(input: &str) -> Result<Vec<UfTok>, ()> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '.' => {
                out.push(UfTok::Dot);
                i += 1;
            }
            ',' => {
                out.push(UfTok::Comma);
                i += 1;
            }
            '(' => {
                out.push(UfTok::LParen);
                i += 1;
            }
            ')' => {
                out.push(UfTok::RParen);
                i += 1;
            }
            '+' | '-' | '*' | '/' | '=' => {
                out.push(UfTok::Op(c.to_string()));
                i += 1;
            }
            '<' => {
                if chars.get(i + 1) == Some(&'>') {
                    out.push(UfTok::Op("<>".to_string()));
                    i += 2;
                } else if chars.get(i + 1) == Some(&'=') {
                    out.push(UfTok::Op("<=".to_string()));
                    i += 2;
                } else {
                    out.push(UfTok::Op("<".to_string()));
                    i += 1;
                }
            }
            '>' => {
                if chars.get(i + 1) == Some(&'=') {
                    out.push(UfTok::Op(">=".to_string()));
                    i += 2;
                } else {
                    out.push(UfTok::Op(">".to_string()));
                    i += 1;
                }
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while let Some(&ch) = chars.get(i) {
                    if ch == '"' {
                        if chars.get(i + 1) == Some(&'"') {
                            s.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        s.push(ch);
                        i += 1;
                    }
                }
                if !closed {
                    return Err(());
                }
                out.push(UfTok::Str(s));
            }
            '[' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while let Some(&ch) = chars.get(i) {
                    if ch == ']' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    s.push(ch);
                    i += 1;
                }
                if !closed || s.is_empty() {
                    return Err(());
                }
                out.push(UfTok::Bracket(s));
            }
            '&' => {
                i += 1;
                let mut s = String::new();
                if chars.get(i) == Some(&'[') {
                    i += 1;
                    let mut closed = false;
                    while let Some(&ch) = chars.get(i) {
                        if ch == ']' {
                            i += 1;
                            closed = true;
                            break;
                        }
                        s.push(ch);
                        i += 1;
                    }
                    if !closed || s.is_empty() {
                        return Err(());
                    }
                } else {
                    while let Some(&ch) = chars.get(i) {
                        if ch.is_alphanumeric() || ch == '_' {
                            s.push(ch);
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    if s.is_empty() {
                        return Err(());
                    }
                }
                out.push(UfTok::Param(s));
            }
            d if d.is_ascii_digit() => {
                let mut s = String::new();
                let mut seen_dot = false;
                while let Some(&ch) = chars.get(i) {
                    if ch.is_ascii_digit() {
                        s.push(ch);
                        i += 1;
                    } else if ch == '.'
                        && !seen_dot
                        && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                    {
                        seen_dot = true;
                        s.push('.');
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(UfTok::Number(s));
            }
            a if a.is_alphabetic() || a == '_' => {
                let mut s = String::new();
                while let Some(&ch) = chars.get(i) {
                    if ch.is_alphanumeric() || ch == '_' {
                        s.push(ch);
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(UfTok::Ident(s));
            }
            _ => return Err(()),
        }
    }
    Ok(out)
}

struct EvalExpr {
    norm: String,
    pres: String,
    types: Vec<UfType>,
    has_agg: bool,
}

struct UfParser<'a> {
    cfg: &'a Configuration,
    fields: &'a [Field],
    params: &'a [SchemaParam],
    toks: &'a [UfTok],
    pos: usize,
}

fn kw(s: &str, ru: &str, en: &str) -> bool {
    let f = bsl_prim::fold_name(s);
    f == bsl_prim::fold_name(ru) || f == bsl_prim::fold_name(en)
}

fn is_agg_fn(name: &str) -> bool {
    let f = bsl_prim::fold_name(name);
    [
        "сумма",
        "sum",
        "количество",
        "count",
        "количестворазличные",
        "countdistinct",
        "минимум",
        "min",
        "максимум",
        "max",
        "среднее",
        "avg",
        "любой",
        "any",
        "каждый",
        "every",
        "соединитьстроки",
        "joinstrings",
    ]
    .iter()
    .any(|k| f == *k)
}

impl<'a> UfParser<'a> {
    fn peek(&self) -> Option<&'a UfTok> {
        self.toks.get(self.pos)
    }

    fn peek_ident(&self, ru: &str, en: &str) -> bool {
        matches!(self.peek(), Some(UfTok::Ident(s)) if kw(s, ru, en))
    }

    fn bump(&mut self) -> Option<&'a UfTok> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn parse_or(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_and()?;
        while self.peek_ident("ИЛИ", "OR") {
            let Some(UfTok::Ident(op)) = self.bump() else {
                return Err(());
            };
            let rhs = self.parse_and()?;
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types: vec![UfType::Bool],
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_not()?;
        while self.peek_ident("И", "AND") {
            let Some(UfTok::Ident(op)) = self.bump() else {
                return Err(());
            };
            let rhs = self.parse_not()?;
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types: vec![UfType::Bool],
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_not(&mut self) -> Result<EvalExpr, ()> {
        if self.peek_ident("НЕ", "NOT") {
            let Some(UfTok::Ident(op)) = self.bump() else {
                return Err(());
            };
            let rhs = self.parse_not()?;
            return Ok(EvalExpr {
                norm: format!("{op} {}", rhs.norm),
                pres: format!("{op} {}", rhs.pres),
                types: vec![UfType::Bool],
                has_agg: rhs.has_agg,
            });
        }
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_add()?;
        loop {
            if let Some(UfTok::Op(op)) = self.peek()
                && matches!(op.as_str(), "=" | "<>" | "<" | "<=" | ">" | ">=")
            {
                let op = op.clone();
                self.bump();
                let rhs = self.parse_add()?;
                lhs = EvalExpr {
                    norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                    pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                    types: vec![UfType::Bool],
                    has_agg: lhs.has_agg || rhs.has_agg,
                };
            } else if self.peek_ident("ПОДОБНО", "LIKE") {
                let Some(UfTok::Ident(op)) = self.bump() else {
                    return Err(());
                };
                let rhs = self.parse_add()?;
                lhs = EvalExpr {
                    norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                    pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                    types: vec![UfType::Bool],
                    has_agg: lhs.has_agg || rhs.has_agg,
                };
            } else if self.peek_ident("ЕСТЬ", "IS") {
                let Some(UfTok::Ident(is_kw)) = self.bump() else {
                    return Err(());
                };
                let not_kw = if self.peek_ident("НЕ", "NOT") {
                    match self.bump() {
                        Some(UfTok::Ident(s)) => Some(s.as_str()),
                        _ => None,
                    }
                } else {
                    None
                };
                if !self.peek_ident("NULL", "NULL") {
                    return Err(());
                }
                let Some(UfTok::Ident(null_kw)) = self.bump() else {
                    return Err(());
                };
                let suffix = match not_kw {
                    Some(n) => format!("{is_kw} {n} {null_kw}"),
                    None => format!("{is_kw} {null_kw}"),
                };
                lhs = EvalExpr {
                    norm: format!("{} {suffix}", lhs.norm),
                    pres: format!("{} {suffix}", lhs.pres),
                    types: vec![UfType::Bool],
                    has_agg: lhs.has_agg,
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_mul()?;
        while let Some(UfTok::Op(op)) = self.peek()
            && matches!(op.as_str(), "+" | "-")
        {
            let op = op.clone();
            self.bump();
            let rhs = self.parse_mul()?;
            let types = if op == "+"
                && lhs.types.iter().all(|t| matches!(t, UfType::Str { .. }))
                && rhs.types.iter().all(|t| matches!(t, UfType::Str { .. }))
                && !lhs.types.is_empty()
                && !rhs.types.is_empty()
            {
                vec![UfType::Str {
                    len: 0,
                    fixed: false,
                }]
            } else {
                vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }]
            };
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types,
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_unary()?;
        while let Some(UfTok::Op(op)) = self.peek()
            && matches!(op.as_str(), "*" | "/")
        {
            let op = op.clone();
            self.bump();
            let rhs = self.parse_unary()?;
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types: vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }],
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<EvalExpr, ()> {
        if let Some(UfTok::Op(op)) = self.peek()
            && matches!(op.as_str(), "+" | "-")
        {
            let op = op.clone();
            self.bump();
            let rhs = self.parse_unary()?;
            return Ok(EvalExpr {
                norm: format!("{op}{}", rhs.norm),
                pres: format!("{op}{}", rhs.pres),
                types: vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }],
                has_agg: rhs.has_agg,
            });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<EvalExpr, ()> {
        match self.peek() {
            Some(UfTok::LParen) => {
                self.bump();
                let inner = self.parse_or()?;
                if self.bump() != Some(&UfTok::RParen) {
                    return Err(());
                }
                Ok(EvalExpr {
                    norm: format!("({})", inner.norm),
                    pres: format!("({})", inner.pres),
                    types: inner.types,
                    has_agg: inner.has_agg,
                })
            }
            Some(UfTok::Number(n)) => {
                let n = n.clone();
                self.bump();
                let (digits, fraction) = match n.split_once('.') {
                    Some((i, f)) => ((i.len() + f.len()) as u32, f.len() as u32),
                    None => (n.len() as u32, 0),
                };
                Ok(EvalExpr {
                    norm: n.clone(),
                    pres: n,
                    types: vec![UfType::Num {
                        digits,
                        fraction,
                        nonnegative: true,
                    }],
                    has_agg: false,
                })
            }
            Some(UfTok::Str(s)) => {
                let s = s.clone();
                self.bump();
                let quoted = format!("\"{}\"", s.replace('"', "\"\""));
                Ok(EvalExpr {
                    norm: quoted.clone(),
                    pres: quoted,
                    types: vec![UfType::Str {
                        len: s.chars().count() as u32,
                        fixed: false,
                    }],
                    has_agg: false,
                })
            }
            Some(UfTok::Param(name)) => {
                let name = name.clone();
                self.bump();
                let p = self
                    .params
                    .iter()
                    .find(|p| bsl_prim::fold_name(&p.name) == bsl_prim::fold_name(&name))
                    .ok_or(())?;
                Ok(EvalExpr {
                    norm: format!("&{}", p.name),
                    pres: format!("&{}", format_pres_ident(&p.title)),
                    types: p.types.clone(),
                    has_agg: false,
                })
            }
            Some(UfTok::Ident(s)) if kw(s, "ВЫБОР", "CASE") => self.parse_case(),
            Some(UfTok::Ident(s)) if kw(s, "ИСТИНА", "TRUE") || kw(s, "ЛОЖЬ", "FALSE") => {
                let s = s.clone();
                self.bump();
                Ok(EvalExpr {
                    norm: s.clone(),
                    pres: s,
                    types: vec![UfType::Bool],
                    has_agg: false,
                })
            }
            Some(UfTok::Ident(s))
                if kw(s, "NULL", "NULL") || kw(s, "НЕОПРЕДЕЛЕНО", "UNDEFINED") =>
            {
                let s = s.clone();
                self.bump();
                Ok(EvalExpr {
                    norm: s.clone(),
                    pres: s,
                    types: Vec::new(),
                    has_agg: false,
                })
            }
            Some(UfTok::Ident(_)) if self.toks.get(self.pos + 1) == Some(&UfTok::LParen) => {
                self.parse_call()
            }
            Some(UfTok::Ident(_) | UfTok::Bracket(_)) => self.parse_field_path(),
            _ => Err(()),
        }
    }

    fn parse_case(&mut self) -> Result<EvalExpr, ()> {
        let Some(UfTok::Ident(case_kw)) = self.bump() else {
            return Err(());
        };
        let mut norm = case_kw.clone();
        let mut pres = case_kw.clone();
        let mut types = Vec::new();
        let mut has_agg = false;
        let mut saw_when = false;
        while self.peek_ident("КОГДА", "WHEN") {
            saw_when = true;
            let Some(UfTok::Ident(when_kw)) = self.bump() else {
                return Err(());
            };
            let cond = self.parse_or()?;
            if !self.peek_ident("ТОГДА", "THEN") {
                return Err(());
            }
            let Some(UfTok::Ident(then_kw)) = self.bump() else {
                return Err(());
            };
            let val = self.parse_or()?;
            has_agg = has_agg || cond.has_agg || val.has_agg;
            types = merge_uf_types(types, val.types);
            norm.push_str(&format!(" {when_kw} {} {then_kw} {}", cond.norm, val.norm));
            pres.push_str(&format!(" {when_kw} {} {then_kw} {}", cond.pres, val.pres));
        }
        if !saw_when {
            return Err(());
        }
        if self.peek_ident("ИНАЧЕ", "ELSE") {
            let Some(UfTok::Ident(else_kw)) = self.bump() else {
                return Err(());
            };
            let val = self.parse_or()?;
            has_agg = has_agg || val.has_agg;
            types = merge_uf_types(types, val.types);
            norm.push_str(&format!(" {else_kw} {}", val.norm));
            pres.push_str(&format!(" {else_kw} {}", val.pres));
        }
        if !self.peek_ident("КОНЕЦ", "END") {
            return Err(());
        }
        let Some(UfTok::Ident(end_kw)) = self.bump() else {
            return Err(());
        };
        norm.push_str(&format!(" {end_kw}"));
        pres.push_str(&format!(" {end_kw}"));
        Ok(EvalExpr {
            norm,
            pres,
            types,
            has_agg,
        })
    }

    fn parse_call(&mut self) -> Result<EvalExpr, ()> {
        let Some(UfTok::Ident(name)) = self.bump() else {
            return Err(());
        };
        let name = name.clone();
        if self.bump() != Some(&UfTok::LParen) {
            return Err(());
        }
        let mut args = Vec::new();
        if self.peek() != Some(&UfTok::RParen) {
            loop {
                args.push(self.parse_or()?);
                if self.peek() == Some(&UfTok::Comma) {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        if self.bump() != Some(&UfTok::RParen) {
            return Err(());
        }
        let has_agg = is_agg_fn(&name) || args.iter().any(|a| a.has_agg);
        let norm_args: Vec<&str> = args.iter().map(|a| a.norm.as_str()).collect();
        let pres_args: Vec<&str> = args.iter().map(|a| a.pres.as_str()).collect();
        let f = bsl_prim::fold_name(&name);
        let types = match f.as_str() {
            "сумма" | "sum" => {
                let frac = args
                    .first()
                    .and_then(|a| {
                        a.types.iter().find_map(|t| match t {
                            UfType::Num { fraction, .. } => Some(*fraction),
                            _ => None,
                        })
                    })
                    .unwrap_or(0);
                vec![UfType::Num {
                    digits: 38,
                    fraction: frac,
                    nonnegative: false,
                }]
            }
            "количество" | "count" | "количестворазличные" | "countdistinct" =>
            {
                vec![UfType::Num {
                    digits: 15,
                    fraction: 0,
                    nonnegative: false,
                }]
            }
            "среднее"
            | "avg"
            | "разностьдат"
            | "datediff"
            | "год"
            | "year"
            | "квартал"
            | "quarter"
            | "месяц"
            | "month"
            | "деньгода"
            | "dayofyear"
            | "день"
            | "day"
            | "деньнедели"
            | "weekday"
            | "неделя"
            | "week"
            | "час"
            | "hour"
            | "минута"
            | "minute"
            | "секунда"
            | "second" => {
                vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }]
            }
            "минимум" | "min" | "максимум" | "max" | "любой" | "any" => {
                args.first().map(|a| a.types.clone()).unwrap_or_default()
            }
            "естьnull" | "isnull" => {
                let mut merged = Vec::new();
                for a in &args {
                    merged = merge_uf_types(merged, a.types.clone());
                }
                merged
            }
            "строка"
            | "string"
            | "подстрока"
            | "substring"
            | "представление"
            | "presentation"
            | "соединитьстроки"
            | "joinstrings" => vec![UfType::Str {
                len: 0,
                fixed: false,
            }],
            "началопериода"
            | "beginofperiod"
            | "конецпериода"
            | "endofperiod"
            | "добавитькдате"
            | "dateadd"
            | "датавремя"
            | "datetime" => {
                vec![UfType::Date("DateTime".to_string())]
            }
            "каждый" | "every" => vec![UfType::Bool],
            _ => Vec::new(),
        };
        Ok(EvalExpr {
            norm: format!("{name}({})", norm_args.join(", ")),
            pres: format!("{name}({})", pres_args.join(", ")),
            types,
            has_agg,
        })
    }

    fn parse_field_path(&mut self) -> Result<EvalExpr, ()> {
        let mut segs = Vec::new();
        match self.bump() {
            Some(UfTok::Ident(s) | UfTok::Bracket(s)) => segs.push(s.clone()),
            _ => return Err(()),
        }
        while self.peek() == Some(&UfTok::Dot) {
            self.bump();
            match self.bump() {
                Some(UfTok::Ident(s) | UfTok::Bracket(s)) => segs.push(s.clone()),
                _ => return Err(()),
            }
        }
        let path = segs.join(".");
        if let Ok(Some(resolved)) =
            super::dcs::resolve_field_path(self.cfg, None, self.fields, &path)
        {
            let norm = resolved.int.clone();
            let pres = resolved
                .title
                .split('.')
                .map(format_pres_ident)
                .collect::<Vec<_>>()
                .join(".");
            return Ok(EvalExpr {
                norm,
                pres,
                types: uf_types_from_kind(&resolved.kind),
                has_agg: false,
            });
        }
        if let Some((base, _)) = super::dcs::parse_date_folder_suffix(&path)
            && let Ok(Some(resolved)) =
                super::dcs::resolve_field_path(self.cfg, None, self.fields, base)
            && let Kind::Date(fr) = resolved.kind
        {
            return Ok(EvalExpr {
                norm: path.clone(),
                pres: path
                    .split('.')
                    .map(format_pres_ident)
                    .collect::<Vec<_>>()
                    .join("."),
                types: vec![UfType::Date(fr.to_string())],
                has_agg: false,
            });
        }
        Err(())
    }
}

fn eval_uf_expr(
    cfg: &Configuration,
    fields: &[Field],
    params: &[SchemaParam],
    expr: &str,
) -> Result<EvalExpr, ()> {
    if expr.trim().is_empty() {
        return Ok(EvalExpr {
            norm: String::new(),
            pres: String::new(),
            types: Vec::new(),
            has_agg: false,
        });
    }
    let toks = tokenize_uf(expr)?;
    if toks.is_empty() {
        return Ok(EvalExpr {
            norm: String::new(),
            pres: String::new(),
            types: Vec::new(),
            has_agg: false,
        });
    }
    let mut parser = UfParser {
        cfg,
        fields,
        params,
        toks: &toks,
        pos: 0,
    };
    let res = parser.parse_or()?;
    if parser.pos != toks.len() {
        return Err(());
    }
    Ok(res)
}

pub(crate) fn user_field_infos(
    cfg: &Configuration,
    schema: &[u8],
    user_fields: &[UserFieldExpr],
) -> String {
    let fields = super::report_fields::available_fields(cfg, schema).unwrap_or_default();
    let schema_params = schema_params_for_uf(schema);
    let mut out = String::new();
    for uf in user_fields {
        let detail = eval_uf_expr(cfg, &fields, &schema_params, &uf.detail_expression);
        let total = eval_uf_expr(cfg, &fields, &schema_params, &uf.total_expression);
        out.push_str("<userFieldInfo>");
        match (detail, total) {
            (Ok(d), Ok(t)) => {
                if !d.norm.is_empty() {
                    out.push_str("<expression>");
                    escape(&d.norm, &mut out);
                    out.push_str("</expression>");
                }
                if !d.pres.is_empty() {
                    out.push_str("<presentationExpression>");
                    escape(&d.pres, &mut out);
                    out.push_str("</presentationExpression>");
                }
                if !t.norm.is_empty() {
                    out.push_str("<totalExpression>");
                    escape(&t.norm, &mut out);
                    out.push_str("</totalExpression>");
                }
                if !t.pres.is_empty() {
                    out.push_str("<totalPresentationExpression>");
                    escape(&t.pres, &mut out);
                    out.push_str("</totalPresentationExpression>");
                }
                let merged = merge_uf_types(d.types, t.types);
                write_uf_value_type(&merged, &mut out);
                let is_resource = d.has_agg || t.has_agg || !t.norm.is_empty();
                if is_resource {
                    out.push_str("<isResource>true</isResource>");
                }
                let cmp = uf_compare_kinds(&merged);
                if cmp != 0 {
                    out.push_str(&format!(
                        "<availableCompareKinds>{cmp}</availableCompareKinds>"
                    ));
                }
            }
            _ => {
                if !uf.detail_expression.is_empty() {
                    out.push_str("<expression>");
                    escape(&uf.detail_expression, &mut out);
                    out.push_str("</expression>");
                }
                if !uf.total_expression.is_empty() {
                    out.push_str("<totalExpression>");
                    escape(&uf.total_expression, &mut out);
                    out.push_str("</totalExpression>");
                }
                out.push_str("<valid>false</valid>");
            }
        }
        out.push_str("</userFieldInfo>");
    }
    out
}
