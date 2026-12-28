use crate::model::Sheet;
use roxmltree::Node;
use std::collections::HashMap;
use std::fmt::Write;

const SD: &str = "http://v8.1c.ru/8.2/data/spreadsheet";

const KNOWN: &[(&str, &str)] = &[
    ("http://v8.1c.ru/8.1/data/core", "v8"),
    ("http://v8.1c.ru/8.1/data/ui", "v8ui"),
    ("http://www.w3.org/2001/XMLSchema", "xs"),
    ("http://www.w3.org/2001/XMLSchema-instance", "xsi"),
    ("http://v8.1c.ru/8.1/data/ui/style", "style"),
    ("http://v8.1c.ru/8.1/data/ui/colors/palette", "pal"),
    (SD, "sd"),
];

const OPEN: &str = "<uo:v xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:sd=\"http://v8.1c.ru/8.2/data/spreadsheet\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\">";

const CALL_DATA_OPEN: &str = "<uo:v xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:sd=\"http://v8.1c.ru/8.2/data/spreadsheet\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">";

const SYNCH_OPEN: &str = "<uo:v xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:sd=\"http://v8.1c.ru/8.2/data/spreadsheet\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">";

const CALL_OPEN: &str =
    "<uo:v><changes xmlns=\"http://v8.1c.ru/8.2/data/spreadsheet\"><fullDocument>";

const CALL_OPEN_UI: &str = "<uo:v><changes xmlns=\"http://v8.1c.ru/8.2/data/spreadsheet\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\"><fullDocument>";

const COMPOSE_OPEN: &str = "<uo:v><changes xmlns=\"http://v8.1c.ru/8.2/data/spreadsheet\"><fullDocumentWithoutContent \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">";

const COMPOSE_WHOLE_OPEN: &str = "<uo:v><changes xmlns=\"http://v8.1c.ru/8.2/data/spreadsheet\"><fullDocument \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">";

pub fn distributed_key(id: &str, doc: &[u8; 16]) -> String {
    let mut key = String::with_capacity(104);
    for b in id.to_uppercase().bytes().chain(doc.iter().copied()) {
        let _ = write!(key, "{b:02X}");
    }
    key
}

fn esc(s: &str, attr: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(c),
        }
    }
    out
}

pub(crate) fn write(doc_xml: &str, key: &str, depth: usize) -> Result<String, String> {
    write_with_open(OPEN, doc_xml, key, depth)
}

pub(crate) fn write_call_data(doc_xml: &str, key: &str, depth: usize) -> Result<String, String> {
    write_with_open(CALL_DATA_OPEN, doc_xml, key, depth)
}

pub(crate) fn write_synch(doc_xml: &str, key: &str, depth: usize) -> Result<String, String> {
    write_with_open(SYNCH_OPEN, doc_xml, key, depth)
}

fn write_with_open(open: &str, doc_xml: &str, key: &str, depth: usize) -> Result<String, String> {
    let d = xml_tree::parse(doc_xml).map_err(|e| e.to_string())?;
    let mut out = String::from(open);
    let _ = write!(out, "<sd:distributedKey>{key}</sd:distributedKey>");
    let root = d.root_element();
    for c in root.children().filter(Node::is_element) {
        element(&mut out, c, depth + 1, &HashMap::new(), Some("sd"))?;
    }
    out.push_str("</uo:v>");
    Ok(out)
}

pub(crate) fn write_call_changes(doc_xml: &str, key: &str, depth: usize) -> Result<String, String> {
    let d = xml_tree::parse(doc_xml).map_err(|e| e.to_string())?;
    let uses_ui =
        doc_xml.contains("v8ui:") || doc_xml.contains("pal:") || doc_xml.contains("style:");
    let mut out = String::from(if uses_ui { CALL_OPEN_UI } else { CALL_OPEN });
    let _ = write!(out, "<distributedKey>{key}</distributedKey>");
    let root = d.root_element();
    for c in root.children().filter(Node::is_element) {
        element(&mut out, c, depth + 1, &HashMap::new(), None)?;
    }
    out.push_str("</fullDocument></changes></uo:v>");
    Ok(out)
}

pub(crate) fn write_compose_changes(
    doc_xml: &str,
    key: &str,
    depth: usize,
    whole: bool,
) -> Result<String, String> {
    let d = xml_tree::parse(doc_xml).map_err(|e| e.to_string())?;
    let (open, close) = if whole {
        (COMPOSE_WHOLE_OPEN, "</fullDocument></changes></uo:v>")
    } else {
        (
            COMPOSE_OPEN,
            "</fullDocumentWithoutContent></changes></uo:v>",
        )
    };
    let mut out = String::from(open);
    let _ = write!(out, "<distributedKey>{key}</distributedKey>");
    for c in d.root_element().children().filter(Node::is_element) {
        element(&mut out, c, depth + 1, &HashMap::new(), None)?;
    }
    out.push_str(close);
    Ok(out)
}

const RET_ATTRS: &str = " xmlns:mxl=\"http://v8.1c.ru/8.2/data/spreadsheet\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"mxl:SpreadsheetDocument\">";

pub(crate) fn write_ret(doc_xml: &str, tag: &str) -> Result<String, String> {
    let d = xml_tree::parse(doc_xml).map_err(|e| e.to_string())?;
    let mut out = format!("<{tag}{RET_ATTRS}");
    for c in d.root_element().children().filter(Node::is_element) {
        element(&mut out, c, 3, &HashMap::new(), Some("mxl"))?;
    }
    out.push_str(&format!("</{tag}>"));
    Ok(out)
}

fn qname(
    ns: Option<&str>,
    local: &str,
    own: &HashMap<String, String>,
    sd: Option<&str>,
) -> Result<String, String> {
    let Some(ns) = ns else {
        return Ok(local.to_owned());
    };
    if ns == SD {
        return Ok(match sd {
            None => local.to_owned(),
            Some(p) => format!("{p}:{local}"),
        });
    }
    if let Some((_, p)) = KNOWN.iter().find(|(n, _)| *n == ns) {
        return Ok(format!("{p}:{local}"));
    }
    own.get(ns)
        .map(|p| format!("{p}:{local}"))
        .ok_or_else(|| format!("namespace {ns} not declared"))
}

fn qvalue(
    n: Node,
    text: &str,
    own: &HashMap<String, String>,
    default_ns: bool,
    sd: Option<&str>,
) -> String {
    let (prefix, local) = match text.split_once(':') {
        Some((p, l)) if !p.is_empty() && !l.contains(':') && !p.contains(char::is_whitespace) => {
            (Some(p), l)
        }
        _ if default_ns && !text.contains(char::is_whitespace) => (None, text),
        _ => return text.to_owned(),
    };
    let ns = n.lookup_namespace_uri(prefix);
    if !default_ns && ns.is_none_or(|u| !own.contains_key(u)) {
        return text.to_owned();
    }
    match (prefix, ns) {
        (_, Some(ns)) => match qname(Some(ns), local, own, sd) {
            Ok(q) => q,
            Err(_) => text.to_owned(),
        },
        _ => text.to_owned(),
    }
}

fn element(
    out: &mut String,
    n: Node,
    depth: usize,
    own: &HashMap<String, String>,
    sd: Option<&str>,
) -> Result<(), String> {
    if n.is_text() {
        out.push_str(&esc(n.text().unwrap_or_default(), false));
        return Ok(());
    }
    if !n.is_element() {
        return Ok(());
    }
    let mut own = own.clone();
    let mut decls = Vec::new();
    let parent_ns: Vec<&str> = n
        .parent_element()
        .map(|p| p.namespaces().map(|x| x.uri()).collect())
        .unwrap_or_default();
    for x in n.namespaces() {
        let uri = x.uri();
        if parent_ns.contains(&uri) || KNOWN.iter().any(|(k, _)| *k == uri) || own.contains_key(uri)
        {
            continue;
        }
        let p = if uri == "http://v8.1c.ru/8.1/data-composition-system/details" {
            "dcsdet".to_string()
        } else if uri == "http://v8.1c.ru/8.1/data/ui/fonts/system" {
            "sys".to_string()
        } else {
            format!("d{depth}p{}", decls.len() + 1)
        };
        decls.push((p.clone(), uri.to_owned()));
        own.insert(uri.to_owned(), p);
    }
    let name = qname(n.tag_name().namespace(), n.tag_name().name(), &own, sd)?;
    let _ = write!(out, "<{name}");
    for (p, uri) in &decls {
        let _ = write!(out, " xmlns:{p}=\"{}\"", esc(uri, true));
    }
    for a in n.attributes() {
        let an = qname(a.namespace(), a.name(), &own, sd)?;
        let v = if a.namespace() == Some("http://www.w3.org/2001/XMLSchema-instance")
            && a.name() == "type"
        {
            qvalue(n, a.value(), &own, true, sd)
        } else {
            a.value().to_owned()
        };
        let _ = write!(out, " {an}=\"{}\"", esc(&v, true));
    }
    let children: Vec<Node> = n.children().collect();
    if children.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    let only_text = children.iter().all(Node::is_text);
    if only_text {
        let text: String = children.iter().filter_map(|c| c.text()).collect();
        let text = esc(&qvalue(n, &text, &own, false, sd), false);
        if sd != Some("sd")
            && n.tag_name().namespace() == Some(SD)
            && n.tag_name().name() == "picture"
        {
            out.push_str(&text.replace('\n', "\r\n"));
        } else {
            out.push_str(&text);
        }
    } else {
        for c in children
            .into_iter()
            .filter(|c| !(c.is_text() && c.text().is_some_and(|t| t.trim().is_empty())))
        {
            element(out, c, depth + 1, &own, sd)?;
        }
    }
    let _ = write!(out, "</{name}>");
    Ok(())
}

pub fn read(uo_v: &str) -> Result<Sheet, String> {
    let wrapped = format!(
        "<w xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" {}>{uo_v}</w>",
        crate::model::NAMESPACES
    );
    let d = xml_tree::parse(&wrapped).map_err(|e| e.to_string())?;
    let v = d
        .root_element()
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "v")
        .ok_or("no uo:v")?;
    read_node(v)
}

pub fn read_node(v: Node) -> Result<Sheet, String> {
    let mut inner = String::new();
    for c in v.children().filter(|c| {
        c.is_element()
            && !(c.tag_name().namespace() == Some(SD) && c.tag_name().name() == "distributedKey")
    }) {
        element(&mut inner, c, 2, &HashMap::new(), None)?;
    }
    let doc = format!("<document {}>{inner}</document>", crate::model::NAMESPACES);
    crate::xml::read(&doc).map_err(|e| e.to_string())
}
