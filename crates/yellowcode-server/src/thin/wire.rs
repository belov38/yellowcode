use crate::service::ResponseData;

pub fn esc_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
    out
}

pub use yellowcode_core::service::pictures::esc;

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

pub fn no_cache(mut r: ResponseData) -> ResponseData {
    r.headers
        .push(("Cache-Control".to_owned(), "no-cache, no-store".to_owned()));
    r
}

pub fn empty(status: u16) -> ResponseData {
    answer(status, None, Vec::new())
}

pub fn exception(status: u16, descr: &str) -> ResponseData {
    exception_of(status, &status.to_string(), "", descr, "")
}

pub fn cmi_exception(code: u32, text: &str) -> ResponseData {
    platform_exception("f75d7e3f-e0e0-4e83-9e79-6d4edef2c15e", code, text)
}

pub fn platform_exception(clsid: &str, code: u32, text: &str) -> ResponseData {
    const ZERO: &str = "00000000-0000-0000-0000-000000000000";
    let quoted = text.replace('"', "\"\"");
    let data = format!(
        "\u{feff}{{\r\n{{{clsid},\"{quoted}\",\r\n{{{ZERO}}},\"\",\"00000000000000000000000000\",{ZERO}}},{code}}}"
    );
    let body = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:d1p1=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"d1p1:Exception\" clsid=\"{clsid}\">\
<d1p1:descr>{}</d1p1:descr><d1p1:data>{}</d1p1:data><d1p1:category>00000000000000000000000000</d1p1:category>\
<d1p1:creationStack/></exception>",
        esc(text),
        base64(data.as_bytes())
            .as_bytes()
            .chunks(64)
            .map(|l| String::from_utf8_lossy(l))
            .collect::<Vec<_>>()
            .join("\r\n")
    );
    answer(400, Some(XML), body.into_bytes())
}

pub fn unknown_command() -> ResponseData {
    cmi_exception(6, "Неизвестная команда.")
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

pub fn version_mismatch(origin: &str, client: &str, server: &str, app: &str) -> ResponseData {
    let text = format!(
        "Несоответствие версий клиента и сервера 1С:Предприятия\n{client} - {server}, клиентское приложение: {app}"
    );
    let zero = "00000000-0000-0000-0000-000000000000";
    let version_data = brace_base64(&format!(
        "{{9f06d311-1431-4a54-bd6f-fa93c4d4c471,\"\",\r\n{{{zero}}},\"{server}\"}}"
    ));
    let outer_data = brace_base64(&format!(
        "{{\r\n{{a01f465c-ed70-442e-ada5-847668d7a41c,\"{}\",\r\n{{{zero}}},\"\",\"00000000000000000000000000\",{zero}}},17}}",
        text.replace('\n', "\r\n").replace('"', "\"\"")
    ));
    let body = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><?xml-stylesheet type=\"text/xsl\" \
href=\"{origin}//e1csys/vrscore/exception.xslt?sysver={server}\"?><exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"Exception\" \
clsid=\"580392e6-ba49-4280-ac67-fcd6f2180121\" reason=\"409\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">HTTP: Conflict\n{}</descr>\
<inner xmlns=\"http://v8.1c.ru/8.1/data/core\" xsi:type=\"Exception\" clsid=\"a01f465c-ed70-442e-ada5-847668d7a41c\"><descr>{}</descr>\
<inner xsi:type=\"Exception\" clsid=\"9f06d311-1431-4a54-bd6f-fa93c4d4c471\"><descr/><data>{version_data}</data>\
<category>00000000000000010000000000</category><uiHelperUUID>0ebf8425-4151-48e7-85bf-be16b69ffce8</uiHelperUUID><creationStack/></inner>\
<data>{outer_data}</data><category>00000000000000000000000000</category><creationStack/></inner>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category><creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>",
        esc(&super::texts::request_failed("POST", "/e1cib/login")),
        esc(&text),
    );
    let mut r = answer(409, Some(XML), body.into_bytes());
    r.headers.retain(|(k, _)| k != "Content-Language");
    r
}

pub(crate) fn brace_base64(text: &str) -> String {
    let mut bytes = "\u{feff}".as_bytes().to_vec();
    bytes.extend_from_slice(text.as_bytes());
    let b = base64(&bytes);
    let chunks: Vec<&str> = b
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect();
    chunks.join("\r\n")
}

pub fn refused(what: &str) -> ResponseData {
    exception(501, &format!("Не реализовано в реплике: {what}"))
}

pub const REFUSAL_HEADER: &str = "X-Yellowcode-Refusal";

pub fn refused_going_on(what: &str, standard: bool) -> ResponseData {
    let catcher = if standard {
        Catcher::Standard
    } else {
        Catcher::Code
    };
    let mut r = refusal(400, &esc(what), catcher);
    r.headers
        .push((REFUSAL_HEADER.to_owned(), "501".to_owned()));
    r
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Catcher {
    Code,
    Standard,
    List,
    Silent,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    Class(Catcher),
    Empty,
    Done,
    Missing,
    AsItIs,
}

pub fn refusal_of(method: &str, path: &str, cmd: Option<&str>) -> Refusal {
    use Catcher::{Code, List, Silent, Standard};
    let rest = path.strip_prefix("/e1cib/").unwrap_or(path);
    let (head, tail) = rest.split_once('/').unwrap_or((rest, ""));
    match (head, cmd) {
        (
            "login"
            | "logout"
            | "desktop"
            | "additionalAuthSettings"
            | "users"
            | "seanceChangePassword",
            _,
        )
        | ("misc", Some("startInfo" | "getPanels" | "foVer"))
        | ("tempstorage" | "pictureCollection" | "formpict" | "metadata" | "data", _) => {
            Refusal::AsItIs
        }
        (
            "logForm",
            Some(
                "call"
                | "callWOContext"
                | "synchException"
                | "queryEnumSearchResult"
                | "queryTypesAvailability"
                | "queryTypeRestriction"
                | "queryEnumValuesList"
                | "queryValuesList",
            ),
        ) => Refusal::Class(Code),
        (
            "logForm",
            Some("saveElementSettings" | "processFormsClose" | "cancelQuerySearchResult"),
        ) => Refusal::Done,
        ("types", _) if tail.is_empty() => Refusal::AsItIs,
        ("types", _) if method == "POST" => Refusal::Class(Code),
        ("logForm", _) => Refusal::Class(Standard),
        ("dlist", Some("query")) => Refusal::Class(List),
        ("misc", Some("post" | "move" | "delete")) => Refusal::Class(List),
        ("misc", Some("savePanels" | "trdata" | "refs" | "syncLFEFChoiceHistory"))
        | ("dcs", Some("getFieldInfo" | "getInitialInfo")) => Refusal::Empty,
        ("misc", None) if tail.starts_with("values") || tail.starts_with("PDValueName") => {
            Refusal::Missing
        }
        ("misc", None) if tail == "trdata" || tail.starts_with("typeClientMiscInfo") => {
            Refusal::Empty
        }
        ("userSettings", Some("load" | "loadDefault")) | ("helpservice", _) => Refusal::Missing,
        ("cmi", _) if tail == "cmiStartData" => Refusal::AsItIs,
        ("cmi", _) if tail.starts_with("command/") && method == "POST" => Refusal::Class(Code),
        ("cmi", None) => Refusal::Empty,
        ("dcs", Some("startDetailsProcessingExecute" | "loadDetailsPart" | "getChildFields")) => {
            Refusal::Class(Standard)
        }
        ("modules" | "uobjects" | "files" | "extmd" | "opersec" | "addin" | "ecs", _)
        | ("misc", Some("updateInterface" | "findInHelp" | "gsQuery" | "gsFetch")) => {
            Refusal::Class(Code)
        }
        _ => Refusal::Class(Silent),
    }
}

pub fn survivable(method: &str, path: &str, cmd: Option<&str>, r: ResponseData) -> ResponseData {
    let Some(what) = refused_text(&r) else {
        return r;
    };
    let how = refusal_of(method, path, cmd);
    if !matches!(
        how,
        Refusal::Class(Catcher::Code | Catcher::Standard | Catcher::List)
    ) {
        eprintln!(
            "yellowcode: refused {method} {path} {}: {what}",
            cmd.unwrap_or_default()
        );
    }
    let mut out = match how {
        Refusal::AsItIs => return r,
        Refusal::Class(catcher) => return caught(r, catcher),
        Refusal::Empty => empty(204),
        Refusal::Done => empty(200),
        Refusal::Missing => exception(404, "HTTP: Not found"),
    };
    out.headers
        .push((REFUSAL_HEADER.to_owned(), "501".to_owned()));
    out
}

pub fn caught(r: ResponseData, catcher: Catcher) -> ResponseData {
    match refused_text(&r) {
        Some(text) => refusal(501, &text, catcher),
        None => r,
    }
}

fn refused_text(r: &ResponseData) -> Option<String> {
    const MARK: &str = ">Не реализовано в реплике: ";
    if r.status != 501 {
        return None;
    }
    let body = String::from_utf8_lossy(&r.body);
    if !body.contains("xsi:type=\"Exception\"") {
        return None;
    }
    let (_, rest) = body.split_once(MARK)?;
    rest.split_once("</descr>").map(|(text, _)| text.to_owned())
}

fn refusal(status: u16, what: &str, catcher: Catcher) -> ResponseData {
    const NS: &str = "xmlns:d3p1=\"http://v8.1c.ru/8.2/bsl\" xsi:type=\"d3p1:RuntimeException\" \
clsid=\"8d366056-4d5a-4d88-a207-0ae535b7d28e\" reason=\"36\"";
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    let text = format!("Не реализовано в реплике: {what}");
    let inside = format!(
        "<descr {CORE}>{text}</descr><d3p1:source/><d3p1:message>{text}</d3p1:message>\
<category {CORE}>00000000000000000010100000</category>\
<uiHelperUUID {CORE}>0e0832cd-62d9-46f9-8635-3173f9cf7bba</uiHelperUUID><d3p1:code/><d3p1:additionalInfo/>"
    );
    let root = "xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";
    const LFEXC: &str = "xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\"";
    let body = match catcher {
        Catcher::Standard => format!(
            "<exception {root} {LFEXC} \
xsi:type=\"lfexc:LogFormException\" clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-52\"><descr {CORE}/>\
<inner {CORE} {NS}>{inside}</inner><lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/></exception>"
        ),
        Catcher::List => format!(
            "<exception {root} {LFEXC} \
xsi:type=\"lfexc:UniversalListException\" clsid=\"eece8795-ccc9-4865-8779-0482cfe4a31e\" reason=\"1\">\
<descr {CORE}>{text}</descr><inner {CORE} {NS}>{inside}</inner></exception>"
        ),
        Catcher::Code => format!("<exception {root} {NS}>{inside}</exception>"),
        Catcher::Silent => format!(
            "<exception {root} xmlns:d1p1=\"http://v8.1c.ru/8.1/data/core\" \
xsi:type=\"d1p1:Exception\" clsid=\"374efc33-18bc-4ea8-9286-be8158faf95d\"><d1p1:descr>{text}</d1p1:descr>\
<d1p1:data>77u/ezM3NGVmYzMzLTE4YmMtNGVhOC05Mjg2LWJlODE1OGZhZjk1ZCwiIiwKezAwMDAwMDAwLTAwMDAtMDAwMC0wMDAwLTAwMDAwMDAwMDAwMH0s\
IiIsIjAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwIiwwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMDB9</d1p1:data>\
<d1p1:category>00000000000000000000000000</d1p1:category><d1p1:creationStack/></exception>"
        ),
    };
    answer(
        status,
        Some(XML),
        format!("\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>{body}").into_bytes(),
    )
}
