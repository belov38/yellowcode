use std::fmt;
use std::io::Write;
use std::net::TcpStream;
use std::time::Duration;

use brace::Guid;

use super::binary::IFACE_INFOBASE;
use super::binary::call::{Answer, Call, Reply, Request, ValueReply};
use super::binary::designer::{self, Frames};
use super::binary::designer::{RemoteObjects, StreamedCalls, StreamedReply};
use super::binary::{dump, wire};
use super::dial::{DESIGNER, Dialer, server_build_of};
use super::stream::MessageStream;
use super::transport::{Fill, NativeOptions, NativeTarget};
use super::{NativeError, call};

#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    user: String,
    password: String,
}

impl Credentials {
    pub fn new(user: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            user: user.into(),
            password: password.into(),
        }
    }

    pub fn anonymous() -> Self {
        Self::new("", "")
    }

    pub fn user(&self) -> &str {
        &self.user
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Default)]
pub struct DesignerOptions {
    pub native: NativeOptions,
    pub login: Option<Credentials>,
}

pub struct DesignerSession {
    dial: Dialer,
    stream: MessageStream<TcpStream>,
    frames: Frames,
    infobase: Guid,
    seance: bool,
    logged_in: bool,
    closed: bool,
    out_of_step: bool,
    mid_message: bool,
}

const STALE_ANSWERS: usize = 8;

struct Opened {
    stream: MessageStream<TcpStream>,
    frames: Frames,
    infobase: Guid,
}

impl DesignerSession {
    pub fn connect(target: NativeTarget, opts: DesignerOptions) -> Result<Self, NativeError> {
        Self::connect_with_random(target, opts, super::transport::os_fill())
    }

    pub fn connect_with_random(
        target: NativeTarget,
        opts: DesignerOptions,
        fill: Fill,
    ) -> Result<Self, NativeError> {
        let mut dial = Dialer::new(DESIGNER, target, opts.native, fill);
        let opened = dial
            .under_server_build(open)
            .map_err(|e| classify_text(e, &dial))?;
        let mut session = DesignerSession {
            dial,
            stream: opened.stream,
            frames: opened.frames,
            infobase: opened.infobase,
            seance: false,
            logged_in: false,
            closed: false,
            out_of_step: false,
            mid_message: false,
        };
        if let Some(c) = &opts.login {
            session
                .login(c)
                .map_err(|e| classify_text(e, &session.dial))?;
        }
        Ok(session)
    }

    fn login(&mut self, c: &Credentials) -> Result<(), NativeError> {
        let instance = Guid::from_bytes(self.dial.rand::<16>()?);
        self.seance = true;
        self.call(
            self.infobase,
            designer::start_seance(instance, &std::process::id().to_string()),
        )?;
        self.call(self.infobase, designer::authenticate(&c.user, &c.password))?;
        self.logged_in = true;
        Ok(())
    }

    pub fn infobase(&self) -> Guid {
        self.infobase
    }

    pub fn version(&self) -> &str {
        &self.dial.opts.version
    }

    pub fn server_build(&self) -> Option<&str> {
        self.dial.server_build.as_deref()
    }

    pub fn logged_in(&self) -> bool {
        self.logged_in
    }

    pub fn call(&mut self, object: Guid, call: Call) -> Result<ValueReply, NativeError> {
        let seq = self.dial.next_seq();
        let req = self.frames.call(seq, object, call);
        self.round(&req, Answer::into_value)
    }

    pub fn bind(&mut self, object: Guid, iface: &str) -> Result<u32, NativeError> {
        let seq = self.dial.next_seq();
        let req = self.frames.bind(seq, object, iface);
        self.round(&req, Answer::into_bound)
    }

    pub fn release(&mut self, object: Guid) -> Result<(), NativeError> {
        let seq = self.dial.next_seq();
        let req = self.frames.release(seq, object);
        self.round(&req, Answer::into_released)
    }

    fn round<T>(
        &mut self,
        req: &Request,
        take: fn(Answer, &Request) -> Result<T, NativeError>,
    ) -> Result<T, NativeError> {
        if self.out_of_step && !self.closed {
            return Err(out_of_step(
                "an earlier request lost its answer; connect again".into(),
            ));
        }
        let (wait, stale) = match (self.closed, self.out_of_step) {
            (false, _) => (self.dial.opts.answer_timeout, 0),
            (true, false) => (Some(super::dial::CLOSE_TIMEOUT), 0),
            (true, true) => (Some(super::dial::CLOSE_TIMEOUT), STALE_ANSWERS),
        };
        let mut answer = match exchange(&mut self.stream, req, wait) {
            Ok(a) => a,
            Err(e) => {
                self.out_of_step = true;
                return Err(e);
            }
        };
        for _ in 0..stale {
            if answer_id(&answer).is_none_or(|id| id == req.answer_id()) {
                break;
            }
            answer = read_answer(&mut self.stream, wait)?;
        }
        if let Some(id) = answer_id(&answer).filter(|id| *id != req.answer_id()) {
            self.out_of_step = true;
            return Err(out_of_step(format!(
                "answer {id} came to the request expecting {}",
                req.answer_id()
            )));
        }
        take(answer, req)
    }

    pub fn close(mut self) -> Result<(), NativeError> {
        self.finish()
    }

    fn finish(&mut self) -> Result<(), NativeError> {
        if std::mem::replace(&mut self.closed, true) {
            return Ok(());
        }
        if self.mid_message {
            let _ = self.stream.get_ref().shutdown(std::net::Shutdown::Both);
            return Err(out_of_step(
                "a streamed answer was cut off; the connection is closed without finishServerSeance".into(),
            ));
        }
        let finished = if self.seance {
            self.call(self.infobase, designer::finish_seance())
                .map(drop)
        } else {
            Ok(())
        };
        let released = self.release(self.infobase);
        let _ = self.stream.get_ref().shutdown(std::net::Shutdown::Both);
        finished.and(released)
    }
}

impl RemoteObjects for DesignerSession {
    fn call(&mut self, object: Guid, call: Call) -> Result<ValueReply, NativeError> {
        DesignerSession::call(self, object, call)
    }

    fn bind(&mut self, object: Guid, iface: &str) -> Result<u32, NativeError> {
        DesignerSession::bind(self, object, iface)
    }

    fn release(&mut self, object: Guid) -> Result<(), NativeError> {
        DesignerSession::release(self, object)
    }
}

impl StreamedCalls for DesignerSession {
    fn call_streamed(
        &mut self,
        object: Guid,
        call: Call,
        sink: &mut dyn Write,
        wait: Option<Duration>,
    ) -> Result<StreamedReply, NativeError> {
        if self.out_of_step {
            return Err(out_of_step(
                "an earlier request lost its answer; connect again".into(),
            ));
        }
        let seq = self.dial.next_seq();
        let req = self.frames.call(seq, object, call);
        let streamed = streamed_answer(&mut self.stream, &req, sink, wait);
        let s = match streamed {
            Ok(s) => s,
            Err(e @ NativeError::Malformed(_)) => return Err(e),
            Err(e) => {
                self.out_of_step = true;
                self.mid_message = true;
                return Err(e);
            }
        };
        if let Some(id) = answer_id(&s.answer).filter(|id| *id != req.answer_id()) {
            self.out_of_step = true;
            return Err(out_of_step(format!(
                "answer {id} came to the request expecting {}",
                req.answer_id()
            )));
        }
        let (written, chunks) = (s.written, s.chunks);
        Ok(StreamedReply {
            value: s.into_value(&req)?,
            written,
            chunks,
        })
    }
}

fn streamed_answer(
    stream: &mut MessageStream<TcpStream>,
    req: &Request,
    sink: &mut dyn Write,
    wait: Option<Duration>,
) -> Result<dump::Streamed, NativeError> {
    stream.get_ref().set_read_timeout(wait)?;
    stream.send_message(&req.encode())?;
    let mut reader = stream.message_reader();
    let read = dump::read_answer(&mut reader, sink, wire::Limits::default());
    let whole = reader.is_done();
    read.map_err(|e| match e {
        NativeError::Io(e) => match crate::transport::waited(&e, wait) {
            Some(s) => NativeError::Timeout(s),
            None => NativeError::Io(e),
        },
        NativeError::Malformed(what) if !whole => NativeError::Codec { offset: 0, what },
        e => e,
    })
}

impl Drop for DesignerSession {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

impl fmt::Debug for DesignerSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DesignerSession")
            .field("infobase", &self.infobase)
            .field("version", &self.dial.opts.version)
            .field("logged_in", &self.logged_in)
            .finish_non_exhaustive()
    }
}

fn open(dial: &mut Dialer) -> Result<Opened, NativeError> {
    let (mut stream, object) = dial.worker()?;
    let reset = dial.designer_reset_hint();
    let bind = call::bind(&object, dial.next_seq(), IFACE_INFOBASE);
    Dialer::text_call(&mut stream, &bind).map_err(&reset)?;
    let infobase = Guid::parse(&object)
        .ok_or_else(|| NativeError::Malformed(format!("bad session object {object:?}")))?;
    let instance = Guid::from_bytes(dial.rand::<16>()?);
    let mut frames = Frames::new();
    let connect = designer::connect(&dial.connect_string(), &dial.opts.version, instance)?;
    let req = frames.call(dial.next_seq(), infobase, connect);
    let answer = exchange(&mut stream, &req, dial.opts.answer_timeout).map_err(&reset)?;
    answer.into_value(&req)?;
    Ok(Opened {
        stream,
        frames,
        infobase,
    })
}

fn exchange(
    stream: &mut MessageStream<TcpStream>,
    req: &Request,
    wait: Option<Duration>,
) -> Result<Answer, NativeError> {
    stream.send_message(&req.encode())?;
    read_answer(stream, wait)
}

fn answer_id(a: &Answer) -> Option<u32> {
    match &a.reply {
        Reply::Released { id } | Reply::Bound { id, .. } | Reply::Value { id, .. } => Some(*id),
        Reply::Exception(_) => None,
    }
}

fn out_of_step(what: String) -> NativeError {
    NativeError::Io(std::io::Error::other(format!(
        "the Designer session is out of step: {what}"
    )))
}

fn read_answer(
    stream: &mut MessageStream<TcpStream>,
    wait: Option<Duration>,
) -> Result<Answer, NativeError> {
    stream.get_ref().set_read_timeout(wait)?;
    let msg = stream.read_message().map_err(|e| match e {
        NativeError::Io(e) => match crate::transport::waited(&e, wait) {
            Some(s) => NativeError::Timeout(s),
            None => NativeError::Io(e),
        },
        other => other,
    })?;
    Answer::decode(&msg).map_err(|e| match e {
        NativeError::Malformed(what) => NativeError::Codec { offset: 0, what },
        e => e,
    })
}

const NOT_FOUND: [&str; 1] = ["Информационная база не обнаружена"];
const LOGIN_FAILED: [&str; 3] = [
    "Пользователь ИБ не идентифицирован",
    "Неверно указан пользователь или пароль",
    "Неправильное имя или пароль пользователя",
];
const ACCESS_DENIED: [&str; 3] = [
    "Нарушение прав доступа",
    "Недостаточно прав",
    "недостаточно прав на исполнение операции",
];

pub fn kind_of(text: String) -> NativeError {
    let has = |set: &[&str]| set.iter().any(|s| text.contains(s));
    if has(&LOGIN_FAILED) {
        NativeError::LoginFailed(text)
    } else if has(&ACCESS_DENIED) {
        NativeError::AccessDenied(text)
    } else if has(&NOT_FOUND) {
        NativeError::InfobaseNotFound(text)
    } else {
        NativeError::Server(text)
    }
}

fn classify_text(e: NativeError, dial: &Dialer) -> NativeError {
    let NativeError::Server(text) = e else {
        return e;
    };
    match server_build_of(&text) {
        Some(server) => NativeError::VersionMismatch {
            client: dial.opts.version.clone(),
            server,
            text,
        },
        None => kind_of(text),
    }
}
