use bsl_vm::{Execution, Value};
use roxmltree::Node;

use super::query::{Opened, QueryError};
use super::xml::leaf;

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn same_flag(a: &Value, b: &Value) -> bool {
    matches!((a, b), (Value::Bool(x), Value::Bool(y)) if x == y)
}

const CECP_TITLE: &str = "5";

pub(crate) fn query_layouter(
    ex: &mut Execution,
    o: &Opened,
    body: &str,
) -> Result<String, QueryError> {
    let text = body.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    if child(r, "needReexpand").is_some_and(|n| n.text() == Some("true")) {
        return Err(unobserved("queryLayouter with needReexpand"));
    }
    let mut flat = Vec::new();
    super::call::flat_items(&o.spec_items, &mut flat);
    if let Some(elchs) = child(r, "elchs") {
        for e in elchs.children().filter(|c| c.is_element()) {
            if e.attribute("id") == Some("0") {
                return Err(unobserved(
                    "queryLayouter with a change of the form itself on the client",
                ));
            }
        }
    }
    let before = super::call::item_state(o, &flat);
    if let Some(elchs) = child(r, "elchs") {
        super::call::apply_elchs(ex, o, &flat, elchs, false)?;
    }
    let after = super::call::item_state(o, &flat);
    for (id, p, v) in &after {
        if *p == "Заголовок" {
            continue;
        }
        let old = before.iter().find(|(i, q, _)| i == id && q == p);
        if old.is_none_or(|(_, _, w)| !same_flag(w, v)) {
            let name = flat
                .iter()
                .find(|(i, _, _)| i == id)
                .map_or("", |(_, n, _)| n.as_str());
            return Err(unobserved(format!(
                "queryLayouter: the layout of {p} of the item {name} the client changed"
            )));
        }
    }
    let mut forced: Vec<i32> = Vec::new();
    for c in r
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "cecp")
    {
        let name = c.attribute("name").unwrap_or_default();
        let Some((id, _, _)) = flat.iter().find(|(_, n, _)| n == name) else {
            return Err(unobserved(format!(
                "queryLayouter: cecp of the item {name} the form does not have"
            )));
        };
        for p in c.children().filter(|p| p.is_element()) {
            match p.text() {
                Some(CECP_TITLE) => forced.push(*id),
                t => {
                    return Err(unobserved(format!(
                        "queryLayouter: cecp property {} of the item {name}",
                        t.unwrap_or_default()
                    )));
                }
            }
        }
    }
    let before: Vec<_> = before
        .into_iter()
        .filter(|(i, p, _)| !(*p == "Заголовок" && forced.contains(i)))
        .collect();
    let pre = super::call::title_layout(ex, &o.form, &o.spec_items, &flat, &before, &after)?;
    Ok(answer(text, r, &pre))
}

fn answer(text: &str, r: Node, pre: &str) -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for name in ["id", "fid", "fop", "puKey", "fover", "usver"] {
        if let Some(n) = child(r, name) {
            out.push_str(&text[n.range()]);
        }
    }
    out.push_str("<props/>");
    if let Some(dd) = child(r, "dd") {
        out.push_str(&text[dd.range()].replace(
            "<v8:Type>{http://v8.1c.ru/8.1/data/enterprise/current-config}",
            "<v8:Type>cfg:",
        ));
    }
    if let Some(c) = child(r, "curElm").and_then(|c| c.text())
        && c != "0"
    {
        leaf(&mut out, "curElm", &[], c);
    }
    out.push_str("<ucDsc/>");
    if !pre.is_empty() {
        out.push_str("<hippo>");
        leaf(&mut out, "key", &[], &super::dcs::patch_key(pre, ""));
        out.push_str(&format!("<pre>{pre}</pre></hippo>"));
    }
    out.push_str("</request>");
    out
}
