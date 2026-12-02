use crate::service::ResponseData;

pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) + (u32::from(b[1]) << 8) + u32::from(b[2]);
        for i in 0..=chunk.len() {
            let at = (n >> (18 - 6 * i)) & 63;
            if let Some(c) = B64URL.get(at as usize) {
                out.push(char::from(*c));
            }
        }
    }
    out
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) + (u32::from(b[1]) << 8) + u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                let at = (n >> (18 - 6 * i)) & 63;
                if let Some(c) = B64.get(at as usize) {
                    out.push(char::from(*c));
                }
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn unbase64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.bytes().take_while(|c| *c != b'=') {
        let v = B64URL.iter().position(|x| *x == c)?;
        acc = (acc << 6) + u32::try_from(v).ok()?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}

pub fn vrs_session(seance: &str, confver: &[u8; 16]) -> String {
    let mut raw = seance.as_bytes().to_vec();
    raw.extend_from_slice(confver);
    raw.extend_from_slice(&[0; 4]);
    base64url(&raw)
}

pub fn seance_of(header: &str) -> Option<String> {
    let raw = unbase64url(header.trim())?;
    let guid = std::str::from_utf8(raw.get(..36)?).ok()?;
    is_guid(guid).then(|| guid.to_ascii_lowercase())
}

pub fn is_guid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

pub fn guid(b: &[u8; 16]) -> String {
    let h = hex(b);
    format!(
        "{}-{}-{}-{}-{}",
        h.get(..8).unwrap_or_default(),
        h.get(8..12).unwrap_or_default(),
        h.get(12..16).unwrap_or_default(),
        h.get(16..20).unwrap_or_default(),
        h.get(20..).unwrap_or_default()
    )
}

pub const XML: &str = "application/xml; charset=utf-8";

pub fn answer(status: u16, content_type: Option<&str>, body: Vec<u8>) -> ResponseData {
    let mut headers = vec![("Content-Language".to_owned(), "ru".to_owned())];
    if let Some(t) = content_type {
        headers.push(("Content-Type".to_owned(), t.to_owned()));
    }
    ResponseData {
        status,
        headers,
        body,
    }
}

pub fn xml(body: impl Into<Vec<u8>>) -> ResponseData {
    answer(200, Some(XML), body.into())
}

pub fn cached(mut r: ResponseData, scope: &str) -> ResponseData {
    r.headers.push((
        "Cache-Control".to_owned(),
        format!("{scope}, max-age=31536000"),
    ));
    r
}

pub fn empty(status: u16) -> ResponseData {
    answer(status, None, Vec::new())
}

pub fn exception(status: u16, descr: &str) -> ResponseData {
    exception_of(status, &status.to_string(), "", descr, "")
}

fn exception_of(status: u16, reason: &str, attrs: &str, descr: &str, inner: &str) -> ResponseData {
    let body = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"Exception\" clsid=\"580392e6-ba49-4280-ac67-fcd6f2180121\" reason=\"{reason}\"{attrs}>\
<descr xmlns=\"http://v8.1c.ru/8.1/data/core\">{}</descr>{inner}</exception>",
        esc(descr)
    );
    answer(status, Some(XML), body.into_bytes())
}

pub fn login_refused(method: &str, path: &str, seance: &str) -> ResponseData {
    exception_of(
        402,
        "402",
        &format!(" seanceID=\"{seance}\""),
        &format!(
            "{}\n{}",
            super::texts::text(super::texts::AUTH_FAILED),
            super::texts::request_failed(method, path)
        ),
        "",
    )
}

pub fn session_gone(method: &str, path: &str, seance: &str) -> ResponseData {
    let inner = format!(
        "<inner xmlns=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:scexc=\"http://v8.1c.ru/8.2/managed-application/seancecontextexception\" \
xsi:type=\"scexc:SeanceContextException\" clsid=\"60c686dc-798f-4d17-aadb-a90156a16eb8\" reason=\"1\">\
<descr>{}</descr></inner>",
        esc(&format!(
            "{}\nID={seance}",
            super::texts::text(super::texts::SEANCE_NOT_FOUND)
        ))
    );
    exception_of(
        500,
        "-3",
        "",
        &format!(
            "{}\n{}",
            super::texts::text(super::texts::SESSION_ERROR),
            super::texts::request_failed(method, path)
        ),
        &inner,
    )
}

pub fn forbidden(method: &str, path: &str) -> ResponseData {
    exception(
        403,
        &format!(
            "HTTP: Forbidden\n{}",
            super::texts::request_failed(method, path)
        ),
    )
}

pub fn log_event(body: &[u8]) -> Option<(String, String)> {
    let text = std::str::from_utf8(body).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let root = text.find("<response ")?;
    if !text[root..].trim_end().ends_with("</response>") {
        return None;
    }
    let field = |name: &str| -> Option<String> {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let start = text.find(&open)? + open.len();
        let end = start + text.get(start..)?.find(&close)?;
        let raw = text.get(start..end)?;
        (!raw.contains('<')).then(|| {
            raw.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&amp;", "&")
        })
    };
    Some((field("eventID")?, field("severity")?))
}

pub fn refused(what: &str) -> ResponseData {
    exception(501, &format!("Не реализовано в реплике: {what}"))
}
