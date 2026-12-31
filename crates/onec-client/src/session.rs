use base64::Engine;

use crate::answer::{NS_APP, read};
use crate::auth::{AuthSettings, AuthSettingsError};
use crate::body::{self, ACCEPT_ENCODING};
use crate::cred;
use crate::dcs;
use crate::drilldown;
use crate::enums::{self, EnumPresentations, EnumType};
use crate::formdescr::{FormData, FormKind};
use crate::info::{Answers, InfoError, ServerInfo};
use crate::metadata::{MdAnswers, MdAttributes, MdKind, MdType, Metadata, read_types};
use crate::modules::{self, HttpCache, ModuleDefs, ModuleId, ModuleSource, ModulesError};
use crate::refs::{self, Presentations};
use crate::report::{self, FormAttribute, OpenedForm, ReportError};
use crate::spreadsheet::{self, CellCount, Sheet, SheetChanges, SheetLimits};
use crate::transport::{Response, TransportError};
use crate::value::{EnumRef, Ref, Uuid, Value};
use crate::wire::Wire;
use crate::xml::{self, CallValues, LoginInfo, XmlError};

pub const VERSION: &str = "8.5.1.1529";

const BUILD_MISMATCH: u16 = 409;

pub(crate) const FOVER: &str = "d98c1dd4-008f-04b2-e980-0998ecf8427e";
const ZERO_VER: &str = "00000000-0000-0000-0000-000000000000";
const CLANG: &str = "ru";

const OBJECT_KEY_PARAM: &str = "Ключ";

const ANY_STATUS: [u16; 500] = any_status();

const fn any_status() -> [u16; 500] {
    let mut a = [0u16; 500];
    let mut i = 0;
    while i < 500 {
        a[i] = 100 + i as u16;
        i += 1;
    }
    a
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    Native(#[from] crate::native::NativeError),
    #[error(transparent)]
    Body(#[from] body::BodyError),
    #[error(transparent)]
    Xml(#[from] XmlError),
    #[error(transparent)]
    Cred(#[from] cred::CredError),
    #[error(transparent)]
    Info(#[from] InfoError),
    #[error(transparent)]
    Modules(#[from] ModulesError),
    #[error(transparent)]
    AuthSettings(#[from] AuthSettingsError),
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Dcs(#[from] crate::dcs::DcsError),
    #[error("random source failed: {0}")]
    Random(String),
    #[error("{step}: HTTP {status} {message}")]
    Step {
        step: &'static str,
        status: u16,
        message: String,
        causes: Vec<String>,
    },
    #[error(transparent)]
    List(#[from] crate::dlist::ListError),
    #[error("login refused: wrong user name or password")]
    PasswordRejected,
    #[error(transparent)]
    Object(#[from] crate::object::ObjectError),
    #[error(transparent)]
    Form(#[from] crate::formcall::FormError),
    #[error(transparent)]
    EventLog(#[from] crate::eventlog::EventLogError),
    #[error("{0}")]
    Protocol(String),
    #[error(
        "{step}: the call was sent and its outcome is not known ({error}); the procedure may have run on the server"
    )]
    Sent { step: &'static str, error: String },
}

impl SessionError {
    pub fn is_timeout(&self) -> bool {
        matches!(
            self,
            SessionError::Transport(TransportError::Timeout(_))
                | SessionError::Native(crate::native::NativeError::Timeout(_))
        )
    }
}

pub trait RandomSource {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), SessionError>;
}

pub struct OsRandom;

impl RandomSource for OsRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), SessionError> {
        getrandom::fill(buf).map_err(|e| SessionError::Random(e.to_string()))
    }
}

pub const KEYLESS_STEP: &str = "plain-text";

#[derive(Debug, Clone)]
pub struct Step {
    pub name: &'static str,
    pub status: u16,
    pub ok: bool,
}

pub struct Credentials<'a> {
    pub user: &'a str,
    pub password: &'a str,
    pub strong: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CallResult {
    pub members: Vec<String>,
    pub ret: Option<Value>,
    pub params: Vec<Value>,
    pub not_returned: Vec<usize>,
}

#[derive(Debug, Clone, Copy)]
pub struct InfoOptions {
    pub members: bool,
    pub sections: bool,
    pub auth_settings: bool,
}

#[derive(Debug)]
pub struct InfoView {
    pub info: ServerInfo,
    pub auth_settings_error: Option<SessionError>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MetadataOptions {
    pub enum_synonyms: bool,
    pub attributes: bool,
}

#[derive(Debug)]
pub struct MetadataView {
    pub metadata: Metadata,
    pub enum_synonyms_error: Option<SessionError>,
}

#[derive(Debug, Clone, Copy)]
pub struct ReportOptions<'a> {
    pub form: &'a str,
    pub reference: Option<&'a Ref>,
    pub open_params: &'a [(String, Value)],
    pub init: Option<(&'a str, &'a [Value])>,
    pub attributes: &'a [crate::write::Assign],
    pub before: &'a [String],
    pub call: Option<(&'a str, &'a [Value])>,
    pub poll: Option<Poll<'a>>,
    pub limits: SheetLimits,
    pub dcs: Option<DcsOptions<'a>>,
    pub file: Option<SheetFileOptions<'a>>,
}

#[derive(Debug, Clone, Copy)]
pub struct SheetFileOptions<'a> {
    pub file_type: crate::sheetfile::SheetFileType,
    pub attribute: Option<&'a str>,
}

impl<'a> ReportOptions<'a> {
    pub fn form(form: &'a str, limits: SheetLimits) -> Self {
        Self {
            form,
            reference: None,
            open_params: &[],
            init: None,
            attributes: &[],
            before: &[],
            call: None,
            poll: None,
            limits,
            dcs: None,
            file: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Poll<'a> {
    pub procedure: &'a str,
    pub running: Option<&'a str>,
    pub timeout: std::time::Duration,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DcsOptions<'a> {
    pub variant: Option<&'a str>,
    pub changes: &'a [crate::dcs::Change],
    pub generate: bool,
    pub details: bool,
    pub drilldown: Option<DrillDownOptions<'a>>,
    pub recipe: Option<crate::recipe::RecipeFinder<'a>>,
    pub timeout: Option<std::time::Duration>,
    pub client: bool,
}

pub struct PendingReport {
    pub run: crate::formcall::FormRun,
    pub recipe: crate::recipe::Recipe,
    dcs_form: dcs::DcsForm,
    details: bool,
    timeout: Option<std::time::Duration>,
    limits: SheetLimits,
    file: Option<FileWanted>,
}

#[derive(Debug, Clone)]
struct FileWanted {
    file_type: crate::sheetfile::SheetFileType,
    attribute: Option<String>,
}

impl From<SheetFileOptions<'_>> for FileWanted {
    fn from(f: SheetFileOptions<'_>) -> Self {
        FileWanted {
            file_type: f.file_type,
            attribute: f.attribute.map(str::to_string),
        }
    }
}

#[derive(Clone, Default)]
pub struct PendingSlot(std::sync::Arc<std::sync::Mutex<Option<PendingReport>>>);

impl PendingSlot {
    fn new(p: PendingReport) -> PendingSlot {
        PendingSlot(std::sync::Arc::new(std::sync::Mutex::new(Some(p))))
    }

    pub fn take(&self) -> Option<PendingReport> {
        self.0.lock().ok().and_then(|mut p| p.take())
    }

    fn set_file(&self, file: FileWanted) {
        if let Ok(mut p) = self.0.lock()
            && let Some(p) = p.as_mut()
        {
            p.file = Some(file);
        }
    }
}

impl std::fmt::Debug for PendingSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PendingSlot")
    }
}

impl std::fmt::Debug for PendingReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingReport")
            .field("recipe", &self.recipe)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DrillDownOptions<'a> {
    pub cell: &'a str,
    pub field: &'a str,
}

#[derive(Debug, Clone)]
pub struct DcsView {
    pub form: crate::dcs::DcsForm,
    pub details: Vec<crate::dcs::DetailsItem>,
    pub drilldown: Option<crate::drilldown::DrillDown>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportSheet {
    pub position: usize,
    pub sheet: Sheet,
    pub rows_asked: bool,
    pub file: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct ReportView {
    pub form: OpenedForm,
    pub attributes: Vec<FormAttribute>,
    pub sheets: Vec<ReportSheet>,
    pub dcs: Option<DcsView>,
    pub init: Option<FormCall>,
    pub calls: Vec<FormCall>,
    pub messages: Vec<crate::write::UserMessage>,
    pub warnings: Vec<String>,
    pub states: Vec<String>,
    pub recipe: Option<crate::recipe::Recipe>,
    pub pending: Option<PendingSlot>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormCall {
    pub procedure: String,
    pub returned: Option<Value>,
}

#[derive(Default)]
struct ReportParts {
    attributes: Vec<FormAttribute>,
    sheets: Vec<ReportSheet>,
    dcs: Option<DcsView>,
    calls: Vec<FormCall>,
    messages: Vec<crate::write::UserMessage>,
    warnings: Vec<String>,
    states: Vec<String>,
    recipe: Option<crate::recipe::Recipe>,
    pending: Option<PendingSlot>,
}

const POLL_FIRST: std::time::Duration = std::time::Duration::from_secs(1);
const POLL_FACTOR: f64 = 1.4;
const POLL_MAX: std::time::Duration = std::time::Duration::from_secs(15);

type ComposedReport = (
    Vec<ReportSheet>,
    Vec<dcs::DetailsItem>,
    Option<drilldown::DrillDown>,
);

const ROWS_PER_REQUEST: usize = 1000;
const DETAILS_PER_REQUEST: u32 = 1000;
const GENERATION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

fn module_named(code: &str, name: &str) -> bool {
    crate::value::fold_key(code) == crate::value::fold_key(name)
}

const LOGOUT_AFTER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const GENERATION_PAUSE_MAX: std::time::Duration = std::time::Duration::from_secs(20);

pub struct Session<R: RandomSource = OsRandom> {
    tr: Box<dyn Wire>,
    rng: R,
    vrs: Option<String>,
    sync: u32,
    notifications_registered: bool,
    notification_poll: Option<crate::notification_poll::NotificationPoll>,
    conf_caption: Option<String>,
    home_page: bool,
    desktop_avail_form_count: u32,
    interface_variant: Option<String>,
    allow_save_user_data: bool,
    message_templates: Vec<MessageTemplate>,
    stray_messages: Vec<crate::write::UserMessage>,
    info: Option<LoginInfo>,
    login_body: Vec<u8>,
    types: Option<Vec<u8>>,
    enum_texts: std::collections::HashMap<Uuid, Vec<String>>,
    steps: Vec<Step>,
    keyless_noted: bool,
    pub(crate) version: String,
    auto_version: bool,
    sleep: fn(std::time::Duration),
    relogin: Option<Relogin>,
    relogins: u32,
    logging_in: bool,
    timed_out: bool,
    started: Option<Prologue>,
    pub(crate) closes: Option<crate::forms::DeferredClose>,
    start_sent: bool,
    pub(crate) next_form_params: Vec<String>,
    last_exception: Option<xml::ExceptionInfo>,
    last_error: Option<xml::ServerError>,
    pub(crate) picture_lib: Option<std::sync::Arc<[crate::picture_lib::LibPicture]>>,
    module_sources: std::collections::HashMap<String, ModuleSource>,
    module_members: std::collections::HashMap<String, Vec<u8>>,
}

#[derive(Clone)]
enum Relogin {
    Plain {
        query: String,
    },
    Cred {
        query: String,
        user: String,
        password: String,
        strong: bool,
    },
}

const MAX_RELOGINS: u32 = 3;

pub const EXC_SESSION_ABSENT: &str = "60c686dc-798f-4d17-aadb-a90156a16eb8";

fn session_absent(resp: &Response) -> bool {
    let attr = format!("clsid=\"{EXC_SESSION_ABSENT}\"");
    matches!(resp.status, 404 | 500)
        && body::decode(&resp.body, resp.header("content-encoding")).is_ok_and(|b| {
            b.windows(attr.len())
                .any(|w| w.eq_ignore_ascii_case(attr.as_bytes()))
        })
}

fn with_vrs(headers: &[(String, String)], vrs: Option<&str>) -> Vec<(String, String)> {
    let mut h: Vec<(String, String)> = headers
        .iter()
        .filter(|(k, _)| !k.eq_ignore_ascii_case("vrs-session"))
        .cloned()
        .collect();
    if let Some(v) = vrs {
        h.push(("vrs-session".into(), v.to_string()));
    }
    h
}

#[derive(Clone)]
pub(crate) struct Prologue {
    pub(crate) conf: String,
    types: Option<Vec<u8>>,
    start_info: Vec<u8>,
    pub(crate) defs: Vec<u8>,
    defs_cache: HttpCache,
}

impl Session<OsRandom> {
    pub fn new(tr: impl Wire + 'static) -> Self {
        Self::with_rng(tr, OsRandom)
    }
}

impl<R: RandomSource> Session<R> {
    pub fn with_rng(tr: impl Wire + 'static, rng: R) -> Self {
        Self {
            tr: Box::new(tr),
            rng,
            vrs: None,
            sync: 0,
            notifications_registered: false,
            notification_poll: None,
            conf_caption: None,
            home_page: false,
            desktop_avail_form_count: 0,
            interface_variant: None,
            allow_save_user_data: false,
            message_templates: Vec::new(),
            stray_messages: Vec::new(),
            info: None,
            login_body: Vec::new(),
            types: None,
            enum_texts: Default::default(),
            steps: Vec::new(),
            keyless_noted: false,
            version: VERSION.to_string(),
            auto_version: true,
            sleep: std::thread::sleep,
            relogin: None,
            relogins: 0,
            logging_in: false,
            timed_out: false,
            started: None,
            closes: None,
            start_sent: false,
            next_form_params: Vec::new(),
            last_exception: None,
            last_error: None,
            picture_lib: None,
            module_sources: Default::default(),
            module_members: Default::default(),
        }
    }

    pub fn compatibility_live(&self) -> Option<u32> {
        self.info.as_ref()?.compatibility_live
    }

    pub fn last_exception(&self) -> Option<&xml::ExceptionInfo> {
        self.last_exception.as_ref()
    }

    pub fn last_error(&self) -> Option<&xml::ServerError> {
        self.last_error.as_ref()
    }

    pub(crate) fn set_last_error(&mut self, error: Option<xml::ServerError>) {
        self.last_error = error;
    }

    pub(crate) fn set_last_exception(&mut self, info: Option<xml::ExceptionInfo>) {
        self.last_exception = info.map(|mut i| {
            i.friendly = Some(user_text(&self.message_templates, &i, false));
            i
        });
    }

    pub fn set_next_form_params(&mut self, prms: Vec<String>) {
        self.next_form_params = prms;
    }

    pub fn relogins(&self) -> u32 {
        self.relogins
    }

    pub fn set_sleep(&mut self, sleep: fn(std::time::Duration)) {
        self.sleep = sleep;
    }

    pub fn set_version(&mut self, build: &str) {
        self.version = build.to_string();
        self.auto_version = false;
        self.tr.set_version(build);
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn login_info(&self) -> Option<&LoginInfo> {
        self.info.as_ref()
    }

    pub(crate) fn rand<const N: usize>(&mut self) -> Result<[u8; N], SessionError> {
        let mut b = [0u8; N];
        self.rng.fill(&mut b)?;
        Ok(b)
    }

    pub(crate) fn headers(
        &mut self,
        accept: &str,
        state: bool,
        xml_body: bool,
    ) -> Vec<(String, String)> {
        let mut h = vec![
            ("User-Agent".into(), "1CV8C".into()),
            ("1C-ApplicationName".into(), "1CV8C".into()),
            ("Accept-Charset".into(), "utf-8".into()),
            ("Accept-Encoding".into(), ACCEPT_ENCODING.into()),
            ("Accept-Language".into(), "ru".into()),
            ("Accept".into(), accept.into()),
        ];
        if let Some(v) = &self.vrs {
            h.push(("vrs-session".into(), v.clone()));
        }
        if state {
            self.sync += 1;
            h.push(("Pragma".into(), format!("sync={}", self.sync)));
        }
        if xml_body {
            h.push((
                "Content-Type".into(),
                "application/xml; charset=utf-8".into(),
            ));
            h.push(("Content-Encoding".into(), "zstd".into()));
        }
        h
    }

    pub(crate) fn step(
        &mut self,
        name: &'static str,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        accept: &[u16],
    ) -> Result<Response, SessionError> {
        if !matches!(name, "messages" | "logForm/synchException") {
            self.last_exception = None;
            self.last_error = None;
        }
        let with_pfc = self
            .closes
            .as_ref()
            .and_then(|c| c.carried(path, headers, body));
        let body = with_pfc.as_deref().unwrap_or(body);
        let resp = self.step_raw(name, method, path, headers, body, accept);
        if with_pfc.is_some()
            && let Some(c) = self.closes.as_mut()
        {
            c.clear();
        }
        let resp = resp?;
        if !accept.contains(&resp.status) {
            let decoded =
                body::decode(&resp.body, resp.header("content-encoding")).unwrap_or_default();
            if xml::is_exception(&decoded) {
                self.last_exception = Some(xml::parse_exception_info(&decoded));
                self.last_error = xml::parse_server_error(&decoded);
            }
            if resp.header("vrs-messages").is_some() && !self.logging_in && name != "messages" {
                self.stray_messages = self.user_messages().unwrap_or_default();
            }
        }
        Self::accepted(name, resp, accept)
    }

    fn step_raw(
        &mut self,
        name: &'static str,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        accept: &[u16],
    ) -> Result<Response, SessionError> {
        let resp = self.exchange_step(name, method, path, headers, body, accept)?;
        let changes_state = headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("pragma"));
        if name == "logout" || changes_state || !session_absent(&resp) || !self.can_relogin() {
            return Ok(resp);
        }
        self.relogin()?;
        let headers = with_vrs(headers, self.vrs.as_deref());
        self.exchange_step(name, method, path, &headers, body, accept)
    }

    fn can_relogin(&self) -> bool {
        self.relogin.is_some()
            && !self.logging_in
            && self.relogins < MAX_RELOGINS
            && !self.start_sent
    }

    fn relogin(&mut self) -> Result<(), SessionError> {
        let Some(how) = self.relogin.clone() else {
            return Err(SessionError::Protocol("no login to repeat".into()));
        };
        self.relogins += 1;
        self.started = None;
        let types = self.types.take();
        let enum_texts = std::mem::take(&mut self.enum_texts);
        let key = self.info.as_ref().and_then(|i| i.types.clone());
        let (vrs, info, login_body) = (
            self.vrs.take(),
            self.info.clone(),
            std::mem::take(&mut self.login_body),
        );
        let done = match &how {
            Relogin::Plain { query } => self.login_plain(query),
            Relogin::Cred {
                query,
                user,
                password,
                strong,
            } => self.cred_login(
                query,
                &Credentials {
                    user,
                    password,
                    strong: *strong,
                },
            ),
        };
        match done {
            Ok(()) => {
                if self.info.as_ref().and_then(|i| i.types.clone()) == key {
                    self.types = types;
                    self.enum_texts = enum_texts;
                }
                self.sync = 0;
                let seance = self.info.as_ref().and_then(|i| i.seance.clone());
                if std::mem::take(&mut self.notifications_registered) {
                    if let (Some(p), Some(id)) = (&self.notification_poll, seance) {
                        p.set_seance(id);
                    }
                    let _ = self.register_client_notifications();
                }
                Ok(())
            }
            Err(e) => {
                (self.vrs, self.info, self.login_body) = (vrs, info, login_body);
                self.types = types;
                self.enum_texts = enum_texts;
                Err(e)
            }
        }
    }

    fn push_step(&mut self, step: Step) {
        if !self.keyless_noted && self.tr.keyless() {
            self.keyless_noted = true;
            self.steps.push(Step {
                name: KEYLESS_STEP,
                status: 0,
                ok: true,
            });
        }
        self.steps.push(step);
    }

    fn exchange_step(
        &mut self,
        name: &'static str,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        accept: &[u16],
    ) -> Result<Response, SessionError> {
        let resp = match self.tr.exchange(method, path, headers, body) {
            Ok(r) => r,
            Err(e) => {
                self.timed_out |= e.is_timeout();
                self.push_step(Step {
                    name,
                    status: 0,
                    ok: false,
                });
                return Err(e);
            }
        };
        let ok = accept.contains(&resp.status);
        self.push_step(Step {
            name,
            status: resp.status,
            ok,
        });
        Ok(resp)
    }

    pub(crate) fn step_once(
        &mut self,
        name: &'static str,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        accept: &[u16],
    ) -> Result<Response, SessionError> {
        self.step_sent(name, method, path, headers, body, accept, false)
            .map_err(|e| match e {
                SessionError::Transport(TransportError::NotSent(cause)) => {
                    SessionError::Transport(*cause)
                }
                SessionError::Native(crate::native::NativeError::NotSent(cause)) => {
                    SessionError::Native(*cause)
                }
                e => e,
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn step_sent(
        &mut self,
        name: &'static str,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        accept: &[u16],
        call: bool,
    ) -> Result<Response, SessionError> {
        let sent = if call {
            self.tr.exchange_call(method, path, headers, body)
        } else {
            self.tr.exchange_once(method, path, headers, body)
        };
        let resp = match sent {
            Ok(r) => r,
            Err(e) => {
                self.timed_out |= e.is_timeout();
                self.push_step(Step {
                    name,
                    status: 0,
                    ok: false,
                });
                return Err(e);
            }
        };
        self.push_step(Step {
            name,
            status: resp.status,
            ok: accept.contains(&resp.status),
        });
        Ok(resp)
    }

    pub(crate) fn call_once(
        &mut self,
        name: &'static str,
        path: &str,
        body: &[u8],
    ) -> Result<Vec<u8>, SessionError> {
        self.call_sent(name, path, body, false)
    }

    fn call_sent(
        &mut self,
        name: &'static str,
        path: &str,
        body: &[u8],
        call: bool,
    ) -> Result<Vec<u8>, SessionError> {
        self.call_sent_flagged(name, path, body, call)
            .map(|(b, _)| b)
    }

    fn call_sent_flagged(
        &mut self,
        name: &'static str,
        path: &str,
        body: &[u8],
        call: bool,
    ) -> Result<(Vec<u8>, bool), SessionError> {
        let sent = |e: SessionError| match e {
            e @ SessionError::Native(crate::native::NativeError::Retry(_)) => e,
            SessionError::Transport(TransportError::NotSent(cause)) => {
                SessionError::Transport(*cause)
            }
            SessionError::Native(crate::native::NativeError::NotSent(cause)) => {
                SessionError::Native(*cause)
            }
            e => SessionError::Sent {
                step: name,
                error: e.to_string(),
            },
        };
        if !matches!(name, "messages" | "logForm/synchException") {
            self.last_exception = None;
            self.last_error = None;
        }
        let h = self.headers("application/xml", true, true);
        let resp = self
            .step_sent(name, "POST", path, &h, body, &[200], call)
            .map_err(sent)?;
        let decoded = Self::decoded(&resp).map_err(sent)?;
        if resp.status != 200 {
            if resp.header("vrs-messages").is_some() && !self.logging_in && name != "messages" {
                self.stray_messages = self.user_messages().unwrap_or_default();
            }
            if !xml::is_exception(&decoded) {
                return Err(SessionError::Sent {
                    step: name,
                    error: format!("HTTP {} without an exception of the server", resp.status),
                });
            }
            self.last_exception = Some(xml::parse_exception_info(&decoded));
            self.last_error = xml::parse_server_error(&decoded);
            return Err(SessionError::Step {
                step: name,
                status: resp.status,
                message: xml::parse_exception(&decoded),
                causes: xml::exception_causes(&decoded),
            });
        }
        let messages = resp.header("vrs-messages").is_some();
        Ok((decoded, messages))
    }

    fn accepted(
        name: &'static str,
        resp: Response,
        accept: &[u16],
    ) -> Result<Response, SessionError> {
        if !accept.contains(&resp.status) {
            let decoded =
                body::decode(&resp.body, resp.header("content-encoding")).unwrap_or_default();
            let (message, causes) = if decoded.is_empty() {
                (String::new(), Vec::new())
            } else {
                (
                    xml::parse_exception(&decoded),
                    xml::exception_causes(&decoded),
                )
            };
            return Err(SessionError::Step {
                step: name,
                status: resp.status,
                message,
                causes,
            });
        }
        Ok(resp)
    }

    pub(crate) fn decoded(resp: &Response) -> Result<Vec<u8>, SessionError> {
        Ok(body::decode(&resp.body, resp.header("content-encoding"))?)
    }

    fn cred_json(&mut self, blob: &str) -> (Vec<(String, String)>, Vec<u8>) {
        let mut h = self.headers("*/*", false, false);
        h.push(("Content-Type".into(), "application/json".into()));
        h.push(("Content-Encoding".into(), "zstd".into()));
        let json = format!("{{\"cred\": \"{blob}\"}}");
        (h, body::zstd_compress(json.as_bytes()))
    }

    fn cred_of(resp_body: &[u8]) -> Result<Vec<u8>, SessionError> {
        cred::cred_from_json(resp_body)
            .map_err(|what| SessionError::Protocol(format!("malformed login answer: {what}")))
    }

    pub fn cred_login(&mut self, query: &str, c: &Credentials) -> Result<(), SessionError> {
        let was = std::mem::replace(&mut self.logging_in, true);
        let done = self.cred_login_once(query, c);
        self.logging_in = was;
        if done.is_ok() {
            self.relogin = Some(Relogin::Cred {
                query: query.to_string(),
                user: c.user.to_string(),
                password: c.password.to_string(),
                strong: c.strong,
            });
        }
        done
    }

    fn cred_login_once(&mut self, query: &str, c: &Credentials) -> Result<(), SessionError> {
        self.forget_types();
        let (resp, query) = self.first_login("login/cred1", query, |s| {
            let noise: [u8; 16] = s.rand()?;
            let pad1: [u8; 16] = s.rand()?;
            let blob = cred::cred_blob(&cred::build_cred_req1(c.user, &noise, &pad1));
            Ok(s.cred_json(&blob))
        })?;
        let vrs = resp
            .header("vrs-session")
            .ok_or_else(|| SessionError::Protocol("round 1 answer has no vrs-session".into()))?
            .to_string();
        let sid = sid_from_vrs(&vrs)?;
        self.vrs = Some(vrs);
        let ans2 = Self::decoded(&resp)
            .and_then(|b| Self::cred_of(&b))
            .ok()
            .and_then(|a| cred::parse_cred_ans2(&a));
        let strong = c.strong || ans2.as_ref().is_some_and(|a| a.strong);
        let (hash_type, salt) = ans2
            .as_ref()
            .map_or((0, &[][..]), |a| (a.hash_type, a.salt.as_slice()));
        let Some(algorithm) = cred::hash_algorithm(hash_type) else {
            return Err(SessionError::Protocol(format!(
                "the password of the user is stored by the hash algorithm {hash_type} \
                 (not SHA-1, SHA-256, SHA-512 or PBKDF2): the login of such a user is not supported"
            )));
        };
        let key = cred::login_key(c.password, strong, algorithm, salt);

        let rc: [u8; 32] = self.rand()?;
        let pad3: [u8; 16] = self.rand()?;
        let blob = cred::cred_blob(&cred::build_cred_req3(&rc, &key, &pad3));
        let (h, b) = self.cred_json(&blob);
        let resp = self.step(
            "login/cred2",
            "POST",
            &format!("/e1cib/login?{query}&sid={sid}"),
            &h,
            &b,
            &[200],
        )?;
        let ans4 = Self::cred_of(&Self::decoded(&resp)?)?;
        if ans4.is_empty() {
            return Err(SessionError::PasswordRejected);
        }

        let rs = cred::recover_rs(&ans4, &rc)?;
        let session_key: [u8; 32] = self.rand()?;
        let pad5: [u8; 16] = self.rand()?;
        let blob = cred::cred_blob(&cred::build_cred_req5(&rs, &session_key, c.password, &pad5));
        let (h, b) = self.cred_json(&blob);
        let resp = self.step(
            "login/cred3",
            "POST",
            &format!("/e1cib/login?{query}&sid={sid}"),
            &h,
            &b,
            &[200],
        )?;
        if let Some(v) = resp.header("vrs-session") {
            self.vrs = Some(v.to_string());
        }
        self.set_login(Self::decoded(&resp)?)
    }

    pub fn login_plain(&mut self, query: &str) -> Result<(), SessionError> {
        let was = std::mem::replace(&mut self.logging_in, true);
        let done = self.login_plain_once(query);
        self.logging_in = was;
        if done.is_ok() {
            self.relogin = Some(Relogin::Plain {
                query: query.to_string(),
            });
        }
        done
    }

    fn login_plain_once(&mut self, query: &str) -> Result<(), SessionError> {
        self.forget_types();
        let (resp, _) = self.first_login("login", query, |s| {
            let mut h = s.headers("*/*", false, false);
            h.push((
                "Content-Type".into(),
                "application/x-www-form-urlencoded".into(),
            ));
            Ok((h, Vec::new()))
        })?;
        self.vrs = resp.header("vrs-session").map(|s| s.to_string());
        self.set_login(Self::decoded(&resp)?)
    }

    fn first_login(
        &mut self,
        name: &'static str,
        query: &str,
        mut request: impl FnMut(&mut Self) -> Result<(Vec<(String, String)>, Vec<u8>), SessionError>,
    ) -> Result<(Response, String), SessionError> {
        match self.tr.connect_build() {
            Ok(Some(build)) if self.auto_version => self.version = build,
            Ok(_) => {}
            Err(e) => {
                self.push_step(Step {
                    name,
                    status: 0,
                    ok: false,
                });
                return Err(e);
            }
        }
        let q = with_version(query, &self.version);
        let (h, b) = request(self)?;
        let resp = self.step_raw(name, "POST", &format!("/e1cib/login?{q}"), &h, &b, &[200])?;
        if resp.status == BUILD_MISMATCH
            && self.auto_version
            && let Some(build) = server_build(&resp).filter(|b| *b != self.version)
        {
            self.version = build;
            self.tr.set_version(&self.version);
            let q = with_version(query, &self.version);
            let (h, b) = request(self)?;
            let resp = self.step(name, "POST", &format!("/e1cib/login?{q}"), &h, &b, &[200])?;
            return Ok((resp, q));
        }
        Ok((Self::accepted(name, resp, &[200])?, q))
    }

    fn forget_types(&mut self) {
        self.types = None;
        self.enum_texts.clear();
    }

    fn set_login(&mut self, body: Vec<u8>) -> Result<(), SessionError> {
        self.info = Some(xml::parse_login(&body)?);
        self.login_body = body;
        self.module_sources.clear();
        self.module_members.clear();
        Ok(())
    }

    pub(crate) fn prologue(&mut self, with_types: bool) -> Result<Prologue, SessionError> {
        if let Some(p) = &self.started {
            return Ok(p.clone());
        }
        let info = self
            .info
            .clone()
            .ok_or_else(|| SessionError::Protocol("not logged in".into()))?;
        let conf = info
            .config
            .ok_or_else(|| SessionError::Protocol("login response had no config".into()))?;

        let types = if with_types {
            self.fetch_types(info.types.as_deref())?
        } else {
            None
        };

        let start_body = body::zstd_compress(START_INFO_BODY.as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "startInfo",
            "POST",
            "/e1cib/misc?cmd=startInfo&clientTime=00000000000000&connSpeed=normal&clnOS=Windows&defaultScale=compact",
            &h,
            &start_body,
            &[200],
        )?;
        let start_info = Self::decoded(&resp)?;
        self.conf_caption = conf_name_of(&start_info);
        self.home_page = desktop_has_forms(&start_info);
        self.desktop_avail_form_count = desktop_avail_form_count(&start_info);
        self.interface_variant = interface_variant_of(&start_info);
        self.allow_save_user_data =
            root_attr_of(&start_info, "allowSaveUserData").as_deref() == Some("true");
        self.message_templates = message_templates(&start_info);

        let sysver = self.version.clone();
        let iface_var = self.splash_interface_var();
        let h = self.headers("*/*", false, false);
        self.step(
            "splash",
            "GET",
            &format!("/e1cib/metadata/splash?sysver={sysver}&confver={conf}&scale=100&interfaceVar={iface_var}&operatingSystem=1&theme=1&extract=true"),
            &h,
            &[],
            &[200, 404],
        )?;

        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "modules/defs",
            "GET",
            &format!("/e1cib/modules/defs?sysver={sysver}&confver={conf}&lm=2"),
            &h,
            &[],
            &[200],
        )?;
        let defs = Self::decoded(&resp)?;
        Ok(Prologue {
            conf,
            types,
            start_info,
            defs,
            defs_cache: http_cache(&resp),
        })
    }

    fn fetch_types(&mut self, key: Option<&str>) -> Result<Option<Vec<u8>>, SessionError> {
        let Some(key) = key else {
            return Ok(None);
        };
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "types",
            "GET",
            &format!("/e1cib/types?sysver={sysver}&types={key}"),
            &h,
            &[],
            &[200],
        )?;
        let body = Self::decoded(&resp)?;
        self.types = Some(body.clone());
        self.enum_texts.clear();
        Ok(Some(body))
    }

    pub fn choice_by_string(
        &mut self,
        ty: &crate::value::TypeName,
        folders: bool,
        text: &str,
    ) -> Result<Vec<crate::choice::Hit>, SessionError> {
        self.choice_by_string_with(ty, folders, &[], &[], text)
    }

    pub fn choice_by_string_with(
        &mut self,
        ty: &crate::value::TypeName,
        folders: bool,
        choice_params: &[(String, Value)],
        add_params: &[(String, Value)],
        text: &str,
    ) -> Result<Vec<crate::choice::Hit>, SessionError> {
        let ids = refs::type_ids(&self.session_types("choice data")?)?;
        let clsid = ids.get(ty).ok_or_else(|| {
            SessionError::Protocol(format!("querySearchResult: the type {ty} is not in types"))
        })?;
        let req = body::zstd_compress(&crate::choice::build_request_with(
            &clsid.to_string(),
            folders,
            choice_params,
            add_params,
            text,
            10,
        )?);
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "querySearchResult",
            "POST",
            "/e1cib/logForm?cmd=querySearchResult",
            &h,
            &req,
            &[200],
        )?;
        Ok(crate::choice::parse_answer(&Self::decoded(&resp)?)?)
    }

    pub fn quick_choice_values(
        &mut self,
        ty: &crate::value::TypeName,
        choice_params: &[(String, Value)],
    ) -> Result<Vec<(Value, String)>, SessionError> {
        let ids = refs::type_ids(&self.session_types("quick choice list")?)?;
        let clsid = ids.get(ty).ok_or_else(|| {
            SessionError::Protocol(format!("queryValuesList: the type {ty} is not in types"))
        })?;
        let req = body::zstd_compress(&crate::choice::build_values_list_request(
            &clsid.to_string(),
            choice_params,
        )?);
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "queryValuesList",
            "POST",
            "/e1cib/logForm?cmd=queryValuesList",
            &h,
            &req,
            &[200],
        )?;
        Ok(crate::choice::parse_values_list_answer(&Self::decoded(
            &resp,
        )?)?)
    }

    pub fn presentations(&mut self, refs: &[Ref]) -> Result<Presentations, SessionError> {
        let ids = if refs.iter().any(|r| !r.is_empty()) {
            refs::type_ids(&self.session_types("references")?)?
        } else {
            Default::default()
        };
        let mut unrecognized = Vec::new();
        let plan = refs::plan(refs, &ids);
        let mut answers = std::collections::HashMap::new();
        for batch in refs::batches(&plan.groups, refs::BATCH) {
            let req = body::zstd_compress(&refs::build_request(&batch));
            let h = self.headers("application/xml", true, true);
            let resp = self.step("refs", "POST", "/e1cib/misc?cmd=refs", &h, &req, &[200])?;
            answers.extend(refs::parse_answer(
                &Self::decoded(&resp)?,
                &batch,
                &mut unrecognized,
            )?);
        }
        let mut items = Vec::with_capacity(plan.refs.len());
        for (r, state) in plan.refs {
            let p = match state {
                Err(p) => p,
                Ok(clsid) => answers.get(&(clsid, r.uuid())).cloned().ok_or_else(|| {
                    SessionError::Protocol(format!(
                        "refs: no answer for {}({})",
                        r.type_name(),
                        r.uuid()
                    ))
                })?,
            };
            items.push((r, p));
        }
        Ok(Presentations::new(items, unrecognized))
    }

    pub fn trdata(&mut self, path: &str, r: &Ref) -> Result<Option<Value>, SessionError> {
        if r.is_empty() {
            return Ok(None);
        }
        let ids = refs::type_ids(&self.session_types("references")?)?;
        let Some(clsid) = ids.get(r.type_name()) else {
            return Ok(None);
        };
        let req = body::zstd_compress(&crate::trdata::build_request(path, *clsid, r.uuid()));
        let h = self.headers("application/xml", true, true);
        let resp = self.step("trdata", "POST", "/e1cib/misc/trdata", &h, &req, &[200])?;
        let mut unrecognized = Vec::new();
        Ok(Some(crate::trdata::parse_answer(
            &Self::decoded(&resp)?,
            &mut unrecognized,
        )?))
    }

    pub fn fragment(
        &mut self,
        ask: &crate::formcall::FragmentAsk,
    ) -> Result<Vec<u8>, SessionError> {
        let req = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><key>{}</key><path>{}</path><ids>{}</ids></request>",
            crate::xml::escape_text(&ask.key),
            crate::xml::escape_text(&ask.path),
            crate::xml::escape_text(&ask.ids.join(" ")),
        );
        let req = body::zstd_compress(req.as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "fragment",
            "POST",
            "/e1cib/uobjects?cmd=getFragment",
            &h,
            &req,
            &[200],
        )?;
        Self::decoded(&resp)
    }

    pub(crate) fn session_types(&mut self, what: &str) -> Result<Vec<MdType>, SessionError> {
        let body = match self.types.clone() {
            Some(b) => b,
            None => {
                if self.info.is_none() {
                    return Err(SessionError::Protocol("not logged in".into()));
                }
                let key = self.info.as_ref().and_then(|i| i.types.clone());
                self.fetch_types(key.as_deref())?.ok_or_else(|| {
                    SessionError::Protocol(format!(
                        "login response had no types: {what} cannot be presented"
                    ))
                })?
            }
        };
        Ok(read(
            "types",
            &body,
            NS_APP,
            &[],
            &mut Vec::new(),
            read_types,
        )?)
    }

    pub fn cached_type_clsid(&self, local: &str) -> Option<String> {
        let (prefix, name) = local.split_once('.')?;
        let kind = match prefix {
            "DocumentRef" => crate::metadata::MdKind::Document,
            "CatalogRef" => crate::metadata::MdKind::Catalog,
            "EnumRef" => crate::metadata::MdKind::Enum,
            "ChartOfCharacteristicTypesRef" => crate::metadata::MdKind::ChartOfCharacteristicTypes,
            "ChartOfAccountsRef" => crate::metadata::MdKind::ChartOfAccounts,
            "ChartOfCalculationTypesRef" => crate::metadata::MdKind::ChartOfCalculationTypes,
            "BusinessProcessRef" => crate::metadata::MdKind::BusinessProcess,
            "TaskRef" => crate::metadata::MdKind::Task,
            "ExchangePlanRef" => crate::metadata::MdKind::ExchangePlan,
            _ => return None,
        };
        let body = self.types.as_deref()?;
        let types = read("types", body, NS_APP, &[], &mut Vec::new(), read_types).ok()?;
        types
            .into_iter()
            .find(|t| t.kind == kind && t.name == name)
            .map(|t| t.type_id)
    }

    fn enum_texts(&mut self, t: &EnumType) -> Result<Vec<String>, SessionError> {
        if let Some(texts) = self.enum_texts.get(&t.clsid)
            && texts.len() == t.names.len()
        {
            return Ok(texts.clone());
        }
        let key = self.info.as_ref().and_then(|i| i.types.clone());
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "types/view/values",
            "GET",
            &enums::values_path(t.clsid, &sysver, key.as_deref()),
            &h,
            &[],
            &[200],
        )?;
        let texts = enums::parse_values(&Self::decoded(&resp)?, &t.names)?;
        self.enum_texts.insert(t.clsid, texts.clone());
        Ok(texts)
    }

    pub fn enum_search(
        &mut self,
        ty: &crate::value::TypeName,
        text: &str,
    ) -> Result<Vec<EnumRef>, SessionError> {
        let types = self.session_types("the search of an enum")?;
        let index = enums::enum_index(&types);
        let [md] = index.get(ty).map(Vec::as_slice).unwrap_or_default() else {
            return Err(SessionError::Protocol(format!(
                "queryEnumSearchResult: the enum {ty} is not in types once"
            )));
        };
        let t = enums::enum_type(md)?;
        let req = body::zstd_compress(&enums::search_request(t.clsid, text));
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "queryEnumSearchResult",
            "POST",
            "/e1cib/logForm?cmd=queryEnumSearchResult",
            &h,
            &req,
            &[200],
        )?;
        let result = enums::parse_search_answer(&Self::decoded(&resp)?)?;
        if result != "standardListAlways" {
            return Err(SessionError::Protocol(format!(
                "queryEnumSearchResult: the answer {result:?} was not observed"
            )));
        }
        let texts = self.enum_texts(&t)?;
        let typed = text.to_lowercase();
        t.names
            .iter()
            .zip(texts)
            .filter(|(_, shown)| shown.to_lowercase().starts_with(&typed))
            .map(|(name, _)| {
                EnumRef::new(ty.clone(), name)
                    .map_err(|e| SessionError::Protocol(format!("queryEnumSearchResult: {e}")))
            })
            .collect()
    }

    pub fn enum_presentations(
        &mut self,
        enums: &[EnumRef],
    ) -> Result<EnumPresentations, SessionError> {
        let types = if enums.iter().any(|e| !e.is_empty()) {
            self.session_types("enumeration values")?
        } else {
            Vec::new()
        };
        let plan = enums::plan(enums, &enums::enum_index(&types))?;
        let mut texts = Vec::with_capacity(plan.types.len());
        for t in &plan.types {
            texts.push(self.enum_texts(t)?);
        }
        let mut items = Vec::with_capacity(plan.values.len());
        for (e, state) in plan.values {
            let p = match state {
                Err(p) => p,
                Ok(at) => {
                    let text = texts
                        .get(at.ty)
                        .and_then(|t| t.get(at.pos))
                        .ok_or_else(|| {
                            SessionError::Protocol(format!(
                                "types/view/values: no text for {}({})",
                                e.type_name(),
                                e.name()
                            ))
                        })?;
                    enums::EnumPresentation::Synonym(text.clone())
                }
            };
            items.push((e, p));
        }
        Ok(EnumPresentations::new(items))
    }

    fn module_defs(&mut self, conf: &str, module_id: &str) -> Result<Vec<u8>, SessionError> {
        if let Some(known) = self.module_members.get(module_id) {
            return Ok(known.clone());
        }
        let qid = percent_encode(module_id);
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "modules/defs?id",
            "GET",
            &format!("/e1cib/modules/defs?sysver={sysver}&confver={conf}&lm=2&id={qid}"),
            &h,
            &[],
            &[200],
        )?;
        let body = Self::decoded(&resp)?;
        if crate::info::parse_members(&body).is_ok() {
            self.module_members
                .insert(module_id.to_string(), body.clone());
        }
        Ok(body)
    }

    pub fn server_module_members(
        &mut self,
        id: &ModuleId,
    ) -> Result<Vec<crate::info::Member>, SessionError> {
        let conf = self.config_version()?;
        let body = self.module_defs(&conf, id.as_str())?;
        Ok(crate::info::parse_members(&body)?)
    }

    pub fn server_module_call(
        &mut self,
        id: &ModuleId,
        method: &str,
        params: &[Value],
    ) -> Result<CallValues, SessionError> {
        self.server_module_call_flagged(id, method, params)
            .map(|(v, _)| v)
    }

    pub fn server_module_call_with_messages(
        &mut self,
        id: &ModuleId,
        method: &str,
        params: &[Value],
    ) -> Result<(CallValues, Vec<crate::write::UserMessage>), SessionError> {
        let (values, left) = self.server_module_call_flagged(id, method, params)?;
        let messages = if left {
            self.user_messages().unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok((values, messages))
    }

    fn server_module_call_flagged(
        &mut self,
        id: &ModuleId,
        method: &str,
        params: &[Value],
    ) -> Result<(CallValues, bool), SessionError> {
        let qid = percent_encode(id.as_str());
        let call_body = body::zstd_compress(&xml::build_call_request(method, params)?);
        let (answer, left) = self.call_sent_flagged(
            "modules/call",
            &format!("/e1cib/modules/call?id={qid}"),
            &call_body,
            true,
        )?;
        let values = xml::parse_call_answer(&answer).map_err(|e| SessionError::Sent {
            step: "modules/call",
            error: e.to_string(),
        })?;
        Ok((values, left))
    }

    pub(crate) fn config_version(&self) -> Result<String, SessionError> {
        self.info
            .as_ref()
            .ok_or_else(|| SessionError::Protocol("not logged in".into()))?
            .config
            .clone()
            .ok_or_else(|| SessionError::Protocol("login response had no config".into()))
    }

    pub fn clear_history(&mut self) -> Result<(), SessionError> {
        let body = crate::body::zstd_compress(clear_history_body().as_bytes());
        let h = self.headers("application/xml", true, true);
        self.step(
            "history",
            "POST",
            "/e1cib/history?cmd=clearAllHistory",
            &h,
            &body,
            &[200],
        )?;
        Ok(())
    }

    pub fn take_stray_messages(&mut self) -> Vec<crate::write::UserMessage> {
        std::mem::take(&mut self.stray_messages)
    }

    pub fn conf_caption(&self) -> Option<&str> {
        self.conf_caption.as_deref()
    }

    pub fn has_home_page(&self) -> bool {
        self.home_page
    }

    pub fn desktop_avail_form_count(&self) -> u32 {
        self.desktop_avail_form_count
    }

    pub fn interface_variant(&self) -> Option<&str> {
        self.interface_variant.as_deref()
    }

    pub fn allows_save_user_data(&self) -> bool {
        self.allow_save_user_data
    }

    pub fn is_interface_85(&self) -> bool {
        self.interface_variant
            .as_deref()
            .is_some_and(|v| v.starts_with("Version8_5"))
    }

    pub(crate) fn iweb(&self) -> u32 {
        if self.is_interface_85() { 64 } else { 16 }
    }

    pub(crate) fn splash_interface_var(&self) -> u32 {
        if self.is_interface_85() { 64 } else { 16 }
    }

    pub fn register_client_notifications(&mut self) -> Result<(), SessionError> {
        if self.notifications_registered {
            return Ok(());
        }
        let h = self.headers("*/*", false, false);
        self.step("cn", "POST", "/e1cib/cn?cmd=register", &h, &[], &[200])?;
        self.notifications_registered = true;
        let seance = self.info.as_ref().and_then(|i| i.seance.clone());
        if let (Some(seance), None) = (seance, &self.notification_poll)
            && let Some(wire) = self.tr.second()
        {
            self.notification_poll = Some(crate::notification_poll::NotificationPoll::open(
                wire, seance,
            )?);
        }
        Ok(())
    }

    pub fn client_notification(
        &self,
        wait: std::time::Duration,
    ) -> Option<crate::notification_poll::Received> {
        self.notification_poll.as_ref()?.take(wait)
    }

    pub fn client_notification_came(&self, wait: std::time::Duration) -> bool {
        self.notification_poll
            .as_ref()
            .is_some_and(|p| p.wait(wait))
    }

    pub fn waits_in_background(&self) -> bool {
        self.notification_poll.is_some()
    }

    fn end_notifications(&mut self) {
        let Some(mut poll) = self.notification_poll.take() else {
            return;
        };
        poll.ask_to_stop();
        let h = self.headers("*/*", false, false);
        if self
            .exchange_step("cn", "DELETE", "/e1cib/cn?cmd=poll", &h, &[], &[200, 204])
            .is_ok_and(|r| r.status < 400)
        {
            poll.finish();
        }
    }

    pub fn client_notifications_registered(&self) -> bool {
        self.notifications_registered
    }

    pub fn poll_client_notification(
        &mut self,
        timeout_ms: u64,
    ) -> Result<Option<Vec<u8>>, SessionError> {
        let seance = self
            .info
            .as_ref()
            .and_then(|i| i.seance.clone())
            .ok_or_else(|| SessionError::Protocol("cn?cmd=poll: no session".into()))?;
        let h: Vec<(String, String)> = vec![
            ("User-Agent".into(), "1CV8C".into()),
            ("Accept".into(), "application/xml".into()),
            ("1C-ApplicationName".into(), "1CV8C".into()),
        ];
        let path = format!("/e1csys/cn?cmd=poll&timeout={timeout_ms}&seance={seance}");
        let resp = self.step("cn", "GET", &path, &h, &[], &[200, 204])?;
        if resp.status == 204 {
            return Ok(None);
        }
        Ok(Some(Self::decoded(&resp)?))
    }

    fn about(&mut self) -> Result<Vec<u8>, SessionError> {
        let h = self.headers("application/xml", false, false);
        let resp = self.step("about", "GET", "/e1cib/about", &h, &[], &[200])?;
        Self::decoded(&resp)
    }

    pub fn run_call(
        &mut self,
        call: &str,
        params: &[Value],
        cold: bool,
    ) -> Result<CallResult, SessionError> {
        let pro = self.prologue(cold)?;
        let result = self.module_call(&pro, call, params)?;
        let h = self.headers("application/xml", false, false);
        let _ = self.step("about", "GET", "/e1cib/about", &h, &[], &[200]);
        Ok(result)
    }

    pub fn start_call(&mut self, call: &str, params: &[Value]) -> Result<FormCall, SessionError> {
        let pro = self.prologue(true)?;
        self.start_sent = true;
        let returned = self.module_call(&pro, call, params)?.ret;
        self.started = Some(pro);
        Ok(FormCall {
            procedure: call.to_string(),
            returned,
        })
    }

    pub fn client_start(&mut self) -> Result<crate::formcall::FormRun, SessionError> {
        let pro = self.prologue(true)?;
        self.start_sent = true;
        let mut run = crate::formcall::FormRun::detached(&pro.conf, &pro.defs);
        if let Ok(types) = self.session_types("the reference types of the client code") {
            run.set_types(types);
        }
        self.started = Some(pro);
        Ok(run)
    }

    fn module_call(
        &mut self,
        pro: &Prologue,
        call: &str,
        params: &[Value],
    ) -> Result<CallResult, SessionError> {
        let conf = pro.conf.as_str();
        let modules = xml::parse_server_modules(&pro.defs)?;
        let (module, func) = match call.rsplit_once('.') {
            Some((m, f)) => (m.to_string(), f.to_string()),
            None => (String::new(), call.to_string()),
        };
        let module = if module.is_empty() {
            modules
                .first()
                .map(|(code, _)| code.clone())
                .ok_or_else(|| SessionError::Protocol("server listed no modules".into()))?
        } else {
            module
        };
        let module_id = modules
            .iter()
            .find(|(code, _)| module_named(code, &module))
            .map(|(_, id)| id.clone())
            .ok_or_else(|| SessionError::Protocol(format!("no server module {module}")))?;
        let members = xml::parse_module_members(&self.module_defs(conf, &module_id)?)?;
        let qid = percent_encode(&module_id);

        let call_body = body::zstd_compress(&xml::build_call_request(&func, params)?);
        let path = format!("/e1cib/modules/call?id={qid}");
        let answer = self.call_sent("modules/call", &path, &call_body, true)?;
        let values = xml::parse_call_answer(&answer).map_err(|e| SessionError::Sent {
            step: "modules/call",
            error: e.to_string(),
        })?;
        Ok(CallResult {
            members,
            ret: values.ret,
            params: values.params,
            not_returned: values.not_returned,
        })
    }

    pub fn auth_settings(&mut self) -> Result<AuthSettings, SessionError> {
        let mut h = self.headers("*/*", false, false);
        h.push((
            "Content-Type".into(),
            "application/x-www-form-urlencoded".into(),
        ));
        let resp = self.step(
            "additionalAuthSettings",
            "POST",
            "/e1cib/additionalAuthSettings?version=1",
            &h,
            &[],
            &[200],
        )?;
        let body = body::decode_bounded(
            &resp.body,
            resp.header("content-encoding"),
            crate::auth::MAX_ANSWER as u64,
        )
        .map_err(|e| match e {
            body::BodyError::TooLarge => SessionError::AuthSettings(AuthSettingsError::TooLarge),
            e => e.into(),
        })?;
        Ok(AuthSettings::parse(&body)?)
    }

    pub fn run_info(&mut self, opts: InfoOptions) -> Result<InfoView, SessionError> {
        let pro = self.prologue(true)?;
        let conf = pro.conf.as_str();
        let mut members = Vec::new();
        if opts.members {
            for (code, id) in xml::parse_server_modules(&pro.defs)? {
                let body = self.module_defs(conf, &id)?;
                members.push((code, body));
            }
        }
        let about = self.about()?;
        let (auth_settings, auth_settings_error) = if opts.auth_settings {
            match self.auth_settings() {
                Ok(a) => (Some(a), None),
                Err(e) => (None, Some(e)),
            }
        } else {
            (None, None)
        };
        let mut cmi = None;
        if opts.sections {
            let sysver = self.version.clone();
            let h = self.headers("application/xml", false, false);
            let resp = self.step(
                "cmiStartData",
                "GET",
                &format!("/e1cib/cmi/cmiStartData?sysver={sysver}&confver={conf}"),
                &h,
                &[],
                &[200],
            )?;
            cmi = Some(Self::decoded(&resp)?);
        }
        let mut info = ServerInfo::from_answers(&Answers {
            login: &self.login_body,
            types: pro.types.as_deref(),
            start_info: &pro.start_info,
            defs: &pro.defs,
            members: &members,
            about: &about,
            cmi: cmi.as_deref(),
        })?;
        info.auth_settings = auth_settings;
        Ok(InfoView {
            info,
            auth_settings_error,
        })
    }

    pub fn run_metadata(&mut self) -> Result<Metadata, SessionError> {
        Ok(self.run_metadata_with(MetadataOptions::default())?.metadata)
    }

    pub fn run_metadata_with(
        &mut self,
        opts: MetadataOptions,
    ) -> Result<MetadataView, SessionError> {
        let mut metadata = self.metadata_answers()?;
        if opts.attributes {
            self.attributes_of(&mut metadata)?;
        }
        let mut enum_synonyms_error = None;
        if opts.enum_synonyms {
            match self.enum_synonyms_of(&metadata.types) {
                Ok(all) => {
                    for (i, texts) in all {
                        if let Some(t) = metadata.types.get_mut(i) {
                            for (v, text) in t.values.iter_mut().zip(texts) {
                                v.synonym = Some(text);
                            }
                        }
                    }
                }
                Err(e) => enum_synonyms_error = Some(e),
            }
        }
        Ok(MetadataView {
            metadata,
            enum_synonyms_error,
        })
    }

    fn attributes_of(&mut self, metadata: &mut Metadata) -> Result<(), SessionError> {
        let info = self
            .info
            .clone()
            .ok_or_else(|| SessionError::Protocol("not logged in".into()))?;
        let conf = info
            .config
            .ok_or_else(|| SessionError::Protocol("login response had no config".into()))?;
        let roles = info.roles_id.unwrap_or_else(|| "0".to_string());
        let uuids = metadata.md_uuids();
        let mut broken = false;
        for i in 0..metadata.types.len() {
            let Some(kind) = metadata.types[i].kind.form_kind() else {
                continue;
            };
            let found = uuids
                .iter()
                .find(|(j, _)| *j == i)
                .map_or(&[][..], |(_, u)| u.as_slice());
            let a = self.form_attributes(kind, found, &conf, &roles, &mut broken, metadata);
            metadata.types[i].attributes = Some(a);
        }
        for i in 0..metadata.objects.len() {
            let Some(kind) = metadata.objects[i].kind.object_form() else {
                continue;
            };
            let found = metadata.objects[i].uuids.clone();
            let a = self.form_attributes(kind, &found, &conf, &roles, &mut broken, metadata);
            metadata.objects[i].attributes = Some(a);
        }
        Ok(())
    }

    fn form_attributes(
        &mut self,
        kind: FormKind,
        uuids: &[String],
        conf: &str,
        roles: &str,
        broken: &mut bool,
        metadata: &mut Metadata,
    ) -> MdAttributes {
        let uuid = match uuids {
            [] => return MdAttributes::NoCommand,
            [one] => one,
            many => {
                return MdAttributes::Ambiguous {
                    uuids: many.to_vec(),
                };
            }
        };
        let form_id = kind.form_id(uuid);
        if *broken {
            return MdAttributes::Failed {
                form_id,
                error: "not asked: an earlier exchange failed".into(),
            };
        }
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let iweb = self.iweb();
        let (step, path) = match kind {
            FormKind::List => (
                "logForm/elements",
                format!(
                    "/e1cib/logForm?sysver={sysver}&cmd=elements&clang={CLANG}&formId={form_id}&confver={conf}\
                     &rolesId={roles}&iweb={iweb}"
                ),
            ),
            _ => (
                "logForm/dataDescrWMethods",
                format!(
                    "/e1cib/logForm?sysver={sysver}&cmd=dataDescrWMethods&formId={form_id}&confver={conf}\
                     &rolesId={roles}"
                ),
            ),
        };
        let resp = match self.step(step, "GET", &path, &h, &[], &ANY_STATUS) {
            Ok(r) => r,
            Err(e) => {
                *broken = true;
                return MdAttributes::Failed {
                    form_id,
                    error: e.to_string(),
                };
            }
        };
        let status = resp.status;
        let read = Self::decoded(&resp)
            .map_err(|e| e.to_string())
            .and_then(|body| {
                let read = match kind {
                    FormKind::List => {
                        crate::metadata::list_columns(&body).map(|columns| MdAttributes::Columns {
                            form_id: form_id.clone(),
                            columns,
                        })
                    }
                    _ => {
                        let mut unrecognized = Vec::new();
                        FormData::from_answer(&body, &mut unrecognized).map(|data| {
                            if status == 200 {
                                metadata.unrecognized.extend(unrecognized);
                            }
                            MdAttributes::Read {
                                form_id: form_id.clone(),
                                data,
                            }
                        })
                    }
                };
                match read {
                    Ok(a) if status == 200 => Ok(a),
                    Ok(_) => Err(format!("HTTP {status}")),
                    Err(e) if status == 200 => Err(e.to_string()),
                    Err(e) => Err(format!("HTTP {status}: {e}")),
                }
            });
        read.unwrap_or_else(|error| MdAttributes::Failed { form_id, error })
    }

    fn enum_synonyms_of(
        &mut self,
        types: &[MdType],
    ) -> Result<Vec<(usize, Vec<String>)>, SessionError> {
        let mut out = Vec::new();
        for (i, t) in types.iter().enumerate() {
            if t.kind != MdKind::Enum || t.values.is_empty() {
                continue;
            }
            out.push((i, self.enum_texts(&enums::enum_type(t)?)?));
        }
        Ok(out)
    }

    fn metadata_answers(&mut self) -> Result<Metadata, SessionError> {
        let pro = self.prologue(true)?;
        let conf = pro.conf.as_str();
        let types = pro
            .types
            .ok_or_else(|| SessionError::Protocol("login response had no types".into()))?;
        let roles = self
            .info
            .as_ref()
            .and_then(|i| i.roles_id.clone())
            .unwrap_or_else(|| "0".to_string());

        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "types/view",
            "GET",
            &format!("/e1cib/types/view?sysver={sysver}&confver={conf}"),
            &h,
            &[],
            &ANY_STATUS,
        )?;
        let view = if resp.status == 200 {
            Some(Self::decoded(&resp)?).filter(|b| !b.is_empty())
        } else {
            None
        };

        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmiStartData",
            "GET",
            &format!(
                "/e1cib/cmi/cmiStartData?sysver={sysver}&confver={conf}&fover={FOVER}&taxi=1&rolesId={roles}\
                 &navVer={ZERO_VER}&subsystemVer={ZERO_VER}&actionVer={ZERO_VER}&clang={CLANG}"
            ),
            &h,
            &[],
            &[200],
        )?;
        let cmi = Self::decoded(&resp)?;
        let tree = Metadata::from_answers(
            &MdAnswers {
                types: &types,
                view: view.as_deref(),
                cmi: &cmi,
                commands: None,
                panel: None,
            },
            None,
        )?;
        let Some(root) = tree.sections.first().map(|s| s.id.clone()) else {
            return Ok(tree);
        };

        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/commands",
            "GET",
            &format!(
                "/e1cib/cmi/commands?subtree=true&fover={FOVER}&categories=1&user=26&fo=true&fragment={root}\
                 &sysver={sysver}&confver={conf}&navVer={ZERO_VER}&rolesId={roles}&clang={CLANG}&taxi=1"
            ),
            &h,
            &[],
            &[200, 204],
        )?;
        let commands = Some(Self::decoded(&resp)?).filter(|b| !b.is_empty());
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/commands/panel",
            "GET",
            &format!(
                "/e1cib/cmi/commands?subtree=true&fover={FOVER}&categories=4&user=26&fo=true&fragment={root}\
                 &sysver={sysver}&confver={conf}&navVer={ZERO_VER}&rolesId={roles}&clang={CLANG}&taxi=1"
            ),
            &h,
            &[],
            &ANY_STATUS,
        )?;
        let (panel, panel_status) = match resp.status {
            200 | 204 => (Some(Self::decoded(&resp)?).filter(|b| !b.is_empty()), None),
            status => (None, Some(status)),
        };
        let mut md = Metadata::from_answers(
            &MdAnswers {
                types: &types,
                view: view.as_deref(),
                cmi: &cmi,
                commands: commands.as_deref(),
                panel: panel.as_deref(),
            },
            Some(&root),
        )?;
        if let Some(status) = panel_status {
            md.unrecognized.push(crate::info::Unrecognized {
                answer: "cmi/commands/panel",
                name: format!("HTTP {status}"),
            });
        }
        Ok(md)
    }

    pub fn load_cmi(&mut self) -> Result<Vec<crate::metadata::MdSection>, SessionError> {
        let conf = self.config_version()?;
        let roles = self
            .info
            .as_ref()
            .and_then(|i| i.roles_id.clone())
            .unwrap_or_else(|| "0".to_string());
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmiStartData",
            "GET",
            &format!(
                "/e1cib/cmi/cmiStartData?sysver={sysver}&confver={conf}&fover={FOVER}&taxi=1&rolesId={roles}\
                 &navVer={ZERO_VER}&subsystemVer={ZERO_VER}&actionVer={ZERO_VER}&clang={CLANG}"
            ),
            &h,
            &[],
            &[200],
        )?;
        let cmi = Self::decoded(&resp)?;
        let empty_types = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\"/>";
        let tree = Metadata::from_answers(
            &MdAnswers {
                types: empty_types,
                view: None,
                cmi: &cmi,
                commands: None,
                panel: None,
            },
            None,
        )?;
        let Some(root) = tree.sections.first().map(|s| s.id.clone()) else {
            return Ok(tree.sections);
        };
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/commands",
            "GET",
            &format!(
                "/e1cib/cmi/commands?subtree=true&fover={FOVER}&categories=1&user=26&fo=true&fragment={root}\
                 &sysver={sysver}&confver={conf}&navVer={ZERO_VER}&rolesId={roles}&clang={CLANG}&taxi=1"
            ),
            &h,
            &[],
            &[200, 204],
        )?;
        let commands = Some(Self::decoded(&resp)?).filter(|b| !b.is_empty());
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/commands/panel",
            "GET",
            &format!(
                "/e1cib/cmi/commands?subtree=true&fover={FOVER}&categories=4&user=26&fo=true&fragment={root}\
                 &sysver={sysver}&confver={conf}&navVer={ZERO_VER}&rolesId={roles}&clang={CLANG}&taxi=1"
            ),
            &h,
            &[],
            &ANY_STATUS,
        )?;
        let panel = match resp.status {
            200 | 204 => Some(Self::decoded(&resp)?).filter(|b| !b.is_empty()),
            _ => None,
        };
        let md = Metadata::from_answers(
            &MdAnswers {
                types: empty_types,
                view: None,
                cmi: &cmi,
                commands: commands.as_deref(),
                panel: panel.as_deref(),
            },
            Some(&root),
        )?;
        Ok(md.sections)
    }

    pub fn run_modules(&mut self) -> Result<ModuleDefs, SessionError> {
        let pro = self.prologue(true)?;
        Ok(ModuleDefs {
            modules: modules::parse_defs(&pro.defs)?,
            cache: pro.defs_cache,
        })
    }

    pub fn command_by_url(&mut self, link: &str) -> Result<CommandLink, SessionError> {
        let conf = self.config_version()?;
        let sysver = self.version.clone();
        let path: Vec<String> = link.split('/').map(percent_encode).collect();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/url",
            "GET",
            &format!(
                "/e1cib/cmi/url/{}?sysver={sysver}&confver={conf}&fover={FOVER}",
                path.join("/")
            ),
            &h,
            &[],
            &[200],
        )?;
        let body = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&body);
        let text = text.trim_start_matches('\u{feff}');
        command_link(text)
    }

    pub fn form_of_type(&mut self, type_id: &str, kind: u32) -> Result<String, SessionError> {
        let conf = self.config_version()?;
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "logForm/id",
            "GET",
            &format!("/e1cib/logForm/id/{type_id}/{kind}?confver={conf}"),
            &h,
            &[],
            &[200],
        )?;
        let body = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&body);
        let text = text.trim_start_matches('\u{feff}');
        let doc = xml_tree::parse(text)
            .map_err(|e| SessionError::Protocol(format!("logForm/id: {e}")))?;
        doc.root_element()
            .text()
            .map(|t| t.trim().to_string())
            .filter(|t| t.starts_with("urn:form:"))
            .ok_or_else(|| SessionError::Protocol("logForm/id: no id of a form".into()))
    }

    pub fn types_availability(&mut self, type_id: &str) -> Result<bool, SessionError> {
        let body = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
             xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
             xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
             <type>{}</type></request>",
            crate::xml::escape_text(type_id)
        );
        let h = self.headers("application/xml", true, true);
        let req = crate::body::zstd_compress(body.as_bytes());
        let resp = self.step(
            "logForm/queryTypesAvailability",
            "POST",
            "/e1cib/logForm?cmd=queryTypesAvailability",
            &h,
            &req,
            &[200],
        )?;
        let answer = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&answer);
        let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
            .map_err(|e| SessionError::Protocol(format!("queryTypesAvailability: {e}")))?;
        doc.descendants()
            .find(|n| n.tag_name().name() == "avail")
            .and_then(|n| n.text())
            .map(|t| t.trim() == "true")
            .ok_or_else(|| SessionError::Protocol("queryTypesAvailability: no avail".into()))
    }

    pub fn load_table_marks_appearances(&mut self) -> Result<(), SessionError> {
        let body = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
             xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
             <shapesFixedColorsKey>Общее/ФиксированныеЦветаТаблицы/Фигуры</shapesFixedColorsKey>\
             <iconsFixedColorsKey>Общее/ФиксированныеЦветаТаблицы/Значки</iconsFixedColorsKey>\
             <shapesFixedColorsUserKey>Общее/ФиксированныеЦветаТаблицы/Фигуры</shapesFixedColorsUserKey>\
             <iconsFixedColorsUserKey>Общее/ФиксированныеЦветаТаблицы/Значки</iconsFixedColorsUserKey>\
             <shapesKey>Общее/ЦветаТаблицы/Фигуры</shapesKey><iconsKey>Общее/ЦветаТаблицы/Значки</iconsKey></request>";
        let h = self.headers("application/xml", true, true);
        let req = crate::body::zstd_compress(body.as_bytes());
        self.step(
            "table/loadTableMarksAppearances",
            "POST",
            "/e1cib/table?cmd=loadTableMarksAppearances",
            &h,
            &req,
            &[200],
        )?;
        Ok(())
    }

    pub fn new_object_form(&mut self, local: &str) -> Result<String, SessionError> {
        let Some(name) = local.strip_prefix("DocumentRef.") else {
            return Err(crate::FormError::Refused(format!(
                "the creation of a new object of the type {local} from a journal (not observed)"
            ))
            .into());
        };
        let types = self.session_types("the type of the new object")?;
        let type_id = types
            .iter()
            .find(|t| t.kind == crate::metadata::MdKind::Document && t.name == name)
            .map(|t| t.type_id.clone())
            .ok_or_else(|| {
                SessionError::Protocol(format!("no type {local} in the types of the session"))
            })?;
        if !self.types_availability(&type_id)? {
            return Err(crate::FormError::Refused(format!(
                "the user may not create an object of the type {local}"
            ))
            .into());
        }
        self.form_of_type(&type_id, 0)
    }

    pub fn command_handler(&mut self, id: &str) -> Result<CommandHandler, SessionError> {
        let conf = self.config_version()?;
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/handlerEx",
            "GET",
            &format!(
                "/e1cib/cmi/handlerEx/{}?sysver={sysver}&confver={conf}&fover={FOVER}",
                percent_encode(id)
            ),
            &h,
            &[],
            &[200],
        )?;
        let body = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&body);
        let text = text.trim_start_matches('\u{feff}');
        let doc = xml_tree::parse(text)
            .map_err(|e| SessionError::Protocol(format!("cmi/handlerEx: {e}")))?;
        fn child<'a, 'i>(
            n: roxmltree::Node<'a, 'i>,
            name: &str,
        ) -> Option<roxmltree::Node<'a, 'i>> {
            n.children()
                .find(|c| c.is_element() && c.tag_name().name() == name)
        }
        let root = doc.root_element();
        let info = child(root, "moduleInfo");
        let handler = child(root, "nameRu")
            .and_then(|n| n.text())
            .unwrap_or("")
            .to_string();
        let client = child(root, "moduleInfoEx")
            .and_then(|e| child(e, "clnModule"))
            .map(|n| n.text().unwrap_or("").to_string());
        let server = child(root, "moduleInfoEx")
            .and_then(|e| child(e, "mtd"))
            .map(command_server_methods)
            .unwrap_or_default();
        let (Some(client), false) = (client, handler.is_empty()) else {
            return Err(SessionError::Protocol(
                "cmi/handlerEx: no client module or no handler of the command".into(),
            ));
        };
        Ok(CommandHandler {
            id: id.to_string(),
            handler,
            module: info
                .and_then(|n| n.attribute("moduleName"))
                .unwrap_or("")
                .to_string(),
            client,
            server,
        })
    }

    pub fn command_module_call(
        &mut self,
        id: &str,
        method: &str,
        params: &[Value],
    ) -> Result<(CallValues, Vec<crate::write::UserMessage>), SessionError> {
        let call_body = body::zstd_compress(&command_call_request(method, params)?);
        let answer = self.call_sent(
            "cmi/command",
            &format!("/e1cib/cmi/command/{}", percent_encode(id)),
            &call_body,
            true,
        )?;
        let values = xml::parse_call_answer(&answer).map_err(|e| SessionError::Sent {
            step: "cmi/command",
            error: e.to_string(),
        })?;
        let messages = self.user_messages().unwrap_or_default();
        Ok((values, messages))
    }

    pub fn help_object_url(&mut self, name: &str) -> Result<Option<String>, SessionError> {
        let conf = self
            .info
            .as_ref()
            .ok_or_else(|| SessionError::Protocol("not logged in".into()))?
            .config
            .clone()
            .ok_or_else(|| SessionError::Protocol("login response had no config".into()))?;
        let sysver = self.version.clone();
        let h = self.headers("text/plain", false, false);
        let resp = self.step(
            "helpservice/objecturl",
            "GET",
            &format!(
                "/e1cib/helpservice/objecturl/{}?confver={conf}&sysver={sysver}&taxi",
                percent_encode(name)
            ),
            &h,
            &[],
            &[200, 204, 404],
        )?;
        if resp.status != 200 {
            return Ok(None);
        }
        let bytes = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&bytes);
        let trimmed = text.trim_start_matches('\u{feff}').trim();
        Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
    }

    pub fn help_contents(&mut self) -> Result<Vec<(String, String, String, bool)>, SessionError> {
        let conf = self
            .info
            .as_ref()
            .ok_or_else(|| SessionError::Protocol("not logged in".into()))?
            .config
            .clone()
            .ok_or_else(|| SessionError::Protocol("login response had no config".into()))?;
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "helpservice/contents",
            "GET",
            &format!("/e1cib/helpservice/contents?confver={conf}&sysver={sysver}&taxi"),
            &h,
            &[],
            &[200, 204, 404],
        )?;
        if resp.status != 200 {
            return Ok(Vec::new());
        }
        let bytes = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&bytes);
        let xml = text.trim_start_matches('\u{feff}');
        let Ok(doc) = xml_tree::parse(xml) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for item in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "item")
        {
            let vals: Vec<String> = item
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "v")
                .map(|c| c.text().unwrap_or_default().to_string())
                .collect();
            if vals.len() >= 4 {
                out.push((
                    vals[0].clone(),
                    vals[1].clone(),
                    vals[2].clone(),
                    vals[3] == "true",
                ));
            }
        }
        Ok(out)
    }

    pub fn help_topic(&mut self, path: &str) -> Result<Option<String>, SessionError> {
        let conf = self
            .info
            .as_ref()
            .ok_or_else(|| SessionError::Protocol("not logged in".into()))?
            .config
            .clone()
            .ok_or_else(|| SessionError::Protocol("login response had no config".into()))?;
        let sysver = self.version.clone();
        let h = self.headers("*/*", false, false);
        let encoded: Vec<String> = path.split('/').map(percent_encode).collect();
        let resp = self.step(
            "helpservice/topics",
            "GET",
            &format!(
                "/e1cib/helpservice/topics/{}?confver={conf}&sysver={sysver}&taxi",
                encoded.join("/")
            ),
            &h,
            &[],
            &[200, 204, 404],
        )?;
        if resp.status != 200 {
            return Ok(None);
        }
        let bytes = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&bytes);
        Ok(Some(text.trim_start_matches('\u{feff}').to_string()))
    }

    pub fn help_load_settings(&mut self) -> Result<Option<Vec<u8>>, SessionError> {
        let h = self.headers("application/xml", false, false);
        let key: Vec<String> = "Общее/НастройкиСправки"
            .split('/')
            .map(percent_encode)
            .collect();
        let resp = self.step(
            "userSettings/load",
            "GET",
            &format!(
                "/e1cib/userSettings?objectKey={}&cmd=load&storageKind=0&settingsKey",
                key.join("/")
            ),
            &h,
            &[],
            &[200, 204, 404],
        )?;
        if resp.status != 200 {
            return Ok(None);
        }
        let bytes = Self::decoded(&resp)?;
        Ok((!bytes.is_empty()).then_some(bytes))
    }

    pub fn module_source(&mut self, id: &ModuleId) -> Result<ModuleSource, SessionError> {
        let conf = self
            .info
            .as_ref()
            .ok_or_else(|| SessionError::Protocol("not logged in".into()))?
            .config
            .clone()
            .ok_or_else(|| SessionError::Protocol("login response had no config".into()))?;
        if let Some(known) = self.module_sources.get(id.as_str()) {
            return Ok(known.clone());
        }
        let qid = percent_encode(id.as_str());
        let sysver = self.version.clone();
        let h = self.headers("text/plain", false, false);
        let resp = self.step(
            "modules/src",
            "GET",
            &format!("/e1cib/modules/src?sysver={sysver}&confver={conf}&lm=2&id={qid}"),
            &h,
            &[],
            &[200],
        )?;
        let content_type = modules::check_source_type(resp.header("content-type"))?;
        let source = ModuleSource {
            id: id.clone(),
            text: Self::decoded(&resp)?,
            content_type,
            cache: http_cache(&resp),
        };
        self.module_sources
            .insert(id.as_str().to_string(), source.clone());
        Ok(source)
    }

    fn write_sheet_file(
        &mut self,
        form: &OpenedForm,
        attributes: &[FormAttribute],
        sheets: &mut [ReportSheet],
        file: &FileWanted,
    ) -> Result<(), SessionError> {
        let [i] = writable(attributes, sheets, file.attribute.as_deref())[..] else {
            return Ok(());
        };
        let Some(one) = sheets.get_mut(i) else {
            return Ok(());
        };
        one.file =
            Some(self.sheet_file((&form.remote_key, &form.fid), one.position, file.file_type)?);
        Ok(())
    }

    pub fn run_report(&mut self, opts: ReportOptions) -> Result<ReportView, SessionError> {
        let init = match opts.init {
            Some((call, params)) => Some(self.start_call(call, params)?),
            None => None,
        };
        let pro = self.prologue(true)?;
        let roles = self
            .info
            .as_ref()
            .and_then(|i| i.roles_id.clone())
            .unwrap_or_else(|| "0".to_string());
        let key = match opts.reference {
            Some(r) if opts.form.is_empty() => crate::object::form_key(r)?,
            _ => opts.form.to_string(),
        };
        let opts = ReportOptions { form: &key, ..opts };
        let params: Vec<(String, Value)> = opts
            .reference
            .map(|r| (OBJECT_KEY_PARAM.to_string(), Value::Ref(r.clone())))
            .into_iter()
            .chain(opts.open_params.iter().cloned())
            .collect();
        let (mut form, mut body) =
            self.open_form_with(&report::query_request_values(opts.form, &params)?)?;
        if let Some(name) = opts.dcs.and_then(|d| d.variant) {
            let wanted = dcs::read_variants(&body).and_then(|(current, list)| {
                let key = dcs::variant_key(&list, name)?;
                Ok((current.is_some_and(|c| c.key == key), key))
            });
            let key = match wanted {
                Ok((true, _)) => None,
                Ok((false, key)) => Some(key),
                Err(e) => {
                    let _ = self.close_form(&form.fid);
                    return Err(e.into());
                }
            };
            if let Some(key) = key {
                self.close_form(&form.fid)?;
                (form, body) = self.open_report_form(opts.form, &[(dcs::VARIANT_PARAM, &key)])?;
                let opened = dcs::read_variants(&body).and_then(|(current, _)| match current {
                    Some(c) if c.key == key => Ok(()),
                    c => Err(dcs::DcsError::VariantNotOpened {
                        asked: key.clone(),
                        got: c.map(|c| c.key).unwrap_or_default(),
                    }),
                });
                if let Err(e) = opened {
                    let _ = self.close_form(&form.fid);
                    return Err(e.into());
                }
            }
        }
        let file = opts.file;
        let mut outcome = self.report_of(&form, &body, &pro, &roles, opts);
        if let Ok(parts) = &outcome
            && let Some(slot) = &parts.pending
        {
            if let Some(f) = file {
                slot.set_file(f.into());
            }
            let parts = outcome?;
            return Ok(ReportView {
                form,
                attributes: parts.attributes,
                sheets: Vec::new(),
                dcs: parts.dcs,
                init,
                calls: Vec::new(),
                messages: Vec::new(),
                warnings: parts.warnings,
                states: Vec::new(),
                recipe: None,
                pending: parts.pending,
            });
        }
        if let (Ok(parts), Some(f)) = (&mut outcome, file)
            && let Err(e) =
                self.write_sheet_file(&form, &parts.attributes, &mut parts.sheets, &f.into())
        {
            outcome = Err(e);
        }
        let closed = self.close_form(&form.fid);
        let parts = outcome?;
        closed?;
        Ok(ReportView {
            form,
            attributes: parts.attributes,
            sheets: parts.sheets,
            dcs: parts.dcs,
            init,
            calls: parts.calls,
            messages: parts.messages,
            warnings: parts.warnings,
            states: parts.states,
            recipe: parts.recipe,
            pending: None,
        })
    }

    pub fn finish_report_by_recipe(
        &mut self,
        mut view: ReportView,
        pending: PendingReport,
    ) -> Result<ReportView, SessionError> {
        let form = pending.run.opened_form().clone();
        let mut warnings = std::mem::take(&mut view.warnings);
        warnings.extend(pending.run.view().warnings.iter().cloned());
        let file = pending.file.clone();
        let mut outcome = self.recipe_calls(&form, pending, warnings);
        if let (Ok(parts), Some(f)) = (&mut outcome, &file)
            && let Err(e) = self.write_sheet_file(&form, &view.attributes, &mut parts.sheets, f)
        {
            outcome = Err(e);
        }
        let closed = self.close_form(&form.fid);
        let parts = outcome?;
        closed?;
        view.sheets = parts.sheets;
        view.dcs = parts.dcs;
        view.calls = parts.calls;
        view.messages = parts.messages;
        view.warnings = parts.warnings;
        view.states = parts.states;
        view.recipe = parts.recipe;
        Ok(view)
    }

    pub fn finish_report_by_client(
        &mut self,
        mut view: ReportView,
        pending: PendingReport,
        run: &crate::formcall::FormRun,
    ) -> Result<ReportView, SessionError> {
        let form = run.opened_form().clone();
        let fid = form.fid.clone();
        let outcome = (|| {
            let mut sheets: Vec<ReportSheet> = Vec::new();
            for answer in run.sheet_answers() {
                for sheet in self.sheets_of(answer, pending.limits)? {
                    match sheets.iter_mut().find(|s| s.position == sheet.position) {
                        Some(old) => *old = sheet,
                        None => sheets.push(sheet),
                    }
                }
            }
            if sheets.is_empty() {
                return Err(SessionError::from(ReportError::ClientNoDocument {
                    states: run.states().to_vec(),
                }));
            }
            if let Some(f) = &pending.file {
                self.write_sheet_file(&form, &view.attributes, &mut sheets, f)?;
            }
            Ok(sheets)
        })();
        let mut warnings = std::mem::take(&mut view.warnings);
        warnings.extend(run.view().warnings.iter().cloned());
        if pending.details {
            warnings.push(
                "the details of the cells are not read: the report was generated by the client code of the form \
                 (not implemented)"
                    .to_string(),
            );
        }
        let messages = match &outcome {
            Ok(_) => self.messages_or_warning(&mut warnings),
            Err(_) => Vec::new(),
        };
        let closed = self.close_form(&fid);
        view.sheets = outcome?;
        closed?;
        view.dcs = Some(DcsView {
            form: pending.dcs_form,
            details: Vec::new(),
            drilldown: None,
        });
        view.messages = messages;
        view.warnings = warnings;
        Ok(view)
    }

    fn open_report_form(
        &mut self,
        key: &str,
        params: &[(&str, &str)],
    ) -> Result<(OpenedForm, Vec<u8>), SessionError> {
        self.open_form_with(&report::query_request_with(key, params))
    }

    fn open_form_with(&mut self, request: &[u8]) -> Result<(OpenedForm, Vec<u8>), SessionError> {
        let body = body::zstd_compress(request);
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "logForm/query",
            "POST",
            "/e1cib/logForm?cmd=query",
            &h,
            &body,
            &[200],
        )?;
        let body = Self::decoded(&resp)?;
        match report::read_opened(&body) {
            Ok(f) => Ok((f, body)),
            Err(e) => {
                if let Some(fid) = report::fid_of(&body) {
                    let _ = self.close_form(&fid);
                }
                Err(e.into())
            }
        }
    }

    fn report_of(
        &mut self,
        form: &OpenedForm,
        query: &[u8],
        pro: &Prologue,
        roles: &str,
        opts: ReportOptions,
    ) -> Result<ReportParts, SessionError> {
        let conf = pro.conf.as_str();
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "logForm/dataDescrWMethods",
            "GET",
            &format!(
                "/e1cib/logForm?sysver={sysver}&cmd=dataDescrWMethods&formId={}&confver={conf}&rolesId={roles}",
                crate::object::form_id_query(&form.id)
            ),
            &h,
            &[],
            &[200],
        )?;
        let descr = Self::decoded(&resp)?;
        let mut attributes = report::read_attributes(&descr)?;
        if let Some(d) = opts.dcs {
            let dcs_form = match dcs::read_form(query, &descr, &attributes) {
                Ok(f) => f,
                Err(dcs::DcsError::NoComposer) if !d.generate => {
                    return Ok(ReportParts {
                        attributes,
                        ..Default::default()
                    });
                }
                Err(e) => return Err(e.into()),
            };
            if !d.generate {
                return Ok(ReportParts {
                    attributes,
                    dcs: Some(DcsView {
                        form: dcs_form,
                        details: Vec::new(),
                        drilldown: None,
                    }),
                    ..Default::default()
                });
            }
            let composed = self.compose(form, opts.form, &dcs_form, d, opts.limits);
            let (sheets, details, drilldown) = match (composed, d.recipe) {
                (Err(SessionError::Dcs(dcs::DcsError::NoDocument)), Some(find)) => {
                    return self.generate_by_recipe(
                        form,
                        (query, pro),
                        attributes,
                        dcs_form,
                        d,
                        find,
                        opts.limits,
                    );
                }
                (composed, _) => composed?,
            };
            return Ok(ReportParts {
                attributes,
                sheets,
                dcs: Some(DcsView {
                    form: dcs_form,
                    details,
                    drilldown,
                }),
                ..Default::default()
            });
        }
        let mut warnings = Vec::new();
        let opened = self.opened_sheets(query, &mut attributes, opts.limits);
        let mut sheets = match (opened, opts.call.is_some()) {
            (Ok(s), _) => s,
            (Err(e), false) => return Err(e),
            (Err(e), true) => {
                warnings.push(format!(
                    "the documents of the opened form were not read: {e}"
                ));
                Vec::new()
            }
        };
        let Some((procedure, params)) = opts.call else {
            let messages = self.messages_or_warning(&mut warnings);
            return Ok(ReportParts {
                attributes,
                sheets,
                messages,
                warnings,
                ..Default::default()
            });
        };
        let edits = if opts.attributes.is_empty() {
            Vec::new()
        } else {
            let types = self.session_types("the values of the attributes of the form")?;
            report::attribute_edits(&attributes, opts.attributes, &types)?
        };
        let mut pchs = Some(report::attributes_pchs(&edits));
        let mut calls = Vec::new();
        let mut states = Vec::new();
        for b in opts.before {
            let p = pchs
                .take()
                .unwrap_or_else(|| report::EMPTY_PCHS.to_string());
            let (returned, _) =
                self.form_call(form, b, &[], &p, opts.limits, &mut sheets, &mut states)?;
            calls.push(FormCall {
                procedure: b.clone(),
                returned,
            });
        }
        let p = pchs
            .take()
            .unwrap_or_else(|| report::EMPTY_PCHS.to_string());
        let (returned, changed) = self.form_call(
            form,
            procedure,
            params,
            &p,
            opts.limits,
            &mut sheets,
            &mut states,
        )?;
        let started = !matches!(returned, Some(Value::Bool(false))) && !changed;
        calls.push(FormCall {
            procedure: procedure.to_string(),
            returned,
        });
        if let (Some(poll), true) = (opts.poll, started) {
            self.poll_form(
                form,
                poll,
                opts.limits,
                &mut sheets,
                &mut calls,
                &mut states,
            )?;
        }
        let messages = self.messages_or_warning(&mut warnings);
        Ok(ReportParts {
            attributes,
            sheets,
            dcs: None,
            calls,
            messages,
            warnings,
            states,
            recipe: None,
            pending: None,
        })
    }

    fn opened_sheets(
        &mut self,
        query: &[u8],
        attributes: &mut Vec<FormAttribute>,
        limits: SheetLimits,
    ) -> Result<Vec<ReportSheet>, SessionError> {
        let added = report::read_added_attributes(query, attributes.len())?;
        attributes.extend(added);
        let mut count = CellCount::default();
        let opened = report::read_opened_sheets(query, attributes, limits, &mut count)?;
        self.fill_sheets(opened, limits, &mut count)
    }

    fn messages_or_warning(
        &mut self,
        warnings: &mut Vec<String>,
    ) -> Vec<crate::write::UserMessage> {
        match self.user_messages() {
            Ok(m) => m,
            Err(e) => {
                warnings.push(format!("the messages to the user were not read: {e}"));
                Vec::new()
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn form_call(
        &mut self,
        form: &OpenedForm,
        procedure: &str,
        params: &[Value],
        pchs: &str,
        limits: SheetLimits,
        sheets: &mut Vec<ReportSheet>,
        states: &mut Vec<String>,
    ) -> Result<(Option<Value>, bool), SessionError> {
        let body = body::zstd_compress(&report::call_request_with(form, procedure, params, pchs)?);
        let answer = self.call_once("logForm/call", "/e1cib/logForm?cmd=call", &body)?;
        let returned = report::read_call_return(&answer).map_err(|e| match e {
            e @ ReportError::Answer(crate::answer::AnswerError::Exception { .. }) => {
                SessionError::from(e)
            }
            e => SessionError::Sent {
                step: "logForm/call",
                error: e.to_string(),
            },
        })?;
        *states = report::read_states(&answer);
        let changed = self.sheets_of(&answer, limits)?;
        let any = !changed.is_empty();
        for sheet in changed {
            match sheets.iter_mut().find(|s| s.position == sheet.position) {
                Some(old) => *old = sheet,
                None => sheets.push(sheet),
            }
        }
        Ok((returned, any))
    }

    #[allow(clippy::too_many_arguments)]
    fn generate_by_recipe(
        &mut self,
        form: &OpenedForm,
        (query, pro): (&[u8], &Prologue),
        attributes: Vec<FormAttribute>,
        dcs_form: dcs::DcsForm,
        d: DcsOptions,
        find: crate::recipe::RecipeFinder,
        limits: SheetLimits,
    ) -> Result<ReportParts, SessionError> {
        if d.drilldown.is_some() {
            return Err(ReportError::RecipeDrillDown.into());
        }
        let types = self.session_types("the types of the values of the form")?;
        let run = self.form_in((&pro.conf, &pro.defs), query, types, None, true, true)?;
        let recipe = (find.0)(&run).map_err(ReportError::NoRecipe)?;
        if !d.client
            && let Some(why) = &recipe.unknown
        {
            return Err(ReportError::NoRecipe(why.clone()).into());
        }
        let pending = PendingReport {
            run,
            recipe,
            dcs_form,
            details: d.details,
            timeout: d.timeout,
            limits,
            file: None,
        };
        if d.client {
            return Ok(ReportParts {
                attributes,
                dcs: None,
                pending: Some(PendingSlot::new(pending)),
                ..Default::default()
            });
        }
        let warnings = pending.run.view().warnings.clone();
        let mut parts = self.recipe_calls(form, pending, warnings)?;
        parts.attributes = attributes;
        Ok(parts)
    }

    fn recipe_calls(
        &mut self,
        form: &OpenedForm,
        pending: PendingReport,
        mut warnings: Vec<String>,
    ) -> Result<ReportParts, SessionError> {
        let PendingReport {
            recipe,
            dcs_form,
            details,
            timeout,
            limits,
            ..
        } = pending;
        if let Some(why) = &recipe.unknown {
            return Err(ReportError::NoRecipe(why.clone()).into());
        }
        let (mut sheets, mut states, mut calls) = (Vec::new(), Vec::new(), Vec::new());
        let (returned, changed) = self.form_call(
            form,
            &recipe.start,
            &recipe.params,
            report::EMPTY_PCHS,
            limits,
            &mut sheets,
            &mut states,
        )?;
        let refused = matches!(returned, Some(Value::Bool(false)));
        calls.push(FormCall {
            procedure: recipe.start.clone(),
            returned,
        });
        if !refused && !changed {
            let poll = Poll {
                procedure: &recipe.poll.procedure,
                running: recipe.poll.running.as_deref(),
                timeout: timeout.unwrap_or(GENERATION_TIMEOUT),
            };
            self.poll_form(form, poll, limits, &mut sheets, &mut calls, &mut states)?;
        }
        if sheets.is_empty() {
            return Err(ReportError::RecipeNoDocument {
                start: recipe.start.clone(),
                refused,
                states,
            }
            .into());
        }
        if details {
            warnings.push(
                "the details of the cells are not read: the report was generated by the client code of the form \
                 (not implemented)"
                    .to_string(),
            );
        }
        let messages = self.messages_or_warning(&mut warnings);
        Ok(ReportParts {
            attributes: Vec::new(),
            sheets,
            dcs: Some(DcsView {
                form: dcs_form,
                details: Vec::new(),
                drilldown: None,
            }),
            calls,
            messages,
            warnings,
            states,
            recipe: Some(recipe),
            pending: None,
        })
    }

    fn poll_form(
        &mut self,
        form: &OpenedForm,
        poll: Poll,
        limits: SheetLimits,
        sheets: &mut Vec<ReportSheet>,
        calls: &mut Vec<FormCall>,
        states: &mut Vec<String>,
    ) -> Result<(), SessionError> {
        let started = std::time::Instant::now();
        let mut wait = report::Wait::new(POLL_FIRST, POLL_FACTOR, POLL_MAX, poll.timeout);
        let mut polls = 0usize;
        let timeout = |calls: usize| -> SessionError {
            ReportError::PollTimeout {
                procedure: poll.procedure.to_string(),
                seconds: poll.timeout.as_secs(),
                calls,
            }
            .into()
        };
        loop {
            let Some(pause) = wait.next_pause(started.elapsed()) else {
                return Err(timeout(polls));
            };
            (self.sleep)(pause);
            if !wait.may_call(started.elapsed()) {
                return Err(timeout(polls));
            }
            polls += 1;
            let (returned, changed) = self.form_call(
                form,
                poll.procedure,
                &[],
                report::EMPTY_PCHS,
                limits,
                sheets,
                states,
            )?;
            let running =
                !changed && report::poll_running(poll.procedure, returned.as_ref(), poll.running)?;
            calls.push(FormCall {
                procedure: poll.procedure.to_string(),
                returned,
            });
            if !running {
                return Ok(());
            }
        }
    }

    fn compose(
        &mut self,
        form: &OpenedForm,
        key: &str,
        dcs_form: &dcs::DcsForm,
        opts: DcsOptions,
        limits: SheetLimits,
    ) -> Result<ComposedReport, SessionError> {
        let types = if opts.changes.is_empty() {
            dcs::RefTypes::default()
        } else {
            dcs::RefTypes::new(&self.session_types("the values of the report settings")?)
        };
        let nested = dcs::nested_fields(dcs_form, opts.changes, opts.drilldown.map(|d| d.field));
        let extended;
        let dcs_form = if nested.is_empty() {
            dcs_form
        } else {
            extended = self.with_nested_fields(dcs_form, &nested)?;
            &extended
        };
        let mut edits = dcs::resolve(dcs_form, opts.changes, &types)?;
        if let Some(d) = opts.drilldown {
            drilldown::parse_cell(d.cell)?;
            dcs::available_field(dcs_form, d.field, "drill down")?;
        }
        let mut failure = None;
        dcs::settle_searches(&mut edits, dcs_form, |clsid, text| {
            let body = body::zstd_compress(&dcs::search_request(clsid, text));
            let h = self.headers("application/xml", true, true);
            let resp = self.step(
                "logForm/querySearchResult",
                "POST",
                "/e1cib/logForm?cmd=querySearchResult",
                &h,
                &body,
                &[200],
            );
            match resp.and_then(|r| Self::decoded(&r)) {
                Ok(b) => dcs::read_search(&b),
                Err(e) => {
                    failure = Some(e);
                    Ok(Vec::new())
                }
            }
        })
        .map_err(|e| failure.take().unwrap_or(SessionError::Dcs(e)))?;
        let pchs = dcs_form.compose_pchs(&edits)?;
        let timeout = opts.timeout.unwrap_or(GENERATION_TIMEOUT);
        let (sheets, answer) = self.compose_result(form, &pchs, limits, timeout)?;
        if let Some(d) = opts.drilldown {
            return self.drill_down(
                form,
                key,
                dcs_form,
                (&sheets, &answer),
                d,
                (opts.details, timeout),
                limits,
            );
        }
        let details = if opts.details {
            self.details_of(&sheets, &answer, limits)?
        } else {
            Vec::new()
        };
        Ok((sheets, details, None))
    }

    fn with_nested_fields(
        &mut self,
        form: &dcs::DcsForm,
        nested: &[(dcs::FieldUse, String)],
    ) -> Result<dcs::DcsForm, SessionError> {
        let report_type = form
            .report_type
            .clone()
            .ok_or(dcs::DcsError::NoReportType)?;
        let mut out = form.clone();
        for (what, path) in nested {
            let body = body::zstd_compress(&dcs::field_info_request(&report_type, *what, path));
            let h = self.headers("application/xml", true, true);
            let resp = self.step(
                "dcs/getFieldInfo",
                "POST",
                dcs::FIELD_INFO,
                &h,
                &body,
                &[200, 204],
            )?;
            if let Some(a) = dcs::read_field_info(&Self::decoded(&resp)?)? {
                out.add_field(a);
            }
        }
        Ok(out)
    }

    fn details_of(
        &mut self,
        sheets: &[ReportSheet],
        answer: &[u8],
        limits: SheetLimits,
    ) -> Result<Vec<dcs::DetailsItem>, SessionError> {
        let mut details = std::collections::BTreeMap::new();
        let ids: Vec<u32> = sheets
            .iter()
            .flat_map(|s| s.sheet.cells.iter().filter_map(|c| c.details_id))
            .collect();
        if let (true, Some(address)) = (!ids.is_empty(), dcs::details_address(answer)?) {
            for (from, to) in dcs::details_intervals(ids, DETAILS_PER_REQUEST) {
                let body = body::zstd_compress(&dcs::details_request(&address, from, to));
                let h = self.headers("application/xml", true, true);
                let resp = self.step(
                    "dcs/loadDetailsPart",
                    "POST",
                    "/e1cib/dcs?cmd=loadDetailsPart",
                    &h,
                    &body,
                    &[200],
                )?;
                for item in dcs::read_details(&Self::decoded(&resp)?)? {
                    details.entry(item.id).or_insert(item);
                }
                dcs::details_bound(details.len(), limits.cells)?;
            }
        }
        Ok(details.into_values().collect())
    }

    fn compose_result(
        &mut self,
        form: &OpenedForm,
        pchs: &str,
        limits: SheetLimits,
        timeout: std::time::Duration,
    ) -> Result<(Vec<ReportSheet>, Vec<u8>), SessionError> {
        let body = body::zstd_compress(&report::call_request_with(
            form,
            dcs::COMPOSE_RESULT,
            &dcs::compose_params(limits.rows),
            pchs,
        )?);
        let mut answer = self.call_once("logForm/call", "/e1cib/logForm?cmd=call", &body)?;
        let mut sheets = self.sheets_of(&answer, limits)?;
        let started = std::time::Instant::now();
        let mut wait = report::Wait::new(POLL_FIRST, POLL_FACTOR, GENERATION_PAUSE_MAX, timeout);
        while sheets.is_empty() && dcs::generating(&answer) {
            let Some(pause) = wait.next_pause(started.elapsed()) else {
                return Err(dcs::DcsError::GenerationTimeout {
                    seconds: timeout.as_secs(),
                }
                .into());
            };
            (self.sleep)(pause);
            if !wait.may_call(started.elapsed()) {
                return Err(dcs::DcsError::GenerationTimeout {
                    seconds: timeout.as_secs(),
                }
                .into());
            }
            let body = body::zstd_compress(&report::call_request_with(
                form,
                dcs::CHECK_BACKGROUND,
                &[],
                report::EMPTY_PCHS,
            )?);
            answer = self.call_once("logForm/call", "/e1cib/logForm?cmd=call", &body)?;
            sheets = self.sheets_of(&answer, limits)?;
        }
        if sheets.is_empty() {
            return Err(dcs::DcsError::NoDocument.into());
        }
        Ok((sheets, answer))
    }

    #[allow(clippy::too_many_arguments)]
    fn drill_down(
        &mut self,
        form: &OpenedForm,
        key: &str,
        dcs_form: &dcs::DcsForm,
        (sheets, answer): (&[ReportSheet], &[u8]),
        d: DrillDownOptions,
        (details, timeout): (bool, std::time::Duration),
        limits: SheetLimits,
    ) -> Result<ComposedReport, SessionError> {
        let id = drilldown::details_id(sheets.iter().map(|s| &s.sheet), d.cell)?;
        let field = dcs::available_field(dcs_form, d.field, "drill down")?;
        let address = dcs::details_address(answer)?.ok_or(dcs::DcsError::NoDetailsData)?;
        let report_type = dcs_form
            .report_type
            .as_deref()
            .ok_or(dcs::DcsError::NoReportType)?;
        let body = body::zstd_compress(&drilldown::start_request(
            report_type,
            &address,
            id,
            &form.fid,
        ));
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "dcs/startDetailsProcessingExecute",
            "POST",
            drilldown::START,
            &h,
            &body,
            &[200],
        )?;
        let menu = drilldown::read_start(&Self::decoded(&resp)?)?;
        drilldown::check(&menu, &field)?;
        let (details_form, _) =
            self.open_form_with(&drilldown::open_request(key, &address, id, &field))?;
        let outcome = self
            .compose_result(&details_form, report::EMPTY_PCHS, limits, timeout)
            .and_then(|(sheets, answer)| {
                let items = if details {
                    self.details_of(&sheets, &answer, limits)?
                } else {
                    Vec::new()
                };
                Ok((sheets, items))
            });
        let closed = self.close_form(&details_form.fid);
        let (sheets, items) = outcome?;
        closed?;
        Ok((
            sheets,
            items,
            Some(drilldown::DrillDown { id, field, menu }),
        ))
    }

    pub(crate) fn sheets_of(
        &mut self,
        answer: &[u8],
        limits: SheetLimits,
    ) -> Result<Vec<ReportSheet>, SessionError> {
        let mut count = CellCount::default();
        let changed = report::read_call(answer, limits, &mut count)?;
        self.fill_sheets(changed, limits, &mut count)
    }

    fn fill_sheets(
        &mut self,
        changed: Vec<report::ChangedSheet>,
        limits: SheetLimits,
        count: &mut CellCount,
    ) -> Result<Vec<ReportSheet>, SessionError> {
        let mut sheets = Vec::with_capacity(changed.len());
        for c in changed {
            let (sheet, rows_asked) = match c.changes {
                SheetChanges::Full(sheet) => (sheet, false),
                SheetChanges::WithoutContent {
                    key,
                    mut sheet,
                    rows,
                } => {
                    for batch in rows.chunks(ROWS_PER_REQUEST) {
                        let body =
                            body::zstd_compress(&spreadsheet::row_contents_request(&key, batch));
                        let h = self.headers("application/xml", true, true);
                        let resp = self.step(
                            "moxel/getRowContents",
                            "POST",
                            "/e1cib/moxel?cmd=getRowContents",
                            &h,
                            &body,
                            &[200],
                        )?;
                        spreadsheet::read_row_contents(
                            &Self::decoded(&resp)?,
                            batch,
                            &mut sheet,
                            limits,
                            count,
                        )
                        .map_err(ReportError::from)?;
                    }
                    sheet.settle(limits).map_err(ReportError::from)?;
                    (sheet, true)
                }
            };
            sheets.push(ReportSheet {
                position: c.position,
                sheet,
                rows_asked,
                file: None,
            });
        }
        Ok(sheets)
    }

    pub fn logout(&mut self) -> Result<(), SessionError> {
        if self.vrs.is_none() {
            return Ok(());
        }
        if self.timed_out {
            self.tr.set_answer_timeout(Some(LOGOUT_AFTER_TIMEOUT));
        }
        self.end_notifications();
        let mut h = self.headers("*/*", true, false);
        h.push((
            "Content-Type".into(),
            "application/x-www-form-urlencoded".into(),
        ));
        self.step("logout", "POST", "/e1cib/logout", &h, &[], &[200])?;
        Ok(())
    }
}

fn http_cache(resp: &Response) -> HttpCache {
    HttpCache {
        etag: resp.header("etag").map(str::to_string),
        cache_control: resp.header("cache-control").map(str::to_string),
    }
}

fn sid_from_vrs(vrs: &str) -> Result<String, SessionError> {
    let padded = {
        let mut s = vrs.to_string();
        while !s.len().is_multiple_of(4) {
            s.push('=');
        }
        s
    };
    let raw = base64::engine::general_purpose::URL_SAFE
        .decode(padded.as_bytes())
        .map_err(|e| SessionError::Protocol(format!("bad vrs-session: {e}")))?;
    if raw.len() < 36 {
        return Err(SessionError::Protocol(
            "vrs-session shorter than 36 bytes".into(),
        ));
    }
    String::from_utf8(raw[..36].to_vec())
        .map_err(|e| SessionError::Protocol(format!("bad sid: {e}")))
}

fn with_version(query: &str, build: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut set = false;
    for p in query.split('&').filter(|p| !p.is_empty()) {
        if p.starts_with("version=") {
            if !set {
                parts.push(format!("version={build}"));
                set = true;
            }
        } else {
            parts.push(p.to_string());
        }
    }
    if !set {
        parts.push(format!("version={build}"));
    }
    parts.join("&")
}

fn server_build(resp: &Response) -> Option<String> {
    let body = body::decode(&resp.body, resp.header("content-encoding")).unwrap_or_default();
    let text = String::from_utf8_lossy(&body);
    let from_body = text
        .find("<?xml-stylesheet")
        .map(|i| &text[i..])
        .and_then(|pi| pi.find("?>").map(|end| &pi[..end]))
        .and_then(|pi| pi.find("sysver=").map(|i| &pi[i + "sysver=".len()..]))
        .map(|v| v.split(['&', '"', '\'']).next().unwrap_or(""))
        .filter(|v| is_build(v));
    let from_header = || {
        resp.header("server")
            .and_then(|s| s.trim().strip_prefix("1C:Enterprise/"))
            .map(|v| v.split_whitespace().next().unwrap_or(""))
            .filter(|v| is_build(v))
    };
    from_body.or_else(from_header).map(str::to_string)
}

pub fn is_build(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    (2..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLink {
    pub id: String,
    pub param: Vec<String>,
}

pub(crate) fn command_link(text: &str) -> Result<CommandLink, SessionError> {
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| SessionError::Protocol(format!("cmi/url: {e}")))?;
    let root = doc.root_element();
    let id = root
        .attribute("id")
        .map(str::to_string)
        .ok_or_else(|| SessionError::Protocol("cmi/url: no id of the command".into()))?;
    let param = root
        .children()
        .filter(|c| c.has_tag_name("param"))
        .flat_map(|p| p.children().filter(|t| t.has_tag_name("Type")))
        .filter_map(|t| t.text())
        .map(|t| t.trim().to_string())
        .collect();
    Ok(CommandLink { id, param })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandHandler {
    pub id: String,
    pub handler: String,
    pub module: String,
    pub client: String,
    pub server: Vec<crate::formcall::ServerMethod>,
}

pub(crate) fn command_call_request(method: &str, params: &[Value]) -> Result<Vec<u8>, XmlError> {
    let body = String::from_utf8(xml::build_call_request(method, params)?)
        .map_err(|e| XmlError::Parse(format!("the call is not UTF-8: {e}")))?;
    let m = "xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\"";
    Ok(body
        .replacen(
            m,
            &format!("{m} xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\""),
            1,
        )
        .into_bytes())
}

pub(crate) fn command_server_methods(mtd: roxmltree::Node) -> Vec<crate::formcall::ServerMethod> {
    mtd.children()
        .filter(|c| c.is_element())
        .filter_map(|c| {
            let function = match c.tag_name().name() {
                "func" => true,
                "proc" => false,
                _ => return None,
            };
            let params = c
                .attribute("params")
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0);
            Some(crate::formcall::ServerMethod {
                name: c.attribute("name")?.to_string(),
                function,
                params,
                required: params,
                place: crate::formcall::MethodPlace::Server,
                export: false,
            })
        })
        .collect()
}

pub fn login_query_paper(
    cln_pid: u32,
    cln_id: &str,
    nm: &str,
    paper: crate::sheetfile::Paper,
) -> String {
    let (name, width, height) = paper.size();
    format!(
        "vl=ru_RU&version={VERSION}&clnPid={cln_pid}&nm={nm}&dpps={name}&dppw={width}&dpph={height}&ni=1980582150&dppx=600&dppy=600&screenwidthcharunits=936&clnId={cln_id}"
    )
}

pub fn login_query(cln_pid: u32, cln_id: &str, nm: &str) -> String {
    format!(
        "vl=ru_RU&version={VERSION}&clnPid={cln_pid}&nm={nm}&dpps=Letter&ni=1980582150&dppx=600&dppy=600&dpph=2794&screenwidthcharunits=936&clnId={cln_id}"
    )
}

pub fn new_cln_id() -> String {
    let mut b = [0u8; 16];
    if getrandom::fill(&mut b).is_err() {
        b = *b"onecclientclnid0";
    }
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

pub fn client_nm() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".to_string())
}

const START_INFO_BODY: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:d1p1=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"d1p1:FixedArray\"><d1p1:Value xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" xsi:type=\"app:ClientDisplayInformation\" x=\"1024\" y=\"768\" dpi=\"96\"/></request>";

pub fn writable(
    attributes: &[FormAttribute],
    sheets: &[ReportSheet],
    attribute: Option<&str>,
) -> Vec<usize> {
    sheets
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.sheet.height > 0 && attribute.is_none_or(|w| report::named(attributes, s.position, w))
        })
        .map(|(i, _)| i)
        .collect()
}

fn clear_history_body() -> &'static str {
    "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>"
}

fn desktop_avail_form_count(body: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let Ok(doc) = xml_tree::parse(&text) else {
        return 0;
    };
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "desktop")
        .and_then(|d| d.attribute("availFormCount"))
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
}

fn root_attr_of(body: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let doc = xml_tree::parse(&text).ok()?;
    doc.root_element().attribute(name).map(str::to_string)
}

fn interface_variant_of(body: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let doc = xml_tree::parse(&text).ok()?;
    doc.root_element()
        .attribute("clientInterfaceVariant")
        .map(str::to_string)
}

fn desktop_has_forms(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let Ok(doc) = xml_tree::parse(&text) else {
        return false;
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "desktop")
        .any(|d| {
            d.children()
                .any(|c| c.is_element() && matches!(c.tag_name().name(), "left" | "right"))
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MessageTemplate {
    category: usize,
    not_requires_restart: (String, bool),
    requires_restart: (String, bool),
}

fn message_templates(body: &[u8]) -> Vec<MessageTemplate> {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    let child = |n: roxmltree::Node<'_, '_>, name: &str| {
        n.descendants()
            .find(|c| c.is_element() && c.tag_name().name() == name)
            .map(|c| c.text().unwrap_or("").to_string())
    };
    let template = |item: roxmltree::Node<'_, '_>, name: &str| {
        let text = child(item, name).unwrap_or_default();
        let formatted = child(item, &format!("{name}Formatted")).as_deref() == Some("true");
        (text, formatted)
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "errorProcessingSettings")
        .take(1)
        .flat_map(|s| {
            s.descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "item")
        })
        .filter_map(|item| {
            let category = xml::error_category(child(item, "category")?.trim())?;
            Some(MessageTemplate {
                category,
                not_requires_restart: template(item, "templateNotRequiresRestart"),
                requires_restart: template(item, "templateRequiresRestart"),
            })
        })
        .collect()
}

const T_FURTHER_RESTART: &str = "Дальнейшая работа возможна только после перезапуска.";
const T_ASK_TECH: &str = "Если ошибка повторится, обратитесь к техническому специалисту.";
const T_RIGHTS: &str = "Попробуйте уточнить параметры действия или обратиться к администратору приложения для предоставления прав.";
const T_FILE_HELP: &str = "Что может помочь?\n    • Убедитесь, что файл не захвачен другой программой\n    • Проверьте доступность диска\n    • Убедитесь, что есть разрешения на доступ к файлу\n    • Проверьте свободное место на диске";
const T_INET: &str = "Проверьте сетевое соединение и попробуйте повторить операцию.\nЕсли ошибка повторится, возможно, сервер временно недоступен, обратитесь к техническому специалисту.";
const T_PRINTER: &str = "Проверьте соединение с принтером и его работоспособность.";
const T_DCS: &str = "Исправьте настройки, если возможно, и повторите действие.";
const T_SEANCE: &str = "<fontsize 120%>К сожалению, возникла непредвиденная ошибка или сеанс был завершен администратором</>";
const T_FTEXT: &str = "Измените поисковый запрос и повторите поиск.\nПри повторном возникновении ошибки обратитесь к техническому специалисту.";
const T_NAVIGATOR: &str = "<fontsize 140%>Не удалось перейти по навигационной ссылке</>\n\nВозможно, ссылка введена не полностью, получена для другого приложения, или устарела.";
const T_NAVIGATOR_HELP: &str = "Что может помочь?\n    • Проверьте правильность ссылки\n    • Убедитесь, что ссылка открывается в соответствующем приложении";
const T_OSPERMISSION: &str = "Перейдите в настройки устройства для этого приложения и разрешите использовать функциональность";
const T_DOCCONV: &str =
    "<fontsize 140%>К сожалению, при преобразовании документа возникла ошибка</>";
const T_UNSUPPORTED: &str = "<fontsize 140%>Неподдерживаемый формат</>";
const T_OTHER: &str = "<fontsize 140%>К сожалению, возникла непредвиденная ошибка</>";
const P: &str = "[ErrorDescriptionForUser]";

fn standard_template(category: usize, restart: bool) -> String {
    let simple = |size: &str, tail: &str| {
        let head = format!("<fontsize {size}%>{P}</>");
        if tail.is_empty() {
            head
        } else {
            format!("{head}\n\n{tail}")
        }
    };
    let titled = |title: &str, tail: &str| format!("{title}\n\n{P}\n\n{tail}");
    let file_title = "<fontsize 140%>К сожалению, возникла ошибка при работе с файлом</>";
    let inet_title = "<fontsize 140%>К сожалению, возникла ошибка сетевого соединения</>";
    let printer_title = "<fontsize 140%>К сожалению, возникла ошибка при работе с принтером</>";
    let ask_admin = "Если ошибка повторится, попробуйте перезапустить приложение или обратитесь к администратору приложения или техническому специалисту.";
    match (category, restart) {
        (7 | 8 | 11 | 13 | 15 | 17 | 19 | 20 | 22 | 23, false) => simple("120", ""),
        (7 | 8 | 11 | 13 | 15 | 17 | 19 | 20 | 22 | 23, true) => {
            simple("120", &format!("{T_FURTHER_RESTART}\n{T_ASK_TECH}"))
        }
        (0, false) => simple("140", T_RIGHTS),
        (0, true) => simple("140", &format!("{T_FURTHER_RESTART}\n{T_RIGHTS}")),
        (1, false) => titled(file_title, &format!("{T_FILE_HELP}\n\n{T_ASK_TECH}")),
        (1, true) => titled(
            file_title,
            &format!("{T_FURTHER_RESTART}\n{T_FILE_HELP}\n\n{T_ASK_TECH}"),
        ),
        (2, false) => titled(inet_title, T_INET),
        (2, true) => titled(inet_title, &format!("{T_FURTHER_RESTART}\n{T_INET}")),
        (3, false) => titled(printer_title, &format!("{T_PRINTER}\n{T_ASK_TECH}")),
        (3, true) => titled(
            printer_title,
            &format!("{T_FURTHER_RESTART}\n{T_PRINTER}\n{T_ASK_TECH}"),
        ),
        (9, false) => simple("120", &format!("{T_DCS}\n{T_ASK_TECH}")),
        (9, true) => simple(
            "120",
            &format!("{T_FURTHER_RESTART}\n{T_DCS}\n{T_ASK_TECH}"),
        ),
        (10, false) => format!(
            "{T_SEANCE}\n\nПопробуйте повторить операцию.\nЕсли ошибка повторится, перезапустите приложение."
        ),
        (10, true) => {
            format!("{T_SEANCE}\n\nДля продолжения работы необходимо перезапустить приложение.")
        }
        (12, false) => simple("120", T_FTEXT),
        (12, true) => simple("120", &format!("{T_FURTHER_RESTART}\n{T_ASK_TECH}")),
        (14, false) => format!("{T_NAVIGATOR}\n\n{T_NAVIGATOR_HELP}\n\n{T_ASK_TECH}"),
        (14, true) => format!("{T_NAVIGATOR}\n\n{T_FURTHER_RESTART}\n{T_ASK_TECH}"),
        (16, false) => simple(
            "120",
            &format!("{T_OSPERMISSION}, затем повторите действие."),
        ),
        (16, true) => simple(
            "120",
            &format!("{T_OSPERMISSION}.\n{T_FURTHER_RESTART}\n{T_ASK_TECH}"),
        ),
        (18, false) => titled(
            T_DOCCONV,
            &format!("Попробуйте отредактировать документ и повторите попытку.\n{T_ASK_TECH}"),
        ),
        (18, true) => titled(T_DOCCONV, &format!("{T_FURTHER_RESTART}\n{T_ASK_TECH}")),
        (24, false) => simple(
            "120",
            "Проверьте параметры операции и попробуйте выполнить ещё раз.\nЕсли ошибка повторится, обратитесь к администратору приложения.",
        ),
        (24, true) => simple("120", "Для продолжения работы перезапустите приложение."),
        (25, false) => format!("{T_UNSUPPORTED}\n\nПопробуйте другой формат.\n{T_ASK_TECH}"),
        (25, true) => format!("{T_UNSUPPORTED}\n\n{T_FURTHER_RESTART}\n{T_ASK_TECH}"),
        (_, false) => format!("{T_OTHER}\n\nПопробуйте повторить операцию.\n{ask_admin}"),
        (_, true) => format!(
            "{T_OTHER}\n\n{T_FURTHER_RESTART}\nЕсли ошибка повторится, обратитесь к администратору приложения или техническому специалисту."
        ),
    }
}

fn user_text(templates: &[MessageTemplate], info: &xml::ExceptionInfo, restart: bool) -> String {
    let category = info.category.unwrap_or(27);
    let for_user = info
        .helper_text
        .clone()
        .unwrap_or_else(|| xml::UNEXPECTED_ERROR.to_string());
    let standard = formatted_text(&standard_template(category, restart))
        .replace(P, &for_user)
        .replace("[ПредставлениеОшибкиДляПользователя]", &for_user);
    let detail = if info.detail.is_empty() {
        &info.brief
    } else {
        &info.detail
    };
    let mut s = match templates
        .iter()
        .find(|t| t.category == category)
        .or_else(|| templates.iter().find(|t| t.category == 28))
    {
        Some(t) => {
            let (template, formatted) = if restart {
                &t.requires_restart
            } else {
                &t.not_requires_restart
            };
            if *formatted {
                formatted_text(template)
            } else {
                template.clone()
            }
        }
        None => return standard,
    };
    for (names, value) in [
        (
            [
                "[StandardErrorMessageForUser]",
                "[СтандартноеСообщениеОбОшибкеДляПользователя]",
            ],
            &standard,
        ),
        (
            ["[BriefErrorDescription]", "[КраткоеПредставлениеОшибки]"],
            &info.brief,
        ),
        (
            ["[DetailErrorDescription]", "[ПодробноеПредставлениеОшибки]"],
            detail,
        ),
        (
            [
                "[ErrorDescriptionForUser]",
                "[ПредставлениеОшибкиДляПользователя]",
            ],
            &for_user,
        ),
    ] {
        for n in names {
            s = s.replace(n, value);
        }
    }
    s
}

fn formatted_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(j) => rest = &rest[i + j + 1..],
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn conf_name_of(body: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let doc = xml_tree::parse(&text).ok()?;
    doc.root_element().attribute("confName").map(str::to_string)
}
