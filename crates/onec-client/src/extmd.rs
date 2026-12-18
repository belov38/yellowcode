use crate::body;
use crate::files::encode_name;
use crate::session::{OsRandom, RandomSource, Session, SessionError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalFileKind {
    Report,
    DataProcessor,
}

impl ExternalFileKind {
    pub fn from_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".erf") {
            Some(Self::Report)
        } else if lower.ends_with(".epf") {
            Some(Self::DataProcessor)
        } else {
            None
        }
    }

    pub fn endpoint_segment(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::DataProcessor => "processing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalUpload {
    Connected {
        full_name: String,
        form_key: String,
        version: String,
    },
    SecurityWarning {
        signature: String,
        operation_type: u32,
        command_could_not_restart: bool,
        message: String,
    },
}

const INTERACTIVE_SECURITY_NS: &str =
    "http://v8.1c.ru/8.2/managed-application/InteractiveSecurityException";
const INTERACTIVE_SECURITY_CLSID: &str = "330cdbe8-ffef-47e5-b574-38a1ba2368a6";

fn uuid_text(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

pub fn file_url_for_path(path: &str) -> String {
    if path.starts_with("file://") {
        return path.to_string();
    }
    let slash = path.replace('\\', "/");
    format!("file://{slash}")
}

pub fn upload_body(boundary: &str, file_url: &str, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 256);
    out.extend_from_slice(format!("--uuid{boundary}\r\n").as_bytes());
    out.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\n\
             Content-Type: Content-Type\r\n\r\n",
            encode_name(file_url)
        )
        .as_bytes(),
    );
    out.extend_from_slice(data);
    out.extend_from_slice(format!("\r\n--uuid{boundary}--\r\n").as_bytes());
    out
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_location(location: &str) -> Option<(String, String)> {
    let decoded = percent_decode(location.trim());
    let trimmed = decoded.trim_end_matches('/');
    let (head, version) = trimmed.rsplit_once('/')?;
    let (_, full_name) = head.rsplit_once('/')?;
    if full_name.is_empty() || version.is_empty() || !full_name.contains('.') {
        return None;
    }
    Some((full_name.to_string(), version.to_string()))
}

pub fn parse_security_exception(body: &[u8]) -> Option<ExternalUpload> {
    let text = std::str::from_utf8(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)).ok()?;
    let doc = roxmltree::Document::parse(text).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "exception" {
        return None;
    }
    let clsid = root.attribute("clsid").unwrap_or("");
    let xsi_type = root
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .unwrap_or("");
    let is_sec = clsid.eq_ignore_ascii_case(INTERACTIVE_SECURITY_CLSID)
        || xsi_type.ends_with(":InteractiveSecurityException")
        || xsi_type == "InteractiveSecurityException"
        || root
            .namespaces()
            .any(|ns| ns.uri() == INTERACTIVE_SECURITY_NS);
    if !is_sec {
        return None;
    }
    let signature = root.attribute("moduleSignature")?.to_string();
    let operation_type = root
        .attribute("operationType")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(2);
    let command_could_not_restart = root
        .attribute("commandCouldNotRestart")
        .is_some_and(|v| v == "true");
    let message = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "descr")
        .and_then(|n| n.text())
        .unwrap_or("")
        .to_string();
    Some(ExternalUpload::SecurityWarning {
        signature,
        operation_type,
        command_could_not_restart,
        message,
    })
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl<R: RandomSource> Session<R> {
    pub fn upload_external(
        &mut self,
        kind: ExternalFileKind,
        local_path: &str,
        bytes: &[u8],
    ) -> Result<ExternalUpload, SessionError> {
        let mut r = OsRandom;
        let mut raw = [0u8; 16];
        let _ = r.fill(&mut raw);
        let boundary = uuid_text(raw);
        let file_url = file_url_for_path(local_path);
        let body = body::zstd_compress(&upload_body(&boundary, &file_url, bytes));
        let mut h = self.headers("*/*", true, false);
        h.push((
            "Content-Type".into(),
            format!("multipart/form-data; boundary=uuid{boundary}"),
        ));
        h.push(("Content-Encoding".into(), "zstd".into()));
        let path = format!("/e1cib/extmd/{}", kind.endpoint_segment());
        let resp = self.step("extmd/upload", "POST", &path, &h, &body, &[201, 400])?;
        if resp.status == 400 {
            let decoded = Self::decoded(&resp)?;
            if let Some(warn) = parse_security_exception(&decoded) {
                return Ok(warn);
            }
            let msg = crate::xml::parse_exception(&decoded);
            return Err(SessionError::Step {
                step: "extmd/upload",
                status: 400,
                message: msg,
                causes: Vec::new(),
            });
        }
        let loc = resp
            .header("location")
            .ok_or_else(|| SessionError::Protocol("extmd/upload 201 without Location".into()))?;
        let (full_name, version) = parse_location(loc).ok_or_else(|| {
            SessionError::Protocol(format!("extmd/upload: malformed Location header {loc:?}"))
        })?;
        let form_key = format!("{full_name}.Form");
        Ok(ExternalUpload::Connected {
            full_name,
            form_key,
            version,
        })
    }

    pub fn allow_opersec(&mut self, sign: &str, oper: u32) -> Result<(), SessionError> {
        let payload = format!(
            "{{\r\n\"sign\": {},\r\n\"oper\": {oper}\r\n}}",
            json_escape(sign)
        );
        let body = body::zstd_compress(payload.as_bytes());
        let mut h = self.headers("*/*", true, false);
        h.push(("Content-Type".into(), "application/json".into()));
        h.push(("Content-Encoding".into(), "zstd".into()));
        let _ = self.step(
            "opersec/insert",
            "POST",
            "/e1cib/opersec/insert",
            &h,
            &body,
            &[200],
        )?;
        Ok(())
    }
}
