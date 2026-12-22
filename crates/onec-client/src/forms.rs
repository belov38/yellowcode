use crate::answer::NS_MODULES;
use crate::body;
use crate::session::{RandomSource, Session, SessionError};
use crate::xml::escape_text;

pub fn close_request(fid: &str) -> Vec<u8> {
    close_requests(&[fid])
}

pub fn close_requests(fids: &[&str]) -> Vec<u8> {
    let ids: String = fids
        .iter()
        .map(|f| format!("<id xmlns=\"{NS_MODULES}\">{}</id>", escape_text(f)))
        .collect();
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{ids}</request>"
    )
    .into_bytes()
}

const TICK: std::time::Duration = std::time::Duration::from_secs(20);

const MAX_DEFERRED: usize = 20;

#[derive(Debug, Clone)]
pub(crate) struct DeferredClose {
    fids: Vec<String>,
    last: std::time::Instant,
}

impl DeferredClose {
    fn new(now: std::time::Instant) -> Self {
        DeferredClose {
            fids: Vec::new(),
            last: now,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.fids.clear();
    }

    pub(crate) fn carried(
        &self,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Option<Vec<u8>> {
        if self.fids.is_empty() {
            return None;
        }
        let query = path == "/e1cib/logForm?cmd=query";
        let call = path == "/e1cib/logForm?cmd=call";
        if !query && !call {
            return None;
        }
        let zstd = headers.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("content-encoding") && v.eq_ignore_ascii_case("zstd")
        });
        let plain = if zstd {
            body::decode(body, Some("zstd")).ok()?
        } else {
            body.to_vec()
        };
        let text = String::from_utf8(plain).ok()?;
        let text = if query {
            with_query_pfc(&text, &self.fids)?
        } else {
            with_call_pfc(&text, &self.fids)?
        };
        Some(if zstd {
            body::zstd_compress(text.as_bytes())
        } else {
            text.into_bytes()
        })
    }
}

fn with_query_pfc(text: &str, fids: &[String]) -> Option<String> {
    let at = text.find("</pres>")? + "</pres>".len();
    let ids: String = fids
        .iter()
        .map(|f| format!("<id xmlns=\"{NS_MODULES}\">{}</id>", escape_text(f)))
        .collect();
    Some(format!("{}<pfc>{ids}</pfc>{}", &text[..at], &text[at..]))
}

fn with_call_pfc(text: &str, fids: &[String]) -> Option<String> {
    let start = text.find("<prm ")?;
    let open_end = start + text[start..].find('>')?;
    let ids: String = fids
        .iter()
        .map(|f| format!("<m:id>{}</m:id>", escape_text(f)))
        .collect();
    let declared = text.contains(&format!("xmlns:m=\"{NS_MODULES}\""));
    let pfc = if declared {
        format!("<m:pfc>{ids}</m:pfc>")
    } else {
        format!("<m:pfc xmlns:m=\"{NS_MODULES}\">{ids}</m:pfc>")
    };
    if text[..open_end].ends_with('/') {
        return Some(format!(
            "{}>{pfc}</prm>{}",
            &text[..open_end - 1],
            &text[open_end + 1..]
        ));
    }
    let close = open_end + text[open_end..].find("</prm>")?;
    Some(format!("{}{pfc}{}", &text[..close], &text[close..]))
}

impl<R: RandomSource> Session<R> {
    pub(crate) fn close_form(&mut self, fid: &str) -> Result<(), SessionError> {
        self.close_forms(&[fid])
    }

    pub fn defer_form_closes(&mut self) {
        if self.closes.is_none() {
            self.closes = Some(DeferredClose::new(std::time::Instant::now()));
        }
    }

    pub fn forms_close_tick(&mut self, now: std::time::Instant) -> Result<(), SessionError> {
        let Some(c) = self.closes.as_mut() else {
            return Ok(());
        };
        if now.duration_since(c.last) <= TICK {
            return Ok(());
        }
        c.last = now;
        self.flush_closes()
    }

    fn flush_closes(&mut self) -> Result<(), SessionError> {
        let fids = match self.closes.as_mut() {
            Some(c) if !c.fids.is_empty() => std::mem::take(&mut c.fids),
            _ => return Ok(()),
        };
        let refs: Vec<&str> = fids.iter().map(String::as_str).collect();
        self.send_close(&refs)
    }

    pub(crate) fn close_forms(&mut self, fids: &[&str]) -> Result<(), SessionError> {
        let Some(c) = self.closes.as_mut() else {
            return self.send_close(fids);
        };
        c.fids.extend(fids.iter().map(|f| f.to_string()));
        if c.fids.len() > MAX_DEFERRED {
            c.last = std::time::Instant::now();
            return self.flush_closes();
        }
        Ok(())
    }

    pub fn forms_close_deferring(
        &mut self,
        runs: Vec<crate::formcall::FormRun>,
    ) -> Vec<crate::formcall::FormView> {
        let mut views = Vec::with_capacity(runs.len());
        let mut kept = Vec::new();
        for r in runs {
            let locked = r.view().calls.iter().any(|c| {
                c.method == "form::forceLockProperties"
                    && matches!(c.outcome, crate::formcall::CallOutcome::Done { .. })
            });
            if locked && self.closes.is_some() {
                let closes = self.closes.take();
                views.extend(self.forms_close_at_once(vec![r]));
                self.closes = closes;
            } else {
                kept.push(r);
            }
        }
        views.extend(self.forms_close_at_once(kept));
        views
    }

    fn send_close(&mut self, fids: &[&str]) -> Result<(), SessionError> {
        let req = body::zstd_compress(&close_requests(fids));
        let h = self.headers("application/xml", true, true);
        self.step(
            "logForm/processFormsClose",
            "POST",
            "/e1cib/logForm?cmd=processFormsClose",
            &h,
            &req,
            &[200],
        )?;
        Ok(())
    }
}
