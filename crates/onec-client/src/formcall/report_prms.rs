use roxmltree::{Document, Node};

use crate::value::Value;
use crate::xml;

const NS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const NS_CORE: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";

const ROOT_PREFIXES: [(&str, &str); 5] = [
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    ("xsi", NS_XSI),
];

const ANSWER_PREFIXES: &str = "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\"";

const VAL_DEPTH: usize = 4;

pub(super) fn settings_val(raw: &str, name: &str, ty: &str) -> Result<Option<String>, String> {
    let wrapped = format!("<r {ANSWER_PREFIXES}>{raw}</r>");
    let doc = Document::parse(&wrapped).map_err(|e| format!("the value of the composer: {e}"))?;
    let Some(el) = doc.root_element().descendants().find(|n| {
        n.is_element()
            && n.tag_name().name() == name
            && n.tag_name().namespace() == Some(NS_SETTINGS)
    }) else {
        return Ok(None);
    };
    let mut inner = String::new();
    for c in el.children() {
        write_node(&mut inner, c, VAL_DEPTH + 1, NS_WS)?;
    }
    Ok(Some(if inner.is_empty() {
        format!("<val xmlns:dcsset=\"{NS_SETTINGS}\" xsi:type=\"dcsset:{ty}\"/>")
    } else {
        format!("<val xmlns:dcsset=\"{NS_SETTINGS}\" xsi:type=\"dcsset:{ty}\">{inner}</val>")
    }))
}

pub(super) fn source_val(type_id: &str, fid: &str) -> String {
    format!(
        "<val xmlns:dcsset=\"{NS_SETTINGS}\" xsi:type=\"dcsset:AvailableSettingsSource\" behaviour=\"0\">\
<dcsset:sourceID xsi:type=\"v8:Array\"><v8:Value xsi:type=\"v8:UUID\">{}</v8:Value>\
<v8:Value xsi:type=\"v8:UUID\">{}</v8:Value></dcsset:sourceID></val>",
        xml::escape_text(type_id),
        xml::escape_text(fid)
    )
}

pub(super) fn plain_val(v: Option<&Value>) -> Result<String, String> {
    match v {
        None | Some(Value::Undefined | Value::Null) => Ok("<val xsi:nil=\"true\"/>".into()),
        Some(v) => xml::value_element("val", v).map_err(|e| e.to_string()),
    }
}

fn root_prefix(ns: &str) -> Option<&'static str> {
    ROOT_PREFIXES
        .iter()
        .find(|(_, n)| *n == ns)
        .map(|(p, _)| *p)
}

fn palette_name(e: Node, t: &str) -> Result<Option<String>, String> {
    let Some((p, name)) = t.split_once(':') else {
        return Ok(None);
    };
    if !["pal", "style", "sys", "web", "win"].contains(&p)
        || name.is_empty()
        || !name.chars().all(|c| c.is_alphanumeric() || c == '_')
    {
        return Ok(None);
    }
    let ns = e.lookup_namespace_uri(Some(p)).ok_or_else(|| {
        format!("a value {t:?} of the settings of a report without its namespace")
    })?;
    Ok(Some(format!("{{{ns}}}{name}")))
}

fn write_node(out: &mut String, node: Node, depth: usize, default: &str) -> Result<(), String> {
    if node.is_text() {
        let t = node.text().unwrap_or_default();
        if let Some(e) = node.parent_element()
            && let Some(clark) = palette_name(e, t)?
        {
            out.push_str(&xml::escape_text(&clark));
            return Ok(());
        }
        out.push_str(&xml::escape_text(t));
        return Ok(());
    }
    if !node.is_element() {
        return Ok(());
    }
    let ns = node.tag_name().namespace().unwrap_or("");
    let local = node.tag_name().name();
    let mut decls = String::new();
    let mut inner_default = default;
    let name = if ns == NS_SETTINGS {
        format!("dcsset:{local}")
    } else if ns == NS_CORE {
        if default != NS_CORE {
            decls.push_str(&format!(" xmlns=\"{NS_CORE}\""));
            inner_default = NS_CORE;
        }
        local.to_string()
    } else if let Some(p) = root_prefix(ns) {
        format!("{p}:{local}")
    } else {
        let p = format!("d{depth}p1");
        decls.push_str(&format!(" xmlns:{p}=\"{ns}\""));
        format!("{p}:{local}")
    };
    let mut attrs = String::new();
    for a in node.attributes() {
        if a.namespace().is_none() && a.name() == "iID" {
            continue;
        }
        if a.namespace() == Some(NS_XSI) && a.name() == "type" {
            let (prefix, tlocal) = match a.value().split_once(':') {
                Some((p, l)) => (Some(p), l),
                None => (None, a.value()),
            };
            let tns = node
                .lookup_namespace_uri(prefix)
                .ok_or_else(|| format!("the type {:?} of the settings of a report", a.value()))?;
            let ty = if tns == NS_SETTINGS {
                format!("dcsset:{tlocal}")
            } else if tns == NS_CORE {
                decls.push_str(&format!(" xmlns:dcscor=\"{NS_CORE}\""));
                format!("dcscor:{tlocal}")
            } else if let Some(p) = root_prefix(tns) {
                format!("{p}:{tlocal}")
            } else {
                let p = format!("d{depth}p1");
                if !decls.contains(&format!("xmlns:{p}=")) {
                    decls.push_str(&format!(" xmlns:{p}=\"{tns}\""));
                }
                format!("{p}:{tlocal}")
            };
            attrs.push_str(&format!(" xsi:type=\"{ty}\""));
            continue;
        }
        if a.namespace() == Some(NS_XSI) && a.name() == "nil" {
            attrs.push_str(&format!(" xsi:nil=\"{}\"", xml::escape_attr(a.value())));
            continue;
        }
        if a.namespace().is_some() {
            return Err(format!(
                "an attribute {} of another namespace in the settings of a report (not observed)",
                a.name()
            ));
        }
        let v = palette_name(node, a.value())?.unwrap_or_else(|| a.value().to_string());
        attrs.push_str(&format!(" {}=\"{}\"", a.name(), xml::escape_attr(&v)));
    }
    let children: Vec<Node> = node
        .children()
        .filter(|c| c.is_element() || (c.is_text() && !c.text().unwrap_or("").is_empty()))
        .collect();
    if children.is_empty() {
        out.push_str(&format!("<{name}{decls}{attrs}/>"));
        return Ok(());
    }
    out.push_str(&format!("<{name}{decls}{attrs}>"));
    for c in children {
        write_node(out, c, depth + 1, inner_default)?;
    }
    out.push_str(&format!("</{name}>"));
    Ok(())
}
