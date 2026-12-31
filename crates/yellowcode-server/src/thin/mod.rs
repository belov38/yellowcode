mod assets;
mod build_id;
mod choice_history;
mod errors;
pub(crate) mod evlog;
mod extensions;
mod extmd;
mod favorites;
pub mod files;
mod forms;
mod help;
mod history;
mod model;
mod panels;
mod pictures;
mod predefined;
mod raised;
mod sections;
mod styles;
mod texts;
mod url_refs;
mod user_settings;
mod values;
mod wire;
pub use wire::seance_of;

pub use assets::{entry_count as embedded_system_asset_count, get as embedded_system_file};
pub use model::{Interface, Model, Refusal, Window};
pub use pictures::{PLATFORM_PICTURES, std_url as standard_picture_url};
pub use texts::{ALL as PLATFORM_TEXTS, MAIN_SECTION_ZIP};

use crate::process::{NativeContext, ProcessError, RuntimeProcess, SessionHandle, StartError};
use crate::service::{RequestData, ResponseData};
use crate::users::{Credentials, LoginRecord};
use rand::{TryRngCore, rngs::OsRng};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};
use wire::{answer, cached, empty, esc, exception, refused, xml};
use yellowcode_core::service::thin as w;
use yellowcode_core::service::thin::cred_server as cred;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Zstd,
    Deflate,
    Identity,
}

impl Encoding {
    pub fn name(self) -> Option<&'static str> {
        match self {
            Encoding::Zstd => Some("zstd"),
            Encoding::Deflate => Some("deflate"),
            Encoding::Identity => None,
        }
    }
}

pub fn negotiate(accept: Option<&str>) -> Encoding {
    let mut best: Option<(f32, Encoding)> = None;
    for part in accept.unwrap_or_default().split(',') {
        let mut fields = part.split(';');
        let name = fields.next().unwrap_or_default().trim();
        let q = fields
            .filter_map(|f| f.trim().strip_prefix("q="))
            .find_map(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(1.0);
        let enc = if name.eq_ignore_ascii_case("zstd") {
            Encoding::Zstd
        } else if name.eq_ignore_ascii_case("deflate") {
            Encoding::Deflate
        } else {
            continue;
        };
        if q > 0.0 && best.is_none_or(|(b, _)| q > b) {
            best = Some((q, enc));
        }
    }
    best.map_or(Encoding::Identity, |(_, e)| e)
}

pub struct ThinConfig {
    pub alias: String,
    pub locale: String,
}

#[derive(Default)]
struct Turn {
    state: Mutex<TurnState>,
    free: Condvar,
}

#[derive(Default)]
struct TurnState {
    busy: bool,
    next: u64,
    waiting: VecDeque<u64>,
}

struct TurnGuard(Arc<Turn>);

impl Turn {
    fn enter(turn: &Arc<Turn>) -> TurnGuard {
        let mut state = turn.state.lock().unwrap_or_else(|p| p.into_inner());
        let me = state.next;
        state.next = state.next.wrapping_add(1);
        state.waiting.push_back(me);
        while state.busy || state.waiting.front() != Some(&me) {
            state = turn.free.wait(state).unwrap_or_else(|p| p.into_inner());
        }
        state.waiting.pop_front();
        state.busy = true;
        TurnGuard(Arc::clone(turn))
    }
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state.busy = false;
        drop(state);
        self.0.free.notify_all();
    }
}

#[derive(Clone, Default)]
struct Shown {
    name: String,
    full_name: String,
}

struct Seance {
    handle: SessionHandle,
    version: String,
    user_id: String,
    shown: Shown,
    turn: Arc<Turn>,
    forms: Option<forms::FormsWorker>,
    options: Option<Options>,
    interface_updates: u32,
    messages: Vec<form_host::proto::KeptMessage>,
    ext_md: Arc<std::sync::RwLock<form_host::proto::extmd::ExtMdRegistry>>,
}

fn cln_id(req: &RequestData) -> Option<[u8; 16]> {
    query(req, "clnId")
        .and_then(brace::Guid::parse)
        .map(|g| *g.as_bytes())
}

struct Pending {
    name: String,
    record: Option<LoginRecord>,
    version: String,
    cln_id: Option<[u8; 16]>,
    stage: Stage,
    started: Instant,
}

enum Stage {
    Answered,
    Proved([u8; 32]),
    Refused,
}

struct UserTypes {
    xml: String,
    version: String,
}

pub struct ThinServer {
    process: Arc<RuntimeProcess>,
    model: Model,
    windows: Mutex<HashMap<Vec<String>, SharedWindow>>,
    types_by_rights: Mutex<HashMap<Vec<bool>, Arc<UserTypes>>>,
    config: ThinConfig,
    instance_id: String,
    nobody: String,
    sessions: Arc<Mutex<HashMap<String, Seance>>>,
    pending: Arc<Mutex<HashMap<String, Pending>>>,
    reaper: Option<Reaper>,
    sequence: AtomicU64,
    choice_history: Mutex<HashMap<String, choice_history::ChoiceHistory>>,
}

fn random<const N: usize>() -> Result<[u8; N], ProcessError> {
    let mut b = [0u8; N];
    OsRng
        .try_fill_bytes(&mut b)
        .map_err(|_| ProcessError::Internal)?;
    Ok(b)
}

fn random_guid() -> Result<String, ProcessError> {
    let mut b = random::<16>()?;
    if let Some(x) = b.get_mut(6) {
        *x = (*x & 0x0f) + 0x40;
    }
    if let Some(x) = b.get_mut(8) {
        *x = (*x & 0x3f) + 0x80;
    }
    Ok(wire::guid(&b))
}

enum UrlRef {
    Item((String, String, String, String)),
    Record(url_refs::RecordLink),
    Unresolved(String),
}

fn split_url_refs(body: &[u8]) -> Result<(Vec<u8>, Vec<String>), String> {
    let text = std::str::from_utf8(body).map_err(|e| format!("refs request: {e}"))?;
    let Some(start) = text.find("<urlRefs>") else {
        return Ok((body.to_vec(), Vec::new()));
    };
    let end = text[start..]
        .find("</urlRefs>")
        .map(|e| start + e + "</urlRefs>".len())
        .ok_or("refs request: urlRefs not closed")?;
    let part = &text[start..end];
    let mut urls = Vec::new();
    let mut at = 0;
    while let Some(a) = part[at..].find("<url>") {
        let from = at + a + "<url>".len();
        let to = part[from..]
            .find("</url>")
            .map(|b| from + b)
            .ok_or("refs request: url not closed")?;
        urls.push(
            part[from..to]
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">"),
        );
        at = to;
    }
    let mut rest = String::with_capacity(text.len());
    rest.push_str(&text[..start]);
    rest.push_str(&text[end..]);
    Ok((rest.into_bytes(), urls))
}

fn desktop_answer(desktop: &str) -> String {
    let core = "xmlns=\"http://v8.1c.ru/8.2/managed-application/core\"";
    let rest = desktop
        .strip_prefix("<desktop")
        .unwrap_or(desktop)
        .replace("<left ", &format!("<left {core} "))
        .replace("<right ", &format!("<right {core} "));
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"{}",
        rest.replacen("</desktop>", "</response>", 1)
    )
}

fn query<'a>(req: &'a RequestData, name: &str) -> Option<&'a str> {
    req.query
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn query_ci<'a>(req: &'a RequestData, name: &str) -> Option<&'a str> {
    req.query
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NavPoint {
    sub_kind: u32,
    sub_id: String,
    fragment: String,
}

impl NavPoint {
    fn is_null(&self) -> bool {
        const ZERO: &str = "00000000-0000-0000-0000-000000000000";
        self.sub_kind == 0 && self.sub_id == ZERO && self.fragment == ZERO
    }
}

fn parse_navigation_point(raw: &str) -> Option<NavPoint> {
    let mut segs = raw.split('/').filter(|s| !s.is_empty());
    let seg1 = segs.next()?;
    let seg2 = segs.next()?;
    if segs.next().is_some() {
        return None;
    }
    let (kind_s, sub_s) = seg1.split_once(':')?;
    let sub_kind = kind_s.parse::<u32>().ok()?;
    let sub_id = brace::Guid::parse(sub_s)?.to_string();
    let fragment = brace::Guid::parse(seg2)?.to_string();
    Some(NavPoint {
        sub_kind,
        sub_id,
        fragment,
    })
}

fn parse_xdto_bool(s: &str) -> Option<bool> {
    match s {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

fn nav_point_xml(fragment: &str, sub_theme: &str) -> ResponseData {
    xml(format!(
        "{HEAD}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
fragment=\"{fragment}\" subTheme=\"{sub_theme}\"/>"
    ))
}

fn cmi_error(code: u32) -> ResponseData {
    let text = match code {
        2 => "Ошибка при получении ссылки на точку навигации.",
        3 => "Неправильная схема URL.",
        4 => "Неверный формат URL.",
        5 => "Неизвестная подсистема.",
        _ => "Неизвестная команда.",
    };
    wire::cmi_exception(code, text)
}

fn subsystem_in_cmi(sub: &md_model::MdObject) -> bool {
    matches!(
        sub.prop("IncludeInCommandInterface"),
        Some(md_model::Value::Bool(true))
    )
}

fn find_subsystem_chain<'c>(
    config: &'c md_model::Configuration,
    target_id: &str,
) -> Option<Vec<&'c md_model::MdObject>> {
    fn walk<'c>(
        subs: &'c [md_model::MdObject],
        target_id: &str,
        chain: &mut Vec<&'c md_model::MdObject>,
    ) -> bool {
        for s in subs {
            chain.push(s);
            if s.id.to_string().eq_ignore_ascii_case(target_id)
                || walk(&s.subsystems, target_id, chain)
            {
                return true;
            }
            chain.pop();
        }
        false
    }
    let mut chain = Vec::new();
    for s in config.of_kind(md_model::MdKind::Subsystem) {
        chain.push(s);
        if s.id.to_string().eq_ignore_ascii_case(target_id)
            || walk(&s.subsystems, target_id, &mut chain)
        {
            return Some(chain);
        }
        chain.pop();
    }
    None
}

fn find_subsystem_by_dotted_name<'c>(
    config: &'c md_model::Configuration,
    dotted: &str,
) -> Option<&'c md_model::MdObject> {
    let mut parts = dotted.split('.');
    let first = model::fold(parts.next()?);
    let mut cur = config
        .of_kind(md_model::MdKind::Subsystem)
        .find(|s| subsystem_in_cmi(s) && model::fold(&s.name) == first)?;
    for part in parts {
        let wanted = model::fold(part);
        cur = cur
            .subsystems
            .iter()
            .find(|s| subsystem_in_cmi(s) && model::fold(&s.name) == wanted)?;
    }
    Some(cur)
}

fn query_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~:,;@!$'()*/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn header<'a>(req: &'a RequestData, name: &str) -> Option<&'a str> {
    req.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn etag_matches(if_none_match: &str, etag: &str) -> bool {
    if_none_match.split(',').any(|part| {
        let tag = part.trim();
        tag == "*" || tag == etag || tag.strip_prefix("W/") == Some(etag)
    })
}

fn named_seance(req: &RequestData) -> Option<String> {
    header(req, "vrs-session")
        .and_then(wire::seance_of)
        .or_else(|| {
            req.path
                .starts_with("/e1cib/tempstorage/")
                .then(|| query(req, "seanceId").and_then(wire::seance_of))
                .flatten()
        })
        .or_else(|| {
            query(req, "sid")
                .filter(|s| wire::is_guid(s))
                .map(str::to_ascii_lowercase)
        })
}

fn splash_xml(splash: &Result<Option<model::Splash>, Refusal>) -> String {
    match splash {
        Ok(Some(s)) => format!(
            "<app:splash exist=\"true\"><app:copyright>{}</app:copyright></app:splash>",
            esc(&s.copyright)
        ),
        _ => String::new(),
    }
}

fn picture_file(
    file: Vec<u8>,
    content_type: &str,
    cache: &str,
    version: Option<&String>,
) -> ResponseData {
    let mut r = answer(200, Some(content_type), file);
    r.headers.push((
        "Content-Disposition".to_owned(),
        "inline; filename*=\"utf-8'en'untitled\"".to_owned(),
    ));
    if let Some(v) = version {
        r.headers.push(("ETag".to_owned(), format!("\"{v}\"")));
    }
    r.headers
        .push(("Cache-Control".to_owned(), cache.to_owned()));
    r
}

fn not_found(req: &RequestData) -> ResponseData {
    exception(
        404,
        &format!(
            "HTTP: Not found\n{}",
            texts::request_failed(&req.method, &req.path)
        ),
    )
}

fn ticks_left(changed: Option<v8users::BslDate>, now: SystemTime) -> i64 {
    const UNIX_EPOCH_SECONDS: i64 = 62_135_596_800;
    let Some(changed) = changed.filter(|d| *d != v8users::BslDate::EMPTY) else {
        return 0;
    };
    let Ok(since) = now.duration_since(SystemTime::UNIX_EPOCH) else {
        return 0;
    };
    let now = i64::try_from(since.as_secs())
        .unwrap_or(i64::MAX)
        .saturating_add(UNIX_EPOCH_SECONDS);
    -(now.saturating_sub(changed.whole_seconds()).max(0))
        .saturating_mul(v8users::BslDate::TICKS_PER_SECOND)
}

impl ThinServer {
    pub fn new(process: Arc<RuntimeProcess>, config: ThinConfig) -> Result<ThinServer, Refusal> {
        if config.locale != "ru_RU" {
            return Err(Refusal(format!("the locale of the base {}", config.locale)));
        }
        let app = process.application();
        let anonymous = appobj::SessionUser {
            uuid: Default::default(),
            name: String::new(),
            full_name: String::new(),
            roles: Vec::new(),
            no_users: true,
        };
        let roles = app.cmi_roles_for_user(&anonymous);
        extensions::register_adopted_forms(&app.model().config, process.extension_logic(), "ru");
        let ext_modules = extensions::ExtModules::from_logic(process.extension_logic(), "ru");
        let model = with_access(app, roles.as_deref(), |access| {
            Model::build_with_extensions(
                &app.model().config,
                app.store().storage(),
                access,
                &ext_modules,
            )
        })?;
        let digest = <w::Sha256 as w::Digest>::digest(
            format!("yellowcode thin user {}", model.config_id).as_bytes(),
        );
        let mut nobody = [0u8; 16];
        for (to, from) in nobody.iter_mut().zip(digest) {
            *to = from;
        }
        let instance_id = random_guid().map_err(|_| Refusal("no random source".into()))?;
        let sessions = Arc::new(Mutex::new(HashMap::new()));
        let pending = Arc::new(Mutex::new(HashMap::new()));
        let reaper = start_reaper(
            Arc::clone(&process),
            Arc::clone(&sessions),
            Arc::clone(&pending),
        );
        process
            .application()
            .set_module_ids(model.module_ids.clone());
        Ok(ThinServer {
            process,
            model,
            windows: Mutex::new(HashMap::new()),
            types_by_rights: Mutex::default(),
            config,
            instance_id,
            nobody: wire::guid(&nobody),
            sessions,
            pending,
            reaper,
            sequence: AtomicU64::new(1),
            choice_history: Mutex::new(HashMap::new()),
        })
    }

    pub fn reap_idle(&self) -> usize {
        reap_sessions(&self.process, &self.sessions, &self.pending)
    }

    #[doc(hidden)]
    pub fn wake_reaper(&self) {
        if let Some(reaper) = &self.reaper {
            let (lock, cvar) = &*reaper.signal;
            let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
            cvar.notify_all();
        }
    }

    pub fn active_sessions(&self) -> usize {
        self.lock().len()
    }

    fn system_file(&self, path: &str) -> Option<ResponseData> {
        let (package, file) = path.strip_prefix("/e1csys/")?.split_once('/')?;
        let name_ok = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                && !s.starts_with('.')
        };
        if !name_ok(package) || !name_ok(file) {
            return None;
        }
        let bytes = assets::get(package, file)?;
        let (ty, disposition) = if file.ends_with(".zip") {
            ("application/zip", "inline")
        } else if file.ends_with(".png") {
            ("image/png", "inline")
        } else if file.ends_with(".woff2") || file.ends_with(".woff") {
            ("application/octet-stream", "attachment")
        } else {
            return None;
        };
        let mut r = answer(200, Some(ty), bytes);
        r.headers.push((
            "Content-Disposition".to_owned(),
            format!("{disposition}; filename*=\"utf-8'en'{file}\""),
        ));
        r.headers.push((
            "Cache-Control".to_owned(),
            "private, max-age=31536000".to_owned(),
        ));
        Some(r)
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    fn context(&self) -> NativeContext {
        let n = u128::from(self.sequence.fetch_add(1, Ordering::Relaxed));
        self.process.context(n.to_le_bytes())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Seance>> {
        self.sessions.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn lock_pending(&self) -> std::sync::MutexGuard<'_, HashMap<String, Pending>> {
        self.pending.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn handle(&self, req: &RequestData) -> ResponseData {
        if (req.method.as_str(), req.path.as_str()) == ("GET", "/e1csys/cn")
            && query(req, "cmd") == Some("poll")
        {
            return self.poll(req);
        }
        if (req.method.as_str(), req.path.as_str()) == ("GET", "/e1cib/ping") {
            let mut r = match named_seance(req) {
                None => wire::forbidden(&req.method, &req.path),
                Some(id) if self.lock().get(&id).is_none() => self.not_a_session(req, &id),
                Some(_) => self.handle_session(req),
            };
            if r.status != 200 {
                r.headers.retain(|(k, _)| k != "Content-Language");
            }
            return r;
        }
        if (req.method.as_str(), req.path.as_str()) == ("POST", "/e1cib/license/getextwarn") {
            let mut r = match named_seance(req) {
                None => wire::forbidden(&req.method, &req.path),
                Some(id) if self.lock().get(&id).is_none() => self.not_a_session(req, &id),
                Some(_) => self.handle_session(req),
            };
            r.headers.retain(|(k, _)| k != "Content-Language");
            return r;
        }
        if req.path.as_str() == "/e1cib/userSettings" && named_seance(req).is_none() {
            return wire::forbidden(&req.method, &req.path);
        }
        self.handle_session(req)
    }

    fn poll(&self, req: &RequestData) -> ResponseData {
        let Some(id) = query(req, "seance")
            .filter(|s| wire::is_guid(s))
            .map(str::to_ascii_lowercase)
            .or_else(|| named_seance(req))
        else {
            return refused("ожидание оповещений (e1csys/cn?cmd=poll) без сеанса");
        };
        let Some(handle) = self.lock().get(&id).map(|s| s.handle) else {
            return refused("ожидание оповещений (e1csys/cn?cmd=poll) неизвестного сеанса");
        };
        let Some(number) = self.process.session_number(handle) else {
            return refused("ожидание оповещений (e1csys/cn?cmd=poll) неизвестного сеанса");
        };
        let timeout = query(req, "timeout")
            .and_then(|t| t.parse::<u64>().ok())
            .unwrap_or(60_000)
            .min(60_000);
        match self
            .process
            .application()
            .wait_notification(number, std::time::Duration::from_millis(timeout))
        {
            Some(body) => {
                let mut bytes = "\u{feff}".as_bytes().to_vec();
                bytes.extend_from_slice(body.as_bytes());
                answer(200, Some("application/json; charset=utf-8"), bytes)
            }
            None => empty(204),
        }
    }

    fn handle_session(&self, req: &RequestData) -> ResponseData {
        let free = matches!(
            (req.method.as_str(), req.path.as_str()),
            ("POST", "/e1cib/login") | ("POST", "/e1cib/additionalAuthSettings")
        ) || (req.method == "GET"
            && req.path.starts_with("/e1csys/")
            && req.path != "/e1csys/cn");
        let Some(id) = named_seance(req).filter(|_| !free) else {
            let nothing = (req.method.as_str(), req.path.as_str()) == ("GET", "/e1cib/misc/values");
            if !free && !nothing && self.process.has_users() {
                return refused(&format!(
                    "запрос {} {} без сеанса в базе с пользователями",
                    req.method, req.path
                ));
            }
            return self.dispatch(req, None);
        };
        let turn = self.lock().get(&id).map(|s| Arc::clone(&s.turn));
        let Some(turn) = turn else {
            return self.not_a_session(req, &id);
        };
        let _turn = Turn::enter(&turn);
        let live = self.lock().get(&id).map(|s| {
            (
                s.handle,
                s.version.clone(),
                s.user_id.clone(),
                s.shown.clone(),
            )
        });
        let Some((handle, version, user_id, shown)) = live else {
            return wire::session_gone(&req.method, &req.path, &id);
        };
        if let Err(ProcessError::Gone) = self.process.touch_client_session(&self.context(), handle)
        {
            self.lock().remove(&id);
            return wire::session_gone(&req.method, &req.path, &id);
        }
        let r = self.dispatch(
            req,
            Some(&Live {
                id: &id,
                handle,
                version: &version,
                user_id: &user_id,
                shown: &shown,
            }),
        );
        let r = wire::survivable(&req.method, &req.path, query(req, "cmd"), r);
        let mut sessions = self.lock();
        if sessions.contains_key(&id) && self.process.session_number(handle).is_none() {
            sessions.remove(&id);
            return wire::session_gone(&req.method, &req.path, &id);
        }
        r
    }

    fn not_a_session(&self, req: &RequestData, id: &str) -> ResponseData {
        let mut pending = self.lock_pending();
        if !pending.contains_key(id) {
            return wire::session_gone(&req.method, &req.path, id);
        }
        if (req.method.as_str(), req.path.as_str()) == ("POST", "/e1cib/logout") {
            pending.remove(id);
            return empty(200);
        }
        wire::forbidden(&req.method, &req.path)
    }

    fn dispatch(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let method = req.method.as_str();
        let cmd = query(req, "cmd");
        match (method, req.path.as_str()) {
            ("GET", "/e1csys/backend/_mainSection.zip") => {
                let mut r = answer(200, Some("application/zip"), MAIN_SECTION_ZIP.to_vec());
                r.headers.push((
                    "Content-Disposition".to_owned(),
                    "inline; filename*=\"utf-8'en'_mainSection.zip\"".to_owned(),
                ));
                cached(r, "private")
            }
            ("GET", p) if p.starts_with("/e1csys/") => match self.system_file(p) {
                Some(r) => r,
                None => refused(&format!("{method} {p}")),
            },
            ("POST", "/e1cib/login") => self.login(req),
            ("POST", "/e1cib/cn") if cmd == Some("register") => match live {
                Some(l) => {
                    if let Some(number) = self.process.session_number(l.handle) {
                        self.process.application().open_notifications(number);
                    }
                    empty(200)
                }
                None => refused("регистрация оповещений (e1cib/cn?cmd=register) без сеанса"),
            },
            ("DELETE", "/e1cib/cn") if cmd == Some("poll") => match live {
                Some(l) => {
                    if let Some(number) = self.process.session_number(l.handle) {
                        self.process.application().close_notifications(number);
                    }
                    empty(200)
                }
                None => refused("снятие ожидания оповещений (e1cib/cn?cmd=poll) без сеанса"),
            },
            ("GET", p)
                if p.strip_prefix("/e1cib/types/")
                    .is_some_and(|id| id.eq_ignore_ascii_case(model::ANY_REF)) =>
            {
                match &self.model.any_ref_xml {
                    Ok(t) => cached(xml(t.clone()), "public"),
                    Err(r) => refused(&format!("набор типов cfg:AnyRef (types/<clsid>): {r}")),
                }
            }
            ("GET", p)
                if p.strip_prefix("/e1cib/types/").is_some_and(|id| {
                    self.model
                        .ref_set_types
                        .iter()
                        .any(|(c, _)| c.eq_ignore_ascii_case(id))
                }) =>
            {
                let id = p.trim_start_matches("/e1cib/types/");
                match self
                    .model
                    .ref_set_types
                    .iter()
                    .find(|(c, _)| c.eq_ignore_ascii_case(id))
                {
                    Some((_, t)) => cached(xml(t.clone()), "public"),
                    None => refused(&format!("{method} {p}")),
                }
            }
            ("GET", p)
                if p.strip_prefix("/e1cib/types/").is_some_and(|id| {
                    self.model
                        .characteristic_types
                        .iter()
                        .any(|(c, _)| c.eq_ignore_ascii_case(id))
                }) =>
            {
                let id = p.trim_start_matches("/e1cib/types/");
                match self
                    .model
                    .characteristic_types
                    .iter()
                    .find(|(c, _)| c.eq_ignore_ascii_case(id))
                    .map(|(_, r)| r)
                {
                    Some(Ok(t)) => cached(xml(t.clone()), "public"),
                    Some(Err(r)) => {
                        refused(&format!("типы значений характеристик (types/<clsid>): {r}"))
                    }
                    None => refused(&format!("{method} {p}")),
                }
            }
            ("GET", p)
                if p.strip_prefix("/e1cib/types/").is_some_and(|id| {
                    self.model
                        .defined_types
                        .iter()
                        .any(|(c, _)| c.eq_ignore_ascii_case(id))
                }) =>
            {
                let id = p.trim_start_matches("/e1cib/types/");
                match self
                    .model
                    .defined_types
                    .iter()
                    .find(|(c, _)| c.eq_ignore_ascii_case(id))
                    .map(|(_, r)| r)
                {
                    Some(Ok(t)) => cached(xml(t.clone()), "public"),
                    Some(Err(r)) => refused(&format!("определяемый тип (types/<clsid>): {r}")),
                    None => refused(&format!("{method} {p}")),
                }
            }
            ("GET", "/e1cib/types") => match (
                &self.model.types_xml,
                live.and_then(|l| self.types_of(l.handle)),
            ) {
                (Ok(_), Some(own)) => cached(xml(own.xml.clone()), "private"),
                (Ok(t), None) => cached(
                    xml(t.clone()),
                    if self.process.has_users() {
                        "private"
                    } else {
                        "public"
                    },
                ),
                (Err(r), _) => refused(&format!("типы конфигурации (types): {r}")),
            },
            ("POST", "/e1cib/misc") if cmd == Some("gsQuery") => match live {
                Some(l) => self.global_search(req, l),
                None => refused("глобальный поиск вне сеанса (misc?cmd=gsQuery)"),
            },
            ("POST", "/e1cib/misc") if cmd == Some("getPresentations") => {
                self.presentations(req, live)
            }
            ("POST", "/e1cib/misc") if cmd == Some("findInHelp") => self.help_find(),
            ("POST", "/e1cib/misc") if cmd == Some("outputUL") => match live {
                Some(l) => self.forms(req, l),
                None => refused("вывод списка вне сеанса (misc?cmd=outputUL)"),
            },
            ("POST", "/e1cib/misc") if cmd == Some("gsFetch") => match live {
                Some(l) => self.forms(req, l),
                None => refused("глобальный поиск вне сеанса (misc?cmd=gsFetch)"),
            },
            ("POST", "/e1cib/misc") if cmd == Some("startInfo") => match live {
                Some(l) => self.start_info(req, l),
                None => refused("стартовые параметры (misc?cmd=startInfo) вне сеанса"),
            },
            ("POST", "/e1cib/misc") if cmd == Some("writeIssues") => match live {
                Some(_) => evlog::write_issues(&req.body),
                None => refused("сообщения клиента о модулях вне сеанса"),
            },
            ("POST", "/e1cib/misc") if cmd == Some("writeLogEvent") => match live {
                Some(l) => {
                    evlog::write_log_event(&self.process, &self.context(), l.handle, &req.body)
                }
                None => refused("запись журнала регистрации вне сеанса"),
            },
            ("GET", p) if p.starts_with("/e1cib/tempstorage/") && cmd.is_none() => match live {
                Some(l) => self.temp_storage_file(req, p, l.handle),
                None => empty(406),
            },
            (m, p) if p == "/e1cib/addin" || p.starts_with("/e1cib/addin/") => match live {
                _ if m != "GET" => empty(405),
                _ if !matches!(p, "/e1cib/addin" | "/e1cib/addin/") => not_found(req),
                Some(l) => self.component(req, l.handle),
                None => empty(403),
            },
            ("GET", p) if p.starts_with("/e1cib/data/") => match live {
                Some(l) => self.data_file(req, l.handle),
                None => refused(&format!("данные по ссылке вне сеанса ({p})")),
            },
            ("GET", p) if p.starts_with("/e1cib/helpservice/") => {
                self.dispatch_helpservice(req, p, live)
            }
            (m, p)
                if p == "/e1cib/misc/typeClientMiscInfo"
                    || p.starts_with("/e1cib/misc/typeClientMiscInfo/") =>
            {
                self.type_client_misc_info(m, p, live)
            }
            ("GET", "/e1cib/misc/values") => self.predefined_value(req, live),
            ("POST", "/e1cib/misc") if cmd == Some("refs") => match live {
                Some(l) => self.refs(req, l.handle),
                None => refused("представления ссылок вне сеанса"),
            },
            ("GET", "/e1cib/metadata/splash") => match &self.model.splash {
                Ok(Some(s)) => {
                    let mut r = answer(200, Some(s.content_type), s.file.clone());
                    r.headers
                        .push(("Content-Disposition".to_owned(), s.disposition.clone()));
                    r.headers.push((
                        "Cache-Control".to_owned(),
                        "private, max-age=31536000".to_owned(),
                    ));
                    r
                }
                Ok(None) => not_found(req),
                Err(r) => refused(&format!("заставка (metadata/splash): {r}")),
            },
            ("GET", "/e1cib/metadata/MainSectionPicture") => match &self.model.window {
                Ok(w) => match &w.main_picture {
                    Some((zip, version)) if w.main_picture_zip => {
                        let mut r = answer(200, Some("application/octet-stream"), zip.clone());
                        r.headers.push((
                            "Content-Disposition".to_owned(),
                            "attachment; filename*=\"utf-8'en'picture.zip\"".to_owned(),
                        ));
                        r.headers
                            .push(("ETag".to_owned(), format!("\"{version}\"")));
                        r.headers.push((
                            "Cache-Control".to_owned(),
                            "private, max-age=259200".to_owned(),
                        ));
                        r
                    }
                    Some((file, version)) => picture_file(
                        file.clone(),
                        if w.main_picture_svg {
                            "image/svg+xml"
                        } else {
                            "image/png"
                        },
                        "private, max-age=259200",
                        Some(version),
                    ),
                    None => match &w.main_unserved {
                        Some(r) => refused(&format!(
                            "картинка основного раздела (metadata/MainSectionPicture): {r}"
                        )),
                        None => refused(
                            "картинка основного раздела (metadata/MainSectionPicture) без своей картинки",
                        ),
                    },
                },
                Err(r) => refused(&format!("главное окно (metadata/MainSectionPicture): {r}")),
            },
            ("GET", "/e1cib/modules/defs") => match query(req, "id") {
                None => cached(xml(self.model.defs_xml.clone()), "public"),
                Some(id) => self.exports(id),
            },
            ("GET", "/e1cib/modules/src") => {
                let id = query(req, "id").unwrap_or_default();
                if let Some(src) = self.ext_module_src(live, id) {
                    cached(
                        answer(200, Some("text/plain; charset=utf-8"), src),
                        "private",
                    )
                } else {
                    self.source(id)
                }
            }
            ("POST", "/e1cib/extmd/report") => match live {
                Some(l) => self.upload_external(req, l, form_host::proto::extmd::ExtMdKind::Report),
                None => refused("загрузка внешнего отчета вне сеанса (/e1cib/extmd/report)"),
            },
            ("POST", "/e1cib/extmd/processing") => match live {
                Some(l) => {
                    self.upload_external(req, l, form_host::proto::extmd::ExtMdKind::DataProcessor)
                }
                None => refused("загрузка внешней обработки вне сеанса (/e1cib/extmd/processing)"),
            },
            ("POST", "/e1cib/opersec/insert") => match live {
                Some(l) => self.handle_opersec(req, l, true),
                None => refused("разрешение безопасности вне сеанса (/e1cib/opersec/insert)"),
            },
            ("POST", "/e1cib/opersec/check") => match live {
                Some(l) => self.handle_opersec(req, l, false),
                None => refused("проверка безопасности вне сеанса (/e1cib/opersec/check)"),
            },
            ("POST", "/e1cib/modules/call") => match live {
                Some(l) => self.call(req, l),
                None => refused("серверный вызов вне сеанса"),
            },
            (_, "/e1cib/userSettings") => self.handle_user_settings(req, live),
            ("POST", "/e1cib/table") if cmd == Some("loadTableMarksAppearances") => {
                xml(String::from(
                    "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<shapesFixedColorAppearance xsi:nil=\"true\"/><iconsFixedColorAppearance xsi:nil=\"true\"/>\
<shapesAppearance xsi:nil=\"true\"/><iconsAppearance xsi:nil=\"true\"/></request>",
                ))
            }
            ("POST", "/e1cib/misc") if cmd == Some("syncLFEFChoiceHistory") => match live {
                Some(l) => self.sync_choice_history(req, l),
                None => refused(
                    "синхронизация истории выбора вне сеанса (misc?cmd=syncLFEFChoiceHistory)",
                ),
            },
            ("POST", "/e1cib/refresh") => match live {
                Some(l) => {
                    match self
                        .process
                        .client_call_in(&self.context(), l.handle, None, |_, ex| {
                            ex.refresh_reusable_values();
                            Ok(())
                        }) {
                        Ok(()) => empty(200),
                        Err(e) => exception(e.status(), &e.to_string()),
                    }
                }
                None => refused("сброс повторно используемых значений вне сеанса (/e1cib/refresh)"),
            },
            ("POST", "/e1cib/misc") if cmd == Some("updateInterface") => match live {
                Some(l) => self.update_interface(l),
                None => refused("обновление интерфейса вне сеанса (misc?cmd=updateInterface)"),
            },
            ("POST", "/e1cib/misc") if cmd == Some("savePanels") => self.save_panels(req, live),
            ("POST", "/e1cib/misc/savePersistingViews") => self.save_panels(req, live),
            ("GET", "/e1cib/misc") if cmd == Some("getPanels") => match live {
                Some(l) => self.panels_answer(req, l),
                None => refused("панели главного окна вне сеанса (misc?cmd=getPanels)"),
            },
            ("GET", "/e1cib/desktop") if query(req, "applyUserSettings").is_some() => {
                match self.desktop(live, "") {
                    Ok(d) => xml(desktop_answer(&d)),
                    Err(r) => r,
                }
            }
            ("GET", "/e1cib/ecs") if cmd == Some("status") => match live {
                Some(l) => self.ecs_status(l),
                None => refused("состояние системы взаимодействия вне сеанса (ecs?cmd=status)"),
            },
            ("GET", p)
                if p.starts_with("/e1cib/cmi/") || p.starts_with("/e1cib/pictureCollection/") =>
            {
                match &*self.window_of(live) {
                    Ok(w) => self.window_request(req, live, p, w),
                    Err(r) => refused(&format!("главное окно ({p}): {r}")),
                }
            }
            ("GET", "/e1cib/about") => self.about(req, live),
            ("POST", "/e1cib/additionalAuthSettings") => auth_settings(),
            ("GET", "/e1cib/favorites") => {
                let mut r = self.get_favorites(live);
                r.headers
                    .push(("Cache-Control".to_owned(), "no-cache, no-store".to_owned()));
                r
            }
            ("POST", "/e1cib/favorites") => self.post_favorites(req, live),
            ("POST", "/e1cib/history") if cmd == Some("addHistory") => self.add_history(req, live),
            ("POST", "/e1cib/history") if cmd == Some("addHistoryItems") => {
                self.add_history_items(req, live)
            }
            ("POST", "/e1cib/history") if cmd == Some("getHistory") => self.get_history(req, live),
            ("POST", "/e1cib/history") if cmd == Some("clearHistory") => self.clear_history(live),
            ("POST", "/e1cib/history") if cmd == Some("clearAllHistory") => {
                self.clear_all_history()
            }
            ("POST", "/e1cib/logout") => self.logout(live),
            ("GET", "/e1cib/ping") => match live {
                Some(l) => match self.process.touch_client_session(&self.context(), l.handle) {
                    Ok(()) => {
                        let mut r = empty(200);
                        r.headers
                            .push(("Cache-Control".to_owned(), "no-cache, no-store".to_owned()));
                        r
                    }
                    Err(ProcessError::Gone) => wire::session_gone(&req.method, &req.path, l.id),
                    Err(e) => exception(e.status(), &e.to_string()),
                },
                None => wire::forbidden(&req.method, &req.path),
            },
            (_, "/e1cib/license/getlast") => not_found(req),
            ("POST", "/e1cib/license/getextwarn") => match live {
                Some(l) => match self.process.touch_client_session(&self.context(), l.handle) {
                    Ok(()) => {
                        let mut r = empty(204);
                        r.headers
                            .push(("Cache-Control".to_owned(), "no-cache, no-store".to_owned()));
                        r
                    }
                    Err(ProcessError::Gone) => wire::session_gone(&req.method, &req.path, l.id),
                    Err(e) => exception(e.status(), &e.to_string()),
                },
                None => wire::forbidden(&req.method, &req.path),
            },
            ("POST", p) if p.starts_with("/e1cib/cmi/command/") => match live {
                Some(l) => self.command_call(req, l, p.trim_start_matches("/e1cib/cmi/command/")),
                None => refused("серверный вызов команды вне сеанса"),
            },
            ("POST", "/e1cib/messages")
                if live.is_some_and(|l| {
                    self.lock()
                        .get(l.id)
                        .is_some_and(|s| !s.messages.is_empty())
                }) =>
            {
                let kept = live
                    .and_then(|l| {
                        self.lock()
                            .get_mut(l.id)
                            .map(|s| std::mem::take(&mut s.messages))
                    })
                    .unwrap_or_default();
                match form_host::proto::form_messages_body(&kept) {
                    Some(body) => xml(body),
                    None => empty(204),
                }
            }
            (m, p)
                if form_host::proto::host::FormSession::serves(m, p)
                    || form_host::proto::misc::serves_route(m, p, cmd) =>
            {
                match live {
                    Some(l) => self.forms(req, l),
                    None => refused(&format!("формы вне сеанса ({m} {p})")),
                }
            }
            ("POST", _)
                if live.is_some()
                    && form_host::proto::host::FormSession::carries_data(&req.body) =>
            {
                match live {
                    Some(l) => self.forms(req, l),
                    None => refused("формы вне сеанса"),
                }
            }
            (m, p) => refused(&format!(
                "{m} {p}{}",
                cmd.map(|c| format!("?cmd={c}")).unwrap_or_default()
            )),
        }
    }

    fn window_request(
        &self,
        req: &RequestData,
        live: Option<&Live<'_>>,
        path: &str,
        w: &Window,
    ) -> ResponseData {
        match path {
            "/e1cib/cmi/cmiStartData" => match self.start_data(live, w) {
                Ok(x) => cached(xml(x), "private"),
                Err(r) => r,
            },
            "/e1cib/cmi/cmiUpdateInterface" => match live {
                Some(l) => self.cmi_update_interface(req, l, w),
                None => refused("командный интерфейс вне сеанса (cmi/cmiUpdateInterface)"),
            },
            "/e1cib/cmi/commands" => self.commands(req, live, w),
            "/e1cib/cmi/funcMenu" => self.func_menu(req, live, w),
            "/e1cib/pictureCollection/info" => match &w.pictures_xml {
                Ok(x) => cached(xml(x.clone()), "private"),
                Err(r) => refused(&format!(
                    "картинки конфигурации (pictureCollection/info): {r}"
                )),
            },
            "/e1cib/cmi/point" => self.point(req, live, w, ""),
            p if p.starts_with("/e1cib/cmi/point/") => {
                self.point(req, live, w, p.trim_start_matches("/e1cib/cmi/point/"))
            }
            p if p.starts_with("/e1cib/cmi/handlerEx/") => {
                self.handler(req, p.trim_start_matches("/e1cib/cmi/handlerEx/"))
            }
            p if p.starts_with("/e1cib/cmi/command/") => {
                self.command(p.trim_start_matches("/e1cib/cmi/command/"))
            }
            p if p.starts_with("/e1cib/cmi/url/") => {
                self.object_command_url(live, p.trim_start_matches("/e1cib/cmi/url/"))
            }
            p if p.starts_with("/e1cib/cmi/handler/") => {
                self.navigation_handler(p.trim_start_matches("/e1cib/cmi/handler/"))
            }
            p if p.starts_with("/e1cib/pictureCollection/item/") => {
                self.picture(p.trim_start_matches("/e1cib/pictureCollection/item/"))
            }
            p => refused(&format!(
                "GET {p}{}",
                query(req, "cmd")
                    .map(|c| format!("?cmd={c}"))
                    .unwrap_or_default()
            )),
        }
    }

    fn login(&self, req: &RequestData) -> ResponseData {
        if let Some(r) = client_build_refusal(req) {
            return r;
        }
        self.reap_idle();
        if req.body.is_empty() && query(req, "sid").is_none() {
            return self.plain_login(req);
        }
        let blob = match w::cred_from_json(&req.body) {
            Ok(b) => b,
            Err(e) => return refused(&format!("тело входа не cred ({e})")),
        };
        match query(req, "sid") {
            None => self.round1(req, &blob),
            Some(sid) => self.next_round(req, &sid.to_ascii_lowercase(), &blob),
        }
    }

    fn plain_login(&self, req: &RequestData) -> ResponseData {
        let context = self.context();
        let opened = self
            .process
            .open_client_session_raising(&context, None, |info| self.start_raised(req, info));
        match opened {
            Ok(handle) => self.opened(
                handle,
                None,
                None,
                query(req, "version").unwrap_or_default().to_owned(),
                cln_id(req),
            ),
            Err(StartError::Process(ProcessError::Unauthorized)) => match random_guid() {
                Ok(g) => wire::login_refused(&req.method, &req.path, &g),
                Err(e) => exception(e.status(), &e.to_string()),
            },
            Err(StartError::Process(e)) => exception(e.status(), &e.to_string()),
            Err(StartError::Raised(r)) => r,
        }
    }

    fn start_raised(&self, req: &RequestData, error: &bsl_vm::Exception) -> ResponseData {
        let info = match error {
            bsl_vm::Exception::Catchable(info) => info,
            bsl_vm::Exception::Fatal(f) => {
                let cause = f.cause.as_deref().map(error_chain).unwrap_or_default();
                eprintln!(
                    "yellowcode: the start of a session failed: {} <- {cause}",
                    f.text
                );
                return refused(&format!(
                    "исключение компиляции при начале сеанса (CompileException): {} <- {cause}",
                    f.text
                ));
            }
        };
        eprintln!(
            "yellowcode: the start of a session raised: {}; stack: {}",
            error_chain(info),
            error_stack(info)
        );
        let language = request_language(req);
        let lang = match &language {
            Language::Known(lang) => Some(*lang),
            Language::Absent | Language::Other(_) => None,
        };
        if let Language::Other(tag) = &language
            && platform_text(info)
        {
            return refused(&format!("текст ошибки платформы на языке {tag}"));
        }
        let origin = req.base_url.trim_end_matches('/').to_owned();
        let module_ids = &self.model.module_ids;
        let lookup = |m: &str| module_ids.get(m).cloned();
        let sysver = query(req, "version").unwrap_or_default();
        let place = raised::Place {
            origin: &origin,
            sysver,
            lang: lang.unwrap_or_else(|| self.process.interface_language()),
            module_id: &lookup,
        };
        match raised::answer(info, &place) {
            Ok(r) => r,
            Err(refusal) => refused(&format!(
                "{refusal}; исключение при начале сеанса: {}",
                error_chain(info)
            )),
        }
    }

    fn round1(&self, req: &RequestData, blob: &[u8]) -> ResponseData {
        let Some(name) = cred::parse_cred_req1(blob) else {
            return match random_guid() {
                Ok(g) => wire::login_refused(&req.method, &req.path, &g),
                Err(e) => exception(e.status(), &e.to_string()),
            };
        };
        if !self.process.has_users() {
            return refused("вход с паролем в базу без пользователей");
        }
        let record = self
            .process
            .login_record(&name)
            .filter(|r| !r.upper_hash.is_empty());
        if record.as_ref().is_some_and(|r| !r.standard) {
            return refused("вход паролем пользователя без стандартной аутентификации");
        }
        if record
            .as_ref()
            .is_some_and(|r| r.algorithm != v8users::password::Algorithm::Sha1 && r.salt.is_empty())
        {
            return refused("пароль с солью, которая не 32 байта в base64");
        }
        let (noise, pad, sid) = match (random::<16>(), random::<16>(), random_guid()) {
            (Ok(n), Ok(p), Ok(g)) => (n, p, g),
            _ => return exception(500, &ProcessError::Internal.to_string()),
        };
        let ans2 = match &record {
            Some(r) => cred::build_cred_ans2(&noise, r.algorithm.code(), &r.salt, false, &pad),
            None => cred::build_cred_ans2(&noise, 0, &[], false, &pad),
        };
        let mut pending = self.lock_pending();
        pending.retain(|_, p| p.started.elapsed() < PENDING_LIFE);
        if pending.len() >= MAX_PENDING
            && let Some(oldest) = pending
                .iter()
                .min_by_key(|(_, p)| p.started)
                .map(|(k, _)| k.clone())
        {
            pending.remove(&oldest);
        }
        pending.insert(
            sid.clone(),
            Pending {
                name,
                record,
                version: query(req, "version").unwrap_or_default().to_owned(),
                cln_id: cln_id(req),
                stage: Stage::Answered,
                started: Instant::now(),
            },
        );
        drop(pending);
        self.cred_answer(&sid, &ans2)
    }

    fn cred_answer(&self, sid: &str, blob: &[u8]) -> ResponseData {
        let mut r = answer(
            200,
            Some("application/json"),
            w::cred_json(blob).into_bytes(),
        );
        r.headers.push((
            "vrs-session".to_owned(),
            wire::vrs_session(sid, &self.model.confver_bytes),
        ));
        r
    }

    fn next_round(&self, req: &RequestData, sid: &str, blob: &[u8]) -> ResponseData {
        let mut pending = self.lock_pending();
        let Some(p) = pending.get_mut(sid) else {
            return wire::session_gone(&req.method, &req.path, sid);
        };
        match std::mem::replace(&mut p.stage, Stage::Refused) {
            Stage::Answered => {
                let rc = p
                    .record
                    .as_ref()
                    .and_then(|r| cred::open_cred_req3(blob, &cred::stored_key(&r.upper_hash)));
                let Some(rc) = rc else {
                    let name = p.name.clone();
                    drop(pending);
                    if let Err(e) = self
                        .process
                        .log_authentication_error(&name, appobj::AppKind::ThinClient)
                    {
                        return exception(e.status(), &e.to_string());
                    }
                    return self.cred_answer(sid, &[]);
                };
                let (Ok(rs), Ok(pad)) = (random::<32>(), random::<16>()) else {
                    drop(pending);
                    return self.cred_answer(sid, &[]);
                };
                p.stage = Stage::Proved(rs);
                drop(pending);
                self.cred_answer(sid, &cred::build_cred_ans4(&rc, &rs, &pad))
            }
            Stage::Proved(rs) => {
                let Some(password) = cred::open_cred_req5(blob, &rs) else {
                    drop(pending);
                    return wire::login_refused(&req.method, &req.path, sid);
                };
                let (name, version) = (p.name.clone(), p.version.clone());
                let record = p.record.clone();
                let cln = p.cln_id;
                drop(pending);
                let context = self.context();
                let opened = self.process.open_client_session_raising(
                    &context,
                    Some(Credentials::new(&name, &password)),
                    |info| self.start_raised(req, info),
                );
                let (handle, record) = match (opened, record) {
                    (Ok(h), Some(r)) => (h, r),
                    (Ok(h), None) => {
                        let _ = self.process.close_client_session(&self.context(), h);
                        return wire::login_refused(&req.method, &req.path, sid);
                    }
                    (Err(StartError::Process(ProcessError::Unauthorized)), _) => {
                        return wire::login_refused(&req.method, &req.path, sid);
                    }
                    (Err(StartError::Process(e)), _) => {
                        return exception(e.status(), &e.to_string());
                    }
                    (Err(StartError::Raised(r)), _) => return r,
                };
                if self.lock_pending().remove(sid).is_none() {
                    let _ = self.process.close_client_session(&self.context(), handle);
                    return wire::login_refused(&req.method, &req.path, sid);
                }
                self.opened(handle, Some(sid.to_owned()), Some(&record), version, cln)
            }
            Stage::Refused => {
                drop(pending);
                wire::login_refused(&req.method, &req.path, sid)
            }
        }
    }

    fn opened(
        &self,
        handle: SessionHandle,
        seance: Option<String>,
        user: Option<&LoginRecord>,
        version: String,
        cln_id: Option<[u8; 16]>,
    ) -> ResponseData {
        if let Err(e) = self.process.set_client_id(handle, cln_id) {
            let _ = self.process.close_client_session(&self.context(), handle);
            return exception(e.status(), &e.to_string());
        }
        let shown = user
            .map(|r| Shown {
                name: r.user.name.clone(),
                full_name: r.user.full_name.clone(),
            })
            .unwrap_or_default();
        let started = self
            .process
            .session_number(handle)
            .ok_or(ProcessError::Gone)
            .and_then(|n| match seance {
                Some(s) => Ok((n, s)),
                None => random_guid().map(|g| (n, g)),
            });
        let (number, seance) = match started {
            Ok(x) => x,
            Err(e) => {
                let _ = self.process.close_client_session(&self.context(), handle);
                return exception(e.status(), &e.to_string());
            }
        };
        self.process.application().open_notifications(number);
        let m = &self.model;
        let own_types = self.types_of(handle);
        let types_version = own_types
            .as_ref()
            .map_or(m.types_hash.as_str(), |t| t.version.as_str());
        let (user_id, roles, cred_ans6, ticks) = match user {
            Some(r) => (
                r.user.uuid.to_string(),
                r.role_set,
                "<app:credAns6>c3Vj</app:credAns6>".to_owned(),
                ticks_left(r.password_changed_utc, SystemTime::now()),
            ),
            None => (self.nobody.clone(), 0, "<app:credAns6/>".to_owned(), 0),
        };
        let body = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
noFontConfigOnServer=\"false\" noFontsOnServer=\"false\" confNotSaved=\"false\">\
<app:infoBaseInstanceID>{}</app:infoBaseInstanceID><app:infoBaseAlias>{}</app:infoBaseAlias>\
<app:locale name=\"{}\" useSeanceFormats=\"true\" firstDayOfWeek=\"0\"/>{}\
<app:config>{cv}</app:config><app:assemblyVersion>{cv}</app:assemblyVersion><app:types>{}</app:types>\
<app:user>{user_id}</app:user><app:rolesID>{roles}</app:rolesID><app:seance>{seance}</app:seance><app:seanceNo>{number}</app:seanceNo>\
<app:userRunMode>2</app:userRunMode><app:configRunMode>1</app:configRunMode>{splash}\
<app:compatibilityMode>{c}</app:compatibilityMode><app:compatibilityModeLive>{c}</app:compatibilityModeLive>\
<app:interfaceCompatibilityMode>0</app:interfaceCompatibilityMode><app:userSeparatorsEmpty>true</app:userSeparatorsEmpty>\
<app:training>false</app:training><app:modalityUseMode>{modality}</app:modalityUseMode>\
<app:rigthClientsStart>127</app:rigthClientsStart><app:syncCallsUseMode>2</app:syncCallsUseMode>\
<app:interactiveSecurity>1</app:interactiveSecurity><app:defaultPaperWidth>210</app:defaultPaperWidth>\
<app:defaultPaperHeight>297</app:defaultPaperHeight><app:beginningOfCentury>1950</app:beginningOfCentury>\
<app:infoBaseInFileMode>true</app:infoBaseInFileMode><app:countryUA>false</app:countryUA>{cred_ans6}\
<app:passwordRequirementsComplianceStatus>0</app:passwordRequirementsComplianceStatus>\
<app:passwordExpirationTicksLeft>{ticks}</app:passwordExpirationTicksLeft><app:passwordMinLength>0</app:passwordMinLength>\
<app:cannotChangePassword>false</app:cannotChangePassword></response>",
            self.instance_id,
            esc(&self.config.alias),
            esc(&self.config.locale),
            m.langs,
            types_version,
            cv = m.confver,
            c = m.compat,
            modality = m.modality,
            splash = splash_xml(&m.splash),
        );
        self.lock().insert(
            seance.clone(),
            Seance {
                handle,
                version,
                user_id,
                shown,
                turn: Arc::default(),
                forms: None,
                options: None,
                interface_updates: 0,
                messages: Vec::new(),
                ext_md: Arc::new(std::sync::RwLock::new(
                    form_host::proto::extmd::ExtMdRegistry::new(),
                )),
            },
        );
        let token = wire::vrs_session(&seance, &m.confver_bytes);
        if let Err(e) = self.process.set_temp_token(handle, &token) {
            return exception(e.status(), &e.to_string());
        }
        let mut r = xml(body);
        r.headers.push(("vrs-session".to_owned(), token));
        r
    }

    fn update_interface(&self, live: &Live<'_>) -> ResponseData {
        let fresh = match self.options(live.handle) {
            Ok(o) => o,
            Err(r) => return r,
        };
        let mut sessions = self.lock();
        let Some(seance) = sessions.get_mut(live.id) else {
            return refused("обновление интерфейса: сеанс завершён");
        };
        seance.interface_updates += 1;
        let digest = <w::Sha256 as w::Digest>::digest(
            format!("{}\nupdate {}", fresh.version, seance.interface_updates).as_bytes(),
        );
        let mut b = [0u8; 16];
        for (to, from) in b.iter_mut().zip(digest) {
            *to = from;
        }
        let version = wire::guid(&b);
        if let Some(forms) = &seance.forms {
            forms.set_fover(version.clone());
        }
        seance.options = Some(Options {
            version,
            hidden: fresh.hidden,
        });
        xml(EMPTY_RESPONSE)
    }

    fn cmi_update_interface(&self, req: &RequestData, live: &Live<'_>, w: &Window) -> ResponseData {
        if let Some(raw) = query_ci(req, "fillsubsimgsize")
            && parse_xdto_bool(raw).is_none()
        {
            return exception(400, "Invalid fillsubsimgsize parameter");
        }
        let opts = match self.session_options(live) {
            Ok(o) => o,
            Err(r) => return r,
        };
        let start = match self.start_data(Some(live), w) {
            Ok(x) => x,
            Err(r) => return r,
        };
        let id = &self.model.config_id;
        let current_url = match query(req, "np").and_then(parse_navigation_point) {
            Some(np) if !np.is_null() => {
                match self.url_by_navigation_point(Some(live), w, &opts.hidden, &np, true) {
                    Ok(u) if !u.is_empty() => Some(u),
                    Ok(_) | Err(2) => None,
                    Err(code) => return cmi_error(code),
                }
            }
            _ => None,
        };
        let Some(body) = start
            .find("<response")
            .and_then(|a| start[a..].find('>').map(|b| a + b + 1))
            .and_then(|a| start.rfind("</response>").map(|b| &start[a..b]))
        else {
            return refused(
                "командный интерфейс после обновления (cmi/cmiUpdateInterface): нет стартовых данных",
            );
        };
        let ns = " xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\"";
        let inner = body.replace(ns, "");
        let current_tag = current_url
            .map(|u| format!("<currentNPUrl{ns}>{}</currentNPUrl>", esc(&u)))
            .unwrap_or_default();
        wire::no_cache(xml(format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<foVer{ns}>{}</foVer><defaultNP{ns} fragment=\"{id}\" subTheme=\"0:{id}\"/>\
{current_tag}<startUpData{ns}>{inner}</startUpData></response>",
            opts.version
        )))
    }

    fn ecs_status(&self, live: &Live<'_>) -> ResponseData {
        let anonymous = self
            .lock()
            .get(live.id)
            .is_some_and(|s| s.user_id == self.nobody);
        if !anonymous {
            return refused(
                "состояние системы взаимодействия для пользователя базы (ecs?cmd=status)",
            );
        }
        xml(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" bound=\"false\" \
clientId=\"\" admin=\"true\"/>"
                .to_owned(),
        )
    }

    fn types_of(&self, handle: SessionHandle) -> Option<Arc<UserTypes>> {
        if !self.process.has_users() {
            return None;
        }
        let user = self.process.session_user(handle).filter(|u| !u.no_users)?;
        let common = self.model.types_xml.as_ref().ok()?;
        let app = self.process.application();
        let anonymous = appobj::SessionUser {
            uuid: Default::default(),
            name: String::new(),
            full_name: String::new(),
            roles: Vec::new(),
            no_users: true,
        };
        let base = app.cmi_roles_for_user(&anonymous);
        let own = app.cmi_roles_for_user(&user);
        let c = &app.model().config;
        let views = |roles: Option<&[brace::Guid]>| -> Vec<bool> {
            with_access(app, roles, |access| {
                c.objects
                    .iter()
                    .filter(|o| model::is_ref_group_kind(o.kind))
                    .map(|o| (access.has)(&o.id.to_string(), "View"))
                    .collect()
            })
        };
        let mine = views(own.as_deref());
        if mine == views(base.as_deref()) {
            return None;
        }
        let mut known = self
            .types_by_rights
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(t) = known.get(&mine) {
            return Some(t.clone());
        }
        let xml = with_access(app, own.as_deref(), |access| {
            model::types_with_access(common, c, &|o| (access.has)(&o.id.to_string(), "View"))
        });
        let made = Arc::new(UserTypes {
            version: model::text_version(&xml),
            xml,
        });
        if known.len() >= 64 {
            known.clear();
        }
        known.insert(mine, made.clone());
        Some(made)
    }

    fn desktop(&self, live: Option<&Live<'_>>, prefix: &str) -> Result<String, ResponseData> {
        let window = self.window_of(live);
        let Ok(w) = &*window else {
            return Ok(form_host::proto::session::desktop_xml(None, &[], prefix));
        };
        let Some(home) = &w.home else {
            return Ok(form_host::proto::session::desktop_xml(None, &[], prefix));
        };
        let objects: Vec<&str> = home
            .forms
            .iter()
            .flat_map(|f| f.objects.iter().map(String::as_str))
            .collect();
        let hidden = self.options_hiding(
            live,
            objects,
            "формы начальной страницы с функциональными опциями (startInfo)",
        )?;
        let forms: Vec<(&form_host::proto::session::DesktopForm, bool)> = home
            .forms
            .iter()
            .filter(|f| !f.objects.iter().any(|o| hidden.contains(o)))
            .map(|f| (&f.form, f.visible))
            .collect();
        Ok(form_host::proto::session::desktop_xml(
            Some(&home.state),
            &forms,
            prefix,
        ))
    }

    fn window_of(&self, live: Option<&Live<'_>>) -> WinRef<'_> {
        let Some(user) = live
            .filter(|_| self.process.has_users())
            .and_then(|l| self.process.session_user(l.handle))
            .filter(|u| !u.no_users)
        else {
            return WinRef::Base(&self.model.window);
        };
        let app = self.process.application();
        let roles = app.cmi_roles_for_user(&user);
        let mut key: Vec<String> = roles
            .iter()
            .flatten()
            .map(|g| g.to_string().to_ascii_lowercase())
            .collect();
        key.sort();
        key.dedup();
        if let Some(w) = self
            .windows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return WinRef::Own(Arc::clone(w));
        }
        let built = Arc::new(with_access(app, roles.as_deref(), |access| {
            model::window(
                &app.model().config,
                &self.model.config_id,
                &self.model.lang,
                self.model.interface,
                self.model.compat,
                access,
            )
        }));
        self.windows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, Arc::clone(&built));
        WinRef::Own(built)
    }

    fn standard_panels(&self, live: &Live<'_>) -> String {
        let served = |w: &Window| {
            w.sections.iter().all(|s| {
                self.section_hidden(s, Some(live), "startInfo")
                    .is_ok_and(|hidden| matches!(s.func_menu_xml(&hidden), Ok(Some(_))))
            })
        };
        let window = self.window_of(Some(live));
        match (&self.model.panels, &*window) {
            (Ok(Some(p)), Ok(w)) if served(w) => p.clone(),
            _ if self.model.interface.is_v85() => format!(
                "<app:panels><app:left><app:panel><app:uuid>{P_SECTIONS}</app:uuid></app:panel></app:left>\
<app:panelDef id=\"{P_SECTIONS}\"/><app:panelDef id=\"{P_FUNCTIONS}\"/><app:panelDef id=\"{P_FAVORITES}\"/>\
<app:panelDef id=\"{P_HISTORY}\"/><app:panelDef id=\"{P_OPEN}\"/></app:panels>"
            ),
            _ => format!(
                "<app:panels><app:top><app:panel><app:uuid>{P_SECTIONS}</app:uuid></app:panel></app:top>\
<app:top><app:panel><app:uuid>{P_OPEN}</app:uuid></app:panel></app:top>\
<app:panelDef id=\"{P_SECTIONS}\"/><app:panelDef id=\"{P_FUNCTIONS}\"/><app:panelDef id=\"{P_FAVORITES}\"/>\
<app:panelDef id=\"{P_HISTORY}\"/><app:panelDef id=\"{P_OPEN}\"/></app:panels>"
            ),
        }
    }

    fn error_processing_settings(&self, user: &str) -> String {
        let app = self.process.application();
        let records = appobj::error_processing_records(app).unwrap_or_default();
        let of = |who: &str| {
            records
                .iter()
                .find(|r| {
                    r.user == who && r.object == "ErrorProcessingSettings" && r.settings.is_empty()
                })
                .and_then(|r| r.text.as_deref())
                .and_then(errors::Settings::parse)
        };
        let user = (!user.is_empty()).then(|| of(user)).flatten();
        errors::session_settings(of(errors::COMMON_SETTINGS_USER), user)
    }

    fn start_info(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let m = &self.model;
        let speed = appobj::ClientConnectionSpeed::of_start_info(query(req, "connSpeed"));
        if let Err(e) = self.process.set_client_connection_speed(live.handle, speed) {
            return refused(&format!("стартовые параметры (misc?cmd=startInfo): {e}"));
        }
        if m.interface == Interface::Version82EnableTaxi {
            if query(req, "intMode").is_some() {
                return refused(
                    "интерфейс Version8_2EnableTaxi с параметром intMode (не наблюдалось)",
                );
            }
            if self
                .stored_client_settings_flags(live)
                .is_some_and(|f| f & 0x2080 != 0)
            {
                return refused(
                    "интерфейс Version8_2EnableTaxi с вариантом интерфейса, сохранённым пользователем (не наблюдалось)",
                );
            }
        }
        let compress = texts::text(match negotiate(header(req, "Accept-Encoding")) {
            Encoding::Zstd => texts::COMPRESS_ZSTD,
            Encoding::Deflate => texts::COMPRESS_DEFLATE,
            Encoding::Identity => texts::COMPRESS_NONE,
        });
        let zero = "00000000-0000-0000-0000-000000000000";
        let server_type = server_type(std::env::consts::OS);
        let version = live.version;
        let fo_version = match self.session_options(live) {
            Ok(o) => o.version,
            Err(r) => return r,
        };
        let interface = interface_attributes(m.interface);
        let user = live.shown.name.clone();
        let app = self.process.application();
        let [
            (_, main_window_ver),
            (_, notify_window_ver),
            (_, state_window_ver),
            (_, desktop_ver),
        ] = form_host::proto::session::start_window_versions(&app.model().config, |key| {
            appobj::system_settings_record(app, key, "", &user)
                .ok()
                .flatten()
                .map(|r| r.version)
        });
        let (all_functions, save_user_data) = match self.configuration_rights(live.handle) {
            Ok(r) => r,
            Err(r) => return r,
        };
        let panels = self.current_panels(live);
        let choice_history = {
            let day = query(req, "clientTime")
                .and_then(choice_history::client_day)
                .unwrap_or_else(choice_history::server_day);
            let mut map = self
                .choice_history
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let written = map.get_mut(live.user_id).map_or_else(String::new, |h| {
                h.age(&day);
                h.write("app:")
            });
            if written.is_empty() {
                String::from("<app:choiceHistory/>")
            } else {
                format!("<app:choiceHistory>{written}</app:choiceHistory>")
            }
        };
        let styles = styles::style_entries(&self.process.application().model().config, m.interface);
        let desktop = match self.desktop(Some(live), "app:") {
            Ok(d) => d,
            Err(r) => return r,
        };
        let error_settings = self.error_processing_settings(&live.shown.name);
        let ext = extensions::start_info(&self.process.application().options().extensions, "ru");
        let has_ext = if ext.has_ext { "true" } else { "false" };
        let ext_name: String = ext
            .ext_names
            .iter()
            .map(|n| format!("<app:extName>{}</app:extName>", esc(n)))
            .collect();
        let disabled_ext_name: String = ext
            .disabled_ext_names
            .iter()
            .map(|n| format!("<app:disabledExtName>{}</app:disabledExtName>", esc(n)))
            .collect();
        let ext_issue: String = ext
            .ext_issues
            .iter()
            .map(|n| format!("<app:extIssue>{}</app:extIssue>", esc(n)))
            .collect();
        let ext_version: String = ext
            .ext_versions
            .iter()
            .map(|v| format!("<app:extensionVersion>{v}</app:extensionVersion>"))
            .collect();
        let body = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:cmi=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:us=\"http://v8.1c.ru/8.2/managed-application/user-settings\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
hasConfigExt=\"{has_ext}\" mainWindowMode=\"Normal\" infoBaseInstanceID=\"{}\" confName=\"{shown}\" commConfName=\"{shown}\" \
commConfURL=\"\" commProvName=\"{}\" commProvURL=\"{vendor_url}\" subsystemsPanelVer=\"{zero}\" foVer=\"{fo_version}\" \
mainWindowOptionsVer=\"{main_window_ver}\" notifyWindowOptionsVer=\"{notify_window_ver}\" \
stateWindowOptionsVer=\"{state_window_ver}\" desktopSpliterPosVer=\"{desktop_ver}\" desktopFormsWindowSettingsVerHash=\"{EMPTY_MD5}\" enableOutput=\"true\" \
allowAllFunctionsMode=\"{all_functions}\" allowSaveUserData=\"{save_user_data}\" clientSettings=\"{client_settings}\" debugServerHTTP=\"\" \
allowFullTextSearch=\"true\" {interface} searchFormPresent=\"false\" allowMWMNormal=\"true\" \
allowMWMWorkplace=\"true\" allowMWMEmbeddedWorkplace=\"true\" allowMWMFullscreenWorkplace=\"true\" allowMWMKiosk=\"true\">\
<app:navStartPoint fragment=\"{id}\" subTheme=\"0:{id}\"/>{desktop}\
{styles}<app:fullConfName>{}</app:fullConfName>{ext_name}{disabled_ext_name}<app:extensionLicensingText/>\
<app:configLicenseInfo>{}</app:configLicenseInfo>{ext_issue}<app:compress>{}</app:compress>{panels}{choice_history}\
{}{}<app:externalResourceMode/><app:deploymentType>2</app:deploymentType>\
{error_settings}\
<app:configHash>{}</app:configHash><app:configCode>{name}</app:configCode><app:configVersion>{}</app:configVersion>\
{data_zone}<app:configChangeEnabled>{change}</app:configChangeEnabled>{ext_version}<app:serverVersion>{}</app:serverVersion>\
<app:serverType>{server_type}</app:serverType><app:serverDBMS>DBEng8</app:serverDBMS><app:serverNeedFunctionalities/>\
<app:urlExtDataSupport>true</app:urlExtDataSupport><app:startupErrorProcessingSettings>\
<app:helpTextFormatted>false</app:helpTextFormatted><app:helpText/><app:helpUrl/><app:serviceUrl/><app:additionalInfo/>\
</app:startupErrorProcessingSettings><app:appVariant/><app:dataZoneStringExclCondOff/><app:confCaption/>\
<app:confShortCaption/></response>",
            self.instance_id,
            esc(&m.vendor),
            esc(&m.full_name()).replace("&quot;", "\""),
            esc(texts::text(texts::LICENSE_NOT_CHECKED)),
            esc(compress),
            element("userName", &live.shown.name),
            element("fullUserName", &live.shown.full_name),
            m.confver,
            esc(&m.version),
            esc(version),
            name = esc(&m.name),
            shown = esc(&m.presentation),
            id = m.config_id,
            vendor_url = esc(&m.vendor_url),
            client_settings = self
                .stored_client_settings_flags(live)
                .unwrap_or(if m.compat < 80303 { 256 } else { 272 },),
            data_zone = if m.separators == 0 {
                "<app:dataZoneString/>".to_owned()
            } else {
                format!(
                    "<app:dataZoneString>{}</app:dataZoneString>",
                    vec!["+"; m.separators].join(",")
                )
            },
            change = !m.supported,
        );
        xml(body)
    }

    fn stored_client_settings_flags(&self, live: &Live<'_>) -> Option<u32> {
        let app_arc = Arc::clone(self.process.application());
        self.process
            .client_call_in(&self.context(), live.handle, None, |_app, ex| {
                for key in [
                    "Common/ClientSettings",
                    "Общее/НастройкиКлиентскогоПриложения",
                ] {
                    if let Ok(appobj::UserSettingLoad {
                        value: Some(appobj::UserSettingValue::ClientSettings { flags, .. }),
                        ..
                    }) = appobj::user_settings_load(&app_arc, ex, 0, key, "", None)
                    {
                        return Ok(Some(flags));
                    }
                }
                Ok(None)
            })
            .ok()
            .flatten()
    }

    fn commands(&self, req: &RequestData, live: Option<&Live<'_>>, w: &Window) -> ResponseData {
        match query(req, "fragment") {
            Some(f) if f == self.model.config_id => {
                let main = match self.main_of(live, w) {
                    Ok(m) => m,
                    Err(r) => return r,
                };
                if let Some(body) = query(req, "categories").and_then(|c| main.commands_xml(c)) {
                    return cached(xml(body), "private");
                }
                let mut r = empty(204);
                r.headers.push((
                    "Cache-Control".to_owned(),
                    "private, max-age=31536000".to_owned(),
                ));
                r
            }
            Some(f) => match (section_in(w, f), query(req, "categories")) {
                (Some(s), Some(c @ ("1" | "4" | "5"))) => {
                    let cats = match c {
                        "1" => 1,
                        "4" => 4,
                        _ => 5,
                    };
                    let hidden = match self.section_hidden(s, live, "cmi/commands") {
                        Ok(h) => h,
                        Err(r) => return r,
                    };
                    match s.commands_xml(&hidden, cats) {
                        Ok(Some(x)) => cached(xml(x), "private"),
                        Ok(None) if cats != 5 => cached(empty(204), "private"),
                        Ok(None) => refused(&format!(
                            "раздел {} без видимых команд (cmi/commands)",
                            s.name
                        )),
                        Err(r) => {
                            refused(&format!("команды раздела {} (cmi/commands): {r}", s.name))
                        }
                    }
                }
                (Some(s), c) => refused(&format!(
                    "команды раздела {} категорий {} (cmi/commands)",
                    s.name,
                    c.unwrap_or_default()
                )),
                (None, _) => refused(&format!("команды раздела {} (cmi/commands)", self.named(f))),
            },
            None => refused("команды раздела без fragment (cmi/commands)"),
        }
    }

    fn section_hidden(
        &self,
        s: &sections::Section,
        live: Option<&Live<'_>>,
        what: &str,
    ) -> Result<std::collections::HashSet<String>, ResponseData> {
        if let Err(r) = &self.model.hiding_options {
            return Err(refused(&format!(
                "команды раздела {} ({what}): {r}",
                s.name
            )));
        }
        Ok(
            if self
                .model
                .hiding_options
                .as_ref()
                .is_ok_and(|h| h.is_empty())
            {
                std::collections::HashSet::new()
            } else {
                match live.map(|l| self.session_options(l)) {
                    Some(Ok(o)) => o.hidden,
                    Some(Err(r)) => return Err(r),
                    None => {
                        return Err(refused(&format!(
                            "команды раздела {} с функциональными опциями вне сеанса ({what})",
                            s.name
                        )));
                    }
                }
            },
        )
    }

    fn main_of(
        &self,
        live: Option<&Live<'_>>,
        w: &Window,
    ) -> Result<sections::MainSection, ResponseData> {
        let hidden = self.main_options(live, w)?;
        if hidden.is_empty() {
            return Ok(w.main.clone());
        }
        Ok(w.main.without(&hidden))
    }

    fn start_data(&self, live: Option<&Live<'_>>, w: &Window) -> Result<String, ResponseData> {
        let mut start = w.cmi_xml.replace(model::CONFVER_SLOT, &self.model.confver);
        self.option_rows(live)?;
        let hidden = self.main_options(live, w)?;
        if w.shortcuts.hides(&hidden) {
            let full = w.shortcuts.xml(&std::collections::HashSet::new());
            start = start.replacen(full.as_str(), &w.shortcuts.xml(&hidden), 1);
        }
        let sections: Vec<String> = w
            .sections
            .iter()
            .map(|s| s.id.to_ascii_lowercase())
            .collect();
        let hidden = self.options_hiding(
            live,
            sections.iter().map(String::as_str).collect(),
            "разделы с функциональными опциями (cmi/cmiStartData)",
        )?;
        for id in &sections {
            if !hidden.contains(id) {
                continue;
            }
            for (open, close) in [
                (format!("<section id=\"{id}\""), "</section>"),
                (format!("<data><np fragment=\"{id}\""), "</data>"),
            ] {
                let Some(at) = start.find(&open) else {
                    return Err(refused(&format!(
                        "раздел {id}, скрытый функциональными опциями (cmi/cmiStartData)"
                    )));
                };
                let Some(len) = start[at..].find(close) else {
                    return Err(refused(&format!(
                        "раздел {id}, скрытый функциональными опциями (cmi/cmiStartData)"
                    )));
                };
                start.replace_range(at..at + len + close.len(), "");
            }
        }
        let main = self.main_of(live, w)?;
        let (full, own) = (w.main.panels_xml(), main.panels_xml());
        if full == own {
            return Ok(start);
        }
        match start.matches(full.as_str()).count() {
            1 => Ok(start.replacen(full.as_str(), &own, 1)),
            _ => Err(refused(
                "главный раздел без команд, скрытых функциональными опциями (cmi/cmiStartData)",
            )),
        }
    }

    fn main_options(
        &self,
        live: Option<&Live<'_>>,
        w: &Window,
    ) -> Result<std::collections::HashSet<String>, ResponseData> {
        let objects: Vec<&str> = w
            .main
            .option_objects()
            .chain(w.shortcuts.option_objects())
            .collect();
        self.options_hiding(
            live,
            objects,
            "главный раздел с командами функциональных опций (cmi/cmiStartData)",
        )
    }

    fn options_hiding(
        &self,
        live: Option<&Live<'_>>,
        objects: Vec<&str>,
        what: &str,
    ) -> Result<std::collections::HashSet<String>, ResponseData> {
        let objects: Vec<&str> = match &self.model.hiding_split {
            Ok(split) => objects
                .into_iter()
                .filter(|id| {
                    split
                        .known
                        .iter()
                        .flat_map(|(_, o)| o)
                        .chain(split.unknown.iter().flat_map(|u| &u.objects))
                        .any(|o| o == id)
                })
                .collect(),
            Err(_) => objects,
        };
        if objects.is_empty() {
            return Ok(std::collections::HashSet::new());
        }
        let unknown = match &self.model.hiding_split {
            Ok(split) => split
                .unknown
                .iter()
                .find(|u| u.objects.iter().any(|o| objects.contains(&o.as_str())))
                .map(|u| u.reason.clone()),
            Err(r) => Some(r.clone()),
        };
        if let Some(r) = unknown {
            return Err(refused(&format!("{what}: {r}")));
        }
        let hidden = match live.map(|l| self.session_options(l)) {
            Some(Ok(o)) => o.hidden,
            Some(Err(r)) => return Err(r),
            None => return Err(refused(&format!("{what} вне сеанса"))),
        };
        Ok(objects
            .into_iter()
            .filter(|id| hidden.contains(*id))
            .map(str::to_owned)
            .collect())
    }

    fn func_menu(&self, req: &RequestData, live: Option<&Live<'_>>, w: &Window) -> ResponseData {
        let body = match query(req, "fragment") {
            Some(f) if f == self.model.config_id => self.main_of(live, w).and_then(|m| {
                m.func_menu_xml().map_err(|r| {
                    refused(&format!(
                        "меню функций начальной страницы (cmi/funcMenu): {r}"
                    ))
                })
            }),
            Some(f) => match section_in(w, f) {
                Some(s) => self
                    .section_hidden(s, live, "cmi/funcMenu")
                    .and_then(|hidden| match s.func_menu_xml(&hidden) {
                        Ok(Some(x)) => Ok(x),
                        Ok(None) => Err(refused(&format!(
                            "раздел {} без видимых команд (cmi/funcMenu)",
                            s.name
                        ))),
                        Err(r) => Err(refused(&format!(
                            "меню функций раздела {} (cmi/funcMenu): {r}",
                            s.name
                        ))),
                    }),
                None => Err(refused(&format!(
                    "меню функций раздела {} (cmi/funcMenu)",
                    self.named(f)
                ))),
            },
            None => Err(refused("меню функций без fragment (cmi/funcMenu)")),
        };
        match body {
            Ok(x) => {
                let version = self.model.confver.get(..32).unwrap_or_default();
                let etag = format!("\"{version}\"");
                let mut r = if header(req, "If-None-Match").is_some_and(|h| etag_matches(h, &etag))
                {
                    empty(304)
                } else {
                    xml(x)
                };
                r.headers.push(("ETag".to_owned(), etag));
                r.headers.push((
                    "Cache-Control".to_owned(),
                    "private, must-revalidate, max-age=0".to_owned(),
                ));
                r
            }
            Err(r) => r,
        }
    }

    fn has_object_right(
        &self,
        live: Option<&Live<'_>>,
        obj_id: brace::Guid,
        kind: md_model::MdKind,
        right_name: &str,
    ) -> bool {
        let Some(right) = md_model::parts::Right::from_name(right_name) else {
            return true;
        };
        if !right.is_applicable(kind) {
            return true;
        }
        let Some(user) = live.and_then(|l| self.process.session_user(l.handle)) else {
            return true;
        };
        self.process.application().has_right(
            &user,
            appobj::RightTarget::Object(obj_id),
            appobj::Right(right),
        )
    }

    fn type_client_misc_info(
        &self,
        method: &str,
        path: &str,
        live: Option<&Live<'_>>,
    ) -> ResponseData {
        if method != "GET" {
            return exception(405, &texts::request_failed(method, path));
        }
        let seg = path
            .strip_prefix("/e1cib/misc/typeClientMiscInfo")
            .and_then(|rest| rest.strip_prefix('/'))
            .and_then(|rest| rest.split('/').find(|s| !s.is_empty()));
        let Some(seg) = seg else {
            return exception(404, &texts::request_failed(method, path));
        };
        if !wire::is_guid(seg) {
            return exception(405, &texts::request_failed(method, path));
        }
        let clsid = seg.to_ascii_lowercase();
        let (qcm, qcmr, soif, soifr, coi, ibscm, choi) = if let Some(meta) =
            self.model.type_misc.get(&clsid)
        {
            let (qcm, qcmr) = match meta.qcm {
                Some(q) => (q.as_str(), true),
                None => ("SoftInList", false),
            };
            let can_input = self.has_object_right(live, meta.obj_id, meta.kind, "InputByString");
            let coi = meta.create_on_input_use
                && self.has_object_right(live, meta.obj_id, meta.kind, "InteractiveInsert");
            let ibscm = if meta.ibscm_background {
                "Background"
            } else {
                "Directly"
            };
            let choi = if meta.choi_auto { "Auto" } else { "DontUse" };
            (qcm, qcmr, !can_input, true, coi, ibscm, choi)
        } else {
            let is_core = model::CORE85_MISC_TYPES.contains(&clsid.as_str());
            let (qcm, qcmr) = if is_core {
                ("HardInList", true)
            } else {
                ("SoftInList", false)
            };
            (qcm, qcmr, false, false, false, "Directly", "DontUse")
        };
        let body = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
qcm=\"{qcm}\" qcmr=\"{qcmr}\" soif=\"{soif}\" soifr=\"{soifr}\" coi=\"{coi}\" coir=\"true\" \
ibscm=\"{ibscm}\" ibscmr=\"true\" choi=\"{choi}\"/>"
        );
        cached(xml(body), "private")
    }

    fn configuration_rights(&self, handle: SessionHandle) -> Result<(bool, bool), ResponseData> {
        let read = self.process.client_call(&self.context(), handle, |_, ex| {
            Ok((
                configuration_right(ex, "TechnicalSpecialistMode")?,
                configuration_right(ex, "SaveUserData")?,
            ))
        });
        read.map_err(|e| exception(e.status(), &e.to_string()))
    }

    fn session_options(&self, live: &Live<'_>) -> Result<Options, ResponseData> {
        if let Some(o) = self.lock().get(live.id).and_then(|s| s.options.clone()) {
            return Ok(o);
        }
        let o = self.options(live.handle)?;
        if let Some(s) = self.lock().get_mut(live.id) {
            s.options = Some(o.clone());
        }
        Ok(o)
    }

    fn option_rows(&self, live: Option<&Live<'_>>) -> Result<(), ResponseData> {
        let (Some(live), Ok(split)) = (live, &self.model.hiding_split) else {
            return Ok(());
        };
        let names: Vec<String> = split.known.iter().map(|(n, _)| n.clone()).collect();
        if names.is_empty() {
            return Ok(());
        }
        let read = self
            .process
            .client_call(&self.context(), live.handle, |_, ex| {
                for name in &names {
                    let mut args = [bsl_vm::Arg::Val(bsl_vm::Value::from(name.as_str()))];
                    if let Err(e @ bsl_vm::Exception::Fatal(_)) =
                        ex.call_global("ПолучитьФункциональнуюОпцию", &mut args)
                    {
                        return Err(e.into());
                    }
                }
                Ok(())
            });
        read.map_err(|e| exception(e.status(), &e.to_string()))
    }

    fn options(&self, handle: SessionHandle) -> Result<Options, ResponseData> {
        if self.model.options.is_empty() {
            return Ok(Options {
                version: FO_VERSION.to_owned(),
                hidden: std::collections::HashSet::new(),
            });
        }
        let hiding: &[(String, Vec<String>)] = match &self.model.hiding_split {
            Ok(split) => &split.known,
            Err(_) => &[],
        };
        let names = self.model.options.clone();
        let read = self.process.client_call(&self.context(), handle, |_, ex| {
            let mut out = Vec::with_capacity(names.len());
            appobj::read_options_without_rows(ex, true);
            for name in &names {
                let mut args = [bsl_vm::Arg::Val(bsl_vm::Value::from(name.as_str()))];
                out.push(
                    match ex.call_global("ПолучитьФункциональнуюОпцию", &mut args)
                    {
                        Ok(bsl_vm::Value::Bool(b)) => OptionValue::Bool(b),
                        Ok(v) => OptionValue::Other(ex.present(&v)?.to_string_lossy()),
                        Err(e @ bsl_vm::Exception::Fatal(_)) => return Err(e.into()),
                        Err(bsl_vm::Exception::Catchable(_)) => OptionValue::Unread,
                    },
                );
            }
            Ok(out)
        });
        let values = match read {
            Ok(v) => v,
            Err(e) => return Err(exception(e.status(), &e.to_string())),
        };
        let mut text = String::new();
        let mut hidden = std::collections::HashSet::new();
        let mut shown = std::collections::HashSet::new();
        for (name, value) in names.iter().zip(&values) {
            if let Some((_, objects)) = hiding.iter().find(|(n, _)| n == name) {
                match value {
                    OptionValue::Bool(true) => shown.extend(objects.iter().cloned()),
                    OptionValue::Bool(false) | OptionValue::Other(_) | OptionValue::Unread => {
                        hidden.extend(objects.iter().cloned())
                    }
                }
            }
            match value {
                OptionValue::Bool(b) => text.push_str(&format!("{name}={b}\n")),
                OptionValue::Other(t) => text.push_str(&format!("{name}:{t}\n")),
                OptionValue::Unread => {}
            }
        }
        hidden.retain(|o| !shown.contains(o));
        let version = if text.is_empty() {
            FO_VERSION.to_owned()
        } else {
            let digest = <w::Sha256 as w::Digest>::digest(text.as_bytes());
            let mut b = [0u8; 16];
            for (to, from) in b.iter_mut().zip(digest) {
                *to = from;
            }
            wire::guid(&b)
        };
        Ok(Options { version, hidden })
    }

    fn point(
        &self,
        req: &RequestData,
        live: Option<&Live<'_>>,
        w: &Window,
        tail: &str,
    ) -> ResponseData {
        let tail = tail.trim_start_matches('/');
        if tail.is_empty() {
            let id = &self.model.config_id;
            return cached(nav_point_xml(id, &format!("0:{id}")), "private");
        }
        let hidden = match live {
            Some(l) => match self.session_options(l) {
                Ok(o) => o.hidden,
                Err(r) => return r,
            },
            None => std::collections::HashSet::new(),
        };
        if let Some(np) = parse_navigation_point(tail) {
            let use_fo = !matches!(query_ci(req, "useFO"), Some("0"));
            return match self.url_by_navigation_point(live, w, &hidden, &np, use_fo) {
                Ok(url) => cached(
                    xml(format!(
                        "{HEAD}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{}</response>",
                        esc(&url)
                    )),
                    "private",
                ),
                Err(code) => cmi_error(code),
            };
        }
        match self.navigation_point_by_url(live, w, &hidden, tail) {
            Ok((fragment, sub_theme)) => cached(nav_point_xml(&fragment, &sub_theme), "private"),
            Err(code) => cmi_error(code),
        }
    }

    fn url_by_navigation_point(
        &self,
        live: Option<&Live<'_>>,
        w: &Window,
        hidden: &std::collections::HashSet<String>,
        np: &NavPoint,
        use_fo: bool,
    ) -> Result<String, u32> {
        if np.is_null() {
            return Ok(String::new());
        }
        let root_id = &self.model.config_id;
        let root_name = if self.model.compat >= 80303 {
            "startpage"
        } else {
            "desktop"
        };
        if np.sub_kind == 0
            && np.sub_id.eq_ignore_ascii_case(root_id)
            && np.fragment.eq_ignore_ascii_case(root_id)
        {
            return Ok(format!("e1cib/navigationpoint/{root_name}"));
        }
        let config = &self.process.application().model().config;
        let (base_path, top_section_id) = if np.fragment.eq_ignore_ascii_case(root_id) {
            (root_name.to_owned(), None)
        } else {
            let chain = find_subsystem_chain(config, &np.fragment).ok_or(2u32)?;
            for s in &chain {
                if !subsystem_in_cmi(s) {
                    return Err(2);
                }
                if !self.subsystem_allowed(live, s.id) {
                    return Err(2);
                }
                if use_fo && hidden.contains(&s.id.to_string().to_ascii_lowercase()) {
                    return Err(2);
                }
            }
            let names: Vec<&str> = chain.iter().map(|s| s.name.as_str()).collect();
            let top_id = chain.first().map(|s| s.id.to_string().to_ascii_lowercase());
            (names.join("."), top_id)
        };
        let mut url = format!("e1cib/navigationpoint/{base_path}");
        if np.sub_kind == 0 && np.sub_id.eq_ignore_ascii_case(&np.fragment) {
            return Ok(url);
        }
        let cmd_name = if np.fragment.eq_ignore_ascii_case(root_id) {
            w.main
                .nav_command_name(np.sub_kind, &np.sub_id, hidden, use_fo)
        } else {
            top_section_id
                .as_deref()
                .and_then(|sid| section_in(w, sid))
                .and_then(|sec| sec.nav_command_name(np.sub_kind, &np.sub_id, hidden, use_fo))
        };
        let Some(cmd_name) = cmd_name else {
            return Err(2);
        };
        if !cmd_name.is_empty() {
            url.push('/');
            url.push_str(&cmd_name);
        }
        Ok(url)
    }

    fn navigation_point_by_url(
        &self,
        live: Option<&Live<'_>>,
        w: &Window,
        hidden: &std::collections::HashSet<String>,
        url: &str,
    ) -> Result<(String, String), u32> {
        let segs: Vec<&str> = url.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
        let (Some(&s0), Some(&s1)) = (segs.first(), segs.get(1)) else {
            return Err(3);
        };
        if segs.len() > 4 {
            return Err(3);
        }
        if !s0.eq_ignore_ascii_case("e1cib") || !s1.eq_ignore_ascii_case("navigationpoint") {
            return Err(4);
        }
        let root_id = &self.model.config_id;
        let mut fragment = root_id.clone();
        let mut sub_theme = format!("0:{root_id}");
        if let Some(&sub_seg) = segs.get(2) {
            let toks: Vec<&str> = sub_seg.split('.').filter(|t| !t.is_empty()).collect();
            if !toks.is_empty() {
                let config = &self.process.application().model().config;
                let mut prefix = String::new();
                let mut cand = String::new();
                let mut hit = None;
                let mut broke_early = false;
                for (i, tok) in toks.iter().enumerate() {
                    if prefix.is_empty() {
                        cand = (*tok).to_owned();
                    } else {
                        cand = format!("{prefix}.{tok}");
                    }
                    hit = find_subsystem_by_dotted_name(config, &cand);
                    if hit.is_none() {
                        if i + 1 < toks.len() {
                            broke_early = true;
                        }
                        break;
                    }
                    prefix.clone_from(&cand);
                }
                if !broke_early {
                    match hit {
                        None => {
                            if !cand.eq_ignore_ascii_case("desktop")
                                && !cand.eq_ignore_ascii_case("startpage")
                            {
                                return Err(5);
                            }
                        }
                        Some(sub) => {
                            if !self.subsystem_allowed(live, sub.id) {
                                return Err(5);
                            }
                            let sid = sub.id.to_string().to_ascii_lowercase();
                            fragment.clone_from(&sid);
                            sub_theme = format!("0:{sid}");
                        }
                    }
                }
            }
        }
        if let Some(&cmd_seg) = segs.get(3) {
            let found = w
                .main
                .find_command_by_name(cmd_seg, hidden, true)
                .or_else(|| {
                    w.sections
                        .iter()
                        .find_map(|s| s.find_command_by_name(cmd_seg, hidden, true))
                });
            match found {
                Some(cmd_id) => sub_theme = cmd_id,
                None => return Err(6),
            }
        }
        Ok((fragment, sub_theme))
    }

    fn subsystem_allowed(&self, live: Option<&Live<'_>>, sub_id: brace::Guid) -> bool {
        let app = self.process.application();
        let roles = live
            .and_then(|l| self.process.session_user(l.handle))
            .and_then(|u| app.cmi_roles_for_user(&u));
        let Some(view) = md_model::parts::Right::from_name("View") else {
            return true;
        };
        app.cmi_has_right(
            roles.as_deref(),
            appobj::RightTarget::Object(sub_id),
            appobj::Right(view),
        )
    }

    fn handler(&self, req: &RequestData, of: &str) -> ResponseData {
        if let Some(t) = form_host::proto::cmi::based_on_handler_body(
            &self.process.application().model().config,
            of,
        ) {
            return cached(xml(t), "private");
        }
        match of.strip_prefix("0:").and_then(|id| self.model.section(id)) {
            Some(s) => {
                let shown = esc(&s.shown);
                cached(
                    xml(format!(
                        "{HEAD}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:cmi=\"http://v8.1c.ru/8.2/managed-application/cmi\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" theme=\"true\" subTheme=\"false\" standard=\"true\" \
defGroupCat=\"navigator\"><cmi:listFilter>false</cmi:listFilter><cmi:usageMode>Single</cmi:usageMode>\
<cmi:modifiesData>false</cmi:modifiesData><cmi:createGroupCommand>false</cmi:createGroupCommand>\
<cmi:url>e1cib/navigationpoint/{}</cmi:url><cmi:presentation>{shown}</cmi:presentation>\
<cmi:shortPresentation>{shown}</cmi:shortPresentation></response>",
                        esc(&s.name)
                    )),
                    "private",
                )
            }
            None => {
                let config = &self.process.application().model().config;
                let np = query(req, "np");
                let section = match np {
                    None => Some(None),
                    Some(np) => np
                        .rsplit('/')
                        .next()
                        .and_then(|id| self.model.section(id))
                        .map(|s| Some((s.name.as_str(), s.shown.as_str()))),
                };
                let home = np
                    .and_then(|np| np.rsplit('/').next())
                    .is_some_and(|id| id.eq_ignore_ascii_case(&self.model.config_id));
                let home_section = if home {
                    Some(Some(("startpage", "Рабочий стол")))
                } else {
                    section
                };
                let report = of.strip_prefix("0:").is_some_and(|u| {
                    config.objects.iter().any(|o| {
                        o.kind == md_model::MdKind::Report
                            && o.id.to_string().eq_ignore_ascii_case(u)
                    })
                });
                let open_section = if home && !report {
                    section
                } else {
                    home_section
                };
                if let Some(section) = open_section
                    && let Some(r) = form_host::proto::cmi::open_handler_body(config, of, section)
                {
                    return match r {
                        Ok(t) => cached(xml(t), "private"),
                        Err(e) => refused(&format!(
                            "обработчик {} (cmi/handlerEx): {e}",
                            self.named(of)
                        )),
                    };
                }
                if let Some(point) = section
                    && let Some(r) = form_host::proto::cmi::create_handler_body(config, of, point)
                {
                    return match r {
                        Ok(t) => cached(xml(t), "private"),
                        Err(e) => refused(&format!(
                            "обработчик {} (cmi/handlerEx): {e}",
                            self.named(of)
                        )),
                    };
                }
                if let Some(section) = home_section
                    && let Some(r) =
                        form_host::proto::cmi::open_list_handler_body(config, of, section)
                {
                    return match r {
                        Ok(t) => cached(xml(t), "private"),
                        Err(e) => refused(&format!(
                            "обработчик {} (cmi/handlerEx): {e}",
                            self.named(of)
                        )),
                    };
                }
                let ext_cmd = of
                    .strip_prefix("0:")
                    .and_then(|raw| self.model.own_commands.get(&raw.to_lowercase()))
                    .map(|(n, enc, sec)| form_host::proto::cmi::ExtCommandInfo {
                        ext_name: n,
                        encoded_ext_name: enc,
                        security_info: sec,
                    });
                match form_host::proto::cmi::handler_body_with_ext(config, of, ext_cmd) {
                    Ok(Some(t)) => cached(xml(t), "private"),
                    Ok(None) => refused(&format!("обработчик {} (cmi/handlerEx)", self.named(of))),
                    Err(e) => refused(&format!(
                        "обработчик {} (cmi/handlerEx): {e}",
                        self.named(of)
                    )),
                }
            }
        }
    }

    fn object_command_url(&self, live: Option<&Live<'_>>, link: &str) -> ResponseData {
        if !self.command_link_allowed(live, link) {
            return wire::unknown_command();
        }
        if let Ok(w) = &self.model.window {
            for sec in &w.sections {
                match sec.url_answer(link) {
                    Some(Ok(a)) => return cached(xml(a), "private"),
                    Some(Err(r)) => {
                        return refused(&format!("навигационная ссылка {link} (cmi/url): {r}"));
                    }
                    None => {}
                }
            }
        }
        let config = &self.process.application().model().config;
        match form_host::proto::cmi::url_body(config, link) {
            Some(t) => cached(xml(t), "private"),
            None if constant_open(config, link) => wire::unknown_command(),
            None => refused(&format!("навигационная ссылка {link} (cmi/url)")),
        }
    }

    fn command_link_allowed(&self, live: Option<&Live<'_>>, link: &str) -> bool {
        let Some(user) = live
            .filter(|_| self.process.has_users())
            .and_then(|l| self.process.session_user(l.handle))
            .filter(|u| !u.no_users)
        else {
            return true;
        };
        let Some(path) = link.strip_prefix("e1cib/command/") else {
            return true;
        };
        let parts: Vec<&str> = path.split('.').collect();
        let [kind, name, command] = parts.as_slice() else {
            return true;
        };
        let Some(kind) = command_object_kind(kind) else {
            return true;
        };
        let app = self.process.application();
        let Some(object) = app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.kind == kind && o.name == *name)
        else {
            return true;
        };
        let right = match (*command, kind) {
            ("Создать" | "Create", md_model::MdKind::InformationRegister) => "Edit",
            ("Создать" | "Create" | "СоздатьГруппу" | "CreateFolder", _) => {
                "InteractiveInsert"
            }
            _ => "View",
        };
        let uuid = object.id.to_string();
        let roles = app.cmi_roles_for_user(&user);
        with_access(app, roles.as_deref(), |access| (access.has)(&uuid, right))
    }

    fn navigation_handler(&self, of: &str) -> ResponseData {
        let config = &self.process.application().model().config;
        if let Some(t) = form_host::proto::cmi::based_on_handler_body(config, of) {
            return cached(xml(t), "private");
        }
        if of.starts_with("0:") {
            let ext_cmd = of
                .strip_prefix("0:")
                .and_then(|raw| self.model.own_commands.get(&raw.to_lowercase()))
                .map(|(n, enc, sec)| form_host::proto::cmi::ExtCommandInfo {
                    ext_name: n,
                    encoded_ext_name: enc,
                    security_info: sec,
                });
            match form_host::proto::cmi::handler_short_body_with_ext(config, of, ext_cmd) {
                Ok(Some(t)) => return cached(xml(t), "private"),
                Ok(None) => {}
                Err(e) => {
                    return refused(&format!("обработчик {} (cmi/handler): {e}", self.named(of)));
                }
            }
        }
        if let Some(r) = form_host::proto::cmi::open_handler_body(config, of, None)
            .or_else(|| form_host::proto::cmi::open_list_handler_body(config, of, None))
            .or_else(|| form_host::proto::cmi::create_handler_body(config, of, None))
        {
            return match r {
                Ok(t) => cached(xml(t), "private"),
                Err(e) => refused(&format!("обработчик {} (cmi/handler): {e}", self.named(of))),
            };
        }
        match form_host::proto::cmi::handler_nav_body(config, of) {
            Ok(t) => cached(xml(t), "private"),
            Err(e) => refused(&format!("обработчик {} (cmi/handler): {e}", self.named(of))),
        }
    }

    fn command(&self, of: &str) -> ResponseData {
        if let Some(r) = form_host::proto::cmi::based_on_command_body(
            &self.process.application().model().config,
            of,
        ) {
            return match r {
                Ok(t) => cached(xml(t), "private"),
                Err(e) => refused(&format!("команда {of} (cmi/command): {e}")),
            };
        }
        let id = of.strip_prefix("0:").unwrap_or_default();
        if id.eq_ignore_ascii_case(&self.model.config_id) {
            let desktop = texts::text(texts::DESKTOP);
            return cached(
                xml(sections::command_answer(
                    &format!("0:{}", self.model.config_id),
                    "",
                    "",
                    "",
                    "",
                    (desktop, desktop),
                    "",
                )),
                "private",
            );
        }
        match self.model.section(id) {
            Some(s) if !id.is_empty() => cached(xml(s.command_xml()), "private"),
            _ => {
                let config = &self.process.application().model().config;
                match form_host::proto::cmi::command_body(config, of) {
                    Ok(t) => cached(xml(t), "private"),
                    Err(e) => refused(&format!("команда {} (cmi/command): {e}", self.named(of))),
                }
            }
        }
    }

    fn named(&self, what: &str) -> String {
        let config = &self.process.application().model().config;
        let mut names = Vec::new();
        for (at, _) in what.char_indices() {
            if let Some(g) = what.get(at..at + 36).filter(|g| wire::is_guid(g))
                && let Some(o) = object_by_id(&config.objects, g)
            {
                names.push(format!("{}.{}", o.kind.as_str(), o.name));
            }
        }
        if names.is_empty() {
            what.to_owned()
        } else {
            format!("{what} ({})", names.join(", "))
        }
    }

    fn picture(&self, of: &str) -> ResponseData {
        if of == "0" {
            return exception(
                400,
                &format!(
                    "HTTP: Bad request\n{}",
                    texts::request_failed("GET", "/e1cib/pictureCollection/item/0")
                ),
            );
        }
        let std = of
            .strip_prefix("0:")
            .or_else(|| of.starts_with('-').then_some(of));
        if let Some(url) = std.and_then(|id| pictures::std_url_for_compat(id, self.model.compat)) {
            return cached(xml(pictures::std_item_xml(url)), "private");
        }
        if let Ok(Err(r)) = self.model.window.as_ref().map(|w| &w.pictures) {
            return refused(&format!("картинка {of} (pictureCollection/item): {r}"));
        }
        match of.strip_prefix("0:").and_then(|id| {
            self.model
                .window
                .iter()
                .flat_map(|w| w.pictures.iter().flatten())
                .find(|p| p.id.eq_ignore_ascii_case(id))
        }) {
            Some(p) if p.without_file => refused(&format!(
                "картинка {} без файла (pictureCollection/item)",
                p.name
            )),
            Some(p) => cached(xml(pictures::item_xml(p)), "private"),
            None => refused(&format!("картинка {of} (pictureCollection/item)")),
        }
    }

    fn forms(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        self.forms_with(req, live, None)
    }

    fn global_search(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let window = self.window_of(Some(live));
        let w = match &*window {
            Ok(w) => w,
            Err(r) => return refused(&format!("глобальный поиск (misc?cmd=gsQuery): {r}")),
        };
        let body = String::from_utf8_lossy(&req.body);
        let pattern = body
            .split_once(" pattern=\"")
            .and_then(|(_, t)| t.split_once('"'))
            .map(|(p, _)| {
                p.replace("&quot;", "\"")
                    .replace("&apos;", "'")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&")
            })
            .unwrap_or_default();
        let words: Vec<String> = pattern.split_whitespace().map(str::to_lowercase).collect();
        let mut entries = w.main.search_entries(texts::text(texts::ROOT_SECTION));
        for s in &w.sections {
            let hidden = match self.section_hidden(s, Some(live), "misc?cmd=gsQuery") {
                Ok(h) => h,
                Err(r) => return r,
            };
            match s.search_entries(&hidden) {
                Ok(e) => entries.extend(e),
                Err(r) => {
                    return refused(&format!(
                        "глобальный поиск по разделу {} (misc?cmd=gsQuery): {r}",
                        s.name
                    ));
                }
            }
        }
        let mut found = String::new();
        if !words.is_empty() {
            for e in &entries {
                if let Some(fmt) = sections::search_presentation(e, &words) {
                    found.push_str(&format!(
                        "<app:item type=\"FunctionsMenu\" requestId=\"{}\"><app:presentationFmt>{}</app:presentationFmt>\
<app:value xsi:type=\"xs:string\">{}</app:value></app:item>",
                        form_host::proto::gsearch::REQUEST_ID_SLOT,
                        esc(&fmt).replace("&quot;", "\""),
                        esc(&e.url).replace("&quot;", "\"")
                    ));
                }
            }
        }
        self.forms_with(req, live, Some(found))
    }

    fn history_user_uuid(&self, live: Option<&Live<'_>>) -> ibschema::values::Uuid16 {
        match live {
            Some(l) if l.user_id != self.nobody => {
                history::parse_non_nil_uuid(l.user_id).unwrap_or_else(history::default_user_uuid)
            }
            _ => history::default_user_uuid(),
        }
    }

    fn add_history(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let Some(item) = history::parse_add_single(&req.body) else {
            return empty(200);
        };
        let target_user = item.uuid.unwrap_or_else(|| self.history_user_uuid(live));
        let dt = self
            .process
            .with_execution(|_, ex| history::resolve_item_date(ex, item.date_utc));
        match history::write_items(
            self.process.application(),
            target_user,
            &[(item.url, dt, item.ecs_activity)],
        ) {
            Ok(()) => empty(200),
            Err(e) => refused(&format!("история работы (addHistory): {e}")),
        }
    }

    fn add_written(&self, live: &Live<'_>, links: Vec<String>) {
        if links.is_empty() {
            return;
        }
        let user = self.history_user_uuid(Some(live));
        let items: Vec<(String, onecd::DateTime, bool)> = self.process.with_execution(|_, ex| {
            links
                .into_iter()
                .map(|l| (l, history::resolve_item_date(ex, None), false))
                .collect()
        });
        if let Err(e) = history::write_items(self.process.application(), user, &items) {
            eprintln!("yellowcode: work history of the written objects: {e}");
        }
    }

    fn add_history_items(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let added = history::parse_add_items(&req.body);
        if added.is_empty() {
            return empty(200);
        }
        let target_user = self.history_user_uuid(live);
        let resolved: Vec<(String, onecd::DateTime, bool)> =
            self.process.with_execution(|_, ex| {
                added
                    .into_iter()
                    .map(|it| {
                        let dt = history::resolve_item_date(ex, it.date_utc);
                        (it.url, dt, it.ecs_activity)
                    })
                    .collect()
            });
        match history::write_items(self.process.application(), target_user, &resolved) {
            Ok(()) => empty(200),
            Err(e) => refused(&format!("история работы (addHistoryItems): {e}")),
        }
    }

    fn get_favorites(&self, live: Option<&Live<'_>>) -> ResponseData {
        let Some(l) = live else {
            return xml(EMPTY_RESPONSE);
        };
        let read = self
            .process
            .client_call(&self.context(), l.handle, |app, ex| {
                let user = favorites_user(ex);
                Ok(appobj::system_settings_record(
                    app,
                    favorites::OBJECT_KEY,
                    "",
                    &user,
                ))
            });
        match read {
            Ok(Ok(record)) => {
                let text = record.and_then(|r| r.text).unwrap_or_default();
                let items = favorites::parse_stored(&text).unwrap_or_else(|_| {
                    eprintln!("yellowcode: the favorites kept for the user are not read");
                    Vec::new()
                });
                if items.is_empty() {
                    xml(EMPTY_RESPONSE)
                } else {
                    xml(favorites::answer(&items))
                }
            }
            Ok(Err(e)) => refused(&format!("избранное: {e}")),
            Err(e) => refused(&format!("избранное: {e}")),
        }
    }

    fn post_favorites(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let Some(l) = live else {
            return refused("избранное без сеанса");
        };
        let items = favorites::parse_posted(&req.body);
        let text = favorites::stored_text(&items);
        let saved = self
            .process
            .client_call(&self.context(), l.handle, |app, ex| {
                let user = favorites_user(ex);
                let key = favorites::OBJECT_KEY;
                let kept = appobj::system_settings_record(app, key, "", &user);
                let read = match kept.map(|r| r.map(|r| r.text)) {
                    Ok(None) => true,
                    Ok(Some(Some(text))) => favorites::parse_stored(&text).is_ok(),
                    Ok(Some(None)) => appobj::system_settings_files(app, key, "", &user)
                        .is_ok_and(|f| f.is_none()),
                    Err(_) => false,
                };
                if !read {
                    return Ok(Ok(None));
                }
                Ok(appobj::save_system_settings_text(
                    app,
                    ex,
                    favorites::OBJECT_KEY,
                    "",
                    &user,
                    &text,
                )
                .map(Some))
            });
        match saved {
            Ok(Ok(Some(_))) => empty(200),
            Ok(Ok(None)) => {
                refused("избранное не сохранено: прежнее не прочитано, сохранение удалило бы его")
            }
            Ok(Err(e)) => refused(&format!("избранное: {e}")),
            Err(e) => refused(&format!("избранное: {e}")),
        }
    }

    fn sync_choice_history(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let mut map = self
            .choice_history
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let history = map.entry(live.user_id.to_owned()).or_default();
        if let Err(choice_history::BadHistory(why)) = history.merge(&req.body) {
            return exception(500, &format!("Ошибка разбора истории выбора: {why}"));
        }
        let day = match query(req, "saveOnly") {
            Some(_) => None,
            None => query(req, "clientTime").and_then(choice_history::client_day),
        };
        let Some(day) = day else {
            return empty(204);
        };
        history.age(&day);
        let groups = history.write("");
        if groups.is_empty() {
            return xml(EMPTY_RESPONSE);
        }
        xml(format!(
            "{HEAD}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{groups}</response>"
        ))
    }

    fn get_history(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let (max_count, req_uuid) = history::parse_get_request(&req.body);
        let target_user = req_uuid.unwrap_or_else(|| self.history_user_uuid(live));
        let app = self.process.application();
        let items = match history::read_items(app, target_user, max_count) {
            Ok(items) => items,
            Err(e) => return refused(&format!("история работы (getHistory): {e}")),
        };
        if items.is_empty() {
            return xml(EMPTY_RESPONSE);
        }
        let config = &app.model().config;
        let presentations = match live {
            Some(l) => self
                .process
                .client_call(&self.context(), l.handle, |_, ex| {
                    Ok(history::resolve_presentations(config, &items, Some(ex)))
                })
                .unwrap_or_else(|_| history::resolve_presentations(config, &items, None)),
            None => history::resolve_presentations(config, &items, None),
        };
        match history::format_get_response(HEAD, target_user, &items, &presentations) {
            Some(body) => xml(body),
            None => xml(EMPTY_RESPONSE),
        }
    }

    fn clear_history(&self, live: Option<&Live<'_>>) -> ResponseData {
        let target_user = self.history_user_uuid(live);
        match history::clear_user(self.process.application(), target_user) {
            Ok(()) => empty(200),
            Err(e) => refused(&format!("история работы (clearHistory): {e}")),
        }
    }

    fn clear_all_history(&self) -> ResponseData {
        match history::clear_all(self.process.application()) {
            Ok(()) => empty(200),
            Err(e) => refused(&format!("история работы (clearAllHistory): {e}")),
        }
    }

    fn presentations(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        enum Pres {
            Shown(String),
            Unknown,
            Invalid,
            Data(String, String),
        }
        let body = String::from_utf8_lossy(&req.body);
        let config = &self.process.application().model().config;
        let mut items: Vec<Pres> = Vec::new();
        for item in body.split("<item").skip(1) {
            let link = if item.starts_with("/>") {
                String::new()
            } else {
                unescape_xml(item.split_once('>').map_or("", |(_, rest)| {
                    rest.split("</item>").next().unwrap_or_default()
                }))
            };
            let refuse = |why: &str| {
                refused(&format!(
                    "представление ссылки {link} ({why}, misc?cmd=getPresentations)"
                ))
            };
            let pres = if link.is_empty() {
                Pres::Unknown
            } else if let Some(rest) = link.strip_prefix("e1cib/") {
                let (kind, path) = rest.split_once('/').unwrap_or((rest, ""));
                let (path, query) = path.split_once('?').unwrap_or((path, ""));
                let params: Vec<&str> = query
                    .split('&')
                    .filter(|p| !p.is_empty())
                    .map(|p| p.split('=').next().unwrap_or_default())
                    .collect();
                if params
                    .iter()
                    .any(|p| matches!(*p, "vrn" | "extdata" | "stngs"))
                {
                    return refuse("параметры варианта, настроек или внешних данных");
                }
                match kind {
                    "list" | "app" if !path.contains('.') => Pres::Invalid,
                    "list" | "app" => {
                        match metadata_link_presentation(config, path, kind == "list") {
                            Some(p) => Pres::Shown(p),
                            None => Pres::Unknown,
                        }
                    }
                    "data" => {
                        let hex = query.strip_prefix("ref=").filter(|_| params.len() == 1);
                        let known = path.split_once('.').is_some_and(|(word, name)| {
                            appobj::model::ObjKind::from_word(word).is_some_and(|k| {
                                config.of_kind(k.md_kind()).any(|o| o.name == name)
                            })
                        });
                        match (known, hex) {
                            (false, _) => Pres::Invalid,
                            (true, None) => return refuse("ссылка данных не на объект"),
                            (true, Some(hex)) => {
                                match (decode_nav_ref_uuid(hex), ref_type_of_nav_path(path)) {
                                    (Some(uuid), Some(t)) => Pres::Data(t, uuid),
                                    (None, _) => Pres::Invalid,
                                    (Some(_), None) => {
                                        return refuse("ссылка данных вида без ссылок");
                                    }
                                }
                            }
                        }
                    }
                    "command" | "navigationpoint" | "help" => return refuse("вид ссылки"),
                    _ if path.is_empty() => Pres::Invalid,
                    _ => Pres::Shown(link.clone()),
                }
            } else {
                Pres::Shown(link.clone())
            };
            items.push(pres);
        }
        let mut shown: Vec<Option<String>> = vec![None; items.len()];
        let data: Vec<(usize, String, String)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, p)| match p {
                Pres::Data(t, u) => Some((i, t.clone(), u.clone())),
                _ => None,
            })
            .collect();
        if !data.is_empty() {
            let Some(l) = live else {
                return refused(
                    "представление ссылки данных вне сеанса (misc?cmd=getPresentations)",
                );
            };
            let _ = self
                .process
                .client_call(&self.context(), l.handle, |_, ex| {
                    for (i, t, uuid) in &data {
                        if let Some(ty) = ex.runtime().types().by_name(t)
                            && let Ok(r) = bsl_stdlib::from_xml_string(ex, ty, uuid)
                            && let Ok(p) = ex.present(&r)
                            && let Some(slot) = shown.get_mut(*i)
                        {
                            *slot = Some(p.to_string_lossy());
                        }
                    }
                    Ok(())
                });
            if let Some((_, t, u)) = data
                .iter()
                .find(|(i, _, _)| shown.get(*i).is_none_or(Option::is_none))
            {
                return refused(&format!(
                    "представление ссылки {t} {u} (misc?cmd=getPresentations)"
                ));
            }
        }
        let mut out = format!(
            "{HEAD}<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">"
        );
        for (i, p) in items.iter().enumerate() {
            let (text, short, valid) = match p {
                Pres::Shown(t) => (t.clone(), t.clone(), true),
                Pres::Unknown => (String::new(), String::new(), false),
                Pres::Invalid => (String::new(), "NONE".to_owned(), false),
                Pres::Data(..) => {
                    let t = shown.get(i).cloned().flatten().unwrap_or_default();
                    (t.clone(), t, true)
                }
            };
            let el = |name: &str, v: &str| {
                if v.is_empty() {
                    format!("<{name}/>")
                } else {
                    format!("<{name}>{}</{name}>", esc(v))
                }
            };
            out.push_str(&format!(
                "<item>{}<picture tx=\"0\" ty=\"0\"/>{}<valid>{valid}</valid></item>",
                el("presentation", &text),
                el("shortPresentation", &short)
            ));
        }
        out.push_str("</request>");
        xml(out)
    }

    fn forms_with(
        &self,
        req: &RequestData,
        live: &Live<'_>,
        functions_menu: Option<String>,
    ) -> ResponseData {
        let starting = self.lock().get(live.id).is_some_and(|s| s.forms.is_none());
        let fover = if starting {
            match self.session_options(live) {
                Ok(o) => o.version,
                Err(r) => return r,
            }
        } else {
            String::new()
        };
        let jobs = {
            let mut sessions = self.lock();
            let Some(seance) = sessions.get_mut(live.id) else {
                return wire::session_gone(&req.method, &req.path, live.id);
            };
            if seance.forms.is_none() {
                let tokens = form_host::proto::host::Tokens {
                    confver: self.model.confver.clone(),
                    fover: fover.clone(),
                };
                let first = match random::<8>() {
                    Ok(b) => u64::from_le_bytes(b),
                    Err(e) => return exception(e.status(), &e.to_string()),
                };
                let pictures = self
                    .model
                    .window
                    .as_ref()
                    .map(|w| w.picture_variants.clone())
                    .unwrap_or_default();
                let user = seance.shown.name.clone();
                let ext_md = Arc::clone(&seance.ext_md);
                match forms::FormsWorker::start(tokens, first, pictures, user, ext_md) {
                    Ok(w) => seance.forms = Some(w),
                    Err(e) => return exception(e.status(), &e.to_string()),
                }
            }
            match seance.forms.as_ref() {
                Some(w) => w.sender(),
                None => return exception(500, &ProcessError::Internal.to_string()),
            }
        };
        let mut path = req.path.clone();
        for (n, (k, v)) in req.query.iter().enumerate() {
            path.push(if n == 0 { '?' } else { '&' });
            path.push_str(&query_encode(k));
            path.push('=');
            path.push_str(&query_encode(v));
        }
        let request = forms::FormRequest {
            method: req.method.clone(),
            path,
            body: req.body.clone(),
            functions_menu,
        };
        let mut done = forms::run(
            &jobs,
            Arc::clone(&self.process),
            self.context(),
            live.handle,
            request,
        );
        if let Ok(a) = &mut done {
            self.add_written(live, std::mem::take(&mut a.written));
        }
        match done {
            Ok(a) if a.status == 501 => {
                let what = String::from_utf8_lossy(&a.body);
                let what = what
                    .strip_prefix("not implemented in the replica: ")
                    .unwrap_or(&what);
                let cmd = req
                    .query
                    .iter()
                    .find(|(k, _)| k == "cmd")
                    .map(|(_, v)| v.as_str());
                if req.path == "/e1cib/logForm"
                    && matches!(cmd, Some("call" | "synchException" | "query"))
                {
                    eprintln!("yellowcode: refused (501 answered as 400): {what}");
                    let standard = cmd == Some("query") || standard_method(&req.body);
                    wire::refused_going_on(what, standard)
                } else {
                    refused(what)
                }
            }
            Ok(a) => {
                let mut r = answer(a.status, a.content_type.as_deref(), a.body);
                if a.messages {
                    r.headers.push(("vrs-messages".to_owned(), "1".to_owned()));
                }
                if req.method == "GET" && a.status == 200 {
                    cached(r, "private")
                } else {
                    r
                }
            }
            Err(e) => exception(e.status(), &e.to_string()),
        }
    }

    fn about(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let compress = texts::text(match negotiate(header(req, "Accept-Encoding")) {
            Encoding::Zstd => texts::COMPRESS_ZSTD,
            Encoding::Deflate => texts::COMPRESS_DEFLATE,
            Encoding::Identity => texts::COMPRESS_NONE,
        });
        let mut r = xml(format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><app:title/>{}<app:config/>\
<app:presentation>{}</app:presentation><app:runMode/><app:compress>{}</app:compress>\
<app:configLicenseInfo>{}</app:configLicenseInfo><app:developerInfo/></response>",
            element(
                "user",
                &live
                    .filter(|l| !l.shown.name.is_empty())
                    .map(|l| format!("{}; {}", l.shown.name, l.shown.full_name))
                    .unwrap_or_default()
            ),
            esc(&self.model.full_name()).replace("&quot;", "\""),
            esc(compress),
            esc(texts::text(texts::LICENSE_NOT_CHECKED)),
        ));
        r.headers
            .push(("Cache-Control".to_owned(), "no-cache, no-store".to_owned()));
        r
    }

    fn exports(&self, id: &str) -> ResponseData {
        let Some(module) = self.model.servers.iter().find(|s| s.id == id) else {
            return refused(&format!("описание модуля {id}"));
        };
        let Some(methods) = self
            .process
            .application()
            .names()
            .server_exports(&module.name)
        else {
            return refused(&format!("описание модуля {}", module.name));
        };
        let mut r = String::from(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
        );
        for m in methods.iter() {
            let element = if m.is_function { "func" } else { "proc" };
            let mut head = format!(
                "<{element} xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{}\"",
                esc(&m.name)
            );
            if !m.params.is_empty() {
                head.push_str(&format!(" params=\"{}\"", m.params.len()));
            }
            let defaults: String = m
                .params
                .iter()
                .enumerate()
                .filter(|(_, p)| p.has_default || p.by_val)
                .map(|(i, p)| {
                    format!(
                        "<param pos=\"{i}\"{}{}/>",
                        if p.has_default { " def=\"true\"" } else { "" },
                        if p.by_val { " dir=\"In\"" } else { "" }
                    )
                })
                .collect();
            if defaults.is_empty() {
                r.push_str(&head);
                r.push_str("/>");
            } else {
                r.push_str(&format!("{head}>{defaults}</{element}>"));
            }
        }
        r.push_str("</response>");
        cached(xml(r), "public")
    }

    fn source(&self, id: &str) -> ResponseData {
        let text = match self.model.clients.iter().find(|c| c.id == id) {
            Some(c) => Some(c.source.clone()),
            None => form_host::proto::session::form_module_src(
                &self.process.application().model().config,
                id,
            ),
        };
        match text {
            Some(t) => cached(answer(200, Some("text/plain; charset=utf-8"), t), "private"),
            None => refused(&format!("текст модуля {}", self.named(id))),
        }
    }

    fn call(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let id = query(req, "id").unwrap_or_default();
        let Some(module) = self.model.servers.iter().find(|s| s.id == id) else {
            return refused(&format!("серверный вызов модуля {id}"));
        };
        let (name, params) = match w::parse_call_request_parts(&req.body) {
            Ok(x) => x,
            Err(e) => return exception(400, &e.to_string()),
        };
        let Some(methods) = self
            .process
            .application()
            .names()
            .server_exports(&module.name)
        else {
            return refused(&format!("серверный вызов модуля {}", module.name));
        };
        let Some(method) = methods
            .iter()
            .find(|m| m.name == name)
            .or_else(|| methods.iter().find(|m| fold(&m.name) == fold(&name)))
            .cloned()
        else {
            return exception(405, &format!("{}.{name}", module.name));
        };
        if params.len() > method.params.len() {
            return refused(&format!(
                "лишние параметры серверного вызова {}.{}",
                module.name, method.name
            ));
        }
        let by_val: Vec<bool> = method.params.iter().map(|p| p.by_val).collect();
        self.invoke(
            req,
            live,
            appobj::ModuleTarget::Common(module.name.clone()),
            &method.name,
            &name,
            params,
            &by_val,
            method.is_function,
        )
    }

    fn command_call(&self, req: &RequestData, live: &Live<'_>, id: &str) -> ResponseData {
        let config = &self.process.application().model().config;
        let Some((module, text)) = form_host::proto::cmi::command_module(config, id) else {
            return refused(&format!("серверный вызов команды {}", self.named(id)));
        };
        let methods = match form_host::proto::cmi::server_methods(&text) {
            Ok(m) => m,
            Err(e) => return refused(&format!("серверный вызов команды {module}: {e}")),
        };
        let (name, params) = match w::parse_call_request_parts(&req.body) {
            Ok(x) => x,
            Err(e) => return exception(400, &e.to_string()),
        };
        let Some(method) = methods.iter().find(|m| fold(&m.name) == fold(&name)) else {
            return exception(405, &format!("{module}.{name}"));
        };
        if params.len() > method.params {
            return refused(&format!(
                "лишние параметры серверного вызова {module}.{}",
                method.name
            ));
        }
        self.invoke(
            req,
            live,
            appobj::ModuleTarget::Command(module),
            &method.name,
            &name,
            params,
            &method.by_val,
            method.function,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn invoke(
        &self,
        req: &RequestData,
        live: &Live<'_>,
        target: appobj::ModuleTarget,
        method_name: &str,
        name: &str,
        params: Vec<w::CallParam>,
        by_val: &[bool],
        is_function: bool,
    ) -> ResponseData {
        let handle = live.handle;
        let language = request_language(req);
        let origin = req.base_url.trim_end_matches('/').to_owned();
        let module_ids = &self.model.module_ids;
        let lookup = |m: &str| module_ids.get(m).cloned();
        let lang = match &language {
            Language::Known(lang) => Some(*lang),
            Language::Absent | Language::Other(_) => None,
        };
        let place = raised::Place {
            origin: &origin,
            sysver: live.version,
            lang: lang.unwrap_or_else(|| self.process.interface_language()),
            module_id: &lookup,
        };
        let result = self
            .process
            .client_call_in(&self.context(), handle, lang, |app, ex| {
                let instance = app.module_instance(ex, target)?;
                let mut args = Vec::with_capacity(params.len());
                for (i, (p, by_val)) in params.iter().zip(by_val).enumerate() {
                    let p = match p {
                        w::CallParam::SpreadsheetDocument(xml) => {
                            let v = match form_host::proto::spreadsheet_of_call_param(xml) {
                                Ok(v) => v,
                                Err(e) => {
                                    return Ok(Called::Refused(format!(
                                        "табличный документ параметра серверного вызова: {e}"
                                    )));
                                }
                            };
                            args.push(if *by_val {
                                bsl_vm::Arg::Val(v)
                            } else {
                                bsl_vm::Arg::Place(bsl_vm::Place::temp(v))
                            });
                            continue;
                        }
                        w::CallParam::SettingsComposer(xml) => {
                            if !*by_val {
                                return Ok(Called::Refused(format!(
                                    "компоновщик настроек в параметре {} серверного вызова не по значению",
                                    i + 1
                                )));
                            }
                            match form_host::proto::composer_of_call_param(ex, xml) {
                                Ok(v) => args.push(bsl_vm::Arg::Val(v)),
                                Err(e) => {
                                    return Ok(Called::Refused(format!(
                                        "компоновщик настроек параметра серверного вызова: {e}"
                                    )));
                                }
                            }
                            continue;
                        }
                        w::CallParam::FormData(xml) => {
                            if !*by_val {
                                return Ok(Called::Refused(format!(
                                    "данные формы в параметре {} серверного вызова не по значению",
                                    i + 1
                                )));
                            }
                            let config = &app.model().config;
                            match form_host::proto::form_data_of_call_param(ex, config, xml) {
                                Ok(v) => args.push(bsl_vm::Arg::Val(v)),
                                Err(e) => {
                                    return Ok(Called::Refused(format!(
                                        "данные формы параметра серверного вызова: {e}"
                                    )));
                                }
                            }
                            continue;
                        }
                        w::CallParam::Value(p) => p,
                    };
                    let Some(p) = p else {
                        if *by_val {
                            args.push(bsl_vm::Arg::Omitted);
                            continue;
                        }
                        let default = yellowcode_core::service::thin::parameter_default(
                            instance.module(),
                            method_name,
                            i,
                        );
                        let Some(default) = default else {
                            return Ok(Called::Refused(format!(
                                "пропущенный параметр {} серверного вызова без значения по умолчанию",
                                i + 1
                            )));
                        };
                        args.push(bsl_vm::Arg::Place(bsl_vm::Place::temp(default)));
                        continue;
                    };
                    let v = match values::from_wire(ex, p)? {
                        Ok(v) => v,
                        Err(e) => return Ok(Called::Refused(e)),
                    };
                    args.push(if *by_val {
                        bsl_vm::Arg::Val(v)
                    } else {
                        bsl_vm::Arg::Place(bsl_vm::Place::temp(v))
                    });
                }
                let ret = match ex.call(&instance, method_name, &mut args) {
                    Ok(v) => v,
                    Err(bsl_vm::Exception::Fatal(f))
                        if matches!(
                            f.kind,
                            bsl_vm::FatalKind::StackOverflow
                                | bsl_vm::FatalKind::Memory
                                | bsl_vm::FatalKind::Budget
                                | bsl_vm::FatalKind::Later { .. }
                        ) =>
                    {
                        return Ok(Called::Refused(format!(
                            "фатальная ошибка серверного вызова ({})",
                            f.text
                        )));
                    }
                    Err(e @ bsl_vm::Exception::Fatal(_)) => return Err(e.into()),
                    Err(bsl_vm::Exception::Catchable(info)) => {
                        if let Language::Other(tag) = &language
                            && platform_text(&info)
                        {
                            return Ok(Called::Refused(format!(
                                "текст ошибки платформы на языке {tag}"
                            )));
                        }
                        return Ok(match raised::answer(&info, &place) {
                            Ok(r) => Called::Raised(r),
                            Err(refusal) => {
                                eprintln!(
                                    "yellowcode: a server call raised: {}; stack: {}",
                                    error_chain(&info),
                                    error_stack(&info)
                                );
                                Called::Refused(format!(
                                    "{refusal}; исключение серверного вызова: {}",
                                    error_chain(&info)
                                ))
                            }
                        });
                    }
                };
                let ret = if is_function {
                    if form_host::proto::is_spreadsheet_doc(&ret) {
                        match form_host::proto::spreadsheet_ret_xml(ex, &ret) {
                            Ok(Some(xml)) => CallRet::Raw(xml),
                            Ok(None) => {
                                return Ok(Called::Refused(
                                    "табличный документ другого вида".to_owned(),
                                ));
                            }
                            Err(e) => {
                                return Ok(Called::Refused(format!(
                                    "табличный документ результата вызова: {e:?}"
                                )));
                            }
                        }
                    } else {
                        match values::to_wire_in(ex, &app.model().config, &ret, &place)? {
                            Ok(v) => CallRet::Wire(v),
                            Err(e) => return Ok(Called::Refused(e)),
                        }
                    }
                } else {
                    CallRet::None
                };
                let mut back = Vec::with_capacity(args.len());
                for a in &args {
                    back.push(match a {
                        bsl_vm::Arg::Place(p) => {
                            let v = p.temp_value().unwrap_or_default();
                            if form_host::proto::is_spreadsheet_doc(&v) {
                                match form_host::proto::spreadsheet_param_xml(ex, &v) {
                                    Ok(Some(xml)) => Some(BackParam::Raw(xml)),
                                    Ok(None) => {
                                        return Ok(Called::Refused(
                                            "табличный документ другого вида".to_owned(),
                                        ));
                                    }
                                    Err(e) => {
                                        return Ok(Called::Refused(format!(
                                            "табличный документ параметра вызова: {e:?}"
                                        )));
                                    }
                                }
                            } else {
                                match values::to_wire_in(ex, &app.model().config, &v, &place)? {
                                    Ok(x) => Some(BackParam::Wire(x)),
                                    Err(e) => return Ok(Called::Refused(e)),
                                }
                            }
                        }
                        _ => None,
                    });
                }
                let messages = appobj::take_messages(ex)
                    .into_iter()
                    .map(|m| {
                        let reference = m
                            .about
                            .as_ref()
                            .and_then(|v| form_host::proto::message_reference(ex, v));
                        form_host::proto::KeptMessage {
                            record_key: None,
                            text: m.text,
                            data_path: (!m.field.is_empty()).then_some(m.field),
                            form_attribute: None,
                            form_id: None,
                            reference,
                        }
                    })
                    .collect();
                Ok(Called::Done(ret, back, messages))
            });
        match result {
            Ok(Called::Done(ret, back, messages)) => {
                let parts: Vec<Option<w::CallPart<'_>>> = back
                    .iter()
                    .map(|b| {
                        b.as_ref().map(|b| match b {
                            BackParam::Wire(v) => w::CallPart::Value(v),
                            BackParam::Raw(x) => w::CallPart::Raw(x),
                        })
                    })
                    .collect();
                let built = match &ret {
                    CallRet::None => w::build_call_response_parts(name, None, &parts),
                    CallRet::Wire(v) => {
                        w::build_call_response_parts(name, Some(w::CallPart::Value(v)), &parts)
                    }
                    CallRet::Raw(raw_ret) => {
                        w::build_call_response_parts(name, Some(w::CallPart::Raw(raw_ret)), &parts)
                    }
                };
                match built {
                    Ok(body) => {
                        let mut r = xml(body);
                        if !messages.is_empty() {
                            if let Some(seance) = self.lock().get_mut(live.id) {
                                seance.messages.extend(messages);
                            }
                            r.headers.push(("vrs-messages".to_owned(), "1".to_owned()));
                        }
                        r
                    }
                    Err(e) => refused(&format!("значение серверного вызова ({e})")),
                }
            }
            Ok(Called::Raised(r)) => r,
            Ok(Called::Refused(refusal)) => refused(&refusal),
            Err(e) => exception(e.status(), &e.to_string()),
        }
    }

    fn presented_ref_type(&self, clsid: &str) -> Option<String> {
        let config = &self.process.application().model().config;
        config.objects.iter().find_map(|o| {
            let set = match o.kind {
                md_model::MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
                md_model::MdKind::ChartOfAccounts => "ChartOfAccountsRef",
                md_model::MdKind::ChartOfCalculationTypes => "ChartOfCalculationTypesRef",
                md_model::MdKind::ExchangePlan => "ExchangePlanRef",
                md_model::MdKind::BusinessProcess => "BusinessProcessRef",
                md_model::MdKind::Task => "TaskRef",
                md_model::MdKind::Enum => "EnumRef",
                _ => return None,
            };
            o.generated_types
                .iter()
                .any(|t| t.category == "Ref" && t.type_id.to_string() == clsid)
                .then(|| format!("{set}.{}", o.name))
        })
    }

    fn temp_storage_file(
        &self,
        req: &RequestData,
        path: &str,
        handle: SessionHandle,
    ) -> ResponseData {
        let uuid = path.trim_start_matches("/e1cib/tempstorage/").to_owned();
        let result = self.process.client_call(&self.context(), handle, |_, ex| {
            Ok(form_host::proto::files::temp_storage_file(ex, &uuid))
        });
        let file = match result {
            Ok(Ok(f)) => f,
            Ok(Err(why)) => return refused(&format!("временное хранилище: {why}")),
            Err(e) => return exception(e.status(), &e.to_string()),
        };
        let etag = format!("\"{}\"", file.etag);
        let mut r = if !file.attachment && header(req, "if-none-match") == Some(etag.as_str()) {
            empty(304)
        } else {
            let mut r = answer(200, Some(file.content_type), file.bytes);
            let kind = if file.attachment {
                "attachment"
            } else {
                "inline"
            };
            r.headers.push((
                "Content-Disposition".to_owned(),
                format!("{kind}; filename*=UTF-8''{}", file.file_name),
            ));
            r
        };
        r.headers.push(("ETag".to_owned(), etag));
        r.headers.push((
            "Cache-Control".to_owned(),
            "private, must-revalidate, max-age=0".to_owned(),
        ));
        r
    }

    fn component(&self, req: &RequestData, handle: SessionHandle) -> ResponseData {
        let (Some(location), Some(os), Some(client)) = (
            query(req, "location"),
            query(req, "os"),
            query(req, "client"),
        ) else {
            return not_found(req);
        };
        let version = query(req, "version").unwrap_or("");
        let stored = location
            .trim_start_matches('/')
            .strip_prefix("e1cib/tempstorage/")
            .map(|r| r.split('?').next().unwrap_or(r).to_owned());
        let template = match &stored {
            Some(_) => None,
            None => match appobj::component_template(self.process.application(), location) {
                Ok(Some(b)) => Some(b),
                Ok(None) => return not_found(req),
                Err(why) => {
                    eprintln!("yellowcode: the external component {location}: {why}");
                    return not_found(req);
                }
            },
        };
        let result = self.process.client_call(&self.context(), handle, |_, ex| {
            let bytes = match (&template, &stored) {
                (Some(b), _) => b.clone(),
                (None, Some(id)) => match form_host::proto::files::temp_storage_file(ex, id) {
                    Ok(f) => f.bytes,
                    Err(_) => return Ok(Ok(None)),
                },
                (None, None) => return Ok(Ok(None)),
            };
            Ok(
                match form_host::proto::addin::choose(&bytes, os, client, version) {
                    Ok(Some(c)) => form_host::proto::addin::put(ex, c).map(Some),
                    Ok(None) => Ok(None),
                    Err(why) => Err(why),
                },
            )
        });
        match result {
            Ok(Ok(Some(text))) => wire::no_cache(xml(format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"xs:string\">{}</response>",
                esc(&text)
            ))),
            Ok(Ok(None)) => not_found(req),
            Ok(Err(why)) => {
                eprintln!("yellowcode: the external component {location}: {why}");
                not_found(req)
            }
            Err(e) => exception(e.status(), &e.to_string()),
        }
    }

    fn data_file(&self, req: &RequestData, handle: SessionHandle) -> ResponseData {
        let Some(r) = query(req, "ref") else {
            return refused(&format!("данные по ссылке {}", req.path));
        };
        let location = format!("{}?ref={r}", req.path.trim_start_matches('/'));
        let result = self.process.client_call(&self.context(), handle, |_, ex| {
            Ok(form_host::proto::files::linked_data(ex, &location))
        });
        let data = match result {
            Ok(Ok(d)) => d,
            Ok(Err(why)) => return refused(&format!("данные по ссылке: {why}")),
            Err(e) => return exception(e.status(), &e.to_string()),
        };
        let etag = format!("\"{}\"", data.version);
        let mut r = if header(req, "if-none-match") == Some(etag.as_str()) {
            empty(304)
        } else {
            let mut r = answer(200, Some(data.content_type), data.bytes);
            r.headers.push((
                "Content-Disposition".to_owned(),
                format!("inline; filename*=\"utf-8'en'{}\"", data.file_name),
            ));
            r
        };
        r.headers.push(("ETag".to_owned(), etag));
        r.headers.push((
            "Cache-Control".to_owned(),
            "private, must-revalidate".to_owned(),
        ));
        r
    }

    fn platform_help(&self, topic: &str, sysver: &str) -> ResponseData {
        let what = format!("GET /e1cib/helpservice/topics/v8help/{topic}");
        let book_ok = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        };
        let page_ok = |s: &str| {
            !s.is_empty()
                && !s.starts_with('.')
                && !s.contains("..")
                && s.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        };
        let Some((_, page)) = topic
            .split_once('/')
            .filter(|(b, p)| book_ok(b) && page_ok(p))
        else {
            return refused(&what);
        };
        if page
            .rsplit_once('.')
            .is_some_and(|(_, e)| e.eq_ignore_ascii_case("png"))
        {
            return refused(&what);
        }
        let mut r = answer(
            200,
            Some("text/html; charset=UTF-8"),
            help::missing_topic(sysver).into_bytes(),
        );
        r.headers.push((
            "Cache-Control".to_owned(),
            "private, max-age=31536000".to_owned(),
        ));
        r
    }

    fn dispatch_helpservice(
        &self,
        req: &RequestData,
        path: &str,
        live: Option<&Live<'_>>,
    ) -> ResponseData {
        let rest = &path["/e1cib/helpservice/".len()..];
        let (action, tail) = match rest.split_once('/') {
            Some((a, t)) => (a, Some(t)),
            None => (rest, None),
        };
        if action == "topics" {
            let Some(topic) = tail else {
                return refused(&format!("GET {path}"));
            };
            let sysver = query(req, "sysver").unwrap_or("8.5.1.1529");
            if matches!(
                topic,
                "v8help/service_book/service_style" | "v8help/service_book/service_style85"
            ) {
                let mut r = answer(
                    200,
                    Some("text/css; charset=UTF-8"),
                    help::missing_style(sysver).into_bytes(),
                );
                r.headers.push((
                    "Cache-Control".to_owned(),
                    "private, max-age=31536000".to_owned(),
                ));
                return r;
            }
            if let Some(t) = topic.strip_prefix("v8help/") {
                return self.platform_help(t, sysver);
            }
            let config = &self.process.application().model().config;
            return match help::object_page(config, topic, sysver) {
                Some(Ok(page)) => {
                    let mut r = answer(200, Some("text/html; charset=UTF-8"), page.into_bytes());
                    r.headers.push((
                        "Cache-Control".to_owned(),
                        "private, max-age=31536000".to_owned(),
                    ));
                    r
                }
                Some(Err(why)) => refused(&format!("справка: {why}")),
                None => self.help_topic(path),
            };
        }
        if action.eq_ignore_ascii_case("objecturl") {
            return match tail {
                Some(name) => self.help_object_url(name),
                None => refused(&format!("GET {path}")),
            };
        }
        if action.eq_ignore_ascii_case("contents") {
            return self.help_contents(tail.unwrap_or(""), live);
        }
        if action.eq_ignore_ascii_case("path") {
            return match tail {
                Some(topic) => self.help_path(topic, live),
                None => refused(&format!("GET {path}")),
            };
        }
        if action.eq_ignore_ascii_case("title") {
            return self.help_title();
        }
        if action.eq_ignore_ascii_case("index") {
            return self.help_index();
        }
        refused(&format!("GET {path}"))
    }

    fn help_hidden_objects(&self, live: Option<&Live<'_>>) -> std::collections::HashSet<String> {
        live.and_then(|l| self.session_options(l).ok())
            .map(|o| o.hidden)
            .unwrap_or_default()
    }

    fn help_object_url(&self, name: &str) -> ResponseData {
        let config = &self.process.application().model().config;
        let url = help::object_url(config, name);
        answer(
            200,
            Some("text/plain; charset=utf-8"),
            format!("\u{feff}{url}").into_bytes(),
        )
    }

    fn help_contents(&self, node_path: &str, live: Option<&Live<'_>>) -> ResponseData {
        let config = &self.process.application().model().config;
        let hidden = self.help_hidden_objects(live);
        match help::contents_at(config, node_path, &hidden) {
            Ok(x) => answer(200, Some("application/xml; charset=utf-8"), x.into_bytes()),
            Err(why) => refused(&format!("справка: {why}")),
        }
    }

    fn help_path(&self, topic: &str, live: Option<&Live<'_>>) -> ResponseData {
        let config = &self.process.application().model().config;
        let hidden = self.help_hidden_objects(live);
        match help::topic_path(config, topic, &hidden) {
            Ok(p) => answer(
                200,
                Some("text/plain; charset=utf-8"),
                format!("\u{feff}{p}").into_bytes(),
            ),
            Err(why) => refused(&format!("справка path/{topic}: {why}")),
        }
    }

    fn help_title(&self) -> ResponseData {
        answer(
            200,
            Some("text/plain; charset=utf-8"),
            "\u{feff}".as_bytes().to_vec(),
        )
    }

    fn help_index(&self) -> ResponseData {
        answer(
            200,
            Some("application/xml; charset=utf-8"),
            help::empty_ucollection_xml().into_bytes(),
        )
    }

    fn help_find(&self) -> ResponseData {
        let mut r = answer(
            200,
            Some("application/xml; charset=utf-8"),
            help::empty_find_xml().as_bytes().to_vec(),
        );
        r.headers
            .push(("Cache-Control".to_owned(), "no-cache, no-store".to_owned()));
        r
    }

    fn help_topic(&self, path: &str) -> ResponseData {
        const PREFIX: &str = "/e1cib/helpservice/topics/v8config/v8cfgHelp/mdobject/id";
        const FILES_DIR: &str = "8eb4fad1-1fa6-403e-970f-2c12dbb43e23_files/";
        let Some((guid, rest)) = path.strip_prefix(PREFIX).and_then(|s| s.split_once('/')) else {
            return refused(&format!("GET {path}"));
        };
        if !wire::is_guid(guid) {
            return refused(&format!("GET {path}"));
        }
        let Some(file) = rest.strip_prefix(FILES_DIR) else {
            return refused(&format!("GET {path}"));
        };
        let path_ok = !file.is_empty()
            && !file.contains('\\')
            && file
                .split('/')
                .all(|seg| !seg.is_empty() && seg != "." && seg != "..");
        if !path_ok {
            return refused(&format!("GET {path}"));
        }
        let content_type = if file
            .rsplit('.')
            .next()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            "image/png"
        } else {
            return refused(&format!("GET {path}"));
        };
        let app = self.process.application();
        let found = app.model().config.objects.iter().find_map(|o| {
            if o.kind == md_model::MdKind::CommonTemplate
                && o.id.to_string().eq_ignore_ascii_case(guid)
            {
                return Some((o.id, true, o.template.as_ref()));
            }
            o.templates
                .iter()
                .find(|t| {
                    t.kind == md_model::SubKind::Template
                        && t.id.to_string().eq_ignore_ascii_case(guid)
                })
                .map(|t| (t.id, false, t.template.as_ref()))
        });
        let Some((id, common, inline)) = found else {
            return refused(&format!("GET {path}"));
        };
        let loaded = match app.options().templates.as_ref() {
            Some(reader) => match reader.read(id, common) {
                Ok(Some(t)) => Some(t),
                Ok(None) | Err(_) => return refused(&format!("GET {path}")),
            },
            None => None,
        };
        let template = match loaded.as_deref().or(inline) {
            Some(t) if t.kind == Some(md_model::templates::TemplateType::HTMLDocument) => t,
            _ => return refused(&format!("GET {path}")),
        };
        let bytes = template.files.iter().find_map(|(k, v)| {
            let norm = k.replace('\\', "/");
            norm.strip_prefix("Template/_files/")
                .filter(|name| name.eq_ignore_ascii_case(file))
                .map(|_| v.clone())
        });
        let Some(bytes) = bytes else {
            return refused(&format!("GET {path}"));
        };
        cached(answer(200, Some(content_type), bytes), "private")
    }

    fn predefined_value(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let Some(name) = query(req, "name") else {
            return exception(
                400,
                &format!(
                    "HTTP: Bad request\n{}",
                    texts::request_failed(&req.method, &req.path)
                ),
            );
        };
        let Some(live) = live else {
            return predefined::answer(name, predefined::Found::Nothing);
        };
        let found = self
            .process
            .client_call(&self.context(), live.handle, |app, ex| {
                predefined::find(ex, &app.model().config, name)
            });
        match found {
            Ok(found) => predefined::answer(name, found),
            Err(e) => exception(e.status(), &e.to_string()),
        }
    }

    fn refs(&self, req: &RequestData, handle: SessionHandle) -> ResponseData {
        let (body, urls) = match split_url_refs(&req.body) {
            Ok(x) => x,
            Err(e) => return exception(400, &e),
        };
        let config = &self.process.application().model().config;
        let mut urls = urls;
        urls.sort();
        urls.dedup();
        let mut url_refs = Vec::with_capacity(urls.len());
        for url in &urls {
            let r = if url.starts_with("e1cib/data/РегистрСведений.") {
                url_refs::record_link(config, url)
                    .map(UrlRef::Record)
                    .map_err(|e| format!("значение навигационной ссылки (misc?cmd=refs): {e}"))
            } else {
                Ok(self
                    .url_ref(url)
                    .map_or_else(|| UrlRef::Unresolved(url.clone()), UrlRef::Item))
            };
            match r {
                Ok(r) => url_refs.push(r),
                Err(r) => return refused(&r),
            }
        }
        let groups = match w::parse_refs_request(&body) {
            Ok(g) => g,
            Err(e) => return exception(400, &e.to_string()),
        };
        let mut sorted: BTreeMap<String, (_, BTreeMap<String, _>)> = BTreeMap::new();
        for (clsid, ids) in groups {
            (sorted.entry(clsid.to_string()))
                .or_insert_with(|| (clsid, BTreeMap::new()))
                .1
                .extend(ids.into_iter().map(|id| (id.to_string(), id)));
        }
        let mut named = Vec::with_capacity(sorted.len());
        for (text, (clsid, ids)) in sorted {
            match (self.model.ref_types.get(&text).cloned())
                .or_else(|| self.presented_ref_type(&text))
            {
                Some(name) => named.push((clsid, name, ids)),
                None => return refused(&format!("представление ссылки типа {clsid}")),
            }
        }
        use appobj::present::ForClient;
        let result = self.process.client_call(&self.context(), handle, |_, ex| {
            let mut out = Vec::with_capacity(named.len());
            for (clsid, name, ids) in &named {
                let Some(t) = ex.runtime().types().by_name(name) else {
                    return Ok(Err(format!("представление ссылки типа {name}")));
                };
                let mut refs = Vec::with_capacity(ids.len());
                for (text, id) in ids {
                    if name.starts_with("EnumRef.") {
                        refs.push((*id, w::Presentation::NotFound(String::new())));
                        continue;
                    }
                    let r = bsl_stdlib::from_xml_string(ex, t, text)?;
                    let shown = match appobj::present::for_client(ex, &r)? {
                        ForClient::Missing(text) => {
                            w::Presentation::NotFound(text.to_string_lossy())
                        }
                        ForClient::Object(text) => w::Presentation::Valid(text.to_string_lossy()),
                    };
                    refs.push((*id, shown));
                }
                out.push((*clsid, refs));
            }
            let mut valid = Vec::with_capacity(url_refs.len());
            for u in &url_refs {
                let found = match u {
                    UrlRef::Item(_) | UrlRef::Unresolved(_) => true,
                    UrlRef::Record(r) => {
                        let regs = ex.global_property("РегистрыСведений")?;
                        let manager = ex.get_member(&regs, &r.register)?;
                        let record =
                            ex.call_method(&manager, "СоздатьМенеджерЗаписи", &mut [], true)?;
                        for f in &r.fields {
                            let Some(t) = ex.runtime().types().by_name(&f.type_name) else {
                                return Ok(Err(format!(
                                    "значение навигационной ссылки: тип {}",
                                    f.type_name
                                )));
                            };
                            let v = bsl_stdlib::from_xml_string(ex, t, &f.xml)?;
                            let name = if f.name == "Period" {
                                "Период"
                            } else {
                                f.name.as_str()
                            };
                            ex.set_member(&record, name, v)?;
                        }
                        ex.call_method(&record, "Прочитать", &mut [], false)?;
                        let read = ex.call_method(&record, "Выбран", &mut [], true)?;
                        matches!(read, bsl_vm::Value::Bool(true))
                    }
                };
                valid.push(found);
            }
            Ok(Ok((out, valid)))
        });
        match result {
            Ok(Ok((groups, valid))) => {
                let mut body = String::from_utf8_lossy(&w::build_refs_answer(&groups)).into_owned();
                if groups.is_empty() && !url_refs.is_empty() {
                    body = body.replacen("<refs></refs>", "", 1);
                }
                if !url_refs.is_empty() {
                    let mut part = String::from("<urlRefs>");
                    for (u, ok) in url_refs.iter().zip(&valid) {
                        match u {
                            UrlRef::Item((url, _, xml_type, id)) => part.push_str(&format!(
                                "<item><url>{}</url><val xsi:type=\"{}\">{}</val><valid>{ok}</valid></item>",
                                esc(url),
                                esc(xml_type),
                                esc(id)
                            )),
                            UrlRef::Record(r) => part.push_str(&url_refs::item(r, *ok)),
                            UrlRef::Unresolved(url) => {
                                part.push_str(&format!("<item><url>{}</url></item>", esc(url)))
                            }
                        }
                    }
                    part.push_str("</urlRefs>");
                    match body.rfind("</response>") {
                        Some(at) => body.insert_str(at, &part),
                        None => return refused("представления ссылок: ответ без корня"),
                    }
                }
                xml(body)
            }
            Ok(Err(refusal)) => refused(&refusal),
            Err(e) => exception(e.status(), &e.to_string()),
        }
    }

    fn url_ref(&self, url: &str) -> Option<(String, String, String, String)> {
        let rest = url.strip_prefix("e1cib/data/")?;
        let (full, hex) = rest.split_once("?ref=")?;
        let (word, name) = full.split_once('.')?;
        let (kind, xml) = match word {
            "Справочник" => (md_model::MdKind::Catalog, "CatalogRef"),
            "Документ" => (md_model::MdKind::Document, "DocumentRef"),
            "ПланВидовХарактеристик" => (
                md_model::MdKind::ChartOfCharacteristicTypes,
                "ChartOfCharacteristicTypesRef",
            ),
            "ПланСчетов" => (md_model::MdKind::ChartOfAccounts, "ChartOfAccountsRef"),
            "ПланВидовРасчета" => (
                md_model::MdKind::ChartOfCalculationTypes,
                "ChartOfCalculationTypesRef",
            ),
            "ПланОбмена" => (md_model::MdKind::ExchangePlan, "ExchangePlanRef"),
            "БизнесПроцесс" => {
                (md_model::MdKind::BusinessProcess, "BusinessProcessRef")
            }
            "Задача" => (md_model::MdKind::Task, "TaskRef"),
            "Перечисление" => (md_model::MdKind::Enum, "EnumRef"),
            _ => return None,
        };
        let id = if hex.is_empty() {
            "00000000-0000-0000-0000-000000000000".to_string()
        } else {
            if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let h = hex.to_ascii_lowercase();
            format!(
                "{}-{}-{}-{}-{}",
                &h[24..32],
                &h[20..24],
                &h[16..20],
                &h[0..4],
                &h[4..16]
            )
        };
        let cfg = &self.process.application().model().config;
        let o = cfg
            .objects
            .iter()
            .find(|o| o.kind == kind && o.name == name)?;
        let clsid = o
            .generated_types
            .iter()
            .find(|g| g.category == "Ref")
            .map(|g| g.type_id.to_string())?;
        let ty = self.model.ref_types.get(&clsid).cloned()?;
        Some((url.to_string(), ty, format!("cfg:{xml}.{name}"), id))
    }

    fn logout(&self, live: Option<&Live<'_>>) -> ResponseData {
        if let Some(l) = live {
            self.lock().remove(l.id);
            let _ = self.process.close_client_session(&self.context(), l.handle);
        }
        empty(200)
    }

    pub fn sessions(&self) -> usize {
        self.lock().len()
    }
}

pub fn connection_string(computer: &str, alias: &str) -> Option<String> {
    if computer.contains('"') || alias.contains('"') {
        return None;
    }
    Some(format!("Srvr=\"{computer}\";Ref=\"{alias}\";"))
}

pub fn app_options(locale: String, level: u32, computer: &str, alias: &str) -> appobj::AppOptions {
    appobj::AppOptions {
        locale,
        event_log_level: Some(level),
        computer_name: Some(computer.to_owned()),
        connection_string: connection_string(computer, alias),
        ..appobj::AppOptions::default()
    }
}

struct BaseTemplates(yellowcode_core::service::thin::TemplateReader);

impl appobj::TemplateSource for BaseTemplates {
    fn read(
        &self,
        id: appobj::TemplateId,
        common: bool,
    ) -> Result<Option<yellowcode_core::service::thin::Charged<appobj::ConfigTemplate>>, String>
    {
        self.0.read(id, common).map_err(|e| e.to_string())
    }
}

struct BaseParams {
    files: HashMap<String, Result<Vec<u8>, String>>,
}

impl BaseParams {
    const MAX_ROWS: usize = 100_000;
    const MAX_FILE_BYTES: usize = 1024 * 1024;

    fn load(db: &onecd::Database) -> Result<Self, String> {
        let read = db.read();
        let params = match read.table("PARAMS") {
            Ok(t) => t,
            Err(_) => {
                return Ok(Self {
                    files: HashMap::new(),
                });
            }
        };
        let col = |name: &str| params.descr().field(name).map(|(i, _)| i);
        let (Some(c_name), Some(c_data)) = (col("FILENAME"), col("BINARYDATA")) else {
            return Err("PARAMS of another layout".to_owned());
        };
        let c_part = col("PARTNO");

        let mut parts_by_file: HashMap<String, Vec<(u64, Vec<u8>)>> = HashMap::new();
        for (row_idx, item) in params.scan().enumerate() {
            if row_idx >= Self::MAX_ROWS {
                return Err("PARAMS exceeds the row limit".to_owned());
            }
            let (_, values) = item.map_err(|e| format!("PARAMS scan: {e}"))?;
            let Some(onecd::Value::Char(raw_name) | onecd::Value::VarChar(raw_name)) =
                values.get(c_name)
            else {
                continue;
            };
            let trimmed = raw_name.trim_end();
            let lower = trimmed.to_lowercase();
            if !lower.starts_with("ibparams.inf") && !lower.ends_with(".inf") {
                continue;
            }
            let partno = match c_part.and_then(|i| values.get(i)) {
                Some(onecd::Value::Numeric(n)) => {
                    if (n.is_negative() && n.digits().iter().any(|&d| d != 0)) || n.scale() != 0 {
                        return Err(format!("PARAMS/{trimmed}: bad PARTNO"));
                    }
                    n.digits()
                        .iter()
                        .try_fold(0u64, |acc, &d| {
                            acc.checked_mul(10)
                                .and_then(|a| a.checked_add(u64::from(d)))
                        })
                        .ok_or_else(|| format!("PARAMS/{trimmed}: PARTNO overflow"))?
                }
                None => 0,
                Some(_) => return Err(format!("PARAMS/{trimmed}: PARTNO is not numeric")),
            };
            let data = match values.get(c_data) {
                Some(onecd::Value::Image(onecd::BlobVal::Ref(r))) => {
                    if (r.len as usize) > Self::MAX_FILE_BYTES {
                        return Err(format!("PARAMS/{trimmed}: exceeds byte limit"));
                    }
                    params
                        .blob_bytes(*r)
                        .map_err(|e| format!("PARAMS/{trimmed}: {e}"))?
                }
                Some(onecd::Value::Image(onecd::BlobVal::Data(b)) | onecd::Value::Binary(b)) => {
                    if b.len() > Self::MAX_FILE_BYTES {
                        return Err(format!("PARAMS/{trimmed}: exceeds byte limit"));
                    }
                    b.clone()
                }
                _ => return Err(format!("PARAMS/{trimmed}: BINARYDATA of another layout")),
            };
            parts_by_file.entry(lower).or_default().push((partno, data));
        }

        let mut files = HashMap::with_capacity(parts_by_file.len());
        for (lower, mut parts) in parts_by_file {
            parts.sort_by_key(|(p, _)| *p);
            if parts
                .windows(2)
                .any(|w| w.first().map(|p| p.0) == w.get(1).map(|p| p.0))
            {
                files.insert(
                    lower.clone(),
                    Err(format!("PARAMS/{lower}: repeated PARTNO")),
                );
                continue;
            }
            let mut raw = Vec::new();
            let mut too_large = false;
            for (_, chunk) in parts {
                if raw.len().saturating_add(chunk.len()) > Self::MAX_FILE_BYTES {
                    too_large = true;
                    break;
                }
                raw.extend_from_slice(&chunk);
            }
            if too_large {
                files.insert(
                    lower.clone(),
                    Err(format!("PARAMS/{lower}: exceeds byte limit")),
                );
                continue;
            }
            let is_plain_utf8 = (raw.starts_with(&[0xEF, 0xBB, 0xBF]) || raw.starts_with(b"{"))
                && std::str::from_utf8(&raw).is_ok();
            let decoded = if is_plain_utf8 {
                Ok(raw)
            } else {
                zraw::inflate(&raw, Self::MAX_FILE_BYTES as u64)
                    .map_err(|e| format!("PARAMS/{lower}: {e}"))
            };
            files.insert(lower, decoded);
        }
        Ok(Self { files })
    }
}

impl appobj::ParamsSource for BaseParams {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let lower = name.to_lowercase();
        match self.files.get(&lower) {
            Some(Ok(bytes)) => Ok(Some(bytes.clone())),
            Some(Err(err)) => Err(err.clone()),
            None => Ok(None),
        }
    }
}

struct UnreadParams(String);

impl appobj::ParamsSource for UnreadParams {
    fn read(&self, _name: &str) -> Result<Option<Vec<u8>>, String> {
        Err(self.0.clone())
    }
}

pub fn open_process(
    base: &yellowcode_core::service::thin::FileBase,
    alias: &str,
) -> Result<Arc<RuntimeProcess>, String> {
    open_process_at(base, alias, None)
}

fn infobase_url(a: std::net::SocketAddr) -> Option<String> {
    let ip = a.ip();
    if ip.is_unspecified() {
        return None;
    }
    let host = match ip {
        std::net::IpAddr::V4(v4) => v4.to_string(),
        std::net::IpAddr::V6(v6) => format!("[{v6}]"),
    };
    Some(match a.port() {
        80 => format!("http://{host}/"),
        port => format!("http://{host}:{port}/"),
    })
}

fn host_label(name: &str) -> &str {
    name.split('.')
        .next()
        .filter(|l| !l.is_empty())
        .unwrap_or(name)
}

pub fn open_process_at(
    base: &yellowcode_core::service::thin::FileBase,
    alias: &str,
    listen: Option<std::net::SocketAddr>,
) -> Result<Arc<RuntimeProcess>, String> {
    let infobase_url = listen.and_then(infobase_url);
    let users = crate::users::UserDirectory::load(base.database())
        .map_err(|e| format!("cannot read the users of the base: {e}"))?
        .with_writer(Arc::new(base.user_rows()));
    let computer = std::process::Command::new("hostname")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            ["COMPUTERNAME", "HOSTNAME"]
                .iter()
                .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        })
        .map(|name| host_label(&name).to_owned())
        .unwrap_or_else(|| "localhost".to_owned());
    let (event_sink, level) = evlog::open_sink(base)?;
    let config = base.configuration();
    let separating = model::data_separator(&config)
        .is_some()
        .then(|| Arc::new(evlog::SeparatingSink::new(event_sink.clone())));
    let event_sink: Arc<dyn ::evlog::EventSink> = match &separating {
        Some(s) => s.clone(),
        None => event_sink,
    };
    let data_area = match separating {
        Some(_) => Some(
            appobj::DataArea::zero_from_schema(base.store().storage())
                .map_err(|e| format!("the data area 0 of a base with data separation: {e}"))?,
        ),
        None => None,
    };
    let warm_templates = base.template_reader();
    std::thread::spawn(move || {
        let _ = warm_templates.warm();
        bsl_lib::xdto::platform_model();
    });
    let open = appobj::AppOpen {
        store: base.store(),
        config,
        catalog: platform_catalog::catalog(),
        event_sink,
        options: appobj::AppOptions {
            file_system: Some(Arc::new(files::DirFs::at_start(base.dir()).map_err(
                |e| {
                    format!(
                        "cannot prepare the directory of the files of the server {}: {e}",
                        base.dir().join(files::DIR_NAME).display()
                    )
                },
            )?)),
            unrestored_modules: base.unrestored_modules().to_vec(),
            templates: Some(Arc::new(BaseTemplates(base.template_reader()))),
            separator_params_fixed: separating.is_some(),
            data_area,
            ibparams: base.params_file("ibparams.inf").unwrap_or_else(|e| {
                eprintln!("yellowcode: the parameters of the base are not read: {e}");
                None
            }),
            params_source: match BaseParams::load(base.database()) {
                Ok(p) => Some(Arc::new(p)),
                Err(e) => {
                    eprintln!("yellowcode: PARAMS table is not read for params_source: {e}");
                    Some(Arc::new(UnreadParams(e.to_string())))
                }
            },
            password_policies: base.password_policy_rows(),
            extensions: {
                let (logic, refusal, _) = base.extensions();
                extensions::facts(logic, refusal)
            },
            extension_model: {
                let (_, refusal, has) = base.extensions();
                appobj::ExtensionModel::of_open(false, refusal, has)
            },
            extension_objects: {
                let (logic, refusal, _) = base.extensions();
                if refusal.is_some() {
                    logic
                        .extensions
                        .iter()
                        .filter_map(|e| e.structure.as_ref().ok())
                        .flat_map(|s| s.tops.iter())
                        .filter(|t| t.own)
                        .map(|t| (t.kind.clone(), t.name.clone()))
                        .collect()
                } else {
                    Vec::new()
                }
            },
            machine: appobj::ServerMachine {
                infobase_url,
                ..appobj::ServerMachine::default()
            },
            ..app_options(base.locale(), level, &computer, alias)
        },
    };
    let config = crate::process::ProcessConfig {
        env: base.session_env(),
        exec: bsl_vm::ExecOptions::default(),
        idle_timeout: IDLE,
        computer,
        schedule_jobs: None,
    };
    if let (logic, Some(why), true) = base.extensions() {
        let names: Vec<&str> = logic.extensions.iter().map(|e| e.name.as_str()).collect();
        eprintln!(
            "yellowcode: the base is served with the main model, without its extensions {names:?}: {why}; a use of their objects is refused by name"
        );
    }
    let extension_services: Vec<String> = base
        .extensions()
        .0
        .extensions
        .iter()
        .filter_map(|e| e.structure.as_ref().ok())
        .flat_map(|s| s.tops.iter())
        .filter(|t| t.own && t.kind == "WebService")
        .map(|t| t.name.clone())
        .collect();
    let ext_logic = base.extensions().0.clone();
    let process = RuntimeProcess::open(open, users, config)
        .map(|mut p| {
            p.refuse_web_services(extension_services);
            for (extension, role) in ext_logic.lost_role_rights() {
                eprintln!(
                    "yellowcode: the rights the extension {extension:?} gives to the borrowed role {role:?} are not applied: \
a user of this role without a role of full rights does not enter"
                );
            }
            p.set_extension_logic(ext_logic);
            p
        })
        .map(Arc::new)
        .map_err(|e| format!("cannot open the application: {e}"))?;
    if let Some(sink) = separating {
        let separators = process
            .with_execution(appobj::separators_conditionally_off)
            .map_err(|why| format!("the data separation of the base is not served: {why}"))?;
        process.set_log_separation(separators, sink);
    }
    process
        .log_start()
        .map_err(|e| format!("cannot start the process: {e}"))?;
    Ok(process)
}

enum CallRet {
    None,
    Wire(w::Value),
    Raw(String),
}

enum BackParam {
    Wire(w::Value),
    Raw(String),
}

enum Called {
    Done(
        CallRet,
        Vec<Option<BackParam>>,
        Vec<form_host::proto::KeptMessage>,
    ),
    Raised(ResponseData),
    Refused(String),
}

enum Language {
    Known(bsl_vm::Lang),
    Absent,
    Other(String),
}

fn request_language(req: &RequestData) -> Language {
    let Some(tag) = req
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Accept-Language"))
        .map(|(_, v)| v.split([',', ';']).next().unwrap_or_default().trim())
        .filter(|t| !t.is_empty())
    else {
        return Language::Absent;
    };
    let primary = tag
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match primary.as_str() {
        "ru" => Language::Known(bsl_vm::Lang::Ru),
        "en" => Language::Known(bsl_vm::Lang::En),
        _ => Language::Other(tag.to_owned()),
    }
}

fn error_chain(info: &bsl_vm::ErrorInfo) -> String {
    let mut parts = Vec::new();
    let mut cur = Some(info);
    while let Some(i) = cur {
        let module = i.module_name.to_string_lossy();
        let text = i.description.to_string_lossy().replace(['\r', '\n'], " ");
        parts.push(if module.is_empty() {
            text
        } else {
            format!("{text} {{{module}({})}}", i.line)
        });
        cur = i.cause.as_deref();
    }
    parts.join(" <- ")
}

fn error_stack(info: &bsl_vm::ErrorInfo) -> String {
    let stack: Vec<String> = info
        .stack
        .iter()
        .map(|f| format!("{}({})", f.module_name.to_string_lossy(), f.line))
        .collect();
    stack.join(" < ")
}

fn platform_text(info: &bsl_vm::ErrorInfo) -> bool {
    let mut cur = Some(info);
    while let Some(i) = cur {
        if i.key.is_some()
            || !i
                .categories
                .contains(bsl_vm::Category::ExceptionRaisedFromScript)
        {
            return true;
        }
        cur = i.cause.as_deref();
    }
    false
}

fn fold(name: &str) -> String {
    name.chars()
        .map(|c| {
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        })
        .collect()
}

fn server_type(os: &str) -> &'static str {
    match os {
        "windows" => "Windows_x86_64",
        "macos" => "MacOS_aarch64",
        _ => "Linux_x86_64",
    }
}

enum OptionValue {
    Bool(bool),
    Other(String),
    Unread,
}

fn object_by_id<'o>(objects: &'o [md_model::MdObject], id: &str) -> Option<&'o md_model::MdObject> {
    objects.iter().find_map(|o| {
        if o.id.to_string().eq_ignore_ascii_case(id) {
            Some(o)
        } else {
            object_by_id(&o.subsystems, id)
        }
    })
}

#[derive(Clone)]
struct Options {
    version: String,
    hidden: std::collections::HashSet<String>,
}

fn interface_attributes(interface: Interface) -> &'static str {
    match interface {
        Interface::Taxi => {
            "taxi=\"true\" clientInterfaceVariant=\"Taxi\" clientInterfaceTheme=\"Light\" clientInterfaceThemeFromAuto=\"Light\" \
clientInterfaceScale=\"Normal\" defWindowOpeningVariant=\"OpenDataInDialogs\" newInterfaceByDefault=\"true\" largeFont=\"true\""
        }
        Interface::TaxiEnableVersion82 => {
            "taxi=\"true\" clientInterfaceVariant=\"Taxi\" clientInterfaceTheme=\"Light\" clientInterfaceThemeFromAuto=\"Light\" \
clientInterfaceScale=\"Normal\" defWindowOpeningVariant=\"OpenDataInDialogs\" enableChoiceInterface=\"true\" \
newInterfaceByDefault=\"true\" largeFont=\"true\""
        }
        Interface::Version82 | Interface::Version82EnableTaxi => {
            "clientInterfaceVariant=\"Version8_2\" clientInterfaceTheme=\"Light\" clientInterfaceThemeFromAuto=\"Light\" \
clientInterfaceScale=\"Normal\" defWindowOpeningVariant=\"OpenDataInDialogs\""
        }
        Interface::Version85 | Interface::Version85EnableTaxi => {
            "taxi=\"true\" clientInterfaceVariant=\"Version8_5\" clientInterfaceTheme=\"Light\" clientInterfaceThemeFromAuto=\"Light\" \
clientInterfaceScale=\"Compact\" defWindowOpeningVariant=\"OpenDataInDialogs\" largeFont=\"true\""
        }
    }
}

fn client_build_refusal(req: &RequestData) -> Option<ResponseData> {
    let server = platform_catalog::startup::DEFAULT_BUILD;
    let client = query(req, "version").unwrap_or_default();
    let app = header(req, "1C-ApplicationName")
        .or_else(|| header(req, "User-Agent"))
        .unwrap_or_default();
    if app.contains("MobileClient") {
        return Some(refused(&format!(
            "вход мобильного клиента {client} (диапазон сборок, re-desk answers/82)"
        )));
    }
    if client == server {
        return None;
    }
    let shown = match app {
        "1CV8C" => "Тонкий клиент",
        other => {
            return Some(refused(&format!(
                "вход клиентского приложения {other} сборки {client} при сборке сервера {server}"
            )));
        }
    };
    let origin = req.base_url.trim_end_matches('/');
    Some(wire::version_mismatch(origin, client, server, shown))
}

fn with_access<T>(
    app: &appobj::Application,
    roles: Option<&[brace::Guid]>,
    run: impl FnOnce(&sections::Access<'_>) -> T,
) -> T {
    let names: Option<Vec<String>> = roles.map(|r| {
        r.iter()
            .map(|g| g.to_string().to_ascii_lowercase())
            .collect()
    });
    let has = |uuid: &str, right: &'static str| -> bool {
        let (Some(id), Some(r)) = (
            brace::Guid::parse(uuid),
            md_model::parts::Right::from_name(right),
        ) else {
            return roles.is_none();
        };
        app.cmi_has_right(roles, appobj::RightTarget::Object(id), appobj::Right(r))
    };
    let access = sections::Access {
        roles: names.as_deref(),
        has: &has,
    };
    run(&access)
}

fn section_in<'w>(w: &'w Window, id: &str) -> Option<&'w sections::Section> {
    w.sections.iter().find(|s| s.id.eq_ignore_ascii_case(id))
}

type SharedWindow = Arc<Result<Window, Refusal>>;

enum WinRef<'a> {
    Base(&'a Result<Window, Refusal>),
    Own(SharedWindow),
}

impl std::ops::Deref for WinRef<'_> {
    type Target = Result<Window, Refusal>;
    fn deref(&self) -> &Self::Target {
        match self {
            WinRef::Base(w) => w,
            WinRef::Own(w) => w,
        }
    }
}

struct Live<'a> {
    id: &'a str,
    handle: SessionHandle,
    version: &'a str,
    user_id: &'a str,
    shown: &'a Shown,
}

fn element(name: &str, text: &str) -> String {
    if text.is_empty() {
        format!("<app:{name}/>")
    } else {
        format!("<app:{name}>{}</app:{name}>", esc(text))
    }
}

const PENDING_LIFE: Duration = Duration::from_secs(300);
const MAX_PENDING: usize = 64;
pub const HIBERNATE: std::time::Duration = std::time::Duration::from_secs(1_200);
pub const TERMINATE: std::time::Duration = std::time::Duration::from_secs(TERMINATE_SECS);
const TERMINATE_SECS: u64 = 86_400;
pub const IDLE: std::time::Duration =
    std::time::Duration::from_secs(HIBERNATE.as_secs() + TERMINATE_SECS);
const REAP_INTERVAL: Duration = Duration::from_secs(30);

fn reap_sessions(
    process: &RuntimeProcess,
    sessions: &Mutex<HashMap<String, Seance>>,
    pending: &Mutex<HashMap<String, Pending>>,
) -> usize {
    process.expire_idle();
    let mut dropped = Vec::new();
    {
        let mut map = sessions.lock().unwrap_or_else(|p| p.into_inner());
        let gone: Vec<String> = map
            .iter()
            .filter(|(_, s)| process.session_number(s.handle).is_none())
            .map(|(k, _)| k.clone())
            .collect();
        for k in gone {
            if let Some(seance) = map.remove(&k) {
                dropped.push(seance);
            }
        }
    }
    let count = dropped.len();
    drop(dropped);
    pending
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .retain(|_, p| p.started.elapsed() < PENDING_LIFE);
    count
}

fn xml_tag_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let (_, after) = xml.split_once(&open)?;
    let (inner, _) = after.split_once(&close)?;
    Some(inner)
}

fn char_reference(ent: &str) -> Option<char> {
    let n = ent.strip_prefix('#')?;
    let code = match n.strip_prefix('x') {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => n.parse().ok()?,
    };
    char::from_u32(code)
}

fn unescape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        if let Some((ent, tail)) = after.split_once(';') {
            match ent {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if char_reference(ent).is_some() => out.extend(char_reference(ent)),
                _ => {
                    out.push('&');
                    out.push_str(ent);
                    out.push(';');
                }
            }
            rest = tail;
        } else {
            out.push('&');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

fn favorites_user(ex: &mut bsl_vm::Execution) -> String {
    match ex.call_global("ИмяПользователя", &mut []) {
        Ok(bsl_vm::Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn decode_nav_ref_uuid(hex: &str) -> Option<String> {
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        hex.get(24..32)?,
        hex.get(20..24)?,
        hex.get(16..20)?,
        hex.get(0..4)?,
        hex.get(4..16)?,
    ))
}

fn ref_type_of_nav_path(path: &str) -> Option<String> {
    let (word, name) = path.split_once('.')?;
    let kind = appobj::model::ObjKind::from_word(word)?;
    let prefix = match kind.md_kind() {
        md_model::MdKind::Catalog => "СправочникСсылка",
        md_model::MdKind::Document => "ДокументСсылка",
        md_model::MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристикСсылка",
        md_model::MdKind::ChartOfAccounts => "ПланСчетовСсылка",
        md_model::MdKind::ChartOfCalculationTypes => "ПланВидовРасчетаСсылка",
        md_model::MdKind::ExchangePlan => "ПланОбменаСсылка",
        md_model::MdKind::BusinessProcess => "БизнесПроцессСсылка",
        md_model::MdKind::Task => "ЗадачаСсылка",
        _ => return None,
    };
    Some(format!("{prefix}.{name}"))
}

fn metadata_link_presentation(
    config: &md_model::Configuration,
    path: &str,
    list: bool,
) -> Option<String> {
    let (word, name) = path.split_once('.')?;
    let md_kind = if word.eq_ignore_ascii_case("CommonForm") || word == "ОбщаяФорма" {
        md_model::MdKind::CommonForm
    } else {
        appobj::model::ObjKind::from_word(word)?.md_kind()
    };
    let o = config.of_kind(md_kind).find(|o| o.name == name)?;
    if list
        && let Some(md_model::Value::LStr(t)) = o.prop("ListPresentation")
        && let Some(s) = model::local(t, "ru")
    {
        return Some(s);
    }
    model::local(&o.synonym, "ru").or_else(|| Some(o.name.clone()))
}

struct Reaper {
    signal: Arc<(Mutex<bool>, Condvar)>,
    handle: std::thread::JoinHandle<()>,
}

fn start_reaper(
    process: Arc<RuntimeProcess>,
    sessions: Arc<Mutex<HashMap<String, Seance>>>,
    pending: Arc<Mutex<HashMap<String, Pending>>>,
) -> Option<Reaper> {
    let tick = process
        .idle_timeout()
        .min(REAP_INTERVAL)
        .max(Duration::from_millis(25));
    let signal = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_signal = Arc::clone(&signal);
    let handle = std::thread::Builder::new()
        .name("thin-reaper".to_owned())
        .spawn(move || {
            let (lock, cvar) = &*worker_signal;
            let mut stopped = lock.lock().unwrap_or_else(|p| p.into_inner());
            while !*stopped {
                let (guard, _) = cvar
                    .wait_timeout(stopped, tick)
                    .unwrap_or_else(|p| p.into_inner());
                stopped = guard;
                if *stopped {
                    break;
                }
                drop(stopped);
                reap_sessions(&process, &sessions, &pending);
                stopped = lock.lock().unwrap_or_else(|p| p.into_inner());
            }
        })
        .ok()?;
    Some(Reaper { signal, handle })
}

impl Drop for ThinServer {
    fn drop(&mut self) {
        if let Some(reaper) = self.reaper.take() {
            let (lock, cvar) = &*reaper.signal;
            *lock.lock().unwrap_or_else(|p| p.into_inner()) = true;
            cvar.notify_all();
            let _ = reaper.handle.join();
        }
    }
}

const FO_VERSION: &str = "d98c1dd4-008f-04b2-e980-0998ecf8427e";
const EMPTY_MD5: &str = "d41d8cd98f00b204e9800998ecf8427e";
const P_SECTIONS: &str = "b553047f-c9aa-4157-978d-448ecad24248";
const P_FUNCTIONS: &str = "13322b22-3960-4d68-93a6-fe2dd7f28ca3";
const P_FAVORITES: &str = "c933ac92-92cd-459d-81cc-e0c8a83ced99";
const P_HISTORY: &str = "cbab57f2-a0f3-4f0a-89ea-4cb19570ab75";
const P_OPEN: &str = "b2735bd3-d822-4430-ba59-c9e869693b24";

const HEAD: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

const EMPTY_RESPONSE: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"/>";

fn standard_method(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body);
    text.split_once("<prm")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(tag, _)| tag.split_once(" name=\""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .is_some_and(|(name, _)| name.contains("::"))
}

fn auth_settings() -> ResponseData {
    let body = "{\n\"passwordRecoveryMethod\": 3,\n\"passwordRecoveryURL\": \"\",\n\
\"allowSaveForReauthentication\": false,\n\"saveForReauthenticationByDefault\": false,\n\
\"savedAuthenticationParametersLifeTime\": 432000,\n\"lcinfo\": {\n\"auth\": {\n\
\"allowSaveForReauthentication\": false,\n\"savedAuthenticationParametersLifeTime\": 432000,\n\
\"saveForReauthenticationByDefault\": false\n},\n\"authTypes\": [\n\"standard\"\n]\n},\n\
\"enablePasswordRecovery\": false,\n\"inactivityTimeForTerminateSession\": 0,\n\
\"inactivityTimeForTerminateSessionNotification\": 0\n}";
    let mut r = answer(200, Some("application/json"), body.as_bytes().to_vec());
    r.headers
        .push(("Cache-Control".to_owned(), "no-cache, no-store".to_owned()));
    r.headers
        .push(("1C-AuthSettingsProtoVersion".to_owned(), "1".to_owned()));
    r
}

fn command_object_kind(word: &str) -> Option<md_model::MdKind> {
    use md_model::MdKind as K;
    Some(match word {
        "Справочник" | "Catalog" => K::Catalog,
        "Документ" | "Document" => K::Document,
        "ЖурналДокументов" | "DocumentJournal" => K::DocumentJournal,
        "Перечисление" | "Enum" => K::Enum,
        "ПланВидовХарактеристик" | "ChartOfCharacteristicTypes" => {
            K::ChartOfCharacteristicTypes
        }
        "РегистрСведений" | "InformationRegister" => K::InformationRegister,
        "РегистрНакопления" | "AccumulationRegister" => K::AccumulationRegister,
        "Отчет" | "Report" => K::Report,
        "Обработка" | "DataProcessor" => K::DataProcessor,
        "Константа" | "Constant" => K::Constant,
        "ПланОбмена" | "ExchangePlan" => K::ExchangePlan,
        _ => return None,
    })
}

fn constant_open(config: &md_model::Configuration, link: &str) -> bool {
    let Some(path) = link.strip_prefix("e1cib/command/") else {
        return false;
    };
    let parts: Vec<&str> = path.split('.').collect();
    let [kind, name, command] = parts.as_slice() else {
        return false;
    };
    if !matches!(*kind, "Константа" | "Constant") || !matches!(*command, "Открыть" | "Open")
    {
        return false;
    }
    match config
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::Constant && o.name == *name)
    {
        None => true,
        Some(o) => matches!(
            o.prop("UseStandardCommands"),
            Some(md_model::Value::Bool(false))
        ),
    }
}

fn configuration_right(
    ex: &mut bsl_vm::Execution,
    right: &str,
) -> Result<bool, crate::process::ProcessError> {
    let md = ex.global_property("Метаданные")?;
    let mut args = [
        bsl_vm::Arg::Val(bsl_vm::Value::from(right)),
        bsl_vm::Arg::Val(md),
    ];
    Ok(matches!(
        ex.call_global("ПравоДоступа", &mut args)?,
        bsl_vm::Value::Bool(true)
    ))
}
