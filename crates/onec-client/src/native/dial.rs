use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use brace::{Guid, Node};

use super::binary::{CTX_DESIGNER, DESIGNER_APP};
use super::call::{self, ClientInfo, MANAGER_CONTEXT};
use super::cipher::ChannelCipher;
use super::keyx::{self, ClientKey};
use super::stream::MessageStream;
use super::transport::{Fill, NativeOptions, NativeTarget, Server};
use super::{CTX_IB, IFACE_REGMNGR, NULL_GUID, NativeError, ntlm};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Profile {
    pub(super) app: &'static str,
    pub(super) worker_context: &'static str,
    pub(super) one_kind: bool,
    pub(super) guard_worker: bool,
}

pub(super) const THIN: Profile = Profile {
    app: "1CV8C",
    worker_context: CTX_IB,
    one_kind: false,
    guard_worker: false,
};

pub(super) const DESIGNER: Profile = Profile {
    app: DESIGNER_APP,
    worker_context: CTX_DESIGNER,
    one_kind: true,
    guard_worker: true,
};

pub(super) const TIMEOUT: Duration = Duration::from_secs(60);
pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const TRAIL_WAIT: Duration = Duration::from_secs(2);
pub(super) const TRAIL_MESSAGES: usize = 4;

pub(super) fn fails_over(e: &NativeError) -> bool {
    match e {
        NativeError::Server(m) => server_build_of(m).is_none(),
        NativeError::Random(_) => false,
        _ => true,
    }
}

pub(super) const LOOKUP_ROUNDS: usize = 3;
pub(super) const LOOKUP_PAUSE: Duration = Duration::from_millis(1500);

pub(super) fn initial_seq(r: u16) -> u32 {
    1000 + u32::from(r) % 29_000
}

pub(super) fn server_build_of(message: &str) -> Option<String> {
    message.match_indices('(').find_map(|(i, _)| {
        let inner = message[i + 1..].split(')').next()?;
        let (_, server) = inner.split_once(" - ")?;
        let server = server.trim();
        crate::session::is_build(server).then(|| server.to_string())
    })
}

pub(super) struct Dialer {
    profile: Profile,
    kind: Option<String>,
    pub(super) target: NativeTarget,
    pub(super) opts: NativeOptions,
    fill: Fill,
    pub(super) client_id: Option<[u8; 16]>,
    pub(super) seq: u32,
    pub(super) server_build: Option<String>,
    pub(super) lookup_sleep: fn(Duration),
    pub(super) keyless: bool,
    worker_named: Option<(String, u16)>,
    worker_reach: Option<(String, u16)>,
}

impl Dialer {
    pub(super) fn new(
        profile: Profile,
        target: NativeTarget,
        opts: NativeOptions,
        fill: Fill,
    ) -> Self {
        Self {
            profile,
            kind: None,
            target,
            opts,
            fill,
            client_id: None,
            seq: 0,
            server_build: None,
            lookup_sleep: std::thread::sleep,
            keyless: false,
            worker_named: None,
            worker_reach: None,
        }
    }

    pub(super) fn designer_reset_hint(&self) -> impl Fn(NativeError) -> NativeError + use<> {
        let apply = self.profile.guard_worker && self.opts.worker.is_some();
        let named = self.worker_named.clone();
        let reach = self.worker_reach.clone();
        move |e| match (&named, &reach) {
            (Some((nh, np)), Some((rh, rp))) if apply && is_reset(&e) => {
                NativeError::WorkerMismatch(format!(
                    "the worker {rh}:{rp} closed the Designer connection without an answer; it may be the thin \
                     client's worker, not the Designer's — the manager names {nh}:{np} for the Designer. A Designer \
                     session aimed at the thin client's worker exits the server (R10)."
                ))
            }
            _ => e,
        }
    }

    pub(super) fn rand<const N: usize>(&mut self) -> Result<[u8; N], NativeError> {
        let mut b = [0u8; N];
        (self.fill)(&mut b)?;
        Ok(b)
    }

    pub(super) fn next_seq(&mut self) -> u32 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    pub(super) fn client(&self) -> ClientInfo {
        ClientInfo {
            app: self.profile.app.into(),
            computer: self.opts.computer.clone(),
            version: self.opts.version.clone(),
            lang: "1ru".into(),
            locale: "1ru_RU".into(),
        }
    }

    pub(super) fn guid_text(b: [u8; 16]) -> String {
        Guid::from_bytes(b).to_string()
    }

    pub(super) fn open(
        &mut self,
        host: &str,
        port: u16,
    ) -> Result<MessageStream<TcpStream>, NativeError> {
        let addrs: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|e| {
                NativeError::Io(io::Error::new(
                    e.kind(),
                    format!("cannot resolve {host}:{port}: {e}"),
                ))
            })?
            .collect();
        let mut last = None;
        let mut tcp = None;
        for a in &addrs {
            match TcpStream::connect_timeout(a, CONNECT_TIMEOUT) {
                Ok(s) => {
                    tcp = Some(s);
                    break;
                }
                Err(e) => last = Some(e),
            }
        }
        let tcp = tcp.ok_or_else(|| {
            let e = last.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no address"));
            NativeError::Io(io::Error::new(
                e.kind(),
                format!("cannot connect to {host}:{port}: {e}"),
            ))
        })?;
        tcp.set_read_timeout(Some(TIMEOUT))?;
        tcp.set_write_timeout(Some(TIMEOUT))?;
        tcp.set_nodelay(true)?;
        let mut stream = MessageStream::new(tcp);
        stream.expect_greeting()?;
        let id = match self.client_id {
            Some(id) => id,
            None => {
                let id = self.rand::<16>()?;
                self.client_id = Some(id);
                id
            }
        };
        stream.send_signal(&id)?;
        Ok(stream)
    }

    pub(super) fn key_exchange(
        &mut self,
        stream: &mut MessageStream<TcpStream>,
        first_call: &str,
    ) -> Result<Vec<Node>, NativeError> {
        let asked = self.target.security_level;
        let fill = &mut self.fill;
        let key = ClientKey::generate(&mut |b: &mut [u8]| fill(b))?;
        stream.send_message(&keyx::request(&key.modulus(), asked, first_call))?;
        let (pings, signals) = (stream.pings(), stream.signals());
        let answer = stream.read_message()?;
        if keyx::is_empty_answer(&answer) {
            let (pings, signals) = (stream.pings() - pings, stream.signals() - signals);
            stream.get_ref().set_read_timeout(Some(TRAIL_WAIT))?;
            let after = stream.trail(TRAIL_MESSAGES);
            return Err(keyx::empty_answer_error(&keyx::EmptyAnswer {
                answer: &answer,
                pings,
                signals,
                last_signal: stream.last_signal(),
                after: &after,
            }));
        }
        let (channel, reply) = key.open_answer(&answer)?;
        if channel.level < asked {
            return Err(NativeError::SecurityLevel(channel.level, asked));
        }
        if channel.level > 0 {
            let seed = u64::from_le_bytes(self.rand::<8>()?);
            stream.set_cipher(ChannelCipher::new(&channel, seed)?);
        }
        call::parse_answer(&reply)
    }

    pub(super) fn text_call(
        stream: &mut MessageStream<TcpStream>,
        text: &str,
    ) -> Result<Vec<Node>, NativeError> {
        stream.send_message(&call::message(text))?;
        call::parse_answer(&stream.read_message()?)
    }

    pub(super) fn lookup(&mut self) -> Result<(String, u16), NativeError> {
        let mut servers = self.target.servers.clone();
        servers.sort_by_key(Server::authority);
        servers.dedup();
        if let [one] = servers.as_slice() {
            return self.lookup_on(&one.clone());
        }
        let mut failed = Vec::new();
        for round in 0..LOOKUP_ROUNDS {
            failed.clear();
            for (i, server) in servers.iter().enumerate() {
                if round > 0 || i > 0 {
                    (self.lookup_sleep)(LOOKUP_PAUSE);
                }
                match self.lookup_on(server) {
                    Err(e) if fails_over(&e) => failed.push(e),
                    other => return other,
                }
            }
        }
        let texts = failed.iter().map(ToString::to_string).collect::<Vec<_>>();
        let text = format!(
            "no server of {} answered: {}",
            self.target.authority(),
            texts.join("; ")
        );
        Err(
            if !failed.is_empty() && failed.iter().all(|e| matches!(e, NativeError::Server(_))) {
                NativeError::Server(text)
            } else {
                NativeError::Io(io::Error::new(io::ErrorKind::NotConnected, text))
            },
        )
    }

    pub(super) fn lookup_on(&mut self, server: &Server) -> Result<(String, u16), NativeError> {
        let m = self.open(&server.host, server.port)?;
        let (ctx, ctx_id) = MANAGER_CONTEXT;
        let client = self.client();
        let first = |seq: u32| call::create_instance(seq, &client, ctx, ctx_id, b"", NULL_GUID);
        let (mut m, answer) = self.first_call(m, &server.host, server.port, &first)?;
        let obj = call::created_object(&answer)?;
        let bind = call::bind(&obj, self.next_seq(), IFACE_REGMNGR);
        Self::text_call(&mut m, &bind)?;
        let request_id = self.kind()?;
        let find = call::find_ib(
            &obj,
            self.next_seq(),
            &self.target.ib,
            self.profile.app,
            &request_id,
        );
        let worker = call::worker_address(&Self::text_call(&mut m, &find)?)?;
        let release = call::release(&obj, self.next_seq());
        m.send_message(&call::message(&release))?;
        m.get_ref().set_read_timeout(Some(CLOSE_TIMEOUT))?;
        let _ = m.read_message();
        Ok(worker)
    }

    fn first_call(
        &mut self,
        stream: MessageStream<TcpStream>,
        host: &str,
        port: u16,
        call: &dyn Fn(u32) -> String,
    ) -> Result<(MessageStream<TcpStream>, Vec<Node>), NativeError> {
        let mut stream = stream;
        let text = call(self.next_seq());
        if self.keyless {
            let answer = Self::text_call(&mut stream, &text)?;
            return Ok((stream, answer));
        }
        let why = match self.key_exchange(&mut stream, &text) {
            Err(NativeError::NoKeyMessage(_)) if self.target.security_level > 0 => {
                return Err(NativeError::SecurityLevel(0, self.target.security_level));
            }
            Err(NativeError::NoKeyMessage(why)) => why,
            other => return other.map(|answer| (stream, answer)),
        };
        drop(stream);
        let plain = self.open(host, port).and_then(|mut stream| {
            let text = call(self.next_seq());
            Self::text_call(&mut stream, &text).map(|answer| (stream, answer))
        });
        match plain {
            Ok(done) => {
                self.keyless = true;
                Ok(done)
            }
            Err(NativeError::Server(m)) => {
                self.keyless = true;
                Err(NativeError::Server(m))
            }
            Err(e) => Err(NativeError::NoKeyMessage(format!(
                "{why}; the call again in plain text (a server without the key message): {e}"
            ))),
        }
    }

    fn kind(&mut self) -> Result<String, NativeError> {
        if let (true, Some(k)) = (self.profile.one_kind, &self.kind) {
            return Ok(k.clone());
        }
        let k = Self::guid_text(self.rand::<16>()?);
        if self.profile.one_kind {
            self.kind = Some(k.clone());
        }
        Ok(k)
    }

    pub(super) fn connect_string(&self) -> String {
        format!(
            "Srvr=\"{}\";Ref=\"{}\";",
            self.target.authority().replace('"', "\"\""),
            self.target.ib.replace('"', "\"\"")
        )
    }

    pub(super) fn under_server_build<T>(
        &mut self,
        mut connect: impl FnMut(&mut Dialer) -> Result<T, NativeError>,
    ) -> Result<T, NativeError> {
        match connect(self) {
            Err(NativeError::Server(m)) if self.opts.auto_version => {
                match server_build_of(&m).filter(|b| *b != self.opts.version) {
                    Some(build) => {
                        self.opts.version = build.clone();
                        self.opts.auto_version = false;
                        self.server_build = Some(build);
                        connect(self)
                    }
                    None => Err(NativeError::Server(m)),
                }
            }
            other => other,
        }
    }

    pub(super) fn worker(&mut self) -> Result<(MessageStream<TcpStream>, String), NativeError> {
        if self.seq == 0 {
            self.seq = initial_seq(u16::from_le_bytes(self.rand::<2>()?));
        }
        let found = self.lookup()?;
        let named = self.opts.worker.is_none();
        let (host, port) = self.worker_target(&found)?;
        self.worker_named = Some(found.clone());
        self.worker_reach = Some((host.clone(), port));
        let reset = self.designer_reset_hint();
        let w = self.open(&host, port).map_err(|e| match e {
            NativeError::Io(io) if named => NativeError::Io(io::Error::new(
                io.kind(),
                format!(
                    "{io} (the worker process the manager named; give its address with --worker HOST:PORT)"
                ),
            )),
            other => reset(other),
        })?;
        let client = self.client();
        let (ctx, _) = call::worker_context(&self.target.ib);
        let ctx_id = self.profile.worker_context;
        let last = self.kind()?;
        let ticket = ntlm::intro_ticket(&self.opts.os_user);
        let intro = |seq: u32| call::create_instance(seq, &client, &ctx, ctx_id, &ticket, &last);
        let (mut w, _) = self.first_call(w, &host, port, &intro).map_err(&reset)?;
        let negotiate = call::create_instance(
            self.next_seq(),
            &client,
            &ctx,
            ctx_id,
            &ntlm::negotiate(),
            &last,
        );
        Self::text_call(&mut w, &negotiate).map_err(&reset)?;
        let mic = self.rand::<16>()?;
        let auth = call::create_instance(
            self.next_seq(),
            &client,
            &ctx,
            ctx_id,
            &ntlm::authenticate_anonymous(&mic),
            &last,
        );
        let session = call::created_object(&Self::text_call(&mut w, &auth).map_err(&reset)?)?;
        Ok((w, session))
    }

    fn worker_target(&self, found: &(String, u16)) -> Result<(String, u16), NativeError> {
        let Some(w) = &self.opts.worker else {
            return Ok(found.clone());
        };
        if self.profile.guard_worker {
            let claimed = w.claimed();
            if !same_worker(&claimed, found) {
                return Err(NativeError::WorkerMismatch(format!(
                    "--worker {}:{} is not the worker the manager named for the Designer ({}:{}); pass that \
                     address, or to connect elsewhere (a tunnel, an address of that computer) the bound form \
                     --worker {}:{}=<reachable host:port>. A Designer session aimed at another worker (the thin \
                     client's) exits the server (R10).",
                    claimed.0, claimed.1, found.0, found.1, found.0, found.1
                )));
            }
        }
        Ok(w.reach())
    }
}

fn same_worker(claimed: &(String, u16), found: &(String, u16)) -> bool {
    let host = |h: &str| h.trim_start_matches('[').trim_end_matches(']').to_string();
    let (a, b) = (host(&claimed.0), host(&found.0));
    let same_host = match (a.parse::<std::net::IpAddr>(), b.parse::<std::net::IpAddr>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.eq_ignore_ascii_case(&b),
    };
    claimed.1 == found.1 && same_host
}

fn is_reset(e: &NativeError) -> bool {
    match e {
        NativeError::Closed => true,
        NativeError::Io(io) => matches!(
            io.kind(),
            io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::UnexpectedEof
        ),
        _ => false,
    }
}
