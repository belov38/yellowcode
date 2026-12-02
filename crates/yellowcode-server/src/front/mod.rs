mod auth;
pub mod request;
mod sessions;

pub use auth::{Basic, basic};

use crate::process::{NativeContext, ProcessError, Reuse, RuntimeProcess, SessionHandle};
use crate::service::wire::{
    self, Call, SessionRefusal, Unimplemented, WireResponse, session_cookie,
};
use crate::service::ws::WsError;
use crate::service::{RequestData, ResponseData, RouteError, ServiceError};
use crate::thin::ThinServer;
use crate::users::Credentials;
use rand::{TryRngCore, rngs::OsRng};
use sessions::{AutoKey, Held, Sessions};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub struct Raw<'a> {
    pub method: &'a str,
    pub target: &'a str,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
    pub peer: &'a str,
}

pub struct Front {
    process: Arc<RuntimeProcess>,
    thin: Result<ThinServer, String>,
    sessions: Sessions,
    port: u16,
    tag: [u8; 20],
    sequence: AtomicU64,
}

pub fn cookie_tag(seed: &[u8]) -> [u8; 20] {
    use yellowcode_core::service::thin as w;
    let digest = <w::Sha256 as w::Digest>::digest(seed);
    let mut tag = [0u8; 20];
    for (to, from) in tag.iter_mut().zip(digest.iter().take(4)) {
        *to = *from;
    }
    tag
}

const DONT_USE: &str = "DontUse";

enum Login {
    Anonymous,
    Given(String, String),
    Refused,
}

impl Login {
    fn of(headers: &[(String, String)]) -> Self {
        match basic(headers) {
            Basic::Absent => Self::Anonymous,
            Basic::Given(name, password) => Self::Given(name, password),
            Basic::Malformed => Self::Refused,
        }
    }
    fn credentials(&self) -> Option<Credentials<'_>> {
        match self {
            Self::Given(name, password) => Some(Credentials::new(name, password)),
            _ => None,
        }
    }
}

impl Front {
    pub fn new(
        process: Arc<RuntimeProcess>,
        thin: Result<ThinServer, String>,
        port: u16,
        tag: [u8; 20],
    ) -> Self {
        Self {
            process,
            thin,
            sessions: Sessions::default(),
            port,
            tag,
            sequence: AtomicU64::new(1),
        }
    }

    pub fn thin_server(&self) -> Option<&ThinServer> {
        self.thin.as_ref().ok()
    }

    pub fn process(&self) -> &Arc<RuntimeProcess> {
        &self.process
    }

    pub fn service_sessions(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_thin(target: &str) -> bool {
        let path = target.split('?').next().unwrap_or_default();
        path.strip_prefix("/e1cib/")
            .is_some_and(|rest| !rest.is_empty())
            || path.starts_with("/e1csys/")
    }

    pub fn thin(&self, request: &RequestData) -> ResponseData {
        match &self.thin {
            Ok(thin) => thin.handle(request),
            Err(reason) => ResponseData {
                status: 501,
                headers: vec![(
                    "Content-Type".to_owned(),
                    "text/plain; charset=utf-8".to_owned(),
                )],
                body: format!("yellowcode: the thin client is not served: {reason}").into_bytes(),
            },
        }
    }

    fn context(&self) -> NativeContext {
        let n = u128::from(self.sequence.fetch_add(1, Ordering::Relaxed));
        self.process.context((n | (1 << 127)).to_le_bytes())
    }

    pub fn wire(&self, raw: &Raw<'_>) -> Result<WireResponse, Unimplemented> {
        let call = Call::of(raw.method, raw.headers);
        if let Some(answer) = wire::unanswered_method(call, raw.method) {
            return answer;
        }
        let target = raw.target;
        if !target.starts_with('/') || target.contains('#') {
            return Err(Unimplemented(
                "a request target that is not an origin-form path",
            ));
        }
        if !target.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Unimplemented(
                "a raw non-ASCII, space or control byte in the request target",
            ));
        }
        let origin = request::origin(raw.headers, self.port)?;
        let (raw_path, query) = target.split_once('?').unwrap_or((target, ""));
        if raw_path == "/e1cib" || raw_path == "/e1cib/" {
            return wire::prefix_not_found(call, raw.method, &origin, target);
        }
        let head = raw_path
            .splitn(4, '/')
            .take(3)
            .collect::<Vec<_>>()
            .join("/");
        if head.contains('%') {
            return Err(Unimplemented(
                "a percent escape in the prefix or in the service root",
            ));
        }
        let path = request::decode_path(raw_path)?;
        if path == "/hs" || path == "/hs/" {
            return wire::no_session(call);
        }
        let Some((prefix, root)) = ["hs", "ws"].into_iter().find_map(|prefix| {
            let rest = path
                .strip_prefix('/')?
                .strip_prefix(prefix)?
                .strip_prefix('/')?;
            Some((prefix, rest.split('/').next().unwrap_or_default()))
        }) else {
            if path.starts_with("/odata/")
                && self.process.has_users()
                && !matches!(basic(raw.headers), Basic::Given(..))
            {
                return wire::failure(call, &ProcessError::Unauthorized.into());
            }
            return Err(Unimplemented(
                "a request outside /e1cib, /e1csys, /hs/ and /ws/ (/odata, the start page of the web client and others)",
            ));
        };
        let request = RequestData {
            method: raw.method.to_owned(),
            base_url: format!("{origin}/{prefix}/{}", request::encode_segment(root)),
            path,
            query: request::query(query)?,
            headers: request::headers(raw.headers, raw.peer),
            body: raw.body.to_vec(),
        };
        let at = Target {
            call,
            method: raw.method,
            target,
            origin: &origin,
        };
        if prefix == "ws" {
            self.web_service(&at, &request)
        } else {
            self.http_service(&at, &request)
        }
    }

    fn unknown_root(at: &Target<'_>) -> Result<WireResponse, Unimplemented> {
        if at.target.contains('?') {
            return Err(Unimplemented(
                "the XML exception of an unknown service root for a target with a query",
            ));
        }
        if at.target.contains('%') {
            return Err(Unimplemented(
                "the XML exception of an unknown service root for a percent-encoded path",
            ));
        }
        if at.target.ends_with('/') {
            return Err(Unimplemented(
                "the XML exception of an unknown service root for a path with a trailing /",
            ));
        }
        wire::unknown_root(at.call, at.method, at.origin, at.target)
    }

    fn web_service(
        &self,
        at: &Target<'_>,
        request: &RequestData,
    ) -> Result<WireResponse, Unimplemented> {
        if header(&request.headers, "IBSession").is_some()
            || session_cookie(&request.headers).is_some()
        {
            return Err(Unimplemented(
                "IBSession or a session cookie in a web service request",
            ));
        }
        let call = at.call.with_reuse(DONT_USE);
        let login = Login::of(&request.headers);
        if matches!(login, Login::Refused) {
            return wire::failure(call, &ProcessError::Unauthorized.into());
        }
        match self
            .process
            .ws_call_fresh(&self.context(), login.credentials(), request)
        {
            Ok(response) => wire::handler(call, &response),
            Err(WsError::Service(ServiceError::Route(RouteError::UnknownRoot))) => {
                Self::unknown_root(at)
            }
            Err(WsError::Service(error)) => wire::failure(call, &error),
            Err(WsError::Unimplemented(refusal)) => Err(refusal),
        }
    }

    fn http_service(
        &self,
        at: &Target<'_>,
        request: &RequestData,
    ) -> Result<WireResponse, Unimplemented> {
        self.expire();
        let service = match self.process.http_service(&request.path) {
            Ok(service) => service,
            Err(RouteError::UnknownRoot) => return Self::unknown_root(at),
            Err(error) => return wire::failure(at.call, &error.into()),
        };
        let max_age = Duration::from_secs(service.session_max_age);
        let ibsession =
            header(&request.headers, "IBSession").map(|v| v.trim().to_ascii_lowercase());
        let cookie = session_cookie(&request.headers);
        match service.reuse.as_str() {
            DONT_USE => {
                if cookie.is_some() {
                    return wire::session_refused(
                        at.call,
                        at.origin,
                        SessionRefusal::ReuseUnavailable,
                    );
                }
                if ibsession.is_some() {
                    return Err(Unimplemented(
                        "IBSession at a service with ReuseSessions DontUse",
                    ));
                }
                let call = at.call.with_reuse(DONT_USE);
                let login = Login::of(&request.headers);
                if matches!(login, Login::Refused) {
                    return wire::failure(call, &ProcessError::Unauthorized.into());
                }
                answer(
                    call,
                    self.process
                        .service_call_fresh(&self.context(), login.credentials(), request),
                )
            }
            "Use" => self.use_session(at, request, ibsession.as_deref(), cookie, max_age),
            "AutoUse" => {
                if ibsession.is_some() {
                    return wire::session_refused(
                        at.call,
                        at.origin,
                        SessionRefusal::NotAcceptable,
                    );
                }
                if cookie.is_some() {
                    return Err(Unimplemented("a session cookie at an AutoUse service"));
                }
                let key = AutoKey {
                    service: service.id,
                    authorization: header(&request.headers, "Authorization").map(str::to_owned),
                };
                for _ in 0..2 {
                    let found = self.sessions.auto(key.clone(), || {
                        self.room().map_err(Opening::Refused)?;
                        let id = random_guid().map_err(Opening::Refused)?;
                        let handle = self.open(&request.headers).map_err(Opening::Failed)?;
                        Ok::<_, Opening>((handle, id, max_age))
                    });
                    match found {
                        Ok(Some((held, new))) => {
                            let call = at.call.auto_use(new);
                            return self.in_session(call, at, request, held, Run::auto(new));
                        }
                        Ok(None) => continue,
                        Err(Opening::Refused(refusal)) => return Err(refusal),
                        Err(Opening::Failed(error)) => {
                            return wire::failure(at.call.auto_use(true), &error);
                        }
                    }
                }
                Err(Unimplemented(
                    "an AutoUse session that ends again while the request waits",
                ))
            }
            _ => Err(Unimplemented(
                "ReuseSessions other than DontUse, Use and AutoUse",
            )),
        }
    }

    fn use_session(
        &self,
        at: &Target<'_>,
        request: &RequestData,
        ibsession: Option<&str>,
        cookie: Option<&str>,
        max_age: Duration,
    ) -> Result<WireResponse, Unimplemented> {
        let refused = || wire::session_refused(at.call, at.origin, SessionRefusal::NoHeader);
        match (ibsession, cookie) {
            (Some("start"), _) => {
                self.room()?;
                let id = random_guid()?;
                let value = self.cookie_value(&id);
                let handle = match self.open(&request.headers) {
                    Ok(handle) => handle,
                    Err(error) => {
                        let mut response = wire::failure(at.call, &error)?;
                        wire::set_cookie(&mut response, &value);
                        return Ok(response);
                    }
                };
                let held = self.sessions.insert(handle, id, max_age, None);
                let mut response = self.in_session(at.call, at, request, held, Run::started())?;
                wire::set_cookie(&mut response, &value);
                Ok(response)
            }
            (Some("finish"), Some(cookie)) => self.by_cookie(at, request, cookie, true),
            (None, Some(cookie)) => self.by_cookie(at, request, cookie, false),
            _ => refused(),
        }
    }

    fn by_cookie(
        &self,
        at: &Target<'_>,
        request: &RequestData,
        cookie: &str,
        finish: bool,
    ) -> Result<WireResponse, Unimplemented> {
        let Some(id) = self.cookie_session(cookie) else {
            return wire::session_refused(at.call, at.origin, SessionRefusal::NoHeader);
        };
        match self.sessions.by_id(&id) {
            Some(held) => self.in_session(at.call, at, request, held, Run::reused(finish)),
            None => wire::session_gone(at.call, at.method, at.origin, at.target, &id),
        }
    }

    fn in_session(
        &self,
        call: Call<'_>,
        at: &Target<'_>,
        request: &RequestData,
        held: Held,
        run: Run,
    ) -> Result<WireResponse, Unimplemented> {
        let session = Arc::clone(&held.session);
        let context = self.context();
        let result =
            self.process
                .service_call_in_session(&context, session.handle, Reuse::Keep, request);
        if matches!(result, Err(ServiceError::Process(ProcessError::Gone))) {
            self.sessions.end(&session);
            drop(held);
            if run.auto {
                return Err(Unimplemented(
                    "the answer to an AutoUse session the process ended",
                ));
            }
            return wire::session_gone(call, at.method, at.origin, at.target, &session.id);
        }
        let answered = answer(call, result);
        if run.finish || (run.new && answered.is_err()) {
            self.sessions.end(&session);
            let _ = self.process.close_client_session(&context, session.handle);
        }
        drop(held);
        answered
    }

    fn room(&self) -> Result<(), Unimplemented> {
        if self.sessions.len() >= MAX_SESSIONS {
            return Err(Unimplemented(
                "more reusable sessions of HTTP services than the server keeps (256)",
            ));
        }
        Ok(())
    }

    fn open(&self, headers: &[(String, String)]) -> Result<SessionHandle, ServiceError> {
        let login = Login::of(headers);
        if matches!(login, Login::Refused) {
            return Err(ProcessError::Unauthorized.into());
        }
        Ok(self
            .process
            .open_session(&self.context(), login.credentials())?)
    }

    fn expire(&self) {
        let context = self.context();
        for handle in self.sessions.expire() {
            let _ = self.process.close_client_session(&context, handle);
        }
        self.sessions
            .forget(|handle| self.process.session_number(handle).is_some());
    }

    fn cookie_value(&self, id: &str) -> String {
        let mut bytes = id.as_bytes().to_vec();
        bytes.extend_from_slice(&self.tag);
        auth::encode_unpadded(&bytes)
    }

    fn cookie_session(&self, value: &str) -> Option<String> {
        let bytes = auth::decode_unpadded(value)?;
        let (id, tag) = bytes.split_at_checked(36)?;
        if tag != self.tag {
            return None;
        }
        let id = std::str::from_utf8(id).ok()?;
        is_guid(id).then(|| id.to_owned())
    }
}

const MAX_SESSIONS: usize = 256;

#[derive(Clone, Copy)]
struct Run {
    finish: bool,
    new: bool,
    auto: bool,
}

impl Run {
    fn started() -> Self {
        Self {
            finish: false,
            new: true,
            auto: false,
        }
    }
    fn reused(finish: bool) -> Self {
        Self {
            finish,
            new: false,
            auto: false,
        }
    }
    fn auto(new: bool) -> Self {
        Self {
            finish: false,
            new,
            auto: true,
        }
    }
}

enum Opening {
    Refused(Unimplemented),
    Failed(ServiceError),
}

struct Target<'a> {
    call: Call<'a>,
    method: &'a str,
    target: &'a str,
    origin: &'a str,
}

fn answer(
    call: Call<'_>,
    result: Result<ResponseData, ServiceError>,
) -> Result<WireResponse, Unimplemented> {
    match result {
        Ok(response) => wire::handler(call, &response),
        Err(error) => wire::failure(call, &error),
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn is_guid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

fn random_guid() -> Result<String, Unimplemented> {
    let mut b = [0u8; 16];
    OsRng
        .try_fill_bytes(&mut b)
        .map_err(|_| Unimplemented("a session without a random source"))?;
    let [
        b0,
        b1,
        b2,
        b3,
        b4,
        b5,
        b6,
        b7,
        b8,
        b9,
        b10,
        b11,
        b12,
        b13,
        b14,
        b15,
    ] = b;
    let (b6, b8) = ((b6 & 0x0f) | 0x40, (b8 & 0x3f) | 0x80);
    Ok(format!(
        "{b0:02x}{b1:02x}{b2:02x}{b3:02x}-{b4:02x}{b5:02x}-{b6:02x}{b7:02x}-{b8:02x}{b9:02x}-{b10:02x}{b11:02x}{b12:02x}{b13:02x}{b14:02x}{b15:02x}"
    ))
}
