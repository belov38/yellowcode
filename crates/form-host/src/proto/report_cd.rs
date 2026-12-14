use super::query::QueryError;
use appobj::Application;
use md_model::MdKind;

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
    let cached = |xml: &[u8]| {
        if selection {
            super::report_fields::cached_selection_fields(cfg, xml)
        } else {
            super::report_fields::cached_fields(cfg, xml)
        }
    };
    if out.ends_with(EMPTY_TAIL)
        && let Ok(fields) = cached(&xml)
    {
        out.truncate(out.len() - EMPTY_TAIL.len());
        out.push_str(&format!("<item>{fields}</item></item></ccd>"));
    } else if out.ends_with(TAIL)
        && let Ok(fields) = cached(&xml)
    {
        out.insert_str(out.len() - TAIL.len(), &fields);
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
                } else if let Some(t) = applied.as_deref().filter(|t| t.contains("Ref.")) {
                    out.push_str("<defaultValue xsi:type=\"");
                    escape(t, &mut out);
                    out.push_str("\">00000000-0000-0000-0000-000000000000</defaultValue>");
                } else {
                    return Err(refuse(format!(
                        "the parameter {name} with a nil value of an unobserved type"
                    )));
                }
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
