use roxmltree::Document;

use crate::body;
use crate::session::{RandomSource, Session, SessionError};
use crate::value::Value;
use crate::xml;

const NS_APP: &str = "http://v8.1c.ru/8.2/managed-application/core";

const FETCH_PAUSE: std::time::Duration = std::time::Duration::from_millis(750);

#[derive(Debug, Clone, PartialEq)]
pub enum PlanItem {
    Standard {
        request: u32,
        kind: &'static str,
    },
    Handler {
        request: u32,
        module: String,
        method: String,
        background: bool,
    },
}

pub const SERVER_STANDARD: [(u32, &str); 3] = [(6, "FunctionsMenu"), (9, "Data"), (10, "Help")];

pub const FIRST_HANDLER: u32 = 11;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub request: u32,
    pub presentation: Option<String>,
    pub value: Value,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const HEAD: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

pub fn query_request(id: &str, pattern: &str, items: &[PlanItem]) -> String {
    let mut out = format!(
        "{HEAD} pattern=\"{}\"><app:id>{id}</app:id>",
        escape(pattern)
    );
    for i in items {
        match i {
            PlanItem::Standard { request, kind } => out.push_str(&format!(
                "<app:item requestId=\"{request}\" async=\"true\" type=\"{kind}\"/>"
            )),
            PlanItem::Handler {
                request,
                module,
                method,
                background,
            } => out.push_str(&format!(
                "<app:item requestId=\"{request}\" async=\"{background}\" module=\"{}\" method=\"{}\"/>",
                escape(module),
                escape(method)
            )),
        }
    }
    out.push_str("</request>");
    out
}

pub fn fetch_request(id: &str) -> String {
    format!("{HEAD}><app:id>{id}</app:id></request>")
}

pub fn has_more(answer: &[u8]) -> Result<bool, SessionError> {
    let text = String::from_utf8_lossy(answer);
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| SessionError::Protocol(format!("gsQuery: {e}")))?;
    Ok(doc.root_element().attribute("more") == Some("true"))
}

pub fn parse_results(answer: &[u8]) -> Result<Vec<Found>, SessionError> {
    let text = String::from_utf8_lossy(answer);
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| SessionError::Protocol(format!("gsFetch: {e}")))?;
    let mut out = Vec::new();
    for item in doc.root_element().children().filter(|n| {
        n.is_element() && n.tag_name().namespace() == Some(NS_APP) && n.tag_name().name() == "item"
    }) {
        let request = item
            .attribute("requestId")
            .and_then(|r| r.parse().ok())
            .ok_or_else(|| SessionError::Protocol("gsFetch: an item without requestId".into()))?;
        let child = |name: &str| {
            item.children()
                .find(|n| n.is_element() && n.tag_name().name() == name)
        };
        let presentation = child("presentationFmt").map(|n| n.text().unwrap_or("").to_string());
        let value = match child("value") {
            Some(v) => xml::typed_value(v, None).map_err(|e| {
                SessionError::Protocol(format!("gsFetch: the value of a result: {e}"))
            })?,
            None => Value::Undefined,
        };
        out.push(Found {
            request,
            presentation,
            value,
        });
    }
    Ok(out)
}

impl<R: RandomSource> Session<R> {
    pub fn global_search(
        &mut self,
        pattern: &str,
        items: &[PlanItem],
    ) -> Result<Vec<Found>, SessionError> {
        let id = crate::session::new_cln_id();
        let h = self.headers("application/xml", true, true);
        let req = body::zstd_compress(query_request(&id, pattern, items).as_bytes());
        let resp = self.step(
            "misc/gsQuery",
            "POST",
            "/e1cib/misc?cmd=gsQuery",
            &h,
            &req,
            &[200],
        )?;
        if !has_more(&Self::decoded(&resp)?)? {
            return Ok(Vec::new());
        }
        std::thread::sleep(FETCH_PAUSE);
        let h = self.headers("application/xml", true, true);
        let req = body::zstd_compress(fetch_request(&id).as_bytes());
        let resp = self.step(
            "misc/gsFetch",
            "POST",
            "/e1cib/misc?cmd=gsFetch",
            &h,
            &req,
            &[200],
        )?;
        let answer = Self::decoded(&resp)?;
        if has_more(&answer)? {
            return Err(crate::formcall::FormError::Refused(
                "a global search whose results come in more than one gsFetch (not observed)".into(),
            )
            .into());
        }
        parse_results(&answer)
    }
}
