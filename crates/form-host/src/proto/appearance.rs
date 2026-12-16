use super::descr::{Descr, FieldKind};
use super::xml::escape;

const NS_SET: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const NS_COR: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

const SETTINGS_ROOT: &str = "<settings xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\">";

pub(crate) type ListFieldPath<'a> = &'a dyn Fn(&str) -> Option<(Vec<String>, Vec<String>, String)>;

pub(crate) fn opening_part(
    form_text: &str,
    d: &Descr,
    offset: i64,
    lists: ListFieldPath,
) -> String {
    let Ok(doc) = roxmltree::Document::parse(form_text.trim_start_matches('\u{feff}')) else {
        return String::new();
    };
    match described_node(&doc) {
        Some(ca) => part_of(ca, d, offset, lists),
        None => String::new(),
    }
}

fn described_node<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> Option<roxmltree::Node<'a, 'i>> {
    doc.root_element()
        .descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == "ConditionalAppearance"
                && n.parent_element()
                    .is_some_and(|p| p == doc.root_element() || p.tag_name().name() == "Attributes")
        })
        .filter(|ca| ca.children().any(|n| n.is_element()))
}

pub(crate) fn described(form_text: &str) -> bool {
    roxmltree::Document::parse(form_text.trim_start_matches('\u{feff}'))
        .is_ok_and(|doc| described_node(&doc).is_some())
}

pub(crate) fn code_part(
    ex: &mut bsl_vm::Execution,
    appearance: &bsl_vm::Value,
    d: &Descr,
    offset: i64,
) -> Result<String, bsl_vm::CallError> {
    let Some(settings) = dcs_objects::settings_with_appearance(appearance) else {
        return Ok(String::new());
    };
    let w = ex.construct_by_name("ЗаписьXML", &mut [])?;
    ex.call_method(&w, "УстановитьСтроку", &mut [], false)?;
    let s = ex.global_property("СериализаторXDTO")?;
    ex.call_method(
        &s,
        "ЗаписатьXML",
        &mut [bsl_vm::Arg::Val(w.clone()), bsl_vm::Arg::Val(settings)],
        false,
    )?;
    let text = match ex.call_method(&w, "Закрыть", &mut [], true)? {
        bsl_vm::Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let Ok(doc) = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')) else {
        return Ok(String::new());
    };
    let Some(ca) = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name((NS_SET, "conditionalAppearance")))
    else {
        return Ok(String::new());
    };
    if !ca.children().any(|n| n.has_tag_name((NS_SET, "item"))) {
        return Ok(String::new());
    }
    Ok(part_of(ca, d, offset, &|_| None))
}

fn part_of(ca: roxmltree::Node, d: &Descr, offset: i64, lists: ListFieldPath) -> String {
    let mut out = String::new();
    let mut seen: Vec<String> = Vec::new();
    for left in ca
        .descendants()
        .filter(|n| n.has_tag_name((NS_SET, "left")))
        .filter(|n| n.attribute((NS_XSI, "type")) == Some("dcscor:Field"))
    {
        let Some(name) = left.text().map(str::trim) else {
            continue;
        };
        if seen.iter().any(|s| s == name) {
            continue;
        }
        seen.push(name.to_string());
        if let Some((path, tpath, internal)) = field_path(d, name).or_else(|| lists(name)) {
            out.push_str("<fmi name=\"");
            escape(name, &mut out);
            if internal != name {
                out.push_str("\" nameInt=\"");
                escape(&internal, &mut out);
            }
            out.push_str("\"><path>");
            for id in &path {
                out.push_str("<lf:id>");
                escape(id, &mut out);
                out.push_str("</lf:id>");
            }
            out.push_str("</path>");
            if tpath.is_empty() {
                out.push_str("<tpath/>");
            } else {
                out.push_str("<tpath>");
                for id in &tpath {
                    out.push_str("<lf:id>");
                    escape(id, &mut out);
                    out.push_str("</lf:id>");
                }
                out.push_str("</tpath>");
            }
            out.push_str("</fmi>");
        }
    }
    out.push_str(SETTINGS_ROOT);
    out.push_str(&format!("<conditionalAppearance xmlns=\"{NS_SET}\">"));
    for c in ca.children().filter(|n| n.is_element()) {
        write_node(&mut out, c);
    }
    out.push_str("</conditionalAppearance></settings>");
    out.push_str(&format!("<tzo>{}</tzo>", offset * 10_000));
    out
}

fn field_path(d: &Descr, name: &str) -> Option<(Vec<String>, Vec<String>, String)> {
    let mut structure = "root".to_string();
    let mut path = Vec::new();
    let mut tpath = Vec::new();
    let mut internal: Vec<String> = Vec::new();
    for part in name.split('.') {
        let st = d.structure(&structure)?;
        let f = st
            .fields
            .iter()
            .find(|f| f.name.as_deref() == Some(part) || f.name_ru.as_deref() == Some(part))?;
        path.push(f.id.clone());
        internal.push(f.name.clone().unwrap_or_else(|| part.to_string()));
        match &f.ty {
            FieldKind::Object(p) if d.collection(p).is_some() => {
                tpath = path.clone();
                structure = d.collection(p)?.item.clone();
            }
            FieldKind::Object(p) => structure = p.clone(),
            FieldKind::Value(_) => structure = String::new(),
        }
    }
    Some((path, tpath, internal.join(".")))
}

fn write_node(out: &mut String, n: roxmltree::Node) {
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    let tag = if ns == NS_COR {
        format!("dcscor:{local}")
    } else {
        local.to_string()
    };
    out.push('<');
    out.push_str(&tag);
    for a in n.attributes() {
        let (name, value) = match a.namespace() {
            Some(NS_XSI) => (
                format!("xsi:{}", a.name()),
                a.value()
                    .strip_prefix("dcsset:")
                    .unwrap_or(a.value())
                    .to_string(),
            ),
            _ => (a.name().to_string(), a.value().to_string()),
        };
        out.push(' ');
        out.push_str(&name);
        out.push_str("=\"");
        escape(&value, out);
        out.push('"');
    }
    let children: Vec<_> = n.children().filter(|c| c.is_element()).collect();
    let text = n.text().map(str::trim).unwrap_or("");
    if children.is_empty() && text.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    if children.is_empty() {
        escape(text, out);
    } else {
        for c in children {
            write_node(out, c);
        }
    }
    out.push_str("</");
    out.push_str(&tag);
    out.push('>');
}
