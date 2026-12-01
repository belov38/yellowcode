use std::io;
use std::net::TcpStream;
use std::time::Duration;

use brace::Guid;

use super::call;
use super::dial::{CLOSE_TIMEOUT, Dialer, THIN};
use super::liveness::Liveness;
use super::stream::MessageStream;
use super::{IFACE_VRS, NativeError, frame};
use crate::session::{SessionError, VERSION};
use crate::transport::{MAX_RESPONSE_BODY, Response};
use crate::wire::Wire;

pub const DEFAULT_PORT: u16 = 1541;
const RETRY_PAUSES: [Duration; 3] = [
    Duration::from_millis(200),
    Duration::from_millis(1000),
    Duration::from_millis(3000),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
}

impl Server {
    pub fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTarget {
    pub servers: Vec<Server>,
    pub ib: String,
    pub security_level: u8,
}

impl NativeTarget {
    pub fn is_native(address: &str) -> bool {
        let a = address.trim_start();
        let lower = a.to_ascii_lowercase();
        lower.starts_with("tcp://")
            || (!lower.starts_with("http://")
                && !lower.starts_with("https://")
                && lower
                    .split(';')
                    .any(|f| f.split_once('=').is_some_and(|(k, _)| k.trim() == "srvr")))
    }

    pub fn parse(address: &str) -> Result<Self, String> {
        let a = address.trim();
        if a.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("tcp://")) {
            let rest = &a[6..];
            let (server, ib) = rest
                .split_once('/')
                .ok_or_else(|| format!("{address:?}: expected tcp://host[:port]/infobase"))?;
            let ib = ib.trim_end_matches('/');
            return Self::from_parts(address, server, ib);
        }
        let fields = connection_string(a).map_err(|e| format!("{address:?}: {e}"))?;
        let get = |key: &str| {
            fields
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.as_str())
        };
        let server = get("Srvr").ok_or_else(|| format!("{address:?}: no Srvr"))?;
        let ib = get("Ref").ok_or_else(|| format!("{address:?}: no Ref"))?;
        let mut target = Self::from_parts(address, server, ib)?;
        if let Some(v) = get("SLev") {
            target.security_level = match v.trim() {
                "0" => 0,
                "1" => 1,
                "2" => 2,
                _ => return Err(format!("{address:?}: SLev is 0, 1 or 2, not {v:?}")),
            };
        }
        Ok(target)
    }

    fn from_parts(address: &str, servers: &str, ib: &str) -> Result<Self, String> {
        if ib.is_empty() {
            return Err(format!("{address:?}: no infobase name"));
        }
        let servers = servers
            .split(',')
            .map(|server| {
                split_host_port(server)
                    .map(|(host, port)| Server { host, port })
                    .ok_or_else(|| {
                        format!("{address:?}: bad server {server:?}, expected host[:port]")
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            servers,
            ib: ib.to_string(),
            security_level: 0,
        })
    }

    pub fn authority(&self) -> String {
        self.servers
            .iter()
            .map(Server::authority)
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn idle_connection_closed(tcp: &TcpStream) -> bool {
    if tcp.set_nonblocking(true).is_err() {
        return true;
    }
    let mut b = [0u8; 1];
    let closed = match tcp.peek(&mut b) {
        Ok(0) => true,
        Ok(_) => false,
        Err(e) => e.kind() != io::ErrorKind::WouldBlock,
    };
    tcp.set_nonblocking(false).is_err() || closed
}

pub fn split_host_port(s: &str) -> Option<(String, u16)> {
    let s = s.trim();
    let (host, port) = if let Some(rest) = s.strip_prefix('[') {
        let (h, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None if after.is_empty() => DEFAULT_PORT,
            None => return None,
        };
        (h.to_string(), port)
    } else {
        match s.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse().ok()?),
            None => (s.to_string(), DEFAULT_PORT),
        }
    };
    let bare_colon = !s.starts_with('[') && host.contains(':');
    if host.is_empty() || host.contains(['/', ' ']) || bare_colon || port == 0 {
        return None;
    }
    Some((host, port))
}

fn connection_string(s: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| *c == ';' || c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            return Ok(out);
        }
        let key: String = chars.by_ref().take_while(|c| *c != '=').collect();
        let key = key.trim().to_string();
        if key.is_empty() || key.contains(';') {
            return Err("expected key=value pairs separated by ;".into());
        }
        let mut value = String::new();
        while chars.peek().is_some_and(|c| *c != ';' && c.is_whitespace()) {
            chars.next();
        }
        if chars.peek() == Some(&'"') {
            chars.next();
            loop {
                match chars.next() {
                    Some('"') if chars.peek() == Some(&'"') => {
                        chars.next();
                        value.push('"');
                    }
                    Some('"') => break,
                    Some(c) => value.push(c),
                    None => return Err(format!("unclosed quote in the value of {key}")),
                }
            }
            while chars.peek().is_some_and(|c| *c != ';') {
                if !chars.next().is_some_and(char::is_whitespace) {
                    return Err(format!("text after the quoted value of {key}"));
                }
            }
        } else {
            value = chars.by_ref().take_while(|c| *c != ';').collect();
            value = value.trim().to_string();
        }
        out.push((key, value));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerOverride {
    Reach(String, u16),
    Bound {
        named: (String, u16),
        reach: (String, u16),
    },
}

impl WorkerOverride {
    pub fn reach(&self) -> (String, u16) {
        match self {
            WorkerOverride::Reach(h, p) => (h.clone(), *p),
            WorkerOverride::Bound { reach, .. } => reach.clone(),
        }
    }

    pub(super) fn claimed(&self) -> (String, u16) {
        match self {
            WorkerOverride::Reach(h, p) => (h.clone(), *p),
            WorkerOverride::Bound { named, .. } => named.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NativeOptions {
    pub worker: Option<WorkerOverride>,
    pub version: String,
    pub computer: String,
    pub os_user: String,
    pub auto_version: bool,
    pub answer_timeout: Option<Duration>,
}

impl Default for NativeOptions {
    fn default() -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let computer = env("COMPUTERNAME")
            .or_else(|| env("HOSTNAME"))
            .unwrap_or_else(|| "client".to_string());
        let user = env("USERNAME")
            .or_else(|| env("USER"))
            .unwrap_or_else(|| "user".to_string());
        Self {
            worker: None,
            version: VERSION.to_string(),
            os_user: format!("{computer}\\{user}"),
            computer,
            auto_version: true,
            answer_timeout: Some(crate::transport::DEFAULT_ANSWER_TIMEOUT),
        }
    }
}

pub type Fill = Box<dyn FnMut(&mut [u8]) -> Result<(), NativeError> + Send>;

pub(super) fn os_fill() -> Fill {
    Box::new(|buf: &mut [u8]| getrandom::fill(buf).map_err(|e| NativeError::Random(e.to_string())))
}

struct Channel {
    stream: MessageStream<TcpStream>,
    session: Guid,
    frames: u64,
    cookie: u64,
    _liveness: Option<Liveness>,
}

pub struct NativeTransport {
    dial: Dialer,
    channel: Option<Channel>,
    liveness: bool,
    channels: u32,
}

impl NativeTransport {
    pub fn new(target: NativeTarget, opts: NativeOptions) -> Self {
        Self::with_random(target, opts, os_fill())
    }

    pub fn with_random(target: NativeTarget, opts: NativeOptions, fill: Fill) -> Self {
        Self {
            dial: Dialer::new(THIN, target, opts, fill),
            channel: None,
            liveness: true,
            channels: 0,
        }
    }

    pub fn target(&self) -> &NativeTarget {
        &self.dial.target
    }

    pub fn set_liveness(&mut self, on: bool) {
        self.liveness = on;
    }

    pub fn channels(&self) -> u32 {
        self.channels
    }

    pub fn set_worker(&mut self, worker: Option<(String, u16)>) {
        self.dial.opts.worker = worker.map(|(h, p)| WorkerOverride::Reach(h, p));
    }

    pub fn base_location(&self) -> String {
        format!(
            "e1c://server/{}/{}",
            self.dial
                .target
                .servers
                .first()
                .map(Server::authority)
                .unwrap_or_default(),
            percent_encode(&self.dial.target.ib)
        )
    }

    fn connect(dial: &mut Dialer, liveness: bool) -> Result<Channel, NativeError> {
        let (mut w, session) = dial.worker()?;
        let bind = call::bind(&session, dial.next_seq(), IFACE_VRS);
        Dialer::text_call(&mut w, &bind)?;
        let session = Guid::parse(&session)
            .ok_or_else(|| NativeError::Malformed(format!("bad session object {session:?}")))?;
        let cookie = frame::COOKIE_HIGH | u64::from(u32::from_le_bytes(dial.rand::<4>()?));
        let liveness = match (liveness, dial.client_id, w.get_ref().peer_addr()) {
            (true, Some(id), Ok(peer)) => Liveness::start(peer, id).ok(),
            _ => None,
        };
        Ok(Channel {
            stream: w,
            session,
            frames: 0,
            cookie,
            _liveness: liveness,
        })
    }

    fn ensure_channel(&mut self) -> Result<&mut Channel, NativeError> {
        if self.channel.is_none() {
            let liveness = self.liveness;
            let channel = self
                .dial
                .under_server_build(|d| Self::connect(d, liveness))?;
            self.channels += 1;
            self.channel = Some(channel);
        }
        self.channel
            .as_mut()
            .ok_or_else(|| NativeError::Malformed("no channel after connect".into()))
    }

    fn round_trip(&mut self, http: &[u8], sent: &mut bool) -> Result<Response, NativeError> {
        self.ensure_channel()?;
        let seq = self.dial.next_seq();
        let ch = self
            .channel
            .as_mut()
            .ok_or_else(|| NativeError::Malformed("no channel after connect".into()))?;
        let request = frame::request(&ch.session, seq, ch.frames == 0, ch.cookie, http)?;
        *sent = true;
        ch.stream.send_message(&request)?;
        ch.stream
            .get_ref()
            .set_read_timeout(self.dial.opts.answer_timeout)?;
        let answer = ch.stream.read_message().map_err(|e| match e {
            NativeError::Io(e) => match crate::transport::waited(&e, self.dial.opts.answer_timeout)
            {
                Some(s) => NativeError::Timeout(s),
                None => NativeError::Io(e),
            },
            other => other,
        })?;
        ch.frames += 1;
        frame::parse_http(&frame::response_http(&answer, MAX_RESPONSE_BODY)?)
    }

    fn send(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        once: bool,
        unsent: bool,
    ) -> Result<Response, NativeError> {
        let mut h = Vec::with_capacity(headers.len() + 2);
        h.push(("1C-BaseLocation".to_string(), self.base_location()));
        h.extend(headers.iter().cloned());
        h.push(("1C-ConnectString".to_string(), self.dial.connect_string()));
        let http = frame::http_request(method, path, &h, body);
        let mut retries = RETRY_PAUSES.iter();
        loop {
            if self
                .channel
                .as_ref()
                .is_some_and(|ch| idle_connection_closed(ch.stream.get_ref()))
            {
                self.channel = None;
            }
            let mut sent = false;
            let e = match self.round_trip(&http, &mut sent) {
                Ok(r) => return Ok(r),
                Err(e) if unsent && !sent => NativeError::NotSent(Box::new(e)),
                Err(e) => e,
            };
            self.channel = None;
            match retries.next() {
                Some(pause) if !once && matches!(e, NativeError::Retry(_)) => {
                    std::thread::sleep(*pause)
                }
                _ => return Err(e),
            }
        }
    }

    pub fn close(&mut self) -> Result<(), NativeError> {
        let Some(mut ch) = self.channel.take() else {
            return Ok(());
        };
        let seq = self.dial.next_seq();
        ch.stream.get_ref().set_read_timeout(Some(CLOSE_TIMEOUT))?;
        ch.stream
            .send_message(&frame::close(&ch.session, seq, ch.frames > 0)?)?;
        frame::check_close_answer(&ch.stream.read_message()?)
    }
}

impl Wire for NativeTransport {
    fn exchange(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        Ok(self.send(method, path, headers, body, false, false)?)
    }

    fn exchange_once(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        Ok(self.send(method, path, headers, body, true, true)?)
    }

    fn exchange_call(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        Ok(self.send(method, path, headers, body, false, true)?)
    }

    fn set_version(&mut self, build: &str) {
        self.dial.opts.version = build.to_string();
        self.dial.opts.auto_version = false;
    }

    fn set_answer_timeout(&mut self, timeout: Option<Duration>) {
        self.dial.opts.answer_timeout = timeout;
    }

    fn connect_build(&mut self) -> Result<Option<String>, SessionError> {
        self.ensure_channel()?;
        Ok(self.dial.server_build.clone())
    }

    fn keyless(&self) -> bool {
        self.dial.keyless
    }
}

impl Drop for NativeTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
