use crate::service::ResponseData;
use bsl_vm::{Category, CategorySet, ErrorInfo, Value};
use platform_catalog::messages::Lang;

const RUNTIME: &str = "8d366056-4d5a-4d88-a207-0ae535b7d28e";
const EXCEPTION: &str = "f08d92f8-9eb2-4e19-9dd9-977d907cec2d";
const RUNTIME_HELPER: &str = "0e0832cd-62d9-46f9-8635-3173f9cf7bba";
const EXCEPTION_HELPER: &str = "ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e";
const CORE: &str = "http://v8.1c.ru/8.1/data/core";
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

pub fn answer(info: &ErrorInfo, place: &Place<'_>) -> Result<ResponseData, String> {
    plain(info)?;
    let mut body = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><?xml-stylesheet type=\"text/xsl\" \
href=\"{}//e1csys/vrscore/exception.xslt?sysver={}\"?><exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:d1p1=\"http://v8.1c.ru/8.2/bsl\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"",
        attr(place.origin),
        attr(place.sysver)
    );
    runtime(info, place, ANSWER, true, &mut body)?;
    body.push_str("</exception>");
    Ok(ResponseData {
        status: 400,
        headers: vec![("Content-Type".to_owned(), super::wire::XML.to_owned())],
        body: body.into_bytes(),
    })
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

pub fn value(info: &ErrorInfo, place: &Place<'_>) -> Result<String, String> {
    plain(info)?;
    let mut out = format!(
        "<lfexc:exception xmlns:{}=\"http://v8.1c.ru/8.2/bsl\"",
        VALUE.bsl
    );
    runtime(info, place, VALUE, true, &mut out)?;
    out.push_str("</lfexc:exception>");
    Ok(out)
}

fn runtime(
    info: &ErrorInfo,
    place: &Place<'_>,
    d: Dialect,
    root: bool,
    out: &mut String,
) -> Result<(), String> {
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
    let core = if root && d.core.is_empty() {
        format!(" xmlns=\"{CORE}\"")
    } else {
        String::new()
    };
    let (b, c) = (d.bsl, d.core);
    out.push_str(&format!(
        " xsi:type=\"{b}:RuntimeException\" clsid=\"{RUNTIME}\" reason=\"{reason}\" module=\"{}\" line=\"{line}\">\
<{c}descr{core}>{}</{c}descr>",
        attr(&module),
        text_of(&format!("{{{module}({line})}}: {text}"))
    ));
    if let Some(cause) = info.cause.as_deref() {
        inner(cause, own, place, d, out)?;
    }
    module_id(&module, place, d, out)?;
    out.push_str(&format!(
        "<{b}:source>{}</{b}:source><{b}:message>{}</{b}:message>",
        text_of(&info.source_line.to_string_lossy()),
        text_of(&text)
    ));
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
    for (m, l, src) in &frames {
        out.push_str(&format!(
            "<{b}:stackTraceElement module=\"{}\" line=\"{l}\">",
            attr(m)
        ));
        module_id(m, place, d, out)?;
        out.push_str(&format!(
            "<{b}:source>{}</{b}:source></{b}:stackTraceElement>",
            text_of(src)
        ));
    }
    out.push_str(&format!(
        "<{c}category{core}>{bits}</{c}category><{c}uiHelperUUID{core}>{RUNTIME_HELPER}</{c}uiHelperUUID>\
<{c}creationStack{core}/>"
    ));
    let code = info.code.to_string_lossy();
    if code.is_empty() {
        out.push_str(&format!("<{b}:code/>"));
    } else {
        out.push_str(&format!("<{b}:code>{}</{b}:code>", text_of(&code)));
    }
    match &info.additional {
        Value::Undefined => out.push_str(&format!("<{b}:additionalInfo/>")),
        Value::String(s) if s.is_empty() => out.push_str(&format!("<{b}:additionalInfo/>")),
        Value::String(s) => out.push_str(&format!(
            "<{b}:additionalInfo>{}</{b}:additionalInfo>",
            text_of(&s.to_string_lossy())
        )),
        _ => {
            return Err(
                "исключение серверного вызова с ДополнительнаяИнформация не строкой".to_owned(),
            );
        }
    }
    Ok(())
}

fn inner(
    cause: &ErrorInfo,
    outer: CategorySet,
    place: &Place<'_>,
    d: Dialect,
    out: &mut String,
) -> Result<(), String> {
    let c = d.core;
    if c.is_empty() {
        out.push_str(&format!("<inner xmlns=\"{CORE}\""));
    } else {
        out.push_str(&format!("<{c}inner"));
    }
    if !cause.module_name.is_empty() || cause.line != 0 {
        runtime(cause, place, d, false, out)?;
        out.push_str(&format!("</{c}inner>"));
        return Ok(());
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
    out.push_str(&format!(
        " xsi:type=\"{c}Exception\" clsid=\"{EXCEPTION}\"><{c}descr>{}</{c}descr><{c}data>{}</{c}data>\
<{c}category>{bits}</{c}category><{c}uiHelperUUID>{helper}</{c}uiHelperUUID><{c}creationStack/></{c}inner>",
        text_of(&text),
        data(EXCEPTION, &text, &bits, helper)
    ));
    Ok(())
}

fn module_id(module: &str, place: &Place<'_>, d: Dialect, out: &mut String) -> Result<(), String> {
    if module.is_empty() {
        return Ok(());
    }
    let b = d.bsl;
    match (place.module_id)(module) {
        Some(id) => {
            out.push_str(&format!("<{b}:moduleId>{}</{b}:moduleId>", text_of(&id)));
            Ok(())
        }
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
    let encoded = super::wire::base64(text.as_bytes());
    let lines: Vec<&str> = encoded
        .as_bytes()
        .chunks(64)
        .filter_map(|c| std::str::from_utf8(c).ok())
        .collect();
    lines.join("\r\n")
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
