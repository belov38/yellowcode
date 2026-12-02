use crate::bind::{arg_str, with_other};
use crate::collections::{ctor_not_implemented, method_name, not_implemented};
use crate::enums::type_by_id;
use bsl_lib::xml::{XmlEvent, XmlReader};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    TypeIdx, TypeImpl, Value,
};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const XSL_NS: &str = "http://www.w3.org/1999/XSL/Transform";
const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

#[allow(
    clippy::panic,
    reason = "the embedded catalog has the type XSLTransform"
)]
fn xsl_type() -> TypeIdx {
    static T: OnceLock<TypeIdx> = OnceLock::new();
    *T.get_or_init(|| {
        type_by_id("XSLTransform").unwrap_or_else(|| panic!("catalog type XSLTransform"))
    })
}

const ALIAS_LOAD: MemberId = MemberId(u32::MAX - 10);
const ALIAS_NODE: MemberId = MemberId(u32::MAX - 11);
const ALIAS_FILE: MemberId = MemberId(u32::MAX - 12);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Sheet {
    version: Option<String>,
    encoding: Option<String>,
    standalone: Option<String>,
    omit_declaration: bool,
    indent_no: bool,
    drop_elements: Vec<(String, String)>,
    drop_attributes: Vec<(String, String)>,
}

fn refuse(member: &str, what: &str) -> HostError {
    HostError::not_implemented("ПреобразованиеXSL", &format!("{member}: {what}"))
}

fn is_space_only(s: &str) -> bool {
    s.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

fn no_spaces(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\r'))
        .collect()
}

fn is_ncname(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

const IDENTITY: [&str; 2] = ["node()|@*", "@*|node()"];

fn read_error(m: &str, e: &bsl_lib::xml::XmlError) -> HostError {
    refuse(
        m,
        &format!("ошибка разбора [{},{}] «{}»", e.line, e.col, e.message),
    )
}

fn normalize_line_ends(text: String) -> String {
    if !text.contains('\r') {
        return text;
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn next_markup(r: &mut XmlReader) -> CallResult<Option<XmlEvent>> {
    loop {
        match r
            .next()
            .map_err(|e| read_error("ЗагрузитьТаблицуСтилейXSLИзСтроки", &e))?
        {
            Some(XmlEvent::Whitespace(_) | XmlEvent::Comment(_) | XmlEvent::Pi { .. }) => {}
            Some(XmlEvent::Declaration { .. }) => {}
            Some(XmlEvent::Text(t)) if is_space_only(&t) => {}
            other => return Ok(other),
        }
    }
}

fn compile(ex: &mut Execution, text: String) -> CallResult<Sheet> {
    const M: &str = "ЗагрузитьТаблицуСтилейXSLИзСтроки";
    ex.charge(text.len() as u64 / 16 + 1)?;
    let mut r = XmlReader::new(normalize_line_ends(text));
    let mut sheet = Sheet::default();
    let mut identity = false;
    match next_markup(&mut r)? {
        Some(XmlEvent::Start {
            ns,
            local,
            attrs,
            empty,
            ..
        }) if ns == XSL_NS && (local == "stylesheet" || local == "transform") => {
            for a in &attrs {
                if a.ns == XMLNS_NS || a.qname == "xmlns" {
                    continue;
                }
                if a.ns.is_empty() && a.local == "version" && a.value == "1.0" {
                    continue;
                }
                return Err(refuse(M, &format!("атрибут {} таблицы стилей", a.qname)).into());
            }
            if empty {
                return Err(refuse(M, "таблица стилей без шаблонов").into());
            }
        }
        Some(XmlEvent::Doctype(_)) => return Err(refuse(M, "DOCTYPE таблицы стилей").into()),
        _ => return Err(refuse(M, "корень не xsl:stylesheet").into()),
    }
    loop {
        let event = next_markup(&mut r)?;
        match event {
            Some(XmlEvent::End { .. }) => break,
            Some(XmlEvent::Start {
                ns, local, attrs, ..
            }) if ns == XSL_NS && local == "output" => {
                for a in &attrs {
                    if !a.ns.is_empty() {
                        return Err(refuse(M, &format!("атрибут {} xsl:output", a.qname)).into());
                    }
                    match (a.local.as_str(), a.value.as_str()) {
                        ("method", "xml") => {}
                        ("encoding", v) if v.eq_ignore_ascii_case("utf-8") => {
                            sheet.encoding = Some(v.to_string())
                        }
                        ("version", v) => sheet.version = Some(v.to_string()),
                        ("standalone", v @ ("yes" | "no")) => {
                            sheet.standalone = Some(v.to_string())
                        }
                        ("omit-xml-declaration", "yes") => sheet.omit_declaration = true,
                        ("omit-xml-declaration", "no") => sheet.omit_declaration = false,
                        ("indent", "no") => sheet.indent_no = true,
                        _ => {
                            return Err(refuse(
                                M,
                                &format!("xsl:output {}=\"{}\"", a.local, a.value),
                            )
                            .into());
                        }
                    }
                }
                expect_end(&mut r, M, "xsl:output с содержимым")?;
            }
            Some(XmlEvent::Start {
                ns,
                local,
                attrs,
                empty,
                ..
            }) if ns == XSL_NS && local == "template" => {
                let mut matched = None;
                for a in &attrs {
                    if a.ns.is_empty() && a.local == "match" {
                        matched = Some(a.value.clone());
                    } else {
                        return Err(refuse(M, &format!("атрибут {} xsl:template", a.qname)).into());
                    }
                }
                let Some(pattern) = matched else {
                    return Err(refuse(M, "xsl:template без match").into());
                };
                if IDENTITY.contains(&no_spaces(&pattern).as_str()) {
                    if empty {
                        return Err(refuse(M, "пустой шаблон node()|@*").into());
                    }
                    identity_body(&mut r, M)?;
                    identity = true;
                    continue;
                }
                let (attribute, qname) = match pattern.trim().strip_prefix('@') {
                    Some(rest) => (true, rest.to_string()),
                    None => (false, pattern.trim().to_string()),
                };
                let (prefix, name) = qname.split_once(':').unwrap_or(("", qname.as_str()));
                if !is_ncname(name) || (!prefix.is_empty() && !is_ncname(prefix)) {
                    return Err(refuse(M, &format!("образец «{pattern}»")).into());
                }
                let uri = if prefix.is_empty() {
                    String::new()
                } else {
                    match r.lookup_namespace(prefix) {
                        Some(uri) => uri.to_string(),
                        None => {
                            return Err(refuse(M, &format!("префикс образца «{pattern}»")).into());
                        }
                    }
                };
                expect_end(&mut r, M, "шаблон по имени с содержимым")?;
                let target = (uri, name.to_string());
                if attribute {
                    sheet.drop_attributes.push(target);
                } else {
                    sheet.drop_elements.push(target);
                }
            }
            Some(XmlEvent::Start { qname, .. }) => {
                return Err(refuse(M, &format!("элемент {qname}")).into());
            }
            Some(XmlEvent::Text(_) | XmlEvent::CData(_)) => {
                return Err(refuse(M, "текст в таблице стилей").into());
            }
            _ => return Err(refuse(M, "конец таблицы стилей").into()),
        }
    }
    if next_markup(&mut r)?.is_some() {
        return Err(refuse(M, "содержимое после таблицы стилей").into());
    }
    if !identity {
        return Err(refuse(M, "без шаблона node()|@*").into());
    }
    Ok(sheet)
}

fn expect_end(r: &mut XmlReader, m: &str, what: &str) -> CallResult<()> {
    match next_markup(r)? {
        Some(XmlEvent::End { .. }) => Ok(()),
        _ => Err(refuse(m, what).into()),
    }
}

fn identity_body(r: &mut XmlReader, m: &str) -> CallResult<()> {
    const WHAT: &str = "тело шаблона node()|@*";
    match next_markup(r)? {
        Some(XmlEvent::Start {
            ns,
            local,
            attrs,
            empty: false,
            ..
        }) if ns == XSL_NS && local == "copy" && attrs.is_empty() => {}
        _ => return Err(refuse(m, WHAT).into()),
    }
    match next_markup(r)? {
        Some(XmlEvent::Start {
            ns, local, attrs, ..
        }) if ns == XSL_NS
            && local == "apply-templates"
            && attrs.len() == 1
            && attrs[0].ns.is_empty()
            && attrs[0].local == "select"
            && IDENTITY.contains(&no_spaces(&attrs[0].value).as_str()) => {}
        _ => return Err(refuse(m, WHAT).into()),
    }
    for _ in 0..3 {
        expect_end(r, m, WHAT)?;
    }
    Ok(())
}

fn escape_text(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
}

fn escape_attribute(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
}

enum Top {
    Comment(String),
    Other(String),
}

fn transform(ex: &mut Execution, sheet: &Sheet, text: String) -> CallResult<String> {
    const M: &str = "ПреобразоватьИзСтроки";
    let len = text.len() as u64;
    ex.charge(len / 8 + 1)?;
    ex.reserve(len.saturating_mul(8).saturating_add(4096))?;
    let mut r = XmlReader::new(normalize_line_ends(text));
    let mut top: Vec<Top> = Vec::new();
    let mut out = String::new();
    let mut open: Vec<(String, bool)> = Vec::new();
    let mut scopes: Vec<Vec<(String, String)>> = Vec::new();
    let mut skip = 0usize;
    while let Some(event) = r.next().map_err(|e| read_error(M, &e))? {
        if skip > 0 {
            match event {
                XmlEvent::Start { .. } => skip += 1,
                XmlEvent::End { .. } => skip -= 1,
                _ => {}
            }
            continue;
        }
        match event {
            XmlEvent::Declaration { .. } => {}
            XmlEvent::Doctype(d) => {
                if d.contains('[') {
                    return Err(refuse(M, "DOCTYPE с внутренним подмножеством").into());
                }
            }
            XmlEvent::Start {
                qname,
                prefix: _,
                local,
                ns,
                attrs,
                ..
            } => {
                if sheet
                    .drop_elements
                    .iter()
                    .any(|(u, l)| *u == ns && *l == local)
                {
                    skip = 1;
                    continue;
                }
                close_start(&mut out, &mut open);
                out.push('<');
                out.push_str(&qname);
                let mut declared = Vec::new();
                for a in attrs
                    .iter()
                    .filter(|a| a.ns == XMLNS_NS || a.qname == "xmlns")
                {
                    let prefix = if a.qname == "xmlns" {
                        ""
                    } else {
                        a.local.as_str()
                    };
                    let known = scopes
                        .iter()
                        .rev()
                        .flat_map(|s| s.iter())
                        .find(|(p, _)| p == prefix)
                        .is_some_and(|(_, u)| *u == a.value);
                    if known {
                        continue;
                    }
                    out.push(' ');
                    out.push_str(&a.qname);
                    out.push_str("=\"");
                    escape_attribute(&mut out, &a.value);
                    out.push('"');
                    declared.push((prefix.to_string(), a.value.clone()));
                }
                for a in attrs
                    .iter()
                    .filter(|a| a.ns != XMLNS_NS && a.qname != "xmlns")
                {
                    if sheet
                        .drop_attributes
                        .iter()
                        .any(|(u, l)| *u == a.ns && *l == a.local)
                    {
                        continue;
                    }
                    out.push(' ');
                    out.push_str(&a.qname);
                    out.push_str("=\"");
                    escape_attribute(&mut out, &a.value);
                    out.push('"');
                }
                scopes.push(declared);
                open.push((qname, true));
            }
            XmlEvent::End { .. } => {
                let Some((qname, unopened)) = open.pop() else {
                    return Err(refuse(M, "конец без начала").into());
                };
                scopes.pop();
                if unopened {
                    out.push_str("/>");
                } else {
                    out.push_str("</");
                    out.push_str(&qname);
                    out.push('>');
                }
                if open.is_empty() {
                    top.push(Top::Other(std::mem::take(&mut out)));
                }
            }
            XmlEvent::Text(t) | XmlEvent::Whitespace(t) | XmlEvent::CData(t) => {
                if open.is_empty() {
                    continue;
                }
                close_start(&mut out, &mut open);
                escape_text(&mut out, &t);
            }
            XmlEvent::Comment(c) => {
                if open.is_empty() {
                    top.push(Top::Comment(format!("<!--{c}-->")));
                } else {
                    close_start(&mut out, &mut open);
                    out.push_str("<!--");
                    out.push_str(&c);
                    out.push_str("-->");
                }
            }
            XmlEvent::Pi { target, data } => {
                let pi = if data.is_empty() {
                    format!("<?{target}?>")
                } else {
                    format!("<?{target} {data}?>")
                };
                if open.is_empty() {
                    top.push(Top::Other(pi));
                } else {
                    close_start(&mut out, &mut open);
                    out.push_str(&pi);
                }
            }
        }
        ex.charge(1)?;
    }
    if top.is_empty() {
        return Ok(String::new());
    }
    let mut result = String::new();
    if !sheet.omit_declaration {
        result.push_str("<?xml version=\"");
        result.push_str(sheet.version.as_deref().unwrap_or("1.0"));
        result.push('"');
        if let Some(e) = &sheet.encoding {
            result.push_str(" encoding=\"");
            result.push_str(e);
            result.push('"');
        }
        if let Some(s) = &sheet.standalone {
            result.push_str(" standalone=\"");
            result.push_str(s);
            result.push('"');
        }
        result.push_str("?>\n");
    }
    let n = top.len();
    for (i, node) in top.into_iter().enumerate() {
        match node {
            Top::Comment(c) => {
                result.push_str(&c);
                if !sheet.indent_no && i + 1 < n {
                    result.push('\n');
                }
            }
            Top::Other(s) => result.push_str(&s),
        }
    }
    if !sheet.indent_no {
        result.push('\n');
    }
    Ok(result)
}

fn close_start(out: &mut String, open: &mut [(String, bool)]) {
    if let Some((_, unopened)) = open.last_mut()
        && *unopened
    {
        out.push('>');
        *unopened = false;
    }
}

struct XslTransform {
    sheet: RefCell<Option<Sheet>>,
}

impl XslTransform {
    fn load(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let text = arg_str(ex, args.first())?.to_string_lossy();
        let sheet = compile(ex, text)?;
        *self.sheet.borrow_mut() = Some(sheet);
        Ok(Value::Undefined)
    }
}

impl HostObject for XslTransform {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(xsl_type())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(xsl_type(), m).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(not_implemented(xsl_type(), m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match m {
            ALIAS_LOAD => return self.load(ex, args),
            ALIAS_NODE => {
                return Err(
                    HostError::not_implemented("ПреобразованиеXSL", "ЗагрузитьИзУзла").into(),
                );
            }
            ALIAS_FILE => {
                return Err(
                    HostError::not_implemented("ПреобразованиеXSL", "ЗагрузитьИзФайла").into(),
                );
            }
            _ => {}
        }
        let t = xsl_type();
        match method_name(t, m) {
            Some("LoadXSLStylesheetFromString") => self.load(ex, args),
            Some("Clear") => {
                *self.sheet.borrow_mut() = None;
                Ok(Value::Undefined)
            }
            Some("TransformFromString") => {
                if args.get(1).is_some_and(|a| !matches!(a, Arg::Omitted)) {
                    return Err(HostError::not_implemented(
                        "ПреобразованиеXSL",
                        "ПреобразоватьИзСтроки: в ЗаписьXML",
                    )
                    .into());
                }
                let text = arg_str(ex, args.first())?.to_string_lossy();
                let Some(sheet) = self.sheet.borrow().clone() else {
                    return Err(with_other(
                        HostError::key("bsl:IDS_RTE_CONTEXTCALL")
                            .with_arg("ПреобразоватьИзСтроки")
                            .raw(),
                        false,
                    )
                    .into());
                };
                let result = transform(ex, &sheet, text)?;
                Ok(Value::String(bsl_prim::Str::from(result.as_str())))
            }
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        match bsl_prim::fold_name(name).as_str() {
            "загрузитьизстроки" => Some(ALIAS_LOAD),
            "загрузитьизузла" => Some(ALIAS_NODE),
            "загрузитьизфайла" => Some(ALIAS_FILE),
            _ => None,
        }
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match m {
            ALIAS_LOAD | ALIAS_NODE | ALIAS_FILE => Some(MemberKind::Method {
                is_function: false,
                min_args: 1,
                max_args: Some(1),
            }),
            _ => None,
        }
    }
}

fn ctor(_ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(ctor_not_implemented(xsl_type()).into());
    }
    Ok(Value::Object(Rc::new(XslTransform {
        sheet: RefCell::new(None),
    })))
}

pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        xsl_type(),
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
}
