use bsl_vm::{Category, CategorySet, ErrorInfo, Execution, Value};
use platform_catalog::messages::Lang;

const RUNTIME: &str = "8d366056-4d5a-4d88-a207-0ae535b7d28e";
const EXCEPTION: &str = "f08d92f8-9eb2-4e19-9dd9-977d907cec2d";
const RUNTIME_HELPER: &str = "0e0832cd-62d9-46f9-8635-3173f9cf7bba";
const EXCEPTION_HELPER: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";
const CORE: &str = "http://v8.1c.ru/8.1/data/core";
const BSL: &str = "http://v8.1c.ru/8.2/bsl";
const BASE: &str = "f6f167a0-dcc9-49ad-8f8e-2c9d9904e4fe";
const NIL: &str = "00000000-0000-0000-0000-000000000000";

const REASONS: [(&str, u32); 10] = [
    ("bsl:IDS_RTE_CONVERT_2NUMERIC", 3),
    ("bsl:IDS_RTE_CONVERT_2DATE", 5),
    ("bsl:IDS_RTE_ZERODIV", 8),
    ("bsl:IDS_RTE_INDEX_OFFBOUND", 11),
    ("bsl:IDS_RTE_VALPROP_NOTFOUND", 14),
    ("bsl:IDS_RTE_VALMETHOD_NOTFOUND", 15),
    ("bsl:IDS_RTE_NOTOBJECT", 25),
    ("bsl:IDS_RTE_CONTEXTSETPROPVAL", 27),
    ("bsl:IDS_RTE_CONTEXTCALL", 28),
    ("bsl:IDS_RTE_TYPENOTDEFINED", 29),
];
const RAISED: u32 = 36;

const BITS: [(Category, u32); 4] = [
    (Category::ScriptRuntimeError, 5),
    (Category::ScriptUseError, 6),
    (Category::ExceptionRaisedFromScript, 7),
    (Category::ConfigurationError, 21),
];
const WIDTH: u32 = 26;

pub struct Place<'a> {
    pub origin: &'a str,
    pub sysver: &'a str,
    pub lang: Lang,
    pub module_id: &'a dyn Fn(&str) -> Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ns {
    Bsl,
    Core,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Runtime,
    Base,
}

enum Field {
    Text(String),
    Number(u32),
}

struct Element {
    name: &'static str,
    ns: Ns,
    class: Option<Class>,
    attributes: Vec<(&'static str, Field)>,
    children: Vec<Element>,
    text: String,
}

impl Element {
    fn text(ns: Ns, name: &'static str, text: impl Into<String>) -> Element {
        Element {
            name,
            ns,
            class: None,
            attributes: Vec::new(),
            children: Vec::new(),
            text: text.into(),
        }
    }

    fn exception(name: &'static str, class: Class, clsid: &str) -> Element {
        Element {
            class: Some(class),
            attributes: vec![("clsid", Field::Text(clsid.to_owned()))],
            ..Element::text(Ns::Core, name, "")
        }
    }
}

pub fn answer(info: &ErrorInfo, place: &Place<'_>) -> Result<String, String> {
    plain(info)?;
    let e = runtime("exception", info, place, true)?;
    let mut body = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><?xml-stylesheet type=\"text/xsl\" \
href=\"{}//e1csys/vrscore/exception.xslt?sysver={}\"?><exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:d1p1=\"http://v8.1c.ru/8.2/bsl\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"",
        attr(place.origin),
        attr(place.sysver)
    );
    content(&e, ANSWER, true, &mut body);
    body.push_str("</exception>");
    Ok(body)
}

pub fn value(info: &ErrorInfo, place: &Place<'_>) -> String {
    let e = of_value(info, place);
    let mut out = format!(
        "<lfexc:exception xmlns:{}=\"http://v8.1c.ru/8.2/bsl\"",
        VALUE.bsl
    );
    content(&e, VALUE, true, &mut out);
    out.push_str("</lfexc:exception>");
    out
}

pub fn value_in_call(ex: &mut Execution, info: &ErrorInfo) -> String {
    let app = crate::session::call_ctx(ex).and_then(|c| c.query.app());
    value(
        info,
        &Place {
            origin: "",
            sysver: "",
            lang: ex.lang(),
            module_id: &|m| app.as_ref().and_then(|a| a.module_id(m)),
        },
    )
}

pub fn json(info: &ErrorInfo, place: &Place<'_>) -> String {
    let e = of_value(info, place);
    let mut out = String::from("{");
    member(&e, &mut out);
    out.push('}');
    out
}

fn of_value(info: &ErrorInfo, place: &Place<'_>) -> Element {
    match plain(info).and_then(|()| runtime("exception", info, place, false)) {
        Ok(e) => e,
        Err(why) => {
            eprintln!("yellowcode: an error info written with its texts alone: {why}");
            texts("exception", info)
        }
    }
}

fn texts(name: &'static str, info: &ErrorInfo) -> Element {
    let shown = |s: String| -> String {
        s.chars()
            .map(|c| match c {
                '\t' | '\n' | '\r' => c,
                c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => ' ',
                c => c,
            })
            .collect()
    };
    let mut e = Element::exception(name, Class::Base, BASE);
    e.children.push(Element::text(
        Ns::Core,
        "descr",
        shown(info.description.to_string_lossy()),
    ));
    if let Some(cause) = info.cause.as_deref() {
        e.children.push(texts("inner", cause));
    }
    e.children.push(Element::text(
        Ns::Core,
        "category",
        "0".repeat(WIDTH as usize),
    ));
    e.children
        .push(Element::text(Ns::Core, "creationStack", ""));
    e
}

#[derive(Clone, Copy)]
struct Dialect {
    bsl: &'static str,
    core: &'static str,
}

const ANSWER: Dialect = Dialect {
    bsl: "d1p1",
    core: "",
};

const VALUE: Dialect = Dialect {
    bsl: "d3p1",
    core: "v8:",
};

fn content(e: &Element, d: Dialect, root: bool, out: &mut String) {
    match e.class {
        Some(Class::Runtime) => {
            out.push_str(&format!(" xsi:type=\"{}:RuntimeException\"", d.bsl));
        }
        Some(Class::Base) => out.push_str(&format!(" xsi:type=\"{}Exception\"", d.core)),
        None => {}
    }
    for (name, v) in &e.attributes {
        match v {
            Field::Text(t) => out.push_str(&format!(" {name}=\"{}\"", attr(t))),
            Field::Number(n) => out.push_str(&format!(" {name}=\"{n}\"")),
        }
    }
    out.push('>');
    for c in &e.children {
        let tag = match c.ns {
            Ns::Bsl => format!("{}:{}", d.bsl, c.name),
            Ns::Core => format!("{}{}", d.core, c.name),
        };
        out.push('<');
        out.push_str(&tag);
        if c.ns == Ns::Core && d.core.is_empty() && (root || c.class.is_some()) {
            out.push_str(&format!(" xmlns=\"{CORE}\""));
        }
        if c.class.is_some() || !c.children.is_empty() {
            content(c, d, false, out);
        } else if c.text.is_empty() && matches!(c.name, "creationStack" | "code" | "additionalInfo")
        {
            out.push_str("/>");
            continue;
        } else {
            out.push('>');
            out.push_str(&text_of(&c.text));
        }
        out.push_str(&format!("</{tag}>"));
    }
}

fn member(e: &Element, out: &mut String) {
    let class = match e.class {
        Some(Class::Runtime) => Some(format!("{{{BSL}}}RuntimeException")),
        Some(Class::Base) => Some(format!("{{{CORE}}}Exception")),
        None => None,
    };
    if let Some(c) = class {
        out.push_str(&format!("\"#{}\":\"{c}\",", e.name));
    }
    out.push_str(&format!("\"{}\":", e.name));
    if e.class.is_some() {
        object(e, out);
    } else {
        json_string(&e.text, out);
    }
}

fn object(e: &Element, out: &mut String) {
    out.push('{');
    let mut first = true;
    let mut comma = |out: &mut String| {
        if !std::mem::take(&mut first) {
            out.push(',');
        }
    };
    for (name, v) in &e.attributes {
        comma(out);
        out.push_str(&format!("\"{name}\":"));
        match v {
            Field::Text(t) => json_string(t, out),
            Field::Number(n) => out.push_str(&n.to_string()),
        }
    }
    let mut frames = e.children.iter().filter(|c| c.name == FRAME).peekable();
    let mut written = false;
    for c in &e.children {
        if c.name != FRAME {
            comma(out);
            member(c, out);
        } else if !std::mem::replace(&mut written, true) {
            comma(out);
            out.push_str(&format!("\"{FRAME}\":["));
            while let Some(f) = frames.next() {
                object(f, out);
                if frames.peek().is_some() {
                    out.push(',');
                }
            }
            out.push(']');
        }
    }
    out.push('}');
}

pub(crate) fn json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' || matches!(c, '\u{2028}' | '\u{2029}') => {
                out.push_str(&format!("\\u{:04X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

const FRAME: &str = "stackTraceElement";

fn runtime(
    name: &'static str,
    info: &ErrorInfo,
    place: &Place<'_>,
    strict: bool,
) -> Result<Element, String> {
    let module = info.module_name.to_string_lossy();
    if module.is_empty() || info.line == 0 {
        return Err(format!(
            "исключение серверного вызова без модуля и строки ({})",
            info.description.to_string_lossy()
        ));
    }
    let reason = reason(info, place.lang)?;
    let own = own_categories(info, reason)?;
    let bits = bits(own)?;
    let text = info.description.to_string_lossy();
    let line = info.line;
    let mut e = Element::exception(name, Class::Runtime, RUNTIME);
    e.attributes.extend([
        ("reason", Field::Number(reason)),
        ("module", Field::Text(module.clone())),
        ("line", Field::Number(line)),
    ]);
    let kids = &mut e.children;
    kids.push(Element::text(
        Ns::Core,
        "descr",
        format!("{{{module}({line})}}: {text}"),
    ));
    if let Some(cause) = info.cause.as_deref() {
        kids.push(inner(cause, own, place, strict)?);
    }
    kids.extend(module_id(&module, place, strict)?);
    kids.push(Element::text(
        Ns::Bsl,
        "source",
        info.source_line.to_string_lossy(),
    ));
    kids.push(Element::text(Ns::Bsl, "message", text));
    let frames: Vec<_> = if info.stack.is_empty() {
        vec![(module.clone(), line, info.source_line.to_string_lossy())]
    } else {
        info.stack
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
        let mut frame = Element::text(Ns::Bsl, FRAME, "");
        frame.children.extend(module_id(&m, place, strict)?);
        frame.children.push(Element::text(Ns::Bsl, "source", src));
        frame.attributes = vec![("module", Field::Text(m)), ("line", Field::Number(l))];
        kids.push(frame);
    }
    kids.push(Element::text(Ns::Core, "category", bits));
    kids.push(Element::text(Ns::Core, "uiHelperUUID", RUNTIME_HELPER));
    kids.push(Element::text(Ns::Core, "creationStack", ""));
    kids.push(Element::text(Ns::Bsl, "code", info.code.to_string_lossy()));
    let additional = match &info.additional {
        Value::Undefined => String::new(),
        Value::String(s) => s.to_string_lossy(),
        _ => {
            return Err(
                "исключение серверного вызова с ДополнительнаяИнформация не строкой".to_owned(),
            );
        }
    };
    kids.push(Element::text(Ns::Bsl, "additionalInfo", additional));
    Ok(e)
}

fn inner(
    cause: &ErrorInfo,
    outer: CategorySet,
    place: &Place<'_>,
    strict: bool,
) -> Result<Element, String> {
    if !cause.module_name.is_empty() || cause.line != 0 {
        return runtime("inner", cause, place, strict);
    }
    let helper = EXCEPTION_HELPER;
    let own = CategorySet(cause.categories.0 & !outer.0);
    let use_only = CategorySet::of(&[Category::ScriptUseError]);
    if cause.cause.is_some()
        || CategorySet(own.0 & !CategorySet::of(&[Category::AllErrors]).0) != use_only
    {
        return Err(format!(
            "исключение серверного вызова с причиной без модуля и строки ({})",
            cause.description.to_string_lossy()
        ));
    }
    let text = cause.description.to_string_lossy();
    let bits = bits(own)?;
    let data = data(EXCEPTION, &text, &bits, helper);
    let mut e = Element::exception("inner", Class::Base, EXCEPTION);
    for (name, t) in [
        ("descr", text),
        ("data", data),
        ("category", bits),
        ("uiHelperUUID", helper.to_owned()),
        ("creationStack", String::new()),
    ] {
        e.children.push(Element::text(Ns::Core, name, t));
    }
    Ok(e)
}

fn module_id(module: &str, place: &Place<'_>, strict: bool) -> Result<Option<Element>, String> {
    if module.is_empty() {
        return Ok(None);
    }
    match (place.module_id)(module) {
        Some(id) => Ok(Some(Element::text(Ns::Bsl, "moduleId", id))),
        None if !strict => Ok(None),
        None => Err(format!(
            "исключение серверного вызова в модуле {module}: его id не снят"
        )),
    }
}

fn own_categories(info: &ErrorInfo, reason: u32) -> Result<CategorySet, String> {
    if reason != RAISED {
        return Ok(info.categories);
    }
    let mut of_causes = CategorySet::default();
    let mut cur = info.cause.as_deref();
    while let Some(c) = cur {
        of_causes = of_causes.union(c.categories);
        cur = c.cause.as_deref();
    }
    let fixed = CategorySet::of(&[
        Category::AllErrors,
        Category::ExceptionRaisedFromScript,
        Category::ScriptRuntimeError,
    ]);
    let shared = info.categories.0 & of_causes.0 & !fixed.0;
    if let Some(c) = CategorySet(shared)
        .iter()
        .find(|c| !matches!(c, Category::ScriptUseError))
    {
        return Err(format!(
            "исключение серверного вызова с категорией {} у него и у причины",
            c.name_ru()
        ));
    }
    Ok(CategorySet(info.categories.0 & !of_causes.0).union(fixed))
}

fn reason(info: &ErrorInfo, lang: Lang) -> Result<u32, String> {
    match info.key {
        None if info
            .categories
            .contains(Category::ExceptionRaisedFromScript) =>
        {
            Ok(RAISED)
        }
        _ => REASONS
            .iter()
            .find(|(k, _)| is_message(info, k, lang))
            .map(|(_, r)| *r)
            .ok_or_else(|| match info.key {
                Some(key) => format!("исключение серверного вызова с сообщением {key}"),
                None => format!(
                    "исключение серверного вызова без сообщения платформы ({})",
                    info.description.to_string_lossy()
                ),
            }),
    }
}

fn is_message(info: &ErrorInfo, key: &str, lang: Lang) -> bool {
    let bare = |k: &str| k.strip_prefix("bsl:").unwrap_or(k).to_owned();
    if let Some(own) = info.key {
        return bare(own) == bare(key);
    }
    platform_catalog::messages::text_key(key, lang)
        .is_some_and(|template| fits(&info.description.to_string_lossy(), template))
}

fn plain(info: &ErrorInfo) -> Result<(), String> {
    let bad = |s: &str| {
        s.chars()
            .any(|c| c < ' ' && !matches!(c, '\t' | '\n' | '\r'))
    };
    let mut cur = Some(info);
    while let Some(i) = cur {
        let additional = match &i.additional {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        let texts = [
            i.description.to_string_lossy(),
            i.source_line.to_string_lossy(),
            i.code.to_string_lossy(),
            additional,
        ];
        if texts.iter().any(|t| bad(t))
            || i.stack
                .iter()
                .any(|f| bad(&f.source_line.to_string_lossy()))
        {
            return Err("исключение серверного вызова с управляющим символом в тексте".to_owned());
        }
        cur = i.cause.as_deref();
    }
    Ok(())
}

fn fits(text: &str, template: &str) -> bool {
    let mut rest = text;
    let mut parts = template.split("%d").peekable();
    while let Some(part) = parts.next() {
        let Some(after) = rest.strip_prefix(part) else {
            return false;
        };
        rest = after;
        if parts.peek().is_some() {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if digits == 0 {
                return false;
            }
            rest = &rest[digits..];
        }
    }
    rest.is_empty() || (rest.starts_with(" (") && rest.ends_with(')'))
}

fn bits(categories: CategorySet) -> Result<String, String> {
    let mut set = 0u32;
    for c in categories.iter() {
        if c == Category::AllErrors {
            continue;
        }
        let Some((_, bit)) = BITS.iter().find(|(k, _)| *k == c) else {
            return Err(format!(
                "исключение серверного вызова с категорией {}",
                c.name_ru()
            ));
        };
        set |= 1 << bit;
    }
    Ok((0..WIDTH)
        .rev()
        .map(|b| if set & (1 << b) != 0 { '1' } else { '0' })
        .collect())
}

fn data(clsid: &str, descr: &str, bits: &str, helper: &str) -> String {
    let text = format!(
        "\u{feff}{{{clsid},\"{}\",\r\n{{{NIL}}},\"\",\"{bits}\",{helper}}}",
        descr.replace('"', "\"\"")
    );
    let encoded = base64(text.as_bytes());
    let lines: Vec<&str> = encoded
        .as_bytes()
        .chunks(64)
        .filter_map(|c| std::str::from_utf8(c).ok())
        .collect();
    lines.join("\r\n")
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| {
            (n << 8) | u32::from(chunk.get(i).copied().unwrap_or(0))
        });
        for i in 0..4 {
            let at = (n >> (18 - 6 * i)) & 63;
            out.push(match ABC.get(at as usize) {
                Some(c) if i <= chunk.len() => char::from(*c),
                _ => '=',
            });
        }
    }
    out
}

fn text_of(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

fn attr(s: &str) -> String {
    text_of(s).replace('"', "&quot;")
}
