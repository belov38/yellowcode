pub(crate) const RESPONSE_NS: &[(&str, &str)] = &[
    ("", "http://v8.1c.ru/8.2/mngsrv/ws"),
    ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
    ("m", "http://v8.1c.ru/8.2/managed-application/modules"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
];

pub(crate) const NS_UO: &str = "http://v8.1c.ru/8.2/uobjects";

pub(crate) const PROLOG: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

pub(crate) fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

pub(crate) fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
}

pub(crate) fn open(out: &mut String, name: &str, attrs: &[(&str, &str)], close: bool) {
    out.push('<');
    out.push_str(name);
    for (k, v) in attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        escape(v, out);
        out.push('"');
    }
    out.push_str(if close { "/>" } else { ">" });
}

pub(crate) fn end(out: &mut String, name: &str) {
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

pub(crate) fn leaf(out: &mut String, name: &str, attrs: &[(&str, &str)], text: &str) {
    if text.is_empty() {
        open(out, name, attrs, true);
    } else {
        open(out, name, attrs, false);
        escape(text, out);
        end(out, name);
    }
}

pub(crate) fn response_open(out: &mut String) {
    out.push_str(PROLOG);
    out.push_str("<response");
    for (p, uri) in RESPONSE_NS {
        if p.is_empty() {
            out.push_str(&format!(" xmlns=\"{uri}\""));
        } else {
            out.push_str(&format!(" xmlns:{p}=\"{uri}\""));
        }
    }
    out.push('>');
}
