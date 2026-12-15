use roxmltree::{Document, Node};

use super::xml::escape;

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";
const NS_HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";
const NS_XS: &str = "http://www.w3.org/2001/XMLSchema";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(crate) fn form_id(body: &str) -> Option<String> {
    let doc = Document::parse(body.trim_start_matches('\u{feff}')).ok()?;
    doc.root_element()
        .children()
        .find(|c| c.tag_name().name() == "id")
        .and_then(|c| c.text())
        .map(str::to_string)
}

pub(crate) fn answer(elements: &str, layout: &str) -> Result<String, String> {
    let els = Document::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the items of the form: {e}"))?;
    let lay = Document::parse(layout.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the layout of the form: {e}"))?;
    let root = els.root_element();
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"LogFormElementsPresentation\"><me",
    );
    for a in root.attributes() {
        if a.namespace().is_none() {
            out.push_str(&format!(" {}=\"", a.name()));
            escape(a.value(), &mut out);
            out.push('"');
        }
    }
    out.push('>');
    let scope = vec![
        ("xs".to_string(), NS_XS.to_string()),
        ("xsi".to_string(), NS_XSI.to_string()),
    ];
    for c in root.children().filter(|c| c.is_element()) {
        item_xml(c, 3, NS_WS, &scope, &mut out);
    }
    out.push_str("</me>");
    item(&mut out, "Форма", Some("Форма"), None);
    let lay_item = |name: &str| {
        lay.descendants()
            .find(|n| n.has_tag_name((NS_HL, "item")) && n.attribute("name") == Some(name))
    };
    let lay_title = |name: &str| -> Option<String> {
        let it = lay_item(name)?;
        it.descendants()
            .find(|n| n.has_tag_name((NS_HL, "title")) || n.has_tag_name((NS_HL, "pictTitle")))
            .and_then(|t| t.text())
            .map(str::to_string)
    };
    for n in root.descendants().filter(|n| n.is_element()) {
        let Some(name) = n.attribute("name") else {
            continue;
        };
        if in_navigator_or_bar_root(n) {
            continue;
        }
        match n.tag_name().name() {
            "button" => {
                let look = command_uuid(n).and_then(|u| {
                    let place = if n
                        .ancestors()
                        .any(|a| a.has_tag_name((NS_LF, "contextMenu")))
                    {
                        "menu"
                    } else if n.ancestors().any(|a| {
                        a.has_tag_name((NS_LF, "predefined"))
                            && a.parent().is_some_and(|t| t.has_tag_name((NS_LF, "table")))
                    }) {
                        "tablebar"
                    } else {
                        "bar"
                    };
                    super::hippo::command_title_and_importance(u, place)
                        .or_else(|| super::hippo::command_title_and_importance(u, "bar"))
                });
                let present = lay_title(name)
                    .or_else(|| lf_text(n, "title"))
                    .or_else(|| look.and_then(|(t, _)| t).map(str::to_string))
                    .unwrap_or_else(|| name.to_string());
                let laid_unimportant = lay_item(name).is_some_and(|it| {
                    it.descendants()
                        .find(|d| d.has_tag_name((NS_HL, "elem")))
                        .and_then(|e| e.attribute("important"))
                        == Some("false")
                });
                let unimportant = laid_unimportant
                    || n.ancestors().any(|a| {
                        a.has_tag_name((NS_LF, "addition"))
                            && a.attribute("kind") == Some("SearchControl")
                    })
                    || look.is_some_and(|(_, important)| !important);
                item(
                    &mut out,
                    name,
                    Some(&present),
                    Some(if unimportant { "false" } else { "true" }),
                );
            }
            "group" if submenu_of_command_groups(n) => {
                item(&mut out, name, None, None);
            }
            "group" | "table" => item(&mut out, name, Some(name), None),
            "field" => {
                let present = lay_title(&format!("{name}#title"))
                    .or_else(|| lay_title(name))
                    .or_else(|| lf_text(n, "title"))
                    .unwrap_or_else(|| name.to_string());
                item(&mut out, name, Some(&present), None);
            }
            _ => {}
        }
    }
    out.push_str("</response>");
    Ok(out)
}

fn in_navigator_or_bar_root(n: Node) -> bool {
    n.has_tag_name((NS_LF, "autoCommandBar"))
        || n.has_tag_name((NS_LF, "contextMenu"))
        || n.ancestors().any(|a| a.has_tag_name((NS_LF, "navigator")))
}

fn lf_text(n: Node, tag: &str) -> Option<String> {
    n.children()
        .find(|c| c.has_tag_name((NS_LF, tag)))
        .and_then(|t| t.text())
        .map(str::to_string)
}

fn item(out: &mut String, name: &str, present: Option<&str>, important: Option<&str>) {
    out.push_str("<item><name>");
    escape(name, out);
    out.push_str("</name>");
    if let Some(p) = present {
        out.push_str("<present>");
        escape(p, out);
        out.push_str("</present>");
    }
    if let Some(i) = important {
        out.push_str(&format!("<important>{i}</important>"));
    }
    out.push_str("</item>");
}

fn submenu_of_command_groups(n: Node) -> bool {
    n.has_tag_name((NS_LF, "group"))
        && n.attribute("kind") == Some("Popup")
        && !n.ancestors().any(|a| a.has_tag_name((NS_LF, "navigator")))
        && n.children()
            .filter(|c| c.is_element())
            .all(|c| !c.has_tag_name((NS_LF, "button")) && !c.has_tag_name((NS_LF, "group")))
}

fn item_xml(n: Node, depth: usize, default: &str, scope: &[(String, String)], out: &mut String) {
    let mut scope = scope.to_vec();
    let mut decls = String::new();
    let parent_ns: Vec<(Option<&str>, &str)> = n
        .parent()
        .map(|p| p.namespaces().map(|d| (d.name(), d.uri())).collect())
        .unwrap_or_default();
    let declare =
        |scope: &mut Vec<(String, String)>, decls: &mut String, prefix: String, uri: &str| {
            decls.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
            scope.push((prefix, uri.to_string()));
        };
    for d in n.namespaces() {
        let Some(p) = d.name() else { continue };
        if parent_ns.contains(&(Some(p), d.uri())) || scope.iter().any(|(_, u)| u == d.uri()) {
            continue;
        }
        let renamed = numbered(p).map_or_else(|| p.to_string(), |m| format!("d{depth}p{m}"));
        declare(&mut scope, &mut decls, renamed, d.uri());
    }
    let typed: Vec<&str> = n
        .attribute((NS_XSI, "type"))
        .into_iter()
        .chain(n.attribute("ref"))
        .chain(qname_text(n))
        .collect();
    for t in typed {
        if let Some(uri) = t
            .split_once(':')
            .and_then(|(p, _)| n.lookup_namespace_uri(Some(p)))
            && !scope.iter().any(|(_, u)| u == uri)
        {
            let mut k = 1;
            while scope.iter().any(|(p, _)| *p == format!("d{depth}p{k}")) {
                k += 1;
            }
            declare(&mut scope, &mut decls, format!("d{depth}p{k}"), uri);
        }
    }
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    let (qname, set_default) = if ns == default {
        (local.to_string(), None)
    } else if let Some((p, _)) = scope.iter().rev().find(|(_, u)| u == ns) {
        (format!("{p}:{local}"), None)
    } else {
        (local.to_string(), Some(ns))
    };
    out.push('<');
    out.push_str(&qname);
    if let Some(d) = set_default {
        out.push_str(&format!(" xmlns=\"{d}\""));
    }
    out.push_str(&decls);
    for a in n.attributes() {
        let name = match a.namespace() {
            None => a.name().to_string(),
            Some(uri) => match scope.iter().rev().find(|(_, u)| u == uri) {
                Some((p, _)) => format!("{p}:{}", a.name()),
                None => continue,
            },
        };
        let value = if (a.namespace() == Some(NS_XSI) && a.name() == "type")
            || (a.namespace().is_none() && a.name() == "ref")
        {
            rebound(n, a.value(), &scope)
        } else {
            a.value().to_string()
        };
        out.push_str(&format!(" {name}=\""));
        escape(&value, out);
        out.push('"');
    }
    let default = set_default.unwrap_or(default);
    if !n.has_children() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    let qtext = qname_text(n);
    for c in n.children() {
        if c.is_element() {
            if !submenu_of_command_groups(c) {
                item_xml(c, depth + 1, default, &scope, out);
            }
        } else if let Some(t) = c.text() {
            match qtext {
                Some(q) => escape(&rebound(n, q, &scope), out),
                None => escape(t, out),
            }
        }
    }
    out.push_str("</");
    out.push_str(&qname);
    out.push('>');
}

fn numbered(prefix: &str) -> Option<&str> {
    let rest = prefix.strip_prefix('d')?;
    let (n, m) = rest.split_once('p')?;
    (!n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
        && !m.is_empty()
        && m.bytes().all(|b| b.is_ascii_digit()))
    .then_some(m)
}

fn qname_text<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    (n.has_children() && n.children().all(|c| c.is_text()))
        .then(|| n.text())
        .flatten()
        .filter(|t| {
            t.split_once(':').is_some_and(|(p, local)| {
                !p.is_empty()
                    && !local.is_empty()
                    && !t.contains(char::is_whitespace)
                    && n.lookup_namespace_uri(Some(p)).is_some()
            })
        })
}

fn command_uuid<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.children()
        .find(|c| c.has_tag_name((NS_LF, "command")))
        .and_then(|c| c.text())
        .and_then(|t| t.split_once(':'))
        .map(|(_, u)| u)
}

fn rebound(n: Node, q: &str, scope: &[(String, String)]) -> String {
    let Some((p, local)) = q.split_once(':') else {
        return q.to_string();
    };
    match n
        .lookup_namespace_uri(Some(p))
        .and_then(|uri| scope.iter().rev().find(|(_, u)| u == uri))
    {
        Some((bound, _)) => format!("{bound}:{local}"),
        None => q.to_string(),
    }
}
