use appobj::Application;
use bsl_vm::{Arg, Execution, Place, Value};
use md_model::{Configuration, MdKind};
use roxmltree::Node;

use super::descr::{BOOLEAN, DATE, Descr, FieldKind, FieldType, NUMBER, STRING};
use super::query::{
    Opened, QueryError, SetAnswer, SetFilter, SetLines, SheetPlace, cell_of, coll_of, field_of,
    value_text, write_field_value, write_sheet_at, write_value,
};
use super::xml::{escape, leaf, open};
use crate::data::FormColl;
use crate::items::ItemsObject;
use form_model::{Item, ItemKind};
use platform_catalog::messages::Lang;

const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_MODULES: &str = "http://v8.1c.ru/8.2/managed-application/modules";

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn code(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(&e))
}

const INNER_EXCEPTION: &str = "f08d92f8-9eb2-4e19-9dd9-977d907cec2d";
const INFOBASE_EXCEPTION: &str = "a01f465c-ed70-442e-ada5-847668d7a41c";
const OBJECT_LOCKS_EXCEPTION: &str = "e0506925-b3e4-4dfb-b2fd-309eb7908ae3";
const OBJECT_LOCKS_CATEGORY: &str = "00000000000000100000000000";
const OBJECT_LOCKS_HELPER: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";

enum SharedAccess {
    Sharing,
    Locked,
}

fn shared_access_part(descr: &str) -> Option<SharedAccess> {
    use appobj::errors::{keys, render};
    [bsl_vm::Lang::Ru, bsl_vm::Lang::En]
        .into_iter()
        .find_map(|lang| {
            if descr.starts_with(&format!("{}\n", render(keys::DB_SHARING_ERROR, &[], lang))) {
                Some(SharedAccess::Sharing)
            } else if descr.starts_with(&format!("{}:\n", render(keys::DB_LOCKED, &[], lang))) {
                Some(SharedAccess::Locked)
            } else {
                None
            }
        })
}

pub(crate) fn raised(o: &Opened, e: &bsl_vm::Exception) -> QueryError {
    raised_in(&o.form_id, &o.source, e)
}

fn runtime_reason(i: &bsl_vm::ErrorInfo) -> u32 {
    match i.key.map(|k| k.strip_prefix("bsl:").unwrap_or(k)) {
        Some("IDS_RTE_CONVERT_2NUMERIC") => 3,
        Some("IDS_RTE_CONVERT_2DATE") => 5,
        Some("IDS_RTE_ZERODIV") => 8,
        Some("IDS_RTE_INDEX_OFFBOUND") => 11,
        Some("IDS_RTE_VALPROP_NOTFOUND") => 14,
        Some("IDS_RTE_VALMETHOD_NOTFOUND") => 15,
        Some("IDS_RTE_NOTOBJECT") => 25,
        Some("IDS_RTE_CONTEXTSETPROPVAL") => 27,
        Some("IDS_RTE_CONTEXTCALL") => 28,
        Some("IDS_RTE_TYPENOTDEFINED") => 29,
        _ => 36,
    }
}

pub(crate) fn raised_in(form_id: &str, source: &[u8], e: &bsl_vm::Exception) -> QueryError {
    if is_wrong_select_condition(e) {
        return QueryError::Raised(log_form_exception_xml("-34", "Неправильное условие отбора"));
    }
    if is_object_not_found(e) {
        return QueryError::Raised(log_form_exception_xml("-43", "Объект не найден"));
    }
    let bsl_vm::Exception::Catchable(i) = e else {
        return code(e.clone());
    };
    let module = i.module_name.to_string_lossy();
    if module.is_empty() || i.line == 0 {
        return code(e.clone());
    }
    let form_uuid = form_id.rsplit(':').next().unwrap_or("");
    let form_module = module.ends_with(".Форма") || module.ends_with(".Form");
    let id_of = |m: &str| {
        (form_module && m == module).then(|| super::session::form_module_id(form_uuid, source, "1"))
    };
    let text = i.description.to_string_lossy();
    let line = i.line.to_string();
    let mut out = String::from(super::xml::PROLOG);
    out.push_str("<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" xmlns:d1p1=\"http://v8.1c.ru/8.2/bsl\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"d1p1:RuntimeException\" clsid=\"8d366056-4d5a-4d88-a207-0ae535b7d28e\" reason=\"");
    out.push_str(&runtime_reason(i).to_string());
    out.push_str("\" module=\"");
    escape(&module, &mut out);
    out.push_str(&format!(
        "\" line=\"{line}\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">"
    ));
    escape(&format!("{{{module}({line})}}: {text}"), &mut out);
    out.push_str("</descr>");
    let mut depth = 0;
    let mut cause = i.cause.clone();
    while let Some(c) = cause {
        match shared_access_part(&c.description.to_string_lossy()) {
            Some(SharedAccess::Sharing) => {
                out.push_str(&format!(
                    "<inner xmlns=\"http://v8.1c.ru/8.1/data/core\" xsi:type=\"Exception\" clsid=\"{INNER_EXCEPTION}\"><descr/>\
<inner xsi:type=\"Exception\" clsid=\"{INFOBASE_EXCEPTION}\"><descr>"
                ));
                depth += 2;
            }
            Some(SharedAccess::Locked) => {
                out.push_str(&format!(
                    "<inner xmlns:olexc=\"http://v8.1c.ru/8.2/managed-application/objectlocksexception\" \
xsi:type=\"olexc:ObjectLocksException\" clsid=\"{OBJECT_LOCKS_EXCEPTION}\" reason=\"1\" isFormatted=\"false\" \
allowTerminationAtSessionStart=\"false\"><descr>"
                ));
                escape(&c.description.to_string_lossy(), &mut out);
                out.push_str(&format!(
                    "</descr><category>{OBJECT_LOCKS_CATEGORY}</category><uiHelperUUID>{OBJECT_LOCKS_HELPER}</uiHelperUUID>\
<olexc:frmtDescr>"
                ));
                escape(&c.description.to_string_lossy(), &mut out);
                out.push_str("</olexc:frmtDescr>");
                depth += 1;
                cause = c.cause.clone();
                continue;
            }
            _ => {
                out.push_str(&format!(
                    "<inner xmlns=\"http://v8.1c.ru/8.1/data/core\" xsi:type=\"Exception\" clsid=\"{INNER_EXCEPTION}\"><descr>"
                ));
                depth += 1;
            }
        }
        escape(&c.description.to_string_lossy(), &mut out);
        out.push_str("</descr>");
        cause = c.cause.clone();
    }
    for _ in 0..depth {
        out.push_str("</inner>");
    }
    if let Some(id) = id_of(&module) {
        leaf(&mut out, "d1p1:moduleId", &[], &id);
    }
    leaf(
        &mut out,
        "d1p1:source",
        &[],
        &i.source_line.to_string_lossy(),
    );
    leaf(&mut out, "d1p1:message", &[], &text);
    let frames: Vec<(String, u32, String)> = if i.stack.is_empty() {
        vec![(module.clone(), i.line, i.source_line.to_string_lossy())]
    } else {
        i.stack
            .iter()
            .rev()
            .map(|f| {
                (
                    f.module_name.to_string_lossy(),
                    f.line,
                    f.source_line.to_string_lossy(),
                )
            })
            .collect()
    };
    for (m, l, src) in frames {
        let l = l.to_string();
        open(
            &mut out,
            "d1p1:stackTraceElement",
            &[("module", &m), ("line", &l)],
            false,
        );
        if let Some(id) = id_of(&m) {
            leaf(&mut out, "d1p1:moduleId", &[], &id);
        }
        leaf(&mut out, "d1p1:source", &[], &src);
        out.push_str("</d1p1:stackTraceElement>");
    }
    out.push_str("<d1p1:code/><d1p1:additionalInfo/></exception>");
    QueryError::Raised(out)
}

pub(super) fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

fn text_of(n: Node) -> String {
    n.text().unwrap_or("").to_string()
}

fn is_nil(n: Node) -> bool {
    n.attribute((NS_XSI, "nil")) == Some("true")
}

fn joined(
    paras: Vec<bsl_stdlib::formatted_html::Paragraph>,
) -> Vec<bsl_stdlib::formatted_html::Paragraph> {
    paras
        .into_iter()
        .map(|p| {
            let mut out: bsl_stdlib::formatted_html::Paragraph = Vec::with_capacity(p.len());
            for r in p {
                match out.last_mut() {
                    Some(l) if l.bold == r.bold && !l.is_break() && !r.is_break() => {
                        l.text.push_str(&r.text);
                    }
                    _ => out.push(r),
                }
            }
            out
        })
        .collect()
}

fn given_text(v: Node) -> Option<String> {
    let mut parts = v.children().filter(|c| c.is_element());
    match (parts.next(), parts.next()) {
        (None, _) if text_of(v).trim().is_empty() => Some(String::new()),
        (Some(c), None)
            if c.has_tag_name((super::query::TEXT_DOCUMENT_NS, "content"))
                && !c.children().any(|x| x.is_element())
                && c.attributes().len() == 0 =>
        {
            Some(text_of(c).to_string())
        }
        _ => None,
    }
}

const TYPED_PART: usize = 4000;
const TYPED_PARTS: usize = 10;

fn typed_text(name: &str, v: Node) -> Vec<String> {
    const FD: &str = "http://v8.1c.ru/8.2/data/formatted-document-internal";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let mut text = String::new();
    let mut others = 0;
    let mut first = true;
    for n in v.descendants() {
        match n.attribute((XSI, "type")) {
            Some("FDOMParagraph") => {
                if !std::mem::take(&mut first) {
                    text.push('\n');
                }
            }
            Some("FDOMBreak") => text.push('\n'),
            Some("FDOMText" | "FDOMFormattedBlock" | "FDOMFontClass") | None => {
                if n.has_tag_name((FD, "textContent")) {
                    text.push_str(n.text().unwrap_or_default());
                }
            }
            Some(t) if t.starts_with("FDOM") => others += 1,
            Some(_) => {}
        }
    }
    told_parts(name, &text, others)
}

fn told_parts(name: &str, text: &str, others: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let parts: Vec<&[char]> = if chars.is_empty() {
        vec![&[]]
    } else {
        chars.chunks(TYPED_PART).collect()
    };
    let mut told: Vec<String> = Vec::new();
    for (k, part) in parts.iter().take(TYPED_PARTS).enumerate() {
        let mut m = format!("Поле {name}: набранный текст не сохранён, скопируйте его отсюда");
        if parts.len() > 1 {
            m.push_str(&format!(" (часть {} из {})", k + 1, parts.len()));
        }
        if others > 0 {
            m.push_str(&format!(
                " (картинки и другие вставки не показаны: {others})"
            ));
        }
        m.push_str(":\n");
        m.extend(part.iter());
        told.push(m);
    }
    if parts.len() > TYPED_PARTS {
        told.push(format!(
            "Поле {name}: показаны первые {} знаков из {}, остальное не показано",
            TYPED_PART * TYPED_PARTS,
            chars.len()
        ));
    }
    told
}

fn same_text(ex: &mut Execution, cur: &Value, v: Node) -> bool {
    let plain = |t: String| t.replace("\r\n", "\n").replace('\r', "\n");
    super::query::text_document(ex, cur).map(plain) == given_text(v).map(plain)
}

fn same_document(cur: &Value, v: Node) -> bool {
    let kept = crate::opaque::document_paragraphs(cur).unwrap_or_default();
    given_document(v).map(joined) == Some(joined(kept))
}

fn tell_typed(ex: &mut Execution, o: &Opened, p: Node) -> Option<String> {
    let (Some(s), Some(root)) = (child(p, "structure"), o.descr.structure("root")) else {
        return None;
    };
    let mut never = None;
    let vals = value_children(s);
    for (pos, v) in positions(s, vals.len()).into_iter().zip(&vals) {
        let Some(name) = root.fields.get(pos).and_then(|f| f.name.as_deref()) else {
            continue;
        };
        let Some(cur) = o.form.form.attribute(name) else {
            continue;
        };
        let typed = if crate::opaque::document_id(&cur).is_some() {
            let changed = !same_document(&cur, *v);
            if changed {
                never.get_or_insert_with(|| name.to_string());
            }
            changed.then(|| typed_text(name, *v))
        } else {
            let changed =
                super::query::text_document(ex, &cur).is_some() && !same_text(ex, &cur, *v);
            if changed {
                never.get_or_insert_with(|| name.to_string());
            }
            changed.then(|| told_parts(name, &given_text(*v).unwrap_or_default(), 0))
        };
        for m in typed.unwrap_or_default() {
            let _ = ex.call_global("Сообщить", &mut [Arg::Val(Value::from(m.as_str()))]);
        }
    }
    never
}

pub(crate) fn tell_typed_of(ex: &mut Execution, o: &Opened, body: &[u8]) {
    if let Ok(text) = parse(body)
        && let Ok(doc) = xml_tree::parse(&text)
        && let Some(p) = changes_of(asked_node(doc.root_element()))
        && let Some(field) = tell_typed(ex, o, p)
    {
        o.form.form.changes_refused(&field);
    }
}

fn given_document(v: Node) -> Option<Vec<bsl_stdlib::formatted_html::Paragraph>> {
    use bsl_stdlib::formatted_html::Run;
    const FD: &str = "http://v8.1c.ru/8.2/data/formatted-document-internal";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    fn nodes<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
        n.children().filter(|c| c.is_element()).collect()
    }
    fn text(n: Node) -> Option<String> {
        match nodes(n).as_slice() {
            [c] if c.has_tag_name((FD, "textContent")) => {
                Some(c.text().unwrap_or_default().to_string())
            }
            _ => None,
        }
    }
    let body = v
        .children()
        .find(|c| c.has_tag_name((FD, "document")))?
        .children()
        .find(|c| c.has_tag_name((FD, "body")))?;
    if body
        .descendants()
        .flat_map(|n| n.attributes())
        .any(|a| (a.namespace(), a.name()) != (Some(XSI), "type"))
    {
        return None;
    }
    let mut paras = Vec::new();
    for p in nodes(body) {
        if p.attribute((XSI, "type")) != Some("FDOMParagraph") {
            return None;
        }
        let mut runs = Vec::new();
        for c in nodes(p) {
            let (text, bold) = match c.attribute((XSI, "type"))? {
                "FDOMBreak" if nodes(c).is_empty() => ("\n".to_string(), false),
                "FDOMText" => (text(c)?, false),
                "FDOMFormattedBlock" => {
                    let inner = nodes(c);
                    let [styl, t] = inner.as_slice() else {
                        return None;
                    };
                    let style = nodes(*styl);
                    let [w] = style.as_slice() else {
                        return None;
                    };
                    if !styl.has_tag_name((FD, "styl"))
                        || !w.has_tag_name((FD, "fontWeight"))
                        || w.text() != Some("Bold")
                        || t.attribute((XSI, "type")) != Some("FDOMText")
                    {
                        return None;
                    }
                    (text(*t)?, true)
                }
                _ => return None,
            };
            if text.is_empty() || text != "\n" && text.contains(['\n', '\r']) {
                return None;
            }
            runs.push(Run { text, bold });
        }
        paras.push(runs);
    }
    Some(paras)
}

pub(crate) fn ref_type_name(cfg: &Configuration, clsid: &str) -> Option<String> {
    let o = cfg.objects.iter().find(|o| {
        o.generated_types
            .iter()
            .any(|g| g.category == "Ref" && g.type_id.to_string() == clsid)
    })?;
    let word = match o.kind {
        MdKind::Catalog => "СправочникСсылка",
        MdKind::Document => "ДокументСсылка",
        MdKind::Enum => "ПеречислениеСсылка",
        MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристикСсылка",
        MdKind::ChartOfAccounts => "ПланСчетовСсылка",
        MdKind::ChartOfCalculationTypes => "ПланВидовРасчетаСсылка",
        MdKind::ExchangePlan => "ПланОбменаСсылка",
        MdKind::BusinessProcess => "БизнесПроцессСсылка",
        MdKind::Task => "ЗадачаСсылка",
        _ => return None,
    };
    Some(format!("{word}.{}", o.name))
}

pub(crate) fn xml_value(
    ex: &mut Execution,
    type_name: &str,
    text: &str,
) -> Result<Value, QueryError> {
    let t = ex
        .call_global("Тип", &mut [Arg::Val(Value::from(type_name))])
        .map_err(code)?;
    ex.call_global(
        "XMLЗначение",
        &mut [Arg::Val(t), Arg::Val(Value::from(text))],
    )
    .map_err(code)
}

const TYPE_PREFIXES: [(&str, &str); 9] = [
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", NS_XSI),
    ("cfg", NS_CONFIG),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    ("mxl", "http://v8.1c.ru/8.2/data/spreadsheet"),
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    (
        "lfexc",
        "http://v8.1c.ru/8.2/managed-application/logformexception",
    ),
];

pub(super) fn used_prefixes(body: &str, declared: &[&str]) -> String {
    let mut out = String::new();
    for (p, uri) in TYPE_PREFIXES {
        let used = |before: &str| body.contains(&format!("{before}{p}:"));
        if !declared.contains(&p) && (used("=\"") || used(">") || used("<")) {
            out.push_str(&format!(" xmlns:{p}=\"{uri}\""));
        }
    }
    out
}

fn xsi_type<'a>(n: Node<'a, '_>) -> Option<std::borrow::Cow<'a, str>> {
    let raw = n.attribute((NS_XSI, "type"))?;
    let (prefix, local) = match raw.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, raw),
    };
    let uri = n.lookup_namespace_uri(prefix);
    Some(match TYPE_PREFIXES.iter().find(|(_, u)| uri == Some(*u)) {
        Some((p, _)) if prefix != Some(*p) => format!("{p}:{local}").into(),
        _ => raw.into(),
    })
}

fn prefixed_names(xml: &mut String, decls: &mut String) {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml.as_str();
    while let Some(at) = rest.find("{http://") {
        let (before, from) = rest.split_at(at);
        let name = from[1..].split_once('}').filter(|(uri, _)| {
            !uri.contains(['<', '"', ' '])
                && (before.ends_with(" ref=\"")
                    || before.ends_with('>')
                        && before.rfind('<').is_some_and(|t| {
                            let tag = &before[t..];
                            let element = tag[1..].split([' ', '>']).next().unwrap_or("");
                            let element = element.rsplit(':').next().unwrap_or("");
                            matches!(element, "Type" | "TypeSet")
                                || tag.contains(":Type\"")
                                || tag.contains(":QName\"")
                        }))
        });
        out.push_str(before);
        match name {
            Some((uri, tail)) => {
                let p = format!("ycn{}", decls.len());
                decls.push_str(&format!(" xmlns:{p}=\"{uri}\""));
                out.push_str(&p);
                out.push(':');
                rest = tail;
            }
            None => {
                out.push('{');
                rest = &from[1..];
            }
        }
    }
    out.push_str(rest);
    *xml = out;
}

fn read_xdto_node(
    ex: &mut Execution,
    n: Node,
    xsi_type: &str,
    what: &str,
) -> Result<Value, QueryError> {
    let failed =
        |e: bsl_vm::Exception| unobserved(format!("{what}: {}", crate::proto::exc_text(&e)));
    let raw = n.document().input_text();
    let slice = raw.get(n.range()).unwrap_or("");
    let inner = if slice.ends_with("/>") {
        ""
    } else if let (Some(a), Some(b)) = (slice.find('>'), slice.rfind('<')) {
        slice.get(a + 1..b).unwrap_or("")
    } else {
        ""
    };
    let mut decls = String::new();
    for ns in n.namespaces() {
        if let Some(p) = ns.name().filter(|p| *p != "xml") {
            decls.push_str(&format!(" xmlns:{p}=\""));
            escape(ns.uri(), &mut decls);
            decls.push('"');
        }
    }
    for (p, uri) in TYPE_PREFIXES {
        if n.lookup_namespace_uri(Some(p)).is_none() {
            decls.push_str(&format!(" xmlns:{p}=\"{uri}\""));
        }
    }
    let (type_decl, xsi_type) = match xsi_type
        .split_once(':')
        .and_then(|(p, local)| Some((TYPE_PREFIXES.iter().find(|(q, _)| *q == p)?.1, local)))
    {
        Some((uri, local)) => (format!(" xmlns:yct=\"{uri}\""), format!("yct:{local}")),
        None => (String::new(), xsi_type.to_string()),
    };
    let mut attrs = String::new();
    for a in n.attributes().filter(|a| a.namespace().is_none()) {
        attrs.push_str(&format!(" {}=\"", a.name()));
        escape(a.value(), &mut attrs);
        attrs.push('"');
    }
    let mut inner = inner.to_string();
    prefixed_names(&mut attrs, &mut decls);
    prefixed_names(&mut inner, &mut decls);
    let text = format!(
        "<w{decls}><yc:Value xmlns:yc=\"http://v8.1c.ru/8.1/data/core\"{type_decl} \
         xsi:type=\"{xsi_type}\"{attrs}>{inner}</yc:Value></w>"
    );
    let r = ex.construct_by_name("ЧтениеXML", &mut []).map_err(failed)?;
    ex.call_method(
        &r,
        "УстановитьСтроку",
        &mut [Arg::Val(Value::from(text.as_str()))],
        false,
    )
    .map_err(failed)?;
    for _ in 0..2 {
        ex.call_method(&r, "Прочитать", &mut [], true)
            .map_err(failed)?;
    }
    let ser = ex.global_property("СериализаторXDTO").map_err(failed)?;
    ex.call_method(&ser, "ПрочитатьXML", &mut [Arg::Val(r)], true)
        .map_err(failed)
}

pub(super) fn decode(
    ex: &mut Execution,
    cfg: &Configuration,
    ty: &FieldType,
    n: Node,
) -> Result<Value, QueryError> {
    if is_nil(n) {
        let [id] = ty.ids.as_slice() else {
            return Ok(Value::Undefined);
        };
        return Ok(match id.as_str() {
            STRING => Value::from(""),
            NUMBER => Value::from(0),
            BOOLEAN => Value::Bool(false),
            DATE => Value::Date(bsl_prim::BslDate::EMPTY),
            super::descr::UUID => xml_value(
                ex,
                "УникальныйИдентификатор",
                "00000000-0000-0000-0000-000000000000",
            )?,
            clsid => match ref_type_name(cfg, clsid) {
                Some(name) if name.starts_with("ПеречислениеСсылка.") => {
                    xml_value(ex, &name, "")?
                }
                Some(name) => xml_value(ex, &name, "00000000-0000-0000-0000-000000000000")?,
                None => Value::Undefined,
            },
        });
    }
    if super::descr::is_planner(ty) {
        let leaves = std::rc::Rc::new(yellowcode_core::remote::planner::VmLeaves);
        return Ok(yellowcode_core::remote::planner::from_xml(leaves, n));
    }
    if ty.ids.len() != 1 {
        let Some(x) = xsi_type(n) else {
            return Err(unobserved(
                "a value without its type in a field of several types in the changes of a call",
            ));
        };
        let v = typed_value(ex, n, &x)?;
        return Ok(if ty.ids.is_empty() {
            v
        } else {
            to_domain(ex, cfg, ty, v)?
        });
    }
    if let Some(x) = xsi_type(n)
        && !same_type(cfg, &ty.ids[0], &x)
    {
        return Err(unobserved(format!(
            "a value of the type {x} in a field of another type in the changes of a call"
        )));
    }
    let t = text_of(n);
    Ok(match ty.ids[0].as_str() {
        STRING => Value::from(t.as_str()),
        BOOLEAN => Value::Bool(t == "true"),
        super::descr::RECORD_TYPE => {
            let member = match t.as_str() {
                "Receipt" => "Приход",
                "Expense" => "Расход",
                other => {
                    return Err(unobserved(format!(
                        "the kind of a record {other} in the changes of a call"
                    )));
                }
            };
            bsl_stdlib::api::system_enum_value("ВидДвиженияНакопления", member)
                .ok_or_else(|| unobserved("ВидДвиженияНакопления"))?
        }
        NUMBER => xml_value(ex, "Число", if t.is_empty() { "0" } else { &t })?,
        DATE => xml_value(
            ex,
            "Дата",
            if t.is_empty() {
                "0001-01-01T00:00:00"
            } else {
                &t
            },
        )?,
        super::descr::VALUE_LIST => read_xdto_node(
            ex,
            n,
            "v8:ValueListType",
            "a value of the type v8:ValueListType in the changes of a call",
        )?,
        super::descr::TYPE_DESCRIPTION => read_xdto_node(
            ex,
            n,
            "v8:TypeDescription",
            "a value of the type v8:TypeDescription in the changes of a call",
        )?,
        super::descr::FORMATTED_STRING => read_xdto_node(
            ex,
            n,
            "v8ui:FormattedString",
            "a value of the type v8ui:FormattedString in the changes of a call",
        )?,
        super::descr::STANDARD_PERIOD => read_xdto_node(
            ex,
            n,
            "v8:StandardPeriod",
            "a value of the type v8:StandardPeriod in the changes of a call",
        )?,
        super::descr::UUID => xml_value(ex, "УникальныйИдентификатор", &t)?,
        clsid if super::descr::interface_xml_type(clsid).is_some() => {
            let x = super::descr::interface_xml_type(clsid).unwrap_or_default();
            platform_value(ex, n, x, "a value", " in the changes")?
        }
        clsid => {
            let name = ref_type_name(cfg, clsid).ok_or_else(|| {
                unobserved(format!(
                    "a value of the type {clsid} in the changes of a call"
                ))
            })?;
            xml_value(ex, &name, &t)?
        }
    })
}

pub(super) fn request_value(ex: &mut Execution, n: Node) -> Result<Value, QueryError> {
    if n.attribute((NS_XSI, "nil")) == Some("true") {
        return Ok(Value::Undefined);
    }
    let x = xsi_type(n).ok_or_else(|| QueryError::Request("a value without its type".into()))?;
    typed_value(ex, n, &x)
}

fn typed_value(ex: &mut Execution, n: Node, x: &str) -> Result<Value, QueryError> {
    Ok(match x {
        "v8:Structure" => structure_param(ex, n, 1)?,
        "v8:Array" => array_param(ex, n, 1)?,
        "v8:FixedArray" | "v8:FixedStructure" | "v8:Map" | "v8:FixedMap" | "v8:Type" => {
            platform_collection(ex, n, x, 1)?
        }
        "v8:Null" => Value::Null,
        "xs:string" | "xs:boolean" | "xs:decimal" | "xs:dateTime" | "v8:UUID"
        | "v8:ValueListType" => param_value(ex, n)?,
        _ if x.starts_with("cfg:") || x.starts_with("dcscor:") => param_value(ex, n)?,
        _ => platform_value(ex, n, x, "a value", " in the changes")?,
    })
}

fn to_domain(
    ex: &mut Execution,
    cfg: &Configuration,
    ty: &FieldType,
    v: Value,
) -> Result<Value, QueryError> {
    let has = |id: &str| ty.ids.iter().any(|i| i == id);
    let fits = match &v {
        Value::Undefined => return Ok(v),
        Value::String(_) => has(STRING),
        Value::Number(_) => has(NUMBER),
        Value::Bool(_) => has(BOOLEAN),
        Value::Date(_) => has(DATE),
        Value::Null => has("af40a278-63bc-478e-91a8-19e0d16b10b5"),
        _ => match config_xml_type(ex, &v)? {
            Some(x) => {
                let name = config_type_name(&x);
                ty.ids
                    .iter()
                    .any(|i| name.is_some() && ref_type_name(cfg, i) == name)
            }
            None => true,
        },
    };
    if fits {
        return Ok(v);
    }
    if has(STRING) {
        let s = super::query::presentation(ex, &v);
        return Ok(Value::from(s.as_str()));
    }
    Ok(Value::Undefined)
}

fn config_type_name(x: &str) -> Option<String> {
    let local = x.strip_prefix("cfg:")?;
    let (kind, name) = local.split_once('.')?;
    let word = match kind {
        "CatalogRef" => "СправочникСсылка",
        "DocumentRef" => "ДокументСсылка",
        "EnumRef" => "ПеречислениеСсылка",
        "ChartOfCharacteristicTypesRef" => "ПланВидовХарактеристикСсылка",
        "ChartOfAccountsRef" => "ПланСчетовСсылка",
        "ChartOfCalculationTypesRef" => "ПланВидовРасчетаСсылка",
        "ExchangePlanRef" => "ПланОбменаСсылка",
        "BusinessProcessRef" => "БизнесПроцессСсылка",
        "TaskRef" => "ЗадачаСсылка",
        _ => return None,
    };
    Some(format!("{word}.{name}"))
}

fn same_type(cfg: &Configuration, id: &str, x: &str) -> bool {
    match id {
        STRING => x == "xs:string",
        NUMBER => x == "xs:decimal",
        BOOLEAN => x == "xs:boolean",
        DATE => x == "xs:dateTime",
        super::descr::UUID => x == "v8:UUID",
        super::descr::VALUE_LIST => x == "v8:ValueListType",
        super::descr::TYPE_DESCRIPTION => x == "v8:TypeDescription",
        super::descr::STANDARD_PERIOD => x == "v8:StandardPeriod",
        super::descr::FORMATTED_STRING => x == "v8ui:FormattedString",
        _ if super::descr::interface_xml_type(id).is_some() => {
            super::descr::interface_xml_type(id) == Some(x)
        }
        _ => config_type_name(x)
            .is_some_and(|n| ref_type_name(cfg, id).as_deref() == Some(n.as_str())),
    }
}

pub(super) fn positions(n: Node, count: usize) -> Vec<usize> {
    match n.attribute("fields") {
        Some(f) => f
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect(),
        None => (0..count).collect(),
    }
}

pub(super) fn value_children<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children()
        .filter(|c| {
            c.is_element()
                && c.tag_name().name() == "v"
                && c.tag_name().namespace() == Some(super::xml::NS_UO)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn apply_structure(
    ex: &mut Execution,
    cfg: &Configuration,
    d: &Descr,
    path: &str,
    s: &Value,
    n: Node,
    rights: &super::rights::FormRights,
    lines: &std::cell::RefCell<Vec<SetLines>>,
) -> Result<(), QueryError> {
    let st = d
        .structure(path)
        .ok_or_else(|| unobserved(format!("structure {path}")))?;
    let vals = value_children(n);
    for (k, p) in positions(n, vals.len()).into_iter().enumerate() {
        let (Some(f), Some(v)) = (st.fields.get(p), vals.get(k)) else {
            return Err(QueryError::Request(format!("pchs: no field {p} of {path}")));
        };
        let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
            continue;
        };
        if matches!(f.ty, FieldKind::Object(_))
            && d.mode(st, f) == Some(super::rights::FieldIMode::None)
        {
            continue;
        }
        match &f.ty {
            FieldKind::Object(sub) if d.collection(sub).is_some() && d.structure(sub).is_some() => {
                if child(*v, "structure")
                    .and_then(|f| f.attribute("fields"))
                    .is_some_and(|f| !f.trim().is_empty())
                {
                    return Err(unobserved(format!(
                        "the filter of the record set {sub} changed on the client"
                    )));
                }
                if let Some(records) = child(*v, "collection") {
                    let rs = field_of(ex, s, name)?;
                    apply_record_set(ex, cfg, d, sub, &rs, records, lines)?;
                }
            }
            FieldKind::Object(sub) if d.collection(sub).is_some() => {
                let c = field_of(ex, s, name)?;
                apply_collection(ex, cfg, d, sub, &c, *v).map_err(|e| of_field(name, e))?;
            }
            FieldKind::Object(sub) => {
                let c = field_of(ex, s, name)?;
                apply_structure(ex, cfg, d, sub, &c, *v, rights, lines)
                    .map_err(|e| of_field(name, e))?;
            }
            FieldKind::Value(ty) => {
                if matches!(
                    name,
                    "ВерсияДанных" | "Ссылка" | "ИсходныйКлючЗаписи" | "ИдентификаторТипаОтчета"
                ) {
                    continue;
                }
                if super::descr::settings_composer_type_id().is_some_and(|c| ty.ids == [c]) {
                    let composer = ex.get_member(s, name).map_err(code)?;
                    apply_composer(ex, &composer, *v)?;
                    continue;
                }
                if rights
                    .field_imode_of(path, f.name.as_deref(), f.name_ru.as_deref())
                    .is_some()
                {
                    continue;
                }
                if ty.ids == [super::descr::VALUE_STORAGE] {
                    let now = ex.get_member(s, name).map_err(code)?;
                    if storage_stays(ex, ty, *v, &now).map_err(|e| of_field(name, e))? {
                        continue;
                    }
                }
                let val = decode(ex, cfg, ty, *v).map_err(|e| of_field(name, e))?;
                ex.set_member(s, name, val)
                    .map_err(|e| of_field(name, code(e)))?;
            }
        }
    }
    Ok(())
}

fn element_xml(k: Node, tag: &str) -> String {
    let text = k.document().input_text();
    let xml = text.get(k.range()).unwrap_or("");
    let head = &xml[..xml.find('>').unwrap_or(xml.len())];
    let mut decls = String::new();
    for ns in k.namespaces() {
        let decl = match ns.name() {
            Some(p) => format!(" xmlns:{p}="),
            None => " xmlns=".to_string(),
        };
        if !head.contains(&decl) {
            decls.push_str(&format!("{decl}\"{}\"", ns.uri()));
        }
    }
    let head_end = xml.find(['>', ' ', '/']).unwrap_or(0);
    let rest = xml.get(head_end..).unwrap_or("");
    let close = format!("</{}>", xml.get(1..head_end).unwrap_or(""));
    match rest.strip_suffix(close.as_str()) {
        Some(body) => format!("<{tag}{decls}{body}</{tag}>"),
        None => format!("<{tag}{decls}{rest}"),
    }
}

fn apply_composer(ex: &mut Execution, composer: &Value, v: Node) -> Result<(), QueryError> {
    let Some(sc) = v
        .descendants()
        .find(|c| c.tag_name().name() == "SettingsComposer")
    else {
        return Ok(());
    };
    apply_composer_parts(ex, composer, sc)
}

fn apply_composer_parts(ex: &mut Execution, composer: &Value, sc: Node) -> Result<(), QueryError> {
    let mut settings_xml: Option<String> = None;
    let mut user_xml: Option<String> = None;
    let mut fixed_xml: Option<String> = None;
    let mut empty_user = false;
    let mut empty_fixed = false;
    for k in sc.children().filter(|k| k.is_element()) {
        match k.tag_name().name() {
            "source" => {}
            "settings" => settings_xml = Some(element_xml(k, "settings")),
            "userSettings" => user_xml = Some(element_xml(k, "userSettings")),
            "fixedSettings" => fixed_xml = Some(element_xml(k, "fixedSettings")),
            "emptyUserSettings" => empty_user |= text_of(k).trim() == "true",
            "emptyFixedSettings" => empty_fixed |= text_of(k).trim() == "true",
            other => {
                return Err(unobserved(format!(
                    "the {other} of a composer changed on the client"
                )));
            }
        }
    }
    if let Some(sxml) = settings_xml {
        let prev_us = if user_xml.is_none() && !empty_user {
            ex.get_member(composer, "ПользовательскиеНастройки").ok()
        } else {
            None
        };
        let settings = dcs_objects::settings_from_xml(ex, sxml.as_bytes())
            .map_err(|e| code(ex.call_error(e)))?;
        ex.call_method(
            composer,
            "ЗагрузитьНастройки",
            &mut [Arg::Val(settings)],
            false,
        )
        .map_err(code)?;
        if let Some(uxml) = user_xml {
            let us = dcs_objects::user_settings_from_xml(ex, uxml.as_bytes())
                .map_err(|e| code(ex.call_error(e)))?;
            ex.call_method(
                composer,
                "ЗагрузитьПользовательскиеНастройки",
                &mut [Arg::Val(us)],
                false,
            )
            .map_err(code)?;
        } else if empty_user {
            dcs_objects::clear_user_settings(composer);
        } else if let Some(prev) = prev_us
            && !matches!(prev, Value::Undefined)
        {
            ex.call_method(
                composer,
                "ЗагрузитьПользовательскиеНастройки",
                &mut [Arg::Val(prev)],
                false,
            )
            .map_err(code)?;
        }
    } else if let Some(uxml) = user_xml {
        if let Err(e) = dcs_objects::apply_user_settings_xml(ex, composer, &uxml) {
            return Err(code(ex.call_error(e)));
        }
    } else if empty_user {
        dcs_objects::clear_user_settings(composer);
    }
    if let Some(fxml) = fixed_xml {
        let fixed = dcs_objects::settings_from_xml(ex, fxml.as_bytes())
            .map_err(|e| code(ex.call_error(e)))?;
        ex.call_method(
            composer,
            "ЗагрузитьФиксированныеНастройки",
            &mut [Arg::Val(fixed)],
            false,
        )
        .map_err(code)?;
    } else if empty_fixed {
        dcs_objects::clear_fixed_settings(composer);
    }
    Ok(())
}

fn apply_record_set(
    ex: &mut Execution,
    cfg: &Configuration,
    d: &Descr,
    path: &str,
    rs: &Value,
    n: Node,
    lines: &std::cell::RefCell<Vec<SetLines>>,
) -> Result<(), QueryError> {
    let kept_ids = lines
        .borrow()
        .iter()
        .find(|l| l.path == path)
        .map(|l| l.ids.clone())
        .unwrap_or_default();
    let now = super::query::record_rows(ex, rs)?.len();
    let mut ids: Vec<i64> = if kept_ids.len() == now {
        kept_ids
    } else {
        (0..now as i64).collect()
    };
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let num = |op: Node, a: &str| -> Result<i64, QueryError> {
        op.attribute(a)
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| QueryError::Request(format!("pchs: an operation without {a}")))
    };
    let count = |ex: &mut Execution| -> Result<i64, QueryError> {
        match ex
            .call_method(rs, "Количество", &mut [], true)
            .map_err(code)?
        {
            Value::Number(n) => n
                .to_string()
                .parse::<i64>()
                .map_err(|_| unobserved("the count of a record set")),
            _ => Err(unobserved("the count of a record set")),
        }
    };
    let add_at = |ex: &mut Execution, index: i64| -> Result<(), QueryError> {
        if index != count(ex)? {
            return Err(unobserved(format!(
                "a record of {path} added on the client inside the set"
            )));
        }
        ex.call_method(rs, "Добавить", &mut [], true)
            .map_err(code)?;
        Ok(())
    };
    if let Some(ops) = child(n, "operations") {
        for op in ops.children().filter(|o| o.is_element()) {
            match op.tag_name().name() {
                "add" => {
                    add_at(ex, num(op, "index")?)?;
                    let id = op.attribute("id").and_then(|i| i.parse().ok());
                    ids.push(id.unwrap_or(ids.len() as i64));
                }
                "addRange" => {
                    let (from, to) = (num(op, "index1")?, num(op, "index2")?);
                    if from < 0 || to < from {
                        return Err(QueryError::Request(format!("pchs: addRange {from}..{to}")));
                    }
                    let start = op.attribute("startId").and_then(|i| i.parse::<i64>().ok());
                    for k in from..=to {
                        add_at(ex, k)?;
                        ids.push(start.map_or(ids.len() as i64, |s| s + (k - from)));
                    }
                }
                "remove" => {
                    let at = num(op, "index")?;
                    let index = usize::try_from(at)
                        .map_err(|_| QueryError::Request(format!("pchs: remove {at}")))?;
                    if index < ids.len() {
                        ids.remove(index);
                    }
                    match appobj::form_set_edit(rs, appobj::FormSetEdit::Remove(index)) {
                        Some(r) => r.map_err(unobserved)?,
                        None => {
                            ex.call_method(
                                rs,
                                "Удалить",
                                &mut [bsl_vm::Arg::Val(Value::from(at))],
                                false,
                            )
                            .map_err(code)?;
                        }
                    }
                }
                "move" => {
                    let at = num(op, "index")?;
                    let index = usize::try_from(at)
                        .map_err(|_| QueryError::Request(format!("pchs: move {at}")))?;
                    let delta = num(op, "delta")?;
                    appobj::form_set_edit(rs, appobj::FormSetEdit::Move(index, delta))
                        .ok_or_else(|| {
                            unobserved(format!("a record of {path} moved on the client"))
                        })?
                        .map_err(unobserved)?;
                    if let Some(to) = usize::try_from(at + delta)
                        .ok()
                        .filter(|t| *t < ids.len() && index < ids.len())
                    {
                        let id = ids.remove(index);
                        ids.insert(to, id);
                    }
                }
                "clear" => {
                    ex.call_method(rs, "Очистить", &mut [], false)
                        .map_err(code)?;
                    ids.clear();
                }
                other => {
                    return Err(unobserved(format!(
                        "the operation {other} on the record set {path} on the client"
                    )));
                }
            }
        }
    }
    if let Some(items) = child(n, "items") {
        for it in items.children().filter(|c| c.is_element()) {
            let index = num(it, "index")?;
            let record = ex.index_get(rs, &Value::from(index)).map_err(code)?;
            let Some(st) = child(it, "structure") else {
                continue;
            };
            let vals = value_children(st);
            for (k, p) in positions(st, vals.len()).into_iter().enumerate() {
                let (Some(f), Some(v)) = (item.fields.get(p), vals.get(k)) else {
                    return Err(QueryError::Request(format!(
                        "pchs: no field {p} of {}",
                        coll.item
                    )));
                };
                let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
                    continue;
                };
                if matches!(name, "НомерСтроки" | "Регистратор" | "ИсходныйНомерСтроки")
                {
                    continue;
                }
                if d.mode(item, f).is_some() {
                    continue;
                }
                let FieldKind::Value(ty) = &f.ty else {
                    return Err(unobserved(format!(
                        "the field {name} of a record of {path}"
                    )));
                };
                if ty.ids == [super::descr::VALUE_STORAGE] {
                    let now = ex.get_member(&record, name).map_err(code)?;
                    if storage_stays(ex, ty, *v, &now).map_err(|e| of_field(name, e))? {
                        continue;
                    }
                }
                let val = decode(ex, cfg, ty, *v)?;
                ex.set_member(&record, name, val).map_err(code)?;
            }
        }
    }
    let mut kept = lines.borrow_mut();
    let at = match kept.iter().position(|l| l.path == path) {
        Some(at) => at,
        None => {
            kept.push(SetLines {
                path: path.to_string(),
                ..Default::default()
            });
            kept.len() - 1
        }
    };
    let e = &mut kept[at];
    e.ids = ids;
    if let Some(f) = n.attribute("firstAddedLine") {
        e.first = Some(f.to_string());
    }
    if let Some(l) = n.attribute("lastId").and_then(|l| l.parse().ok()) {
        e.last = Some(l);
    }
    Ok(())
}

fn apply_collection(
    ex: &mut Execution,
    cfg: &Configuration,
    d: &Descr,
    path: &str,
    c: &Value,
    n: Node,
) -> Result<(), QueryError> {
    let tree = d.is_tree(path);
    if tree && child(n, "operations").is_some() {
        return Err(unobserved(
            "the nodes of a value tree changed on the client in a call",
        ));
    }
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let fc = coll_of(c, path)?;
    let num = |op: Node, a: &str| -> Result<i64, QueryError> {
        op.attribute(a)
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| QueryError::Request(format!("pchs: an operation without {a}")))
    };
    if let Some(ops) = child(n, "operations") {
        for op in ops.children().filter(|o| o.is_element()) {
            let ok = match op.tag_name().name() {
                "add" => {
                    fc.add_with_id(num(op, "index")? as usize, num(op, "id")?);
                    true
                }
                "addRange" => {
                    let (from, to, start) =
                        (num(op, "index1")?, num(op, "index2")?, num(op, "startId")?);
                    if from < 0 || to < from {
                        return Err(QueryError::Request(format!("pchs: addRange {from}..{to}")));
                    }
                    for k in 0..=(to - from) {
                        fc.add_with_id((from + k) as usize, start + k);
                    }
                    true
                }
                "remove" => fc.remove_at(num(op, "index")? as usize),
                "move" => fc.move_row(num(op, "index")? as usize, num(op, "delta")?),
                "swap" => fc.swap_rows(num(op, "index1")? as usize, num(op, "index2")? as usize),
                "clear" => {
                    fc.clear();
                    true
                }
                other => return Err(unobserved(format!("the operation {other} of a collection"))),
            };
            if !ok {
                return Err(QueryError::Request(format!(
                    "pchs: the operation {} out of the rows",
                    op.tag_name().name()
                )));
            }
        }
    }
    if let Some(full) = n.attribute("fullChanged") {
        let first = n
            .attribute("firstAddedLine")
            .and_then(|f| f.parse().ok())
            .unwrap_or(-1);
        fc.set_changes(full == "true", first);
    }
    if let Some(items) = child(n, "items") {
        for it in items
            .children()
            .filter(|o| o.is_element() && o.tag_name().name() == "item")
        {
            let id: i64 = num(it, "id")?;
            let row = if tree {
                fc.by_id(id)
            } else {
                fc.find_id(id).map(|(_, r)| r)
            }
            .ok_or_else(|| QueryError::Request(format!("pchs: no row {id}")))?;
            let Some(s) = child(it, "structure") else {
                continue;
            };
            let vals = value_children(s);
            for (k, p) in positions(s, vals.len()).into_iter().enumerate() {
                let (Some(f), Some(v)) = (item.fields.get(p), vals.get(k)) else {
                    continue;
                };
                let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
                    continue;
                };
                if matches!(name, "НомерСтроки" | "ИсходныйНомерСтроки")
                {
                    continue;
                }
                if d.mode(item, f).is_some() {
                    continue;
                }
                let FieldKind::Value(ty) = &f.ty else {
                    return Err(unobserved("a nested value in a row changed on the client"));
                };
                if ty.ids == [super::descr::VALUE_STORAGE]
                    && storage_stays(ex, ty, *v, &row.value(name).unwrap_or_default())
                        .map_err(|e| of_field(name, e))?
                {
                    continue;
                }
                let val = decode(ex, cfg, ty, *v).map_err(|e| of_field(name, e))?;
                row.put(name, val);
            }
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Before {
    pub(super) colls: Vec<(String, Vec<(i64, String)>)>,
    sets: Vec<(String, usize)>,
    refills: u64,
    set_rows: Vec<super::query::SetRows>,
    touched: Vec<(String, Option<i64>)>,
    pub(super) swaps: Vec<(String, Vec<(usize, usize)>)>,
    track: bool,
    pub(super) clears: Vec<(String, u64)>,
}

pub(super) fn row_text(
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
) -> Result<Vec<(i64, String)>, QueryError> {
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let _row = super::query::ChangesScope::deeper(4);
    let mut out = Vec::new();
    for (k, r) in c.rows().iter().enumerate() {
        let mut t = String::new();
        for f in &item.fields {
            let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
            let v = cell_of(r, name, k, path)?;
            match &f.ty {
                FieldKind::Value(ty) => write_field_value(&mut t, ex, ty, &v)?,
                FieldKind::Object(_) => write_value(&mut t, ex, &v)?,
            }
        }
        out.push((r.id(), t));
    }
    Ok(out)
}

fn set_filter(o: &Opened, name: &str) -> SetFilter {
    SetFilter::of(&o.form.form, o.main.as_deref(), name, o.writes.get())
}

struct Snapshot {
    fields: Vec<String>,
    rows: Before,
}

fn form_refilled(o: &Opened, times: u64) {
    if times > 0 {
        o.writes.set(o.writes.get().saturating_add(times));
        o.added_lines.lines.borrow_mut().clear();
    }
}

fn snapshot_before(ex: &mut Execution, o: &Opened) -> Result<Snapshot, QueryError> {
    o.form.form.take_refilled();
    snapshot(ex, o, true)
}

fn snapshot(ex: &mut Execution, o: &Opened, track: bool) -> Result<Snapshot, QueryError> {
    let _scope =
        super::query::ChangesScope::enter(yellowcode_core::remote::planner::REQUEST_PREFIXES);
    let d = &o.descr;
    let root = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let mut rows = Before {
        track,
        refills: o.writes.get(),
        set_rows: o.added_lines.rows.borrow().clone(),
        touched: o
            .added_lines
            .lines
            .borrow()
            .iter()
            .map(|l| (l.path.clone(), l.last))
            .collect(),
        ..Before::default()
    };
    let mut fields = Vec::new();
    let mut counters = (0, 0);
    for f in &root.fields {
        let name = f.name.clone().unwrap_or_default();
        let v = o
            .form
            .form
            .attribute(&name)
            .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
        let mut t = String::new();
        let set = (set_filter(o, &name), false);
        write_field(
            &mut t,
            ex,
            d,
            &f.ty,
            &v,
            None,
            &mut rows,
            &mut counters,
            set,
            SheetPlace::CallSnapshot(&o.fid),
            &o.rights,
        )
        .map_err(|e| of_attribute(&name, e))?;
        fields.push(t);
    }
    for a in o.form.form.attribute_changes().added.clone() {
        let v = o
            .form
            .form
            .attribute(&a.name)
            .ok_or_else(|| unobserved(format!("the attribute {}", a.name)))?;
        let mut t = String::new();
        match added_table(d, &a.name) {
            Some(path) => write_field(
                &mut t,
                ex,
                d,
                &FieldKind::Object(path),
                &v,
                None,
                &mut rows,
                &mut counters,
                (set_filter(o, &a.name), false),
                SheetPlace::CallSnapshot(&o.fid),
                &o.rights,
            )
            .map_err(|e| of_attribute(&a.name, e))?,
            None => write_added_value(&mut t, ex, &a, &v).map_err(|e| of_attribute(&a.name, e))?,
        }
        fields.push(t);
    }
    Ok(Snapshot { fields, rows })
}

fn added_table(d: &super::descr::Descr, name: &str) -> Option<String> {
    let path = format!("root.{name}");
    d.collection(&path).is_some().then_some(path)
}

fn write_added_value(
    out: &mut String,
    ex: &mut Execution,
    a: &crate::form::AddedAttribute,
    v: &Value,
) -> Result<(), QueryError> {
    let name = &a.name;
    let types = match &a.types {
        Value::Undefined => 0,
        t => {
            let types = ex.call_method(t, "Типы", &mut [], true).map_err(code)?;
            bsl_stdlib::array_items(&types).map_or(0, |t| t.len())
        }
    };
    if types != 1 && !crate::chart::is_chart(v) {
        let any = super::descr::FieldType::default();
        return write_field_value(out, ex, &any, v);
    }
    if v.type_id() == crate::names::type_id("СписокЗначений") {
        return super::query::write_xdto(out, ex, v);
    }
    if v.type_id() == crate::names::type_id("ТаблицаЗначений") {
        return Err(unobserved(format!(
            "the attribute {name} the code added, a value table, in the changes of a call"
        )));
    }
    write_value(out, ex, v)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportChanges {
    None,
    Composed,
    Standard,
    Variant,
    UserSettings,
}

#[allow(clippy::too_many_arguments)]
fn write_data(
    out: &mut String,
    ex: &mut Execution,
    o: &Opened,
    before: &Snapshot,
    after: &Snapshot,
    counters: &mut (u64, u64),
    write: bool,
    report: ReportChanges,
    reread: bool,
) -> Result<(), QueryError> {
    let _scope =
        super::query::ChangesScope::enter(yellowcode_core::remote::planner::REQUEST_PREFIXES);
    REREAD.with(|r| r.set(reread));
    let done = write_data_of(out, ex, o, before, after, counters, write, report);
    REREAD.with(|r| r.set(false));
    done
}

thread_local! {
    static REREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[allow(clippy::too_many_arguments)]
fn write_data_of(
    out: &mut String,
    ex: &mut Execution,
    o: &Opened,
    before: &Snapshot,
    after: &Snapshot,
    counters: &mut (u64, u64),
    write: bool,
    report: ReportChanges,
) -> Result<(), QueryError> {
    let d = &o.descr;
    let root = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let mut shown = Vec::new();
    let record = write && (record_form(o) || record_set_form(o));
    for (k, f) in root.fields.iter().enumerate() {
        if o.rights
            .field_imode_of("root", f.name.as_deref(), f.name_ru.as_deref())
            == Some(super::rights::FieldIMode::None)
        {
            continue;
        }
        let object = matches!(f.ty, FieldKind::Object(_));
        let main = matches!(
            report,
            ReportChanges::Composed | ReportChanges::Variant | ReportChanges::UserSettings
        ) && f.name.is_some()
            && f.name == o.main;
        if record || !object || main || before.fields.get(k) != after.fields.get(k) {
            shown.push(k);
        }
    }
    let added = o.form.form.attribute_changes().added.clone();
    for (i, a) in added.iter().enumerate() {
        let k = root.fields.len() + i;
        if record
            || added_table(d, &a.name).is_none()
            || before.fields.get(k) != after.fields.get(k)
        {
            shown.push(k);
        }
    }
    if shown.len() == root.fields.len() + added.len() {
        out.push_str("<uo:structure>");
    } else {
        let list: Vec<String> = shown.iter().map(|k| k.to_string()).collect();
        out.push_str(&format!("<uo:structure fields=\"{}\">", list.join(" ")));
    }
    let mut now = Before::default();
    for k in shown {
        let Some(f) = root.fields.get(k) else {
            let a = &added[k - root.fields.len()];
            let v = o
                .form
                .form
                .attribute(&a.name)
                .ok_or_else(|| unobserved(format!("the attribute {}", a.name)))?;
            if let Some(path) = added_table(d, &a.name) {
                write_field(
                    out,
                    ex,
                    d,
                    &FieldKind::Object(path),
                    &v,
                    Some(&before.rows),
                    &mut now,
                    counters,
                    (set_filter(o, &a.name), write),
                    SheetPlace::CallChanged(&o.fid),
                    &o.rights,
                )?;
                continue;
            }
            write_added_value(out, ex, a, &v)?;
            continue;
        };
        let name = f.name.clone().unwrap_or_default();
        if matches!(&f.ty, FieldKind::Value(t) if t.ids == [super::descr::DYNAMIC_LIST]) {
            out.push_str("<uo:v>");
            out.push_str(&super::list_call::value_of(o, &name));
            out.push_str("</uo:v>");
            continue;
        }
        let v = o
            .form
            .form
            .attribute(&name)
            .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
        let sheet_place = if report == ReportChanges::Composed {
            SheetPlace::Composed(&o.fid)
        } else if matches!(
            report,
            ReportChanges::Standard | ReportChanges::UserSettings
        ) {
            SheetPlace::Standard
        } else if report == ReportChanges::Variant {
            SheetPlace::Variant
        } else if before.fields.get(k) != after.fields.get(k) {
            SheetPlace::CallChanged(&o.fid)
        } else {
            SheetPlace::CallUnchanged
        };
        write_field(
            out,
            ex,
            d,
            &f.ty,
            &v,
            Some(&before.rows),
            &mut now,
            counters,
            (set_filter(o, &name), write),
            sheet_place,
            &o.rights,
        )?;
    }
    let mut kept = o.added_lines.rows.borrow_mut();
    for r in now.set_rows {
        kept.retain(|k| k.path != r.path);
        kept.push(r);
    }
    out.push_str("</uo:structure>");
    Ok(())
}

fn change_at<'a, 'i>(n: Node<'a, 'i>, k: usize) -> Option<Node<'a, 'i>> {
    let values: Vec<Node> = n
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "v")
        .collect();
    match n.attribute("fields") {
        Some(f) => f
            .split_whitespace()
            .position(|p| p.parse::<usize>().ok() == Some(k))
            .and_then(|i| values.get(i).copied()),
        None => values.get(k).copied(),
    }
}

fn refused_record_sets(
    ex: &mut Execution,
    o: &Opened,
    r: Node,
) -> Result<Option<String>, QueryError> {
    object_with_sets(ex, o, r, None)
}

fn object_with_sets(
    ex: &mut Execution,
    o: &Opened,
    r: Node,
    sorted: Option<(&str, &[(usize, usize)])>,
) -> Result<Option<String>, QueryError> {
    let d = &o.descr;
    let Some(main) = o.main.clone() else {
        return Ok(None);
    };
    let root = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let Some((at, main_field)) = root
        .fields
        .iter()
        .enumerate()
        .find(|(_, f)| f.name.as_deref() == Some(main.as_str()))
    else {
        return Ok(None);
    };
    let FieldKind::Object(main_path) = &main_field.ty else {
        return Ok(None);
    };
    let Some(st) = d.structure(main_path) else {
        return Ok(None);
    };
    let value = o
        .form
        .form
        .attribute(&main)
        .ok_or_else(|| unobserved(format!("the attribute {main}")))?;
    let sent = child(r, "pchs")
        .and_then(|p| {
            p.children()
                .find(|c| c.is_element() && c.tag_name().name() == "structure")
        })
        .and_then(|s| change_at(s, at));
    let mut any = false;
    let mut inner = String::new();
    let mut given: Vec<String> = Vec::new();
    for (k, f) in st.fields.iter().enumerate() {
        let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
            continue;
        };
        match &f.ty {
            FieldKind::Object(p) if d.collection(p).is_none() && is_record_sets(d, p) => {
                let sets_value = field_of(ex, &value, name)?;
                let sets = d
                    .structure(p)
                    .ok_or_else(|| unobserved(format!("structure {p}")))?;
                let sent_sets = sent.and_then(|s| change_at(s, k));
                let mut one = String::new();
                let mut places: Vec<String> = Vec::new();
                for (j, sf) in sets.fields.iter().enumerate() {
                    let (Some(set_name), FieldKind::Object(set_path)) =
                        (sf.name_ru.as_deref().or(sf.name.as_deref()), &sf.ty)
                    else {
                        continue;
                    };
                    if sorted.is_some_and(|(sp, _)| sp != set_path) {
                        continue;
                    }
                    let rs = field_of(ex, &sets_value, set_name)?;
                    let rows = super::query::record_rows(ex, &rs)?;
                    if rows.is_empty() && sorted.is_none() {
                        continue;
                    }
                    let sent_coll = sent_sets.and_then(|s| change_at(s, j)).and_then(|v| {
                        v.children()
                            .find(|c| c.is_element() && c.tag_name().name() == "collection")
                    });
                    let given_last = sent_coll
                        .and_then(|c| c.attribute("lastId"))
                        .and_then(|l| l.parse::<i64>().ok());
                    let given_first = sent_coll.and_then(|c| c.attribute("firstAddedLine"));
                    let (first, last, ids) = {
                        let mut kept = o.added_lines.lines.borrow_mut();
                        let at = match kept.iter().position(|l| &l.path == set_path) {
                            Some(at) => at,
                            None => {
                                kept.push(SetLines {
                                    path: set_path.clone(),
                                    ..Default::default()
                                });
                                kept.len() - 1
                            }
                        };
                        let e = &mut kept[at];
                        if let Some(f) = given_first {
                            e.first = Some(f.to_string());
                        }
                        if given_last.is_some() {
                            e.last = given_last;
                        }
                        (
                            e.first.clone().unwrap_or_else(|| "-1".to_string()),
                            e.last,
                            e.ids.clone(),
                        )
                    };
                    let last = last.unwrap_or(rows.len() as i64 - 1);
                    one.push_str(&format!(
                        "<uo:v><uo:structure fields=\"\"/><uo:collection count=\"{}\" lastId=\"{last}\" \
                         fullChanged=\"true\" firstAddedLine=\"{first}\">",
                        rows.len()
                    ));
                    match sorted {
                        Some((_, swaps)) => {
                            if !swaps.is_empty() {
                                one.push_str("<uo:operations>");
                                for (i, j) in swaps {
                                    one.push_str(&format!(
                                        "<uo:swap index1=\"{i}\" index2=\"{j}\"/>"
                                    ));
                                }
                                one.push_str("</uo:operations>");
                            }
                            one.push_str("<uo:items/>");
                            one.push_str(&super::query::record_totals(ex, d, set_path, &rows)?);
                        }
                        None => {
                            one.push_str("<uo:items>");
                            one.push_str(&super::query::record_items_ids(
                                ex, d, set_path, &rows, &ids,
                            )?);
                        }
                    }
                    one.push_str("</uo:collection></uo:v>");
                    places.push(j.to_string());
                }
                if places.is_empty() {
                    continue;
                }
                any = true;
                if places.len() == sets.fields.len() {
                    inner.push_str(&format!("<uo:v>{one}</uo:v>"));
                } else {
                    inner.push_str(&format!(
                        "<uo:v fields=\"{}\">{one}</uo:v>",
                        places.join(" ")
                    ));
                }
                given.push(k.to_string());
            }
            FieldKind::Object(_) => {}
            FieldKind::Value(_) => {
                let mut record = Before::default();
                let mut c = (0, 0);
                write_object_field(
                    &mut inner,
                    ex,
                    d,
                    f,
                    &value,
                    None,
                    &mut record,
                    &mut c,
                    (set_filter(o, &main), false),
                    SheetPlace::Other,
                    &o.rights,
                )?;
                given.push(k.to_string());
            }
        }
    }
    if !any {
        return Ok(None);
    }
    let main_v = if given.len() == st.fields.len() {
        format!("<uo:v>{inner}</uo:v>")
    } else {
        format!("<uo:v fields=\"{}\">{inner}</uo:v>", given.join(" "))
    };
    Ok(Some(if root.fields.len() == 1 {
        format!("<uo:structure>{main_v}</uo:structure>")
    } else {
        format!("<uo:structure fields=\"{at}\">{main_v}</uo:structure>")
    }))
}

fn is_record_sets(d: &Descr, path: &str) -> bool {
    d.structure(path).is_some_and(|s| {
        !s.fields.is_empty()
            && s.fields.iter().all(|f| {
                matches!(&f.ty, FieldKind::Object(p) if d.collection(p).is_some() && d.structure(p).is_some())
            })
    })
}

fn record_form(o: &Opened) -> bool {
    o.main
        .as_ref()
        .and_then(|m| o.form.form.attribute(m))
        .is_some_and(|v| crate::data::has_source_key(&v))
}

fn record_set_form(o: &Opened) -> bool {
    let Some(main) = o.main.as_deref() else {
        return false;
    };
    let path = format!("root.{main}");
    o.descr.structure(&path).is_some() && o.descr.collection(&path).is_some()
}

pub(super) fn write_filter_val(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    always_typed: bool,
) -> Result<(), QueryError> {
    if matches!(v, Value::Undefined | Value::Null) {
        out.push_str("<uo:v xsi:nil=\"true\"/>");
        return Ok(());
    }
    if !always_typed {
        if let Some(t) = config_xml_type(ex, v)? {
            let text = value_text(ex, v)?.unwrap_or_default();
            if t.contains("Ref.") {
                leaf(out, "uo:v", &[("xsi:type", &t)], &text);
                return Ok(());
            }
        }
        return write_value(out, ex, v);
    }
    let text = value_text(ex, v)?.unwrap_or_default();
    if let Some(t) = config_xml_type(ex, v)? {
        leaf(out, "uo:v", &[("xsi:type", &t)], &text);
    } else {
        let xsi = match v {
            Value::Date(_) => Some("xs:dateTime"),
            Value::Bool(_) => Some("xs:boolean"),
            Value::Number(_) => Some("xs:decimal"),
            Value::String(_) => Some("xs:string"),
            _ => None,
        };
        match xsi {
            Some(ty) => leaf(out, "uo:v", &[("xsi:type", ty)], &text),
            None => leaf(out, "uo:v", &[], &text),
        }
    }
    Ok(())
}

fn write_root_record_set(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    rs: &Value,
    writes: u64,
    answer: SetAnswer,
) -> Result<(), QueryError> {
    let filter_path = format!("{path}.Filter");
    let filter_st = d
        .structure(&filter_path)
        .ok_or_else(|| unobserved(format!("structure {filter_path}")))?;
    let rs_filter = field_of(ex, rs, "Отбор")?;
    let write = answer == SetAnswer::Write;
    let n_filters = filter_st.fields.len();
    let start_id = writes.saturating_mul(n_filters.max(1) as u64);
    let last_id = start_id + n_filters.saturating_sub(1) as u64;

    out.push_str("<uo:v><uo:structure><uo:v><uo:structure>");
    let mut item_entries: Vec<(String, String, bool, Value, Value, Value, String)> =
        Vec::with_capacity(n_filters);
    for f in &filter_st.fields {
        let ru_name = f
            .name_ru
            .as_deref()
            .or(f.name.as_deref())
            .unwrap_or_default();
        let fi = field_of(ex, &rs_filter, ru_name)?;
        let val = field_of(ex, &fi, "Значение")?;
        let used = matches!(field_of(ex, &fi, "Использование")?, Value::Bool(true));
        let val_from = ex.get_member(&fi, "ЗначениеС").unwrap_or(Value::Undefined);
        let val_to = ex.get_member(&fi, "ЗначениеПо").unwrap_or(Value::Undefined);
        let cmp = ex
            .get_member(&fi, "ВидСравнения")
            .ok()
            .and_then(|v| value_text(ex, &v).ok().flatten())
            .unwrap_or_else(|| "Equal".to_string());
        out.push_str("<uo:v>");
        write_filter_val(out, ex, &val, true)?;
        leaf(out, "uo:v", &[], if used { "true" } else { "false" });
        write_filter_val(out, ex, &val_from, false)?;
        write_filter_val(out, ex, &val_to, false)?;
        leaf(out, "uo:v", &[], &cmp);
        out.push_str("</uo:v>");
        item_entries.push((
            ru_name.to_string(),
            f.id.clone(),
            used,
            val,
            val_from,
            val_to,
            cmp,
        ));
    }
    out.push_str("</uo:structure>");
    if write {
        out.push_str(&format!(
            "<uo:collection count=\"{n_filters}\" lastId=\"{last_id}\" fullChanged=\"true\" firstAddedLine=\"-1\">"
        ));
        if n_filters == 1 {
            out.push_str(&format!(
                "<uo:operations><uo:clear/><uo:add index=\"0\" id=\"{start_id}\"/></uo:operations><uo:items>"
            ));
        } else if n_filters > 1 {
            out.push_str(&format!(
                "<uo:operations><uo:clear/><uo:addRange index1=\"0\" index2=\"{}\" startId=\"{start_id}\"/></uo:operations><uo:items>",
                n_filters - 1
            ));
        } else {
            out.push_str("<uo:operations><uo:clear/></uo:operations><uo:items>");
        }
    } else {
        let ids: Vec<String> = (0..n_filters)
            .map(|k| (start_id + k as u64).to_string())
            .collect();
        out.push_str(&format!(
            "<uo:collection count=\"{n_filters}\" lastId=\"{last_id}\" fullChanged=\"true\" firstAddedLine=\"-1\" ids=\"{}\">",
            ids.join(" ")
        ));
    }
    for (k, (ru_name, fid, used, val, val_from, val_to, cmp)) in item_entries.iter().enumerate() {
        let id = start_id + k as u64;
        if write {
            out.push_str(&format!(
                "<uo:item index=\"{k}\" id=\"{id}\"><uo:structure>"
            ));
        } else {
            out.push_str(&format!("<uo:item index=\"{k}\" id=\"{id}\">"));
        }
        leaf(out, "uo:v", &[], if *used { "true" } else { "false" });
        leaf(out, "uo:v", &[], ru_name);
        leaf(out, "uo:v", &[], cmp);
        write_filter_val(out, ex, val, true)?;
        write_filter_val(out, ex, val_from, true)?;
        write_filter_val(out, ex, val_to, true)?;
        leaf(out, "uo:v", &[], fid);
        if write {
            out.push_str("</uo:structure></uo:item>");
        } else {
            out.push_str("</uo:item>");
        }
    }
    if write {
        out.push_str("</uo:items>");
    }
    out.push_str("</uo:collection></uo:v></uo:structure>");

    let rows = super::query::record_rows(ex, rs)?;
    if rows.is_empty() {
        if write {
            out.push_str(
                "<uo:collection count=\"0\" lastId=\"0\" fullChanged=\"true\" firstAddedLine=\"0\">",
            );
            out.push_str(&super::query::record_totals(ex, d, path, &rows)?);
            out.push_str("</uo:collection></uo:v>");
        } else {
            out.push_str(
                "<uo:collection count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/></uo:v>",
            );
        }
        return Ok(());
    }
    if write {
        out.push_str(&format!(
            "<uo:collection count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"-1\"><uo:items>",
            rows.len(),
            rows.len() - 1,
        ));
        out.push_str(&super::query::record_items(ex, d, path, &rows)?);
        out.push_str("</uo:items>");
    } else {
        let ids: Vec<String> = (0..rows.len()).map(|i| i.to_string()).collect();
        out.push_str(&format!(
            "<uo:collection count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"{}\">",
            rows.len(),
            rows.len() - 1,
            ids.join(" "),
        ));
        out.push_str(&super::query::record_items(ex, d, path, &rows)?);
    }
    out.push_str(&super::query::record_totals(ex, d, path, &rows)?);
    out.push_str("</uo:collection></uo:v>");
    Ok(())
}

fn apply_root_record_set(
    ex: &mut Execution,
    cfg: &Configuration,
    d: &Descr,
    path: &str,
    rs: &Value,
    v: Node,
    lines: &std::cell::RefCell<Vec<SetLines>>,
) -> Result<(), QueryError> {
    if let Some(flt_struct) = child(v, "structure") {
        let empty_fields = flt_struct
            .attribute("fields")
            .is_some_and(|f| f.trim().is_empty());
        if !empty_fields
            && let Some(flt_val) = value_children(flt_struct).into_iter().next()
            && let Some(flt_inner) = child(flt_val, "structure")
        {
            let filter_path = format!("{path}.Filter");
            if let Some(fst) = d.structure(&filter_path) {
                let rs_filter = field_of(ex, rs, "Отбор")?;
                let vals = value_children(flt_inner);
                for (k, pos) in positions(flt_inner, vals.len()).into_iter().enumerate() {
                    let (Some(ff), Some(fv)) = (fst.fields.get(pos), vals.get(k)) else {
                        continue;
                    };
                    let Some(fname) = ff.name_ru.as_deref().or(ff.name.as_deref()) else {
                        continue;
                    };
                    let Ok(fi) = ex.get_member(&rs_filter, fname) else {
                        continue;
                    };
                    let sub_vals = value_children(*fv);
                    if let Some(sub_st) = match &ff.ty {
                        FieldKind::Object(sp) => d.structure(sp),
                        _ => None,
                    } {
                        for (sk, spos) in positions(*fv, sub_vals.len()).into_iter().enumerate() {
                            let (Some(sf), Some(sv)) = (sub_st.fields.get(spos), sub_vals.get(sk))
                            else {
                                continue;
                            };
                            let Some(sname) = sf.name_ru.as_deref().or(sf.name.as_deref()) else {
                                continue;
                            };
                            if let FieldKind::Value(ty) = &sf.ty {
                                let decoded = decode(ex, cfg, ty, *sv)?;
                                let _ = ex.set_member(&fi, sname, decoded);
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(records) = child(v, "collection") {
        if crate::record_set::data_of(rs).is_some() {
            apply_collection(ex, cfg, d, path, rs, records)?;
        } else {
            apply_record_set(ex, cfg, d, path, rs, records, lines)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_field(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    ty: &FieldKind,
    v: &Value,
    before: Option<&Before>,
    record: &mut Before,
    counters: &mut (u64, u64),
    set: (SetFilter, bool),
    sheet: SheetPlace<'_>,
    rights: &super::rights::FormRights,
) -> Result<(), QueryError> {
    match ty {
        FieldKind::Object(path)
            if d.collection(path).is_some() && crate::record_set::data_of(v).is_some() =>
        {
            super::record_set::write_changes(out, ex, d, path, v, before, record, counters)
        }
        FieldKind::Object(path) if d.collection(path).is_some() && d.structure(path).is_some() => {
            let (filter, write) = set;
            let is_root_set = !path.contains(".RegisterRecords.");
            if is_root_set {
                let writes = match filter {
                    SetFilter::Platform(k) => k,
                    _ => 1,
                };
                let count = super::query::record_rows(ex, v)?.len();
                if before.is_none() {
                    record.sets.push((path.clone(), count));
                    return write_root_record_set(out, ex, d, path, v, writes, SetAnswer::Snapshot);
                }
                let n_filters = d
                    .structure(&format!("{path}.Filter"))
                    .map_or(1, |s| s.fields.len().max(1));
                counters.0 = 1;
                counters.1 += 1 + n_filters as u64;
                return write_root_record_set(
                    out,
                    ex,
                    d,
                    path,
                    v,
                    writes,
                    if write {
                        SetAnswer::Write
                    } else {
                        SetAnswer::Query
                    },
                );
            }
            let count = super::query::record_rows(ex, v)?.len();
            let Some(b) = before else {
                record.sets.push((path.clone(), count));
                return super::query::write_record_set(
                    out,
                    ex,
                    d,
                    path,
                    v,
                    filter,
                    SetAnswer::Snapshot,
                    None,
                );
            };
            let refilled = matches!(filter, SetFilter::Platform(now) if now != b.refills);
            if !write && !refilled {
                return Err(unobserved(format!(
                    "the record set {path} in the answer of a call"
                )));
            }
            let was = b.sets.iter().find(|(p, _)| p == path).map(|(_, n)| *n);
            let touched = b.touched.iter().find(|(p, _)| p == path);
            let known = b.set_rows.iter().find(|r| r.path == *path);
            let (kept, ops, n) = match (touched, known) {
                (None, Some(k)) if was == Some(k.ids.len()) => {
                    let mut kept = k.clone();
                    let (ops, n) = kept.resized(count);
                    (kept, ops, n)
                }
                (None, None) => {
                    let mut kept = super::query::SetRows::opened(path, was.unwrap_or(0));
                    let (ops, n) = kept.resized(count);
                    (kept, ops, n)
                }
                (Some(_), _) if was == Some(count) => {
                    (super::query::SetRows::opened(path, count), String::new(), 0)
                }
                _ => {
                    let seen = [
                        touched.and_then(|(_, last)| *last),
                        known.map(|k| k.last),
                        was.and_then(|n| i64::try_from(n).ok()).map(|n| n - 1),
                    ];
                    let last = seen.into_iter().flatten().max().unwrap_or(-1);
                    super::query::SetRows::rebuilt(path, last, count)
                }
            };
            let times = match filter {
                SetFilter::Platform(now) => now.saturating_sub(b.refills).max(1),
                _ => 1,
            };
            counters.0 = 1;
            counters.1 += 2 * times + n;
            super::query::write_record_set(
                out,
                ex,
                d,
                path,
                v,
                filter,
                SetAnswer::Write,
                Some((&ops, &kept)),
            )?;
            record.set_rows.push(kept);
            Ok(())
        }
        FieldKind::Object(path) if d.collection(path).is_some() => {
            let c = coll_of(v, path)?;
            if c.is_tree() {
                if before.is_some()
                    && c.tree_ops().is_some_and(|log| log.len() > 1)
                    && let Some(seq) = super::query::write_tree_log(out, ex, d, path, v)?
                {
                    counters.0 = 1;
                    counters.1 += seq;
                    return Ok(());
                }
                let mut t = String::new();
                super::query::write_collection(&mut t, ex, d, path, v)?;
                record.colls.push((path.clone(), vec![(-1, t.clone())]));
                let Some(b) = before else {
                    if record.track {
                        c.track();
                    }
                    out.push_str(&t);
                    return Ok(());
                };
                {
                    let old = b
                        .colls
                        .iter()
                        .find(|(p, _)| p == path)
                        .map(|(_, r)| r.clone());
                    if old.as_deref() != Some(&[(-1, t.clone())][..]) {
                        let was_empty = old
                            .as_deref()
                            .is_some_and(|o| matches!(o, [(-1, x)] if x == "<uo:v/>"));
                        let now_empty = t == "<uo:v/>";
                        let seq = match super::query::write_tree_log(out, ex, d, path, v)? {
                            Some(seq) => seq,
                            None if was_empty ^ now_empty => {
                                super::query::write_tree_rebuild(out, ex, d, path, v)?
                            }
                            None => return Err(unobserved("a value tree changed by a call")),
                        };
                        if seq > 0 {
                            counters.0 = 1;
                            counters.1 += seq;
                        }
                        return Ok(());
                    }
                }
                out.push_str(&t);
                return Ok(());
            }
            let now = row_text(ex, d, path, c)?;
            record.colls.push((path.clone(), now.clone()));
            record.clears.push((path.clone(), c.changes().clears));
            match before {
                None => {
                    for (id, t) in &now {
                        out.push_str(&format!("<r id=\"{id}\">{t}</r>"));
                    }
                }
                Some(b) => {
                    let old = b
                        .colls
                        .iter()
                        .find(|(p, _)| p == path)
                        .map(|(_, r)| r.clone())
                        .unwrap_or_default();
                    if set.1 {
                        let reread = REREAD.with(std::cell::Cell::get);
                        let named = write_whole(out, ex, d, path, c, &old, &now, counters, reread)?;
                        if let Some(last) = record.colls.last_mut() {
                            last.1 = named;
                        }
                    } else if c.is_section()
                        && !now.is_empty()
                        && old.len() == now.len()
                        && old.iter().zip(&now).all(|(a, b)| a.0 == b.0)
                        && old != now
                    {
                        write_whole(out, ex, d, path, c, &now, &now, counters, false)?;
                    } else {
                        let made = b
                            .swaps
                            .iter()
                            .find(|(p, _)| p == path)
                            .map(|(_, s)| s.as_slice());
                        let cleared = b
                            .clears
                            .iter()
                            .find(|(p, _)| p == path)
                            .is_some_and(|(_, n)| c.changes().clears > *n);
                        write_diff(out, ex, d, path, c, &old, &now, made, cleared, counters)?;
                    }
                }
            }
            Ok(())
        }
        FieldKind::Object(path) => {
            let st = d
                .structure(path)
                .ok_or_else(|| unobserved(format!("structure {path}")))?;
            let _nested = super::query::ChangesScope::deeper(1);
            let mut inner = String::new();
            let mut given: Vec<String> = Vec::new();
            for (k, f) in st.fields.iter().enumerate() {
                if rights.field_imode_of(path, f.name.as_deref(), f.name_ru.as_deref())
                    == Some(super::rights::FieldIMode::None)
                {
                    continue;
                }
                if set.1
                    && let FieldKind::Object(p) = &f.ty
                    && d.collection(p).is_some()
                    && d.structure(p).is_none()
                    && let Some(name) = f.name_ru.as_deref().or(f.name.as_deref())
                    && let Some(b) = before
                    && b.colls.iter().any(|(q, r)| q == p && r.is_empty())
                    && let Ok(fv) = field_of(ex, v, name)
                    && let Ok(c) = coll_of(&fv, p)
                    && !c.is_tree()
                    && row_text(ex, d, p, c)?.is_empty()
                {
                    record.colls.push((p.clone(), Vec::new()));
                    continue;
                }
                given.push(k.to_string());
                let mut one = String::new();
                write_object_field(
                    &mut one, ex, d, f, v, before, record, counters, set, sheet, rights,
                )?;
                inner.push_str(&one);
            }
            if given.len() == st.fields.len() {
                out.push_str("<uo:v>");
            } else {
                out.push_str(&format!("<uo:v fields=\"{}\">", given.join(" ")));
            }
            out.push_str(&inner);
            out.push_str("</uo:v>");
            Ok(())
        }
        FieldKind::Value(t) if t.ids == [super::descr::DYNAMIC_LIST] => {
            out.push_str(
                "<uo:v><DynamicList xmlns=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" \
ChangeState=\"0\"><SettingsComposer/><ChangesVersion>34</ChangesVersion></DynamicList></uo:v>",
            );
            Ok(())
        }
        FieldKind::Value(t)
            if t.ids == [super::descr::VALUE_LIST]
                || t.ids == [super::descr::STANDARD_PERIOD]
                || t.ids == [super::descr::TYPE_DESCRIPTION] =>
        {
            super::query::write_xdto(out, ex, v)
        }
        FieldKind::Value(t)
            if super::descr::settings_composer_type_id().is_some_and(|c| t.ids == [c])
                && crate::opaque::type_name(v).is_some() =>
        {
            if !matches!(sheet, SheetPlace::CallSnapshot(_)) {
                return Err(unobserved(
                    "the composer of a platform dialog in the changes of a call",
                ));
            }
            out.push_str("<uo:v/>");
            Ok(())
        }
        FieldKind::Value(t)
            if super::descr::settings_composer_type_id().is_some_and(|c| t.ids == [c])
                && matches!(sheet, SheetPlace::Standard) =>
        {
            super::query::write_user_settings_only(out, ex, v)
        }
        FieldKind::Value(t)
            if super::descr::settings_composer_type_id().is_some_and(|c| t.ids == [c])
                && matches!(sheet, SheetPlace::Variant) =>
        {
            super::query::write_call_composer(out, ex, v)
        }
        FieldKind::Value(t)
            if super::descr::settings_composer_type_id().is_some_and(|c| t.ids == [c]) =>
        {
            let snapshot = before.is_none();
            if snapshot && record.track {
                dcs_objects::reset_composer_changes(v);
            }
            super::query::write_composer_changes(out, ex, v)?;
            if !snapshot {
                dcs_objects::reset_composer_changes(v);
            }
            Ok(())
        }
        FieldKind::Value(t) if super::descr::is_planner(t) => super::query::write_planner(
            out,
            ex,
            v,
            yellowcode_core::remote::planner::REQUEST_PREFIXES,
            None,
        ),
        FieldKind::Value(t) => {
            if crate::chart::is_chart(v) {
                match crate::chart::write_xdto(ex, v, 4) {
                    Some(xml) => out.push_str(&xml),
                    None => out.push_str("<uo:v/>"),
                }
                return Ok(());
            }
            if !write_sheet_at(out, ex, v, sheet)? {
                write_field_value(out, ex, t, v)?;
            }
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_object_field(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    f: &super::descr::Field,
    v: &Value,
    before: Option<&Before>,
    record: &mut Before,
    counters: &mut (u64, u64),
    set: (SetFilter, bool),
    place: SheetPlace<'_>,
    rights: &super::rights::FormRights,
) -> Result<(), QueryError> {
    let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
        out.push_str("<uo:v>00000000-0000-0000-0000-000000000000</uo:v>");
        return Ok(());
    };
    let fv = if name == "ВерсияДанных" {
        match field_of(ex, v, name) {
            Ok(x) => x,
            Err(_) => match crate::data::object_of(ex, v) {
                Ok(Some(obj)) => ex
                    .get_member(&obj, name)
                    .unwrap_or_else(|_| Value::from("")),
                _ => Value::from(""),
            },
        }
    } else {
        field_of(ex, v, name)?
    };
    write_field(
        out,
        ex,
        d,
        &f.ty,
        &fv,
        before,
        record,
        counters,
        set,
        match place {
            SheetPlace::Composed(fid) => SheetPlace::Composed(fid),
            SheetPlace::Standard => SheetPlace::Standard,
            SheetPlace::Variant => SheetPlace::Variant,
            _ => SheetPlace::Other,
        },
        rights,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_diff(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
    old: &[(i64, String)],
    now: &[(i64, String)],
    made: Option<&[(usize, usize)]>,
    cleared: bool,
    counters: &mut (u64, u64),
) -> Result<(), QueryError> {
    let mut ops: Vec<String> = Vec::new();
    let mut ranged = 0u64;
    if let Some(swaps) = made {
        ops.extend(
            swaps
                .iter()
                .map(|(i, j)| format!("<uo:swap index1=\"{i}\" index2=\"{j}\"/>")),
        );
    }
    let mut cur: Vec<i64> = old.iter().map(|(id, _)| *id).collect();
    let ids_now: Vec<i64> = now.iter().map(|(id, _)| *id).collect();
    if cleared {
        ops.push("<uo:clear/>".to_string());
        cur.clear();
    }
    for i in (0..cur.len()).rev() {
        if !ids_now.contains(&cur[i]) {
            ops.push(format!("<uo:remove index=\"{i}\"/>"));
            cur.remove(i);
        }
    }
    let mut ranges: Vec<(usize, usize, i64)> = Vec::new();
    for (i, id) in ids_now.iter().enumerate() {
        if !cur.contains(id) {
            let at = i.min(cur.len());
            cur.insert(at, *id);
            match ranges.last_mut() {
                Some((from, to, start)) if at == *to + 1 && *id == *start + (at - *from) as i64 => {
                    *to = at;
                }
                _ => ranges.push((at, at, *id)),
            }
        }
    }
    for (from, to, start) in ranges {
        if from == to {
            ops.push(format!("<uo:add index=\"{from}\" id=\"{start}\"/>"));
        } else {
            ops.push(format!(
                "<uo:addRange index1=\"{from}\" index2=\"{to}\" startId=\"{start}\"/>"
            ));
            ranged += (to - from) as u64;
        }
    }
    let mut changed = made.is_none();
    while changed {
        changed = false;
        for i in 0..cur.len().saturating_sub(1) {
            let a = ids_now.iter().position(|x| *x == cur[i]).unwrap_or(0);
            let b = ids_now.iter().position(|x| *x == cur[i + 1]).unwrap_or(0);
            if a > b {
                ops.push(format!("<uo:swap index1=\"{i}\" index2=\"{}\"/>", i + 1));
                cur.swap(i, i + 1);
                changed = true;
            }
        }
    }
    let mut items = String::new();
    let (fields, seen) = seen_cells(d, path);
    for (k, (id, t)) in now.iter().enumerate() {
        let was = old.iter().find(|(o, _)| o == id).map(|(_, t)| seen(t));
        let t = seen(t);
        if was.as_ref() != Some(&t) {
            items.push_str(&format!(
                "<uo:item index=\"{k}\" id=\"{id}\"><uo:structure{fields}>{t}</uo:structure></uo:item>"
            ));
        }
    }
    let (full, first) = if made.is_some_and(|s| !s.is_empty()) || (cleared && c.is_section()) {
        (true, -1)
    } else if c.is_section() {
        (false, if now.is_empty() { -1 } else { 0 })
    } else {
        (c.changes().full, c.changes().first)
    };
    out.push_str(&format!(
        "<uo:v count=\"{}\" lastId=\"{}\" fullChanged=\"{full}\" firstAddedLine=\"{first}\">",
        now.len(),
        c.last_id()
    ));
    if !ops.is_empty() {
        out.push_str("<uo:operations>");
        for o in &ops {
            out.push_str(o);
        }
        out.push_str("</uo:operations>");
    }
    if !items.is_empty() {
        out.push_str("<uo:items>");
        out.push_str(&items);
        out.push_str("</uo:items>");
    } else if !now.is_empty() {
        out.push_str("<uo:items/>");
    }
    totals(out, ex, d, path, c)?;
    out.push_str("</uo:v>");
    counters.1 += ops.len() as u64 + ranged;
    if !ops.is_empty() {
        counters.0 = 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_whole(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
    old: &[(i64, String)],
    now: &[(i64, String)],
    counters: &mut (u64, u64),
    reread: bool,
) -> Result<Vec<(i64, String)>, QueryError> {
    let item = d.collection(path).and_then(|coll| d.structure(&coll.item));
    let field_ids: Vec<&str> = item.map_or_else(Vec::new, |i| {
        i.fields.iter().map(|f| f.id.as_str()).collect()
    });
    let source = field_ids
        .iter()
        .position(|f| *f == super::descr::SOURCE_LINE_ID);
    let added = |i: usize| {
        field_ids
            .get(i)
            .is_some_and(|f| f.ends_with(super::descr::ADDED_COLUMN))
    };
    let row_same = |a: &str, b: &str| -> bool {
        let (ca, cb) = (cells_of(a), cells_of(b));
        ca.len() == cb.len()
            && ca.iter().zip(&cb).enumerate().all(|(i, (x, y))| {
                x == y || added(i) || (Some(i) == source && *x == "<uo:v>0</uo:v>")
            })
    };
    let same = old.len() == now.len() && old.iter().zip(now).all(|(a, b)| row_same(&a.1, &b.1));
    let client_last = old.iter().map(|(id, _)| *id).max().unwrap_or(-1);
    let mut ops = String::new();
    let kept = match source {
        Some(s) => old
            .iter()
            .zip(now)
            .enumerate()
            .take_while(|(i, (a, _))| {
                let line = cells_of(&a.1).get(s).copied();
                line == Some(format!("<uo:v>{}</uo:v>", i + 1).as_str())
                    || (!reread && line == Some("<uo:v>0</uo:v>"))
            })
            .count(),
        None if !reread && same => old.len(),
        None => 0,
    };
    for _ in kept..old.len() {
        ops.push_str(&format!("<uo:remove index=\"{kept}\"/>"));
    }
    let start = client_last + 1;
    match now.len() - kept {
        0 => {}
        1 => ops.push_str(&format!("<uo:add index=\"{kept}\" id=\"{start}\"/>")),
        _ => ops.push_str(&format!(
            "<uo:addRange index1=\"{kept}\" index2=\"{}\" startId=\"{start}\"/>",
            now.len() - 1
        )),
    }
    if !ops.is_empty() {
        counters.0 = 1;
        counters.1 += (old.len() - kept + now.len() - kept) as u64;
    }
    let ids: Vec<i64> = old[..kept]
        .iter()
        .map(|(id, _)| *id)
        .chain(start..start + (now.len() - kept) as i64)
        .collect();
    let next = ids.iter().copied().max().map_or(c.last_id() + 1, |m| m + 1);
    c.reassign(&ids, next.max(client_last + 1));
    let named: Vec<(i64, String)> = ids
        .iter()
        .copied()
        .zip(now.iter().map(|(_, t)| t.clone()))
        .collect();
    out.push_str(&format!(
        "<uo:v count=\"{}\" lastId=\"{}\" fullChanged=\"true\" firstAddedLine=\"-1\">",
        now.len(),
        c.last_id()
    ));
    if !ops.is_empty() {
        out.push_str("<uo:operations>");
        out.push_str(&ops);
        out.push_str("</uo:operations>");
    }
    if named.is_empty() {
        out.push_str("<uo:items/>");
    } else {
        out.push_str("<uo:items>");
        let (fields, seen) = seen_cells(d, path);
        for (k, (id, t)) in named.iter().enumerate() {
            let t = seen(t);
            out.push_str(&format!(
                "<uo:item index=\"{k}\" id=\"{id}\"><uo:structure{fields}>{t}</uo:structure></uo:item>"
            ));
        }
        out.push_str("</uo:items>");
    }
    totals(out, ex, d, path, c)?;
    out.push_str("</uo:v>");
    Ok(named)
}

#[allow(clippy::type_complexity)]
fn seen_cells<'d>(
    d: &'d Descr,
    path: &str,
) -> (
    String,
    Box<dyn for<'t> Fn(&'t str) -> std::borrow::Cow<'t, str> + 'd>,
) {
    let item = d.collection(path).and_then(|c| d.structure(&c.item));
    let Some((item, seen)) = item.and_then(|i| Some((i, d.seen(i)?))) else {
        return (String::new(), Box::new(|t| t.into()));
    };
    let cells = move |t: &str| -> String {
        let all = cells_of(t);
        seen.iter().filter_map(|k| all.get(*k).copied()).collect()
    };
    (
        super::query::seen_fields(d, item),
        Box::new(move |t| cells(t).into()),
    )
}

fn cells_of(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if t[i..].starts_with("<uo:v") && !t[i..].starts_with("<uo:value") {
            let end = i + t[i..].find('>').map_or(t.len() - i, |e| e + 1);
            let selfclosing = t[..end].ends_with("/>");
            if depth == 0 {
                start = i;
            }
            if selfclosing {
                if depth == 0 {
                    out.push(&t[start..end]);
                }
            } else {
                depth += 1;
            }
            i = end;
        } else if t[i..].starts_with("</uo:v>") {
            depth = depth.saturating_sub(1);
            i += "</uo:v>".len();
            if depth == 0 {
                out.push(&t[start..i]);
            }
        } else {
            i += t[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

fn totals(
    out: &mut String,
    _ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
) -> Result<(), QueryError> {
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let rows = c.rows();
    for f in &item.fields {
        let FieldKind::Value(t) = &f.ty else { continue };
        if t.ids.len() != 1 || t.number.is_none() {
            continue;
        }
        let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
        let service = name == "НомерСтроки";
        let mut total = bsl_prim::Number::from_i64(0);
        if !service {
            for (k, r) in rows.iter().enumerate() {
                if let Value::Number(n) = cell_of(r, name, k, path)? {
                    total = total.add(&n);
                }
            }
        }
        out.push_str(&format!("<uo:column id=\"{}\" total=\"{}\"/>", f.id, total));
    }
    Ok(())
}

fn page_orientation(v: &Value) -> Option<String> {
    let t = platform_catalog::catalog().find_type("PageOrientation")?;
    if v.type_id() != bsl_vm::TypeId::of_catalog(t) {
        return None;
    }
    bsl_stdlib::enums::as_enum_value(v).map(|e| e.name_en().to_string())
}

pub(crate) fn param_of_xml(ex: &mut Execution, xml: &str) -> Result<Value, QueryError> {
    let doc = xml_tree::parse(xml).map_err(|e| QueryError::Request(e.to_string()))?;
    param_value(ex, doc.root_element())
}

fn param_value(ex: &mut Execution, n: Node) -> Result<Value, QueryError> {
    if is_nil(n) {
        return Ok(Value::Undefined);
    }
    let t = text_of(n);
    let ty = xsi_type(n).unwrap_or_default();
    Ok(match &*ty {
        "v8:Array" => array_param(ex, n, 1)?,
        "v8:Structure" => structure_param(ex, n, 1)?,
        t @ ("v8:Map" | "v8:FixedArray" | "v8:FixedStructure" | "v8:FixedMap" | "v8:Type") => {
            platform_collection(ex, n, t, 1)?
        }
        "v8:ValueListType" => read_xdto_node(
            ex,
            n,
            "v8:ValueListType",
            "a parameter of the type v8:ValueListType of a call",
        )?,
        "mxl:SpreadsheetDocument" => sheet_doc::from_param(n)
            .map_err(|e| unobserved(format!("a document as a parameter of a call: {e}")))?,
        "xs:string" => Value::from(t.as_str()),
        "xs:boolean" => Value::Bool(t == "true"),
        "xs:decimal" => xml_value(ex, "Число", &t)?,
        "xs:dateTime" => xml_value(ex, "Дата", &t)?,
        "v8:UUID" => ex
            .construct_by_name(
                "УникальныйИдентификатор",
                &mut [Arg::Val(Value::from(t.as_str()))],
            )
            .map_err(code)?,
        other => match config_type(ex, other)? {
            Some(ty) => ex
                .call_global(
                    "XMLЗначение",
                    &mut [Arg::Val(ty), Arg::Val(Value::from(t.as_str()))],
                )
                .map_err(code)?,
            None => platform_value(ex, n, other, "a parameter", "")?,
        },
    })
}

fn platform_value(
    ex: &mut Execution,
    n: Node,
    x: &str,
    what: &str,
    place: &str,
) -> Result<Value, QueryError> {
    if x == "dcscor:Field" {
        return Ok(dcs_objects::new_field(&text_of(n)));
    }
    if x == "lfexc:BSLExceptionValue" {
        return super::errinfo::read(n).map_err(unobserved);
    }
    let strict = place.is_empty();
    if x == "v8ui:Picture" && n.attribute("ref").is_some() {
        match read_library_picture(ex, n) {
            Err(e) if strict => return Err(e),
            Err(_) => {}
            picture => return picture,
        }
    }
    if x == "ent:JobSchedule" {
        return super::query::read_job_schedule(ex, n);
    }
    let what = format!("{what} of the type {x}{place} of a call");
    let v = read_xdto_node(ex, n, x, &what)?;
    if strict && matches!(v, Value::String(_)) {
        return Err(unobserved(what));
    }
    Ok(v)
}

fn read_library_picture(ex: &mut Execution, n: Node) -> Result<Value, QueryError> {
    let r = n.attribute("ref").unwrap_or("");
    let (uri, name) = match r.strip_prefix('{').and_then(|r| r.split_once('}')) {
        Some((uri, name)) => (Some(uri), name),
        None => match r.split_once(':') {
            Some((p, name)) => (n.lookup_namespace_uri(Some(p)), name),
            None => (None, r),
        },
    };
    let own = n.attributes().filter(|a| a.namespace().is_none()).count();
    if uri != Some("http://v8.1c.ru/8.1/data/ui")
        || name.is_empty()
        || n.attribute("t") != Some("false")
        || own != 2
    {
        return Err(unobserved(format!(
            "a picture {r} not of the library in a call"
        )));
    }
    let library = ex.global_property("БиблиотекаКартинок").map_err(code)?;
    ex.get_member(&library, name).map_err(code)
}

fn is_omitted(n: Node) -> bool {
    !is_nil(n) && xsi_type(n).is_none() && !n.has_children()
}

fn param_arg(ex: &mut Execution, n: Node) -> Result<Arg, QueryError> {
    if is_omitted(n) {
        return Ok(Arg::Omitted);
    }
    Ok(Arg::Place(Place::temp(param_value(ex, n)?)))
}

fn array_param(ex: &mut Execution, n: Node, depth: usize) -> Result<Value, QueryError> {
    if depth > RET_DEPTH {
        return Err(unobserved("a parameter array nested this deep"));
    }
    let mut items = Vec::new();
    for c in n.children().filter(|c| c.is_element()) {
        if c.tag_name().name() != "Value" {
            return Err(QueryError::Request(format!(
                "an element {} in an array parameter",
                c.tag_name().name()
            )));
        }
        items.push(collection_value(ex, c, depth)?);
    }
    Ok(bsl_stdlib::new_array(items))
}

fn collection_value(ex: &mut Execution, c: Node, depth: usize) -> Result<Value, QueryError> {
    if is_nil(c) {
        return Ok(Value::Undefined);
    }
    Ok(match xsi_type(c).as_deref() {
        None => Value::from(text_of(c).as_str()),
        Some("v8:Null") => Value::Null,
        Some("v8:UUID") => xml_value(ex, "УникальныйИдентификатор", &text_of(c))?,
        Some("v8:Array") => array_param(ex, c, depth + 1)?,
        Some("v8:Structure") => structure_param(ex, c, depth + 1)?,
        Some(
            t @ ("v8:FixedArray" | "v8:FixedStructure" | "v8:Map" | "v8:FixedMap" | "v8:Type"),
        ) => platform_collection(ex, c, t, depth + 1)?,
        Some(_) => param_value(ex, c)?,
    })
}

fn platform_collection(
    ex: &mut Execution,
    n: Node,
    t: &str,
    depth: usize,
) -> Result<Value, QueryError> {
    if depth > RET_DEPTH {
        return Err(unobserved("a collection nested this deep in a call"));
    }
    let fixed = |ex: &mut Execution, name: &str, v: Value| {
        ex.construct_by_name(name, &mut [Arg::Val(v)]).map_err(code)
    };
    Ok(match t {
        "v8:FixedArray" => {
            let a = array_param(ex, n, depth)?;
            fixed(ex, "ФиксированныйМассив", a)?
        }
        "v8:FixedStructure" => {
            let s = structure_param(ex, n, depth)?;
            fixed(ex, "ФиксированнаяСтруктура", s)?
        }
        "v8:Type" => {
            let text = text_of(n);
            let text = text.trim();
            let (uri, name) = match text.strip_prefix('{').and_then(|r| r.split_once('}')) {
                Some((uri, name)) => (uri.to_string(), name.to_string()),
                None => match text.split_once(':') {
                    Some((prefix, name)) => (
                        n.lookup_namespace_uri(Some(prefix))
                            .unwrap_or_default()
                            .to_string(),
                        name.to_string(),
                    ),
                    None => (String::new(), text.to_string()),
                },
            };
            let lookup = if uri == "http://v8.1c.ru/8.1/data/enterprise/current-config" {
                ""
            } else {
                uri.as_str()
            };
            let found = ex
                .call_global(
                    "ИзXMLТипа",
                    &mut [
                        Arg::Val(Value::from(name.as_str())),
                        Arg::Val(Value::from(lookup)),
                    ],
                )
                .map_err(code)?;
            if !matches!(found, Value::Undefined) {
                return Ok(found);
            }
            named_type(ex, &uri, &name)
                .ok_or_else(|| unobserved(format!("the type {{{uri}}}{name} in a call")))?
        }
        _ => {
            let map = ex
                .construct_by_name("Соответствие", &mut [])
                .map_err(code)?;
            for p in n.children().filter(|c| c.is_element()) {
                if p.tag_name().name() != "pair" {
                    return Err(QueryError::Request(format!(
                        "an element {} in a map",
                        p.tag_name().name()
                    )));
                }
                let part = |name: &str| {
                    p.children()
                        .find(|c| c.is_element() && c.tag_name().name() == name)
                };
                let key = match part("Key") {
                    Some(k) => collection_value(ex, k, depth)?,
                    None => Value::Undefined,
                };
                let value = match part("Value") {
                    Some(v) => collection_value(ex, v, depth)?,
                    None => Value::Undefined,
                };
                ex.call_method(
                    &map,
                    "Вставить",
                    &mut [Arg::Val(key), Arg::Val(value)],
                    false,
                )
                .map_err(code)?;
            }
            if t == "v8:FixedMap" {
                fixed(ex, "ФиксированноеСоответствие", map)?
            } else {
                map
            }
        }
    })
}

fn named_type(ex: &mut Execution, uri: &str, name: &str) -> Option<Value> {
    let mut xml = String::from("<d xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:q=\"");
    escape(uri, &mut xml);
    xml.push_str("\"><v8:Type>q:");
    escape(name, &mut xml);
    xml.push_str("</v8:Type></d>");
    let doc = xml_tree::parse(&xml).ok()?;
    let d = read_xdto_node(ex, doc.root_element(), "v8:TypeDescription", "a type").ok()?;
    let types = ex.call_method(&d, "Типы", &mut [], true).ok()?;
    match bsl_stdlib::array_items(&types)?.as_slice() {
        [t @ Value::Type(_)] => Some(t.clone()),
        _ => None,
    }
}

fn structure_param(ex: &mut Execution, n: Node, depth: usize) -> Result<Value, QueryError> {
    if depth > RET_DEPTH {
        return Err(unobserved("a parameter structure nested this deep"));
    }
    let mut fields: Vec<(String, Value)> = Vec::new();
    for p in n.children().filter(|c| c.is_element()) {
        if p.tag_name().name() != "Property" {
            return Err(QueryError::Request(format!(
                "an element {} in a structure parameter",
                p.tag_name().name()
            )));
        }
        let Some(name) = p.attribute("name").filter(|k| is_name(k)) else {
            return Ok(bsl_stdlib::new_structure(Vec::new()));
        };
        let v = match p
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "Value")
        {
            Some(c) => collection_value(ex, c, depth)?,
            None => Value::Undefined,
        };
        fields.push((name.to_string(), v));
    }
    Ok(bsl_stdlib::new_structure(
        fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect(),
    ))
}

fn is_name(k: &str) -> bool {
    let mut c = k.chars();
    c.next().is_some_and(|f| f.is_alphabetic() || f == '_')
        && c.all(|x| x.is_alphanumeric() || x == '_')
}

fn config_type(ex: &mut Execution, xsi: &str) -> Result<Option<Value>, QueryError> {
    let Some(name) = xsi.strip_prefix("cfg:") else {
        return Ok(None);
    };
    let t = ex
        .call_global(
            "ИзXMLТипа",
            &mut [Arg::Val(Value::from(name)), Arg::Val(Value::from(""))],
        )
        .map_err(code)?;
    Ok((!matches!(t, Value::Undefined)).then_some(t))
}

pub(crate) fn config_xml_type(ex: &mut Execution, v: &Value) -> Result<Option<String>, QueryError> {
    let t = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .map_err(code)?;
    if matches!(t, Value::Undefined) {
        return Ok(None);
    }
    let uri = ex.get_member(&t, "URIПространстваИмен").map_err(code)?;
    let name = ex.get_member(&t, "ИмяТипа").map_err(code)?;
    match (uri, name) {
        (Value::String(u), Value::String(n)) if u.is_empty() => {
            Ok(Some(format!("cfg:{}", n.to_string_lossy())))
        }
        _ => Ok(None),
    }
}

fn write_ret(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
    depth: usize,
) -> Result<(), QueryError> {
    if matches!(v, Value::Undefined) {
        return Ok(());
    }
    write_typed(out, ex, cfg, "m:ret", v, depth)
}

const RET_DEPTH: usize = 64;

pub(super) fn write_typed(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    tag: &str,
    v: &Value,
    depth: usize,
) -> Result<(), QueryError> {
    write_typed_in(out, ex, Some(cfg), tag, v, depth)
}

pub(super) fn write_typed_data(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    depth: usize,
) -> Result<(), QueryError> {
    write_typed_in(out, ex, None, "uo:v", v, depth)
}

fn write_typed_in(
    out: &mut String,
    ex: &mut Execution,
    cfg: Option<&Configuration>,
    tag: &str,
    v: &Value,
    depth: usize,
) -> Result<(), QueryError> {
    if depth > RET_DEPTH {
        return Err(unobserved("a return value nested this deep"));
    }
    if let Some(raw) = super::unread::element(v, tag) {
        if !tag.starts_with("v8:") {
            return Err(unobserved("a value of the client that was not read"));
        }
        out.push_str(&raw);
        return Ok(());
    }
    match v {
        Value::Undefined => {
            open(out, tag, &[("xsi:nil", "true")], true);
            return Ok(());
        }
        Value::Null => {
            open(out, tag, &[("xsi:type", "v8:Null")], true);
            return Ok(());
        }
        _ => {}
    }
    if let Some(info) = bsl_vm::error_info_of(v) {
        let xml = appobj::raised::value_in_call(ex, &info);
        open(
            out,
            tag,
            &[
                (
                    "xmlns:lfexc",
                    "http://v8.1c.ru/8.2/managed-application/logformexception",
                ),
                ("xsi:type", "lfexc:BSLExceptionValue"),
            ],
            false,
        );
        out.push_str(&xml);
        out.push_str(&format!("</{tag}>"));
        return Ok(());
    }
    if let Some(items) = bsl_stdlib::array_items(v) {
        let ty = if bsl_stdlib::is_fixed_array(v) {
            "v8:FixedArray"
        } else {
            "v8:Array"
        };
        open(out, tag, &[("xsi:type", ty)], items.is_empty());
        if !items.is_empty() {
            for x in &items {
                write_typed_in(out, ex, cfg, "v8:Value", x, depth + 1)?;
            }
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        let ty = if bsl_stdlib::is_fixed_structure(v) {
            "v8:FixedStructure"
        } else {
            "v8:Structure"
        };
        open(out, tag, &[("xsi:type", ty)], fields.is_empty());
        if !fields.is_empty() {
            for (k, x) in &fields {
                open(out, "v8:Property", &[("name", k)], false);
                write_typed_in(out, ex, cfg, "v8:Value", x, depth + 2)?;
                out.push_str("</v8:Property>");
            }
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    if let Some(pairs) = bsl_stdlib::map_pairs(v) {
        let ty = if bsl_stdlib::is_fixed_map(v) {
            "v8:FixedMap"
        } else {
            "v8:Map"
        };
        open(out, tag, &[("xsi:type", ty)], pairs.is_empty());
        if !pairs.is_empty() {
            for (k, x) in &pairs {
                out.push_str("<v8:pair>");
                write_typed_in(out, ex, cfg, "v8:Key", k, depth + 2)?;
                write_typed_in(out, ex, cfg, "v8:Value", x, depth + 2)?;
                out.push_str("</v8:pair>");
            }
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    if v.type_id() == crate::names::type_id("СписокЗначений") {
        let mut inner = String::new();
        super::query::write_xdto(&mut inner, ex, v)?;
        let body = inner
            .strip_prefix("<uo:v>")
            .and_then(|s| s.strip_suffix("</uo:v>"))
            .unwrap_or("");
        open(
            out,
            tag,
            &[("xsi:type", "v8:ValueListType")],
            body.is_empty(),
        );
        if !body.is_empty() {
            out.push_str(body);
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    if sheet_doc::is_document(v) {
        let xml = match tag {
            "m:ret" => sheet_doc::to_call_xml(ex, v),
            "m:param" => sheet_doc::to_call_param_xml(ex, v),
            _ => {
                return Err(unobserved(
                    "a spreadsheet document inside a value of a server call",
                ));
            }
        };
        let xml = xml
            .map_err(code)?
            .ok_or_else(|| unobserved("a spreadsheet document of another kind"))?;
        out.push_str(&xml);
        return Ok(());
    }
    if super::query::is_of(v, "Картинка")
        && let Some(cfg) = cfg
        && let Ok(name) = library_picture(ex, cfg, v)
    {
        let p = format!("d{depth}p1");
        open(
            out,
            tag,
            &[
                (&format!("xmlns:{p}"), "http://v8.1c.ru/8.1/data/ui"),
                ("xsi:type", &format!("{p}:Picture")),
                ("t", "false"),
                ("ref", &format!("{p}:{name}")),
            ],
            true,
        );
        return Ok(());
    }
    if super::query::is_of(v, "Картинка") {
        let mut xml = String::new();
        super::query::write_platform_value(
            &mut xml,
            ex,
            v,
            yellowcode_core::remote::planner::REQUEST_PREFIXES,
            depth,
        )?;
        if !xml.contains(" ref=\"") && !xml.ends_with(" t=\"false\"/>") {
            return Err(unobserved(
                "a return value (Картинка): not a picture of the library",
            ));
        }
    }
    if let Some(bytes) = bsl_stdlib::values::binary_data_bytes(v) {
        let text = super::dlist::base64_lines(bytes);
        open(
            out,
            tag,
            &[("xsi:type", "xs:base64Binary")],
            text.is_empty(),
        );
        if !text.is_empty() {
            escape(&text, out);
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    let dcs = dcs_objects::id_text(v)
        .map(|t| ("ID", t))
        .or_else(|| dcs_objects::field_path(v).map(|t| ("Field", t)));
    if let Some((local, text)) = dcs {
        let ty = format!("dcscor:{local}");
        open(
            out,
            tag,
            &[
                (
                    "xmlns:dcscor",
                    "http://v8.1c.ru/8.1/data-composition-system/core",
                ),
                ("xsi:type", &ty),
            ],
            text.is_empty(),
        );
        if !text.is_empty() {
            escape(&text, out);
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    if let Some(name) = page_orientation(v) {
        open(
            out,
            tag,
            &[
                ("xmlns:mxl", "http://v8.1c.ru/8.2/data/spreadsheet"),
                ("xsi:type", "mxl:PageOrientation"),
            ],
            false,
        );
        out.push_str(&name);
        out.push_str(&format!("</{tag}>"));
        return Ok(());
    }
    if crate::data::applied_name(ex, v).is_some_and(|n| n.starts_with("РегистрСведенийКлючЗаписи."))
        && let Some((ty, fields)) = message_reference(ex, v)
    {
        open(out, tag, &[("xsi:type", &ty)], fields.is_empty());
        if !fields.is_empty() {
            out.push_str(&fields);
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    let is_storage = platform_catalog::catalog()
        .find_type("ValueStorage")
        .is_some_and(|t| v.type_id() == bsl_vm::TypeId::of_catalog(t));
    let ty = match v {
        Value::String(_) => "xs:string".to_string(),
        Value::Number(_) => "xs:decimal".to_string(),
        Value::Bool(_) => "xs:boolean".to_string(),
        Value::Date(_) => "xs:dateTime".to_string(),
        _ if bsl_stdlib::values::uuid_bytes(v).is_some() => "v8:UUID".to_string(),
        _ if is_storage => "v8:ValueStorage".to_string(),
        _ => match config_xml_type(ex, v)? {
            Some(ty) => ty,
            None => {
                let mut xml = String::new();
                super::query::write_platform_value(
                    &mut xml,
                    ex,
                    v,
                    yellowcode_core::remote::planner::REQUEST_PREFIXES,
                    depth,
                )?;
                let body = xml
                    .strip_prefix("<uo:v")
                    .ok_or_else(|| unobserved("a return value of a call of this type"))?;
                match body.strip_suffix("</uo:v>") {
                    Some(b) => out.push_str(&format!("<{tag}{b}</{tag}>")),
                    None => out.push_str(&format!("<{tag}{body}")),
                }
                return Ok(());
            }
        },
    };
    let t = value_text(ex, v)?.unwrap_or_default();
    open(out, tag, &[("xsi:type", &ty)], t.is_empty());
    if !t.is_empty() {
        escape(&t, out);
        out.push_str(&format!("</{tag}>"));
    }
    Ok(())
}

fn library_picture(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
) -> Result<String, QueryError> {
    let refuse = |what: &str| unobserved(format!("a return value (Картинка): {what}"));
    let text = match ex
        .call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])
        .map_err(|e| refuse(&crate::proto::exc_text(&e)))?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => return Err(refuse("no internal text")),
    };
    let flat: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let guid = flat
        .split_once("{4,1,{0,")
        .and_then(|(_, r)| r.split_once('}'))
        .map(|(g, _)| g.trim().to_lowercase())
        .ok_or_else(|| refuse("not a picture of the library"))?;
    cfg.of_kind(MdKind::CommonPicture)
        .find(|o| o.id.to_string() == guid)
        .map(|o| o.name.clone())
        .ok_or_else(|| refuse(&format!("no common picture {guid}")))
}

fn write_params(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    prm: Node,
    args: &[Arg],
    by_val: Option<&[bool]>,
    depth: usize,
) -> Result<(), QueryError> {
    for (k, p) in prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
        .enumerate()
    {
        if by_val.is_some_and(|b| b.get(k).copied().unwrap_or(false)) {
            out.push_str("<m:param/>");
            continue;
        }
        if is_omitted(p)
            && let Some(Arg::Place(pl)) = args.get(k)
        {
            let after = pl.temp_value().unwrap_or(Value::Undefined);
            write_typed(out, ex, cfg, "m:param", &after, depth)?;
            continue;
        }
        let ty = xsi_type(p).unwrap_or_default();
        let ty = &*ty;
        if ty == "v8:Array" || ty == "v8:Structure" {
            let v = match args.get(k) {
                Some(Arg::Place(pl)) => pl.temp_value().unwrap_or(Value::Undefined),
                Some(Arg::Val(v)) => v.clone(),
                _ => Value::Undefined,
            };
            write_typed(out, ex, cfg, "m:param", &v, depth)?;
            continue;
        }
        if ty == "v8:Map" {
            let after = match args.get(k) {
                Some(Arg::Place(pl)) => pl.temp_value().unwrap_or(Value::Undefined),
                Some(Arg::Val(v)) => v.clone(),
                _ => Value::Undefined,
            };
            let given = param_value(ex, p)?;
            let (mut a, mut b) = (String::new(), String::new());
            write_typed(&mut a, ex, cfg, "m:param", &given, depth)?;
            write_typed(&mut b, ex, cfg, "m:param", &after, depth)?;
            if a != b {
                out.push_str(&b);
                continue;
            }
            out.push_str("<m:param/>");
            continue;
        }
        if ty.starts_with("cfg:InformationRegisterRecordKey.") {
            out.push_str(verbatim(p));
            continue;
        }
        let platform = !(ty.is_empty()
            || is_nil(p)
            || ty.starts_with("xs:")
            || ty.starts_with("cfg:")
            || matches!(ty, "v8:UUID" | "v8:Null" | "v8:ValueListType"));
        if platform {
            let after = match args.get(k) {
                Some(Arg::Place(pl)) => pl.temp_value().unwrap_or(Value::Undefined),
                Some(Arg::Val(v)) => v.clone(),
                _ => Value::Undefined,
            };
            write_typed(out, ex, cfg, "m:param", &after, depth)?;
            continue;
        }
        if let Some(Arg::Place(pl)) = args.get(k)
            && let Some(after) = pl.temp_value()
            && param_value(ex, p)
                .ok()
                .is_some_and(|given| !bsl_vm::ops::equal(&given, &after))
        {
            write_typed(out, ex, cfg, "m:param", &after, depth)?;
            continue;
        }
        let mut a: Vec<(&str, &str)> = Vec::new();
        if !ty.is_empty() {
            a.push(("xsi:type", ty));
        }
        if is_nil(p) {
            a.push(("xsi:nil", "true"));
        }
        leaf(out, "m:param", &a, p.text().unwrap_or(""));
    }
    Ok(())
}

pub(crate) const REQUEST_NS: &str = "xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

fn parse(body: &[u8]) -> Result<String, QueryError> {
    Ok(std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}')
        .to_string())
}

pub(crate) fn call_fid(body: &[u8]) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    Ok(child(r, "fid")
        .map(text_of)
        .or_else(|| r.attribute("fid").map(str::to_string))
        .unwrap_or_default()
        .to_lowercase())
}

const ITEM_PROPS: &[(&str, &str)] = &[
    ("Видимость", "visible"),
    ("Доступность", "enabled"),
    ("ТолькоПросмотр", "readOnly"),
    ("Пометка", "check"),
    ("Заголовок", ""),
    ("Гиперссылка", "hyper"),
];

fn carried(p: &str, kind: &ItemKind) -> bool {
    p != "Гиперссылка" || matches!(kind, ItemKind::LabelField | ItemKind::LabelDecoration)
}

fn item_tag(kind: &ItemKind) -> Option<(&'static str, Option<&'static str>)> {
    use ItemKind as K;
    Some(match kind {
        K::UsualGroup
        | K::Pages
        | K::Page
        | K::ColumnGroup
        | K::ButtonGroup
        | K::CommandBar
        | K::Popup => ("lf:group", None),
        K::InputField => ("lf:field", Some("lf:inputData")),
        K::LabelField => ("lf:field", Some("lf:textData")),
        K::CheckBoxField => ("lf:field", Some("lf:checkData")),
        K::PictureField => ("lf:field", Some("lf:imageData")),
        K::RadioButtonField => ("lf:field", Some("lf:radioData")),
        K::Table => ("lf:table", None),
        K::LabelDecoration => ("lf:decoration", Some("lf:textData")),
        K::PictureDecoration => ("lf:decoration", Some("lf:pictureData")),
        K::Button => ("lf:button", None),
        _ => return None,
    })
}

fn opening_tag(kind: &ItemKind) -> Option<(&'static str, Option<&'static str>)> {
    item_tag(kind).or_else(|| {
        let data = match kind {
            ItemKind::SpreadSheetDocumentField => "lf:spereadsheetData",
            ItemKind::Stub(k) => match k.as_str() {
                "HTMLDocumentField" => "lf:htmlData",
                "TextDocumentField" => "lf:textDocData",
                "FormattedDocumentField" => "lf:formattedDocData",
                _ => return None,
            },
            _ => return None,
        };
        Some(("lf:field", Some(data)))
    })
}

fn opening_attr(tag: &str, attr: &str) -> bool {
    matches!(
        (tag, attr),
        ("lf:table", "enabled") | ("lf:decoration", "enabled")
    )
}

fn observed_attr(tag: &str, attr: &str) -> bool {
    match tag {
        "lf:field" => matches!(attr, "visible" | "enabled" | "readOnly"),
        "lf:button" => matches!(attr, "visible" | "enabled" | "check"),
        "lf:group" => matches!(attr, "visible" | "enabled" | "readOnly"),
        "lf:table" => matches!(attr, "visible" | "readOnly"),
        _ => false,
    }
}

pub(crate) fn flat_items(items: &[Item], out: &mut Vec<(i32, String, ItemKind)>) {
    for i in items {
        if i.id > 0 {
            out.push((i.id, i.name.clone(), i.kind.clone()));
        }
        flat_items(&i.children, out);
        flat_items(&i.parts, out);
    }
}

pub(crate) fn items_of(o: &Opened) -> Option<&ItemsObject> {
    o.form
        .form
        .items()
        .as_object()?
        .as_any()
        .downcast_ref::<ItemsObject>()
}

fn seed_states(
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    r: Node,
) -> Vec<(i32, std::rc::Rc<crate::state_presentation::StateObject>)> {
    let mut out = Vec::new();
    let Some(all) = items_of(o) else { return out };
    let dd = child(r, "dd");
    for (id, name, kind) in flat {
        if *kind != ItemKind::SpreadSheetDocumentField {
            continue;
        }
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let key = id.to_string();
        let shs = dd
            .and_then(|d| {
                d.children()
                    .find(|f| f.tag_name().name() == "f" && f.attribute("id") == Some(key.as_str()))
            })
            .and_then(|f| f.children().find(|c| c.tag_name().name() == "shs"));
        match crate::state_presentation::StateObject::from_client(shs) {
            Ok(st) => {
                let st = std::rc::Rc::new(st);
                it.set_state(Some(Value::Object(st.clone())));
                out.push((*id, st));
            }
            Err(_) => it.set_state(None),
        }
    }
    out
}

fn states_differ(a: &[(i32, &'static str, Value)], b: &[(i32, &'static str, Value)]) -> bool {
    a.len() != b.len()
        || a.iter()
            .zip(b)
            .any(|(x, y)| x.0 != y.0 || x.1 != y.1 || !bsl_vm::ops::equal(&x.2, &y.2))
}

fn made_state(made: &[super::created::MadeItem]) -> Vec<(i32, &'static str, Value)> {
    let mut out = Vec::new();
    for (it, id, kind) in made {
        let Some((tag, _)) = item_tag(kind).filter(|_| *kind != ItemKind::PictureDecoration) else {
            continue;
        };
        for (p, attr) in ITEM_PROPS {
            let given = if attr.is_empty() {
                matches!(tag, "lf:decoration" | "lf:field" | "lf:group" | "lf:button")
            } else {
                observed_attr(tag, attr) || (tag == "lf:decoration" && *attr == "visible")
            };
            if !given {
                continue;
            }
            let v = it.property(p).or(match *p {
                "Видимость" | "Доступность" => Some(Value::Bool(true)),
                "ТолькоПросмотр" | "Пометка" => Some(Value::Bool(false)),
                _ => None,
            });
            if let Some(v) = v {
                out.push((*id, *p, v));
            }
        }
    }
    out
}

pub(crate) fn item_state(
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
) -> Vec<(i32, &'static str, Value)> {
    let mut out = Vec::new();
    let Some(all) = items_of(o) else { return out };
    for (id, name, kind) in flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        for (p, _) in ITEM_PROPS {
            if !carried(p, kind) {
                continue;
            }
            let v = it
                .property(p)
                .or_else(|| (*p == "ТолькоПросмотр").then_some(Value::Bool(false)));
            if let Some(v) = v {
                out.push((*id, *p, v));
            }
        }
    }
    out
}

pub(crate) fn opening_choice_lists(
    ex: &mut Execution,
    cfg: &Configuration,
    form: &crate::ServerForm,
    items: &[Item],
) -> Result<super::choice_list::Changes, QueryError> {
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(Default::default());
    };
    let lists = super::choice_list::changed_lists(ex, all, &flat)?;
    super::choice_list::changes(ex, cfg, all, items, &[], &lists)
}

pub(super) fn put_radio_lists(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    elements: &mut String,
) -> Result<(), QueryError> {
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let mut flat = kinds_now(form, items, &flat);
    flat.retain(|(_, _, kind)| *kind == ItemKind::RadioButtonField);
    let made = form.form.items();
    let Some(all) = made
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(());
    };
    let lists = super::choice_list::changed_lists(ex, all, &flat)?;
    super::choice_list::put_radio_lists(elements, &lists);
    for (_, name, _) in &flat {
        let described = items_named(items, name)
            .and_then(|i| i.props.title.as_ref())
            .and_then(|t| t.any())
            .unwrap_or("");
        let Some(now) = all.by_name(name).and_then(|i| i.property("Заголовок")) else {
            continue;
        };
        let (now, _) = title_of(ex, &now)?;
        if now != described {
            if now.is_empty() {
                return Err(unobserved(format!(
                    "the layout of the radio buttons {name} whose title the code emptied"
                )));
            }
            super::choice_list::put_title(elements, name, &now);
        }
    }
    Ok(())
}

pub(super) fn empty_radio_buttons(form: &crate::ServerForm, items: &[Item]) -> Vec<String> {
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let made = form.form.items();
    let Some(all) = made
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Vec::new();
    };
    kinds_now(form, items, &flat)
        .into_iter()
        .filter(|(_, _, kind)| *kind == ItemKind::RadioButtonField)
        .filter(|(_, name, _)| {
            all.by_name(name).is_some_and(|i| {
                i.property("СписокВыбора")
                    .and_then(|list| bsl_stdlib::value_list_items(&list))
                    .map_or(!i.has_described_choices(), |values| values.is_empty())
            })
        })
        .map(|(_, name, _)| name)
        .collect()
}

const SELECTED_ROWS: &str = "ВыделенныеСтроки";

fn apply_selected(
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    r: Node,
) -> Result<Vec<(String, Vec<String>)>, QueryError> {
    let Some(all) = items_of(o) else {
        return Ok(Vec::new());
    };
    let given: Vec<(i32, Node)> = child(r, "dd")
        .into_iter()
        .flat_map(|dd| dd.children())
        .filter(|c| c.is_element() && c.tag_name().name() == "t")
        .filter_map(|t| Some((t.attribute("id")?.parse().ok()?, t)))
        .collect();
    let mut out = Vec::new();
    for (id, name, kind) in flat {
        if !matches!(kind, ItemKind::Table) {
            continue;
        }
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let mut rows = Vec::new();
        let mut unread = None;
        if let Some(srs) = given
            .iter()
            .find(|(i, _)| i == id)
            .and_then(|(_, t)| child(*t, "srs"))
        {
            for v in srs.children().filter(|c| c.is_element()) {
                let ty = v
                    .attributes()
                    .find(|a| a.name() == "type")
                    .map(|a| a.value())
                    .unwrap_or("");
                match (ty == "xs:decimal")
                    .then(|| bsl_prim::Number::parse(text_of(v).trim()))
                    .flatten()
                {
                    Some(n) => rows.push(Value::Number(n)),
                    None => unread = Some(format!("a selected row of the type {ty}")),
                }
            }
        }
        if let Some(what) = unread {
            let mark = format!("{}{what}", crate::items::UNREAD_ROWS);
            it.put(SELECTED_ROWS, Value::from(mark.as_str()));
            continue;
        }
        let shown = rows.iter().map(number_text).collect();
        it.put(SELECTED_ROWS, bsl_stdlib::collections::new_array(rows));
        out.push((name.clone(), shown));
    }
    Ok(out)
}

pub(crate) use crate::items::CURRENT_ROW;

fn apply_current(
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    r: Node,
) -> Vec<(i32, String, Option<String>)> {
    let Some(all) = items_of(o) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (id, name, kind) in flat {
        if !matches!(kind, ItemKind::Table) || o.lists.iter().any(|l| l.table == *id) {
            continue;
        }
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let given = match current_row_of(r, *id) {
            None => Some(Value::Undefined),
            Some((ty, text)) if ty == "xs:decimal" => {
                bsl_prim::Number::parse(text.trim()).map(Value::Number)
            }
            Some(_) => None,
        };
        if let Some(v) = given {
            let shown = match &v {
                Value::Undefined => None,
                n => Some(number_text(n)),
            };
            it.put(CURRENT_ROW, v);
            out.push((*id, name.clone(), shown));
        } else {
            it.put(CURRENT_ROW, crate::items::unread_current_row());
        }
    }
    out
}

type GivenRow = (&'static str, String);

fn changed_current(
    cfg: &Configuration,
    o: &Opened,
    given: &[(i32, String, Option<String>)],
) -> Result<Vec<(i32, Option<GivenRow>)>, QueryError> {
    let Some(all) = items_of(o) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (id, name, was) in given {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let now = match it.property(CURRENT_ROW) {
            None | Some(Value::Undefined) => None,
            Some(v @ Value::Number(_)) => Some(("xs:decimal", number_text(&v))),
            Some(Value::String(s)) => Some(("xs:string", s.to_string_lossy())),
            Some(Value::Bool(b)) => Some(("xs:boolean", b.to_string())),
            Some(_) => {
                return Err(unobserved(format!(
                    "{CURRENT_ROW} of the table {name} set to a value not a number, a string or a boolean by the server code"
                )));
            }
        };
        let same = match (&now, was) {
            (None, None) => true,
            (Some((ty, text)), Some(was)) => *ty == "xs:decimal" && text == was,
            _ => false,
        };
        if same {
            continue;
        }
        if super::generated::is_version_85(cfg) {
            return Err(unobserved(format!(
                "{CURRENT_ROW} of the table {name} set by the server code in the interface 8.5"
            )));
        }
        let rows = match &now {
            Some(_) => vec![it.property(CURRENT_ROW).unwrap_or_default()],
            None => Vec::new(),
        };
        it.put(SELECTED_ROWS, bsl_stdlib::collections::new_array(rows));
        out.push((*id, now));
    }
    Ok(out)
}

fn with_current_row(dd: &str, id: i32, row: Option<&GivenRow>) -> Result<String, QueryError> {
    let open_t = format!("<t id=\"{id}\">");
    let Some(a) = dd.find(&open_t) else {
        return Err(unobserved(format!(
            "{CURRENT_ROW} set by the server code of a table without its part in the request ({id})"
        )));
    };
    let body_at = a + open_t.len();
    let Some(end) = dd[body_at..].find("</t>").map(|e| body_at + e) else {
        return Ok(dd.to_string());
    };
    let mut body = dd[body_at..end].to_string();
    for (o, c) in [("<cr ", "</cr>"), ("<srs>", "</srs>")] {
        if let Some(x) = body.find(o)
            && let Some(y) = body[x..].find(c).map(|y| x + y + c.len())
        {
            body.replace_range(x..y, "");
        }
    }
    if let Some((ty, text)) = row {
        let mut n = String::new();
        escape(text, &mut n);
        let srs = format!("<srs><v8:Value xsi:type=\"{ty}\">{n}</v8:Value></srs>");
        let after_cf = body.find("</cf>").map(|k| k + "</cf>".len()).unwrap_or(0);
        body.insert_str(after_cf, &srs);
        body.insert_str(0, &format!("<cr xsi:type=\"{ty}\">{n}</cr>"));
    }
    Ok(format!("{}{body}{}", &dd[..body_at], &dd[end..]))
}

fn check_selected(o: &Opened, selected: &[(String, Vec<String>)]) -> Result<(), QueryError> {
    let Some(all) = items_of(o) else {
        return Ok(());
    };
    for (name, given) in selected {
        let now = all
            .by_name(name)
            .and_then(|it| it.property(SELECTED_ROWS))
            .and_then(|v| bsl_stdlib::collections::array_items(&v))
            .unwrap_or_default();
        let now: Vec<String> = now.iter().map(number_text).collect();
        if &now != given {
            return Err(unobserved(format!(
                "{SELECTED_ROWS} of the table {name} changed by the server code"
            )));
        }
    }
    Ok(())
}

fn number_text(v: &Value) -> String {
    match v {
        Value::Number(n) => n.to_string(),
        _ => "<not a number>".to_string(),
    }
}

fn main_lock_mode_only(e: Node) -> bool {
    let kids: Vec<_> = e.children().filter(|c| c.is_element()).collect();
    let [main] = kids.as_slice() else {
        return false;
    };
    main.tag_name().name() == "main"
        && main.children().all(|c| !c.is_element())
        && main.attributes().len() == 1
        && main.attribute("lockMode").is_some()
}

fn main_read_only(e: Node) -> Option<bool> {
    let kids: Vec<_> = e.children().filter(|c| c.is_element()).collect();
    let [main] = kids.as_slice() else {
        return None;
    };
    let alone = main.tag_name().name() == "main"
        && main.children().all(|c| !c.is_element())
        && main.attributes().len() == 1;
    match main.attribute("readOnly").filter(|_| alone)? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn main_title_only(e: Node) -> Option<String> {
    let kids: Vec<_> = e.children().filter(|c| c.is_element()).collect();
    let [main] = kids.as_slice() else {
        return None;
    };
    if main.tag_name().name() != "main" || main.attributes().len() != 0 {
        return None;
    }
    let parts: Vec<_> = main.children().filter(|c| c.is_element()).collect();
    let [title] = parts.as_slice() else {
        return None;
    };
    (title.tag_name().name() == "title").then(|| {
        child(*title, "str")
            .map(text_of)
            .unwrap_or_else(|| text_of(*title))
    })
}

const STANDARD_MARK: &str = "<lf:elemcs type=\"3\" id=\"0\"><lf:main><lf:addProps><lf:prop><lf:id>16</lf:id>\
<lf:val xsi:type=\"xs:boolean\">true</lf:val></lf:prop></lf:addProps></lf:main></lf:elemcs>";

const GENERATED: &str = "<lf:elemcs type=\"3\" id=\"0\"><lf:main><lf:addProps><lf:prop><lf:id>16</lf:id>\
<lf:val xsi:type=\"xs:boolean\">false</lf:val></lf:prop></lf:addProps></lf:main></lf:elemcs>";

fn main_add_props(e: Node) -> Option<Vec<(String, String)>> {
    let main = e
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "main")?;
    let kids: Vec<_> = main.children().filter(|c| c.is_element()).collect();
    let [props] = kids.as_slice() else {
        return None;
    };
    if props.tag_name().name() != "addProps" {
        return None;
    }
    let mut out = Vec::new();
    for p in props.children().filter(|c| c.is_element()) {
        let id = child(p, "id").map(text_of)?;
        let val = child(p, "val").map(text_of).unwrap_or_default();
        out.push((id, val));
    }
    Some(out)
}

fn apply_main_report_props(o: &Opened, e: Node, variant: bool) -> Option<bool> {
    let props = main_add_props(e)?;
    if props.is_empty() {
        return None;
    }
    let all_known = props
        .iter()
        .all(|(id, _)| matches!(id.as_str(), "14" | "15" | "16") || (variant && id == "13"));
    if !all_known {
        return None;
    }
    let mut generating = false;
    let mut state = o.form.form.report_state();
    for (id, val) in props {
        match id.as_str() {
            "14" => {
                if let Some(r) = state.as_mut() {
                    r.variant_modified = val == "true";
                }
            }
            "16" => {
                if val == "true" {
                    generating = true;
                }
                if let Some(r) = state.as_mut() {
                    r.user_settings_modified = val == "true";
                }
            }
            "15" => {
                if let Some(r) = state.as_mut() {
                    r.user_settings_key = Value::from(val.as_str());
                }
            }
            "13" => {}
            _ => {}
        }
    }
    Some(generating)
}

const LOOKS: &[(&str, &str)] = &[
    ("pic", "Картинка"),
    ("txtClr", "ЦветТекста"),
    ("bkClr", "ЦветФона"),
    ("fnt", "Шрифт"),
];

fn look_of(ex: &mut Execution, n: Node) -> Option<Result<(&'static str, Value), QueryError>> {
    let (tag, property) = LOOKS.iter().find(|(tag, _)| *tag == n.tag_name().name())?;
    let what = "the look of an item";
    let v = match *tag {
        "pic" if n.attribute("ref").is_some() => read_library_picture(ex, n),
        "pic" if n.attributes().all(|a| a.name() == "t") && !n.has_children() => {
            ex.construct_by_name("Картинка", &mut []).map_err(code)
        }
        "pic" => Err(unobserved("a picture with data of its own")),
        "fnt" => platform_value(ex, n, "v8ui:Font", what, ""),
        _ => platform_value(ex, n, "v8ui:Color", what, ""),
    };
    Some(v.map(|v| (*property, v)))
}

fn look_refusal(name: &str, e: &QueryError) -> QueryError {
    unobserved(format!(
        "the look of the item {name} set on the client: {}",
        e.told()
    ))
}

#[derive(Default)]
pub(crate) struct ItemChanges {
    pub(crate) generating: bool,
    pub(crate) refused: Option<QueryError>,
}

pub(crate) fn apply_elchs(
    ex: &mut Execution,
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    elchs: Node,
    variant: bool,
) -> Result<ItemChanges, QueryError> {
    let mut generating = false;
    let mut refused: Option<QueryError> = None;
    for e in elchs
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "elemcs")
    {
        if e.attribute("type") == Some("3")
            && e.attribute("id") == Some("0")
            && let Some(g) = apply_main_report_props(o, e, variant)
            && g
        {
            generating = true;
        }
    }
    let Some(all) = items_of(o) else {
        return Ok(ItemChanges {
            generating,
            refused,
        });
    };
    enum Change<'a, 'i> {
        Title(String),
        ReadOnly(bool),
        Item(std::rc::Rc<crate::items::ItemObject>, Node<'a, 'i>),
        RowFilter(std::rc::Rc<crate::items::ItemObject>, Value),
        Look(std::rc::Rc<crate::items::ItemObject>, &'static str, Value),
    }
    let mut changes = Vec::new();
    for e in elchs
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "elemcs")
    {
        if e.attribute("type") != Some("3") {
            refused.get_or_insert_with(|| unobserved("an item added or removed on the client"));
            continue;
        }
        let id: i32 = e.attribute("id").and_then(|v| v.parse().ok()).unwrap_or(-1);
        if id == 0 && (apply_main_report_props(o, e, variant).is_some() || main_lock_mode_only(e)) {
            continue;
        }
        if id == 0 {
            if let Some(on) = main_read_only(e) {
                changes.push(Change::ReadOnly(on));
                continue;
            }
            match main_title_only(e) {
                Some(title) => changes.push(Change::Title(title)),
                None => {
                    refused.get_or_insert_with(|| {
                        unobserved(
                            "a change of the form itself on the client other than its title and ТолькоПросмотр",
                        )
                    });
                }
            }
            continue;
        }
        let name = flat
            .iter()
            .find(|(i, _, _)| *i == id)
            .map(|(_, name, _)| name.clone())
            .or_else(|| super::created::created_name_of(&o.form, &o.spec_items, id, o.created_base))
            .ok_or_else(|| QueryError::Request(format!("elchs: no item {id}")))?;
        let Some(it) = all.by_name(&name) else {
            continue;
        };
        let Some(body) = e.children().find(|c| c.is_element()) else {
            continue;
        };
        for a in body.attributes() {
            if !ITEM_PROPS.iter().any(|(_, p)| *p == a.name()) {
                eprintln!(
                    "yellowcode: the change {} of the item {name} on the client is not kept",
                    a.name()
                );
            }
        }
        for c in body.children().filter(|c| c.is_element()) {
            for l in std::iter::once(c).chain(
                c.children()
                    .filter(|n| n.is_element() && c.tag_name().name().ends_with("Data")),
            ) {
                match look_of(ex, l) {
                    Some(Ok((property, v))) => changes.push(Change::Look(it.clone(), property, v)),
                    Some(Err(e)) if matches!(c.tag_name().name(), "inputData" | "textData") => {
                        eprintln!("yellowcode: {}: not kept", look_refusal(&name, &e).told());
                    }
                    Some(Err(e)) => {
                        refused.get_or_insert_with(|| look_refusal(&name, &e));
                    }
                    None => {}
                }
            }
            match c.tag_name().name() {
                what if LOOKS.iter().any(|(tag, _)| *tag == what) => {}
                "title" => {
                    if child(c, "formatted").and_then(|f| f.text()) == Some("true") {
                        eprintln!(
                            "yellowcode: the formatted title of the item {name} on the client is kept as its text"
                        );
                    }
                }
                "tooltip" if c.children().all(|n| !n.is_element()) => {}
                "inputData" | "textData" => {
                    for what in c.attributes().map(|a| a.name()).chain(
                        c.children()
                            .filter(|n| n.is_element())
                            .map(|n| n.tag_name().name())
                            .filter(|n| !LOOKS.iter().any(|(tag, _)| tag == n)),
                    ) {
                        eprintln!(
                            "yellowcode: the change {}/{what} of the item {name} on the client is not kept",
                            c.tag_name().name()
                        );
                    }
                }
                "addProps" => match row_filter_of(ex, c) {
                    Ok(Some(v)) => changes.push(Change::RowFilter(it.clone(), v)),
                    Ok(None) => {}
                    Err(e) => {
                        refused.get_or_insert(e);
                    }
                },
                "plannerData"
                    if c.children().all(|n| !n.is_element())
                        && c.attributes().all(|a| a.name().ends_with("Hyperlink")) => {}
                "usualData"
                    if c.children().all(|n| !n.is_element())
                        && c.attributes().all(|a| a.name() == "collapsed") =>
                {
                    if let Some(v) = c.attribute("collapsed") {
                        it.set_collapsed_from_client(v == "true");
                    }
                }
                data if data.ends_with("Data")
                    && c.attributes().len() == 0
                    && c.children()
                        .filter(|n| n.is_element())
                        .all(|n| LOOKS.iter().any(|(tag, _)| *tag == n.tag_name().name())) => {}
                other => {
                    refused.get_or_insert_with(|| {
                        unobserved(format!(
                            "the change {other} of the item {name} on the client"
                        ))
                    });
                }
            }
        }
        changes.push(Change::Item(it, body));
    }
    if refused.is_some() {
        return Ok(ItemChanges {
            generating,
            refused,
        });
    }
    for change in changes {
        let (it, body) = match change {
            Change::Title(title) => {
                o.form.form.set_title_from_client(&title);
                continue;
            }
            Change::ReadOnly(on) => {
                o.form.form.set_read_only_known(on);
                continue;
            }
            Change::RowFilter(it, v) => {
                it.set_row_filter_from_client(v);
                continue;
            }
            Change::Look(it, property, v) => {
                it.put(property, v);
                continue;
            }
            Change::Item(it, body) => (it, body),
        };
        for (p, a) in ITEM_PROPS {
            if a.is_empty() {
                continue;
            }
            if let Some(v) = body.attribute(*a) {
                it.put(p, Value::Bool(v == "true"));
            }
        }
        for c in body.children().filter(|c| c.is_element()) {
            let property = match c.tag_name().name() {
                "title" => "Заголовок",
                "tooltip" => "Подсказка",
                _ => continue,
            };
            let t = child(c, "str").map(text_of).unwrap_or_else(|| text_of(c));
            it.put(property, Value::from(t.as_str()));
        }
    }
    Ok(ItemChanges {
        generating,
        refused,
    })
}

fn bool_text(v: &Value) -> &'static str {
    if matches!(v, Value::Bool(true)) {
        "true"
    } else {
        "false"
    }
}

#[allow(clippy::too_many_arguments)]
fn write_elchs(
    out: &mut String,
    ex: &mut Execution,
    opening: bool,
    flat: &[(i32, String, ItemKind)],
    before: &[(i32, &'static str, Value)],
    after: &[(i32, &'static str, Value)],
    lists: &str,
) -> Result<(), QueryError> {
    let mut parts = String::new();
    for (id, p, v) in after {
        let old = before
            .iter()
            .find(|(i, q, _)| i == id && q == p)
            .map(|(_, _, v)| v);
        let same_text = match old {
            Some(o) if *p == "Заголовок" => title_of(ex, o)? == title_of(ex, v)?,
            Some(o) => value_text(ex, o)? == value_text(ex, v)?,
            None => false,
        };
        if same_text {
            continue;
        }
        let Some((_, name, kind)) = flat.iter().find(|(i, _, _)| i == id) else {
            continue;
        };
        let known = if opening {
            opening_tag(kind)
        } else {
            item_tag(kind)
        };
        let (tag, data) = known.ok_or_else(|| {
            unobserved(format!(
                "a change of the item {name} of the kind {kind:?} by a call"
            ))
        })?;
        let attr = ITEM_PROPS
            .iter()
            .find(|(q, _)| q == p)
            .map(|(_, a)| *a)
            .unwrap_or("");
        if *kind == ItemKind::PictureDecoration
            && attr != "enabled"
            && (opening || attr != "visible")
        {
            if opening {
                continue;
            }
            return Err(unobserved(format!(
                "a change of the item {name} of the kind {kind:?} by a call"
            )));
        }
        if attr == "hyper" && tag != "lf:decoration" {
            if data != Some("lf:textData") {
                return Err(unobserved(format!(
                    "the hyperlink of the item {name} changed by a call"
                )));
            }
            parts.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"{id}\"><lf:field><lf:textData hyper=\"{}\"/></lf:field></lf:elemcs>",
                bool_text(v)
            ));
            continue;
        }
        if attr.is_empty() {
            if !matches!(tag, "lf:decoration" | "lf:field" | "lf:group" | "lf:button") {
                return Err(unobserved(format!(
                    "a title of the item {name} changed by a call"
                )));
            }
        } else if !observed_attr(tag, attr)
            && !(opening && opening_attr(tag, attr))
            && !(tag == "lf:decoration" && matches!(attr, "visible" | "enabled" | "hyper"))
        {
            return Err(unobserved(format!(
                "the property {p} of the item {name} changed by a call"
            )));
        }
        parts.push_str(&format!("<lf:elemcs type=\"3\" id=\"{id}\">"));
        let a = [(attr, bool_text(v))];
        let attrs: &[(&str, &str)] = if attr.is_empty() { &[] } else { &a };
        if tag == "lf:decoration" && !attr.is_empty() {
            let current = after
                .iter()
                .chain(before.iter())
                .find(|(i, q, _)| i == id && *q == "Заголовок")
                .map(|(_, _, t)| t.clone());
            let (title, formatted) = match current {
                Some(t) => title_of(ex, &t)?,
                None => (String::new(), false),
            };
            let flag = format!(" {attr}=\"{}\"", bool_text(v));
            let (own, of_data) = if attr == "hyper" {
                ("", flag.as_str())
            } else {
                (flag.as_str(), "")
            };
            parts.push_str(&format!("<lf:decoration{own}>"));
            if !title.is_empty() {
                parts.push_str("<lf:title><lf:str>");
                escape(&title, &mut parts);
                parts.push_str("</lf:str>");
                if formatted {
                    parts.push_str("<lf:formatted>true</lf:formatted>");
                }
                parts.push_str("</lf:title>");
            }
            let data = data.unwrap_or("lf:textData");
            parts.push_str(&format!("<{data}{of_data}/></lf:decoration>"));
        } else if tag == "lf:decoration" {
            let (t, formatted) = title_of(ex, v)?;
            parts.push_str("<lf:decoration>");
            if t.is_empty() {
                parts.push_str("<lf:title/>");
            } else {
                parts.push_str("<lf:title><lf:str>");
                escape(&t, &mut parts);
                parts.push_str("</lf:str>");
                if formatted {
                    parts.push_str("<lf:formatted>true</lf:formatted>");
                }
                parts.push_str("</lf:title>");
            }
            parts.push_str("<lf:textData/></lf:decoration>");
        } else if let Some(data) = data {
            open(&mut parts, tag, attrs, false);
            if attr.is_empty() {
                let (t, formatted) = title_of(ex, v)?;
                if formatted {
                    return Err(unobserved(format!("a formatted title of the field {name}")));
                }
                leaf(&mut parts, "lf:title", &[], &t);
            }
            parts.push_str(&format!("<{data}/></{tag}>"));
        } else if attr.is_empty() {
            let (t, formatted) = title_of(ex, v)?;
            if formatted {
                return Err(unobserved(format!("a formatted title of the item {name}")));
            }
            open(&mut parts, tag, &[], false);
            leaf(&mut parts, "lf:title", &[], &t);
            parts.push_str(&format!("</{tag}>"));
        } else {
            open(&mut parts, tag, attrs, true);
        }
        parts.push_str("</lf:elemcs>");
    }
    parts.push_str(lists);
    if !parts.is_empty() {
        out.push_str("<elchs>");
        out.push_str(&parts);
        out.push_str("</elchs>");
    }
    Ok(())
}

const INPUT_CHANGES: [(&str, &str); 12] = [
    ("РедактированиеТекста", "textEdit"),
    ("КнопкаВыбора", "choiceBtn"),
    ("КнопкаВыпадающегоСписка", "dropListBtn"),
    ("КнопкаОчистки", "clearBtn"),
    ("КнопкаОткрытия", "openBtn"),
    ("КнопкаРегулирования", "spinBtn"),
    ("КнопкаСоздания", "createBtn"),
    ("КнопкаСпискаВыбора", "choiceListBtn"),
    ("РежимВыбораИзСписка", "listChoice"),
    ("РежимПароля", "psw"),
    ("ВыбиратьТип", "choiceType"),
    ("АвтоОтметкаНезаполненного", "autoMark"),
];

const OPENING_ELSEWHERE: [&str; 12] = [
    "Картинка",
    "Отображение",
    "ПоложениеВКоманднойПанели",
    "ТолькоВоВсехДействиях",
    "ГоризонтальныйИнтервал",
    "ВертикальныйИнтервал",
    "Группировка",
    "ОтображатьЗаголовок",
    "ТекущаяСтраница",
    "ТекущаяСтрока",
    "ПараметрыВыбора",
    "СвязиПараметровВыбора",
];

fn kind_of_field(kind: &'static str) -> ItemKind {
    match kind {
        "InputField" => ItemKind::InputField,
        "LabelField" => ItemKind::LabelField,
        "CheckBoxField" => ItemKind::CheckBoxField,
        "PictureField" => ItemKind::PictureField,
        "RadioButtonField" => ItemKind::RadioButtonField,
        "SpreadsheetDocumentField" => ItemKind::SpreadSheetDocumentField,
        other => ItemKind::Stub(other.to_string()),
    }
}

pub(crate) fn field_data(kind: &'static str) -> Option<&'static str> {
    opening_tag(&kind_of_field(kind))?.1
}

#[derive(Clone)]
pub(crate) struct OpenedField {
    pub(crate) id: i32,
    pub(crate) name: String,
    pub(crate) now: &'static str,
    pub(crate) kind: Option<&'static str>,
    pub(crate) other_kind: bool,
    pub(crate) data: Vec<Option<(&'static str, &'static str)>>,
    kind_at: usize,
}

pub(crate) fn opening_fields(form: &crate::ServerForm, items: &[Item]) -> Vec<OpenedField> {
    let of_form = form.form.items();
    let Some(all) = of_form
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Vec::new();
    };
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let mut out = Vec::new();
    for (id, name, described) in flat {
        let Some(it) = all.by_name(&name).filter(|_| id > 0) else {
            continue;
        };
        let touched = it.touched();
        let field = matches!(opening_tag(&described), Some(("lf:field", _)));
        let now = match it
            .property("Вид")
            .as_ref()
            .and_then(bsl_stdlib::api::system_enum_names)
        {
            Some(("FormFieldType", now)) if field => now,
            _ => "",
        };
        let known = field && opening_tag(&kind_of_field(now)).is_some();
        let mut f = OpenedField {
            id,
            name,
            now,
            kind: None,
            other_kind: false,
            data: Vec::new(),
            kind_at: 0,
        };
        for p in &touched {
            let attr = INPUT_CHANGES
                .iter()
                .find(|(q, _)| q == p && known)
                .map(|(_, a)| *a);
            if known && p == "Вид" {
                f.kind = Some(now);
                f.other_kind = kind_of_field(now) != described;
                f.kind_at = f.data.len();
            } else if let Some(attr) = attr {
                let value = match it.property(p) {
                    Some(Value::Bool(true)) => "true",
                    Some(Value::Bool(false)) => "false",
                    _ => "auto",
                };
                f.data.push((now == "InputField").then_some((attr, value)));
            } else if !(ITEM_PROPS.iter().any(|(q, _)| q == p)
                || OPENING_ELSEWHERE.contains(&p.as_str()))
            {
                eprintln!(
                    "yellowcode: the property {p} of the item {} the opening of the form set is not given to the client",
                    f.name
                );
            }
        }
        if f.kind.is_some() || !f.data.is_empty() {
            out.push(f);
        }
    }
    out
}

fn write_field_records(out: &mut String, fields: &[OpenedField], flat: &[(i32, String, ItemKind)]) {
    for f in fields {
        let data = flat
            .iter()
            .find(|(id, _, _)| *id == f.id)
            .and_then(|(_, _, kind)| opening_tag(kind)?.1)
            .unwrap_or("lf:inputData");
        let kind = f.kind.map(|k| {
            format!(
                "<lf:elemcs type=\"3\" id=\"{}\"><lf:field kind=\"{k}\"><{data}/></lf:field></lf:elemcs>",
                f.id
            )
        });
        for (i, change) in f.data.iter().enumerate() {
            if i == f.kind_at {
                out.push_str(kind.as_deref().unwrap_or_default());
            }
            let attr = change.map_or(String::new(), |(a, v)| format!(" {a}=\"{v}\""));
            out.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"{}\"><lf:field><{data}{attr}/></lf:field></lf:elemcs>",
                f.id
            ));
        }
        if f.kind_at >= f.data.len() {
            out.push_str(kind.as_deref().unwrap_or_default());
        }
    }
}

pub(crate) fn opening_switched_off(
    form: &crate::ServerForm,
    items: &[Item],
) -> Vec<(String, &'static str)> {
    opening_switched(form, items, false)
}

pub(crate) fn opening_switched_on(
    form: &crate::ServerForm,
    items: &[Item],
) -> Vec<(String, &'static str)> {
    opening_switched(form, items, true)
}

pub(crate) fn opening_shown(
    form: &crate::ServerForm,
    items: &[Item],
) -> Vec<(String, &'static str, bool)> {
    let of_form = form.form.items();
    let Some(all) = of_form
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Vec::new();
    };
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let mut out = Vec::new();
    for (_, name, _) in flat {
        let Some(it) = all.by_name(&name) else {
            continue;
        };
        for p in it.touched() {
            let attr = match p.as_str() {
                "Видимость" => "visible",
                "Доступность" => "enabled",
                _ => continue,
            };
            if let Some(Value::Bool(on)) = it.property(&p) {
                out.push((name.clone(), attr, on));
            }
        }
    }
    out
}

pub(crate) fn opening_read_only(form: &crate::ServerForm, items: &[Item]) -> Vec<(String, bool)> {
    fn walk<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for i in items {
            out.push(i);
            walk(&i.children, out);
            walk(&i.parts, out);
        }
    }
    let of_form = form.form.items();
    let Some(all) = of_form
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Vec::new();
    };
    let mut described = Vec::new();
    walk(items, &mut described);
    described
        .into_iter()
        .filter(|d| {
            d.id > 0
                && matches!(
                    opening_tag(&d.kind),
                    Some(("lf:field" | "lf:table" | "lf:group", _))
                )
        })
        .filter_map(|d| match all.by_name(&d.name)?.property("ТолькоПросмотр") {
            Some(Value::Bool(now)) if now != d.props.read_only.unwrap_or(false) => {
                Some((d.name.clone(), now))
            }
            _ => None,
        })
        .collect()
}

fn opening_switched(
    form: &crate::ServerForm,
    items: &[Item],
    on: bool,
) -> Vec<(String, &'static str)> {
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Vec::new();
    };
    fn described<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for i in items {
            out.push(i);
            described(&i.children, out);
            described(&i.parts, out);
        }
    }
    let mut desc = Vec::new();
    described(items, &mut desc);
    let mut out = Vec::new();
    for (_, name, _) in &flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let Some(d) = desc.iter().find(|i| &i.name == name) else {
            continue;
        };
        for (p, word, was) in [
            ("Видимость", "visible", d.props.visible.unwrap_or(true)),
            ("Доступность", "enabled", d.props.enabled.unwrap_or(true)),
            (
                "ТолькоПросмотр",
                "readOnly",
                d.props.read_only.unwrap_or(false),
            ),
        ] {
            if word == "readOnly" {
                if !on && !was && matches!(it.property(p), Some(Value::Bool(true))) {
                    out.push((name.clone(), word));
                }
            } else if on {
                if word == "visible" && !was && matches!(it.property(p), Some(Value::Bool(true))) {
                    out.push((name.clone(), word));
                }
            } else if was && matches!(it.property(p), Some(Value::Bool(false))) {
                out.push((name.clone(), word));
            }
        }
    }
    out
}

pub(crate) fn opening_item_changes(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
) -> Result<(String, String), QueryError> {
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(Default::default());
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    fn described(items: &[Item], out: &mut Vec<(i32, &'static str, Value)>) {
        for i in items {
            if i.id > 0 {
                out.push((
                    i.id,
                    "Видимость",
                    Value::Bool(i.props.visible.unwrap_or(true)),
                ));
                out.push((
                    i.id,
                    "Доступность",
                    Value::Bool(i.props.enabled.unwrap_or(true)),
                ));
                out.push((
                    i.id,
                    "ТолькоПросмотр",
                    Value::Bool(i.props.read_only.unwrap_or(false)),
                ));
                out.push((i.id, "Пометка", Value::Bool(false)));
                let t = i.props.title.as_ref().and_then(|t| t.any()).unwrap_or("");
                out.push((i.id, "Заголовок", Value::from(t)));
            }
            described(&i.children, out);
            described(&i.parts, out);
        }
    }
    described(items, &mut before);
    for (id, name, kind) in &flat {
        if matches!(kind, ItemKind::LabelField | ItemKind::LabelDecoration)
            && let Some(it) = all.by_name(name)
        {
            before.push((*id, "Гиперссылка", Value::Bool(it.described_link())));
        }
    }
    for (id, name, kind) in &flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        for (p, _) in ITEM_PROPS {
            if carried(p, kind)
                && let Some(v) = it.property(p)
            {
                after.push((*id, *p, v));
            }
        }
    }
    let flat: Vec<_> = flat
        .into_iter()
        .filter(|(_, _, k)| opening_tag(k).is_some())
        .collect();
    after.retain(|(id, _, _)| flat.iter().any(|(i, _, _)| i == id));
    let mut out = String::new();
    let fields = opening_fields(form, items);
    let now: Vec<_> = flat
        .iter()
        .map(|(id, name, kind)| {
            let changed = fields.iter().find(|f| f.id == *id).and_then(|f| f.kind);
            let kind = changed.map_or_else(|| kind.clone(), kind_of_field);
            (*id, name.clone(), kind)
        })
        .collect();
    let mut records = String::new();
    write_field_records(&mut records, &fields, &now);
    before.retain(|(id, p, was)| {
        let set = flat
            .iter()
            .find(|(i, _, _)| i == id)
            .and_then(|(_, name, _)| all.by_name(name))
            .is_some_and(|it| it.touched().iter().any(|t| t == p));
        !(set
            && ["Видимость", "Доступность", "ТолькоПросмотр"].contains(p)
            && after
                .iter()
                .any(|(i, q, now)| i == id && q == p && bsl_vm::ops::equal(now, was)))
    });
    write_elchs(&mut out, ex, true, &now, &before, &after, &records)?;
    let layout = title_layout(ex, form, items, &flat, &before, &after)?;
    Ok((
        out.strip_prefix("<elchs>")
            .and_then(|r| r.strip_suffix("</elchs>"))
            .unwrap_or("")
            .to_string(),
        layout,
    ))
}

pub(crate) fn picture_changes(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<(String, String, String), QueryError> {
    picture_changes_written(ex, form, items, Some(pictures))
}

pub(crate) fn picture_changes_laid(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
) -> Result<(String, String), QueryError> {
    picture_changes_written(ex, form, items, None).map(|(elchs, pre, _)| (elchs, pre))
}

pub(crate) const EMPTY_PICTURE_MANIFEST: &str =
    "<manifest><pic t=\"false\"/><extended>false</extended></manifest>";

fn picture_changes_written(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    call: Option<&std::collections::BTreeMap<String, String>>,
) -> Result<(String, String, String), QueryError> {
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(Default::default());
    };
    let marked = all.picture_marked();
    if marked.is_empty() {
        return Ok(Default::default());
    }
    let mut pre = String::new();
    let mut picmnf = String::new();
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let mut out = String::new();
    for (id, name, kind) in &flat {
        let Some((it, had)) = marked.iter().find(|(m, _)| m.name() == name.as_str()) else {
            continue;
        };
        let refuse =
            || QueryError::Unobserved(format!("the picture of the item {name} the code changed"));
        let v = it.property("Картинка").ok_or_else(refuse)?;
        let reference = match super::created::picture_kind(ex, &v) {
            super::created::PictureKind::Empty => None,
            _ => Some(super::created::library_pic_ref(ex, &v).ok_or_else(refuse)?),
        };
        let pic = match &reference {
            Some(r) => format!("<lf:pic {r}/>"),
            None => "<lf:pic t=\"false\"/>".to_string(),
        };
        if let Some(pictures) = call {
            let m = match &reference {
                Some(_) => declared_ui_prefix(
                    &super::created::library_pic_manifest(ex, &v, pictures).ok_or_else(refuse)?,
                    4,
                ),
                None => EMPTY_PICTURE_MANIFEST.to_string(),
            };
            if !picmnf.contains(&m) {
                picmnf.push_str(&m);
            }
        }
        let at = |pic: &str, depth: u8| match call {
            None => pic.to_string(),
            Some(_) => declared_ui_prefix(pic, depth),
        };
        let body = match kind {
            ItemKind::Popup => format!(
                "<lf:group><lf:subMenuData>{}</lf:subMenuData></lf:group>",
                at(&pic, 6)
            ),
            ItemKind::Page => format!(
                "<lf:group><lf:pageData>{}</lf:pageData></lf:group>",
                at(&pic, 6)
            ),
            ItemKind::Button => format!("<lf:button>{}</lf:button>", at(&pic, 5)),
            ItemKind::PictureDecoration => format!(
                "<lf:decoration><lf:pictureData>{}</lf:pictureData></lf:decoration>",
                at(&pic, 6)
            ),
            _ => return Err(refuse()),
        };
        out.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{id}\">{body}</lf:elemcs>"
        ));
        if !*had && reference.is_none() {
            continue;
        }
        let described = button_placed(items, name, false);
        let ty = match kind {
            ItemKind::PictureDecoration => "Image",
            ItemKind::Popup => "Submenu",
            ItemKind::Page => "Page",
            _ if described.is_some_and(|(_, in_bar)| in_bar) => "Command",
            _ => continue,
        };
        let by_itself = !matches!(ty, "Image" | "Page")
            && match it.property("Отображение") {
                Some(r) => bsl_stdlib::api::system_enum_names(&r).is_some_and(|(_, n)| n == "Auto"),
                None => described.is_none_or(|(i, _)| {
                    matches!(i.props.representation.as_deref(), None | Some("Auto"))
                }),
            };
        let titled = match it.prop("Заголовок") {
            Some(Value::String(t)) => !t.is_empty(),
            Some(_) => true,
            None => described.is_some_and(|(i, _)| {
                i.props
                    .title
                    .as_ref()
                    .and_then(|t| t.any())
                    .is_some_and(|t| !t.is_empty())
            }),
        };
        let repres = match (*had, reference.is_some()) {
            (false, true) if by_itself && ty == "Submenu" && titled => " repres=\"TextPicture\"",
            (false, true) if by_itself => " repres=\"Picture\"",
            (true, false) if by_itself => " repres=\"Text\"",
            _ => "",
        };
        let shown = match reference {
            None if ty == "Command" => "<hlfl:pic/>".to_string(),
            _ => at(&pic, 6).replacen("<lf:pic ", "<hlfl:pic ", 1),
        };
        let mut n = String::new();
        escape(name, &mut n);
        pre.push_str(&format!(
            "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:{ty}\"{repres}>{shown}</hlfl:elem></hlfl:item>"
        ));
    }
    all.clear_picture_marks();
    Ok((out, pre, picmnf))
}

const WRITE: &str = "controller::write";
const SAVE_SETTING: &str = "form::saveSetting";

fn save_setting(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    args: &[Arg],
) -> Result<(), QueryError> {
    let vals: Vec<Value> = args
        .iter()
        .map(|a| match a {
            Arg::Val(v) => v.clone(),
            Arg::Place(p) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        })
        .collect();
    let name = match vals.as_slice() {
        [
            Value::String(n),
            Value::Undefined,
            Value::Undefined,
            Value::Bool(true),
        ] => n.to_string_lossy(),
        _ => return Err(unobserved("form::saveSetting with other parameters")),
    };
    let own = o.form.form.property("ИмяФормы");
    if !matches!(&own, Some(Value::String(s)) if s.to_string_lossy() == name) {
        return Err(unobserved("form::saveSetting of another form"));
    }
    let spec = crate::open::FormSpec::of(app, &name)
        .map_err(|e| QueryError::Request(format!("form::saveSetting: {e}")))?;
    let fields = spec.data_settings();
    let types = |a: &str| crate::open::attribute_types(&spec, a);
    let settings = crate::data_settings::collect(ex, &o.form.form, &types, fields)
        .map_err(|e| raised(o, &e))?;
    if let Some(h) = spec.handler("OnSaveDataInSettingsAtServer") {
        o.form
            .call(ex, h, &mut [Arg::Val(settings.clone())])
            .map_err(|e| raised(o, &e))?;
    }
    let purpose = o.form.form.purpose();
    crate::data_settings::store(ex, &name, &purpose, settings).map_err(|e| raised(o, &e))
}

const SPREADSHEET_TYPE: &str = "e603103e-a318-4edc-a014-b1c6cf94d49f";

fn posting_asked(prm: Node, params: &Value) -> Result<crate::open::PostingAsked, QueryError> {
    use crate::open::{POSTING_MODE, PostingAsked, write_parameter};
    let second = (prm.children())
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
        .nth(1);
    let given = write_parameter(params, POSTING_MODE).0;
    let mode = match given.as_ref().map(bsl_stdlib::api::system_enum_names) {
        None => PostingAsked::Regular,
        Some(Some(("DocumentPostingMode", "RealTime"))) => PostingAsked::RealTime,
        Some(Some(("DocumentPostingMode", _))) => PostingAsked::Regular,
        Some(_) => return Err(wrong_write_parameter()),
    };
    Ok(match second {
        Some(p) if text_of(p).trim() == "false" => mode,
        _ => PostingAsked::Auto,
    })
}

fn wrong_write_parameter() -> QueryError {
    QueryError::Raised(log_form_exception_xml(
        "-21",
        "Неправильное значение параметра функции. Функция: \"write\"",
    ))
}

fn client_parameters(ex: &mut Execution, p: Node) -> Result<Value, QueryError> {
    if let Some(bad) = (p.children().filter(|c| c.is_element()))
        .find(|f| f.tag_name().name() != "Property" || !f.attribute("name").is_some_and(is_name))
    {
        return Err(QueryError::Request(format!(
            "the parameter {:?} of a write, nothing is written",
            bad.attribute("name").unwrap_or_default()
        )));
    }
    match structure_param(ex, p, 1) {
        Ok(v) => Ok(v),
        Err(_) => client_fields(ex, p, "", 1),
    }
}

fn client_fields(
    ex: &mut Execution,
    n: Node,
    key: &str,
    depth: usize,
) -> Result<Value, QueryError> {
    let mut fields = Vec::new();
    for f in (n.children()).filter(|c| c.is_element() && c.tag_name().name() == "Property") {
        let name = f.attribute("name").unwrap_or_default();
        let path = if key.is_empty() {
            name.to_string()
        } else {
            format!("{key}.{name}")
        };
        let value = match f.children().find(|c| c.is_element()) {
            Some(v) => client_value(ex, v, &path, depth)?,
            None => Value::Undefined,
        };
        fields.push((name, value));
    }
    Ok(bsl_stdlib::new_structure(fields))
}

fn client_value(ex: &mut Execution, n: Node, key: &str, depth: usize) -> Result<Value, QueryError> {
    let why = match collection_value(ex, n, depth) {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    let ty = xsi_type(n);
    let v = match ty.as_deref() {
        Some("v8:Structure" | "v8:FixedStructure") if depth < RET_DEPTH => {
            client_fields(ex, n, key, depth + 1)?
        }
        Some("v8:Array" | "v8:FixedArray") if depth < RET_DEPTH => {
            let mut items = Vec::new();
            for (i, c) in n.children().filter(|c| c.is_element()).enumerate() {
                items.push(client_value(ex, c, &format!("{key}[{i}]"), depth + 1)?);
            }
            bsl_stdlib::new_array(items)
        }
        Some("v8:Map" | "v8:FixedMap") if depth < RET_DEPTH => {
            let map = ex
                .construct_by_name("Соответствие", &mut [])
                .map_err(code)?;
            for p in n.children().filter(|c| c.is_element()) {
                let mut of = |name: &str| match child(p, name) {
                    Some(v) => client_value(ex, v, &format!("{key}[…]"), depth + 1),
                    None => Ok(Value::Undefined),
                };
                let (k, v) = (of("Key")?, of("Value")?);
                ex.call_method(&map, "Вставить", &mut [Arg::Val(k), Arg::Val(v)], false)
                    .map_err(code)?;
            }
            map
        }
        _ => {
            eprintln!("yellowcode: the parameter {key} of a write is not read: {why:?}");
            return Ok(super::unread::value(key, n, REQUEST_NS));
        }
    };
    let fixed = match ty.as_deref() {
        Some("v8:FixedStructure") => "ФиксированнаяСтруктура",
        Some("v8:FixedArray") => "ФиксированныйМассив",
        Some("v8:FixedMap") => "ФиксированноеСоответствие",
        _ => return Ok(v),
    };
    ex.construct_by_name(fixed, &mut [Arg::Val(v)])
        .map_err(code)
}

fn write_left_parameters(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    left: &Value,
    written: bool,
) -> Result<(), QueryError> {
    let mut inner = String::new();
    for (name, value) in bsl_stdlib::structure_fields(left).unwrap_or_default() {
        let mut one = String::new();
        match write_typed(&mut one, ex, cfg, "v8:Value", &value, 5) {
            Ok(()) => {
                open(&mut inner, "v8:Property", &[("name", &name)], false);
                inner.push_str(&one);
                inner.push_str("</v8:Property>");
            }
            Err(e) => {
                eprintln!("yellowcode: the parameter {name} of a write is not given back: {e:?}");
                let state = if written {
                    "Данные записаны"
                } else {
                    "Данные не записаны"
                };
                let text = format!(
                    "{state}. Параметр записи {name} не возвращён форме: не реализовано в реплике"
                );
                let told = ex.call_global("Сообщить", &mut [Arg::Val(Value::from(text.as_str()))]);
                if let Err(e) = told {
                    eprintln!(
                        "yellowcode: the message about the parameter {name} is not shown: {e:?}"
                    );
                }
            }
        }
    }
    open(
        out,
        "m:param",
        &[("xsi:type", "v8:Structure")],
        inner.is_empty(),
    );
    if !inner.is_empty() {
        out.push_str(&inner);
        out.push_str("</m:param>");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    counters: &mut Counters,
    r: Node,
    prm: Node,
    flat: &[(i32, String, ItemKind)],
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let main = o
        .main
        .clone()
        .ok_or_else(|| unobserved("controller::write of a form without a main attribute"))?;
    let params = match prm
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "param")
    {
        Some(p)
            if matches!(
                xsi_type(p).as_deref(),
                Some("v8:Structure" | "v8:FixedStructure")
            ) =>
        {
            client_parameters(ex, p)?
        }
        _ => bsl_stdlib::new_structure(Vec::new()),
    };
    let document = crate::open::is_document(ex, &o.form.form, &main).map_err(code)?;
    let asked = document
        .then(|| crate::open::write_parameter(&params, crate::open::WRITE_MODE).0)
        .flatten();
    let posting = if document {
        posting_asked(prm, &params)?
    } else {
        crate::open::PostingAsked::Auto
    };
    let asked = match asked.as_ref().map(bsl_stdlib::api::system_enum_names) {
        Some(Some(("DocumentWriteMode", name))) => Some(name),
        Some(_) => {
            return Err(wrong_write_parameter());
        }
        None => None,
    };
    let mode = match asked {
        Some(m) => Some(
            crate::open::mode_of_write(ex, &o.form.form, &main, m)
                .map_err(code)?
                .to_string(),
        ),
        None => None,
    };
    let constants = o.constants;
    let record_set = record_set_form(o);
    let dynamic_lists_before = super::list_call::begin(ex, o);
    let added_before = AddedBefore::of(ex, o);
    let before = snapshot_before(ex, o)?;
    let items_before = item_state(o, flat);
    let password_before = password_state(o);
    let made_before = super::created::made_items(&o.form, &o.spec_items, o.created_base);
    let title_before = o.form.form.title_now();
    o.form.form.take_fo_set();
    let handlers_before = set_handlers(o)?;
    let command_edits_before = o.form.form.command_edits();
    let read_only_before = o.form.form.read_only();
    o.form.form.take_read_only_set();
    let lists_before = match items_of(o) {
        Some(all) => super::choice_list::changed_lists(ex, all, flat)?,
        None => Vec::new(),
    };
    let events = o.form.form.events_now();
    let ev = crate::WriteEvents {
        events: &events,
        command: true,
        posting,
        params: Some(params.clone()),
    };
    o.form.renew(ex).map_err(|e| raised(o, &e))?;
    let outcome = if o.form.form.take_skipped() {
        Ok(crate::WriteOutcome::Cancelled)
    } else {
        o.form.write(ex, &main, mode.as_deref(), &ev)
    };
    let outcome = outcome.map_err(|e| {
        if is_version_mismatch(&e) {
            QueryError::Raised(log_form_version_mismatch())
        } else if let Some((reason, text)) = day_refused(&e) {
            QueryError::Raised(day_refused_body(reason, &text))
        } else if let Some(refused) = innermost_error_text(&e)
            .and_then(|text| crate::interactive_rights::Refused::by_text(&text))
        {
            QueryError::Raised(access_refused_xml(refused))
        } else if let Some(text) = posting_refused(&e) {
            QueryError::Raised(posting_refused_body(&text))
        } else if let Some(text) = record_key_exists(&e) {
            QueryError::Raised(record_key_exists_body(&text))
        } else {
            QueryError::Code(format!("Не удалось записать: {}", super::exc_text(&e)))
        }
    })?;
    let mut failed_shown: Option<String> = None;
    let not_filled = matches!(outcome, crate::WriteOutcome::NotFilled);
    let (ret, object) = match outcome {
        crate::WriteOutcome::Written(obj) => {
            o.form.form.main_changed(true);
            form_refilled(o, o.form.form.take_refilled().max(1));
            if let Some(root) = o.descr.structure("root") {
                for f in &root.fields {
                    if let Some(name) = f.name.as_deref()
                        && let Some(Value::Object(v)) = o.form.form.attribute(name)
                        && let Some(c) = v.as_any().downcast_ref::<FormColl>()
                    {
                        c.set_changes(false, -1);
                    }
                }
            }
            (true, Some(obj))
        }
        crate::WriteOutcome::NotFilled | crate::WriteOutcome::Cancelled => {
            if let Some(obj) = o
                .form
                .form
                .attribute(&main)
                .and_then(|d| crate::data::object_of(ex, &d).ok().flatten())
            {
                let record = crate::data::applied_name(ex, &obj)
                    .is_some_and(|n| n.starts_with("РегистрСведенийМенеджерЗаписи."));
                if !record && !constants && !record_set {
                    let r = ex.get_member(&obj, "Ссылка").map_err(code)?;
                    let empty = matches!(
                        ex.call_method(&r, "Пустая", &mut [], true),
                        Ok(Value::Bool(true))
                    );
                    if !empty {
                        failed_shown = Some(super::query::presentation(ex, &r));
                        if not_filled && mode.as_deref() == Some("Posting") {
                            let real_time = in_real_time(ex, o, &obj, ev.posting)?;
                            let posting = if real_time {
                                "Оперативный"
                            } else {
                                "Неоперативный"
                            };
                            for (name, of, value) in [
                                (
                                    crate::open::WRITE_MODE,
                                    "РежимЗаписиДокумента",
                                    "Проведение",
                                ),
                                (
                                    crate::open::POSTING_MODE,
                                    "РежимПроведенияДокумента",
                                    posting,
                                ),
                            ] {
                                let v = bsl_stdlib::api::system_enum_value(of, value)
                                    .ok_or_else(|| unobserved(format!("{of}.{value}")))?;
                                let name = crate::open::write_parameter(&params, name).1;
                                ex.call_method(
                                    &params,
                                    "Вставить",
                                    &mut [Arg::Val(Value::from(name)), Arg::Val(v)],
                                    false,
                                )
                                .map_err(code)?;
                            }
                        }
                    }
                }
            }
            (false, None)
        }
    };
    let written_record = match &object {
        Some(obj) if ret && !constants => match crate::data::applied_name(ex, obj).and_then(|n| {
            n.strip_prefix("РегистрСведенийМенеджерЗаписи.")
                .map(str::to_string)
        }) {
            Some(register) => {
                let key = crate::open::record_key_of(ex, obj, &register).map_err(code)?;
                if let Some(d) = o.form.form.attribute(&main) {
                    crate::data::set_source_key(&d, key);
                }
                record_written_list(ex, cfg, obj, &register)?
            }
            None => None,
        },
        None if !ret && record_form(o) => match o.form.form.attribute(&main) {
            Some(d) => record_unwritten_list(ex, cfg, &d)?,
            None => None,
        },
        _ => None,
    };
    if super::list_call::refreshed(o, &dynamic_lists_before) {
        return Err(unobserved(
            "the rows of a dynamic list asked again (Обновить) by the code of a write",
        ));
    }
    let changes = o.form.form.attribute_changes().uo_first;
    let redescribed =
        changes.and_then(
            |operations| match describe_again(ex, cfg, o, &added_before.attributes) {
                Ok(change) => Some((operations, change)),
                Err(e) => {
                    eprintln!(
                        "yellowcode: the attributes added by a write are not described: {e:?}"
                    );
                    None
                }
            },
        );
    let added_all = o.form.form.attribute_changes().added.clone();
    let after = snapshot(ex, o, false)?;
    let items_after = item_state(o, flat);
    let changed = match items_of(o) {
        Some(all) => {
            let now = super::choice_list::changed_lists(ex, all, flat)?;
            super::choice_list::changes(ex, cfg, all, &o.spec_items, &lists_before, &now)?
        }
        None => Default::default(),
    };
    let radio_nodes = super::query::radio_nodes(
        cfg,
        ex,
        &o.form,
        &o.spec_items,
        &o.described(cfg),
        &changed,
        &Default::default(),
        pictures,
        &o.rights,
    )?;
    let (lists, radio_pre) = (changed.elchs, changed.pre);
    if !collapse_changes(&o.form, &o.spec_items).is_empty() {
        return Err(unobserved(
            "a usual group the code of a write collapsed or showed",
        ));
    }
    let record = object.as_ref().is_some_and(|obj| {
        crate::data::applied_name(ex, obj)
            .is_some_and(|n| n.starts_with("РегистрСведенийМенеджерЗаписи."))
    });
    let reference = match &object {
        Some(_) if constants || record || record_set => None,
        Some(obj) => Some(ex.get_member(obj, "Ссылка").map_err(code)?),
        None => None,
    };
    let shown = match &reference {
        Some(r) => super::query::presentation(ex, r),
        None => failed_shown.clone().unwrap_or_default(),
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(&format!("<request {REQUEST_NS}>"));
    let fop = super::fo::fop_of(cfg, ex, &o.form.form.fo_params());
    for tag in ["id", "fid", "fover"] {
        if tag == "fover" {
            super::fo::write_fop(&mut out, &fop);
        }
        if let Some(n) = child(r, tag) {
            leaf(&mut out, tag, &[], &text_of(n));
        }
    }
    open(
        &mut out,
        "prm",
        &[("xmlns:m", NS_MODULES), ("name", WRITE)],
        false,
    );
    leaf(
        &mut out,
        "m:ret",
        &[("xsi:type", "xs:boolean")],
        if ret { "true" } else { "false" },
    );
    let given = params;
    let params: Vec<Node> = prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
        .collect();
    for (k, p) in params.iter().enumerate() {
        if k == 0 {
            write_left_parameters(&mut out, ex, cfg, &given, ret)?;
        } else if k + 1 == params.len()
            && let Some(list) = &written_record
        {
            out.push_str(list);
        } else if k + 1 == params.len()
            && (ret || failed_shown.is_some())
            && !constants
            && !record_set
        {
            leaf(&mut out, "m:param", &[("xsi:type", "xs:string")], &shown);
        } else {
            out.push_str(verbatim(*p));
        }
    }
    out.push_str("</prm>");
    let or_told = |part: Result<String, QueryError>| {
        part.unwrap_or_else(|e| {
            eprintln!("yellowcode: the answer of a write is not whole: {e:?}");
            String::new()
        })
    };
    let handlers = or_told(handler_changes(o, &handlers_before));
    let commands = if o.form.form.command_edits() == command_edits_before {
        String::new()
    } else {
        or_told(super::query::commands_after_call(
            cfg,
            &o.form_id,
            &o.spec_items,
            &o.form,
        ))
    };
    let (read_only, read_only_post) = read_only_change(&o.form.form, read_only_before);
    let title = title_change(o, &title_before);
    let filters = row_filter_changes(
        ex,
        &o.form,
        &o.spec_items,
        yellowcode_core::remote::planner::REQUEST_PREFIXES,
    )?;
    let (created, structure_layout) = added_entries(
        cfg,
        ex,
        o,
        &added_all,
        (added_before.created, added_before.structure.as_ref()),
        pictures,
    )
    .unwrap_or_else(|e| {
        eprintln!("yellowcode: the items added by a write are not given: {e:?}");
        Default::default()
    });
    let mut password_pre = String::new();
    let passwords = password_changes(ex, cfg, o, &password_before, pictures, &mut password_pre);
    write_elchs(
        &mut out,
        ex,
        false,
        &kinds_now(&o.form, &o.spec_items, flat),
        &items_before,
        &items_after,
        &format!(
            "{read_only}{passwords}{handlers}{lists}{filters}{}{title}",
            created_ui_prefix(&created)
        ),
    )?;
    let titles = title_layout(
        ex,
        &o.form,
        &o.spec_items,
        flat,
        &items_before,
        &items_after,
    )? + &radio_pre;
    let mut shown_pre = shown_layout(
        ex,
        cfg,
        o,
        flat,
        &items_before,
        &items_after,
        &made_before,
        &titles,
        pictures,
    );
    let edited_post = read_only_layout_of_call(
        ex,
        cfg,
        o,
        (&items_before, &items_after, &Default::default()),
        pictures,
        &mut shown_pre,
    );
    super::query::merge_nodes(&mut shown_pre, &password_pre, true);
    let (shown_pre, edited_post) = radio_nodes.with(&shown_pre, &edited_post);
    let refused = if ret {
        None
    } else {
        refused_record_sets(ex, o, r)?
    };
    let mut whole = None;
    if let Some((operations, change)) = redescribed {
        let mut part = String::new();
        let was = *counters;
        let attributes = &added_before.attributes;
        let scope =
            super::query::ChangesScope::enter(yellowcode_core::remote::planner::REQUEST_PREFIXES);
        let data = write_description_changes(&mut part, counters, attributes, operations, change)
            .and_then(|()| write_all_data(&mut part, ex, cfg, o, &added_all));
        drop(scope);
        match data.and_then(|()| described_part(app, ex, cfg, o, &added_all)) {
            Ok(after_dd) => whole = Some((part, after_dd)),
            Err(e) => {
                *counters = was;
                eprintln!("yellowcode: the data of a form a write changed are not whole: {e:?}");
            }
        }
    }
    let mut after_dd = None;
    if let Some((part, after)) = whole {
        out.push_str(&part);
        after_dd = Some(after);
    } else if let Some(data) = refused {
        let desc = desc_version(o, counters).to_string();
        let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
        open(
            &mut out,
            "pchs",
            &[("sinDesc", &desc), ("sin", &sin), ("seq", &seq)],
            false,
        );
        out.push_str(&data);
        out.push_str("</pchs>");
    } else if before.fields == after.fields
        && !constants
        && !(ret && (written_record.is_some() || record_set))
    {
        out.push_str("<pchs/>");
    } else {
        let mut data = String::new();
        let mut c = (0u64, 0u64);
        write_data(
            &mut data,
            ex,
            o,
            &before,
            &after,
            &mut c,
            true,
            ReportChanges::None,
            false,
        )?;
        counters.add(c)?;
        let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
        let desc = desc_version(o, counters).to_string();
        open(
            &mut out,
            "pchs",
            &[("sinDesc", &desc), ("sin", &sin), ("seq", &seq)],
            false,
        );
        out.push_str(&data);
        out.push_str("</pchs>");
    }
    let tri_at = out.len();
    if let Some(p) = child(r, "prms").filter(|_| ret) {
        let mut t = String::new();
        super::dlist::write_xml(p, &mut t);
        if let Some(rf) = &reference {
            let id = value_text(ex, rf)?.unwrap_or_default();
            if let Some(a) = t.find("<data>") {
                let from = a + "<data>".len();
                let end = if t[from..].starts_with("<uo:v/>") {
                    from + "<uo:v/>".len()
                } else {
                    t[from..]
                        .find("</uo:v>")
                        .map_or(from, |e| from + e + "</uo:v>".len())
                };
                t = format!("{}<uo:v>{id}</uo:v>{}", &t[..from], &t[end..]);
            }
        }
        out.push_str(&t);
    }
    if let Some(dd) = child(r, "dd") {
        let mut t = dd_echo(dd);
        if ret {
            t = t.replacen(" mdf=\"true\"", "", 1);
        } else if let Some(m) = o.form.form.assigned_modified() {
            t = with_modified(&t, m);
        }
        t = with_data_locked(&t, o.form.form.data_locked());
        if ret && !constants && !record_set {
            let owner = o
                .owner
                .and_then(|id| cfg.objects.iter().find(|x| x.id == id));
            let title = match owner {
                Some(x) if x.kind == MdKind::Document => trim_title(&shown).to_owned(),
                Some(x) if written_record.is_some() => super::query::record_presentation_of(x),
                Some(x)
                    if object
                        .as_ref()
                        .is_some_and(|ob| super::query::is_folder(ex, ob)) =>
                {
                    format!(
                        "{} ({})",
                        trim_title(&shown),
                        super::query::folder_presentation(x)
                    )
                }
                Some(x) => format!(
                    "{} ({})",
                    trim_title(&shown),
                    super::query::extended_object_presentation(x)
                ),
                None => trim_title(&shown).to_owned(),
            };
            if let (Some(a), Some(b)) = (t.find("<attl>"), t.find("</attl>")) {
                let mut esc = String::new();
                escape(&title, &mut esc);
                t = format!("{}<attl>{esc}{}", &t[..a], &t[b..]);
            }
            let current_sent = dd
                .children()
                .any(|m| m.tag_name().name() == "m" && m.attribute("ce").is_some());
            let document = o
                .owner
                .and_then(|id| cfg.objects.iter().find(|x| x.id == id))
                .is_some_and(|x| x.kind == MdKind::Document);
            if ret
                && document
                && !current_sent
                && let Some(c) = o.opening_ce
            {
                t = with_opening_current(&t, c);
            }
        }
        out.push_str(&t);
    }
    let document = o
        .owner
        .and_then(|id| cfg.objects.iter().find(|x| x.id == id))
        .is_some_and(|x| x.kind == MdKind::Document);
    let options_set = o.form.form.take_fo_set();
    let mut client = String::new();
    if ret && !constants && document {
        let mut changes = Vec::new();
        if let Some(elchs) = child(r, "elchs") {
            for c in elchs.children().filter(|c| c.is_element()) {
                let Some(id) = c.attribute("id").and_then(|i| i.parse::<i32>().ok()) else {
                    continue;
                };
                let Some((_, name, _)) = flat.iter().find(|(i, _, _)| *i == id) else {
                    continue;
                };
                let Some(visible) = c
                    .children()
                    .find(|e| e.tag_name().name() == "button")
                    .and_then(|e| e.attribute("visible"))
                else {
                    continue;
                };
                let bar = in_command_bar(&o.spec_items, id, false).unwrap_or(false);
                changes.push((name.clone(), visible == "true", bar));
            }
        }
        if !changes.is_empty() {
            let hidden = super::fo::hidden(cfg, ex, &o.described(cfg), &o.form.form.fo_params());
            client = super::fo::client_changes(
                cfg,
                &o.rights,
                &o.described(cfg),
                &hidden,
                &changes,
                pictures,
            );
        }
    }
    let sent = client.clone();
    let (client, bars) = added_layout(
        cfg,
        ex,
        o,
        (&created, structure_layout.as_ref()),
        added_before.created,
        client,
        pictures,
    )
    .unwrap_or_else(|e| {
        eprintln!("yellowcode: the layout of the items added by a write is not given: {e:?}");
        (sent, Default::default())
    });
    let hippo = with_bar_layout(
        client,
        &format!("{shown_pre}{}", bars.0),
        &format!("{read_only_post}{edited_post}{}", bars.1),
    );
    let hippo = if structure_layout.is_some() {
        with_places(hippo)
    } else {
        hippo
    };
    out.push_str(&commands);
    if let Some(part) = &after_dd {
        out.push_str(part);
    }
    if options_set || !hippo.is_empty() {
        let hidden = super::fo::hidden(cfg, ex, &o.described(cfg), &o.form.form.fo_params());
        let tri = super::fo::form_tri(cfg, ex, &o.rights, &o.described(cfg), &hidden, pictures);
        out.insert_str(tri_at, &tri);
    }
    if options_set
        || after_dd.is_some()
        || !created.is_empty()
        || !hippo.is_empty()
        || !commands.is_empty()
    {
        out.push_str("<ucDsc/>");
    }
    if options_set {
        out.push_str("<foc>true</foc>");
    }
    if !bars.2.is_empty() {
        out.push_str(&format!("<picmnf>{}</picmnf>", bars.2));
    }
    if !hippo.is_empty() {
        o.form.note_layout(&hippo);
    }
    out.push_str(&hippo);
    out.push_str("</request>");
    Ok(out)
}

fn in_command_bar(items: &[Item], id: i32, bar: bool) -> Option<bool> {
    for it in items {
        let under = bar || matches!(it.kind, ItemKind::AutoCommandBar | ItemKind::CommandBar);
        if it.id == id {
            return Some(bar);
        }
        if let Some(r) = in_command_bar(&it.children, id, under) {
            return Some(r);
        }
    }
    None
}

fn innermost_error_text(e: &bsl_vm::Exception) -> Option<String> {
    let bsl_vm::Exception::Catchable(i) = e else {
        return None;
    };
    let mut last = i.description.to_string_lossy();
    let mut c = i.cause.clone();
    while let Some(x) = c {
        last = x.description.to_string_lossy();
        c = x.cause.clone();
    }
    Some(last)
}

fn in_real_time(
    ex: &mut Execution,
    o: &Opened,
    object: &Value,
    asked: crate::open::PostingAsked,
) -> Result<bool, QueryError> {
    let mode = crate::open::posting_mode(ex, &o.form.form, object, asked).map_err(code)?;
    Ok(matches!(mode, crate::open::PostingMode::RealTime))
}

fn day_refused(e: &bsl_vm::Exception) -> Option<(&'static str, String)> {
    let bsl_vm::Exception::Catchable(i) = e else {
        return None;
    };
    if i.cause.is_some() {
        return None;
    }
    let text = i.description.to_string_lossy().to_string();
    let reason = [
        ("Дата оперативно проводимого документа меньше", "-32"),
        ("Дата оперативно проводимого документа больше", "-33"),
        (
            "The date of the document posted in real time is less",
            "-32",
        ),
        (
            "The date of the document posted in real time is greater",
            "-33",
        ),
    ]
    .iter()
    .find_map(|(start, reason)| text.starts_with(start).then_some(*reason))?;
    Some((reason, text))
}

fn day_refused_body(reason: &str, text: &str) -> String {
    log_form_exception_xml(reason, text).replacen(
        "00000000000000000000000000</category>",
        "00000000000000100000000000</category>\
<uiHelperUUID xmlns=\"http://v8.1c.ru/8.1/data/core\">ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e</uiHelperUUID>",
        1,
    )
}

fn posting_refused(e: &bsl_vm::Exception) -> Option<String> {
    let last = innermost_error_text(e)?;
    [
        "Не удалось провести",
        "Дата оперативно проводимого документа",
    ]
    .iter()
    .any(|text| last.starts_with(text))
    .then_some(last)
}

fn record_key_exists(e: &bsl_vm::Exception) -> Option<String> {
    let last = innermost_error_text(e)?;
    last.starts_with("Запись с такими ключевыми полями существует!")
        .then_some(last)
}

fn posting_refused_body(text: &str) -> String {
    const INNER: &str = "0d2200af-1696-4395-91e5-2872675e6d3d";
    const CATEGORY: &str = "00000000000000100000000000";
    const HELPER: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";
    let data = format!(
        "\u{feff}{{\r\n{{{INNER},\"{}\",\r\n{{00000000-0000-0000-0000-000000000000}},\"\",\"{CATEGORY}\",{HELPER}}},3}}",
        text.replace('"', "\"\"")
    );
    log_form_write_refused_xml(INNER, text, &data, CATEGORY, HELPER)
}

fn record_key_exists_body(text: &str) -> String {
    const INNER: &str = "7c2862d8-d2cc-4c2e-a1bb-6e1e478ffc0f";
    const CATEGORY: &str = "00000000000000100000000000";
    const HELPER: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";
    let data = format!(
        "\u{feff}{{\r\n{{\r\n{{{INNER},\"{}\",\r\n{{00000000-0000-0000-0000-000000000000}},\"\",\"{CATEGORY}\",{HELPER}}},10}},12}}",
        text.replace('"', "\"\"")
    );
    log_form_write_refused_xml(INNER, text, &data, CATEGORY, HELPER)
}

fn log_form_write_refused_xml(
    inner_clsid: &str,
    text: &str,
    data: &str,
    category: &str,
    helper: &str,
) -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-52\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\"/>\
<inner xmlns=\"http://v8.1c.ru/8.1/data/core\" xsi:type=\"Exception\" clsid=\"",
    );
    out.push_str(inner_clsid);
    out.push_str("\"><descr>");
    escape(text, &mut out);
    out.push_str("</descr><data>");
    out.push_str(&super::dlist::base64_lines(data.as_bytes()));
    out.push_str(&format!(
        "</data><category>{category}</category><uiHelperUUID>{helper}</uiHelperUUID><creationStack/></inner>\
<lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category>\
<creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>"
    ));
    out
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Counters {
    pub(crate) sin: u64,
    pub(crate) seq: u64,
    pub(crate) desc: u64,
    pub(crate) desc_seq: u64,
    pub(crate) anew: bool,
}

impl Counters {
    fn add(&mut self, c: (u64, u64)) -> Result<(), QueryError> {
        match (self.sin.checked_add(c.0), self.seq.checked_add(c.1)) {
            (Some(sin), Some(seq)) => {
                self.sin = sin;
                self.seq = seq;
                Ok(())
            }
            _ => Err(QueryError::Request(
                "the counters of the changes (sin, seq) overflow".into(),
            )),
        }
    }
}

fn saves_list_settings(o: &Opened, method: &str) -> bool {
    list_of_method(o, method, "saveCurrentSelectedSettings").is_some()
        || list_of_method(o, method, "deleteCurrentUserSettings").is_some()
}

const LIST_SETTINGS_EVENTS: [&str; 4] = [
    "OnSaveUserSettingsAtServer",
    "BeforeLoadUserSettingsAtServer",
    "OnLoadUserSettingsAtServer",
    "OnUpdateUserSettingSetAtServer",
];

pub(crate) fn list_settings_events(cfg: &md_model::Configuration, form: brace::Guid) -> bool {
    let text = super::descr::form_xml_text(cfg, form).unwrap_or_default();
    LIST_SETTINGS_EVENTS
        .iter()
        .any(|e| text.contains(&format!("<Event name=\"{e}\"")))
}

pub(crate) fn list_settings_object(o: &Opened, table: &str) -> Option<String> {
    let form = o.settings_key.as_deref()?;
    let purpose = o.form.form.purpose();
    Some(if purpose.is_empty() {
        format!("{form}.{table}")
    } else {
        format!("{form}.{table}/{purpose}")
    })
}

fn save_current_list_settings(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    method: &str,
    l: &super::rows::ListRef,
) -> Result<(), QueryError> {
    let cfg: &md_model::Configuration = &app.model().config;
    let table = method
        .strip_prefix("item::")
        .and_then(|m| m.strip_suffix("::saveCurrentSelectedSettings"))
        .unwrap_or_default();
    let Some(object) = list_settings_object(o, table) else {
        return Err(unobserved(
            "saveCurrentSelectedSettings of a list of a form of the platform",
        ));
    };
    if keeps_unread_settings(app, ex, o, table, l) {
        eprintln!(
            "yellowcode: {object}: the user settings of the list are not saved: those kept are not read whole and would be lost"
        );
        return Ok(());
    }
    if list_settings_events(cfg, l.form) {
        return Err(unobserved(
            "saveCurrentSelectedSettings of a list whose form handles the events of its user settings",
        ));
    }
    let form_text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
    let wire = super::dlist::current_user_settings(cfg, &form_text, l)?;
    let file = super::rows::stored_user_settings_of(&wire)?;
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let user = match ex.call_global("ИмяПользователя", &mut []).map_err(failed)? {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let stored = |e: String| QueryError::Code(format!("saveCurrentSelectedSettings: {e}"));
    if appobj::can_save_user_data(app, ex) {
        appobj::save_system_settings_text(
            app,
            ex,
            &format!("{object}/КлючТекущихПользовательскихНастроек"),
            "",
            &user,
            "{\"U\"}",
        )
        .map_err(stored)?;
    }
    appobj::save_system_settings_parts(
        app,
        ex,
        &format!("{object}/ТекущиеПользовательскиеНастройки"),
        "",
        &user,
        "{\"#\",f099bb57-e8a1-4f0e-928a-13f46a57e9b0,\r\n{#file:f0000000001}\r\n}",
        std::slice::from_ref(&file),
    )
    .map_err(stored)?;
    *l.written.borrow_mut() = Some(file);
    Ok(())
}

fn keeps_unread_settings(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    table: &str,
    l: &super::rows::ListRef,
) -> bool {
    let Some(form) = o.settings_key.as_deref() else {
        return false;
    };
    let cfg: &md_model::Configuration = &app.model().config;
    let text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
    let purpose = o.form.form.purpose();
    let place = (form, table, purpose.as_str());
    match super::dlist::kept_user_settings(app, ex, cfg, place, l.form, &text, &l.attr) {
        Ok(None) => false,
        Ok(Some(_)) => (o.form.form.attribute(&l.attr))
            .is_some_and(|v| crate::items::list_settings_refused(&v)),
        Err(unread) if unread.file.is_some() && unread.file == *l.written.borrow() => false,
        Err(unread) => !unread.order_alone || l.user_order.borrow().is_empty(),
    }
}

fn delete_current_list_settings(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    method: &str,
) -> Result<(), QueryError> {
    let table = method
        .strip_prefix("item::")
        .and_then(|m| m.strip_suffix("::deleteCurrentUserSettings"))
        .unwrap_or_default();
    let Some(object) = list_settings_object(o, table) else {
        return Ok(());
    };
    if !appobj::can_save_user_data(app, ex) {
        return Ok(());
    }
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let user = match ex.call_global("ИмяПользователя", &mut []).map_err(failed)? {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    for name in [
        "КлючТекущихПользовательскихНастроек",
        "ТекущиеПользовательскиеНастройки",
    ] {
        appobj::delete_system_settings_record(app, ex, &format!("{object}/{name}"), "", &user)
            .map_err(|e| QueryError::Code(format!("deleteCurrentUserSettings: {e}")))?;
    }
    Ok(())
}

fn save_dl_setting_on_server(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    method: &str,
    l: &super::rows::ListRef,
    args: &[Arg],
) -> Result<(), QueryError> {
    if args.len() != 3 {
        return Ok(());
    }
    let cfg: &md_model::Configuration = &app.model().config;
    let val = |idx: usize| -> Value {
        match args.get(idx) {
            Some(Arg::Val(v)) => v.clone(),
            Some(Arg::Place(p)) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        }
    };
    let text_of_arg = |v: Value| match v {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let object_key = text_of_arg(val(0));
    let settings_key = text_of_arg(val(1));
    let description = val(2);
    if object_key.is_empty() {
        return Ok(());
    }
    let table = method
        .strip_prefix("item::")
        .and_then(|m| m.strip_suffix("::saveSetting"))
        .unwrap_or_default();
    let Some(object) = list_settings_object(o, table) else {
        return Err(unobserved(
            "saveSetting of a list of a form of the platform",
        ));
    };
    if list_settings_events(cfg, l.form) {
        return Err(unobserved(
            "saveSetting of a list whose form handles the events of its user settings",
        ));
    }
    if keeps_unread_settings(app, ex, o, table, l) {
        eprintln!(
            "yellowcode: {object}: the variant {settings_key} of the settings of the list is not saved: those kept are not read whole"
        );
        return Err(QueryError::Code(
            "Настройки списка не сохранены: Yellowcode не смог полностью прочитать прежние настройки этого списка, \
сохранение удалило бы их."
                .into(),
        ));
    }
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let stored = |e: String| QueryError::Code(format!("saveSetting: {e}"));
    let user = match ex.call_global("ИмяПользователя", &mut []).map_err(failed)? {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let can_save = appobj::can_save_user_data(app, ex);
    if !can_save {
        return Err(unobserved(
            "saveSetting of a list without the right to save the data of the user",
        ));
    }
    let presentation = match &description {
        Value::Undefined | Value::Null => None,
        d => Some(match ex.get_member(d, "Представление").map_err(failed)? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        }),
    };
    let form_text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
    let wire = super::dlist::current_user_settings(cfg, &form_text, l)?;
    let file = super::rows::stored_user_settings_of(&wire)?;
    appobj::save_settings_parts_in(
        app,
        ex,
        "DynListSettings",
        &object_key,
        &settings_key,
        &user,
        presentation.as_deref(),
        "{\"#\",f099bb57-e8a1-4f0e-928a-13f46a57e9b0,\r\n{#file:f0000000001}\r\n}",
        std::slice::from_ref(&file),
    )
    .map_err(stored)?;
    appobj::save_system_settings_text(
        app,
        ex,
        &format!("{object}/КлючТекущихПользовательскихНастроек"),
        "",
        &user,
        &internal_string(Some(&settings_key)),
    )
    .map_err(stored)?;
    *l.written.borrow_mut() = Some(file);
    {
        appobj::delete_system_settings_record(
            app,
            ex,
            &format!("{object}/ТекущиеПользовательскиеНастройки"),
            "",
            &user,
        )
        .map_err(stored)?;
    }
    Ok(())
}

fn internal_string(v: Option<&str>) -> String {
    match v {
        Some(t) => format!("{{\"S\",\"{}\"}}", t.replace('"', "\"\"")),
        None => "{\"U\"}".to_string(),
    }
}

fn load_list_setting(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    method: &str,
    l: &super::rows::ListRef,
    args: &[Arg],
) -> Result<bool, QueryError> {
    let cfg: &md_model::Configuration = &app.model().config;
    let val = |idx: usize| -> Value {
        match args.get(idx) {
            Some(Arg::Val(v)) => v.clone(),
            Some(Arg::Place(p)) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        }
    };
    let text_of_arg = |v: Value| match v {
        Value::String(s) => Some(s.to_string_lossy()),
        _ => None,
    };
    if args.len() != 3 {
        return Err(unobserved(format!(
            "loadSetting of a list with {} parameters",
            args.len()
        )));
    }
    let object_key = text_of_arg(val(0)).unwrap_or_default();
    let settings_key = text_of_arg(val(1));
    let table = method
        .strip_prefix("item::")
        .and_then(|m| m.strip_suffix("::loadSetting"))
        .unwrap_or_default();
    let Some(object) = list_settings_object(o, table) else {
        return Err(unobserved(
            "loadSetting of a list of a form of the platform",
        ));
    };
    if list_settings_events(cfg, l.form) {
        return Err(unobserved(
            "loadSetting of a list whose form handles the events of its user settings",
        ));
    }
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let stored = |e: String| QueryError::Code(format!("loadSetting: {e}"));
    let user = match ex.call_global("ИмяПользователя", &mut []).map_err(failed)? {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let can_save = appobj::can_save_user_data(app, ex);
    let mut loaded = false;
    if let Some(key) = settings_key.as_deref() {
        let files = appobj::settings_files_in(app, "DynListSettings", &object_key, key, &user)
            .map_err(stored)?;
        if let Some(files) = files.as_ref() {
            let Some(file) = files.iter().find(|(n, _)| n == "f0000000001") else {
                return Err(unobserved(
                    "loadSetting of a variant without the file of its settings",
                ));
            };
            let form_text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
            let v = super::dlist::stored_variant(cfg, &form_text, l, &file.1)?;
            let t = super::dlist::main_table(cfg, &l.main)?;
            let mut chosen = Vec::with_capacity(v.order.len());
            if v.order != [(t.order.to_string(), "Asc".to_string())] {
                for (field, kind) in v.order {
                    chosen.push((field, kind == "Desc"));
                }
            }
            *l.user_order.borrow_mut() = chosen;
            l.take_user_filter(Some(&v.user));
            *l.user_settings_xml.borrow_mut() = v.wire;
            *l.variant_xml.borrow_mut() = Some(v.all);
            *l.sent_settings.borrow_mut() = None;
            *l.written.borrow_mut() = Some(file.1.clone());
            *l.user_parts.borrow_mut() = None;
            loaded = true;
        }
    }
    if can_save {
        appobj::save_system_settings_text(
            app,
            ex,
            &format!("{object}/КлючТекущихПользовательскихНастроек"),
            "",
            &user,
            &internal_string(settings_key.as_deref()),
        )
        .map_err(stored)?;
    }
    if can_save {
        appobj::delete_system_settings_record(
            app,
            ex,
            &format!("{object}/ТекущиеПользовательскиеНастройки"),
            "",
            &user,
        )
        .map_err(stored)?;
    }
    Ok(loaded)
}

fn list_of_method<'a>(o: &'a Opened, method: &str, what: &str) -> Option<&'a super::rows::ListRef> {
    let item = method
        .strip_prefix("item::")?
        .strip_suffix(what)?
        .strip_suffix("::")?;
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    flat.iter()
        .filter(|(_, name, _)| name == item)
        .find_map(|(id, _, _)| o.lists.iter().find(|l| l.table == *id))
}

pub(crate) fn current_row(request: &str, table: i32) -> Option<(String, String)> {
    let doc = xml_tree::parse(request.trim_start_matches('\u{feff}')).ok()?;
    current_row_of(doc.root_element(), table)
}

pub(crate) fn current_row_of(r: Node, table: i32) -> Option<(String, String)> {
    let dd = child(r, "dd")?;
    let id = table.to_string();
    let t = dd.children().find(|c| {
        c.is_element() && c.tag_name().name() == "t" && c.attribute("id") == Some(id.as_str())
    })?;
    let cr = child(t, "cr")?;
    let whole = verbatim(cr);
    let inner = whole
        .find('>')
        .filter(|k| !whole[..*k].ends_with('/'))
        .and_then(|k| whole.rfind("</").map(|e| whole[k + 1..e].to_string()))
        .unwrap_or_default();
    Some((cr.attribute((NS_XSI, "type"))?.to_string(), inner))
}

fn quick_items_again(cfg: &Configuration, l: &super::rows::ListRef) -> Result<String, QueryError> {
    let Some(q) = l.quick.borrow().clone() else {
        return Ok(String::new());
    };
    let mut out = String::new();
    for id in q.deleted() {
        out.push_str(&format!("<lf:elemcs type=\"1\" id=\"{id}\"/>"));
    }
    let desc = super::descr::form_desc(cfg, l.form).ok_or_else(|| {
        unobserved("the user filter items of a list of a form without its description")
    })?;
    let form_text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
    let next = q.next();
    let (xml, made) =
        super::dlist::user_settings_elchs(cfg, &desc, &form_text, Some(&q.data_path), || {
            Some(next - 1)
        });
    out.push_str(&xml);
    *l.quick.borrow_mut() = made.into_iter().next();
    Ok(out)
}

fn with_opening_dlp(dd: &str, table: i32, dlp: &str) -> String {
    let open_t = format!("<t id=\"{table}\">");
    if dlp.is_empty() {
        return dd.to_string();
    }
    let Some(a) = dd.find(&open_t) else {
        return dd.to_string();
    };
    let Some(end_t) = dd[a..].find("</t>").map(|e| a + e) else {
        return dd.to_string();
    };
    let Some(d0) = dd[a..end_t].find("<dlp ").map(|e| a + e) else {
        return dd.to_string();
    };
    let Some(d1) = dd[d0..end_t]
        .find("</dlp>")
        .map(|e| d0 + e + "</dlp>".len())
    else {
        return dd.to_string();
    };
    format!("{}{dlp}{}", &dd[..d0], &dd[d1..])
}

fn changes_of<'a, 'i>(r: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    r.children().find(|c| {
        c.is_element()
            && matches!(c.tag_name().name(), "props" | "pchs")
            && c.children().any(|k| {
                k.is_element() && k.tag_name().namespace() == Some("http://v8.1c.ru/8.2/uobjects")
            })
    })
}

fn asked_node<'a, 'i>(root: Node<'a, 'i>) -> Node<'a, 'i> {
    if changes_of(root).is_some() {
        return root;
    }
    let mut at = root;
    for name in ["findRequest", "request"] {
        at = child(at, name).unwrap_or(at);
    }
    at
}

pub(crate) fn form_of_props(body: &[u8]) -> Option<Vec<String>> {
    let text = std::str::from_utf8(body).ok()?;
    if !text.contains("<props") && !text.contains("<pchs") {
        return None;
    }
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let r = asked_node(doc.root_element());
    changes_of(r)?;
    Some(names_of(r))
}

pub(crate) struct Asked {
    pub(crate) names: Vec<String>,
    pub(crate) sin: u64,
    pub(crate) seq: u64,
    pub(crate) saves_settings: bool,
    pub(crate) method: String,
}

pub(crate) fn asked(body: &[u8]) -> Option<Asked> {
    let text = std::str::from_utf8(body).ok()?;
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let r = asked_node(doc.root_element());
    let counter = |name: &str| {
        r.children()
            .filter(|c| matches!(c.tag_name().name(), "props" | "pchs"))
            .find_map(|p| p.attribute(name))
            .and_then(|v| v.parse().ok())
            .unwrap_or_default()
    };
    let method = child(r, "prm").and_then(|p| p.attribute("name"));
    Some(Asked {
        names: names_of(r),
        sin: counter("sin"),
        seq: counter("seq"),
        saves_settings: method.is_some_and(|m| {
            m == SAVE_SETTING
                || m.starts_with("item::") && m.ends_with("::saveCurrentSelectedSettings")
        }),
        method: method.unwrap_or_default().to_string(),
    })
}

pub(crate) fn without_changes(body: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(body);
    let cut = text.find("<pchs").and_then(|a| {
        let end = text.rfind("</pchs>")? + "</pchs>".len();
        (a < end).then(|| format!("{}<pchs/>{}", &text[..a], &text[end..]))
    });
    cut.map_or_else(|| body.to_vec(), String::into_bytes)
}

fn names_of(r: Node) -> Vec<String> {
    let names = ["fid", "formuuid", "rKey", "key"];
    let elements = names
        .iter()
        .filter_map(|n| child(r, n))
        .map(|f| text_of(f).trim().to_string());
    let attributes = names
        .iter()
        .filter_map(|n| r.attribute(*n))
        .map(|k| k.trim().to_string());
    elements
        .chain(attributes)
        .filter(|t| !t.is_empty())
        .collect()
}

pub(crate) fn take_props(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    counters: &mut Counters,
    body: &[u8],
) -> Result<(), QueryError> {
    let ext_active = super::extmd::active_ext();
    let cfg: &Configuration = ext_active
        .as_deref()
        .map(|e| e.overlay_cfg.as_ref())
        .unwrap_or(&app.model().config);
    let text = parse(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let Some(p) = changes_of(asked_node(doc.root_element())) else {
        return Ok(());
    };
    if child(p, "structure").is_none() {
        return Err(unobserved(
            "the data of a form that are not those of its attributes",
        ));
    }
    apply_pchs(ex, cfg, o, counters, p, "").map(|_| ())
}

fn list_settings_alone(p: Node) -> bool {
    let Some(s) = child(p, "structure") else {
        return false;
    };
    let alone = |v: &Node| {
        let mut given = v.children().filter(|c| c.is_element());
        let (Some(list), None) = (given.next(), given.next()) else {
            return false;
        };
        list.tag_name().name() == "DynamicList"
            && child(list, "SettingsComposer").is_some_and(|c| {
                c.children()
                    .filter(|c| c.is_element())
                    .all(|c| matches!(c.tag_name().name(), "userSettings" | "emptyUserSettings"))
            })
            && list
                .children()
                .filter(|c| c.is_element())
                .all(|c| matches!(c.tag_name().name(), "SettingsComposer" | "ChangesVersion"))
    };
    let values = value_children(s);
    !values.is_empty() && values.iter().all(alone)
}

fn apply_pchs(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    counters: &mut Counters,
    p: Node,
    method: &str,
) -> Result<bool, QueryError> {
    let at = std::cell::Cell::new(0);
    let taken = apply_given(ex, cfg, o, counters, p, method, &at);
    if let Err(e) = &taken {
        note_not_taken(ex, cfg, o, p, at.get(), Some(e));
    }
    if taken.is_err()
        && let Some(field) = tell_typed(ex, o, p)
    {
        o.form.form.changes_refused(&field);
    }
    taken
}

fn note_not_taken(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    p: Node,
    from: usize,
    e: Option<&QueryError>,
) {
    let d = &o.descr;
    let (Some(s), Some(root)) = (child(p, "structure"), d.structure("root")) else {
        return;
    };
    let vals = value_children(s);
    let places = positions(s, vals.len());
    let mut values = Vec::new();
    for (k, (pos, v)) in places.into_iter().zip(&vals).enumerate().skip(from) {
        let (name, ty) = match root.fields.get(pos) {
            Some(f) => (f.name.clone().unwrap_or_default(), Some(&f.ty)),
            None => {
                let changes = o.form.form.attribute_changes();
                let added = changes.added.get(pos - root.fields.len());
                (added.map(|a| a.name.clone()).unwrap_or_default(), None)
            }
        };
        let Some(cur) = o.form.form.attribute(&name) else {
            continue;
        };
        let main = o.main.as_deref() == Some(name.as_str());
        let object = main && crate::data::written_to_base(ex, &cur);
        let fields = match ty {
            Some(FieldKind::Object(path)) if d.collection(path).is_none() => d.structure(path),
            _ => None,
        };
        if gives_rows(*v) {
            let refused = e.filter(|_| k == from).map(refused_field);
            let table = refused.filter(|f| f.contains('.')).or_else(|| {
                let given = value_children(*v);
                let st = fields?;
                let at = (positions(*v, given.len()).into_iter().zip(&given))
                    .find_map(|(q, g)| st.fields.get(q).filter(|_| gives_rows(*g)))?;
                at.name_ru.clone().or_else(|| at.name.clone())
            });
            let field = match table {
                Some(t) if main => t,
                Some(t) => format!("{name}.{t}"),
                None => name.clone(),
            };
            o.form
                .form
                .lines_lost(field, object && !is_new_object(ex, &cur));
        }
        match (fields, ty) {
            (Some(st), Some(FieldKind::Object(path))) if object => {
                let given = value_children(*v);
                for (q, g) in positions(*v, given.len()).into_iter().zip(&given) {
                    let Some(f) = st.fields.get(q) else { continue };
                    let (Some(field), FieldKind::Value(t)) =
                        (f.name_ru.as_deref().or(f.name.as_deref()), &f.ty)
                    else {
                        continue;
                    };
                    let closed = (o.rights)
                        .field_imode_of(path, f.name.as_deref(), f.name_ru.as_deref())
                        .is_some();
                    if closed || READ_ONLY.contains(&field) {
                        continue;
                    }
                    let Ok(stays) = ex.get_member(&cur, field) else {
                        continue;
                    };
                    if !is_given(ex, cfg, t, *g, &stays) {
                        values.push(crate::form::NotTaken {
                            attribute: name.clone(),
                            field: Some(field.to_string()),
                            stays,
                        });
                    }
                }
            }
            (_, Some(FieldKind::Value(t))) if !is_given(ex, cfg, t, *v, &cur) => {
                values.push(crate::form::NotTaken {
                    attribute: name.clone(),
                    field: None,
                    stays: cur,
                });
            }
            _ => {}
        }
    }
    o.form.form.values_lost(values);
}

const READ_ONLY: [&str; 4] = [
    "ВерсияДанных",
    "Ссылка",
    "ИсходныйКлючЗаписи",
    "ИдентификаторТипаОтчета",
];

fn storage_stays(
    ex: &mut Execution,
    t: &FieldType,
    v: Node,
    now: &Value,
) -> Result<bool, QueryError> {
    if t.ids != [super::descr::VALUE_STORAGE] {
        return Ok(false);
    }
    let stays = if is_nil(v) {
        matches!(now, Value::Null | Value::Undefined)
            || super::query::is_of(now, "ХранилищеЗначения")
                && matches!(
                    ex.call_method(now, "Получить", &mut [], true)
                        .map_err(code)?,
                    Value::Undefined
                )
    } else {
        let mut was = String::new();
        super::query::write_field_value(&mut was, ex, t, now)?;
        let was = match was.as_str() {
            "<uo:v/>" => Some(""),
            w => (w.strip_prefix("<uo:v>")).and_then(|x| x.strip_suffix("</uo:v>")),
        };
        let bare = |t: &str| t.split_ascii_whitespace().collect::<String>();
        !v.children().any(|c| c.is_element()) && was.is_some_and(|w| bare(&text_of(v)) == bare(w))
    };
    if stays {
        return Ok(true);
    }
    Err(unobserved(format!(
        "a value of the type {} in the changes of a call",
        super::descr::VALUE_STORAGE
    )))
}

fn is_given(ex: &mut Execution, cfg: &Configuration, t: &FieldType, v: Node, now: &Value) -> bool {
    let own_rule = t.ids == [super::descr::DYNAMIC_LIST]
        || t.ids == [super::descr::VALUE_LIST]
        || t.ids == [SPREADSHEET_TYPE]
        || super::descr::is_chart(t)
        || super::descr::settings_composer_type_id().is_some_and(|c| t.ids == [c])
        || crate::opaque::document_id(now).is_some()
        || super::query::text_document(ex, now).is_some()
        || super::query::is_of(now, "ФорматированнаяСтрока")
        || t.ids.is_empty();
    own_rule
        || storage_stays(ex, t, v, now).is_ok_and(|stays| stays)
        || decode(ex, cfg, t, v).is_ok_and(|given| crate::data::same_value(&given, now))
}

fn is_new_object(ex: &mut Execution, data: &Value) -> bool {
    crate::data::is_new_record(data)
        || (ex.get_member(data, "Ссылка").ok())
            .and_then(|r| appobj::values::refs::as_ref(&r).map(|r| r.is_empty()))
            .unwrap_or(false)
}

fn values_given_again(ex: &mut Execution, o: &Opened) -> Result<(), QueryError> {
    let (lost, told) = o.form.form.take_values_lost();
    let (mut missing, mut must) = (Vec::new(), false);
    for v in lost {
        let Some(cur) = o.form.form.attribute(&v.attribute) else {
            continue;
        };
        let now = match &v.field {
            Some(f) => ex.get_member(&cur, f).ok(),
            None => Some(cur.clone()),
        };
        if now.is_none_or(|now| !crate::data::same_value(&now, &v.stays)) {
            continue;
        }
        let filled = ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.stays.clone())]);
        must |= v.field.is_some()
            && is_new_object(ex, &cur)
            && !matches!(filled, Ok(Value::Bool(true)));
        missing.push(v);
    }
    if missing.is_empty() || told && !must {
        return Ok(());
    }
    let names: Vec<String> = (missing.iter())
        .map(|v| format!("«{}»", v.field.as_ref().unwrap_or(&v.attribute)))
        .collect();
    let names = names.join(", ");
    o.form.form.values_told(missing);
    Err(QueryError::Code(if must {
        format!(
            "Ничего не записано: введённые ранее значения полей не были приняты: {names}. Среди них есть пустые. Введите значения \
заново. Если поле должно остаться пустым, создайте новый объект заново."
        )
    } else {
        format!(
            "Ничего не записано: введённые ранее значения полей не были приняты, в форме остались прежние: {names}. Введите значения \
заново. Если нужны прежние, запишите ещё раз."
        )
    }))
}

fn gives_rows(v: Node) -> bool {
    v.descendants().any(|n| {
        matches!(n.tag_name().name(), "operations" | "items")
            && n.tag_name().namespace() == Some(super::xml::NS_UO)
            && n.first_element_child().is_some()
    })
}

fn refused_field(e: &QueryError) -> String {
    let told = e.told();
    let mut rest = told.as_str();
    let mut path: Vec<&str> = Vec::new();
    while let Some((name, after)) = rest.strip_prefix("Поле ").and_then(|t| t.split_once(": "))
    {
        path.push(name);
        rest = after;
    }
    path.join(".")
}

fn apply_given(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    counters: &mut Counters,
    p: Node,
    method: &str,
    at: &std::cell::Cell<usize>,
) -> Result<bool, QueryError> {
    let lost = |field: &str, e: QueryError| {
        o.form.form.changes_refused(field);
        e
    };
    let kept =
        list_of_method(o, method, "saveCurrentSelectedSettings").filter(|_| list_settings_alone(p));
    let mut left = false;
    if let Some(seq) = p.attribute("seq").and_then(|v| v.parse::<u64>().ok()) {
        counters.seq = counters.seq.max(seq);
    }
    if let Some(sin) = p.attribute("sin").and_then(|v| v.parse::<u64>().ok()) {
        counters.sin = counters.sin.max(sin);
    }
    if let Some(s) = child(p, "structure") {
        let d = &o.descr;
        let root = d
            .structure("root")
            .ok_or_else(|| unobserved("the root of the description"))?;
        let vals = value_children(s);
        for (k, pos) in positions(s, vals.len()).into_iter().enumerate() {
            at.set(k);
            let Some(v) = vals.get(k) else {
                return Err(QueryError::Request(format!("pchs: no attribute {pos}")));
            };
            let added_kind;
            let (name, ty): (String, &FieldKind) = match root.fields.get(pos) {
                Some(f) => (f.name.clone().unwrap_or_default(), &f.ty),
                None => {
                    let changes = o.form.form.attribute_changes();
                    if !changes.removed.is_empty() {
                        return Err(unobserved(
                            "the changes of an added attribute of a form whose code removed some",
                        ));
                    }
                    let Some(a) = changes.added.get(pos - root.fields.len()).cloned() else {
                        return Err(QueryError::Request(format!("pchs: no attribute {pos}")));
                    };
                    drop(changes);
                    added_kind = if let Some(path) = added_table(d, &a.name) {
                        FieldKind::Object(path)
                    } else {
                        let ft =
                            super::descr::added_type(cfg, ex, &a.types).map_err(|e| match e {
                                super::descr::DescrError::UnknownForm => {
                                    unobserved("the type of an added attribute")
                                }
                                super::descr::DescrError::Unobserved(w) => {
                                    QueryError::Unobserved(w)
                                }
                            })?;
                        FieldKind::Value(ft)
                    };
                    (a.name.clone(), &added_kind)
                }
            };
            let cur = o
                .form
                .form
                .attribute(&name)
                .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
            match ty {
                FieldKind::Object(path)
                    if d.structure(path).is_some() && d.collection(path).is_some() =>
                {
                    apply_root_record_set(ex, cfg, d, path, &cur, *v, &o.added_lines.lines)?;
                    if o.main.as_deref() == Some(name.as_str()) {
                        o.form.form.main_changed(false);
                    }
                }
                FieldKind::Object(path) if d.collection(path).is_some() => {
                    apply_collection(ex, cfg, d, path, &cur, *v)?
                }
                FieldKind::Object(path) => {
                    apply_structure(ex, cfg, d, path, &cur, *v, &o.rights, &o.added_lines.lines)?;
                    if o.main.as_deref() == Some(name.as_str()) {
                        o.form.form.main_changed(false);
                    }
                }
                FieldKind::Value(t) if t.ids == [super::descr::DYNAMIC_LIST] => {
                    let changed = v
                        .descendants()
                        .find(|n| n.tag_name().name() == "DynamicList")
                        .and_then(|n| n.attribute("ChangeState"))
                        .is_some_and(|s| s != "0");
                    if changed {
                        let l = o
                            .lists
                            .iter()
                            .find(|l| l.attr.eq_ignore_ascii_case(&name))
                            .ok_or_else(|| {
                                unobserved("the settings of a dynamic list changed in a call")
                            })?;
                        match super::rows::changed_settings(cfg, ex, l, &cur, *v) {
                            Err(QueryError::Unobserved(why))
                                if l.manual.is_some()
                                    && kept.is_some_and(|k| std::ptr::eq(k, l)) =>
                            {
                                eprintln!(
                                    "yellowcode: the settings of the list {name} the user chose are neither applied nor saved: {why}"
                                );
                                left = true;
                            }
                            done => {
                                done?;
                                super::list_quick::note_changed(&o.form.form, l.table, *v);
                            }
                        }
                    }
                    super::list_call::note_version(o, &name, *v);
                }
                FieldKind::Value(t) if t.ids == [super::descr::VALUE_LIST] => {
                    let mut given = String::from("<uo:v>");
                    for c in v.children().filter(|c| c.is_element()) {
                        super::dlist::write_xml(c, &mut given);
                    }
                    given.push_str("</uo:v>");
                    let mut kept = String::new();
                    super::query::write_xdto(&mut kept, ex, &cur)?;
                    if given != kept {
                        let val = decode(ex, cfg, t, *v).map_err(|e| of_field(&name, e))?;
                        o.form.form.set_attribute(&name, val);
                    }
                }
                FieldKind::Value(t) if t.ids == [super::descr::STANDARD_PERIOD] => {
                    let val = decode(ex, cfg, t, *v).map_err(|e| of_field(&name, e))?;
                    o.form.form.set_attribute(&name, val);
                }
                FieldKind::Value(_) if super::query::text_document(ex, &cur).is_some() => {
                    if !same_text(ex, &cur, *v) {
                        return Err(lost(
                            &name,
                            QueryError::Code(format!(
                                "Поле {name}: изменённый текст сервер пока не принимает. Набранное — в окне сообщений"
                            )),
                        ));
                    }
                }
                FieldKind::Value(_) if crate::opaque::document_id(&cur).is_some() => {
                    if !same_document(&cur, *v) {
                        return Err(lost(
                            &name,
                            QueryError::Code(format!(
                                "Поле {name}: изменённый текст с оформлением сервер пока не принимает. Набранное — в окне сообщений"
                            )),
                        ));
                    }
                }
                FieldKind::Value(t) if super::query::is_of(&cur, "ФорматированнаяСтрока") =>
                {
                    let same_type = xsi_type(*v).is_none_or(|x| x == "v8ui:FormattedString");
                    let stays = same_type
                        && !is_nil(*v)
                        && text_of(*v) == super::query::formatted_markup(ex, &cur)?;
                    if !stays {
                        let val = decode(ex, cfg, t, *v).map_err(|e| of_field(&name, e))?;
                        o.form.form.set_attribute(&name, val);
                    }
                }
                FieldKind::Value(t) if t.ids.len() == 1 && t.ids[0] == SPREADSHEET_TYPE => {
                    let Some(changes) = v.children().find(|c| {
                        c.is_element()
                            && c.tag_name().name() == "changes"
                            && c.tag_name().namespace() == Some(sheet_doc::xml::NS)
                    }) else {
                        return Err(lost(
                            &name,
                            unobserved(format!(
                                "the spreadsheet document {name} changed on the client"
                            )),
                        ));
                    };
                    if sheet_doc::changes::is_empty(changes) {
                        continue;
                    }
                    let doc = if sheet_doc::is_document(&cur) {
                        Some(cur.clone())
                    } else {
                        crate::opaque::made_sheet(ex, &cur).map_err(|e| lost(&name, code(e)))?
                    };
                    let applied = match &doc {
                        Some(d) => sheet_doc::changes::apply(d, changes),
                        None => Ok(false),
                    };
                    match applied {
                        Ok(true) => {}
                        Err(sheet_doc::changes::ChangesError::Unobserved(_)) | Ok(false)
                            if method == SAVE_SETTING =>
                        {
                            continue;
                        }
                        Ok(false) => {
                            return Err(lost(
                                &name,
                                unobserved(format!(
                                    "the spreadsheet document {name} changed on the client"
                                )),
                            ));
                        }
                        Err(sheet_doc::changes::ChangesError::Unobserved(w)) => {
                            return Err(lost(&name, unobserved(format!("{w} ({name})"))));
                        }
                        Err(sheet_doc::changes::ChangesError::Xml(w)) => {
                            return Err(lost(&name, QueryError::Request(w)));
                        }
                    }
                }
                FieldKind::Value(t) if super::descr::is_chart(t) => {
                    let changes = v
                        .children()
                        .find(|c| c.is_element() && c.tag_name().name() == "ChartChanges");
                    let empty = changes.is_some_and(|c| !c.children().any(|k| k.is_element()));
                    if !empty {
                        return Err(lost(
                            &name,
                            unobserved(format!("the chart {name} changed on the client")),
                        ));
                    }
                }
                FieldKind::Value(t)
                    if super::descr::settings_composer_type_id().is_some_and(|c| t.ids == [c]) =>
                {
                    if crate::opaque::type_name(&cur).is_none() {
                        apply_composer(ex, &cur, *v)?;
                    }
                }
                FieldKind::Value(t) => {
                    if o.rights.field_imode_of("root", Some(&name), None).is_some() {
                        continue;
                    }
                    if storage_stays(ex, t, *v, &cur).map_err(|e| of_field(&name, e))? {
                        continue;
                    }
                    let val = decode(ex, cfg, t, *v).map_err(|e| of_field(&name, e))?;
                    o.form.form.set_attribute(&name, val);
                }
            }
        }
    }
    Ok(left)
}

pub(crate) fn call(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    counters: &mut Counters,
    body: &[u8],
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<String, QueryError> {
    let ext_active = super::extmd::active_ext();
    let cfg: &Configuration = ext_active
        .as_deref()
        .map(|e| e.overlay_cfg.as_ref())
        .unwrap_or(&app.model().config);
    let text = parse(body)?;
    if o.form_id == super::sysform_help::HELP_FORM_ID {
        return super::sysform_help::call(&text);
    }
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let prm = child(r, "prm").ok_or_else(|| QueryError::Request("call: no prm".into()))?;
    *o.dd.borrow_mut() = child(r, "dd").map(canonical).unwrap_or_default();
    let method = prm
        .attribute("name")
        .ok_or_else(|| QueryError::Request("call: no method name".into()))?
        .to_string();
    if super::sysform_history::is_history_id(&o.form_id) {
        return super::sysform_history::call(app, ex, o, &text, &method);
    }
    if super::sysform_history_filter::is_filter_id(&o.form_id) {
        return super::sysform_history_filter::call_filter(app, ex, o, &text, &method);
    }
    let save_list_settings = saves_list_settings(o, &method);
    let save_dl_setting = list_of_method(o, &method, "saveSetting");
    let update_dl_user_settings = list_of_method(o, &method, "updateUserSettingsFormElements");
    let standard = list_of_method(o, &method, "standardSettings");
    let load_setting = list_of_method(o, &method, "loadSetting");
    if method != WRITE
        && method != READ
        && method != SET_FO_PARAMS
        && method != FILL_CHECK
        && method != super::compose::COMPOSE
        && method != super::compose::CHECK
        && method != super::compose::CANCEL_BACKGROUND
        && method != super::compose::STANDARD
        && method != super::compose::DELETE_USER_SETTINGS
        && method != super::compose::SAVE_SELECTED
        && method != super::compose::UPDATE_USER_SETTINGS
        && method != super::report_form::LOAD_VARIANT
        && method != super::report_form::SAVE_VARIANT
        && method != super::report_form::COMPACT_VIEW_MODE
        && method != super::report_form::CLEAR_CHARTS
        && method != super::report_form::SAVE_USER_SETTINGS
        && method != super::report_form::LOAD_USER_SETTINGS
        && method != super::report_form::CHECK_STANDARD_VARIANT
        && method != SAVE_SETTING
        && !save_list_settings
        && save_dl_setting.is_none()
        && update_dl_user_settings.is_none()
        && standard.is_none()
        && load_setting.is_none()
        && !o.declares(&method, true)
    {
        return Err(QueryError::Request(format!(
            "call: {method} is not a server method of the form"
        )));
    }
    if method != super::compose::SAVE_SELECTED
        && o.form
            .form
            .report_state()
            .as_ref()
            .is_some_and(|r| r.broken)
    {
        return Err(QueryError::Code(
            "Вариант отчета применен не полностью из-за ошибки. Закройте отчет и откройте его заново.".into(),
        ));
    }
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    let all_lost = |ex: &mut Execution, e: QueryError| {
        if let Some(p) = child(r, "pchs") {
            note_not_taken(ex, cfg, o, p, 0, None);
        }
        e
    };
    let ItemChanges {
        generating,
        refused: look_refused,
    } = match child(r, "elchs") {
        Some(e) => apply_elchs(
            ex,
            o,
            &flat,
            e,
            method == super::report_form::LOAD_VARIANT
                || method == super::report_form::SAVE_VARIANT,
        )
        .map_err(|e| all_lost(ex, e))?,
        None => ItemChanges::default(),
    };
    let selected = apply_selected(o, &flat, r).map_err(|e| all_lost(ex, e))?;
    let given_rows = apply_current(o, &flat, r);
    let given_list_rows = match items_of(o) {
        Some(items) => super::list_call::seed_rows(ex, o, items, &flat, r),
        None => Vec::new(),
    };
    let states = seed_states(o, &flat, r);
    let settings_left = match child(r, "pchs") {
        Some(p) => apply_pchs(ex, cfg, o, counters, p, &method)?,
        None => false,
    };
    if let Some(e) = look_refused {
        return Err(unobserved(format!(
            "{}. Данные формы приняты, повторите действие",
            e.told()
        )));
    }
    if method == WRITE {
        values_given_again(ex, o)?;
    }
    o.form
        .form
        .seed_current_item(current_of_request(o, &flat, r));
    o.form.form.seed_modified(None);
    o.form.form.seed_data_locked(client_locked(r));
    if method == WRITE {
        o.form.form.seed_modified(Some(client_modified(r)));
        return write(app, ex, o, counters, r, prm, &flat, pictures);
    }
    let mut args = Vec::new();
    for p in prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        args.push(match param_arg(ex, p)? {
            Arg::Omitted => Arg::Place(Place::temp(o.form.default_argument(&method, args.len()))),
            given => given,
        });
    }
    let before = snapshot_before(ex, o)?;
    let items_before = item_state(o, &flat);
    let password_before = password_state(o);
    let colors_before =
        super::created::item_colors(ex, &o.form, &o.spec_items, &flat, o.created_base);
    let made_before = super::created::made_items(&o.form, &o.spec_items, o.created_base);
    let made_state_before = made_state(&made_before);
    let appearance_before = form_appearance(ex, o)?;
    let commands_before = o.form.form.added_commands_count();
    let command_edits_before = o.form.form.command_edits();
    let user_settings_modified_before = user_settings_modified(o);
    let actions_before = other_actions(o);
    let members_before = member_state(o);
    let handlers_before = set_handlers(o)?;
    let mut variant: Option<super::report_form::LoadedVariant> = None;
    let mut user_settings_saved = false;
    let mut updated_us: Option<super::report_form::UpdatedUserSettings> = None;
    let mut loaded_variant = false;
    let mut composed = false;
    let mut new_rrvm: Option<&'static str> = None;
    let saving_before = saving_now(o);
    let title_before = o.form.form.title_now();
    let read_only_before = o.form.form.read_only();
    o.form.form.take_read_only_set();
    let dynamic_lists_before = super::list_call::begin(ex, o);
    let AddedBefore {
        created: created_before,
        structure: structure_before,
        attributes: attributes_before,
    } = AddedBefore::of(ex, o);
    let lists_before = match items_of(o) {
        Some(all) => super::choice_list::changed_lists(ex, all, &flat)?,
        None => Vec::new(),
    };
    let hidden_before = super::fo::hidden(cfg, ex, &o.described(cfg), &o.form.form.fo_params());
    let pages_before = super::query::page_states(&o.spec_items, &o.form);
    let mut of_form = false;
    let renewed = o.form.renew(ex);
    if method.contains("::")
        && let Err(e) = &renewed
    {
        return Err(raised(o, e));
    }
    let ret = if method == SET_FO_PARAMS {
        let params = fo_params_of(ex, &args)?;
        o.form.form.set_fo_params(params);
        let now = super::fo::hidden(cfg, ex, &o.described(cfg), &o.form.form.fo_params());
        if now == hidden_before {
            Value::Undefined
        } else {
            Value::Bool(true)
        }
    } else if method == READ {
        reread(ex, o)?;
        o.form.form.read_anew(o.main.as_deref().unwrap_or_default());
        form_refilled(o, o.form.form.take_refilled().saturating_add(1));
        Value::Undefined
    } else if method == FILL_CHECK {
        Value::Bool(fill_check(ex, cfg, o)?)
    } else if method == super::compose::CHECK {
        super::compose::check(ex, cfg, o, args.len())?;
        Value::Undefined
    } else if method == super::compose::CANCEL_BACKGROUND {
        if !args.is_empty() {
            return Err(unobserved("cancelBackgroundExecution with parameters"));
        }
        Value::Undefined
    } else if method == super::compose::STANDARD {
        super::compose::standard(ex, cfg, o, args.len())?;
        Value::Undefined
    } else if method == super::report_form::LOAD_VARIANT {
        variant = Some(load_variant(app, ex, o, &args)?);
        Value::Undefined
    } else if method == super::report_form::SAVE_VARIANT {
        variant = Some(save_variant(app, ex, o, &args)?);
        Value::Undefined
    } else if method == super::report_form::COMPACT_VIEW_MODE {
        new_rrvm = Some(super::report_form::compact_view_mode(
            app,
            ex,
            o,
            &args,
            child(r, "dd"),
        )?);
        Value::Undefined
    } else if method == super::report_form::CHECK_STANDARD_VARIANT {
        Value::Bool(super::report_form::check_standard_variant(app, o, &args)?)
    } else if method == super::report_form::CLEAR_CHARTS {
        super::report_form::clear_charts_saved_appearance(ex, cfg, o, &args)?;
        Value::Undefined
    } else if method == super::report_form::SAVE_USER_SETTINGS {
        user_settings_saved = super::report_form::save_user_settings(app, ex, o, &args)?;
        Value::Undefined
    } else if method == super::report_form::LOAD_USER_SETTINGS {
        updated_us = Some(super::report_form::load_user_settings(app, ex, o, &args)?);
        Value::Undefined
    } else if method == super::compose::SAVE_SELECTED {
        if !args.is_empty() {
            return Err(unobserved("saveCurrentSelectedSettings with parameters"));
        }
        super::report_form::save_last_settings(app, ex, o)?;
        Value::Undefined
    } else if method == super::compose::DELETE_USER_SETTINGS {
        if !args.is_empty() {
            return Err(unobserved("deleteCurrentUserSettings with parameters"));
        }
        super::report_form::delete_last_settings(app, ex, o)?;
        Value::Undefined
    } else if method == super::compose::COMPOSE {
        let vals: Vec<Value> = args
            .iter()
            .map(|a| match a {
                Arg::Val(v) => v.clone(),
                Arg::Place(p) => p.temp_value().unwrap_or_default(),
                _ => Value::Undefined,
            })
            .collect();
        composed =
            super::compose::compose(ex, cfg, o, &vals)? == super::compose::ComposeOutcome::Composed;
        Value::Undefined
    } else if method == SAVE_SETTING {
        save_setting(app, ex, o, &args)?;
        Value::Undefined
    } else if let Some(l) = save_dl_setting {
        if let Err(QueryError::Unobserved(why)) = l.may_give_rows() {
            return Err(QueryError::Raised(format!(
                "Настройки списка не сохранены: {why}"
            )));
        }
        save_dl_setting_on_server(app, ex, o, &method, l, &args)?;
        Value::Undefined
    } else if method == super::compose::UPDATE_USER_SETTINGS {
        updated_us = super::report_form::update_user_settings_elchs(app, ex, o, &args)?;
        Value::Undefined
    } else if let Some(l) = list_of_method(o, &method, "saveCurrentSelectedSettings") {
        if !args.is_empty() {
            return Err(unobserved(
                "saveCurrentSelectedSettings of a list with parameters",
            ));
        }
        if !settings_left && l.may_give_rows().is_ok() {
            save_current_list_settings(app, ex, o, &method, l)?;
        }
        Value::Undefined
    } else if list_of_method(o, &method, "deleteCurrentUserSettings").is_some() {
        if !args.is_empty() {
            return Err(unobserved(
                "deleteCurrentUserSettings of a list with parameters",
            ));
        }
        delete_current_list_settings(app, ex, o, &method)?;
        Value::Undefined
    } else if let Some(l) = load_setting {
        if load_list_setting(app, ex, o, &method, l, &args)?
            && let Some(wire) = l.variant_xml.borrow().as_deref()
        {
            super::list_quick::note_variant(&o.form.form, l.table, wire);
            loaded_variant = true;
        }
        Value::Undefined
    } else if let Some(l) = standard {
        l.user_order.borrow_mut().clear();
        l.take_user_filter(None);
        *l.user_settings_xml.borrow_mut() = None;
        *l.variant_xml.borrow_mut() = None;
        *l.sent_settings.borrow_mut() = None;
        *l.user_parts.borrow_mut() = None;
        Value::Undefined
    } else if save_list_settings || update_dl_user_settings.is_some() {
        Value::Undefined
    } else if super::sysform_storage::is_storage_form_id(&o.form_id) {
        super::sysform_storage::call_method(ex, o, &method, &args)?
    } else if o.form.form.take_skipped() {
        Value::Undefined
    } else {
        of_form = true;
        o.form.form.seed_modified(Some(client_modified(r)));
        let called = match renewed {
            Ok(()) => o.form.call(ex, &method, &mut args),
            Err(e) => Err(e),
        };
        form_refilled(o, o.form.form.take_refilled());
        match called {
            Ok(v) => v,
            Err(e) => {
                if let Some(dd) = child(r, "dd") {
                    let mut t = dd_echo(dd);
                    if let Ok(Some(id)) = assigned_current_id(o, &flat) {
                        t = with_current_item(&t, id);
                    }
                    let pages: Vec<(i32, String)> =
                        super::query::page_states(&o.spec_items, &o.form)
                            .into_iter()
                            .filter(|p| !pages_before.contains(p))
                            .collect();
                    t = with_pages(&t, &pages);
                    for (id, row) in changed_current(cfg, o, &given_rows).unwrap_or_default() {
                        t = with_current_row(&t, id, row.as_ref()).unwrap_or(t);
                    }
                    if let Some(items) = items_of(o) {
                        for (id, row) in
                            super::list_call::assigned_rows(ex, items, &given_list_rows)
                        {
                            let v85 = super::generated::is_version_85(cfg);
                            t = super::list_call::with_assigned_row(&t, id, &row, v85);
                        }
                    }
                    for (id, st) in &states {
                        if let Ok(shs) = st.write(ex) {
                            t = crate::state_presentation::with_state(&t, *id, &shs);
                        }
                    }
                    if let Some(m) = o.form.form.assigned_modified() {
                        t = with_modified(&t, m);
                    }
                    t = with_data_locked(&t, o.form.form.data_locked());
                    *o.dd.borrow_mut() = canonical_text(&t, |p| dd.lookup_namespace_uri(Some(p)));
                }
                return Err(raised(o, &e));
            }
        }
    };
    if let Some((l, std)) = update_dl_user_settings
        .map(|l| (l, false))
        .or(standard.map(|l| (l, true)))
        .or(load_setting.filter(|_| loaded_variant).map(|l| (l, false)))
    {
        updated_us = super::list_quick::update(cfg, ex, o, l, std)?;
    }
    let rows_changed = changed_current(cfg, o, &given_rows)?;
    let list_rows = match items_of(o) {
        Some(items) => super::list_call::assigned_rows(ex, items, &given_list_rows),
        None => Vec::new(),
    };
    let selected: Vec<(String, Vec<String>)> = selected
        .into_iter()
        .filter(|(n, _)| {
            !given_rows
                .iter()
                .any(|(id, g, _)| g == n && rows_changed.iter().any(|(c, _)| c == id))
        })
        .collect();
    check_selected(o, &selected)?;
    let redescribed = match o.form.form.attribute_changes().uo_first {
        Some(operations) => Some((operations, describe_again(ex, cfg, o, &attributes_before)?)),
        None => None,
    };
    let after = snapshot(ex, o, false)?;
    let items_after = item_state(o, &flat);
    let colors = super::created::changed_colors(
        &colors_before,
        &super::created::item_colors(ex, &o.form, &o.spec_items, &flat, o.created_base),
    );
    let made_after: Vec<_> = super::created::made_items(&o.form, &o.spec_items, o.created_base)
        .into_iter()
        .filter(|(it, id, _)| {
            made_before
                .iter()
                .any(|(b, i, _)| std::rc::Rc::ptr_eq(b, it) && i == id)
        })
        .collect();
    let made_state_after = made_state(&made_after);
    let changed = match items_of(o) {
        Some(all) => {
            let now = super::choice_list::changed_lists(ex, all, &flat)?;
            super::choice_list::changes(ex, cfg, all, &o.spec_items, &lists_before, &now)?
        }
        None => Default::default(),
    };
    let radio_nodes = super::query::radio_nodes(
        cfg,
        ex,
        &o.form,
        &o.spec_items,
        &o.described(cfg),
        &changed,
        &hidden_before,
        pictures,
        &o.rights,
    )?;
    let (lists, radio_pre) = (changed.elchs, changed.pre);
    let fo_params = o.form.form.fo_params();
    let hidden_after = super::fo::hidden(cfg, ex, &o.described(cfg), &fo_params);
    let fop = super::fo::fop_of(cfg, ex, &fo_params);
    let live = if hidden_before == hidden_after {
        None
    } else {
        super::query::live_layout(
            cfg,
            ex,
            &o.form,
            &o.spec_items,
            &o.described(cfg),
            pictures,
            &o.rights,
        )
        .ok()
    };
    let laid_as_now = live.is_some();
    let (by_options, tri) = super::fo::call_changes(
        cfg,
        &o.rights,
        &o.described(cfg),
        &hidden_before,
        &hidden_after,
        live,
        pictures,
    );
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(&format!("<request {REQUEST_NS}>"));
    for tag in ["id", "fid"] {
        if let Some(n) = child(r, tag) {
            leaf(&mut out, tag, &[], &text_of(n));
        }
    }
    super::fo::write_fop(&mut out, &fop);
    if let Some(n) = child(r, "fover") {
        leaf(&mut out, "fover", &[], &text_of(n));
    }
    open(
        &mut out,
        "prm",
        &[("xmlns:m", NS_MODULES), ("name", &method)],
        false,
    );
    if method == READ
        || method == super::compose::COMPOSE
        || method == super::compose::CHECK
        || method == super::compose::STANDARD
        || method == super::compose::DELETE_USER_SETTINGS
        || method == super::compose::SAVE_SELECTED
        || method == super::compose::UPDATE_USER_SETTINGS
        || method == super::compose::CANCEL_BACKGROUND
        || method == super::report_form::LOAD_VARIANT
        || method == super::report_form::SAVE_VARIANT
        || method == super::report_form::COMPACT_VIEW_MODE
        || method == super::report_form::CLEAR_CHARTS
        || method == super::report_form::SAVE_USER_SETTINGS
        || method == super::report_form::LOAD_USER_SETTINGS
        || method == SAVE_SETTING
        || save_list_settings
        || save_dl_setting.is_some()
        || update_dl_user_settings.is_some()
        || standard.is_some()
        || load_setting.is_some()
    {
        out.push_str("<m:ret xsi:nil=\"true\"/>");
    } else {
        write_ret(&mut out, ex, cfg, &ret, 3)?;
    }
    let by_val = o.form.by_val(&method);
    write_params(&mut out, ex, cfg, prm, &args, by_val.as_deref(), 3)?;
    out.push_str("</prm>");
    let (picture_elchs, picture_pre, picture_manifests) =
        picture_changes(ex, &o.form, &o.spec_items, pictures)?;
    let picture_elchs =
        picture_elchs + &o.form.form.handler_part() + &handler_changes(o, &handlers_before)?;
    let structure_changed = items_of(o).is_some_and(|all| all.has_structure_changes());
    let commands_part = if o.form.form.added_commands_count() == commands_before
        && o.form.form.command_edits() == command_edits_before
    {
        None
    } else {
        Some(super::query::commands_after_call(
            cfg,
            &o.form_id,
            &o.spec_items,
            &o.form,
        )?)
    };
    let actions_after = other_actions(o);
    if actions_before
        .iter()
        .any(|(name, was)| actions_after.iter().any(|(n, now)| n == name && now != was))
    {
        return Err(unobserved("a handler of an item the code set by a call"));
    }
    if member_state(o) != members_before {
        return Err(unobserved(
            "a member of a button, a submenu or a usual group the code changed by a call",
        ));
    }
    let appearance_changed = match form_appearance(ex, o)? {
        None => false,
        Some(now) => {
            now != match appearance_before {
                Some(before) => before,
                None => super::query::described_appearance(cfg, o),
            }
        }
    };
    let added_all = o.form.form.attribute_changes().added.clone();
    let (created, structure_layout) = added_entries(
        cfg,
        ex,
        o,
        &added_all,
        (created_before, structure_before.as_ref()),
        pictures,
    )?;
    let quick = match standard {
        Some(l) => quick_items_again(cfg, l)?,
        None => String::new(),
    };
    saving_unchanged(o, &saving_before)?;
    let collapsed = collapse_changes(&o.form, &o.spec_items);
    let filters = row_filter_changes(
        ex,
        &o.form,
        &o.spec_items,
        yellowcode_core::remote::planner::REQUEST_PREFIXES,
    )?;
    let title_pre = format!(
        "{}{radio_pre}",
        title_layout(
            ex,
            &o.form,
            &o.spec_items,
            &flat,
            &items_before,
            &items_after,
        )?
    );
    let made_flat: Vec<_> = made_after
        .iter()
        .map(|(it, id, kind)| (*id, it.name().to_string(), kind.clone()))
        .collect();
    let mut retitled: Vec<(bool, (i32, String, ItemKind))> = made_after
        .iter()
        .filter(|(_, id, kind)| {
            matches!(kind, ItemKind::Button | ItemKind::Popup)
                && made_before.iter().any(|(_, was, _)| was == id)
        })
        .map(|(it, id, kind)| {
            let in_bar = it.live_parent_class() == 2;
            (!in_bar, (*id, it.name().to_string(), kind.clone()))
        })
        .collect();
    retitled.sort_by_key(|(body, _)| *body);
    let retitled: Vec<_> = retitled.into_iter().map(|(_, m)| m).collect();
    let all_flat: Vec<_> = flat.iter().cloned().chain(made_flat).collect();
    let all_before: Vec<_> = items_before
        .iter()
        .chain(&made_state_before)
        .cloned()
        .collect();
    let all_after: Vec<_> = items_after
        .iter()
        .chain(&made_state_after)
        .cloned()
        .collect();
    let title_pre = title_layout(
        ex,
        &o.form,
        &o.spec_items,
        &retitled,
        &all_before,
        &all_after,
    )? + &title_pre;
    let mut title_pre = shown_layout(
        ex,
        cfg,
        o,
        &all_flat,
        &all_before,
        &all_after,
        &made_after,
        &title_pre,
        pictures,
    );
    let read_only = read_only_change(&o.form.form, read_only_before);
    let edited_post = read_only_layout_of_call(
        ex,
        cfg,
        o,
        (&items_before, &items_after, &hidden_before),
        pictures,
        &mut title_pre,
    );
    let (pre, edited_post) = radio_nodes.with(&title_pre, &edited_post);
    title_pre = pre;
    title_pre = states_after_created(title_pre, &by_options, laid_as_now);
    if !laid_as_now && hidden_before != hidden_after {
        eprintln!(
            "yellowcode: the form {}: the items the options show are laid out by the description, not as they are now",
            o.form_id
        );
        title_pre.push_str(&passwords_of_created(o, &by_options));
    }
    let passwords = password_changes(ex, cfg, o, &password_before, pictures, &mut title_pre);
    write_elchs(
        &mut out,
        ex,
        false,
        &kinds_now(&o.form, &o.spec_items, &all_flat),
        &all_before,
        &all_after,
        &format!(
            "{passwords}{}{}{picture_elchs}{}{}{quick}{lists}{collapsed}{filters}{}{}{}",
            read_only.0,
            colors.0,
            variant.as_ref().map_or("", |v| v.elchs.as_str()),
            updated_us.as_ref().map_or("", |u| u.elchs.as_str()),
            created_ui_prefix(&created),
            title_change(o, &title_before),
            if (generating
                && (method == super::compose::COMPOSE || method == super::compose::SAVE_SELECTED))
                || user_settings_saved
            {
                GENERATED
            } else if method == super::compose::STANDARD {
                STANDARD_MARK
            } else {
                match (user_settings_modified_before, user_settings_modified(o)) {
                    (Some(false), Some(true)) => STANDARD_MARK,
                    (Some(true), Some(false)) => GENERATED,
                    _ => "",
                }
            }
        ),
    )?;
    let described = redescribed.is_some();
    let list_answer = if (of_form || method == READ) && !described {
        let items_changed = of_form
            && (states_differ(&all_before, &all_after)
                || !picture_elchs.is_empty()
                || !colors.0.is_empty()
                || !lists.is_empty()
                || !created.is_empty()
                || structure_changed);
        let way = if items_changed {
            super::list_call::Way::Full
        } else if of_form && appearance_changed {
            super::list_call::Way::Appearance
        } else {
            super::list_call::Way::Light
        };
        super::list_call::finish(app, ex, cfg, o, &dynamic_lists_before, way, r, &list_rows)?
    } else {
        Default::default()
    };
    let unchanged = before.fields == after.fields
        && !(method == READ && record_form(o))
        && method != super::report_form::LOAD_VARIANT
        && method != super::report_form::LOAD_USER_SETTINGS;
    let scope =
        super::query::ChangesScope::enter(yellowcode_core::remote::planner::REQUEST_PREFIXES);
    if let Some((operations, change)) = redescribed {
        let before = &attributes_before;
        write_description_changes(&mut out, counters, before, operations, change)?;
        write_all_data(&mut out, ex, cfg, o, &added_all)?;
    } else if let Some(l) = standard.or(load_setting) {
        let form_text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
        let elements_changed = updated_us.is_some();
        let value = if load_setting.is_some() {
            super::dlist::loaded_settings_value(cfg, &form_text, l, elements_changed)?
        } else {
            super::dlist::standard_settings_value(cfg, &form_text, l, elements_changed)?
        };
        let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
        let desc = desc_version(o, counters).to_string();
        open(
            &mut out,
            "pchs",
            &[("sinDesc", &desc), ("sin", &sin), ("seq", &seq)],
            false,
        );
        out.push_str("<uo:structure>");
        write_root_values_inner(
            &mut out,
            ex,
            o,
            &o.descr,
            SheetPlace::Other,
            ListValue::Single {
                name: &l.attr,
                value: &value,
                refuse: "a second dynamic list of a form set to the standard settings of one",
            },
        )?;
        out.push_str("</uo:structure></pchs>");
    } else if unchanged && !list_answer.changed {
        out.push_str("<pchs/>");
    } else {
        let mut data = String::new();
        let mut c = (0u64, 0u64);
        let report = if method == super::compose::COMPOSE && composed {
            ReportChanges::Composed
        } else if method == super::compose::STANDARD {
            ReportChanges::Standard
        } else if method == super::report_form::LOAD_VARIANT {
            ReportChanges::Variant
        } else if method == super::report_form::LOAD_USER_SETTINGS {
            ReportChanges::UserSettings
        } else {
            ReportChanges::None
        };
        write_data(
            &mut data,
            ex,
            o,
            &before,
            &after,
            &mut c,
            method == READ,
            report,
            method == READ,
        )?;
        counters.add(c)?;
        let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
        let desc = desc_version(o, counters).to_string();
        open(
            &mut out,
            "pchs",
            &[("sinDesc", &desc), ("sin", &sin), ("seq", &seq)],
            false,
        );
        out.push_str(&data);
        out.push_str("</pchs>");
    }
    drop(scope);
    let tri_at = out.len();
    let current = assigned_current_id(o, &flat)?;
    if let Some(dd) = child(r, "dd") {
        let mut t = dd_echo(dd);
        if method == READ {
            t = t.replacen(" mdf=\"true\"", "", 1);
        }
        if let Some(id) = current {
            t = with_current_item(&t, id);
        }
        if let Some(m) = o.form.form.assigned_modified() {
            t = with_modified(&t, m);
        }
        t = with_data_locked(&t, o.form.form.data_locked());
        if !collapsed.is_empty() {
            t = with_collapse_changed(&t);
        }
        if method == READ
            && current.is_none()
            && !dd
                .children()
                .any(|m| m.tag_name().name() == "m" && m.attribute("ce").is_some())
            && is_document_form(cfg, o)
            && let Some(c) = o.opening_ce
        {
            t = with_opening_current(&t, c);
        }
        let pages_after = super::query::page_states(&o.spec_items, &o.form);
        let changed: Vec<(i32, String)> = pages_after
            .into_iter()
            .filter(|p| !pages_before.contains(p))
            .collect();
        t = with_pages(&t, &changed);
        for (id, row) in &rows_changed {
            t = with_current_row(&t, *id, row.as_ref())?;
        }
        for (id, row) in &list_rows {
            let v85 = super::generated::is_version_85(cfg);
            t = super::list_call::with_assigned_row(&t, *id, row, v85);
        }
        if current.is_none() {
            t = without_left_current(&t, &o.spec_items, &changed);
        }
        for (id, st) in &states {
            let shs = st.write(ex).map_err(unobserved)?;
            t = crate::state_presentation::with_state(&t, *id, &shs);
        }
        if (method == super::compose::COMPOSE && composed)
            || method == super::report_form::COMPACT_VIEW_MODE
        {
            t = without_states(&t);
        }
        if method == super::compose::CHECK {
            t = without_jobs(&without_states(&t));
        }
        if method == super::compose::CANCEL_BACKGROUND {
            t = without_jobs(&t);
        }
        let settings_list = standard
            .or(save_dl_setting)
            .or_else(|| list_of_method(o, &method, "saveCurrentSelectedSettings"))
            .or_else(|| list_of_method(o, &method, "deleteCurrentUserSettings"));
        if let Some(l) = settings_list {
            t = with_opening_dlp(&t, l.table, &l.dlp);
        }
        if let Some(super::report_form::LoadedVariant { title, .. }) = &variant {
            t = with_title(&t, title);
        }
        if let Some(mode) = new_rrvm {
            t = with_rrvm(&t, mode);
        }
        out.push_str(&t);
        *o.dd.borrow_mut() = canonical_text(&t, |p| dd.lookup_namespace_uri(Some(p)));
    }
    let changes_at = out.len();
    if let Some(l) = standard.or(load_setting) {
        let fid = child(r, "fid").map(text_of).unwrap_or_default();
        let current = current_row_of(r, l.table);
        out.push_str(&super::rows::standard_settings_dsfd(
            app,
            ex,
            l,
            &fid,
            current.as_ref().map(|(t, k)| (t.as_str(), k.as_str())),
            &o.form,
            &o.spec_items,
        )?);
        if super::dlist::main_table(cfg, &l.main)?.object.kind == MdKind::DocumentJournal {
            out.push_str("<ucDsc/>");
        }
    }
    if let Some(part) = &commands_part {
        if appearance_changed || described {
            return Err(unobserved(
                "the commands added by a call with the appearance or the attributes of the form changed",
            ));
        }
        out.push_str(part);
    }
    out.push_str(&list_answer.rows);
    if appearance_changed && !described {
        let (part, tzo) = super::query::appearance_of_call(app, ex, cfg, o)?;
        out.push_str(if part.is_empty() {
            CALL_SETTINGS
        } else {
            &part
        });
        out.push_str(&tzo);
    }
    if described {
        out.push_str(&described_part(app, ex, cfg, o, &added_all)?);
    }
    if described
        || appearance_changed
        || !created.is_empty()
        || !title_pre.is_empty()
        || !by_options.is_empty()
        || variant.is_some()
        || commands_part.is_some()
        || updated_us.as_ref().is_some_and(|u| !u.elchs.is_empty())
    {
        out.push_str("<ucDsc/>");
    }
    if !by_options.is_empty() {
        out.push_str("<foc>true</foc>");
    }
    let quick_layout_items = variant
        .as_ref()
        .and_then(|v| v.items.as_ref())
        .or_else(|| updated_us.as_ref().and_then(|u| u.items.as_ref()));
    let by_options = match quick_layout_items {
        Some(items) => {
            if !by_options.is_empty() {
                return Err(unobserved(
                    "a variant loaded with the layout changed by the options",
                ));
            }
            variant_layout(cfg, &o.described(cfg), items)?
        }
        None => by_options,
    };
    let (hippo, bars) = added_layout(
        cfg,
        ex,
        o,
        (&created, structure_layout.as_ref()),
        created_before,
        by_options,
        pictures,
    )?;
    if !bars.2.is_empty() || !picture_manifests.is_empty() {
        out.push_str("<picmnf>");
        out.push_str(&picture_manifests);
        out.push_str(&bars.2);
        out.push_str("</picmnf>");
    }
    let title_now = o.form.form.title_now();
    let mut variant_title = String::new();
    if variant.is_some() && title_now != title_before {
        variant_title.push_str(
            "<hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e><hlfl:title>",
        );
        escape(&title_now, &mut variant_title);
        variant_title.push_str("</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>");
    }
    let hippo = with_bar_layout(
        hippo,
        &format!("{title_pre}{picture_pre}{}{}", colors.1, bars.0),
        &format!(
            "{}{edited_post}{variant_title}{}{}",
            read_only.1, colors.2, bars.1
        ),
    );
    let hippo = if structure_changed {
        with_places(hippo)
    } else {
        hippo
    };
    let (given_back, hippo) = client_changes(ex, cfg, o, r, hippo, pictures);
    out.insert_str(changes_at, &given_back);
    let tri = if tri.is_empty() && !hippo.is_empty() {
        super::fo::form_tri(
            cfg,
            ex,
            &o.rights,
            &o.described(cfg),
            &hidden_after,
            pictures,
        )
    } else {
        tri
    };
    out.insert_str(tri_at, &tri);
    o.form.note_layout(&hippo);
    out.push_str(&hippo);
    out.push_str("</request>");
    if variant.is_some()
        && let Some(r) = o.form.form.report_state().as_mut()
    {
        r.broken = false;
    }
    Ok(out)
}

fn user_settings_modified(o: &Opened) -> Option<bool> {
    o.form
        .form
        .report_state()
        .as_ref()
        .map(|r| r.user_settings_modified)
}

fn described_part(
    app: &Application,
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    added_all: &[crate::AddedAttribute],
) -> Result<String, QueryError> {
    let mut out = String::new();
    let (part, tzo) = super::query::appearance_of_call(app, ex, cfg, o)?;
    out.push_str(if part.contains("<settings ") {
        &part
    } else {
        CALL_SETTINGS
    });
    super::query::write_properties(&mut out, &o.properties, &[]);
    let first = o
        .descr
        .structure("root")
        .map_or(0, |r| super::query::first_added_id(&r.fields));
    super::query::write_added_properties(&mut out, first, added_all);
    out.push_str(&tzo);
    Ok(out)
}

struct AddedBefore {
    created: usize,
    structure: Option<StructureBefore>,
    attributes: CodeAttributes,
}

impl AddedBefore {
    fn of(ex: &mut Execution, o: &Opened) -> AddedBefore {
        let created = super::created::created_count(&o.form);
        let structure = items_of(o).map(|all| {
            all.begin_answer();
            let alive = if created > 0 {
                let added = o.form.form.attribute_changes().added.clone();
                super::created::alive(ex, &o.form, &o.spec_items, &o.descr, &added, o.created_base)
                    .ok()
            } else {
                Some(String::new())
            };
            StructureBefore {
                alive,
                titles: super::created::created_field_titles(&o.form),
                places: all.places(),
                created,
            }
        });
        let attributes = CodeAttributes::of(&o.form.form);
        o.form.form.count_operations_from_here();
        AddedBefore {
            created,
            structure,
            attributes,
        }
    }
}

type AddedLayout = (String, String, String);

fn added_entries(
    cfg: &Configuration,
    ex: &mut Execution,
    o: &Opened,
    added: &[crate::AddedAttribute],
    (created_before, structure_before): (usize, Option<&StructureBefore>),
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<(String, Option<AddedLayout>), QueryError> {
    if let Some(ctx) = super::query::open_list_context(o) {
        super::created::describe_list_columns(ex, &o.form, cfg, &o.described(cfg), ctx.form_guid);
    }
    if items_of(o).is_some_and(|all| all.has_structure_changes()) {
        let layout = structure_changes(cfg, ex, o, added, structure_before, pictures)?;
        let created =
            super::created::logged(ex, &o.form, &o.spec_items, &o.descr, added, o.created_base)?;
        return Ok((created, Some(layout)));
    }
    let created = super::created::created_since(
        ex,
        &o.form,
        &o.spec_items,
        &o.descr,
        added,
        created_before,
        o.created_base,
    )?;
    Ok((created, None))
}

fn added_layout(
    cfg: &Configuration,
    ex: &mut Execution,
    o: &Opened,
    (created, structure): (&str, Option<&AddedLayout>),
    created_before: usize,
    hippo: String,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<(String, AddedLayout), QueryError> {
    let body: (String, String, String) = if created.is_empty() || structure.is_some() {
        Default::default()
    } else if let Ok((elements, layout)) =
        super::query::opening_layout_in(cfg, ex, &o.described(cfg), pictures, &o.rights)
    {
        let titles = super::created::created_field_titles(&o.form);
        let unseen = super::query::unseen_in(cfg, ex, &o.described(cfg), &elements, &o.rights);
        super::query::added_items_layout(
            ex,
            &o.form,
            cfg,
            &o.described(cfg),
            created,
            &titles,
            (&elements, &layout),
            pictures,
            &unseen,
            &o.form.given_nodes(),
        )?
    } else {
        Default::default()
    };
    let hippo = if structure.is_some() {
        hippo
    } else {
        let mut alone = super::created::created_layout(&o.form, created_before);
        alone.retain(|(name, _, _)| {
            let mut n = String::new();
            escape(name, &mut n);
            !body.0.contains(&format!("name=\"{n}\" create=\"true\""))
        });
        super::fo::with_created(hippo, &alone)
    };
    let bars: (String, String, String) = if let Some(structure_layout) = structure {
        (
            local_ui_prefix(&structure_layout.0, 6),
            local_ui_prefix(&structure_layout.1, 6),
            local_ui_prefix(&structure_layout.2, 4),
        )
    } else if created.is_empty() {
        Default::default()
    } else {
        let layout =
            super::query::opening_layout_in(cfg, ex, &o.described(cfg), pictures, &o.rights)
                .map(|(_, l)| l)
                .unwrap_or_default();
        let (p, q, m) = super::created::created_bar_layout(
            ex,
            &o.form,
            &o.spec_items,
            o.spec_items
                .iter()
                .find(|i| i.kind == ItemKind::AutoCommandBar && i.id == -1)
                .map(|i| i.name.as_str()),
            &layout,
            &body.0,
            created_before,
            false,
            pictures,
        )?;
        (
            local_ui_prefix(&format!("{}{p}", body.0), 6),
            local_ui_prefix(&format!("{}{q}", body.1), 6),
            local_ui_prefix(&format!("{}{m}", body.2), 4),
        )
    };
    Ok((hippo, bars))
}

struct StructureBefore {
    alive: Option<String>,
    titles: Vec<(String, String)>,
    places: Vec<crate::items::ItemPlace>,
    created: usize,
}

fn with_places(mut hippo: String) -> String {
    const END: &str = "</hlfl:elem></hlfl:item>";
    let mut from = 0;
    while let Some(at) = hippo[from..].find("<hlfl:item name=\"").map(|k| k + from) {
        let Some(end) = hippo[at..].find('>').map(|k| at + k + 1) else {
            break;
        };
        from = end;
        let Some((name, index)) = hippo[at..end]
            .strip_prefix("<hlfl:item name=\"")
            .and_then(|t| t.strip_suffix("\"/>"))
            .and_then(|t| t.split_once("\" index=\""))
            .map(|(n, i)| (n.to_string(), i.to_string()))
        else {
            continue;
        };
        let head = format!("<hlfl:item name=\"{name}\"><hlfl:elem ");
        let part = hippo.find("</pre>").unwrap_or(hippo.len());
        let Some(own) = hippo[..part].find(&head) else {
            continue;
        };
        let Some(close) = hippo[own..part].find(END).map(|k| own + k + END.len()) else {
            continue;
        };
        let node = hippo[own..close].replacen(
            &head,
            &format!("<hlfl:item name=\"{name}\" index=\"{index}\"><hlfl:elem "),
            1,
        );
        if own > at {
            hippo.replace_range(own..close, "");
            hippo.replace_range(at..end, &node);
            from = at + node.len();
        } else {
            hippo.replace_range(at..end, &node);
            hippo.replace_range(own..close, "");
            from = at + node.len() - (close - own);
        }
    }
    hippo
}

fn structure_changes(
    cfg: &Configuration,
    ex: &mut Execution,
    o: &Opened,
    added: &[crate::AddedAttribute],
    before: Option<&StructureBefore>,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<(String, String, String), QueryError> {
    let refused = |why: &str| {
        unobserved(format!(
            "the layout of the items a call removed or moved (Элементы.Удалить/Переместить) changed: {why}"
        ))
    };
    let Some((before, all)) = before.zip(items_of(o)) else {
        return Err(refused("the items before it are not known"));
    };
    let Some(alive_before) = before.alive.as_deref() else {
        return Err(refused("the items before it are not known"));
    };
    let alive = super::created::alive(ex, &o.form, &o.spec_items, &o.descr, added, o.created_base)?;
    if layout_unchanged(alive_before, &alive, &before.places, &all.places()) {
        return Ok(Default::default());
    }
    let of_bar = |name: &str| {
        let Some(item) = all.by_name(name).filter(|i| i.created_at().is_some()) else {
            return false;
        };
        let mut parent = item.parent_name();
        while let Some(p) = parent.and_then(|p| all.by_name(&p)) {
            if matches!(
                p.current_kind(),
                ItemKind::Popup | ItemKind::CommandBar | ItemKind::AutoCommandBar
            ) {
                return true;
            }
            parent = p.parent_name();
        }
        false
    };
    let now = all.places();
    let place = |places: &[crate::items::ItemPlace], name: &str| {
        places
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, parent, index)| (parent.clone(), *index))
    };
    let as_it_was = |name: &str| {
        place(&before.places, name).is_some_and(|p| Some(p) == place(&now, name))
            && entries_of(alive_before, name)
                .is_some_and(|e| Some(without_ids(e)) == entries_of(&alive, name).map(without_ids))
    };
    let (made, gone) = all
        .appended_and_removed(&|name| of_bar(name) || as_it_was(name))
        .map_err(|which| refused(&format!("an item moved or created before another: {which}")))?;
    let (elements, layout) =
        super::query::opening_layout_in(cfg, ex, &o.described(cfg), pictures, &o.rights)
            .map_err(|e| refused(&format!("the form is not laid out: {e:?}")))?;
    let titles = super::created::created_field_titles(&o.form);
    let unseen = super::query::unseen_in(cfg, ex, &o.described(cfg), &elements, &o.rights);
    let mut laid = |elchs: &str, titles: &[(String, String)]| {
        super::query::added_items_layout(
            ex,
            &o.form,
            cfg,
            &o.described(cfg),
            elchs,
            titles,
            (&elements, &layout),
            pictures,
            &unseen,
            &Default::default(),
        )
    };
    let (old_pre, old_post, old_manifests) = laid(alive_before, &before.titles)?;
    let (new_pre, new_post, manifests) = laid(&alive, &titles)?;
    if manifests != old_manifests {
        return Err(refused("the picture of an item"));
    }
    let without_empty = |names: Vec<String>, elchs: &str, places: &[crate::items::ItemPlace]| {
        names
            .into_iter()
            .filter(|n| {
                !is_created_group(elchs, n)
                    || places.iter().any(|(_, parent, index)| {
                        parent.as_deref() == Some(n.as_str()) && *index != usize::MAX
                    })
            })
            .collect::<Vec<String>>()
    };
    let (made, gone) = (
        without_empty(made, &alive, &all.places()),
        without_empty(gone, alive_before, &before.places),
    );
    let body = new_pre.clone();
    let (pre, post) = super::hippo::added_items_layout_diff(
        &(old_pre, old_post),
        &(new_pre, new_post),
        &made,
        &gone,
    )
    .map_err(|e| refused(&e))?;
    if !all.has_changes_of(&of_bar) {
        return Ok((pre, post, String::new()));
    }
    if let Some(name) = all.made_again(&of_bar) {
        return Err(refused(&format!(
            "the button {name} removed and made again under its name"
        )));
    }
    let bars = super::created::reordered_bar_layout(
        ex,
        &o.form,
        &o.spec_items,
        o.spec_items
            .iter()
            .find(|i| i.kind == ItemKind::AutoCommandBar && i.id == -1)
            .map(|i| i.name.as_str()),
        &layout,
        &body,
        before.created,
        &before.places,
        pictures,
    )?;
    for name in all.created_now().into_iter().filter(|n| of_bar(n)) {
        let mut n = String::new();
        escape(&name, &mut n);
        if !["", "#beginSep"].iter().any(|part| {
            bars.0
                .contains(&format!("<hlfl:item name=\"{n}{part}\" create=\"true\""))
        }) {
            return Err(refused(&format!("the item {name} is not laid out")));
        }
    }
    Ok((pre + &bars.0, post + &bars.1, bars.2))
}

fn entries_of<'e>(elchs: &'e str, name: &str) -> Option<&'e str> {
    const CREATION: &str = "<lf:elemcs type=\"0\" ";
    let mut n = String::new();
    super::xml::escape(name, &mut n);
    let at = elchs.find(&format!(" name=\"{n}\""))?;
    let from = elchs[..at].rfind(CREATION)?;
    let to = elchs[at..].find(CREATION).map_or(elchs.len(), |k| at + k);
    Some(&elchs[from..to])
}

fn is_created_group(elchs: &str, name: &str) -> bool {
    let mut n = String::new();
    super::xml::escape(name, &mut n);
    let Some((before, _)) = elchs.split_once(&format!(" name=\"{n}\"")) else {
        return false;
    };
    let id = before
        .rsplit_once(" id=\"")
        .and_then(|(_, r)| r.split_once('"'))
        .map(|(id, _)| id);
    id.and_then(|id| elchs.split_once(&format!("<lf:elemcs type=\"3\" id=\"{id}\"><lf:group ")))
        .and_then(|(_, r)| r.split_once('>'))
        .is_some_and(|(attrs, _)| attrs.contains("kind=\"UsualGroup\""))
}

fn layout_unchanged(
    alive_before: &str,
    alive: &str,
    places_before: &[crate::items::ItemPlace],
    places: &[crate::items::ItemPlace],
) -> bool {
    places == places_before && without_ids(alive_before) == without_ids(alive)
}

fn without_ids(elchs: &str) -> String {
    let mut out = String::with_capacity(elchs.len());
    let mut rest = elchs;
    while let Some(k) = rest.find("<lf:elemcs ") {
        out.push_str(&rest[..k]);
        let after = &rest[k + "<lf:elemcs ".len()..];
        let end = after.find('>').unwrap_or(after.len());
        let (attrs, closed) = match after[..end].strip_suffix('/') {
            Some(a) => (a, true),
            None => (&after[..end], false),
        };
        out.push_str("<lf:elemcs");
        for attr in attrs.split_whitespace() {
            if !(attr.starts_with("id=") || attr.starts_with("pid=") || attr.starts_with("aid=")) {
                out.push(' ');
                out.push_str(attr);
            }
        }
        if closed {
            out.push('/');
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn declared_ui_prefix(text: &str, depth: u8) -> String {
    text.replace(
        "t=\"false\" ref=\"v8ui:",
        &format!("xmlns:d{depth}p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d{depth}p1:"),
    )
}

fn tag_end(text: &str) -> usize {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '>') => return at + 1,
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
    }
    text.len()
}

fn created_ui_prefix(elchs: &str) -> String {
    let mut out = String::with_capacity(elchs.len());
    let mut depth = 2u8;
    let mut rest = elchs;
    while let Some(at) = rest.find('<') {
        let (before, tag) = rest.split_at(at);
        out.push_str(before);
        let (tag, after) = tag.split_at(tag_end(tag));
        rest = after;
        if tag.starts_with("</") {
            depth = depth.saturating_sub(1);
            out.push_str(tag);
            continue;
        }
        let here = depth.saturating_add(1);
        if !tag.ends_with("/>") {
            depth = here;
        }
        if tag.contains("xmlns:v8ui=") {
            out.push_str(tag);
        } else if let Some(name) = tag.strip_prefix("<v8ui:") {
            let (name, attrs) = name.split_at(name.find([' ', '/', '>']).unwrap_or(name.len()));
            out.push_str(&format!(
                "<v8ui:{name} xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\"{attrs}"
            ));
        } else {
            out.push_str(&local_ui_prefix(&declared_ui_prefix(tag, here), here));
        }
    }
    out.push_str(rest);
    out
}

fn local_ui_prefix(text: &str, depth: u8) -> String {
    text.replace(
        "ref=\"v8ui:",
        &format!("xmlns:d{depth}p1=\"http://v8.1c.ru/8.1/data/ui\" ref=\"d{depth}p1:"),
    )
}

const SORT_PREFIXES: &[(&str, &str)] = &[
    ("uo", "http://v8.1c.ru/8.2/uobjects"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
];

const SORT_RESPONSE: &str = "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">";

fn sorted_order(
    ex: &mut Execution,
    rows: &[Vec<Value>],
    desc: &[bool],
) -> Result<Vec<usize>, bsl_vm::Exception> {
    let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
    let cols = ex.get_member(&table, "Колонки")?;
    let names: Vec<String> = (0..desc.len()).map(|k| format!("К{k}")).collect();
    for name in names.iter().map(String::as_str).chain(["Н"]) {
        ex.call_method(&cols, "Добавить", &mut [Arg::Val(Value::from(name))], false)?;
    }
    for (i, row) in rows.iter().enumerate() {
        let line = ex.call_method(&table, "Добавить", &mut [], true)?;
        for (name, v) in names.iter().zip(row) {
            ex.set_member(&line, name, v.clone())?;
        }
        ex.set_member(&line, "Н", Value::from(i as i64))?;
    }
    if !names.is_empty() {
        let by: Vec<String> = names
            .iter()
            .zip(desc)
            .map(|(n, d)| format!("{n} {}", if *d { "Убыв" } else { "Возр" }))
            .collect();
        ex.call_method(
            &table,
            "Сортировать",
            &mut [Arg::Val(Value::from(by.join(", ").as_str()))],
            false,
        )?;
    }
    let mut order = Vec::with_capacity(rows.len());
    for k in 0..rows.len() {
        let line = ex.call_method(
            &table,
            "Получить",
            &mut [Arg::Val(Value::from(k as i64))],
            true,
        )?;
        match ex.get_member(&line, "Н")? {
            Value::Number(n) => order.push(n.trunc_to_i64_saturating().max(0) as usize),
            _ => order.push(k),
        }
    }
    Ok(order)
}

fn sort_swaps(order: &[usize]) -> Vec<(usize, usize)> {
    let mut at: Vec<usize> = (0..order.len()).collect();
    let mut place = at.clone();
    let mut swaps = Vec::new();
    for (i, &row) in order.iter().enumerate() {
        let cur = place[row];
        if cur != i {
            swaps.push((i, cur));
            let other = at[i];
            at.swap(i, cur);
            place[row] = i;
            place[other] = cur;
        }
    }
    swaps
}

pub(crate) fn sort(
    ex: &mut Execution,
    o: &Opened,
    counters: &mut Counters,
    body: &[u8],
) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let positions: Vec<usize> = child(r, "path")
        .map(text_of)
        .unwrap_or_default()
        .split_whitespace()
        .map(|p| {
            p.parse()
                .map_err(|_| QueryError::Request(format!("sort: the path position {p}")))
        })
        .collect::<Result<_, _>>()?;
    let mut by: Vec<(String, bool)> = Vec::new();
    for sp in r
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "sortParam")
    {
        let id = child(sp, "id").map(text_of).unwrap_or_default();
        let asc = child(sp, "asc").map(text_of).unwrap_or_default();
        by.push((id.trim().to_string(), asc.trim() == "true"));
    }
    if child(r, "comparator")
        .is_some_and(|c| c.children().any(|k| k.is_element()) || !text_of(c).trim().is_empty())
    {
        return Err(unobserved("a comparator of the sort of a collection"));
    }
    let d = &o.descr;
    let mut st = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let mut value: Option<Value> = None;
    let mut found: Option<&str> = None;
    for (k, &pos) in positions.iter().enumerate() {
        let f = st
            .fields
            .get(pos)
            .ok_or_else(|| QueryError::Request(format!("sort: no field {pos} of {}", st.name)))?;
        let v = match &value {
            None => {
                let name = f.name.clone().unwrap_or_default();
                o.form
                    .form
                    .attribute(&name)
                    .ok_or_else(|| unobserved(format!("the attribute {name}")))?
            }
            Some(s) => {
                let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
                field_of(ex, s, name)?
            }
        };
        let FieldKind::Object(path) = &f.ty else {
            return Err(QueryError::Request(format!(
                "sort: the field {pos} of {} is a value",
                st.name
            )));
        };
        if d.collection(path).is_some() && (d.structure(path).is_none() || k + 1 == positions.len())
        {
            if k + 1 != positions.len() {
                return Err(unobserved("a sort of a collection inside a collection"));
            }
            found = Some(path);
        } else {
            st = d
                .structure(path)
                .ok_or_else(|| unobserved(format!("structure {path}")))?;
        }
        value = Some(v);
    }
    let (Some(path), Some(cv)) = (found, value) else {
        return Err(QueryError::Request(
            "sort: the path names no collection".into(),
        ));
    };
    if d.is_tree(path) {
        return Err(unobserved("the sort of a value tree"));
    }
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let columns: Vec<(&str, bool)> = by
        .iter()
        .filter_map(|(id, asc)| {
            let closed =
                |f: &&super::descr::Field| d.mode(item, f) == Some(super::rights::FieldIMode::None);
            let f = item.fields.iter().find(|f| &f.id == id);
            f.filter(|f| !closed(f)).map(|f| {
                (
                    f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or(""),
                    !asc,
                )
            })
        })
        .collect();
    let _scope = super::query::ChangesScope::enter(SORT_PREFIXES);
    if d.structure(path).is_some() {
        return sort_record_set(ex, o, counters, r, path, &cv, &columns);
    }
    let before = snapshot_before(ex, o)?;
    let fc = coll_of(&cv, path)?;
    let rows = fc.rows();
    let mut values = Vec::with_capacity(rows.len());
    for (k, row) in rows.iter().enumerate() {
        let mut one = Vec::with_capacity(columns.len());
        for (name, _) in &columns {
            one.push(cell_of(row, name, k, path)?);
        }
        values.push(one);
    }
    let desc: Vec<bool> = columns.iter().map(|(_, d)| *d).collect();
    let order = sorted_order(ex, &values, &desc).map_err(code)?;
    let swaps = sort_swaps(&order);
    for &(i, j) in &swaps {
        fc.swap_rows(i, j);
    }
    if swaps.is_empty() {
        return Ok(format!(
            "{}{SORT_RESPONSE}<pchs/></response>",
            super::xml::PROLOG
        ));
    }
    let mut before = before;
    before.rows.swaps.push((path.to_string(), swaps));
    let after = snapshot(ex, o, false)?;
    let mut data = String::new();
    let mut c = (0u64, 0u64);
    write_data(
        &mut data,
        ex,
        o,
        &before,
        &after,
        &mut c,
        false,
        ReportChanges::None,
        false,
    )?;
    counters.add(c)?;
    let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
    let desc_v = desc_version(o, counters).to_string();
    let mut out = format!("{}{SORT_RESPONSE}", super::xml::PROLOG);
    open(
        &mut out,
        "pchs",
        &[
            ("xmlns:uo", "http://v8.1c.ru/8.2/uobjects"),
            ("sinDesc", &desc_v),
            ("sin", &sin),
            ("seq", &seq),
        ],
        false,
    );
    out.push_str(&data);
    out.push_str("</pchs></response>");
    Ok(out)
}

fn sort_record_set(
    ex: &mut Execution,
    o: &Opened,
    counters: &mut Counters,
    r: Node,
    path: &str,
    rs: &Value,
    columns: &[(&str, bool)],
) -> Result<String, QueryError> {
    let rows = super::query::record_rows(ex, rs)?;
    let mut values = Vec::with_capacity(rows.len());
    for (k, row) in rows.iter().enumerate() {
        let mut one = Vec::with_capacity(columns.len());
        for (name, _) in columns {
            one.push(match *name {
                "НомерСтроки" => Value::from(k as i64 + 1),
                _ => field_of(ex, row, name)?,
            });
        }
        values.push(one);
    }
    let desc: Vec<bool> = columns.iter().map(|(_, d)| *d).collect();
    let order = sorted_order(ex, &values, &desc).map_err(code)?;
    let swaps = sort_swaps(&order);
    for &(i, j) in &swaps {
        appobj::form_set_edit(rs, appobj::FormSetEdit::Swap(i, j))
            .ok_or_else(|| {
                unobserved(format!(
                    "the sort of the record set {path} of another register"
                ))
            })?
            .map_err(unobserved)?;
    }
    if let Some(l) = o
        .added_lines
        .lines
        .borrow_mut()
        .iter_mut()
        .find(|l| l.path == path)
        && l.ids.len() == rows.len()
    {
        for &(i, j) in &swaps {
            l.ids.swap(i, j);
        }
    }
    if !swaps.is_empty() {
        counters.add((1, swaps.len() as u64))?;
    }
    let data = object_with_sets(ex, o, r, Some((path, &swaps)))?
        .ok_or_else(|| unobserved(format!("the record set {path} not of the main attribute")))?;
    let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
    let desc_v = desc_version(o, counters).to_string();
    let mut out = format!("{}{SORT_RESPONSE}", super::xml::PROLOG);
    open(
        &mut out,
        "pchs",
        &[
            ("xmlns:uo", "http://v8.1c.ru/8.2/uobjects"),
            ("sinDesc", &desc_v),
            ("sin", &sin),
            ("seq", &seq),
        ],
        false,
    );
    out.push_str(&data);
    out.push_str("</pchs></response>");
    Ok(out)
}

fn load_variant(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    args: &[Arg],
) -> Result<super::report_form::LoadedVariant, QueryError> {
    let vals: Vec<Value> = args
        .iter()
        .map(|a| match a {
            Arg::Val(v) => v.clone(),
            Arg::Place(p) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        })
        .collect();
    let text = |v: Option<&Value>| match v {
        Some(Value::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    };
    let (Some(full), Some(key), Some(Value::Undefined | Value::Null)) =
        (text(vals.first()), text(vals.get(1)), vals.get(2))
    else {
        return Err(unobserved("loadVariant with other parameters"));
    };
    let report = full
        .strip_prefix("Отчет.")
        .ok_or_else(|| unobserved(format!("loadVariant of {full}")))?;
    let cfg: &Configuration = &app.model().config;
    let main = o
        .main
        .clone()
        .ok_or_else(|| unobserved("loadVariant of a form without a main attribute"))?;
    let data = o
        .form
        .form
        .attribute(&main)
        .ok_or_else(|| unobserved(format!("the attribute {main}")))?;
    let attr_id: i32 = o
        .descr
        .structure("root")
        .and_then(|r| {
            r.fields
                .iter()
                .find(|f| f.name.as_deref() == Some(main.as_str()))
                .map(|f| f.id.clone())
        })
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| unobserved("the id of the main attribute"))?;
    let form_text = super::compose::form_text(cfg, &o.form_id)
        .ok_or_else(|| unobserved("the form is not found"))?;
    let last = o
        .created_base
        .or_else(|| super::elements::last_id(cfg, ex, &o.described(cfg)));
    let prev_quick = o
        .form
        .form
        .report_state()
        .as_ref()
        .and_then(|r| r.quick_items.clone());
    let loaded = super::report_form::load_variant_elchs(
        ex,
        app,
        cfg,
        &o.spec_items,
        &form_text,
        (attr_id, &main, &data),
        report,
        &full,
        last,
        prev_quick.as_ref(),
        &key,
        &o.form.form.purpose(),
        o,
    )?;
    if let Some(r) = o.form.form.report_state().as_mut() {
        r.quick_items = loaded.new_quick.clone();
        if let Some(k) = &loaded.kept {
            r.user_settings_key = k.key.clone();
            r.user_settings_presentation = k.presentation.clone();
            r.user_settings_unread = k.unread;
        }
    }
    super::report_form::keep_variant(app, ex, o, &full, &Value::from(key.as_str()))?;
    Ok(loaded)
}

fn save_variant(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    args: &[Arg],
) -> Result<super::report_form::LoadedVariant, QueryError> {
    let vals: Vec<Value> = args
        .iter()
        .map(|a| match a {
            Arg::Val(v) => v.clone(),
            Arg::Place(p) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        })
        .collect();
    let text = |v: Option<&Value>| match v {
        Some(Value::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    };
    let (Some(full), Some(key), Some(Value::Undefined | Value::Null)) =
        (text(vals.first()), text(vals.get(1)), vals.get(2))
    else {
        return Err(unobserved(
            "saveVariantAndCurrentSelectedSettings with other parameters",
        ));
    };
    let report = full
        .strip_prefix("Отчет.")
        .ok_or_else(|| unobserved(format!("saveVariantAndCurrentSelectedSettings of {full}")))?;
    let cfg: &Configuration = &app.model().config;
    let main = o.main.clone().ok_or_else(|| {
        unobserved("saveVariantAndCurrentSelectedSettings of a form without a main attribute")
    })?;
    let data = o
        .form
        .form
        .attribute(&main)
        .ok_or_else(|| unobserved(format!("the attribute {main}")))?;
    let saved =
        super::report_form::save_variant_elchs(ex, app, cfg, o, &data, report, &full, &key)?;
    if let Some(r) = o.form.form.report_state().as_mut() {
        r.user_settings_unread = false;
    }
    super::report_form::keep_variant(app, ex, o, &full, &Value::from(key.as_str()))?;
    super::report_form::save_last_settings(app, ex, o)?;
    Ok(saved)
}

fn variant_layout(
    cfg: &Configuration,
    form_id: &str,
    items: &(String, String),
) -> Result<String, QueryError> {
    let (elements, layout) =
        super::query::opening_layout(cfg, form_id, &std::collections::BTreeMap::new())
            .ok_or_else(|| unobserved("the layout of the report form"))?;
    let laid = |elchs: &str| {
        if elchs.is_empty() {
            return Ok((String::new(), String::new()));
        }
        super::hippo::created_user_settings_layout(elchs, &elements, &layout)
            .ok_or_else(|| unobserved("the layout of the user settings of the report form"))
    };
    let (old, new) = (laid(&items.0)?, laid(&items.1)?);
    super::hippo::variant_user_settings_layout(&old, &new).map_err(unobserved)
}

fn with_title(dd: &str, title: &str) -> String {
    let (Some(a), Some(b)) = (dd.find("<attl>"), dd.find("</attl>")) else {
        return dd.to_string();
    };
    let mut out = String::with_capacity(dd.len() + title.len());
    out.push_str(&dd[..a + "<attl>".len()]);
    escape(title, &mut out);
    out.push_str(&dd[b..]);
    out
}

fn with_rrvm(dd: &str, mode: &str) -> String {
    let Some(at) = dd
        .find("<m ")
        .or_else(|| dd.find("<m>"))
        .or_else(|| dd.find("<m/>"))
    else {
        return dd.to_string();
    };
    let Some(end) = dd[at..].find('>').map(|e| at + e) else {
        return dd.to_string();
    };
    let tag = &dd[at..end];
    let updated = if let Some(r0) = tag.find("rrvm=\"") {
        let rest = &tag[r0 + 6..];
        let Some(r1) = rest.find('"') else {
            return dd.to_string();
        };
        format!("{}rrvm=\"{mode}\"{}", &tag[..r0], &rest[r1 + 1..])
    } else if let Some(prefix) = tag.strip_suffix('/') {
        format!("{prefix} rrvm=\"{mode}\"/")
    } else {
        format!("{tag} rrvm=\"{mode}\"")
    };
    format!("{}{updated}{}", &dd[..at], &dd[end..])
}

fn verbatim<'a>(n: Node<'a, '_>) -> &'a str {
    &n.document().input_text()[n.range()]
}

fn with_opening_current(t: &str, c: impl std::fmt::Display) -> String {
    let mut t = t.to_string();
    if let Some(at) = t.find("<m ").or_else(|| t.find("<m>"))
        && let Some(end) = t[at..].find('>').map(|e| at + e)
    {
        let close = if t[..end].ends_with('/') {
            end - 1
        } else {
            end
        };
        let head = &t[at..close];
        if let Some(pos) = head.find(" fsff=") {
            t.insert_str(at + pos, &format!(" ce=\"{c}\""));
        } else {
            t.insert_str(close, &format!(" ce=\"{c}\" fsff=\"true\""));
        }
    }
    t
}

fn is_document_form(cfg: &Configuration, o: &Opened) -> bool {
    o.owner
        .and_then(|id| cfg.objects.iter().find(|x| x.id == id))
        .is_some_and(|x| x.kind == MdKind::Document)
}

fn dd_echo(dd: Node<'_, '_>) -> String {
    verbatim(dd).replace(
        "<v8:Type>{http://v8.1c.ru/8.1/data/enterprise/current-config}",
        "<v8:Type>cfg:",
    )
}

fn canonical(n: Node<'_, '_>) -> String {
    canonical_text(verbatim(n), |p| n.lookup_namespace_uri(Some(p)))
}

const SYNCH_ROOT_NS: [(&str, &str); 2] = [
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
];

struct CanonicalElement {
    ns: String,
    outer: usize,
}

fn scoped_name<'a>(
    name: &str,
    scope: &mut Vec<(String, String)>,
    declared: &mut String,
    depth: usize,
    ns_of: &impl Fn(&str) -> Option<&'a str>,
) -> String {
    let Some((prefix, local)) = name.split_once(':') else {
        return name.to_string();
    };
    if scope.iter().any(|(p, _)| p == prefix) {
        return name.to_string();
    }
    let Some(uri) = ns_of(prefix) else {
        return name.to_string();
    };
    if let Some((p, _)) = scope.iter().rev().find(|(_, u)| u == uri) {
        return format!("{p}:{local}");
    }
    let own = format!("d{depth}p");
    let n = 1 + scope.iter().filter(|(p, _)| p.starts_with(&own)).count();
    declared.push_str(&format!(" xmlns:{own}{n}=\"{uri}\""));
    scope.push((format!("{own}{n}"), uri.to_string()));
    format!("{own}{n}:{local}")
}

fn canonical_text<'a>(text: &str, ns_of: impl Fn(&str) -> Option<&'a str>) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut scope: Vec<(String, String)> = SYNCH_ROOT_NS
        .iter()
        .map(|(p, u)| (p.to_string(), u.to_string()))
        .collect();
    let mut stack = vec![CanonicalElement {
        ns: String::new(),
        outer: 0,
    }];
    let mut rest = text;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let Some(gt) = rest[lt..].find('>').map(|k| lt + k) else {
            break;
        };
        let tag = &rest[lt + 1..gt];
        rest = &rest[gt + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            if let Some(e) = stack.pop() {
                scope.truncate(e.outer);
            }
            let local = name.rsplit_once(':').map_or(name, |(_, l)| l);
            out.push_str(&format!("</{local}>"));
            continue;
        }
        let empty = tag.ends_with('/');
        let tag = tag.strip_suffix('/').unwrap_or(tag);
        let (name, attrs) = tag
            .find(|c: char| c.is_whitespace())
            .map_or((tag, ""), |k| (&tag[..k], &tag[k..]));
        let depth = stack.len() + 1;
        let outer = scope.len();
        let parent = stack.last().map(|e| e.ns.clone()).unwrap_or_default();
        let (local, ns) = match name.split_once(':') {
            Some((p, l)) => (l, ns_of(p).map_or_else(|| parent.clone(), str::to_string)),
            None => (name, parent.clone()),
        };
        let given = attributes(attrs);
        for (a, uri) in &given {
            if let Some(p) = a.strip_prefix("xmlns:") {
                scope.push((p.to_string(), uri.to_string()));
            }
        }
        let mut declared = String::new();
        let mut attrs = attrs.to_string();
        let mut names_type = matches!(local, "Type" | "TypeSet");
        if let Some((_, ty)) = given.iter().find(|(a, _)| *a == "xsi:type") {
            names_type |= ty.rsplit(':').next() == Some("Type");
            let scoped = scoped_name(ty, &mut scope, &mut declared, depth, &ns_of);
            attrs = attrs.replacen(
                &format!("xsi:type=\"{ty}\""),
                &format!("xsi:type=\"{scoped}\""),
                1,
            );
        }
        let mut value = None;
        if names_type
            && !empty
            && let Some(end) = rest.find('<')
        {
            value = Some(scoped_name(
                &rest[..end],
                &mut scope,
                &mut declared,
                depth,
                &ns_of,
            ));
            rest = &rest[end..];
        }
        out.push('<');
        out.push_str(local);
        if ns != parent {
            out.push_str(&format!(" xmlns=\"{ns}\""));
        }
        out.push_str(&declared);
        out.push_str(&attrs);
        out.push_str(if empty { "/>" } else { ">" });
        out.push_str(value.as_deref().unwrap_or_default());
        if empty {
            scope.truncate(outer);
        } else {
            stack.push(CanonicalElement { ns, outer });
        }
    }
    out.push_str(rest);
    out
}

const CALL_SETTINGS: &str = "<settings xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"/>";

pub(crate) fn read_only_change(
    form: &crate::form::ServerFormObject,
    before: bool,
) -> (String, String) {
    if !form.take_read_only_set() {
        return Default::default();
    }
    let now = form.read_only();
    let layout = format!(
        "<hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e readOnly=\"{now}\"/></hlfl:elem></hlfl:item>"
    );
    (
        format!("<lf:elemcs type=\"3\" id=\"0\"><lf:main readOnly=\"{now}\"/></lf:elemcs>"),
        if now == before { String::new() } else { layout },
    )
}

fn title_change(o: &Opened, before: &str) -> String {
    let now = o.form.form.title_now();
    if now == before {
        return String::new();
    }
    let mut out = String::from("<lf:elemcs type=\"3\" id=\"0\"><lf:main><lf:title>");
    escape(&now, &mut out);
    out.push_str("</lf:title></lf:main></lf:elemcs>");
    out
}

fn saving_unchanged(o: &Opened, before: &[&'static str; 2]) -> Result<(), QueryError> {
    let now = saving_now(o);
    match crate::data_settings::PROPERTIES
        .iter()
        .zip(now.iter().zip(before))
        .find(|(_, (a, b))| a != b)
    {
        Some(((name, ..), _)) => Err(unobserved(format!("{name} of the form changed by a call"))),
        None => Ok(()),
    }
}

fn saving_now(o: &Opened) -> [&'static str; 2] {
    crate::data_settings::PROPERTIES.map(|(name, ..)| crate::data_settings::now(&o.form.form, name))
}

fn desc_version(o: &Opened, counters: &Counters) -> u64 {
    if counters.desc > 0 || counters.anew {
        return counters.desc;
    }
    u64::from(!CodeAttributes::of(&o.form.form).is_empty())
}

#[derive(Clone)]
pub(crate) struct CodeAttributes {
    added: Vec<crate::AddedAttribute>,
    columns: Vec<crate::form::AddedColumn>,
}

impl CodeAttributes {
    pub(crate) fn of(form: &crate::ServerFormObject) -> CodeAttributes {
        let c = form.attribute_changes();
        CodeAttributes {
            added: c.added.clone(),
            columns: c.columns.clone(),
        }
    }

    fn is_empty(&self) -> bool {
        self.added.is_empty() && self.columns.is_empty()
    }
}

fn desc_seq(counters: &Counters, code: &CodeAttributes) -> u64 {
    if counters.desc > 0 || counters.anew {
        return counters.desc_seq;
    }
    if code.is_empty() {
        return 0;
    }
    super::query::opening_description_seq(code.added.iter().any(|a| a.table))
}

fn described_by(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    before: &CodeAttributes,
    code: &CodeAttributes,
) -> Result<Descr, QueryError> {
    let mut d = Descr::clone(&o.descr);
    for a in before.added.iter().chain(&code.added).filter(|a| a.table) {
        let name = format!("root.{}", a.name);
        let item = format!("{name}.item");
        d.structures.retain(|s| s.name != item);
        d.collections.retain(|c| c.name != name);
    }
    for c in before.columns.iter().chain(&code.columns) {
        let rows = format!("root.{}.item", c.path);
        if let Some(s) = (d.structures.iter_mut()).find(|s| crate::names::same(&s.name, &rows)) {
            s.fields.retain(|f| {
                f.name
                    .as_deref()
                    .is_none_or(|n| !crate::names::same(n, &c.name))
            });
        }
    }
    super::query::add_columns(&mut d, cfg, ex, &code.added, &code.columns)?;
    Ok(d)
}

fn with_added(
    ex: &mut Execution,
    cfg: &Configuration,
    mut d: Descr,
    added: &[crate::AddedAttribute],
) -> Result<Descr, QueryError> {
    let first = d
        .structure("root")
        .map_or(0, |r| super::query::first_added_id(&r.fields));
    let mut new = Vec::with_capacity(added.len());
    for a in added {
        let ty = match added_table(&d, &a.name) {
            Some(path) => FieldKind::Object(path),
            None => FieldKind::Value(added_field(cfg, ex, a)?),
        };
        new.push(super::descr::Field {
            id: (first + a.number).to_string(),
            name: Some(a.name.clone()),
            name_ru: None,
            read_only: false,
            ty,
        });
    }
    if let Some(root) = d.structures.iter_mut().find(|s| s.name == "root") {
        root.fields.extend(new);
    }
    Ok(d)
}

fn field_type(ty: &FieldKind) -> String {
    let mut out = String::new();
    match ty {
        FieldKind::Value(t) => super::descr::type_element(&mut out, t),
        FieldKind::Object(path) => leaf(
            &mut out,
            "uo:type",
            &[("object", "true"), ("name", path)],
            "",
        ),
    }
    out
}

type FieldKey = (String, Option<String>, String);

fn field_key(f: &super::descr::Field) -> FieldKey {
    (f.id.clone(), f.name.clone(), field_type(&f.ty))
}

fn description_difference(was: &Descr, now: &Descr) -> (String, u64) {
    let same = |a: &str, b: &str| bsl_prim::fold_name(a) == bsl_prim::fold_name(b);
    let structure = |d: &'_ Descr, n: &str| d.structures.iter().position(|s| same(&s.name, n));
    let collection = |d: &'_ Descr, n: &str| d.collections.iter().any(|c| same(&c.name, n));
    let mut out = String::new();
    let structures: Vec<_> = (now.structures.iter())
        .filter(|s| structure(was, &s.name).is_none())
        .collect();
    if !structures.is_empty() {
        out.push_str("<uo:added>");
        for s in &structures {
            let fields: String = (s.fields.iter())
                .map(|f| difference_field("uo:field", f))
                .collect();
            write_element(&mut out, "uo:structure", &s.name, &fields);
        }
        for c in now.collections.iter().filter(|c| !collection(was, &c.name)) {
            let a = [
                ("name", c.name.as_str()),
                ("maxCount", "-1"),
                ("itemType", c.item.as_str()),
            ];
            leaf(&mut out, "uo:collection", &a, "");
        }
        out.push_str("</uo:added>");
    }
    let gone: Vec<&str> = (was.structures.iter().map(|s| s.name.as_str()))
        .filter(|n| structure(now, n).is_none())
        .chain((was.collections.iter().map(|c| c.name.as_str())).filter(|n| !collection(now, n)))
        .collect();
    for n in &gone {
        leaf(&mut out, "uo:removed", &[], n);
    }
    let (root, rows): (Vec<_>, Vec<_>) = (now.structures.iter()).partition(|s| s.name == "root");
    let mut changed = false;
    for s in rows.into_iter().chain(root) {
        let Some(old) = structure(was, &s.name).and_then(|i| was.structures.get(i)) else {
            continue;
        };
        let kept = (old.fields.iter().zip(&s.fields))
            .take_while(|(a, b)| a.id == b.id)
            .count();
        let mut inner = String::new();
        for f in s.fields.iter().skip(kept) {
            inner.push_str(&difference_field("uo:added", f));
        }
        for f in old.fields.iter().skip(kept) {
            leaf(&mut inner, "uo:removed", &[], &f.id);
        }
        for (a, b) in old.fields.iter().zip(&s.fields).take(kept) {
            let names = [a, b].map(|f| f.name.as_deref().unwrap_or_default());
            if !same(names[0], names[1]) || field_type(&a.ty) != field_type(&b.ty) {
                inner.push_str(&difference_field("uo:changed", b));
            }
        }
        if !inner.is_empty() {
            changed = true;
            write_element(&mut out, "uo:changed", &s.name, &inner);
        }
    }
    let lists = !structures.is_empty() || !gone.is_empty();
    (out, u64::from(lists) + u64::from(changed))
}

fn write_element(out: &mut String, tag: &str, name: &str, inner: &str) {
    open(out, tag, &[("name", name)], inner.is_empty());
    if !inner.is_empty() {
        out.push_str(inner);
        super::xml::end(out, tag);
    }
}

fn difference_field(tag: &str, f: &super::descr::Field) -> String {
    let mut a = vec![("id", f.id.as_str())];
    a.push(("name", f.name.as_deref().unwrap_or_default()));
    if let Some(ru) = &f.name_ru {
        a.push(("nameRu", ru));
    }
    if f.id == super::descr::SOURCE_LINE_ID {
        a.push(("mode", "r"));
    }
    if f.read_only || f.id == super::descr::SOURCE_LINE_ID {
        a.push(("imode", "r"));
    }
    let mut out = String::new();
    open(&mut out, tag, &a, false);
    out.push_str(&field_type(&f.ty));
    super::xml::end(&mut out, tag);
    out
}

fn describe_again(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    before: &CodeAttributes,
) -> Result<(String, u64), QueryError> {
    let code = CodeAttributes::of(&o.form.form);
    let now = described_by(ex, cfg, o, before, &code)?;
    let was = with_added(ex, cfg, Descr::clone(&o.descr), &before.added)?;
    let full = with_added(ex, cfg, now.clone(), &code.added)?;
    let tables = |d: &Descr| -> Vec<(String, Vec<FieldKey>)> {
        (d.structures.iter())
            .map(|s| (s.name.clone(), s.fields.iter().map(field_key).collect()))
            .collect()
    };
    if tables(&now) != tables(&o.descr) {
        o.descr.replace(now);
    }
    Ok(description_difference(&was, &full))
}

fn write_description_changes(
    out: &mut String,
    counters: &mut Counters,
    before: &CodeAttributes,
    operations: u64,
    (difference, steps): (String, u64),
) -> Result<(), QueryError> {
    let base = if counters.desc == 0 && !counters.anew {
        u64::from(!before.is_empty())
    } else {
        counters.desc
    };
    let seq = desc_seq(counters, before) + steps;
    counters.desc = base + u64::from(steps > 0);
    counters.desc_seq = seq;
    counters.add((u64::from(operations > 0), operations))?;
    let [sin, seq, sin_uo, seq_uo] =
        [counters.desc, counters.desc_seq, counters.sin, counters.seq].map(|n| n.to_string());
    let a = [
        ("sin", sin.as_str()),
        ("seq", &seq),
        ("sinUo", &sin_uo),
        ("seqUo", &seq_uo),
    ];
    open(out, "pdchs", &a, difference.is_empty());
    if !difference.is_empty() {
        out.push_str(&difference);
        out.push_str("</pdchs>");
    }
    Ok(())
}

fn added_field(
    cfg: &Configuration,
    ex: &mut Execution,
    a: &crate::AddedAttribute,
) -> Result<super::descr::FieldType, QueryError> {
    super::descr::added_type(cfg, ex, &a.types).map_err(|e| match e {
        super::descr::DescrError::UnknownForm => unobserved("the type of an added attribute"),
        super::descr::DescrError::Unobserved(w) => QueryError::Unobserved(w),
    })
}

fn write_all_data(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    added: &[crate::AddedAttribute],
) -> Result<(), QueryError> {
    let mut inner = String::new();
    let (mut shown, skipped) = write_root_values_inner(
        &mut inner,
        ex,
        o,
        &o.descr,
        SheetPlace::CallData(&o.fid),
        ListValue::Refuse("a dynamic list in the data of a call that added attributes"),
    )?;
    let root_len = o.descr.structure("root").map_or(0, |s| s.fields.len());
    for (i, a) in added.iter().enumerate() {
        shown.push((root_len + i).to_string());
        let v = o
            .form
            .form
            .attribute(&a.name)
            .ok_or_else(|| unobserved(format!("the attribute {}", a.name)))?;
        if let Some(path) = added_table(&o.descr, &a.name) {
            let c = super::query::coll_of(&v, &path)?;
            let full = c.changes().full;
            if full && c.len() == 0 && !o.descr.is_tree(&path) {
                inner.push_str(&format!(
                    "<uo:v count=\"0\" lastId=\"{}\" fullChanged=\"true\" firstAddedLine=\"-1\" ids=\"\"/>",
                    c.last_id()
                ));
                continue;
            }
            super::query::write_collection_of(&mut inner, ex, &o.descr, &path, &v, full)
                .map_err(|e| of_attribute(&a.name, e))?;
            continue;
        }
        let field = added_field(cfg, ex, a)?;
        if field.ids == [super::descr::VALUE_LIST] {
            super::query::write_xdto(&mut inner, ex, &v)?;
        } else {
            write_field_value(&mut inner, ex, &field, &v)?;
        }
    }
    if skipped {
        out.push_str(&format!("<props fields=\"{}\">", shown.join(" ")));
    } else {
        out.push_str("<props>");
    }
    out.push_str(&inner);
    out.push_str("</props>");
    Ok(())
}

enum ListValue<'a> {
    Refuse(&'a str),
    Single {
        name: &'a str,
        value: &'a str,
        refuse: &'a str,
    },
    Full(&'a Configuration),
}

pub(crate) fn write_synch_dynamic_list(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    name: &str,
    value: &Value,
    known: Option<&[(String, u32)]>,
) -> Result<(), QueryError> {
    let ctx = super::query::open_list_context(o)
        .ok_or_else(|| unobserved("synchException of a form with a dynamic list"))?;
    let entry = ctx
        .lists
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| unobserved("synchException of a form with a dynamic list"))?;
    let live_list = o.lists.iter().find(|l| l.attr.eq_ignore_ascii_case(name));
    let (live_loaded, min_version) = match live_list {
        Some(l) => {
            let cur_order = l.user_order.borrow();
            let cur_wire = l.user_settings_xml.borrow();
            let cur_variant = l.variant_xml.borrow();
            let sent = l.sent_version.get();
            let init_wire = entry.loaded.as_ref().and_then(|v| v.wire.as_deref());
            let init_all = entry.loaded.as_ref().map(|v| v.all.as_str());
            let unchanged = sent.is_none()
                && cur_order.as_slice() == entry.initial_order.as_slice()
                && cur_wire.as_deref() == init_wire
                && cur_variant.as_deref() == init_all;
            let loaded = if unchanged {
                entry.loaded.clone()
            } else if cur_order.is_empty() && cur_wire.is_none() && cur_variant.is_none() {
                None
            } else {
                let order = cur_order
                    .iter()
                    .map(|(f, desc)| (f.clone(), if *desc { "Desc" } else { "Asc" }.to_string()))
                    .collect();
                Some(super::dlist::LoadedVariant {
                    order,
                    user: Default::default(),
                    wire: cur_wire.clone(),
                    all: cur_variant.clone().unwrap_or_default(),
                    cache_uses: entry
                        .loaded
                        .as_ref()
                        .map(|v| v.cache_uses.clone())
                        .unwrap_or_default(),
                })
            };
            (loaded, sent)
        }
        None => (entry.loaded.clone(), None),
    };
    let fo_hidden = super::fo::hidden(cfg, ex, &o.described(cfg), &o.form.form.fo_params());
    let user_hidden = super::elements::user_hidden_with(cfg, &o.described(cfg), &o.rights);
    let connected = super::dlist::table_connected(
        &ctx.desc.items,
        Some(o.form.form.items()),
        &fo_hidden,
        &user_hidden,
        &o.rights,
        name,
    );
    let mut dl_xml = String::new();
    let desc = super::created::desc_with_added_columns(&o.form, &ctx.desc);
    super::dlist::write(
        &mut dl_xml,
        ex,
        cfg,
        &desc,
        &ctx.form_text,
        name,
        &o.fid,
        ctx.form_guid,
        Some(value),
        &entry.open_filter,
        ctx.generated,
        &o.rights,
        &entry.chars,
        live_loaded.as_ref(),
        entry.from_pool,
        connected,
        &o.form.form.fo_params(),
        known,
    )?;
    if let Some(sv) = min_version
        && let Some(start) = dl_xml.rfind("<dl:ChangesVersion>")
        && let Some(end_rel) = dl_xml[start..].find("</dl:ChangesVersion>")
    {
        let num_start = start + "<dl:ChangesVersion>".len();
        let num_end = start + end_rel;
        if let Ok(cur) = dl_xml[num_start..num_end].parse::<u32>()
            && cur < sv
        {
            dl_xml.replace_range(num_start..num_end, &sv.to_string());
        }
    }
    if let Some(gt) = dl_xml.find('>') {
        let head = &dl_xml[..gt];
        let mut extra = String::new();
        for (prefix, uri) in [
            ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
            ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
            ("v8", "http://v8.1c.ru/8.1/data/core"),
            ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
        ] {
            let needle = format!("{prefix}:");
            let decl = format!("xmlns:{prefix}=");
            if dl_xml.contains(&needle) && !head.contains(&decl) {
                extra.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
            }
        }
        if !extra.is_empty() {
            dl_xml.insert_str(gt, &extra);
        }
    }
    out.push_str(&dl_xml);
    Ok(())
}

fn write_root_values_inner(
    out: &mut String,
    ex: &mut Execution,
    o: &Opened,
    d: &super::descr::Descr,
    sheet: SheetPlace<'_>,
    lists: ListValue<'_>,
) -> Result<(Vec<String>, bool), QueryError> {
    let root = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let mut shown = Vec::with_capacity(root.fields.len());
    let mut skipped = false;
    for (idx, f) in root.fields.iter().enumerate() {
        if o.rights
            .field_imode_of("root", f.name.as_deref(), f.name_ru.as_deref())
            == Some(super::rights::FieldIMode::None)
        {
            skipped = true;
            continue;
        }
        shown.push(idx.to_string());
        let name = f.name.clone().unwrap_or_default();
        let v = o
            .form
            .form
            .attribute(&name)
            .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
        match &f.ty {
            FieldKind::Value(t) if t.ids == [super::descr::DYNAMIC_LIST] => match lists {
                ListValue::Single {
                    name: l,
                    value,
                    refuse,
                } => {
                    if l == name {
                        out.push_str("<uo:v>");
                        out.push_str(value);
                        out.push_str("</uo:v>");
                    } else {
                        return Err(unobserved(refuse.to_string()));
                    }
                }
                ListValue::Refuse(msg) => return Err(unobserved(msg.to_string())),
                ListValue::Full(cfg) => write_synch_dynamic_list(out, ex, cfg, o, &name, &v, None)?,
            },
            FieldKind::Object(path) if d.collection(path).is_some() => {
                super::query::write_collection(out, ex, d, path, &v)
                    .map_err(|e| of_attribute(&name, e))?
            }
            FieldKind::Value(t)
                if t.ids == [super::descr::VALUE_LIST]
                    || t.ids == [super::descr::STANDARD_PERIOD]
                    || t.ids == [super::descr::TYPE_DESCRIPTION] =>
            {
                super::query::write_xdto(out, ex, &v).map_err(|e| of_attribute(&name, e))?
            }
            FieldKind::Object(path) => super::query::write_structure(
                out,
                ex,
                d,
                path,
                &v,
                None,
                set_filter(o, &name),
                &o.rights,
                yellowcode_core::remote::planner::REQUEST_PREFIXES,
            )?,
            FieldKind::Value(t) => {
                if !write_sheet_at(out, ex, &v, sheet).map_err(|e| of_attribute(&name, e))? {
                    write_field_value(out, ex, t, &v).map_err(|e| of_attribute(&name, e))?;
                }
            }
        }
    }
    Ok((shown, skipped))
}

fn current_of_request(o: &Opened, flat: &[(i32, String, ItemKind)], r: Node) -> Value {
    let id: Option<i32> = child(r, "dd")
        .and_then(|dd| {
            dd.children()
                .find(|c| c.is_element() && c.tag_name().name() == "m")
        })
        .and_then(|m| m.attribute("ce"))
        .and_then(|v| v.parse().ok());
    let item = id
        .and_then(|id| flat.iter().find(|(i, _, _)| *i == id))
        .and_then(|(_, name, _)| items_of(o)?.by_name(name));
    match item {
        Some(i) => Value::Object(i as bsl_vm::ObjRef),
        None => Value::Undefined,
    }
}

fn assigned_current_id(
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
) -> Result<Option<i32>, QueryError> {
    let Some(v) = o.form.form.assigned_current_item() else {
        return Ok(None);
    };
    let name = match &v {
        Value::Object(obj) => obj
            .as_any()
            .downcast_ref::<crate::items::ItemObject>()
            .map(|i| i.name().to_string()),
        _ => None,
    }
    .ok_or_else(|| unobserved("a current item that is not an item of the form"))?;
    flat.iter()
        .find(|(_, n, _)| crate::names::same(n, &name))
        .map(|(id, _, _)| *id)
        .or_else(|| super::created::created_id_of(&o.form, &o.spec_items, 0, &name, o.created_base))
        .map(Some)
        .ok_or_else(|| unobserved(format!("the current item {name} of no id")))
}

fn without_states(dd: &str) -> String {
    let mut t = dd.to_string();
    while let Some(at) = t.find("<shs ") {
        let Some(gt) = t[at..].find('>').map(|k| at + k) else {
            break;
        };
        let end = if t[..gt].ends_with('/') {
            gt + 1
        } else {
            match t[gt..].find("</shs>") {
                Some(k) => gt + k + "</shs>".len(),
                None => break,
            }
        };
        t.replace_range(at..end, "");
    }
    while let Some(at) = t.find("<f id=\"") {
        let Some(gt) = t[at..].find('>').map(|k| at + k) else {
            break;
        };
        if t[gt + 1..].starts_with("</f>") && !t[..gt].ends_with('/') {
            t.replace_range(at..gt + 1 + "</f>".len(), "");
        } else {
            break;
        }
    }
    t
}

fn without_jobs(dd: &str) -> String {
    let mut t = dd.to_string();
    while let Some(at) = t.find("<jobs>") {
        let Some(end) = t[at..].find("</jobs>") else {
            break;
        };
        t.replace_range(at..at + end + "</jobs>".len(), "");
    }
    t
}

fn with_pages(dd: &str, changed: &[(i32, String)]) -> String {
    let mut t = dd.to_string();
    for (id, cp) in changed {
        let mut page = String::new();
        super::xml::escape(cp, &mut page);
        let open = format!("<g id=\"{id}\" cp=\"");
        if let Some(at) = t.find(&open) {
            let from = at + open.len();
            let to = from + t[from..].find('"').unwrap_or(0);
            t = format!("{}{page}{}", &t[..from], &t[to..]);
            continue;
        }
        let g = format!("{open}{page}\"/>");
        let at = match (t.find("</m>"), t.find("<m")) {
            (Some(end), _) => end + "</m>".len(),
            (None, Some(m)) => m + t[m..].find("/>").map_or(0, |k| k + 2),
            (None, None) => t.find('>').map_or(0, |k| k + 1),
        };
        t.insert_str(at, &g);
    }
    super::dd_order::dd_in_order(&t)
}

fn without_left_current(dd: &str, items: &[form_model::Item], changed: &[(i32, String)]) -> String {
    let Some(at) = dd.find("<m ") else {
        return dd.to_string();
    };
    let end = at + dd[at..].find('>').unwrap_or(0);
    let tag = &dd[at..end];
    let Some(k) = tag.find(" ce=\"") else {
        return dd.to_string();
    };
    let from = k + " ce=\"".len();
    let to = from + tag[from..].find('"').unwrap_or(0);
    let Ok(ce) = tag[from..to].parse::<i32>() else {
        return dd.to_string();
    };
    fn path(items: &[form_model::Item], id: i32, up: &mut Vec<(i32, String)>) -> bool {
        for it in items {
            if it.id == id {
                return true;
            }
            let pages = matches!(it.kind, form_model::ItemKind::Pages);
            for page in &it.children {
                if pages {
                    up.push((it.id, page.name.clone()));
                }
                if page.id == id || path(&page.children, id, up) {
                    return true;
                }
                if pages {
                    up.pop();
                }
            }
        }
        false
    }
    let mut up = Vec::new();
    if !path(items, ce, &mut up) {
        return dd.to_string();
    }
    let left = up
        .iter()
        .any(|(g, page)| changed.iter().any(|(c, cp)| c == g && cp != page));
    if !left {
        return dd.to_string();
    }
    let new_tag = format!("{}{}", &tag[..k], &tag[to + 1..]);
    format!("{}{new_tag}{}", &dd[..at], &dd[end..])
}

fn client_modified(r: Node) -> bool {
    child(r, "dd")
        .and_then(|dd| child(dd, "m"))
        .and_then(|m| m.attribute("mdf"))
        == Some("true")
}

fn client_locked(r: Node) -> bool {
    child(r, "dd")
        .and_then(|dd| child(dd, "m"))
        .and_then(|m| m.attribute("dl"))
        == Some("true")
}

fn with_data_locked(dd: &str, on: bool) -> String {
    let Some(at) = dd.find("<m ").or_else(|| dd.find("<m>")) else {
        return dd.to_string();
    };
    let end = at + dd[at..].find('>').unwrap_or(0);
    let tag = &dd[at..end];
    let marked = tag.contains(" dl=\"true\"");
    if on == marked {
        return dd.to_string();
    }
    let tag = if on {
        let after = " mdf=\"true\"";
        match tag.find(after) {
            Some(k) => format!(
                "{} dl=\"true\"{}",
                &tag[..k + after.len()],
                &tag[k + after.len()..]
            ),
            None => format!("<m dl=\"true\"{}", &tag[2..]),
        }
    } else {
        tag.replacen(" dl=\"true\"", "", 1)
    };
    format!("{}{tag}{}", &dd[..at], &dd[end..])
}

fn with_modified(dd: &str, on: bool) -> String {
    let t = dd.replacen(" mdf=\"true\"", "", 1);
    if on {
        t.replacen("<m", "<m mdf=\"true\"", 1)
    } else {
        t
    }
}

fn with_current_item(dd: &str, id: i32) -> String {
    let Some(at) = dd.find("<m ").or_else(|| dd.find("<m>")) else {
        return dd.to_string();
    };
    let end = at + dd[at..].find('>').unwrap_or(0);
    let tag = &dd[at..end];
    let new_tag = match tag.find(" ce=\"") {
        Some(k) => {
            let from = k + " ce=\"".len();
            let to = from + tag[from..].find('"').unwrap_or(0);
            format!("{}{id}{}", &tag[..from], &tag[to..])
        }
        None => format!("<m ce=\"{id}\"{}", &tag[2..]),
    };
    let new_tag = if new_tag.contains(" fsff=") {
        new_tag
    } else {
        let after = new_tag.find(" ce=\"").map_or(2, |k| k + 5);
        let k = after + new_tag[after..].find('"').map_or(0, |q| q + 1);
        format!("{} fsff=\"true\"{}", &new_tag[..k], &new_tag[k..])
    };
    format!("{}{new_tag}{}", &dd[..at], &dd[end..])
}

const SET_FO_PARAMS: &str = "form::setFuncOptionsParams";
const FORCE_LOCK: &str = "form::forceLockProperties";

fn is_message(d: &str, key: &str, prefix: bool) -> bool {
    appobj::errors::msg(key).is_some_and(|m| {
        [m.ru, m.en]
            .iter()
            .any(|t| if prefix { d.starts_with(t) } else { d == *t })
    })
}

fn arg_val(a: &Arg) -> Value {
    match a {
        Arg::Val(v) => v.clone(),
        Arg::Place(p) => p.temp_value().unwrap_or_default(),
        _ => Value::Undefined,
    }
}

fn is_version_mismatch(e: &bsl_vm::Exception) -> bool {
    let bsl_vm::Exception::Catchable(info) = e else {
        return false;
    };
    let mut cur = Some(info.as_ref());
    while let Some(i) = cur {
        if i.key == Some(appobj::errors::keys::OBJECT_VERSION_MISMATCH) {
            return true;
        }
        let d = i.description.to_string_lossy();
        if is_message(&d, appobj::errors::keys::OBJECT_VERSION_MISMATCH, false) {
            return true;
        }
        cur = i.cause.as_deref();
    }
    false
}

fn object_locked_descr(e: &bsl_vm::Exception) -> Option<String> {
    let bsl_vm::Exception::Catchable(info) = e else {
        return None;
    };
    let mut cur = Some(info.as_ref());
    while let Some(i) = cur {
        let d = i.description.to_string_lossy();
        if is_message(&d, appobj::errors::keys::OBJECT_LOCKED, true) {
            return Some(d);
        }
        cur = i.cause.as_deref();
    }
    None
}

fn log_form_version_mismatch() -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"lfexc:LogFormException\" clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-18\">\
<descr xmlns=\"http://v8.1c.ru/8.1/data/core\">Данные были изменены или удалены другим пользователем</descr>\
<lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000100000000000</category>\
<uiHelperUUID xmlns=\"http://v8.1c.ru/8.1/data/core\">ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e</uiHelperUUID>\
</exception>",
    );
    out
}

fn log_form_object_locked(descr: &str) -> String {
    let mut computer = String::new();
    let mut user = String::new();
    let mut session = String::new();
    let mut started = String::new();
    let mut app = String::new();
    if let Some((_, details)) = descr.split_once('\n') {
        for part in details.split(", ") {
            if let Some(v) = part
                .strip_prefix("компьютер: ")
                .or_else(|| part.strip_prefix("computer: "))
            {
                computer = v.trim().to_string();
            } else if let Some(v) = part
                .strip_prefix("пользователь: ")
                .or_else(|| part.strip_prefix("user: "))
            {
                user = v.trim().to_string();
            } else if let Some(v) = part
                .strip_prefix("сеанс: ")
                .or_else(|| part.strip_prefix("session: "))
            {
                session = v.trim().to_string();
            } else if let Some(v) = part
                .strip_prefix("начат: ")
                .or_else(|| part.strip_prefix("started: "))
            {
                started = v.trim().to_string();
            } else if let Some(v) = part
                .strip_prefix("приложение: ")
                .or_else(|| part.strip_prefix("application:"))
            {
                app = v.trim().to_string();
            }
        }
    }
    let mut info_lines = Vec::new();
    if !computer.is_empty() {
        info_lines.push(format!("Компьютер: {computer}"));
    }
    if !user.is_empty() {
        info_lines.push(format!("Пользователь: {user}"));
    }
    if !session.is_empty() {
        info_lines.push(format!("Сеанс: {session}"));
    }
    if !started.is_empty() {
        info_lines.push(format!("Начат: {started}"));
    }
    if !app.is_empty() {
        info_lines.push(format!("Приложение: {app}"));
    }
    let block_info = info_lines.join("\n");
    let user_id = "00000000-0000-0000-0000-000000000000";
    let seance_id = super::session::uuid_of(format!("edit-lock-seance:{session}").as_bytes());
    let finish_descr = format!("сеанс: {session}, начат: {started}, приложение: {app}");

    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"lfexc:LogFormException\" clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-54\">\
<descr xmlns=\"http://v8.1c.ru/8.1/data/core\">",
    );
    escape(descr, &mut out);
    out.push_str(
        "</descr><inner xmlns=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:olexc=\"http://v8.1c.ru/8.2/managed-application/objectlocksexception\" \
xsi:type=\"olexc:ObjectLocksException\" clsid=\"e0506925-b3e4-4dfb-b2fd-309eb7908ae3\" \
reason=\"1\" userID=\"",
    );
    out.push_str(user_id);
    out.push_str("\" isFormatted=\"false\" allowTerminationAtSessionStart=\"false\"><descr>");
    escape(descr, &mut out);
    out.push_str(
        "</descr><category>00000000000000100000000000</category>\
<uiHelperUUID>ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e</uiHelperUUID>",
    );
    leaf(&mut out, "olexc:seanceIDs", &[], &seance_id);
    if user.is_empty() {
        out.push_str("<olexc:blockUserName/>");
    } else {
        leaf(&mut out, "olexc:blockUserName", &[], &user);
    }
    if computer.is_empty() {
        out.push_str("<olexc:blockComputerName/>");
    } else {
        leaf(&mut out, "olexc:blockComputerName", &[], &computer);
    }
    leaf(&mut out, "olexc:blockInfo", &[], &block_info);
    leaf(&mut out, "olexc:frmtDescr", &[], descr);
    open(
        &mut out,
        "olexc:seancesToFinish",
        &[
            ("seanceID", &seance_id),
            ("descr", &finish_descr),
            ("seancePID", "0"),
        ],
        true,
    );
    out.push_str("</inner>");
    leaf(
        &mut out,
        "lfexc:string0",
        &[],
        &format!("{user_id};{computer}"),
    );
    leaf(&mut out, "lfexc:string1", &[], &format!("{seance_id};"));
    leaf(&mut out, "lfexc:string2", &[], &block_info);
    out.push_str(
        "<lfexc:string3/><category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category>\
<creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>",
    );
    out
}

fn force_lock_properties(
    app: &Application,
    ex: &mut Execution,
    args: &[Arg],
) -> Result<Value, QueryError> {
    if args.len() < 5 {
        return Err(QueryError::Request(format!(
            "{FORCE_LOCK}: expected at least 5 parameters, got {}",
            args.len()
        )));
    }
    let Value::Bool(lock) = arg_val(&args[0]) else {
        return Err(QueryError::Request(format!(
            "{FORCE_LOCK}: parameter 1 must be a boolean"
        )));
    };
    let Value::String(fid_s) = arg_val(&args[1]) else {
        return Err(QueryError::Request(format!(
            "{FORCE_LOCK}: parameter 2 must be the form identifier"
        )));
    };
    if matches!(arg_val(&args[3]), Value::String(k) if k.to_string_lossy() == "consts") {
        let count = match args.get(5).map(arg_val) {
            Some(Value::Number(n)) => n.to_string().parse::<usize>().ok(),
            _ => None,
        }
        .ok_or_else(|| QueryError::Request(format!("{FORCE_LOCK}: the number of the constants")))?;
        if args.len() != 6 + count {
            return Err(QueryError::Request(format!(
                "{FORCE_LOCK}: {count} constants, {} parameters",
                args.len()
            )));
        }
        return Ok(Value::Number(bsl_prim::Number::from(0i64)));
    }
    let key = arg_val(&args[4]);
    if appobj::values::refs::as_ref(&key).is_some()
        && matches!(
            ex.call_method(&key, "Пустая", &mut [], true)
                .map_err(code)?,
            Value::Bool(true)
        )
    {
        return Ok(Value::Number(bsl_prim::Number::from(if lock {
            2i64
        } else {
            0i64
        })));
    }
    let fid_uuid = ex
        .construct_by_name(
            "УникальныйИдентификатор",
            &mut [Arg::Val(Value::from(fid_s.to_string_lossy().as_str()))],
        )
        .map_err(code)?;
    let record =
        matches!(arg_val(&args[3]), Value::String(k) if k.to_string_lossy() == "infoRegRec");
    if lock {
        let version = if record {
            Value::Undefined
        } else {
            args.get(5).map(arg_val).unwrap_or(Value::Undefined)
        };
        ex.call_global(
            "ЗаблокироватьДанныеДляРедактирования",
            &mut [Arg::Val(key), Arg::Val(version), Arg::Val(fid_uuid)],
        )
        .map_err(|e| {
            if is_version_mismatch(&e) {
                QueryError::Raised(log_form_version_mismatch())
            } else if let Some(descr) = object_locked_descr(&e) {
                QueryError::Raised(log_form_object_locked(&descr))
            } else {
                code(e)
            }
        })?;
    } else if matches!(arg_val(&args[2]), Value::Bool(true)) {
        match appobj::force_unlock(app, ex, &key) {
            Ok(()) => {}
            Err(bsl_vm::CallError::Exc(e)) => return Err(code(e)),
            Err(bsl_vm::CallError::Host(h)) => {
                let e = ex.error(h);
                return Err(code(e));
            }
        }
    } else {
        ex.call_global(
            "РазблокироватьДанныеДляРедактирования",
            &mut [Arg::Val(key), Arg::Val(fid_uuid)],
        )
        .map_err(code)?;
    }
    Ok(Value::Number(bsl_prim::Number::from(0i64)))
}
const FILL_CHECK: &str = "form::fillCheck";

fn fill_check(ex: &mut Execution, cfg: &Configuration, o: &Opened) -> Result<bool, QueryError> {
    if o.main.is_some() {
        return Err(unobserved(
            "form::fillCheck of a form with a main attribute",
        ));
    }
    if o.form.form.handler("FillCheckProcessingAtServer").is_some() {
        return Err(unobserved(
            "form::fillCheck of a form with ОбработкаПроверкиЗаполненияНаСервере",
        ));
    }
    let id = o
        .described(cfg)
        .rsplit(':')
        .next()
        .and_then(brace::Guid::parse)
        .ok_or_else(|| unobserved(format!("form::fillCheck: the form {}", o.form_id)))?;
    let text = super::descr::form_xml_text(cfg, id)
        .ok_or_else(|| unobserved("form::fillCheck: the description of the form"))?;
    let doc = xml_tree::parse(&text).map_err(|e| unobserved(e.to_string()))?;
    let Some(attrs) = doc
        .root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Attributes")
    else {
        return Ok(true);
    };
    let mut filled = true;
    for a in attrs
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "Attribute")
    {
        let checked = a.children().any(|n| {
            n.tag_name().name() == "FillCheck" && n.text().map(str::trim) == Some("ShowError")
        });
        let columns = a.descendants().any(|n| {
            n.tag_name().name() == "Column"
                && n.children().any(|c| {
                    c.tag_name().name() == "FillCheck"
                        && c.text().map(str::trim) == Some("ShowError")
                })
        });
        let name = a.attribute("name").unwrap_or_default();
        if columns {
            return Err(unobserved(format!(
                "form::fillCheck of the columns of the attribute {name}"
            )));
        }
        if !checked {
            continue;
        }
        let value = o
            .form
            .form
            .attribute(name)
            .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
        let collection = a
            .descendants()
            .filter(|n| n.tag_name().name() == "Type")
            .filter_map(|n| n.text())
            .any(|t| {
                [
                    "ValueTable",
                    "ValueTree",
                    "ValueList",
                    "FormDataCollection",
                    "FormDataTree",
                ]
                .iter()
                .any(|k| t.contains(k))
            });
        if collection {
            return Err(unobserved(format!(
                "form::fillCheck of the collection {name}"
            )));
        }
        let given = ex
            .call_global("ЗначениеЗаполнено", &mut [Arg::Val(value)])
            .map_err(code)?;
        if matches!(given, Value::Bool(true)) {
            continue;
        }
        let title = a
            .children()
            .find(|n| n.tag_name().name() == "Title")
            .and_then(|t| {
                t.descendants()
                    .find(|n| n.tag_name().name() == "content")
                    .and_then(|n| n.text())
            })
            .unwrap_or(name);
        ex.push_message(bsl_vm::UserMessage {
            text: format!("Поле \"{title}\" не заполнено."),
            status: None,
        });
        filled = false;
    }
    Ok(filled)
}

const READ: &str = "controller::read";

fn reread(ex: &mut Execution, o: &Opened) -> Result<(), QueryError> {
    let main = o
        .main
        .clone()
        .ok_or_else(|| unobserved("controller::read of a form without a main attribute"))?;
    let data = o
        .form
        .form
        .attribute(&main)
        .ok_or_else(|| unobserved(format!("the attribute {main}")))?;
    if record_set_form(o) {
        return reread_record_set(ex, o, &main, &data);
    }
    let object = crate::data::object_of(ex, &data)
        .map_err(code)?
        .ok_or_else(|| unobserved("controller::read: the main attribute is no object"))?;
    if let Some(register) = crate::data::applied_name(ex, &object).and_then(|n| {
        n.strip_prefix("РегистрСведенийМенеджерЗаписи.")
            .map(str::to_string)
    }) {
        return reread_record(ex, o, &data, &register);
    }
    let reference = ex.get_member(&object, "Ссылка").map_err(code)?;
    if matches!(
        ex.call_method(&reference, "Пустая", &mut [], true)
            .map_err(code)?,
        Value::Bool(true)
    ) {
        return Err(unobserved("controller::read of a new object"));
    }
    let read = ex
        .call_method(&reference, "ПолучитьОбъект", &mut [], true)
        .map_err(code)?;
    if matches!(read, Value::Undefined | Value::Null) {
        return Err(unobserved("controller::read of an object not in the base"));
    }
    crate::data::fill_form_as(ex, &read, &data, true).map_err(code)?;
    let registers = crate::open::shown_registers(&o.spec_items, &main);
    crate::open::read_movements(ex, &data, &registers).map_err(code)?;
    o.form.form.main_changed(true);
    if let Some(h) = o.form.present_handler("OnReadAtServer") {
        o.form
            .call(ex, &h, &mut [Arg::Val(read)])
            .map_err(|e| raised(o, &e))?;
    }
    Ok(())
}

fn reread_record_set(
    ex: &mut Execution,
    o: &Opened,
    main: &str,
    data: &Value,
) -> Result<(), QueryError> {
    let applied = crate::data::applied_name(ex, data)
        .ok_or_else(|| unobserved("controller::read: unknown record set type"))?;
    let (kind, reg_name) = if let Some(n) = applied.strip_prefix("РегистрСведенийНаборЗаписей.")
    {
        (appobj::model::ObjKind::InformationRegister, n)
    } else if let Some(n) = applied.strip_prefix("РегистрНакопленияНаборЗаписей.")
    {
        (appobj::model::ObjKind::AccumulationRegister, n)
    } else if let Some(n) = applied.strip_prefix("РегистрБухгалтерииНаборЗаписей.")
    {
        (appobj::model::ObjKind::AccountingRegister, n)
    } else if let Some(n) = applied.strip_prefix("РегистрРасчетаНаборЗаписей.")
    {
        (appobj::model::ObjKind::CalculationRegister, n)
    } else {
        return Err(unobserved(format!(
            "controller::read of record set type {applied}"
        )));
    };
    if let Ok(md_val) = ex.call_method(data, "Метаданные", &mut [], true)
        && !matches!(
            ex.call_global(
                "ПравоДоступа",
                &mut [Arg::Val(Value::from("Просмотр")), Arg::Val(md_val)],
            ),
            Ok(Value::Bool(true))
        )
    {
        return Err(QueryError::Raised(log_form_exception_xml(
            "-25",
            "Недостаточно прав для просмотра",
        )));
    }
    let flt_struct = ex.construct_by_name("Структура", &mut []).map_err(code)?;
    let filter_path = format!("root.{main}.Filter");
    if let Some(fst) = o.descr.structure(&filter_path)
        && let Ok(rs_filter) = ex.get_member(data, "Отбор")
    {
        for f in &fst.fields {
            let Some(fname) = f.name_ru.as_deref().or(f.name.as_deref()) else {
                continue;
            };
            let Ok(fi) = ex.get_member(&rs_filter, fname) else {
                continue;
            };
            let used = matches!(ex.get_member(&fi, "Использование"), Ok(Value::Bool(true)));
            if !used {
                continue;
            }
            let cmp = ex
                .get_member(&fi, "ВидСравнения")
                .ok()
                .and_then(|v| value_text(ex, &v).ok().flatten())
                .unwrap_or_else(|| "Equal".to_string());
            if cmp != "Equal" && cmp != "Равно" {
                continue;
            }
            if let Ok(val) = ex.get_member(&fi, "Значение") {
                ex.call_method(
                    &flt_struct,
                    "Вставить",
                    &mut [Arg::Val(Value::from(fname)), Arg::Val(val)],
                    false,
                )
                .map_err(code)?;
            }
        }
    }
    let coll = ex
        .global_property(kind.collection(Lang::Ru))
        .map_err(code)?;
    let mgr = ex.get_member(&coll, reg_name).map_err(code)?;
    let fresh = ex
        .call_method(&mgr, "СоздатьНаборЗаписей", &mut [], true)
        .map_err(code)?;
    crate::open::apply_record_set_filter(ex, &fresh, kind, reg_name, &flt_struct).map_err(|e| {
        if is_wrong_select_condition(&e) {
            QueryError::Raised(log_form_exception_xml("-34", "Неправильное условие отбора"))
        } else {
            code(e)
        }
    })?;
    ex.call_method(&fresh, "Прочитать", &mut [], false)
        .map_err(code)?;
    o.form.form.set_attribute(main, fresh.clone());
    o.form.form.main_changed(true);
    if let Some(h) = o.form.present_handler("OnReadAtServer") {
        o.form
            .call(ex, &h, &mut [Arg::Val(fresh)])
            .map_err(|e| raised(o, &e))?;
    }
    Ok(())
}

fn is_wrong_select_condition(e: &bsl_vm::Exception) -> bool {
    let text = innermost_error_text(e).unwrap_or_else(|| super::exc_text(e));
    text == "Неправильное условие отбора" || text == "Wrong select condition"
}

fn is_object_not_found(e: &bsl_vm::Exception) -> bool {
    let bsl_vm::Exception::Catchable(i) = e else {
        return false;
    };
    if !i.module_name.is_empty() {
        return false;
    }
    let text = innermost_error_text(e).unwrap_or_else(|| super::exc_text(e));
    text == "Объект не найден" || text == "Object not found"
}

fn access_refused_xml(refused: &crate::interactive_rights::Refused) -> String {
    const PLAIN: &str = "00000000000000000000000000</category>";
    log_form_exception_xml(refused.reason, refused.text).replacen(
        PLAIN,
        &format!(
            "{RIGHTS_CATEGORY}</category><uiHelperUUID xmlns=\"http://v8.1c.ru/8.1/data/core\">{LOG_FORM_HELPER}</uiHelperUUID>"
        ),
        1,
    )
}

const RIGHTS_CATEGORY: &str = "00000000000000000000000001";
const LOG_FORM_HELPER: &str = "f0a73adb-f073-43ba-9bc9-b00ecc8938bd";

fn log_form_exception_xml(reason: &str, descr: &str) -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(&format!(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"lfexc:LogFormException\" clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"{reason}\">\
<descr xmlns=\"http://v8.1c.ru/8.1/data/core\">"
    ));
    escape(descr, &mut out);
    out.push_str(
        "</descr><lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category>\
<creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>",
    );
    out
}

fn record_written_list(
    ex: &mut Execution,
    cfg: &Configuration,
    record: &Value,
    register: &str,
) -> Result<Option<String>, QueryError> {
    let Some(o) = cfg
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::InformationRegister && o.name == register)
    else {
        return Ok(None);
    };
    enum Period {
        Short,
        Full,
        None,
    }
    let period_kind = match o.prop("InformationRegisterPeriodicity") {
        Some(md_model::Value::Text(p)) => match p.as_str() {
            "Year" | "Quarter" | "Month" | "Day" => Period::Short,
            "Second" | "RecorderPosition" => Period::Full,
            "Nonperiodical" => Period::None,
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    let text = |ex: &mut Execution, v: Value| -> Result<String, QueryError> {
        match ex.call_global("Строка", &mut [Arg::Val(v)]).map_err(code)? {
            Value::String(s) => Ok(s.to_string_lossy()),
            _ => Ok(String::new()),
        }
    };
    let mut shown = Vec::new();
    match period_kind {
        Period::Short => {
            let period = ex.get_member(record, "Период").map_err(code)?;
            match ex
                .call_global(
                    "Формат",
                    &mut [Arg::Val(period), Arg::Val(Value::from("ДЛФ=D"))],
                )
                .map_err(code)?
            {
                Value::String(s) => shown.push(s.to_string_lossy()),
                _ => shown.push(String::new()),
            }
        }
        Period::Full => {
            let period = ex.get_member(record, "Период").map_err(code)?;
            shown.push(text(ex, period)?);
        }
        Period::None => {}
    }
    let mut refs: Vec<(String, String, String)> = Vec::new();
    for d in o
        .children
        .iter()
        .filter(|c| c.tag == md_model::ChildTag::Dimension)
    {
        let v = ex.get_member(record, &d.name).map_err(code)?;
        let p = text(ex, v.clone())?;
        let trimmed = p.trim().to_string();
        if appobj::values::refs::as_ref(&v).is_some()
            && let Some(t) = config_xml_type(ex, &v)?
        {
            let id = ex
                .call_global("XMLСтрока", &mut [Arg::Val(v)])
                .map_err(code)?;
            let id = text(ex, id)?;
            refs.push((t, id, p));
        }
        shown.push(trimmed);
    }
    let presentation = if shown.is_empty() {
        super::query::record_presentation_of(o)
    } else {
        format!(
            "{}: {}",
            super::query::record_presentation_of(o),
            shown.join(", ")
        )
    };
    let mut out = String::from("<m:param xsi:type=\"v8:ValueListType\"><v8:valueType/>");
    leaf(
        &mut out,
        "v8:lastId",
        &[("xsi:type", "xs:decimal")],
        &refs.len().to_string(),
    );
    out.push_str("<v8:item><v8:value xsi:nil=\"true\"/>");
    leaf(&mut out, "v8:presentation", &[], &presentation);
    out.push_str("<v8:id xsi:type=\"xs:decimal\">0</v8:id></v8:item>");
    for (k, (t, id, p)) in refs.iter().enumerate() {
        out.push_str("<v8:item>");
        leaf(&mut out, "v8:value", &[("xsi:type", t)], id);
        leaf(&mut out, "v8:presentation", &[], p);
        leaf(
            &mut out,
            "v8:id",
            &[("xsi:type", "xs:decimal")],
            &(k + 1).to_string(),
        );
        out.push_str("</v8:item>");
    }
    out.push_str("</m:param>");
    Ok(Some(out))
}

fn record_unwritten_list(
    ex: &mut Execution,
    cfg: &Configuration,
    data: &Value,
) -> Result<Option<String>, QueryError> {
    let Some(object) = crate::data::from_form(ex, data).map_err(code)? else {
        return Ok(None);
    };
    let Some(register) = crate::data::applied_name(ex, &object).and_then(|n| {
        n.strip_prefix("РегистрСведенийМенеджерЗаписи.")
            .map(str::to_string)
    }) else {
        return Ok(None);
    };
    let Some(o) = cfg
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::InformationRegister && o.name == register)
    else {
        return Ok(None);
    };
    let source = ex.get_member(data, "ИсходныйКлючЗаписи").map_err(code)?;
    let fields = match crate::data::record_key_fields(ex, &source) {
        Some(f) => f.map_err(code)?,
        None => Vec::new(),
    };
    let mut refs: Vec<(String, String)> = Vec::new();
    for d in o
        .children
        .iter()
        .filter(|c| c.tag == md_model::ChildTag::Dimension)
    {
        let ty = match d.type_desc().map(|t| t.types.as_slice()) {
            Some([t]) => t.name.to_string(),
            _ => continue,
        };
        let Some(word) = ty
            .strip_prefix("cfg:")
            .and_then(|n| n.split_once('.'))
            .map(|(k, _)| k)
        else {
            continue;
        };
        if !word.ends_with("Ref") {
            continue;
        }
        let id = match fields.iter().find(|(_, ru, _, _)| *ru == d.name) {
            Some((_, _, v, _)) => {
                match ex
                    .call_global("XMLСтрока", &mut [Arg::Val(v.clone())])
                    .map_err(code)?
                {
                    Value::String(s) => s.to_string_lossy(),
                    _ => continue,
                }
            }
            None => "00000000-0000-0000-0000-000000000000".to_string(),
        };
        refs.push((ty, id));
    }
    let mut out = String::from("<m:param xsi:type=\"v8:ValueListType\"><v8:valueType/>");
    leaf(
        &mut out,
        "v8:lastId",
        &[("xsi:type", "xs:decimal")],
        &refs.len().to_string(),
    );
    out.push_str(
        "<v8:item><v8:value xsi:nil=\"true\"/><v8:id xsi:type=\"xs:decimal\">0</v8:id></v8:item>",
    );
    for (k, (t, id)) in refs.iter().enumerate() {
        out.push_str("<v8:item>");
        leaf(&mut out, "v8:value", &[("xsi:type", t)], id);
        leaf(
            &mut out,
            "v8:id",
            &[("xsi:type", "xs:decimal")],
            &(k + 1).to_string(),
        );
        out.push_str("</v8:item>");
    }
    out.push_str("</m:param>");
    Ok(Some(out))
}

fn reread_record(
    ex: &mut Execution,
    o: &Opened,
    data: &Value,
    register: &str,
) -> Result<(), QueryError> {
    let key = ex.get_member(data, "ИсходныйКлючЗаписи").map_err(code)?;
    let fields = match crate::data::record_key_fields(ex, &key) {
        Some(f) => f.map_err(code)?,
        None => return Err(unobserved("controller::read of a new record of a register")),
    };
    let regs = ex.global_property("РегистрыСведений").map_err(code)?;
    let m = ex.get_member(&regs, register).map_err(code)?;
    let manager = ex
        .call_method(&m, "СоздатьМенеджерЗаписи", &mut [], true)
        .map_err(code)?;
    for (_, ru, value, _) in fields {
        ex.set_member(&manager, &ru, value).map_err(code)?;
    }
    ex.call_method(&manager, "Прочитать", &mut [], false)
        .map_err(code)?;
    if !matches!(
        ex.call_method(&manager, "Выбран", &mut [], true)
            .map_err(code)?,
        Value::Bool(true)
    ) {
        return Err(unobserved(
            "controller::read of a record no longer in the base",
        ));
    }
    crate::data::fill_form(ex, &manager, data).map_err(code)?;
    crate::data::set_source_key(data, key);
    o.form.form.main_changed(true);
    Ok(())
}

fn fo_pairs(vals: &[Value]) -> Result<Vec<(Value, Value)>, QueryError> {
    let count = |v: Option<&Value>| match v {
        Some(Value::Number(n)) => n.to_string().parse::<usize>().ok(),
        _ => None,
    };
    let n =
        count(vals.first()).ok_or_else(|| unobserved("form::setFuncOptionsParams: no count"))?;
    if vals.len() != n * 2 + 2 || count(vals.last()) != Some(0) {
        return Err(unobserved(
            "form::setFuncOptionsParams: the parameters to reset",
        ));
    }
    Ok(vals[1..=n * 2]
        .chunks(2)
        .map(|p| (p[0].clone(), p[1].clone()))
        .collect())
}

fn fo_params_of(ex: &mut Execution, args: &[Arg]) -> Result<Value, QueryError> {
    let vals: Vec<Value> = args
        .iter()
        .map(|a| match a {
            Arg::Val(v) => v.clone(),
            Arg::Place(p) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        })
        .collect();
    let s = ex.construct_by_name("Структура", &mut []).map_err(code)?;
    for (name, value) in fo_pairs(&vals)? {
        ex.call_method(
            &s,
            "Вставить",
            &mut [Arg::Val(name), Arg::Val(value)],
            false,
        )
        .map_err(code)?;
    }
    Ok(s)
}

pub(crate) fn call_without_context(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    body: &[u8],
) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let g = child(doc.root_element(), "generic")
        .ok_or_else(|| QueryError::Request("callWOContext: no generic".into()))?;
    let method = g
        .attribute("name")
        .ok_or_else(|| QueryError::Request("callWOContext: no method name".into()))?
        .to_string();
    if method != FORCE_LOCK && !o.declares(&method, false) {
        return Err(QueryError::Request(format!(
            "callWOContext: {method} is not a server method of the form without its context"
        )));
    }
    let mut args = Vec::new();
    for p in g
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        if p.attribute((NS_XSI, "type"))
            .is_some_and(|t| t.starts_with("cfg:InformationRegisterRecordKey."))
        {
            let v = super::query::record_key_param(ex, &app.model().config, p)?;
            args.push(Arg::Place(Place::temp(v)));
            continue;
        }
        args.push(param_arg(ex, p)?);
    }
    let ret = if method == FORCE_LOCK {
        force_lock_properties(app, ex, &args)?
    } else {
        o.form
            .call(ex, &method, &mut args)
            .map_err(|e| raised(o, &e))?
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"",
    );
    escape(&method, &mut out);
    out.push_str("\">");
    write_ret(&mut out, ex, &app.model().config, &ret, 2)?;
    let by_val = o.form.by_val(&method);
    write_params(
        &mut out,
        ex,
        &app.model().config,
        g,
        &args,
        by_val.as_deref(),
        2,
    )?;
    out.push_str("</response>");
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptMessage {
    pub text: String,
    pub data_path: Option<String>,
    pub form_attribute: Option<String>,
    pub form_id: Option<String>,
    pub reference: Option<(String, String)>,
    pub record_key: Option<(String, String)>,
}

pub fn message_record_key(ex: &mut Execution, v: &Value) -> Option<(String, String, String)> {
    let t = config_xml_type(ex, v).ok()??;
    let register = t
        .strip_prefix("cfg:AccumulationRegisterRecordKey.")?
        .to_string();
    if !matches!(ex.get_member(v, "Регистратор").ok()?, Value::Undefined) {
        return None;
    }
    let line = match ex.get_member(v, "НомерСтроки").ok()? {
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let content =
        format!("<cfg:Recorder xsi:nil=\"true\"/><cfg:LineNumber>{line}</cfg:LineNumber>");
    Some((t, content, register))
}

pub fn message_reference(ex: &mut Execution, v: &Value) -> Option<(String, String)> {
    if let Some(register) = crate::data::applied_name(ex, v).and_then(|n| {
        n.strip_prefix("РегистрСведенийКлючЗаписи.")
            .map(str::to_string)
    }) {
        let mut out = String::new();
        super::query::write_value(&mut out, ex, v).ok()?;
        let inner = out
            .strip_prefix("<uo:v>")?
            .strip_suffix("</uo:v>")?
            .to_string();
        return Some((
            format!("cfg:InformationRegisterRecordKey.{register}"),
            inner,
        ));
    }
    let t = config_xml_type(ex, v).ok()??;
    let text = ex
        .call_global("XMLСтрока", &mut [Arg::Val(v.clone())])
        .ok()?;
    match text {
        Value::String(s) => {
            let mut escaped = String::new();
            super::xml::escape(&s.to_string_lossy(), &mut escaped);
            Some((t, escaped))
        }
        _ => None,
    }
}

pub(crate) fn is_write(method: &str) -> bool {
    method == WRITE
}

pub(crate) fn is_write_call(body: &[u8]) -> bool {
    let Ok(text) = parse(body) else {
        return false;
    };
    let Ok(doc) = xml_tree::parse(&text) else {
        return false;
    };
    child(doc.root_element(), "prm").and_then(|p| p.attribute("name")) == Some(WRITE)
}

pub fn form_messages_body(kept: &[KeptMessage]) -> Option<String> {
    if kept.is_empty() {
        return None;
    }
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for (k, m) in kept.iter().enumerate() {
        let marker = (k + 1).to_string();
        let mut attrs: Vec<(&str, &str)> = vec![("xmlns", "http://v8.1c.ru/8.1/data/enterprise")];
        if let Some(dp) = m.data_path.as_deref() {
            attrs.push(("DataPath", dp));
            if (m.reference.is_some() || m.record_key.is_some())
                && let Some(fa) = m.form_attribute.as_deref()
            {
                attrs.push(("FormAttributePath", fa));
            }
            if let Some(fid) = m.form_id.as_deref() {
                attrs.push(("FormID", fid));
            }
        } else if m.reference.is_none() {
            attrs.push(("MessageMarker", &marker));
        }
        open(&mut out, "message", &attrs, false);
        if m.text.is_empty() {
            out.push_str("<Text/>");
        } else {
            out.push_str("<Text>");
            for c in m.text.chars() {
                match c {
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    '&' => out.push_str("&amp;"),
                    c => out.push(c),
                }
            }
            out.push_str("</Text>");
        }
        match (&m.record_key, &m.reference) {
            (Some((t, content)), _) | (None, Some((t, content))) => {
                open(&mut out, "Ref", &[("xsi:type", t)], false);
                out.push_str(content);
                out.push_str("</Ref>");
            }
            (None, None) => out.push_str("<Ref xsi:nil=\"true\"/>"),
        }
        out.push_str("<pic xsi:nil=\"true\"/></message>");
    }
    out.push_str("</response>");
    Some(out)
}

pub fn is_spreadsheet_doc(v: &Value) -> bool {
    sheet_doc::is_document(v)
}

pub fn spreadsheet_ret_xml(
    ex: &mut Execution,
    v: &Value,
) -> Result<Option<String>, bsl_vm::Exception> {
    sheet_doc::to_call_xml(ex, v)
}

pub fn spreadsheet_param_xml(
    ex: &mut Execution,
    v: &Value,
) -> Result<Option<String>, bsl_vm::Exception> {
    sheet_doc::to_call_param_xml(ex, v)
}

pub fn spreadsheet_of_call_param(uo_v: &str) -> Result<Value, String> {
    sheet_doc::from_form_xml(uo_v).map_err(|e| e.to_string())
}

pub fn composer_of_call_param(ex: &mut Execution, uo_v: &str) -> Result<Value, String> {
    let text = format!("<r xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\">{uo_v}</r>");
    let doc = xml_tree::parse(&text).map_err(|e| e.to_string())?;
    let parts = doc
        .root_element()
        .first_element_child()
        .ok_or_else(|| "a parameter without its element".to_string())?;
    let composer = ex
        .construct_by_name("КомпоновщикНастроекКомпоновкиДанных", &mut [])
        .map_err(|e| super::exc_text(&e))?;
    apply_composer_parts(ex, &composer, parts).map_err(|e| match e {
        QueryError::Request(t)
        | QueryError::Unobserved(t)
        | QueryError::Code(t)
        | QueryError::Rows(t)
        | QueryError::Raised(t) => t,
        QueryError::Cancelled => "Отказ".to_string(),
    })?;
    Ok(composer)
}

pub fn messages_body(kept: &[String]) -> Option<String> {
    let plain: Vec<KeptMessage> = kept
        .iter()
        .map(|text| KeptMessage {
            record_key: None,
            text: text.clone(),
            data_path: None,
            form_attribute: None,
            form_id: None,
            reference: None,
        })
        .collect();
    form_messages_body(&plain)
}

pub(crate) fn close_fids(body: &[u8]) -> Vec<String> {
    let Ok(text) = parse(body) else {
        return Vec::new();
    };
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    doc.root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "id")
        .map(|c| text_of(c).trim().to_lowercase())
        .collect()
}

pub(crate) fn module_call(
    app: &Application,
    ex: &mut Execution,
    id: &str,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let uuid = id
        .strip_prefix("urn:module:md:")
        .and_then(|r| r.split('@').next())
        .ok_or_else(|| QueryError::Request(format!("modules/call: the module id {id}")))?;
    let module = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::CommonModule && o.id.to_string() == uuid)
        .ok_or_else(|| {
            unobserved(format!(
                "modules/call of the module {uuid} (not a common module)"
            ))
        })?;
    let text = parse(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let method = r
        .attribute("name")
        .ok_or_else(|| QueryError::Request("modules/call: no method name".into()))?
        .to_string();
    let mut args = Vec::new();
    for p in r
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        args.push(param_arg(ex, p)?);
    }
    let mref = app
        .modules()
        .module_ref(&format!("ОбщийМодуль.{}.Модуль", module.name))
        .or_else(|| {
            app.modules()
                .module_ref(&format!("ОбщийМодуль.{}", module.name))
        })
        .or_else(|| app.modules().module_ref(&module.name))
        .ok_or_else(|| unobserved(format!("modules/call: no compiled module {}", module.name)))?;
    call_answer(ex, cfg, mref, r, &method, args)
}

pub(crate) fn command_call(
    app: &Application,
    ex: &mut Execution,
    id: &str,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let (module, text) = super::cmi::command_module(cfg, id)
        .ok_or_else(|| QueryError::Request(format!("cmi/command: no command {id}")))?;
    let methods = super::cmi::server_methods(&text).map_err(unobserved)?;
    let xml = parse(body)?;
    let doc = xml_tree::parse(&xml).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let method = r
        .attribute("name")
        .ok_or_else(|| QueryError::Request("cmi/command: no method name".into()))?
        .to_string();
    if !methods
        .iter()
        .any(|m| m.name.to_lowercase() == method.to_lowercase())
    {
        return Err(QueryError::Request(format!(
            "cmi/command: {method} is not a server method of {module}"
        )));
    }
    let mut args = Vec::new();
    for p in r
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        args.push(param_arg(ex, p)?);
    }
    let mref = app
        .modules()
        .module_ref(&module)
        .ok_or_else(|| unobserved(format!("cmi/command: no compiled module {module}")))?;
    let app_rt = ex.runtime().app().clone();
    let inst = app_rt.module(ex, mref).map_err(code)?;
    let ret = ex.call(&inst, &method, &mut args).map_err(code)?;
    answer_of(ex, cfg, r, &method, &args, &ret)
}

fn call_answer(
    ex: &mut Execution,
    cfg: &Configuration,
    mref: bsl_vm::ModuleRef,
    r: Node,
    method: &str,
    mut args: Vec<Arg>,
) -> Result<String, QueryError> {
    let m = ex.module_value(mref).map_err(code)?;
    let ret = ex.call_method(&m, method, &mut args, false).map_err(code)?;
    answer_of(ex, cfg, r, method, &args, &ret)
}

fn answer_of(
    ex: &mut Execution,
    cfg: &Configuration,
    r: Node,
    method: &str,
    args: &[Arg],
    ret: &Value,
) -> Result<String, QueryError> {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"",
    );
    escape(method, &mut out);
    out.push_str("\">");
    write_ret(&mut out, ex, cfg, ret, 2)?;
    write_params(&mut out, ex, cfg, r, args, None, 2)?;
    out.push_str("</response>");
    Ok(out)
}

const NS_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

fn reference_of(ex: &mut Execution, n: Node) -> Result<Value, QueryError> {
    let ty = n
        .attribute((NS_XSI, "type"))
        .ok_or_else(|| QueryError::Request("a reference without xsi:type".into()))?;
    let (prefix, local) = ty.split_once(':').unwrap_or(("", ty));
    let ns = n.lookup_namespace_uri((!prefix.is_empty()).then_some(prefix));
    if ns != Some(NS_CONFIG) {
        return Err(unobserved(format!("a reference of the type {ty}")));
    }
    let t = config_type(ex, &format!("cfg:{local}"))?
        .ok_or_else(|| unobserved(format!("a reference of the type {ty}")))?;
    ex.call_global(
        "XMLЗначение",
        &mut [Arg::Val(t), Arg::Val(Value::from(text_of(n).as_str()))],
    )
    .map_err(code)
}

pub(crate) fn mark_now(ex: &mut Execution, body: &[u8]) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = reference_of(ex, doc.root_element())?;
    let mark = matches!(
        ex.get_member(&r, "ПометкаУдаления").map_err(code)?,
        Value::Bool(true)
    );
    Ok(format!(
        "{}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"xs:boolean\">{mark}</response>",
        super::xml::PROLOG
    ))
}

pub(crate) fn mark(ex: &mut Execution, body: &[u8]) -> Result<String, ListOpFailed> {
    let mut undone = Undone::new(ex);
    let done = mark_rows(ex, body, &mut undone);
    undone.end(done)
}

fn mark_rows(ex: &mut Execution, body: &[u8], undone: &mut Undone) -> Result<String, ListOpFailed> {
    const ZERO_UUID: &str = "00000000-0000-0000-0000-000000000000";
    let text = parse(body).map_err(ListOpFailed::Query)?;
    let doc = xml_tree::parse(&text)
        .map_err(|e| ListOpFailed::Query(QueryError::Request(e.to_string())))?;
    let root = doc.root_element();
    let flag = |name: &str| child(root, name).map(text_of);
    let is_mark = match flag("mark").as_deref() {
        Some("true") => true,
        Some("false") => false,
        other => {
            return Err(ListOpFailed::Query(QueryError::Request(format!(
                "misc?cmd=delete: mark {other:?}"
            ))));
        }
    };
    if !is_mark && flag("table").as_deref() == Some(ZERO_UUID) {
        return Err(ListOpFailed::Query(unobserved(
            "misc?cmd=delete with zero table UUID (HTTP 204)",
        )));
    }
    if !matches!(flag("needBlock").as_deref(), Some("false" | "true")) {
        return Err(ListOpFailed::Query(QueryError::Request(
            "misc?cmd=delete: needBlock is neither true nor false".into(),
        )));
    }
    let new = if is_mark {
        match flag("newMark").as_deref() {
            Some("true") => true,
            Some("false") => false,
            other => {
                return Err(ListOpFailed::Query(QueryError::Request(format!(
                    "misc?cmd=delete: newMark {other:?}"
                ))));
            }
        }
    } else {
        false
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    let mut any = false;
    undone.asked = root
        .children()
        .filter(|c| c.tag_name().name() == "current")
        .count();
    for current in root.children().filter(|c| c.tag_name().name() == "current") {
        any = true;
        if !is_mark {
            let xsi = current
                .attribute((NS_XSI, "type"))
                .unwrap_or_default()
                .rsplit(':')
                .next()
                .unwrap_or_default();
            if xsi.contains("RecordKey.") {
                return Err(ListOpFailed::Query(unobserved(
                    "misc?cmd=delete of a register record key",
                )));
            }
            if !is_config_ref(current) {
                leaf(&mut out, "item", &[], "");
                continue;
            }
            let r = reference_of(ex, current).map_err(ListOpFailed::Query)?;
            let link = ex
                .call_global("ПолучитьНавигационнуюСсылку", &mut [Arg::Val(r.clone())])
                .map_err(|e| ListOpFailed::Query(code(e)))?;
            let link = value_text(ex, &link)
                .map_err(ListOpFailed::Query)?
                .unwrap_or_default();
            let inner = if is_document_ref(current) {
                INNER_DOCUMENT
            } else {
                INNER_CATALOG
            };
            let md = ex.call_method(&r, "Метаданные", &mut [], true).ok();
            if let Some(md_val) = &md
                && !matches!(
                    ex.call_global(
                        "ПравоДоступа",
                        &mut [
                            Arg::Val(Value::from("ИнтерактивноеУдаление")),
                            Arg::Val(md_val.clone()),
                        ],
                    ),
                    Ok(Value::Bool(true))
                )
            {
                let text = appobj::errors::render(appobj::errors::keys::DB_ACCESS, &[], ex.lang());
                return Err(ListOpFailed::Write {
                    inner: INNER_DB_DATA,
                    text,
                    object: String::new(),
                });
            }
            let object = match ex.call_method(&r, "ПолучитьОбъект", &mut [], true) {
                Ok(v) => v,
                Err(e) => return Err(list_write_failed(ex, &r, &e, inner)),
            };
            if matches!(object, Value::Undefined | Value::Null) {
                continue;
            }
            if matches!(
                ex.get_member(&object, "Предопределенный"),
                Ok(Value::Bool(true))
            ) && let Some(md_val) = &md
                && !matches!(
                    ex.call_global(
                        "ПравоДоступа",
                        &mut [
                            Arg::Val(Value::from("ИнтерактивноеУдалениеПредопределенныхДанных")),
                            Arg::Val(md_val.clone()),
                        ],
                    ),
                    Ok(Value::Bool(true))
                )
            {
                let text = predefined_delete_forbidden_text(xsi);
                return Err(ListOpFailed::Write {
                    inner: INNER_UL_REASON_9,
                    text,
                    object: String::new(),
                });
            }
            match kept(ex, undone.depth, &object, "Удалить", &mut []) {
                Ok(None) => {}
                Ok(Some(why)) => {
                    undone.add(ex, &r, &why, "Удалить", inner);
                    return Err(undone.stopped());
                }
                Err(e) => return Err(list_write_failed(ex, &r, &e, inner)),
            }
            leaf(&mut out, "item", &[], &link);
            continue;
        }
        let r = reference_of(ex, current).map_err(ListOpFailed::Query)?;
        let right = if new {
            "ИнтерактивнаяПометкаУдаления"
        } else {
            "ИнтерактивноеСнятиеПометкиУдаления"
        };
        let md = ex
            .call_method(&r, "Метаданные", &mut [], true)
            .map_err(|e| ListOpFailed::Query(code(e)))?;
        let object = ex
            .call_method(&r, "ПолучитьОбъект", &mut [], true)
            .map_err(|e| ListOpFailed::Query(code(e)))?;
        if matches!(object, Value::Undefined | Value::Null) {
            return Err(ListOpFailed::Query(unobserved(
                "misc?cmd=delete of an object not in the base",
            )));
        }
        let predefined = matches!(
            ex.get_member(&object, "Предопределенный"),
            Ok(Value::Bool(true))
        );
        if predefined
            && !crate::interactive_rights::given(ex, &md, &format!("{right}ПредопределенныхДанных"))
                .map_err(|e| ListOpFailed::Query(code(e)))?
        {
            let kind = current
                .attribute((NS_XSI, "type"))
                .and_then(|ty| ty.rsplit(':').next())
                .and_then(predefined_kind)
                .unwrap_or("элемента");
            return Err(ListOpFailed::Write {
                inner: INNER_UL_REASON_10,
                text: format!("Пометка на удаление предопределенного {kind} запрещена"),
                object: String::new(),
            });
        }
        if !crate::interactive_rights::given(ex, &md, right)
            .map_err(|e| ListOpFailed::Query(code(e)))?
        {
            return Err(ListOpFailed::Write {
                inner: INNER_DB_DATA,
                text: appobj::errors::render(appobj::errors::keys::DB_ACCESS, &[], ex.lang()),
                object: String::new(),
            });
        }
        if matches!(ex.get_member(&object, "ПометкаУдаления"), Ok(Value::Bool(b)) if b == new)
        {
            leaf(&mut out, "item", &[], "");
            continue;
        }
        let inner = if is_document_ref(current) {
            INNER_DOCUMENT
        } else {
            INNER_CATALOG
        };
        match kept(
            ex,
            undone.depth,
            &object,
            "УстановитьПометкуУдаления",
            &mut [Arg::Val(Value::Bool(new))],
        ) {
            Ok(None) => {}
            Ok(Some(why)) => {
                undone.add(ex, &r, &why, "УстановитьПометкуУдаления", inner);
                continue;
            }
            Err(e) => return Err(list_write_failed(ex, &r, &e, inner)),
        }
        let link = ex
            .call_global("ПолучитьНавигационнуюСсылку", &mut [Arg::Val(r)])
            .map_err(|e| ListOpFailed::Query(code(e)))?;
        let link = value_text(ex, &link)
            .map_err(ListOpFailed::Query)?
            .unwrap_or_default();
        leaf(&mut out, "item", &[], &link);
        appobj::note_work_history(ex, link);
    }
    if !any {
        return Err(ListOpFailed::Query(QueryError::Request(
            "misc?cmd=delete: no current".into(),
        )));
    }
    out.push_str("</request>");
    Ok(out)
}

fn predefined_delete_forbidden_text(xsi_local: &str) -> String {
    predefined_kind(xsi_local).map_or(String::new(), |what| {
        format!("Удаление предопределенного {what} запрещено")
    })
}

fn predefined_kind(xsi_local: &str) -> Option<&'static str> {
    [
        ("CatalogRef.", "элемента справочника"),
        ("ChartOfCharacteristicTypesRef.", "вида характеристики"),
        ("ChartOfAccountsRef.", "счета"),
        ("ChartOfCalculationTypesRef.", "вида расчета"),
    ]
    .into_iter()
    .find_map(|(prefix, what)| xsi_local.starts_with(prefix).then_some(what))
}

pub(crate) fn post_doc(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<String, ListOpFailed> {
    let mut undone = Undone::new(ex);
    let done = post_rows(app, ex, body, &mut undone);
    undone.end(done)
}

fn post_rows(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    undone: &mut Undone,
) -> Result<String, ListOpFailed> {
    let text = parse(body).map_err(ListOpFailed::Query)?;
    let doc = xml_tree::parse(&text)
        .map_err(|e| ListOpFailed::Query(QueryError::Request(e.to_string())))?;
    let root = doc.root_element();
    let flag = |name: &str| child(root, name).map(text_of);
    let post = match flag("post").as_deref() {
        Some("true") => true,
        Some("false") => false,
        other => {
            return Err(ListOpFailed::Query(QueryError::Request(format!(
                "misc?cmd=post: post {other:?}"
            ))));
        }
    };
    let mode_name = if post {
        "Проведение"
    } else {
        "ОтменаПроведения"
    };
    let write_mode = bsl_stdlib::api::system_enum_value("РежимЗаписиДокумента", mode_name)
        .ok_or_else(|| {
            ListOpFailed::Query(unobserved(format!("РежимЗаписиДокумента.{mode_name}")))
        })?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    let mut any = false;
    undone.asked = root
        .children()
        .filter(|c| c.tag_name().name() == "current")
        .count();
    for current in root.children().filter(|c| c.tag_name().name() == "current") {
        any = true;
        if !is_config_ref(current) {
            leaf(&mut out, "item", &[], "");
            continue;
        }
        if !is_document_ref(current) {
            continue;
        }
        let r = reference_of(ex, current).map_err(ListOpFailed::Query)?;
        if let Some(refused) = crate::interactive_rights::of_list_posting(ex, &r, post)
            .map_err(|e| ListOpFailed::Query(code(e)))?
        {
            return Err(ListOpFailed::Refused(refused));
        }
        let object = ex
            .call_method(&r, "ПолучитьОбъект", &mut [], true)
            .map_err(|e| ListOpFailed::Query(code(e)))?;
        if matches!(object, Value::Undefined | Value::Null) {
            return Err(ListOpFailed::Query(unobserved(
                "misc?cmd=post of a document not in the base",
            )));
        }
        let mut args = vec![Arg::Val(write_mode.clone())];
        if post {
            let realtime_allowed = doc_realtime_posting_allowed(&app.model().config, current);
            let posting_mode_name = match post_operational_mode(ex, &object, realtime_allowed) {
                Ok(m) => m,
                Err(PostDateError::FutureDate) => {
                    return Err(ListOpFailed::Write {
                        inner: INNER_LOGFORM,
                        text: "Дата оперативно проводимого документа больше текущей.\n\
                               Документ не может быть проведен оперативно!"
                            .to_string(),
                        object: internal_ref(ex, &r),
                    });
                }
                Err(PostDateError::Exc(e)) => {
                    return Err(list_write_failed(ex, &r, &e, INNER_DOCUMENT));
                }
            };
            if posting_mode_name == "Неоперативный"
                && let Some(refused) = crate::interactive_rights::of_list_regular(ex, &r)
                    .map_err(|e| ListOpFailed::Query(code(e)))?
            {
                return Err(ListOpFailed::Refused(refused));
            }
            let filled = ex.call_method(&object, "ПроверитьЗаполнение", &mut [], true);
            match filled {
                Ok(Value::Bool(false)) => {
                    let shown = ex
                        .present(&r)
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    let text = format!(
                        "{} - '{shown}'",
                        appobj::errors::render(
                            appobj::errors::keys::DATA_FILL_ERROR,
                            &[],
                            ex.lang()
                        )
                    );
                    return Err(ListOpFailed::Write {
                        inner: INNER_DB_DATA,
                        text,
                        object: internal_ref(ex, &r),
                    });
                }
                Ok(_) => {}
                Err(e) => return Err(list_write_failed(ex, &r, &e, INNER_DB_DATA)),
            }
            let posting_mode =
                bsl_stdlib::api::system_enum_value("РежимПроведенияДокумента", posting_mode_name)
                    .ok_or_else(|| {
                    ListOpFailed::Query(unobserved(format!(
                        "РежимПроведенияДокумента.{posting_mode_name}"
                    )))
                })?;
            args.push(Arg::Val(posting_mode));
        }
        match kept(ex, undone.depth, &object, "Записать", &mut args) {
            Ok(None) => {}
            Ok(Some(why)) => {
                undone.add(ex, &r, &why, "Записать", INNER_DOCUMENT);
                continue;
            }
            Err(e) => return Err(list_write_failed(ex, &r, &e, INNER_DOCUMENT)),
        }
        let link = ex
            .call_global("ПолучитьНавигационнуюСсылку", &mut [Arg::Val(r)])
            .map_err(|e| ListOpFailed::Query(code(e)))?;
        let link = value_text(ex, &link)
            .map_err(ListOpFailed::Query)?
            .unwrap_or_default();
        leaf(&mut out, "item", &[], &link);
        appobj::note_work_history(ex, link);
    }
    if !any {
        return Err(ListOpFailed::Query(QueryError::Request(
            "misc?cmd=post: no current".into(),
        )));
    }
    out.push_str("</request>");
    Ok(out)
}

enum PostDateError {
    FutureDate,
    Exc(bsl_vm::Exception),
}

fn doc_realtime_posting_allowed(cfg: &Configuration, n: Node) -> bool {
    let ty = n.attribute((NS_XSI, "type")).unwrap_or_default();
    let Some(name) = ty
        .rsplit(':')
        .next()
        .and_then(|s| s.strip_prefix("DocumentRef."))
    else {
        return false;
    };
    let lower = name.to_lowercase();
    cfg.objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::Document && o.name.to_lowercase() == lower)
        .is_some_and(|o| {
            matches!(
                o.prop("RealTimePosting"),
                Some(md_model::Value::Text(s)) if s == "Allow"
            )
        })
}

fn post_operational_mode(
    ex: &mut Execution,
    object: &Value,
    realtime_allowed: bool,
) -> Result<&'static str, PostDateError> {
    if !realtime_allowed {
        return Ok("Неоперативный");
    }
    let date = ex.get_member(object, "Дата").map_err(PostDateError::Exc)?;
    if !matches!(&date, Value::Date(d) if *d != bsl_prim::BslDate::EMPTY) {
        return Ok("Неоперативный");
    }
    let now = ex
        .call_global("ТекущаяДатаСеанса", &mut [])
        .map_err(PostDateError::Exc)?;
    let day = ex
        .call_global("НачалоДня", &mut [Arg::Val(date)])
        .map_err(PostDateError::Exc)?;
    let today = ex
        .call_global("НачалоДня", &mut [Arg::Val(now)])
        .map_err(PostDateError::Exc)?;
    match (&day, &today) {
        (Value::Date(a), Value::Date(b)) if a > b => Err(PostDateError::FutureDate),
        (Value::Date(a), Value::Date(b)) if a == b => Ok("Оперативный"),
        _ => Ok("Неоперативный"),
    }
}

fn is_config_ref(n: Node) -> bool {
    let Some(ty) = n.attribute((NS_XSI, "type")) else {
        return false;
    };
    let (prefix, _) = ty.split_once(':').unwrap_or(("", ty));
    n.lookup_namespace_uri((!prefix.is_empty()).then_some(prefix)) == Some(NS_CONFIG)
}

fn is_document_ref(n: Node) -> bool {
    if !is_config_ref(n) {
        return false;
    }
    let ty = n.attribute((NS_XSI, "type")).unwrap_or_default();
    ty.rsplit(':')
        .next()
        .unwrap_or_default()
        .starts_with("DocumentRef.")
}

pub(crate) fn move_to_folder(
    ex: &mut Execution,
    body: &[u8],
) -> Result<Option<String>, ListOpFailed> {
    let mut undone = Undone::new(ex);
    let done = move_rows(ex, body, &mut undone);
    undone.end(done)
}

fn move_rows(
    ex: &mut Execution,
    body: &[u8],
    undone: &mut Undone,
) -> Result<Option<String>, ListOpFailed> {
    let text = parse(body).map_err(ListOpFailed::Query)?;
    let doc = xml_tree::parse(&text)
        .map_err(|e| ListOpFailed::Query(QueryError::Request(e.to_string())))?;
    let root = doc.root_element();
    let table = child(root, "table").map(text_of).unwrap_or_default();
    if table.is_empty() || table == "00000000-0000-0000-0000-000000000000" {
        return Ok(None);
    }
    let parent_node = child(root, "parent").ok_or_else(|| {
        ListOpFailed::Query(QueryError::Request("misc?cmd=move: no parent".into()))
    })?;
    let parent = reference_of(ex, parent_node).map_err(ListOpFailed::Query)?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    undone.asked = root
        .children()
        .filter(|c| c.tag_name().name() == "current")
        .count();
    for current in root.children().filter(|c| c.tag_name().name() == "current") {
        let r = reference_of(ex, current).map_err(ListOpFailed::Query)?;
        if !hierarchy_kind_of(current) {
            continue;
        }
        let object = ex
            .call_method(&r, "ПолучитьОбъект", &mut [], true)
            .map_err(|e| ListOpFailed::Query(code(e)))?;
        if matches!(object, Value::Undefined | Value::Null) {
            return Err(ListOpFailed::Query(unobserved(
                "misc?cmd=move of an object not in the base",
            )));
        }
        if let Err(e) = ex.set_member(&object, "Родитель", parent.clone()) {
            return Err(list_write_failed(ex, &r, &e, INNER_CATALOG));
        }
        match kept(ex, undone.depth, &object, "Записать", &mut []) {
            Ok(None) => {}
            Ok(Some(why)) => {
                undone.add(ex, &r, &why, "Записать", INNER_CATALOG);
                continue;
            }
            Err(e) => return Err(list_write_failed(ex, &r, &e, INNER_CATALOG)),
        }
        let link = ex
            .call_global("ПолучитьНавигационнуюСсылку", &mut [Arg::Val(r)])
            .map_err(|e| ListOpFailed::Query(code(e)))?;
        let link = value_text(ex, &link)
            .map_err(ListOpFailed::Query)?
            .unwrap_or_default();
        leaf(&mut out, "item", &[], &link);
        appobj::note_work_history(ex, link);
    }
    out.push_str("</request>");
    Ok(Some(out))
}

const INNER_CATALOG: &str = "09c253d7-5070-4210-aea2-8d78feac0d69";
const INNER_DOCUMENT: &str = "cd6fc0d0-1b99-11d6-b9bd-0050bae0a95d";
const INNER_DB_DATA: &str = "0d2200af-1696-4395-91e5-2872675e6d3d";
const INNER_LOGFORM: &str = "afd2b550-0d52-4e03-b448-15ed68d87ac5";
const INNER_UL_REASON_9: &str = "ul:9";
const INNER_UL_REASON_10: &str = "ul:10";

struct Undone {
    depth: u32,
    asked: usize,
    rows: Vec<String>,
    first: Option<(String, &'static str, String)>,
}

impl Undone {
    fn new(ex: &mut Execution) -> Undone {
        Undone {
            depth: appobj::transaction_depth(ex),
            asked: 0,
            rows: Vec::new(),
            first: None,
        }
    }

    fn add(&mut self, ex: &mut Execution, r: &Value, why: &str, method: &str, inner: &'static str) {
        let shown = ex
            .present(r)
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let object = internal_ref(ex, r);
        eprintln!("yellowcode: a row of a list is not written, {method}, {object}: {why}");
        self.rows.push(shown);
        if self.first.is_none() {
            let e = ex.error(crate::open::undone(
                "ДинамическийСписок",
                method,
                why,
                false,
            ));
            let text = deepest_cause(&e).unwrap_or_else(|| super::exc_text(&e));
            self.first = Some((text, inner, object));
        }
    }

    fn named(&self, what: &str) -> String {
        const SHOWN: usize = 20;
        let mut names = self.rows[..self.rows.len().min(SHOWN)].join("; ");
        if self.rows.len() > SHOWN {
            names.push_str(&format!("; и ещё {}", self.rows.len() - SHOWN));
        }
        format!("{what} ({}): {names}", self.rows.len())
    }

    fn end<T>(self, done: Result<T, ListOpFailed>) -> Result<T, ListOpFailed> {
        let named = self.named("Не записаны");
        let Some((undone, inner, object)) = self.first else {
            return done;
        };
        Err(match done {
            Ok(_) => ListOpFailed::Write {
                inner,
                text: if self.asked > 1 {
                    format!("{named}. Остальные выбранные строки обработаны.\n{undone}")
                } else {
                    format!("{named}.\n{undone}")
                },
                object,
            },
            Err(ListOpFailed::Write {
                inner,
                text,
                object,
            }) => ListOpFailed::Write {
                inner,
                text: format!("{text}\n{named}"),
                object,
            },
            Err(other) => other,
        })
    }

    fn stopped(&mut self) -> ListOpFailed {
        let named = self.named("Не удалены");
        let (text, inner, object) = self.first.take().unwrap_or_default();
        ListOpFailed::Write {
            inner,
            text: if self.asked > 1 {
                format!("{named}. Следующие выбранные строки не обработаны.\n{text}")
            } else {
                format!("{named}.\n{text}")
            },
            object,
        }
    }
}

fn kept(
    ex: &mut Execution,
    depth: u32,
    object: &Value,
    method: &str,
    args: &mut [Arg],
) -> Result<Option<String>, bsl_vm::Exception> {
    match appobj::end_left_open(ex, depth) {
        appobj::LeftOpen::Nothing => {}
        appobj::LeftOpen::Empty => eprintln!(
            "yellowcode: the fill check of a row of a list left a transaction open, it is rolled back"
        ),
        appobj::LeftOpen::Data => return Ok(Some(crate::open::LEFT_DATA.to_string())),
    }
    appobj::take_undone(ex);
    let before = appobj::written_by_platform(ex, true);
    let done = ex.call_method(object, method, args, false);
    appobj::written_by_platform(ex, before);
    done?;
    let undone = appobj::take_undone(ex);
    if appobj::end_left_open(ex, depth) != appobj::LeftOpen::Nothing {
        return Ok(Some(crate::open::LEFT_OPEN.to_string()));
    }
    Ok(undone)
}

fn list_write_failed(
    ex: &mut Execution,
    r: &Value,
    e: &bsl_vm::Exception,
    default_inner: &'static str,
) -> ListOpFailed {
    let text = deepest_cause(e).unwrap_or_else(|| super::exc_text(e));
    let access = [Lang::Ru, Lang::En]
        .into_iter()
        .any(|l| text == appobj::errors::render(appobj::errors::keys::DB_ACCESS, &[], l));
    let inner =
        if text.starts_with("Не удалось провести") || text == "Операция не выполнена!" || access
        {
            INNER_DB_DATA
        } else {
            default_inner
        };
    ListOpFailed::Write {
        inner,
        text,
        object: internal_ref(ex, r),
    }
}

fn hierarchy_kind_of(n: Node) -> bool {
    let ty = n
        .attribute((NS_XSI, "type"))
        .unwrap_or_default()
        .rsplit(':')
        .next()
        .unwrap_or_default();
    ty.starts_with("CatalogRef.")
        || ty.starts_with("ChartOfCharacteristicTypesRef.")
        || ty.starts_with("ChartOfAccountsRef.")
}

fn deepest_cause(e: &bsl_vm::Exception) -> Option<String> {
    let bsl_vm::Exception::Catchable(info) = e else {
        return None;
    };
    let mut cur = info.as_ref();
    while let Some(next) = cur.cause.as_deref() {
        cur = next;
    }
    Some(cur.description.to_string_lossy())
}

pub(crate) enum ListOpFailed {
    Query(QueryError),
    Refused(&'static crate::interactive_rights::Refused),
    Write {
        inner: &'static str,
        text: String,
        object: String,
    },
}

fn internal_ref(ex: &mut Execution, r: &Value) -> String {
    let Ok(Value::String(s)) = ex.call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(r.clone())])
    else {
        return String::new();
    };
    let s = s.to_string_lossy();
    s.trim_end_matches('}')
        .rsplit(',')
        .next()
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

const ALSO: &str = "\nНе записаны (";

fn own_text(text: &str) -> &str {
    text.split_once(ALSO).map_or(text, |(own, _)| own)
}

fn failure_data(inner: &str, text: &str, object: &str) -> String {
    const CATEGORY: &str = "00000000000000100000000000";
    const HELPER: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";
    let quoted = text.replace('"', "\"\"");
    let text = own_text(text);
    if inner == INNER_DB_DATA {
        let fill = |l| appobj::errors::render(appobj::errors::keys::DATA_FILL_ERROR, &[], l);
        let access = |l| appobj::errors::render(appobj::errors::keys::DB_ACCESS, &[], l);
        let kind = if [Lang::Ru, Lang::En]
            .into_iter()
            .any(|l| text.starts_with(&fill(l)))
        {
            6
        } else if [Lang::Ru, Lang::En].into_iter().any(|l| text == access(l)) {
            1
        } else {
            3
        };
        let category = if kind == 1 { RIGHTS_CATEGORY } else { CATEGORY };
        format!(
            "\u{feff}{{\r\n{{{inner},\"{quoted}\",\r\n{{00000000-0000-0000-0000-000000000000}},\"\",\"{category}\",{HELPER}}},{kind}}}"
        )
    } else {
        let marked = |l| appobj::errors::render(appobj::errors::keys::DOC_POST_MARKED, &[], l);
        let code = if inner == INNER_DOCUMENT
            && [Lang::Ru, Lang::En].into_iter().any(|l| text == marked(l))
        {
            0x11
        } else {
            0x13
        };
        format!(
            "\u{feff}{{\r\n{{\r\n{{\r\n{{{inner},\"{quoted}\",\r\n{{00000000-0000-0000-0000-000000000000}},\"\",\"{CATEGORY}\",{HELPER}}},10}},13,{object}}},{code},\"\"}}"
        )
    }
}

pub(crate) fn list_operation_failed_with(inner: &str, text: &str, object: &str) -> String {
    let access = |l| appobj::errors::render(appobj::errors::keys::DB_ACCESS, &[], l);
    let rights = [Lang::Ru, Lang::En]
        .into_iter()
        .any(|l| own_text(text) == access(l));
    if let Some(reason) = inner.strip_prefix("ul:") {
        let mut out = String::from(super::xml::PROLOG);
        out.push_str(
            "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:UniversalListException\" \
clsid=\"eece8795-ccc9-4865-8779-0482cfe4a31e\" ",
        );
        out.push_str(&format!(
            "reason=\"{reason}\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">"
        ));
        escape(text, &mut out);
        out.push_str(
            "</descr><category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category>\
<creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>",
        );
        return out;
    }
    let category = if rights {
        RIGHTS_CATEGORY
    } else {
        "00000000000000100000000000"
    };
    const HELPER: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";
    let data = failure_data(inner, text, object);
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:UniversalListException\" \
clsid=\"eece8795-ccc9-4865-8779-0482cfe4a31e\" reason=\"1\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">",
    );
    escape(&format!("Ошибка при выполнении запроса. {text}"), &mut out);
    out.push_str(&format!(
        "</descr><inner xmlns=\"http://v8.1c.ru/8.1/data/core\" xsi:type=\"Exception\" clsid=\"{inner}\"><descr>"
    ));
    escape(text, &mut out);
    out.push_str("</descr><data>");
    out.push_str(&super::dlist::base64_lines(data.as_bytes()));
    out.push_str(&format!(
        "</data><category>{category}</category><uiHelperUUID>{HELPER}</uiHelperUUID><creationStack/></inner>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category>\
<creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>"
    ));
    out
}

pub(crate) fn list_refused(refused: &crate::interactive_rights::Refused) -> String {
    let (reason, text) = (refused.reason, refused.text);
    format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:UniversalListException\" \
clsid=\"eece8795-ccc9-4865-8779-0482cfe4a31e\" reason=\"1\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">\
Ошибка при выполнении запроса. {text}</descr><inner xmlns=\"http://v8.1c.ru/8.1/data/core\" \
xsi:type=\"lfexc:LogFormException\" clsid=\"{INNER_LOGFORM}\" reason=\"{reason}\"><descr>{text}</descr><lfexc:string0/>\
<lfexc:string1/><lfexc:string2/><lfexc:string3/><category>{RIGHTS_CATEGORY}</category>\
<uiHelperUUID>{LOG_FORM_HELPER}</uiHelperUUID><creationStack/></inner>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category>\
<creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>",
        super::xml::PROLOG
    )
}

pub(crate) fn refs(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let text = parse(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><refs>",
    );
    use appobj::present::ForClient;
    use std::collections::{BTreeMap, BTreeSet};
    let mut asked: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for item in doc.descendants().filter(|n| n.tag_name().name() == "item") {
        let refs = item.children().filter(|c| c.tag_name().name() == "ref");
        (asked
            .entry(item.attribute("typeId").unwrap_or(""))
            .or_default())
        .extend(refs.map(|r| r.attribute("id").unwrap_or("")));
    }
    for (ty, ids) in asked {
        let name = ref_type_name(cfg, ty)
            .ok_or_else(|| unobserved(format!("misc?cmd=refs of the type {ty}")))?;
        open(&mut out, "item", &[("typeId", ty)], false);
        for id in ids {
            if name.starts_with("ПеречислениеСсылка.") {
                open(&mut out, "ref", &[("id", id)], true);
                continue;
            }
            let v = xml_value(ex, &name, id)?;
            let mut attributes = vec![("id", id)];
            let shown = match appobj::present::for_client(ex, &v).map_err(code)? {
                ForClient::Missing(text) => text,
                ForClient::Object(text) => {
                    attributes.push(("valid", "true"));
                    text
                }
            }
            .to_string_lossy();
            open(&mut out, "ref", &attributes, false);
            escape(&shown, &mut out);
            out.push_str("</ref>");
        }
        out.push_str("</item>");
    }
    out.push_str("</refs></response>");
    Ok(out)
}

pub(crate) fn enum_values(cfg: &Configuration, clsid: &str) -> Option<String> {
    let o = cfg.objects.iter().find(|o| {
        o.kind == MdKind::Enum
            && o.generated_types
                .iter()
                .any(|g| g.type_id.to_string() == clsid)
    })?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for v in o
        .children
        .iter()
        .filter(|c| c.tag == md_model::ChildTag::EnumValue)
    {
        let text = v
            .synonym
            .0
            .iter()
            .find(|(l, _)| l == "ru")
            .or_else(|| v.synonym.0.first())
            .map(|(_, t)| t.as_str())
            .unwrap_or(&v.name);
        leaf(&mut out, "app:val", &[], text);
    }
    out.push_str("</response>");
    Some(out)
}

pub(crate) fn request_fop(body: &[u8]) -> Vec<(String, String)> {
    let Ok(text) = parse(body) else {
        return Vec::new();
    };
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    doc.root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "fop")
        .filter_map(|f| {
            let name = child(f, "name").map(text_of)?;
            let value = child(f, "value").map(text_of)?;
            if name.is_empty() || value.is_empty() {
                None
            } else {
                Some((name, value))
            }
        })
        .collect()
}

pub(crate) fn apply_live_item_props(elements: &str, o: &Opened) -> String {
    let Some(all) = items_of(o) else {
        return elements.to_string();
    };
    fn collect_spec<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for i in items {
            if i.id > 0 {
                out.push(i);
            }
            collect_spec(&i.children, out);
            collect_spec(&i.parts, out);
        }
    }
    let mut desc = Vec::new();
    collect_spec(&o.spec_items, &mut desc);
    let mut edits: Vec<(i32, String, &'static str, bool)> = Vec::new();
    for d in &desc {
        let Some(it) = all.by_name(&d.name) else {
            continue;
        };
        let supports_read_only = !matches!(
            d.kind,
            ItemKind::Button
                | ItemKind::LabelDecoration
                | ItemKind::PictureDecoration
                | ItemKind::SearchStringAddition
                | ItemKind::SearchControlAddition
                | ItemKind::ViewStatusAddition
                | ItemKind::ContextMenu
                | ItemKind::ExtendedTooltip
                | ItemKind::AutoCommandBar
        );
        for (prop, attr, default_val, omit_when) in [
            (
                "Видимость",
                "visible",
                d.props.visible.unwrap_or(true),
                true,
            ),
            (
                "Доступность",
                "enabled",
                d.props.enabled.unwrap_or(true),
                true,
            ),
            (
                "ТолькоПросмотр",
                "readOnly",
                d.props.read_only.unwrap_or(false),
                false,
            ),
        ] {
            if attr == "readOnly" && !supports_read_only {
                continue;
            }
            if let Some(Value::Bool(now)) = it.property(prop)
                && now != default_val
            {
                edits.push((d.id, d.name.clone(), attr, now == omit_when));
            }
        }
    }
    let mut out = with_read_only(elements, o.form.form.read_only());
    for (id, name, attr, omit) in edits {
        let mut esc_name = String::new();
        escape(&name, &mut esc_name);
        let needle = format!("id=\"{id}\" name=\"{esc_name}\"");
        let Some(pos) = out.find(&needle) else {
            continue;
        };
        let Some(tag_end) = out[pos..].find('>').map(|k| pos + k) else {
            continue;
        };
        let self_closing = out[..tag_end].ends_with('/');
        let attr_end = if self_closing { tag_end - 1 } else { tag_end };
        let val = if attr == "readOnly" { "true" } else { "false" };
        let token = format!(" {attr}=\"{val}\"");
        let tag_slice = &out[pos..attr_end];
        if omit {
            if let Some(at) = tag_slice.find(&token) {
                let start = pos + at;
                out.replace_range(start..start + token.len(), "");
            }
        } else if !tag_slice.contains(&format!(" {attr}=\"")) {
            out.insert_str(attr_end, &token);
        }
    }
    out
}

fn with_read_only(elements: &str, on: bool) -> String {
    let mut out = elements.to_string();
    let Some(start) = out.find("<response") else {
        return out;
    };
    let Some(end) = out[start..].find('>').map(|k| start + k) else {
        return out;
    };
    let mut root = out[start..end].replace(" readOnly=\"true\"", "");
    if on {
        let at = [
            " commandBarLocation=",
            " clearEvents=",
            " convRepresentation=",
            " collapseVariant=",
            " showCommandBar=",
        ]
        .iter()
        .filter_map(|a| root.find(a))
        .min()
        .unwrap_or(root.len());
        root.insert_str(at, " readOnly=\"true\"");
    }
    out.replace_range(start..end, &root);
    out
}

pub(crate) fn apply_live_layout_state(layout: &str, o: &Opened) -> String {
    let off = opening_switched_off(&o.form, &o.spec_items);
    let on = opening_switched_on(&o.form, &o.spec_items);
    if off.is_empty() && on.is_empty() {
        return layout.to_string();
    }
    let pre = super::hippo::opening_pre_states(layout, &off, &on);
    if pre.is_empty() {
        return layout.to_string();
    }
    let wrapped = format!(
        "<r xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{pre}</r>"
    );
    let Ok(doc) = xml_tree::parse(&wrapped) else {
        return layout.to_string();
    };
    let mut out = layout.to_string();
    for item in doc.root_element().children().filter(|c| c.is_element()) {
        let Some(name) = item.attribute("name") else {
            continue;
        };
        let Some(e) = item.descendants().find(|d| d.tag_name().name() == "e") else {
            continue;
        };
        let mut esc_name = String::new();
        escape(name, &mut esc_name);
        let head = format!("<hlfl:item name=\"{esc_name}\"");
        let Some(at) = out.find(&head) else {
            continue;
        };
        let end = out[at..].find("</hlfl:item>").map_or(out.len(), |k| at + k);
        let Some(e_pos) = out[at..end]
            .match_indices("<hlfl:e")
            .map(|(k, _)| at + k)
            .find(|&p| {
                matches!(
                    out.as_bytes().get(p + "<hlfl:e".len()),
                    Some(b' ' | b'>' | b'/')
                )
            })
        else {
            continue;
        };
        let Some(e_close) = out[e_pos..end].find('>').map(|k| e_pos + k) else {
            continue;
        };
        let e_end = if out[..e_close].ends_with('/') {
            e_close - 1
        } else {
            e_close
        };
        let mut tag = out[e_pos..e_end].to_string();
        for a in e.attributes() {
            let k = a.name();
            if matches!(
                k,
                "visible" | "groupVisible" | "enabled" | "groupEnabled" | "groupReadOnly"
            ) {
                let check = format!(" {k}=\"");
                match tag.find(&check) {
                    Some(at) => {
                        let from = at + check.len();
                        let to = tag[from..].find('"').map_or(tag.len(), |q| from + q);
                        tag.replace_range(from..to, a.value());
                    }
                    None => tag.push_str(&format!(" {k}=\"{}\"", a.value())),
                }
            }
        }
        out.replace_range(e_pos..e_end, &tag);
    }
    out
}

const SYNCH_PROPS_NS: &[(&str, &str)] = &[
    ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    (
        "hlfl",
        "http://v8.1c.ru/8.3/managed-application/logform/hippo",
    ),
    ("lf", "http://v8.1c.ru/8.2/managed-application/logform"),
    (
        "lfl",
        "http://v8.1c.ru/8.2/managed-application/logform/layouter",
    ),
    ("uo", "http://v8.1c.ru/8.2/uobjects"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
];

pub(crate) fn counters_after_failure(body: &[u8], before: Counters, attributes: bool) -> Counters {
    if attributes {
        return Counters {
            anew: true,
            ..Counters::default()
        };
    }
    let mut out = before;
    let Ok(text) = parse(body) else {
        return out;
    };
    let Ok(doc) = xml_tree::parse(&text) else {
        return out;
    };
    if let Some(p) = child(doc.root_element(), "pchs") {
        let of = |name: &str| p.attribute(name).and_then(|v| v.parse::<u64>().ok());
        out.sin = out.sin.max(of("sin").unwrap_or(0));
        out.seq = out.seq.max(of("seq").unwrap_or(0));
    }
    out
}

pub(crate) fn describe_after_failure(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    before: &CodeAttributes,
) {
    let ext_active = super::extmd::active_ext();
    let cfg: &Configuration = ext_active
        .as_deref()
        .map(|e| e.overlay_cfg.as_ref())
        .unwrap_or(&app.model().config);
    if let Err(e) = describe_again(ex, cfg, o, before) {
        eprintln!("yellowcode: the description of the form after a failed call: {e:?}");
    }
}

fn of_field(name: &str, e: QueryError) -> QueryError {
    let named = |t: String| format!("Поле {name}: {t}");
    match e {
        QueryError::Request(t) => QueryError::Request(named(t)),
        QueryError::Unobserved(t) => QueryError::Unobserved(named(t)),
        QueryError::Code(t) => QueryError::Code(named(t)),
        QueryError::Raised(mut text) => {
            let mut prefix = String::new();
            escape(&named(String::new()), &mut prefix);
            for tag in ["<descr", "<d1p1:message"] {
                if let Some(at) = text.find(tag)
                    && let Some(end) = text[at..].find('>').map(|e| at + e)
                    && !text[..end].ends_with('/')
                {
                    text.insert_str(end + 1, &prefix);
                }
            }
            QueryError::Raised(text)
        }
        e => e,
    }
}

fn of_attribute(name: &str, e: QueryError) -> QueryError {
    match e {
        QueryError::Unobserved(t) => QueryError::Unobserved(format!("the attribute {name}: {t}")),
        e => e,
    }
}

pub(crate) fn synch_key(body: &[u8]) -> Option<String> {
    let text = parse(body).ok()?;
    let doc = xml_tree::parse(&text).ok()?;
    child(doc.root_element(), "key").map(|k| text_of(k).trim().to_lowercase())
}

pub(super) fn changed_descr(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
) -> Result<super::descr::Descr, QueryError> {
    let mut d = super::descr::descr_of(cfg, &o.described(cfg))
        .map_err(|_| unobserved("synchException: the description of the form"))?;
    d.modes = o.descr.modes.clone();
    super::query::add_changed_columns(&mut d, cfg, ex, &o.form)?;
    let added = o.form.form.attribute_changes().added.clone();
    with_added(ex, cfg, d, &added)
}

pub(crate) fn synch(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    elements: Option<&str>,
    layout: Option<&str>,
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    o.descr
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let d = changed_descr(ex, cfg, o)?;
    let described = super::descr::render_changed(&d, &o.described(cfg), &o.rights);
    let inner = match (described.find("<descr"), described.rfind("</descr>")) {
        (Some(a), Some(b)) => {
            let start = described[a..].find('>').map_or(a, |k| a + k + 1);
            described[start..b].to_string()
        }
        _ => return Err(unobserved("synchException: the description of the form")),
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    let (sin, seq) = (o.counters.sin.to_string(), o.counters.seq.to_string());
    let de = desc_version(o, &o.counters).to_string();
    let de_seq = desc_seq(&o.counters, &CodeAttributes::of(&o.form.form)).to_string();
    open(
        &mut out,
        "descriptions",
        &[
            ("xmlns:uo", "http://v8.1c.ru/8.2/uobjects"),
            ("remoteKey", &o.fid.to_uppercase()),
            ("trackChanges", "true"),
            ("sinDe", &de),
            ("seqDe", &de_seq),
            ("sinUo", &sin),
            ("seqUo", &seq),
        ],
        false,
    );
    out.push_str(&inner);
    let mut props_inner = String::new();
    let (shown, skipped) = write_root_values_inner(
        &mut props_inner,
        ex,
        o,
        &d,
        SheetPlace::Synch(&o.fid),
        ListValue::Full(cfg),
    )?;
    o.added_lines.rows.borrow_mut().clear();
    out.push_str("</descriptions><type>root</type><props");
    for (p, uri) in SYNCH_PROPS_NS {
        if *p == "uo"
            || props_inner.contains(&format!("<{p}:"))
            || props_inner.contains(&format!("\"{p}:"))
            || props_inner.contains(&format!(">{p}:"))
        {
            out.push_str(&format!(" xmlns:{p}=\"{uri}\""));
        }
    }
    if skipped {
        out.push_str(&format!(" fields=\"{}\"", shown.join(" ")));
    }
    out.push('>');
    out.push_str(&props_inner);
    out.push_str("</props>");
    let fallback_els;
    let els_xml = match elements {
        Some(els) => Some(els),
        None => {
            let manual = super::elements::manual_columns(cfg, ex, &o.described(cfg));
            fallback_els =
                super::elements::elements_with(cfg, &o.described(cfg), &manual, &o.rights)
                    .ok()
                    .map(|b| apply_live_item_props(&b, o));
            fallback_els.as_deref()
        }
    };
    if let Some(els) = els_xml
        && let (Some(a), Some(b)) = (els.find("<response"), els.rfind("</response>"))
    {
        let start = els[a..].find('>').map_or(a, |k| a + k + 1);
        let root = &els[a + "<response".len()..start - 1];
        let attrs: String = attributes(root)
            .into_iter()
            .filter(|(name, _)| *name != "xmlns")
            .map(|(name, value)| format!(" {name}=\"{value}\""))
            .collect();
        let attrs = if attrs.contains(" clearEvents=") {
            attrs
        } else {
            format!("{attrs} clearEvents=\"true\"")
        };
        out.push_str(&format!("<els{attrs}>"));
        out.push_str(&els[start..b]);
        out.push_str("</els>");
    }
    if let Some(layout) = layout {
        o.form.note_whole_layout(layout);
        out.push_str(&synch_layout(layout));
    }
    let dd = std::mem::take(&mut *o.dd.borrow_mut());
    if dd.is_empty() {
        out.push_str("<hasdd>false</hasdd>");
    } else {
        out.push_str("<hasdd>true</hasdd>");
        out.push_str(&dd);
    }
    out.push_str("</response>");
    Ok(out)
}

pub(crate) fn described_as_now(elements: &str, o: &Opened) -> Option<String> {
    let all = items_of(o)?;
    let of_code = all.moved_of_description();
    if of_code.is_empty() {
        return None;
    }
    let mut now = elements.trim_start_matches('\u{feff}').to_string();
    let names = super::synch_items::names_of(&now).ok()?;
    let places = all.places();
    let mut moves: Vec<_> = places
        .iter()
        .filter(|(n, _, i)| *i != usize::MAX && of_code.contains(n) && names.contains(n))
        .collect();
    moves.sort_by_key(|(_, _, i)| std::cmp::Reverse(*i));
    for (name, parent, index) in moves {
        let next = places
            .iter()
            .filter(|(n, p, i)| p == parent && i > index && *i != usize::MAX && names.contains(n))
            .min_by_key(|(_, _, i)| *i)
            .map(|(n, ..)| n.as_str());
        match super::synch_items::moved(&now, name, parent.as_deref(), next) {
            Some(next) => now = next,
            None => eprintln!(
                "yellowcode: synchException: the item {name} stays where the description of the form has it"
            ),
        }
    }
    Some(now)
}

pub(crate) fn with_items_of_code(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    elements: &str,
    layout: &str,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<(String, String), QueryError> {
    if super::created::created_count(&o.form) == 0 {
        return Ok((elements.to_string(), layout.to_string()));
    }
    let described = o.described(cfg);
    let added = o.form.form.attribute_changes().added.clone();
    let names = super::synch_items::names_of(elements).map_err(unobserved)?;
    let alive = super::created::alive_in_places(
        ex,
        &o.form,
        &o.spec_items,
        &o.descr,
        &added,
        o.created_base,
        &names,
    )?;
    let whole = super::synch_items::with_elements(elements, &alive).map_err(unobserved)?;
    let titles = super::created::created_field_titles(&o.form);
    let unseen = super::query::unseen_in(cfg, ex, &described, elements, &o.rights);
    let (mut pre, mut post, mut manifests) = super::query::added_items_layout(
        ex,
        &o.form,
        cfg,
        &described,
        &alive,
        &titles,
        (elements, layout),
        pictures,
        &unseen,
        &Default::default(),
    )?;
    let submenus = super::created::submenu_names(&o.spec_items);
    let placed = super::created_place::placed(&pre, &alive, elements, layout, elements, &submenus);
    if let Some(placed) = placed.map_err(unobserved)? {
        pre = placed;
    }
    let bar = o
        .spec_items
        .iter()
        .find(|i| i.kind == ItemKind::AutoCommandBar && i.id == -1)
        .map(|i| i.name.as_str());
    let (p, q, m) = super::created::created_bar_layout(
        ex,
        &o.form,
        &o.spec_items,
        bar,
        layout,
        &pre,
        0,
        true,
        pictures,
    )?;
    super::created::push_into_bars(&mut pre, &p, &o.spec_items);
    post.push_str(&q);
    manifests.push_str(&m);
    let laid =
        super::synch_items::with_layout(layout, &pre, &post, &manifests).map_err(unobserved)?;
    Ok((whole, laid))
}

pub(crate) fn with_title_now(
    o: &Opened,
    properties: &super::synch_items::Properties,
    elements: String,
    layout: String,
) -> (String, String) {
    let elements =
        super::synch_items::with_properties(&elements, properties).unwrap_or_else(|why| {
            eprintln!(
                "yellowcode: synchException: the form is given without its properties: {why}"
            );
            elements
        });
    let title = o.form.form.title_now();
    match super::synch_items::with_title(&elements, &layout, &title) {
        Ok(both) => both,
        Err(why) => {
            eprintln!("yellowcode: synchException: the form is given without its title: {why}");
            (elements, layout)
        }
    }
}

fn trim_title(s: &str) -> &str {
    s.trim_matches(|c: char| {
        matches!(
            u32::from(c),
            0x09..=0x0D
                | 0x1C..=0x20
                | 0x85
                | 0xA0
                | 0x1680
                | 0x180E
                | 0x2000..=0x200A
                | 0x2028
                | 0x2029
                | 0x202F
                | 0x205F
                | 0x3000
        )
    })
}

fn attributes(tag: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = tag;
    while let Some(eq) = rest.find("=\"") {
        let name = rest[..eq].trim();
        let Some(end) = rest[eq + 2..].find('"') else {
            break;
        };
        out.push((name, &rest[eq + 2..eq + 2 + end]));
        rest = &rest[eq + 2 + end + 1..];
    }
    out
}

pub(super) fn synch_layout(layout: &str) -> String {
    const HIPPO_NS: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    let Some(start) = layout.find("<picmnf").or_else(|| layout.find("<hippo")) else {
        return String::new();
    };
    let Some(end) = layout.rfind("</hippo>").map(|k| k + "</hippo>".len()) else {
        return String::new();
    };
    let part = &layout[start..end];
    let top = format!("<item xmlns=\"{HIPPO_NS}\" name=");
    part.replace("<hlfl:item name=", &top)
        .replace("xsi:type=\"hlfl:", "xsi:type=\"")
        .replace("</hlfl:", "</")
        .replace("<hlfl:", "<")
}

pub(crate) fn opening_hyperlinks(
    form: &crate::ServerForm,
    items: &[Item],
) -> Vec<(String, bool, bool)> {
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Vec::new();
    };
    fn walk(
        items: &[Item],
        all: &ItemsObject,
        in_table: bool,
        out: &mut Vec<(String, bool, bool)>,
    ) {
        for i in items {
            if i.kind == ItemKind::LabelField
                && let Some(it) = all.by_name(&i.name)
                && let Some(Value::Bool(link)) = it.property("Гиперссылка")
                && link != it.described_link()
            {
                out.push((i.name.clone(), in_table, link));
            }
            let table = in_table || i.kind == ItemKind::Table;
            walk(&i.children, all, table, out);
            walk(&i.parts, all, table, out);
        }
    }
    let mut out = Vec::new();
    walk(items, all, false, &mut out);
    out
}

fn form_appearance(ex: &mut Execution, o: &Opened) -> Result<Option<String>, QueryError> {
    let Some(made) = o.form.form.property(crate::form::APPEARANCE) else {
        return Ok(None);
    };
    match super::appearance::code_part_of_call(ex, &made, &o.descr, 0, &|_| None) {
        Ok(p) => Ok(Some(p)),
        Err(bsl_vm::CallError::Exc(e)) => Err(code(e)),
        Err(bsl_vm::CallError::Host(h)) => {
            let e = ex.error(h);
            Err(code(e))
        }
    }
}

fn client_changes(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    r: Node<'_, '_>,
    hippo: String,
    pictures: &std::collections::BTreeMap<String, String>,
) -> (String, String) {
    let sent: Vec<Node> = r
        .children()
        .filter(|c| c.tag_name().name() == "cecp")
        .collect();
    let mut back = String::new();
    let layout = if sent.is_empty() || hippo.is_empty() {
        None
    } else {
        super::query::opening_layout_in(cfg, ex, &o.described(cfg), pictures, &o.rights)
            .ok()
            .map(|(_, l)| l)
    };
    let Some(layout) = layout else {
        for c in sent {
            back.push_str(verbatim(c));
        }
        return (back, hippo);
    };
    let mut entries: Vec<(usize, String)> = Vec::new();
    for c in sent {
        match c.attribute("name").and_then(|name| {
            let numbers: Vec<&str> = c.children().filter_map(|p| p.text()).collect();
            client_change(o, name, &numbers, &layout)
        }) {
            Some((_, entry))
                if entry
                    .split_once("><hlfl:elem ")
                    .is_some_and(|(head, _)| hippo.contains(&format!("{head}>"))) => {}
            Some(entry) => entries.push(entry),
            None => back.push_str(verbatim(c)),
        }
    }
    entries.sort_by_key(|(at, _)| *at);
    let pre: String = entries.into_iter().map(|(_, e)| e).collect();
    (back, with_bar_layout(hippo, &pre, ""))
}

#[allow(clippy::too_many_arguments)]
fn shown_layout(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    before: &[(i32, &'static str, Value)],
    after: &[(i32, &'static str, Value)],
    made: &[super::created::MadeItem],
    titles: &str,
    pictures: &std::collections::BTreeMap<String, String>,
) -> String {
    let names: std::collections::HashMap<i32, &String> =
        flat.iter().map(|(id, name, _)| (*id, name)).collect();
    let off = |state: &[(i32, &'static str, Value)]| -> Vec<(String, &'static str)> {
        state
            .iter()
            .filter(|(_, _, v)| matches!(v, Value::Bool(false)))
            .filter_map(|(id, p, _)| {
                let word = match *p {
                    "Видимость" => "visible",
                    "Доступность" => "enabled",
                    _ => return None,
                };
                Some((names.get(id)?.to_string(), word))
            })
            .collect()
    };
    let (was, now) = (off(before), off(after));
    let all = |of: &[(String, &'static str)]| -> std::collections::HashSet<(String, &'static str)> {
        of.iter().cloned().collect()
    };
    if all(&was) == all(&now) {
        return titles.to_string();
    }
    let (elements, layout) = match super::query::opening_layout_in(
        cfg,
        ex,
        &o.described(cfg),
        pictures,
        &o.rights,
    ) {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "yellowcode: the form {} is not laid out, the client is not told what a call shows and hides: {e:?}",
                o.form_id
            );
            return titles.to_string();
        }
    };
    let mut created = String::new();
    if !made.is_empty() {
        let take = |what: &str, part: Result<(String, String, String), QueryError>| match part {
            Ok((pre, _, _)) => pre,
            Err(e) => {
                eprintln!(
                    "yellowcode: the form {}: the {what} the code added are not laid out in a call: {e:?}",
                    o.form_id
                );
                String::new()
            }
        };
        let added = o.form.form.attribute_changes().added.clone();
        let titles = super::created::created_field_titles(&o.form);
        let unseen = super::query::unseen_in(cfg, ex, &o.described(cfg), &elements, &o.rights);
        let body =
            super::created::alive(ex, &o.form, &o.spec_items, &o.descr, &added, o.created_base)
                .and_then(|alive| {
                    super::query::added_items_layout(
                        ex,
                        &o.form,
                        cfg,
                        &o.described(cfg),
                        &alive,
                        &titles,
                        (&elements, &layout),
                        pictures,
                        &unseen,
                        &Default::default(),
                    )
                });
        let body = take("items of the body", body);
        let bar = o
            .spec_items
            .iter()
            .find(|i| i.kind == ItemKind::AutoCommandBar && i.id == -1)
            .map(|i| i.name.as_str());
        let bars = super::created::created_bar_layout(
            ex,
            &o.form,
            &o.spec_items,
            bar,
            &layout,
            &body,
            0,
            true,
            pictures,
        );
        created.push_str(&take("buttons and submenus", bars));
        created.push_str(&body);
    }
    let layout = super::query::layout_with_lists(cfg, ex, o, &elements, pictures).unwrap_or(layout);
    let absent = super::fo::hidden(cfg, ex, &o.described(cfg), &o.form.form.fo_params());
    let states = super::hippo::call_states(&layout, &created, &absent, &was, &now);
    super::hippo::in_layout_order(&super::hippo::with_titles(&states, titles), &layout)
}

type CallStates<'a> = (
    &'a [(i32, &'static str, Value)],
    &'a [(i32, &'static str, Value)],
    &'a std::collections::BTreeSet<String>,
);

fn kinds_now(
    form: &crate::ServerForm,
    items: &[Item],
    flat: &[(i32, String, ItemKind)],
) -> Vec<(i32, String, ItemKind)> {
    let changed = kinds_of_code(form, items);
    flat.iter()
        .map(|(id, name, kind)| {
            let now = changed
                .iter()
                .find(|(i, _)| i == id)
                .map(|(_, k)| kind_of_field(k))
                .filter(|k| item_tag(k).is_some());
            (*id, name.clone(), now.unwrap_or_else(|| kind.clone()))
        })
        .collect()
}

fn kinds_of_code(form: &crate::ServerForm, items: &[Item]) -> Vec<(i32, &'static str)> {
    let of_form = form.form.items();
    let Some(all) = of_form
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Vec::new();
    };
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    flat.into_iter()
        .filter_map(|(id, name, _)| {
            let it = all
                .by_name(&name)
                .filter(|it| it.touched().iter().any(|p| p == "Вид"))?;
            match bsl_stdlib::api::system_enum_names(&it.property("Вид")?) {
                Some(("FormFieldType", now)) => Some((id, now)),
                _ => None,
            }
        })
        .collect()
}

fn without_states_of_created(pre: &str, created: &str) -> String {
    const START: &str = "<hlfl:item name=\"";
    let mut out = String::with_capacity(pre.len());
    let mut rest = pre;
    while !rest.is_empty() {
        let end = rest
            .get(START.len()..)
            .and_then(|r| r.find(START))
            .map_or(rest.len(), |e| e + START.len());
        let (node, tail) = rest.split_at(end);
        rest = tail;
        let states = node
            .strip_prefix(START)
            .and_then(|n| n.split_once("\"><hlfl:elem xsi:type=\""))
            .and_then(|(name, n)| Some((name, n.split_once("\"><hlfl:e ")?.1)))
            .and_then(|(name, n)| Some((name, n.strip_suffix("/></hlfl:elem></hlfl:item>")?)))
            .is_some_and(|(name, attrs)| {
                attrs.split_whitespace().all(|a| {
                    ["visible=", "groupVisible=", "enabled=", "groupEnabled="]
                        .iter()
                        .any(|p| a.starts_with(p))
                }) && created.contains(&format!("{START}{name}\" create=\"true\""))
            });
        if !states {
            out.push_str(node);
        }
    }
    out
}

fn states_after_created(pre: String, created: &str, as_now: bool) -> String {
    if as_now {
        without_states_of_created(&pre, created)
    } else {
        pre
    }
}

fn passwords_of_created(o: &Opened, created: &str) -> String {
    password_state(o)
        .into_iter()
        .filter_map(|(_, name, now)| {
            let mut escaped = String::new();
            escape(&name, &mut escaped);
            let now = now?;
            let elem = laid_element(created, &format!("{escaped}\" create=\"true\""))?;
            Some(format!(
                "<hlfl:item name=\"{escaped}\"><hlfl:elem xsi:type=\"{elem}\" pwd=\"{now}\"/></hlfl:item>"
            ))
        })
        .collect()
}

fn laid_element<'a>(layout: &'a str, name: &str) -> Option<&'a str> {
    let (_, node) = layout.split_once(&format!("<hlfl:item name=\"{name}"))?;
    let (_, node) = node.split_once("<hlfl:elem xsi:type=\"")?;
    node.split_once('"').map(|(elem, _)| elem)
}

type Password = (i32, String, Option<bool>);

fn password_state(o: &Opened) -> Vec<Password> {
    let Some(all) = items_of(o) else {
        return Vec::new();
    };
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    kinds_now(&o.form, &o.spec_items, &flat)
        .into_iter()
        .filter(|(_, _, kind)| *kind == ItemKind::InputField)
        .filter_map(|(id, name, _)| {
            let now = match all.by_name(&name)?.property("РежимПароля") {
                Some(Value::Bool(now)) => Some(now),
                _ => None,
            };
            Some((id, name, now))
        })
        .collect()
}

fn password_changes(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    was: &[Password],
    pictures: &std::collections::BTreeMap<String, String>,
    pre: &mut String,
) -> String {
    let changed: Vec<(i32, String, bool)> = password_state(o)
        .into_iter()
        .filter(|(id, _, now)| was.iter().any(|(i, _, before)| i == id && before != now))
        .filter_map(|(id, name, now)| Some((id, name, now?)))
        .collect();
    if changed.is_empty() {
        return String::new();
    }
    let layout = super::query::opening_layout_in(cfg, ex, &o.form_id, pictures, &o.rights)
        .map(|(_, layout)| layout)
        .unwrap_or_default();
    let mut records = String::new();
    for (id, name, now) in changed {
        records.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{id}\"><lf:field><lf:inputData psw=\"{now}\"/></lf:field></lf:elemcs>"
        ));
        let mut escaped = String::new();
        escape(&name, &mut escaped);
        if let Some(elem) = laid_element(&layout, &format!("{escaped}\" ")) {
            super::query::merge_nodes(
                pre,
                &format!(
                    "<hlfl:item name=\"{escaped}\"><hlfl:elem xsi:type=\"{elem}\" pwd=\"{now}\"/></hlfl:item>"
                ),
                true,
            );
        }
    }
    records
}

fn read_only_layout_of_call(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    (before, after, absent): CallStates<'_>,
    pictures: &std::collections::BTreeMap<String, String>,
    pre: &mut String,
) -> String {
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    let mut described = std::collections::HashMap::new();
    fn walk(items: &[Item], out: &mut std::collections::HashMap<i32, bool>) {
        for i in items {
            out.insert(i.id, i.props.read_only.unwrap_or(false));
            walk(&i.children, out);
            walk(&i.parts, out);
        }
    }
    walk(&o.spec_items, &mut described);
    let of = |state: &[(i32, &'static str, Value)]| -> std::collections::HashMap<i32, bool> {
        state
            .iter()
            .filter(|(_, p, _)| *p == "ТолькоПросмотр")
            .filter_map(|(id, _, v)| match v {
                Value::Bool(b) => Some((*id, *b)),
                _ => None,
            })
            .collect()
    };
    let (was, now) = (of(before), of(after));
    if !flat
        .iter()
        .any(|(id, _, _)| was.get(id).zip(now.get(id)).is_some_and(|(a, b)| a != b))
    {
        return String::new();
    }
    let states = |of: &std::collections::HashMap<i32, bool>| -> Vec<(String, bool)> {
        flat.iter()
            .filter_map(|(id, name, _)| {
                let (a, b, d) = (was.get(id)?, now.get(id)?, described.get(id)?);
                (a != d || b != d).then(|| (name.clone(), of[id]))
            })
            .collect()
    };
    let laid = super::query::call_read_only(
        cfg,
        ex,
        &o.form,
        &o.spec_items,
        &o.form_id,
        (&states(&was), &states(&now), absent),
        pictures,
        &o.rights,
    );
    match laid {
        Ok((before, after)) => {
            super::query::merge_nodes(pre, &before, true);
            after
        }
        Err(e) => {
            eprintln!(
                "yellowcode: the form {}: the buttons of the fields a call made read only or not are not laid out: {e:?}",
                o.form_id
            );
            String::new()
        }
    }
}

fn client_change(
    o: &Opened,
    name: &str,
    numbers: &[&str],
    layout: &str,
) -> Option<(usize, String)> {
    let mut escaped = String::new();
    escape(name, &mut escaped);
    let at = layout.find(&format!("<hlfl:item name=\"{escaped}\""))?;
    let entry = layout.get(at..)?;
    let entry = entry.get(..entry.find("</hlfl:item>")?)?;
    let elem = entry
        .split("<hlfl:elem xsi:type=\"")
        .nth(1)?
        .split('"')
        .next()?;
    let item = name.split('#').next()?;
    let (attribute, value, hidden) = match numbers {
        ["409"] if elem == "hlfl:ContextMenu" => ("visible", true, ""),
        ["409"] => {
            let shown = super::created::live_visible(&o.form, item);
            let field = name.ends_with("#richGroup")
                && !shown
                && super::created::live_is_field(&o.form, item);
            let hidden = if !field && super::created::live_hidden(&o.form, item) {
                " groupVisible=\"false\""
            } else {
                ""
            };
            ("visible", shown, hidden)
        }
        ["7"] => ("enabled", super::created::live_enabled(&o.form, item)?, ""),
        _ => return None,
    };
    Some((
        at,
        format!(
            "<hlfl:item name=\"{escaped}\"><hlfl:elem xsi:type=\"{elem}\"><hlfl:e {attribute}=\"{value}\"{hidden}/>\
</hlfl:elem></hlfl:item>"
        ),
    ))
}

fn with_bar_layout(hippo: String, pre: &str, post: &str) -> String {
    if pre.is_empty() && post.is_empty() {
        return hippo;
    }
    let post_part = if post.is_empty() {
        String::new()
    } else {
        format!("<post>{post}</post>")
    };
    if hippo.is_empty() && pre.is_empty() {
        return format!("<hippo>{post_part}</hippo>");
    }
    if hippo.is_empty() {
        return format!("<hippo><key/><pre>{pre}</pre>{post_part}</hippo>");
    }
    let mut h = hippo;
    if !pre.is_empty() {
        match h.find("</pre>") {
            Some(k) => h.insert_str(k, pre),
            None => {
                if let Some(k) = h.find("<post>").or_else(|| h.find("</hippo>")) {
                    h.insert_str(k, &format!("<pre>{pre}</pre>"));
                }
            }
        }
    }
    if !post.is_empty() {
        match h.find("</post>") {
            Some(k) => h.insert_str(k, post),
            None => {
                if let Some(k) = h.find("</hippo>") {
                    h.insert_str(k, &post_part);
                }
            }
        }
    }
    h
}

const SPREADSHEET_DATA_EVENTS: &[(&str, &[&str])] = &[
    (
        "06d41ccc-4e8a-46f8-aeff-b3303cf753d2",
        &["URLProcessing", "ОбработкаНавигационнойСсылки"],
    ),
    (
        "0b8dc702-d001-4637-a215-9f35613e096c",
        &[
            "AdditionalDetailProcessing",
            "ОбработкаДополнительнойРасшифровки",
        ],
    ),
    (
        "0d644ff6-443b-4390-86fa-7f9105e42711",
        &["DragCheck", "ПроверкаПеретаскивания"],
    ),
    (
        "2042ec93-3108-4190-b767-ec6c10dd9ff4",
        &[
            "OnActivateArea",
            "ПриАктивизацииОбласти",
            "OnActivate",
            "ПриАктивизации",
        ],
    ),
    (
        "22287505-97d8-4258-a318-209e2493f7eb",
        &["Selection", "Выбор"],
    ),
    (
        "2988b2a5-c887-4928-94ae-5d0c9c31e999",
        &["DetailProcessing", "ОбработкаРасшифровки"],
    ),
    (
        "411a4578-276c-4f4a-b56a-b3b01181c997",
        &["OnChangeAreaContent", "ПриИзмененииСодержимогоОбласти"],
    ),
    (
        "61455593-0982-4415-bc2e-2e8722a7abd0",
        &["BeforePrint", "ПередПечатью"],
    ),
    (
        "6d4d6747-a823-4f61-ab31-a426572f2c6c",
        &["DragStart", "НачалоПеретаскивания"],
    ),
    (
        "8ad48496-8d0b-4f6c-ae48-99d95227884b",
        &["Drag", "Перетаскивание"],
    ),
    (
        "b4fef3a2-96cf-4516-9d34-bb5e2b6f6c37",
        &["AfterWrite", "ПослеЗаписи"],
    ),
    (
        "b7646583-04d3-4905-8f04-8985914bd1b7",
        &["BeforeWrite", "ПередЗаписью"],
    ),
    (
        "b89477cd-0fb5-48d9-a9ba-7bdd670ec1d4",
        &["OnGenerateToolTipText", "ПриФормированииТекстаПодсказки"],
    ),
    (
        "cb286ab3-3a1c-40d2-a232-6e64f624ccec",
        &["DragEnd", "ОкончаниеПеретаскивания"],
    ),
];

pub(crate) fn write_action_event(out: &mut String, guid: &str, action: &str) {
    out.push_str(&format!("<lf:event id=\"{guid}\"><lf:handlers>"));
    leaf(
        out,
        "lf:handler",
        &[("handlerName", action), ("callType", "Before")],
        "",
    );
    out.push_str("</lf:handlers></lf:event>");
}

fn spreadsheet_data_event_idx(name: &str) -> Option<usize> {
    SPREADSHEET_DATA_EVENTS
        .iter()
        .position(|(_, names)| names.iter().any(|n| crate::names::same(name, n)))
}

pub(crate) fn spreadsheet_data_event(name: &str) -> Option<&'static str> {
    spreadsheet_data_event_idx(name).map(|i| SPREADSHEET_DATA_EVENTS[i].0)
}

pub(crate) fn opening_actions(
    form: &crate::ServerForm,
    items: &[Item],
) -> Result<String, QueryError> {
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(String::new());
    };
    let mut out = form.form.handler_part();
    for (it, _) in all.created() {
        let decoration = it.property("Вид").is_some_and(|v| {
            matches!(
                bsl_stdlib::api::system_enum_names(&v),
                Some(("FormDecorationType", _))
            )
        });
        if it.is_type("ПолеФормы") || it.is_type("ТаблицаФормы") {
            continue;
        }
        if let Some((event, _)) = it
            .actions()
            .iter()
            .find(|(e, _)| !(decoration && e == "Нажатие"))
        {
            return Err(unobserved(format!(
                "the handler of {event} of the item {} the code added",
                it.name()
            )));
        }
    }
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    for (id, name, kind) in &flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let actions = it.actions();
        if actions.is_empty() {
            continue;
        }
        if *kind == ItemKind::SpreadSheetDocumentField {
            let mut data_handlers: Vec<Option<String>> = vec![None; SPREADSHEET_DATA_EVENTS.len()];
            let mut field_on_change: Option<String> = None;
            if let Some(desc_item) = items_named(items, name) {
                for (ev, handler) in &desc_item.props.events {
                    if handler.is_empty() {
                        continue;
                    }
                    if crate::names::same(ev, "OnChange") || crate::names::same(ev, "ПриИзменении")
                    {
                        field_on_change = Some(handler.clone());
                    } else if let Some(idx) = spreadsheet_data_event_idx(ev) {
                        data_handlers[idx] = Some(handler.clone());
                    } else {
                        return Err(unobserved(format!(
                            "the described event {ev} of the spreadsheet field {name}"
                        )));
                    }
                }
            }
            let mut logged = false;
            for (event, action) in actions {
                let Some(idx) = spreadsheet_data_event_idx(&event) else {
                    return Err(unobserved(format!(
                        "the handler of {event} of the item {name} the code set"
                    )));
                };
                if action.is_empty() {
                    if data_handlers[idx].take().is_some() {
                        logged = true;
                    }
                } else if data_handlers[idx].as_deref() != Some(action.as_str()) {
                    data_handlers[idx] = Some(action);
                    logged = true;
                }
            }
            if !logged {
                continue;
            }
            out.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"{id}\"><lf:field clearEvents=\"true\">"
            ));
            if let Some(h) = &field_on_change {
                write_action_event(&mut out, "fe115cc8-9e33-4684-a166-bd5136fe7a9f", h);
            }
            let mut data_xml = String::new();
            for ((guid, _), handler) in SPREADSHEET_DATA_EVENTS.iter().zip(data_handlers.iter()) {
                if let Some(h) = handler {
                    write_action_event(&mut data_xml, guid, h);
                }
            }
            if data_xml.is_empty() {
                out.push_str("<lf:spereadsheetData clearEvents=\"true\"/>");
            } else {
                out.push_str("<lf:spereadsheetData clearEvents=\"true\">");
                out.push_str(&data_xml);
                out.push_str("</lf:spereadsheetData>");
            }
            out.push_str("</lf:field></lf:elemcs>");
            continue;
        }
        let described = items_named(items, name);
        let before = item_handlers(name, kind, described, &[])?;
        let after = item_handlers(name, kind, described, &actions)?;
        if before != after {
            out.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"{id}\">{after}</lf:elemcs>"
            ));
        }
    }
    Ok(out)
}

type ItemEvent = (&'static str, &'static str, &'static str, bool);

const INPUT_EVENTS: &[ItemEvent] = &[
    (
        "EditTextChange",
        "ИзменениеТекстаРедактирования",
        "14256303-d2b7-4a58-bfab-e77493d10a59",
        true,
    ),
    (
        "AutoComplete",
        "АвтоПодбор",
        "178a97c4-0ffe-4fcc-93e6-505369939da5",
        true,
    ),
    (
        "StartChoice",
        "НачалоВыбора",
        "1960479b-4d89-4eba-8b39-0aa802020558",
        true,
    ),
    (
        "Tuning",
        "Регулирование",
        "70636369-514c-4662-977e-1c3976c9756c",
        true,
    ),
    (
        "Opening",
        "Открытие",
        "ac5a9c5a-5f1d-4fc5-b88c-a187038c16d1",
        true,
    ),
    (
        "Creating",
        "Создание",
        "aeba313d-c467-44b3-b4a2-956340932c8f",
        true,
    ),
    (
        "StartListChoice",
        "НачалоВыбораИзСписка",
        "b3b65989-73ac-4db3-b6cb-398cb41a062f",
        true,
    ),
    (
        "Clearing",
        "Очистка",
        "b50dc41b-c15a-4ebe-a17f-d01e51c47de6",
        true,
    ),
    (
        "TextEditEnd",
        "ОкончаниеВводаТекста",
        "c331eb1b-d32b-4533-844c-1276600b64e3",
        true,
    ),
    (
        "ChoiceProcessing",
        "ОбработкаВыбора",
        "f72043b8-2d79-414e-bc4e-3972fe9dbca1",
        true,
    ),
    (
        "OnChange",
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
        false,
    ),
];
const LABEL_FIELD_EVENTS: &[ItemEvent] = &[
    (
        "URLProcessing",
        "ОбработкаНавигационнойСсылки",
        "509eca20-d6e4-4fef-a0f8-3a6b44c64178",
        true,
    ),
    (
        "Click",
        "Нажатие",
        "eba5f295-c611-4dd9-84b5-22911ad60c53",
        true,
    ),
    (
        "OnChange",
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
        false,
    ),
];
const FLAG_EVENTS: &[ItemEvent] = &[(
    "OnChange",
    "ПриИзменении",
    "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
    false,
)];
const LABEL_EVENTS: &[ItemEvent] = &[
    (
        "Click",
        "Нажатие",
        "11707a99-4eb9-4373-bc8c-84891483a034",
        true,
    ),
    (
        "URLProcessing",
        "ОбработкаНавигационнойСсылки",
        "d710ea07-5c96-4c43-ab6e-e138d3653780",
        true,
    ),
];

const PICTURE_FIELD_EVENTS: &[ItemEvent] = &[
    (
        "DragCheck",
        "ПроверкаПеретаскивания",
        "0d644ff6-443b-4390-86fa-7f9105e42711",
        true,
    ),
    (
        "DragStart",
        "НачалоПеретаскивания",
        "6d4d6747-a823-4f61-ab31-a426572f2c6c",
        true,
    ),
    (
        "Drag",
        "Перетаскивание",
        "8ad48496-8d0b-4f6c-ae48-99d95227884b",
        true,
    ),
    (
        "Click",
        "Нажатие",
        "996b8c30-7a89-4973-8d56-2c9ce2976695",
        true,
    ),
    (
        "DragEnd",
        "ОкончаниеПеретаскивания",
        "cb286ab3-3a1c-40d2-a232-6e64f624ccec",
        true,
    ),
    (
        "OnChange",
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
        false,
    ),
];
const HTML_FIELD_EVENTS: &[ItemEvent] = &[
    (
        "DocumentComplete",
        "ДокументСформирован",
        "53325f0c-b112-4c44-ab12-5d1ee0b1f07b",
        true,
    ),
    (
        "OnClick",
        "ПриНажатии",
        "da8dfb86-c5d1-4e35-a8a4-01b167a60ad3",
        true,
    ),
    (
        "OnChange",
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
        false,
    ),
];
const CALENDAR_FIELD_EVENTS: &[ItemEvent] = &[
    (
        "DragCheck",
        "ПроверкаПеретаскивания",
        "0d644ff6-443b-4390-86fa-7f9105e42711",
        true,
    ),
    (
        "OnPeriodOutput",
        "ПриВыводеПериода",
        "1490ede6-6f33-4c6d-b971-53b2541331ea",
        true,
    ),
    (
        "Selection",
        "Выбор",
        "2feb1ee9-b750-4352-bb4c-67ba1c608dc6",
        true,
    ),
    (
        "OnActivateDate",
        "ПриАктивизацииДаты",
        "3793cac5-9f9a-4b7c-adda-386e5cccf794",
        true,
    ),
    (
        "DragStart",
        "НачалоПеретаскивания",
        "6d4d6747-a823-4f61-ab31-a426572f2c6c",
        true,
    ),
    (
        "Drag",
        "Перетаскивание",
        "8ad48496-8d0b-4f6c-ae48-99d95227884b",
        true,
    ),
    (
        "DragEnd",
        "ОкончаниеПеретаскивания",
        "cb286ab3-3a1c-40d2-a232-6e64f624ccec",
        true,
    ),
    (
        "OnChange",
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
        false,
    ),
];
const PERIOD_FIELD_EVENTS: &[ItemEvent] = &[
    (
        "Selection",
        "Выбор",
        "7bba3e4c-1246-4200-81e4-9721946b5c13",
        true,
    ),
    (
        "OnChange",
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
        false,
    ),
];
const PICTURE_EVENTS: &[ItemEvent] = &[
    (
        "DragCheck",
        "ПроверкаПеретаскивания",
        "0d644ff6-443b-4390-86fa-7f9105e42711",
        true,
    ),
    (
        "DragStart",
        "НачалоПеретаскивания",
        "6d4d6747-a823-4f61-ab31-a426572f2c6c",
        true,
    ),
    (
        "Drag",
        "Перетаскивание",
        "8ad48496-8d0b-4f6c-ae48-99d95227884b",
        true,
    ),
    (
        "Click",
        "Нажатие",
        "9874537f-454c-40ae-83e9-3b9cefbc6d08",
        true,
    ),
    (
        "DragEnd",
        "ОкончаниеПеретаскивания",
        "cb286ab3-3a1c-40d2-a232-6e64f624ccec",
        true,
    ),
];
const PAGES_EVENTS: &[ItemEvent] = &[(
    "OnCurrentPageChange",
    "ПриСменеСтраницы",
    "526c501f-ed3f-4db4-8731-fd0324707501",
    true,
)];

const TABLE_EVENTS: &[(&str, &str, &str)] = &[
    (
        "OnEditEnd",
        "ПриОкончанииРедактирования",
        "01d80ddd-dce5-4db3-beb5-f63c97cb05b9",
    ),
    (
        "DragCheck",
        "ПроверкаПеретаскивания",
        "0d644ff6-443b-4390-86fa-7f9105e42711",
    ),
    (
        "ValueChoice",
        "ВыборЗначения",
        "0d8cf5b0-55eb-4d1e-960a-22c160210945",
    ),
    ("Selection", "Выбор", "1282f000-23b6-4887-87f4-9e8e79db3d32"),
    (
        "BeforeAddRow",
        "ПередНачаломДобавления",
        "2391e7b8-7235-45d7-ab7e-6ff3dc086396",
    ),
    (
        "BeforeDeleteRow",
        "ПередУдалением",
        "2ccfdec5-583d-4eca-8319-e55de492665a",
    ),
    (
        "BeforeEditEnd",
        "ПередОкончаниемРедактирования",
        "4d88756d-bad4-4fde-92e1-c1f1402ac6b2",
    ),
    (
        "OnActivateRow",
        "ПриАктивизацииСтроки",
        "60edb81d-887b-478e-94ee-7fef2b13393d",
    ),
    (
        "DragStart",
        "НачалоПеретаскивания",
        "6d4d6747-a823-4f61-ab31-a426572f2c6c",
    ),
    (
        "OnActivateField",
        "ПриАктивизацииПоля",
        "6e973761-8683-47fa-a609-4e230950294d",
    ),
    (
        "BeforeExpand",
        "ПередРазворачиванием",
        "7c39b7bc-db0f-4410-9d98-8e5b7896995e",
    ),
    (
        "Drag",
        "Перетаскивание",
        "8ad48496-8d0b-4f6c-ae48-99d95227884b",
    ),
    (
        "ChoiceProcessing",
        "ОбработкаВыбора",
        "8bfdb5eb-62dc-4851-8a2c-e983526356bf",
    ),
    (
        "BeforeCollapse",
        "ПередСворачиванием",
        "a7a9dc42-29b6-4c5b-8980-6d0b87149bdd",
    ),
    (
        "BeforeRowChange",
        "ПередНачаломИзменения",
        "ab930362-ff94-4dcb-ad16-188805d23e3c",
    ),
    (
        "OnStartEdit",
        "ПриНачалеРедактирования",
        "b3c10170-c5ff-4cba-b537-679e1c872b45",
    ),
    (
        "DragEnd",
        "ОкончаниеПеретаскивания",
        "cb286ab3-3a1c-40d2-a232-6e64f624ccec",
    ),
    (
        "NewWriteProcessing",
        "ОбработкаЗаписиНового",
        "ce67decf-16b8-4d61-b347-4e6a063580dc",
    ),
    (
        "AfterDeleteRow",
        "ПослеУдаления",
        "de65638d-a806-4a76-bc10-f62bbc86e0e7",
    ),
    (
        "OnActivateCell",
        "ПриАктивизацииЯчейки",
        "f228b12f-d892-4925-b338-695617357b32",
    ),
    (
        "OnChange",
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
    ),
    (
        "RefreshRequestProcessing",
        "ОбработкаЗапросаОбновления",
        "ff33c4d6-a0db-4906-992e-37b3f44cd97a",
    ),
];

fn item_handlers(
    name: &str,
    kind: &ItemKind,
    described: Option<&Item>,
    actions: &[(String, String)],
) -> Result<String, QueryError> {
    let refuse = |event: &str| {
        unobserved(format!(
            "the handler of {event} of the item {name} the code set"
        ))
    };
    if *kind == ItemKind::Table {
        return table_handlers(name, described, actions);
    }
    let (tag, data, known) = match kind {
        ItemKind::InputField => ("field", "inputData", INPUT_EVENTS),
        ItemKind::LabelField => ("field", "textData", LABEL_FIELD_EVENTS),
        ItemKind::CheckBoxField => ("field", "checkData", FLAG_EVENTS),
        ItemKind::RadioButtonField => ("field", "radioData", FLAG_EVENTS),
        ItemKind::LabelDecoration => ("decoration", "textData", LABEL_EVENTS),
        ItemKind::PictureField => ("field", "imageData", PICTURE_FIELD_EVENTS),
        ItemKind::PictureDecoration => ("decoration", "pictureData", PICTURE_EVENTS),
        ItemKind::Pages => ("group", "pagesData", PAGES_EVENTS),
        ItemKind::Stub(k) if k == "HTMLDocumentField" => ("field", "htmlData", HTML_FIELD_EVENTS),
        ItemKind::Stub(k) if k == "CalendarField" => {
            ("field", "calendarData", CALENDAR_FIELD_EVENTS)
        }
        ItemKind::Stub(k) if k == "PeriodField" => ("field", "periodData", PERIOD_FIELD_EVENTS),
        ItemKind::Stub(k) if k == "TrackBarField" => ("field", "trackBarData", FLAG_EVENTS),
        ItemKind::Stub(k) if k == "ProgressBarField" => ("field", "progressBarData", FLAG_EVENTS),
        _ => {
            return match actions.first() {
                Some((event, _)) => Err(refuse(event)),
                None => Ok(String::new()),
            };
        }
    };
    let mut handlers: Vec<Option<&str>> = vec![None; known.len()];
    let given = described
        .into_iter()
        .flat_map(|d| &d.props.events)
        .chain(actions);
    for (event, handler) in given {
        let slot = known
            .iter()
            .zip(handlers.iter_mut())
            .find(|((en, ru, ..), _)| {
                crate::names::same(event, en) || crate::names::same(event, ru)
            });
        match slot {
            Some((_, h)) => *h = Some(handler.as_str()).filter(|h| !h.is_empty()),
            None => return Err(refuse(event)),
        }
    }
    let part = |of_data: bool| {
        let mut out = String::new();
        for ((_, _, id, own), h) in known.iter().zip(&handlers) {
            if *own == of_data
                && let Some(h) = h
            {
                write_action_event(&mut out, id, h);
            }
        }
        out
    };
    let mut out = format!("<lf:{tag}");
    if tag == "field" {
        out.push_str(" clearEvents=\"true\"");
    }
    out.push('>');
    out.push_str(&part(false));
    out.push_str(&format!("<lf:{data}"));
    if !matches!(
        data,
        "checkData" | "radioData" | "trackBarData" | "progressBarData"
    ) {
        out.push_str(" clearEvents=\"true\"");
    }
    match part(true) {
        p if p.is_empty() => out.push_str("/>"),
        p => out.push_str(&format!(">{p}</lf:{data}>")),
    }
    out.push_str(&format!("</lf:{tag}>"));
    Ok(out)
}

pub(crate) fn same_event(a: &str, b: &str) -> bool {
    let of_items = [
        INPUT_EVENTS,
        LABEL_FIELD_EVENTS,
        FLAG_EVENTS,
        LABEL_EVENTS,
        PICTURE_FIELD_EVENTS,
        HTML_FIELD_EVENTS,
        CALENDAR_FIELD_EVENTS,
        PERIOD_FIELD_EVENTS,
        PICTURE_EVENTS,
        PAGES_EVENTS,
    ]
    .into_iter()
    .flatten()
    .map(|(en, ru, ..)| (*en, *ru));
    let of_tables = TABLE_EVENTS.iter().map(|(en, ru, _)| (*en, *ru));
    let is = |name: &str, (en, ru): (&str, &str)| {
        crate::names::same(name, en) || crate::names::same(name, ru)
    };
    of_items.chain(of_tables).any(|e| is(a, e) && is(b, e))
}

fn table_handlers(
    name: &str,
    described: Option<&Item>,
    actions: &[(String, String)],
) -> Result<String, QueryError> {
    let mut handlers: std::collections::BTreeMap<&'static str, &str> = Default::default();
    for (event, handler) in described.into_iter().flat_map(|d| &d.props.events) {
        if handler.is_empty() {
            continue;
        }
        let id = super::elements::table_event_id(event).ok_or_else(|| {
            unobserved(format!(
                "the described event {event} of the table {name} with a handler the code set"
            ))
        })?;
        handlers.insert(id, handler);
    }
    for (event, action) in actions {
        let id = TABLE_EVENTS
            .iter()
            .find(|(en, ru, _)| crate::names::same(event, en) || crate::names::same(event, ru))
            .map(|(.., id)| *id)
            .ok_or_else(|| {
                unobserved(format!(
                    "the handler of {event} of the item {name} the code set"
                ))
            })?;
        if action.is_empty() {
            handlers.remove(id);
        } else {
            handlers.insert(id, action);
        }
    }
    let mut out = String::from("<lf:table clearEvents=\"true\">");
    for (id, handler) in handlers {
        write_action_event(&mut out, id, handler);
    }
    out.push_str("</lf:table>");
    Ok(out)
}

fn set_handlers(o: &Opened) -> Result<Vec<(i32, String)>, QueryError> {
    let Some(all) = items_of(o) else {
        return Ok(Vec::new());
    };
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    let mut out = Vec::new();
    for (id, name, kind) in &flat {
        if *kind == ItemKind::SpreadSheetDocumentField {
            continue;
        }
        let described = items_named(&o.spec_items, name);
        let actions = all.by_name(name).map(|i| i.actions()).unwrap_or_default();
        out.push((
            *id,
            if actions.is_empty() {
                String::new()
            } else {
                item_handlers(name, kind, described, &actions)?
            },
        ));
    }
    Ok(out)
}

fn handler_changes(o: &Opened, before: &[(i32, String)]) -> Result<String, QueryError> {
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    let mut out = String::new();
    for (id, now) in set_handlers(o)? {
        let was = before.iter().find(|(i, _)| *i == id).map(|(_, w)| w);
        if now.is_empty() || was == Some(&now) {
            continue;
        }
        if was.is_none_or(|w| w.is_empty())
            && let Some((_, name, kind)) = flat.iter().find(|(i, ..)| *i == id)
            && item_handlers(name, kind, items_named(&o.spec_items, name), &[])? == now
        {
            continue;
        }
        out.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{id}\">{now}</lf:elemcs>"
        ));
    }
    Ok(out)
}

fn items_named<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
    items.iter().find_map(|i| {
        if i.name == name {
            Some(i)
        } else {
            items_named(&i.children, name).or_else(|| items_named(&i.parts, name))
        }
    })
}

fn member_state(o: &Opened) -> Vec<String> {
    let Some(all) = items_of(o) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for it in all.all() {
        for (m, _) in it.described_members() {
            let v = it.property(m);
            let text = match &v {
                Some(Value::Bool(b)) => b.to_string(),
                Some(v) => bsl_stdlib::api::system_enum_names(v)
                    .map(|(_, n)| n.to_string())
                    .unwrap_or_else(|| "?".into()),
                None => String::new(),
            };
            out.push(format!("{}.{m}={text}", it.name()));
        }
    }
    out
}

fn other_actions(o: &Opened) -> Vec<(String, Vec<(String, String)>)> {
    let Some(all) = items_of(o) else {
        return Vec::new();
    };
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    all.all()
        .iter()
        .filter(|i| {
            !flat.iter().any(|(_, name, kind)| {
                name == i.name() && *kind != ItemKind::SpreadSheetDocumentField
            })
        })
        .map(|i| (i.name().to_string(), i.actions()))
        .collect()
}

pub(crate) fn title_of(ex: &mut Execution, v: &Value) -> Result<(String, bool), QueryError> {
    match v {
        Value::String(s) => Ok((s.to_string_lossy(), false)),
        _ => match bsl_stdlib::formatted_string_markup(v) {
            Some(m) => Ok((m.to_string(), true)),
            None => {
                let t = value_text(ex, v)?.unwrap_or_default();
                Err(unobserved(format!("a title that is not a string ({t})")))
            }
        },
    }
}

fn button_placed<'a>(items: &'a [Item], name: &str, in_bar: bool) -> Option<(&'a Item, bool)> {
    items.iter().find_map(|i| {
        if i.name == name {
            return Some((i, in_bar));
        }
        let inside = in_bar
            || matches!(
                i.kind,
                ItemKind::CommandBar
                    | ItemKind::AutoCommandBar
                    | ItemKind::ContextMenu
                    | ItemKind::Popup
            );
        button_placed(&i.children, name, inside).or_else(|| button_placed(&i.parts, name, inside))
    })
}

pub(crate) fn made_button(
    form: &crate::ServerForm,
    name: &str,
) -> Option<(bool, bool, Option<String>)> {
    let items = form.form.items();
    let all = items.as_object()?.as_any().downcast_ref::<ItemsObject>()?;
    let it = all.by_name(name)?;
    let hyperlink = it
        .property("Вид")
        .and_then(|v| bsl_stdlib::api::system_enum_names(&v))
        .is_some_and(|(_, n)| matches!(n, "Hyperlink" | "CommandBarHyperlink"));
    let command = match it.property("ИмяКоманды") {
        Some(Value::String(c)) if !c.is_empty() => Some(c.to_string_lossy()),
        _ => None,
    };
    Some((it.live_parent_class() == 2, hyperlink, command))
}

fn command_title(form: &crate::ServerForm, name: &str) -> Option<String> {
    let commands = form.form.prop("Команды")?;
    let command = commands
        .as_object()?
        .as_any()
        .downcast_ref::<crate::commands::FormCommands>()?
        .command(name)?;
    match command.prop("Заголовок") {
        Some(Value::String(t)) if !t.is_empty() => Some(t.to_string_lossy()),
        _ => Some(command.name().to_string()),
    }
}

pub(crate) fn header_title(form: &crate::ServerForm, name: &str) -> bool {
    form.form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
        .and_then(|all| all.by_name(name))
        .is_some_and(|i| i.header_title())
}

pub(crate) fn title_layout(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    flat: &[(i32, String, ItemKind)],
    before: &[(i32, &'static str, Value)],
    after: &[(i32, &'static str, Value)],
) -> Result<String, QueryError> {
    fn columns(items: &[Item], in_table: bool, out: &mut Vec<String>) {
        for i in items {
            if in_table {
                out.push(i.name.clone());
            }
            let t = in_table || i.kind == ItemKind::Table;
            columns(&i.children, t, out);
        }
    }
    let mut in_tables = Vec::new();
    columns(items, false, &mut in_tables);
    let mut out = String::new();
    for (id, name, kind) in flat {
        let link = |of: &[(i32, &'static str, Value)]| {
            of.iter()
                .find(|(i, p, _)| i == id && *p == "Гиперссылка")
                .map(|(_, _, v)| matches!(v, Value::Bool(true)))
        };
        if *kind == ItemKind::LabelDecoration
            && let Some(now) = link(after)
            && link(before) != Some(now)
        {
            let mut n = String::new();
            escape(name, &mut n);
            out.push_str(&format!(
                "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"{now}\"/></hlfl:item>"
            ));
        }
        let title = after.iter().find(|(i, p, _)| i == id && *p == "Заголовок");
        let Some((_, _, v)) = title.filter(|_| *kind != ItemKind::PictureDecoration) else {
            continue;
        };
        let old = before
            .iter()
            .find(|(i, p, _)| i == id && *p == "Заголовок")
            .map(|(_, _, v)| v);
        if let Some(o) = old
            && title_of(ex, o)? == title_of(ex, v)?
        {
            continue;
        }
        let (mut t, formatted) = title_of(ex, v)?;
        let mut n = String::new();
        escape(name, &mut n);
        let column = in_tables.iter().any(|c| c == name);
        let (item, ty, attrs) = match kind {
            _ if column
                && matches!(
                    kind,
                    ItemKind::InputField | ItemKind::LabelField | ItemKind::CheckBoxField
                ) =>
            {
                (n.clone(), "hlfl:TableColumn", "")
            }
            ItemKind::InputField
            | ItemKind::LabelField
            | ItemKind::RadioButtonField
            | ItemKind::CheckBoxField
                if items_named(items, name).is_some_and(|i| {
                    matches!(
                        i.props.title_location,
                        Some(form_model::TitleLocation::None)
                    )
                }) =>
            {
                continue;
            }
            ItemKind::InputField
            | ItemKind::LabelField
            | ItemKind::RadioButtonField
            | ItemKind::CheckBoxField => (format!("{n}#title"), "hlfl:Label", ""),
            _ if !formatted && matches!(opening_tag(kind), Some(("lf:field", _))) => {
                (format!("{n}#title"), "hlfl:Label", "")
            }
            ItemKind::LabelDecoration if formatted => {
                (n.clone(), "hlfl:Label", " formatted=\"true\"")
            }
            ItemKind::LabelDecoration => (n.clone(), "hlfl:Label", ""),
            ItemKind::Button => {
                let described = button_placed(items, name, false);
                let (in_bar, hyperlink, command) = match described {
                    Some((b, in_bar)) => (
                        in_bar,
                        b.props.button_type.as_deref() == Some("Hyperlink"),
                        b.props
                            .command_name
                            .as_deref()
                            .and_then(|c| c.strip_prefix("Form.Command."))
                            .map(str::to_string),
                    ),
                    None => made_button(form, name).ok_or_else(|| {
                        unobserved(format!(
                            "the layout of the title of the button {name} the form does not have"
                        ))
                    })?,
                };
                if t.is_empty() {
                    t = command
                        .and_then(|c| command_title(form, &c))
                        .ok_or_else(|| {
                            unobserved(format!(
                                "the emptied title of the button {name} of a command not of the form"
                            ))
                        })?;
                }
                if in_bar {
                    (n.clone(), "hlfl:Command", "")
                } else if hyperlink {
                    (format!("{n}#text"), "hlfl:Label", "")
                } else {
                    (n.clone(), "hlfl:Button", "")
                }
            }
            ItemKind::Page if !formatted => (n.clone(), "hlfl:Page", ""),
            ItemKind::Popup if !formatted => (n.clone(), "hlfl:Submenu", ""),
            ItemKind::ColumnGroup if !header_title(form, name) => continue,
            ItemKind::ColumnGroup if !formatted => (n.clone(), "hlfl:TableColumnsGroup", ""),
            ItemKind::UsualGroup => continue,
            _ => {
                return Err(unobserved(format!(
                    "the layout of the title of the item {name} of the kind {kind:?}"
                )));
            }
        };
        out.push_str(&format!(
            "<hlfl:item name=\"{item}\"><hlfl:elem xsi:type=\"{ty}\"{attrs}><hlfl:e>"
        ));
        leaf(&mut out, "hlfl:title", &[], &t);
        out.push_str("</hlfl:e></hlfl:elem></hlfl:item>");
    }
    Ok(out)
}

pub(crate) fn opening_member_changes(
    form: &crate::ServerForm,
    items: &[Item],
    commands: &[form_model::Command],
) -> Result<(String, String), QueryError> {
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(Default::default());
    };
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let name_of = |v: &Value| bsl_stdlib::api::system_enum_names(v).map(|(_, n)| n);
    let (mut elchs, mut pre) = (String::new(), String::new());
    for (id, name, kind) in &flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let refuse = |what: &str| {
            unobserved(format!(
                "{what} of the item {name} the opening code changed"
            ))
        };
        let mut changed: Vec<(&'static str, Value, Value)> = Vec::new();
        for (member, before) in it.described_members() {
            let Some(now) = it.property(member) else {
                continue;
            };
            if !bsl_vm::ops::equal(before, &now) {
                changed.push((member, before.clone(), now));
            }
        }
        if changed.is_empty() {
            continue;
        }
        let enum_of = |v: &Value| name_of(v).ok_or_else(|| refuse("a value"));
        match kind {
            ItemKind::Button => {
                let get = |m: &str| changed.iter().find(|(x, _, _)| *x == m);
                let mut repres = None;
                let mut location = None;
                for (m, before, now) in &changed {
                    match *m {
                        "Отображение" => {
                            let n = enum_of(now)?;
                            elchs.push_str(&format!("<lf:elemcs type=\"3\" id=\"{id}\"><lf:button repres=\"{n}\"/></lf:elemcs>"));
                            repres = Some((enum_of(before)?, n));
                        }
                        "ПоложениеВКоманднойПанели" => {
                            let n = enum_of(now)?;
                            elchs.push_str(&format!(
                                "<lf:elemcs type=\"3\" id=\"{id}\"><lf:button locationInCommandBar=\"{n}\"/></lf:elemcs>"
                            ));
                            location = Some(n);
                        }
                        "ТолькоВоВсехДействиях" if get("ПоложениеВКоманднойПанели").is_some() =>
                            {}
                        other => return Err(refuse(other)),
                    }
                }
                let described = items_named(items, name);
                let usual = described
                    .is_some_and(|i| i.props.button_type.as_deref() == Some("UsualButton"));
                let mut n = String::new();
                escape(name, &mut n);
                if usual {
                    if location.is_some() {
                        return Err(refuse("the place of a usual button"));
                    }
                    match repres {
                        Some((_, "PictureAndText")) => pre.push_str(&format!(
                            "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Button\" representation=\"PictureAndText\"/></hlfl:item>"
                        )),
                        Some((_, "Picture")) => {
                            let title = button_title(&it, described, commands).ok_or_else(|| refuse("the title"))?;
                            pre.push_str(&format!(
                                "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Button\" representation=\"Picture\"><hlfl:pictTitle>"
                            ));
                            escape(&title, &mut pre);
                            pre.push_str("</hlfl:pictTitle><hlfl:e><hlfl:title/></hlfl:e></hlfl:elem></hlfl:item>");
                        }
                        _ => return Err(refuse("the layout of the representation")),
                    }
                } else {
                    let pictured = button_pictured(&it, described, commands);
                    let shown = |r: &str| -> Result<&'static str, QueryError> {
                        match (r, pictured) {
                            ("Auto", Some(false)) => Ok("Text"),
                            ("Auto", Some(true)) => Ok("Picture"),
                            ("Auto", None) => Ok("?"),
                            ("Text", _) => Ok("Text"),
                            ("Picture", _) => Ok("Picture"),
                            ("PictureAndText", _) => Ok("TextPicture"),
                            _ => Err(refuse("the representation")),
                        }
                    };
                    let repres_changed = match repres {
                        Some((b, a)) => {
                            let (b, a) = (shown(b)?, shown(a)?);
                            if a == "?" || (b == "?" && a == "Picture") {
                                return Err(refuse(
                                    "the representation of a button with a picture",
                                ));
                            }
                            (b != a).then_some(a)
                        }
                        None => None,
                    };
                    match (location, repres_changed) {
                        (None, None) => {}
                        (None, Some(r)) => pre.push_str(&format!(
                            "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Command\" repres=\"{r}\"/></hlfl:item>"
                        )),
                        (Some(l), r) => {
                            let (important, shown_place) = match l {
                                "InAdditionalSubmenu" => ("false", "InAdditionalSubmenu"),
                                "InCommandBar" | "InCommandBarAndInAdditionalSubmenu" => ("true", "InCommandBar"),
                                _ => return Err(refuse("the layout of the place")),
                            };
                            pre.push_str(&format!(
                                "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Command\" important=\"{important}\""
                            ));
                            if let Some(r) = r {
                                pre.push_str(&format!(" repres=\"{r}\""));
                            }
                            pre.push_str(&format!(" locationInCommandBar=\"{shown_place}\"/></hlfl:item>"));
                        }
                    }
                }
            }
            ItemKind::Popup => {
                for (m, _, now) in &changed {
                    match *m {
                        "Отображение" => elchs.push_str(&format!(
                            "<lf:elemcs type=\"3\" id=\"{id}\"><lf:group><lf:subMenuData repres=\"{}\"/></lf:group></lf:elemcs>",
                            enum_of(now)?
                        )),
                        other => return Err(refuse(other)),
                    }
                }
            }
            ItemKind::UsualGroup => {
                for (m, _, now) in &changed {
                    let attr = match *m {
                        "ГоризонтальныйИнтервал" => "horizontalSpacing",
                        "ВертикальныйИнтервал" => "verticalSpacing",
                        "Отображение" => "repres",
                        "Группировка" => "grouping",
                        "ОтображатьЗаголовок" => "showTitle",
                        other => return Err(refuse(other)),
                    };
                    let v = match now {
                        Value::Bool(b) => b.to_string(),
                        v => enum_of(v)?.to_string(),
                    };
                    elchs.push_str(&format!(
                        "<lf:elemcs type=\"3\" id=\"{id}\"><lf:group><lf:usualData {attr}=\"{v}\"/></lf:group></lf:elemcs>"
                    ));
                }
            }
            _ => return Err(refuse("a member")),
        }
    }
    Ok((elchs, pre))
}

pub(crate) fn collapse_changes(form: &crate::ServerForm, items: &[Item]) -> String {
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return String::new();
    };
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    flat.iter()
        .filter(|(_, _, kind)| *kind == ItemKind::UsualGroup)
        .filter_map(|(id, name, _)| Some((id, all.by_name(name)?.take_collapse_change()?)))
        .map(|(id, collapsed)| {
            format!(
                "<lf:elemcs type=\"3\" id=\"{id}\"><lf:group><lf:usualData collapsed=\"{collapsed}\"/></lf:group></lf:elemcs>"
            )
        })
        .collect()
}

fn row_filter_of(ex: &mut Execution, props: Node) -> Result<Option<Value>, QueryError> {
    let of = |p: Node, name: &str| -> Option<String> { child(p, name).map(text_of) };
    let Some(val) = props
        .children()
        .filter(|p| p.is_element() && p.tag_name().name() == "prop")
        .find(|p| of(*p, "id").as_deref() == Some("13"))
        .and_then(|p| child(p, "val"))
    else {
        return Ok(None);
    };
    let xsi = "http://www.w3.org/2001/XMLSchema-instance";
    if val.attribute((xsi, "nil")) == Some("true") {
        return Ok(Some(Value::Undefined));
    }
    match val.attribute((xsi, "type")) {
        Some(t) if t.ends_with(":FixedStructure") => {
            read_xdto_node(ex, val, t, "the filter of the rows of a table").map(Some)
        }
        t => Err(unobserved(format!(
            "the filter of the rows of a table of the type {}",
            t.unwrap_or("not given")
        ))),
    }
}

pub(crate) fn row_filter_changes(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    prefixes: super::query::Prefixes,
) -> Result<String, QueryError> {
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(String::new());
    };
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let mut out = String::new();
    for (id, name, _) in flat.iter().filter(|(_, _, kind)| *kind == ItemKind::Table) {
        let Some(v) = all.by_name(name).and_then(|t| t.take_row_filter_change()) else {
            continue;
        };
        let val = if matches!(v, Value::Undefined) {
            "<lf:val xsi:nil=\"true\"/>".to_string()
        } else {
            let mut xml = String::new();
            super::query::write_platform_value(&mut xml, ex, &v, prefixes, 7)?;
            match xml.strip_prefix("<uo:v") {
                Some(rest) => match rest.strip_suffix("</uo:v>") {
                    Some(body) => format!("<lf:val{body}</lf:val>"),
                    None => format!("<lf:val{rest}"),
                },
                None => return Err(unobserved(format!("the XDTO of a filter of rows: {xml}"))),
            }
        };
        out.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{id}\"><lf:table><lf:addProps><lf:prop><lf:id>13</lf:id>{val}</lf:prop>\
</lf:addProps></lf:table></lf:elemcs>"
        ));
    }
    Ok(out)
}

pub(crate) const COLLAPSE_CHANGED: &str = " clpschg=\"true\"";

fn with_collapse_changed(t: &str) -> String {
    let mut t = t.to_string();
    if t.contains(COLLAPSE_CHANGED) {
        return t;
    }
    if let Some(at) = t
        .find("<m ")
        .or_else(|| t.find("<m/"))
        .or_else(|| t.find("<m>"))
        && let Some(end) = t[at..].find('>').map(|e| at + e)
    {
        let close = if t[..end].ends_with('/') {
            end - 1
        } else {
            end
        };
        let place = t[at..close].find(" rrvm=").map_or(close, |p| at + p);
        t.insert_str(place, COLLAPSE_CHANGED);
    }
    t
}

fn button_title(
    it: &crate::items::ItemObject,
    described: Option<&Item>,
    commands: &[form_model::Command],
) -> Option<String> {
    if let Some(Value::String(t)) = it.property("Заголовок")
        && !t.is_empty()
    {
        return Some(t.to_string_lossy());
    }
    let command = described?
        .props
        .command_name
        .as_deref()?
        .strip_prefix("Form.Command.")?;
    let c = commands.iter().find(|c| c.name == command)?;
    Some(
        c.title
            .as_ref()
            .and_then(|t| t.any())
            .filter(|t| !t.is_empty())
            .unwrap_or(&c.name)
            .to_string(),
    )
}

fn button_pictured(
    it: &crate::items::ItemObject,
    described: Option<&Item>,
    commands: &[form_model::Command],
) -> Option<bool> {
    let _ = it;
    let d = described?;
    if d.props.picture.is_some() {
        return Some(true);
    }
    let command = d
        .props
        .command_name
        .as_deref()?
        .strip_prefix("Form.Command.")?;
    let c = commands.iter().find(|c| c.name == command)?;
    Some(c.picture.is_some())
}
