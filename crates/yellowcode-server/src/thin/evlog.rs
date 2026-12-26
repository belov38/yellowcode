use super::wire::{empty, exception, refused};
use crate::process::{NativeContext, RuntimeProcess, SessionHandle};
use crate::service::ResponseData;
use evlog::{EventSink, FileSink, LogSettings, TxStatus, TxnToken};
use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use yellowcode_core::service::thin::FileBase;

pub const LOG_DIR: &str = "1Cv8Log";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub write: bool,
    pub level: u32,
    pub guid: Option<evlog::Uuid16>,
    pub period: evlog::Period,
}

pub(super) fn plan(settings: Option<&LogSettings>, first_day_of_week: u32) -> Result<Plan, String> {
    let level = settings.map_or(0, |s| s.level);
    let period = match settings {
        None => evlog::Period::Day,
        Some(s) => s.split(first_day_of_week).ok_or_else(|| {
            format!(
                "the event log of the base is split by the period of code {}, unknown to the replica",
                s.period
            )
        })?,
    };
    let write = match level {
        0 => true,
        100 => false,
        other => {
            return Err(format!(
                "the event log of the base keeps the levels of code {other} (only every level or none is served)"
            ));
        }
    };
    Ok(Plan {
        write,
        level,
        guid: settings.map(|s| s.id),
        period,
    })
}

fn first_day_of_week(name: &str) -> Result<u32, String> {
    match name {
        "ru_RU" => Ok(1),
        _ => Err(format!(
            "the first day of the week of the locale {name} of the base for its event log"
        )),
    }
}

pub(super) fn open_sink(base: &FileBase) -> Result<(Arc<dyn EventSink>, u32), String> {
    let settings = match base.params_file("log.inf")? {
        Some(bytes) => Some(
            LogSettings::parse(&bytes)
                .map_err(|e| format!("the settings of the event log of the base: {e}"))?,
        ),
        None => None,
    };
    let plan = plan(settings.as_ref(), first_day_of_week(&base.locale())?)?;
    if !plan.write {
        return Ok((Arc::new(evlog::NullSink), plan.level));
    }
    let writer = evlog::Writer::open(
        &base.dir().join(LOG_DIR),
        evlog::WriterOptions {
            period: plan.period,
            guid: plan.guid,
        },
    )
    .map_err(|e| format!("cannot open the event log of the base: {e}"))?;
    Ok((
        Arc::new(TellingSink {
            file: FileSink::new(writer),
            dir: base.dir().join(LOG_DIR),
            told: AtomicBool::new(false),
        }),
        plan.level,
    ))
}

struct TellingSink {
    file: FileSink,
    dir: std::path::PathBuf,
    told: AtomicBool,
}

impl TellingSink {
    fn check(&self) {
        if let Some(e) = self.file.take_error()
            && !self.told.swap(true, Ordering::SeqCst)
        {
            let _ = writeln!(
                std::io::stderr(),
                "yellowcode: a record of the event log is not written: {e} (further failures are not told)"
            );
        }
    }
}

impl EventSink for TellingSink {
    fn write(&self, e: evlog::Event) {
        self.file.write(e);
        self.check();
    }
    fn begin_txn(&self, token: TxnToken, e: evlog::Event) {
        self.file.begin_txn(token, e);
        self.check();
    }
    fn end_txn(&self, token: TxnToken, status: TxStatus, e: evlog::Event) {
        self.file.end_txn(token, status, e);
        self.check();
    }
    fn events(&self) -> Option<Vec<evlog::Event>> {
        evlog::reader::read_dir(&self.dir)
            .ok()
            .map(|log| log.events())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ClientEvent {
    pub event: String,
    pub severity: String,
    pub comment: String,
}

fn unescape(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at)?);
        let tail = rest.get(at + 1..)?;
        let end = tail.find(';')?;
        let name = tail.get(..end)?;
        out.push(match name {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => name.strip_prefix('#')?.parse().ok()?,
                };
                char::from_u32(code)?
            }
        });
        rest = tail.get(end + 1..)?;
    }
    out.push_str(rest);
    Some(out)
}

pub(super) fn parse_client_event(body: &[u8]) -> Result<ClientEvent, String> {
    let text = std::str::from_utf8(body).map_err(|_| "тело не UTF-8".to_owned())?;
    let text = text.trim_start_matches('\u{feff}');
    let text = match text.strip_prefix("<?xml") {
        Some(t) => t.split_once("?>").map(|(_, r)| r).ok_or("объявление XML")?,
        None => text,
    };
    let open = text
        .trim_start()
        .strip_prefix("<response")
        .ok_or("корень не response")?;
    let (attrs, mut rest) = open.split_once('>').ok_or("корень не закрыт")?;
    if attrs.ends_with('/') {
        return Err("пустой response".to_owned());
    }
    let (mut event, mut severity, mut comment) = (None, None, None);
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("</response>") {
            if !after.trim().is_empty() {
                return Err("текст после response".to_owned());
            }
            break;
        }
        let tag = rest.strip_prefix('<').ok_or("ожидался элемент")?;
        let (name, after) = tag.split_once('>').ok_or("элемент не закрыт")?;
        let (name, value) = match name.strip_suffix('/') {
            Some(name) => {
                rest = after;
                (name, String::new())
            }
            None => {
                let close = format!("</{name}>");
                let (inner, after) = after
                    .split_once(close.as_str())
                    .ok_or("элемент не закрыт")?;
                rest = after;
                (name, unescape(inner).ok_or("ссылка на символ")?)
            }
        };
        let slot = match name {
            "eventID" => &mut event,
            "severity" => &mut severity,
            "descr" => &mut comment,
            other => return Err(format!("элемент {other}")),
        };
        if slot.replace(value).is_some() {
            return Err(format!("элемент {name} дважды"));
        }
    }
    Ok(ClientEvent {
        event: event.ok_or("нет eventID")?,
        severity: severity.ok_or("нет severity")?,
        comment: comment.unwrap_or_default(),
    })
}

pub(super) fn write_log_event(
    process: &RuntimeProcess,
    context: &NativeContext,
    handle: SessionHandle,
    body: &[u8],
) -> ResponseData {
    let e = match parse_client_event(body) {
        Ok(e) => e,
        Err(what) => {
            return exception(
                400,
                &format!("the body of writeLogEvent is not the form seen: {what}"),
            );
        }
    };
    if e.event != "_$PerformError$_" || e.severity != "3" {
        return refused(&format!(
            "событие журнала регистрации клиента {} с важностью {}",
            e.event, e.severity
        ));
    }
    match process.log_client_event(context, handle, &e.event, evlog::Level::Error, &e.comment) {
        Ok(()) => empty(200),
        Err(err) => exception(err.status(), &err.to_string()),
    }
}

const ISSUES: (usize, usize) = (20, 1000);

fn issues(body: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(body);
    text.split("<errorText>")
        .skip(1)
        .take(ISSUES.0)
        .filter_map(|t| unescape(t.split_once("</errorText>")?.0))
        .map(|t| {
            let line = t.split_whitespace().collect::<Vec<_>>().join(" ");
            line.chars()
                .filter(|c| !c.is_control())
                .take(ISSUES.1)
                .collect()
        })
        .collect()
}

pub(super) fn write_issues(body: &[u8]) -> ResponseData {
    for issue in issues(body) {
        eprintln!("yellowcode: the client: {issue}");
    }
    empty(200)
}

pub(crate) struct SeparatingSink {
    inner: Arc<dyn EventSink>,
    pairs: std::sync::OnceLock<Vec<evlog::SeparatorValue>>,
    startup: std::sync::Mutex<std::collections::HashSet<u32>>,
}

impl SeparatingSink {
    pub(crate) fn new(inner: Arc<dyn EventSink>) -> SeparatingSink {
        SeparatingSink {
            inner,
            pairs: std::sync::OnceLock::new(),
            startup: std::sync::Mutex::new(std::collections::HashSet::new()),
        }
    }

    pub(crate) fn set_separators(&self, separators: &[appobj::LogSeparator]) {
        let pairs = separators
            .iter()
            .map(|s| evlog::SeparatorValue {
                separator: evlog::SeparatorRef {
                    uuid: s.uuid,
                    name: s.name.clone(),
                },
                value: evlog::data::number("0"),
            })
            .collect();
        let _ = self.pairs.set(pairs);
    }

    pub(crate) fn startup_session(&self, number: u32) {
        self.startup
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(number);
    }

    fn mark(&self, mut e: evlog::Event) -> evlog::Event {
        let startup = self
            .startup
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&e.session);
        if !startup
            && e.event != "_$Session$_.AuthenticationError"
            && let Some(pairs) = self.pairs.get()
        {
            e.separators = pairs.clone();
        }
        e
    }
}

impl EventSink for SeparatingSink {
    fn write(&self, e: evlog::Event) {
        self.inner.write(self.mark(e));
    }
    fn begin_txn(&self, token: TxnToken, e: evlog::Event) {
        self.inner.begin_txn(token, self.mark(e));
    }
    fn end_txn(&self, token: TxnToken, status: TxStatus, e: evlog::Event) {
        self.inner.end_txn(token, status, self.mark(e));
    }
    fn events(&self) -> Option<Vec<evlog::Event>> {
        self.inner.events()
    }
    fn enabled(&self) -> bool {
        self.inner.enabled()
    }
}
