use roxmltree::{Document, Error};

pub const MAX_DEPTH: usize = 640;

#[allow(clippy::disallowed_methods)]
pub fn parse(text: &str) -> Result<Document<'_>, Error> {
    if deeper_than(text.as_bytes(), MAX_DEPTH) {
        return Err(Error::NodesLimitReached);
    }
    Document::parse(text)
}

const VALUE_PREFIXES: &[&str] = &[
    "app", "cfg", "dcscom", "dcscor", "dcsdet", "dcssch", "dcsset", "ent", "hlfl", "lf", "lfl",
    "mxl", "pal", "sd", "style", "sys", "uo", "v8", "v8ui", "web", "win", "xs", "xsi",
];

fn numbered(p: &str) -> bool {
    p.strip_prefix('d')
        .and_then(|r| r.split_once('p'))
        .is_some_and(|(a, b)| {
            let digits = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
            digits(a) && digits(b)
        })
}

pub fn undeclared_in_values(text: &str) -> Vec<String> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let doc = match parse(text.trim_start_matches('\u{feff}')) {
        Ok(doc) => doc,
        Err(Error::NodesLimitReached) => return Vec::new(),
        Err(e) => return vec![e.to_string()],
    };
    let mut out = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        let mut check = |value: &str, any: bool| {
            let Some((prefix, name)) = value.split_once(':') else {
                return;
            };
            let is_name = |t: &str| {
                t.starts_with(|c: char| c.is_alphabetic() || c == '_')
                    && t.chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            };
            if is_name(prefix)
                && is_name(name)
                && (any || numbered(prefix) || VALUE_PREFIXES.contains(&prefix))
                && n.lookup_namespace_uri(Some(prefix)).is_none()
            {
                out.push(format!("{} {value}", n.tag_name().name()));
            }
        };
        for a in n.attributes() {
            check(a.value(), a.namespace() == Some(XSI) && a.name() == "type");
        }
        if n.children().all(|c| c.is_text())
            && let Some(t) = n.text()
        {
            check(t, false);
        }
    }
    out
}

pub fn deeper_than(text: &[u8], max: usize) -> bool {
    let mut depth = 0usize;
    let mut rest = after(text, b"<");
    while let Some(tag) = rest {
        let end = if let Some(comment) = tag.strip_prefix(b"!--") {
            after(comment, b"-->")
        } else if let Some(data) = tag.strip_prefix(b"![CDATA[") {
            after(data, b"]]>")
        } else if let Some(instruction) = tag.strip_prefix(b"?") {
            after(instruction, b"?>")
        } else if tag.starts_with(b"!") {
            Some(tag)
        } else if tag.starts_with(b"/") {
            depth = depth.saturating_sub(1);
            Some(tag)
        } else {
            depth += 1;
            if depth > max {
                return true;
            }
            let (end, empty) = tag_end(tag);
            if empty {
                depth -= 1;
            }
            Some(end)
        };
        rest = end.and_then(|end| after(end, b"<"));
    }
    false
}

fn after<'a>(text: &'a [u8], mark: &[u8]) -> Option<&'a [u8]> {
    let first = mark.first()?;
    let mut rest = text;
    loop {
        rest = rest.get(rest.iter().position(|b| b == first)?..)?;
        if let Some(end) = rest.strip_prefix(mark) {
            return Some(end);
        }
        rest = rest.get(1..)?;
    }
}

fn tag_end(text: &[u8]) -> (&[u8], bool) {
    let from = |i: usize| text.get(i..).unwrap_or_default();
    let mut last = 0u8;
    let mut bytes = text.iter().enumerate();
    while let Some((i, b)) = bytes.next() {
        match b {
            b'>' => return (from(i + 1), last == b'/'),
            b'<' => return (from(i), false),
            b'"' | b'\'' if !bytes.any(|(_, x)| x == b) => return (&[], false),
            _ => {}
        }
        last = *b;
    }
    (&[], false)
}
