use std::io::{self, BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use onec_client::NativeTarget;
use onec_client::native::NativeError;
use onec_client::native::designer::{Credentials, DesignerOptions, DesignerSession};
use onec_client::native::dumpib::{DumpError, DumpOptions, LockHolder, dump_to};
use process_containment::interrupt;

use super::outfile::{self, PersistError};
use super::{Login, native_options, password_of};
use crate::Result;
use crate::output::Out;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DtProgress {
    Line,
    Log,
}

#[derive(Debug, Clone)]
pub struct DtRequest {
    pub login: Login,
    pub out: PathBuf,
    pub force: bool,
    pub dump_timeout: Option<Duration>,
    pub stdin_terminal: bool,
    pub progress: Option<DtProgress>,
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    Usage,
    OutputExists,
    Password,
    InfobaseNotFound,
    LoginFailed,
    AccessDenied,
    VersionMismatch,
    SecurityLevel,
    InfobaseBusy,
    Interrupted,
    Connection,
    Worker,
    Server,
    Output,
}

impl FailKind {
    pub fn code(self) -> &'static str {
        match self {
            FailKind::Usage => "usage",
            FailKind::OutputExists => "output_exists",
            FailKind::Password => "password",
            FailKind::InfobaseNotFound => "infobase_not_found",
            FailKind::LoginFailed => "login_failed",
            FailKind::AccessDenied => "access_denied",
            FailKind::VersionMismatch => "version_mismatch",
            FailKind::SecurityLevel => "security_level",
            FailKind::InfobaseBusy => "infobase_busy",
            FailKind::Interrupted => "interrupted",
            FailKind::Connection => "connection",
            FailKind::Worker => "worker",
            FailKind::Server => "server",
            FailKind::Output => "output",
        }
    }
}

#[derive(Debug)]
pub struct Fail {
    pub kind: FailKind,
    pub message: String,
    pub sessions: Vec<LockHolder>,
    pub bytes: Option<u64>,
}

impl Fail {
    fn new(kind: FailKind, message: impl Into<String>) -> Fail {
        Fail {
            kind,
            message: message.into(),
            sessions: Vec::new(),
            bytes: None,
        }
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Fail {}

#[derive(Debug, Clone, PartialEq)]
pub struct DtReport {
    pub out: PathBuf,
    pub build: String,
    pub version_retry: bool,
    pub user: Option<String>,
    pub bytes: u64,
    pub chunks: u64,
    pub wait_seconds: f64,
    pub seconds: f64,
}

pub fn run(
    r: DtRequest,
    out: &mut Out,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32> {
    let json = r.json;
    match download(&r, err, input) {
        Ok(report) => {
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&report_json(&report))?
                )?;
            } else {
                for line in report_lines(&report) {
                    writeln!(out, "{line}")?;
                }
            }
            Ok(0)
        }
        Err(fail) => {
            if json {
                let _ = writeln!(out, "{}", serde_json::to_string_pretty(&fail_json(&fail))?);
            } else {
                let _ = writeln!(out, "RESULT FAIL kind={}", fail.kind.code());
            }
            Err(fail.into())
        }
    }
}

fn download(
    r: &DtRequest,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> std::result::Result<DtReport, Fail> {
    let login = &r.login;
    if !NativeTarget::is_native(&login.url) {
        return Err(Fail::new(
            FailKind::Usage,
            "remote dt downloads the infobase over /S only: give Srvr=\"host[:port]\";Ref=\"base\"; or \
             tcp://host[:port]/base",
        ));
    }
    let target =
        NativeTarget::parse(&login.url).map_err(|e| Fail::new(FailKind::Usage, e.to_string()))?;
    let native = native_options(login).map_err(|e| Fail::new(FailKind::Usage, e.to_string()))?;
    if !r.force && std::fs::symlink_metadata(&r.out).is_ok() {
        return Err(Fail::new(
            FailKind::OutputExists,
            outfile::exists_error(&r.out),
        ));
    }
    if login.user.is_some() && login.password == super::Password::Stdin && r.stdin_terminal {
        return Err(Fail::new(
            FailKind::Password,
            "the password of --user is not read from a terminal: give --password-env VAR, or pipe the password \
             into stdin",
        ));
    }
    let password = password_of(login, |v| std::env::var(v), input)
        .map_err(|e| Fail::new(FailKind::Password, e.to_string()))?;
    let credentials = match (&login.user, password) {
        (Some(user), Some(password)) => Credentials::new(user.clone(), password),
        _ => Credentials::anonymous(),
    };
    let temp = tempfile::Builder::new()
        .prefix(".yellowcode-")
        .suffix(".dt.part")
        .tempfile_in(outfile::parent(&r.out))
        .map_err(|e| output_error(&r.out, &e))?;
    let guard = InterruptGuard::start(temp.path(), err);
    let result = download_into(r, target, native, credentials, temp, &guard, err);
    guard.stop();
    result
}

fn download_into(
    r: &DtRequest,
    target: NativeTarget,
    native: onec_client::NativeOptions,
    credentials: Credentials,
    mut temp: tempfile::NamedTempFile,
    guard: &InterruptGuard,
    err: &mut dyn Write,
) -> std::result::Result<DtReport, Fail> {
    let started = Instant::now();
    let user = (!credentials.user().is_empty()).then(|| credentials.user().to_string());
    let mut session = DesignerSession::connect(
        target,
        DesignerOptions {
            native,
            login: Some(credentials),
        },
    )
    .map_err(native_fail)?;
    let (build, version_retry) = (
        session.version().to_string(),
        session.server_build().is_some(),
    );
    let infobase = session.infobase();
    let opts = DumpOptions::new().with_wait(r.dump_timeout);
    let (dumped, wait_seconds) = {
        let mut meter = Meter::new(BufWriter::new(temp.as_file_mut()), r.progress, err);
        meter.waiting();
        let dumped = dump_to(&mut session, infobase, &mut meter, opts);
        meter.done();
        (dumped, meter.first.map(|t| t.duration_since(meter.called)))
    };
    let closed = session.close();
    let summary = dumped.map_err(|e| dump_fail(e, r.dump_timeout))?;
    if let Err(e) = closed {
        let _ = writeln!(err, "warning: ending the Designer session: {e}");
    }
    temp.as_file()
        .sync_all()
        .map_err(|e| output_error(&r.out, &e))?;
    guard.persist(temp, &r.out, r.force)?;
    Ok(DtReport {
        out: r.out.clone(),
        build,
        version_retry,
        user,
        bytes: summary.bytes,
        chunks: summary.chunks,
        wait_seconds: wait_seconds.unwrap_or_default().as_secs_f64(),
        seconds: started.elapsed().as_secs_f64(),
    })
}

const POLL: Duration = Duration::from_millis(50);

struct InterruptGuard {
    pending: Arc<Mutex<Option<PathBuf>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    watch: Option<interrupt::Watch>,
}

impl InterruptGuard {
    fn start(temp: &Path, err: &mut dyn Write) -> InterruptGuard {
        let pending = Arc::new(Mutex::new(Some(temp.to_path_buf())));
        let stop = Arc::new(AtomicBool::new(false));
        let watch = match interrupt::watch() {
            Ok(w) => w,
            Err(e) => {
                let _ = writeln!(
                    err,
                    "warning: interrupts are not watched ({e}); Ctrl-C leaves the temporary file {}",
                    temp.display()
                );
                return InterruptGuard::unwatched(pending, stop);
            }
        };
        let spawned = {
            let (pending, stop) = (Arc::clone(&pending), Arc::clone(&stop));
            std::thread::Builder::new()
                .name("remote-dt-interrupt".into())
                .spawn(move || watch_requests(&pending, &stop))
        };
        let thread = match spawned {
            Ok(t) => t,
            Err(e) => {
                drop(watch);
                let _ = writeln!(
                    err,
                    "warning: interrupts are not watched ({e}); Ctrl-C leaves the temporary file {}",
                    temp.display()
                );
                return InterruptGuard::unwatched(pending, stop);
            }
        };
        InterruptGuard {
            pending,
            stop,
            thread: Some(thread),
            watch: Some(watch),
        }
    }

    fn unwatched(pending: Arc<Mutex<Option<PathBuf>>>, stop: Arc<AtomicBool>) -> InterruptGuard {
        InterruptGuard {
            pending,
            stop,
            thread: None,
            watch: None,
        }
    }

    fn persist(
        &self,
        temp: tempfile::NamedTempFile,
        out: &Path,
        force: bool,
    ) -> std::result::Result<(), Fail> {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let placed = persist(temp, out, force);
        if placed.is_ok() {
            *pending = None;
        }
        placed
    }

    fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        drop(self.watch.take());
    }
}

fn watch_requests(pending: &Mutex<Option<PathBuf>>, stop: &AtomicBool) {
    loop {
        let stopping = stop.load(Ordering::SeqCst);
        if let Some(kind) = interrupt::requested() {
            let pending = pending.lock().unwrap_or_else(PoisonError::into_inner);
            let what = match pending.as_ref() {
                Some(path) => match std::fs::remove_file(path) {
                    Ok(()) => "the unfinished DT is removed".to_string(),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        "the unfinished DT is removed".to_string()
                    }
                    Err(e) => format!(
                        "the unfinished DT {} could not be removed: {e}",
                        path.display()
                    ),
                },
                None => "the DT was complete and is written".to_string(),
            };
            let _ = writeln!(
                io::stderr(),
                "\nyellowcode: interrupted ({kind:?}); {what}; the server ends the dump and the seance when it \
                 notices the closed connection"
            );
            interrupt::end_process(kind);
        }
        if stopping {
            return;
        }
        std::thread::sleep(POLL);
    }
}

const LOG_EVERY: Duration = Duration::from_secs(10);
const LINE_EVERY: Duration = Duration::from_millis(250);

const WIDTH: usize = 72;

struct Meter<'e, W: Write> {
    inner: W,
    bytes: u64,
    called: Instant,
    first: Option<Instant>,
    shown: Instant,
    progress: Option<DtProgress>,
    err: &'e mut dyn Write,
    drawn: bool,
}

impl<'e, W: Write> Meter<'e, W> {
    fn new(inner: W, progress: Option<DtProgress>, err: &'e mut dyn Write) -> Self {
        let now = Instant::now();
        Meter {
            inner,
            bytes: 0,
            called: now,
            first: None,
            shown: now,
            progress,
            err,
            drawn: false,
        }
    }

    fn waiting(&mut self) {
        let text = "dump: the server is writing the DT; the infobase is locked exclusively";
        match self.progress {
            Some(DtProgress::Line) => {
                let _ = write!(self.err, "\r{text}");
                self.drawn = true;
            }
            Some(DtProgress::Log) => {
                let _ = writeln!(self.err, "{text}");
            }
            None => {}
        }
        self.called = Instant::now();
        self.shown = self.called;
    }

    fn show(&mut self, now: Instant) {
        let text = format!("dump: received {}", mib(self.bytes));
        match self.progress {
            Some(DtProgress::Line) => {
                let _ = write!(self.err, "\r{text:<WIDTH$}");
                self.drawn = true;
            }
            Some(DtProgress::Log) => {
                let _ = writeln!(self.err, "{text}");
            }
            None => return,
        }
        self.shown = now;
    }

    fn done(&mut self) {
        if self.drawn {
            let _ = write!(self.err, "\r{:WIDTH$}\r", "");
            let _ = self.err.flush();
            self.drawn = false;
        }
    }
}

impl<W: Write> Write for Meter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.bytes += n as u64;
        let now = Instant::now();
        if self.first.is_none() && n > 0 {
            self.first = Some(now);
            if self.progress == Some(DtProgress::Log) {
                let _ = writeln!(
                    self.err,
                    "dump: the server started sending after {:.1} s",
                    now.duration_since(self.called).as_secs_f64()
                );
            }
        }
        let every = match self.progress {
            Some(DtProgress::Line) => LINE_EVERY,
            Some(DtProgress::Log) => LOG_EVERY,
            None => return Ok(n),
        };
        if now.duration_since(self.shown) >= every {
            self.show(now);
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

fn persist(
    temp: tempfile::NamedTempFile,
    out: &Path,
    force: bool,
) -> std::result::Result<(), Fail> {
    outfile::persist(temp, out, force).map_err(|e| match e {
        PersistError::Exists => Fail::new(FailKind::OutputExists, outfile::exists_error(out)),
        PersistError::Io(e) => output_error(out, &e),
    })
}

fn output_error(out: &Path, e: &io::Error) -> Fail {
    Fail::new(FailKind::Output, outfile::write_error(out, e))
}

fn native_fail(e: NativeError) -> Fail {
    let kind = match &e {
        NativeError::InfobaseNotFound(_) => FailKind::InfobaseNotFound,
        NativeError::LoginFailed(_) => FailKind::LoginFailed,
        NativeError::AccessDenied(_) => FailKind::AccessDenied,
        NativeError::VersionMismatch { .. } => FailKind::VersionMismatch,
        NativeError::SecurityLevel(..) => FailKind::SecurityLevel,
        NativeError::WorkerMismatch(_) => FailKind::Worker,
        NativeError::Server(_) | NativeError::Retry(_) => FailKind::Server,
        _ => FailKind::Connection,
    };
    let message = match &e {
        NativeError::VersionMismatch { client, server, .. } if client != server => {
            format!("{e}; give the build of the server: --server-version {server}")
        }
        NativeError::LoginFailed(_) => format!("{e}; check --user and the password"),
        _ => e.to_string(),
    };
    Fail::new(kind, message)
}

fn dump_fail(e: DumpError, wait: Option<Duration>) -> Fail {
    match e {
        DumpError::Busy { sessions, text } => {
            let mut message = String::from(
                "the infobase is busy: the dump needs it exclusively and other sessions work with it",
            );
            for s in &sessions {
                message.push_str("\n  ");
                message.push_str(&holder_line(s));
            }
            message.push_str(
                "\nend these sessions (the cluster console, rac session terminate) or wait for them, and run again; \
                 the server said: ",
            );
            message.push_str(&text);
            Fail {
                sessions,
                ..Fail::new(FailKind::InfobaseBusy, message)
            }
        }
        DumpError::AccessDenied(text) => Fail::new(
            FailKind::AccessDenied,
            format!("the dump needs the right Администрирование of the infobase user: {text}"),
        ),
        DumpError::NotAuthenticated(text) => Fail::new(
            FailKind::LoginFailed,
            format!("the server took the seance for one without an infobase user: {text}"),
        ),
        DumpError::Server(text) => Fail::new(FailKind::Server, text),
        DumpError::Interrupted { bytes, source } => {
            let timed_out = matches!(&source, NativeError::Timeout(_))
                || matches!(&source, NativeError::Io(e)
                    if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock));
            let hint = match wait {
                Some(w) if timed_out && bytes == 0 => format!(
                    "; no answer within --dump-timeout {} s: the server may still be writing the DT, a larger \
                     infobase needs a longer wait (0: no limit)",
                    w.as_secs()
                ),
                _ => String::new(),
            };
            Fail {
                bytes: Some(bytes),
                ..Fail::new(
                    FailKind::Interrupted,
                    format!(
                        "the DT download broke off after {bytes} bytes: {source}{hint}; the unfinished file is \
                         removed"
                    ),
                )
            }
        }
        DumpError::Write(e) | DumpError::File { source: e, .. } => {
            Fail::new(FailKind::Output, format!("writing the DT: {e}"))
        }
        e @ (DumpError::NotDt { .. } | DumpError::Mismatch { .. }) => {
            Fail::new(FailKind::Connection, e.to_string())
        }
        DumpError::Native(e) => native_fail(e),
        e => Fail::new(FailKind::Output, e.to_string()),
    }
}

fn holder_line(s: &LockHolder) -> String {
    let fields = [
        ("computer", &s.computer),
        ("user", &s.user),
        ("session", &s.session),
        ("started", &s.started),
        ("application", &s.application),
    ];
    let parts: Vec<String> = fields
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k} {v}"))
        .collect();
    parts.join(", ")
}

fn fail_json(f: &Fail) -> serde_json::Value {
    let mut j = serde_json::Map::new();
    j.insert("result".into(), "fail".into());
    j.insert("kind".into(), f.kind.code().into());
    j.insert("error".into(), f.message.clone().into());
    if f.kind == FailKind::InfobaseBusy {
        let sessions = f
            .sessions
            .iter()
            .map(|s| {
                serde_json::json!({
                    "computer": s.computer,
                    "user": s.user,
                    "session": s.session,
                    "started": s.started,
                    "application": s.application,
                })
            })
            .collect();
        j.insert("sessions".into(), serde_json::Value::Array(sessions));
    }
    if let Some(bytes) = f.bytes {
        j.insert("bytes".into(), bytes.into());
    }
    serde_json::Value::Object(j)
}

fn report_lines(r: &DtReport) -> Vec<String> {
    vec![
        format!("dt {}", r.out.display()),
        format!(
            "build {}{}",
            r.build,
            if r.version_retry {
                " (connected again under the build of the server)"
            } else {
                ""
            }
        ),
        match &r.user {
            Some(u) => format!("login {u}"),
            None => "login with an empty name".to_string(),
        },
        format!("bytes {}", r.bytes),
        format!("chunks {}", r.chunks),
        format!("server wait {:.1} s", r.wait_seconds),
        format!("time {:.1} s", r.seconds),
        "RESULT OK".to_string(),
    ]
}

fn report_json(r: &DtReport) -> serde_json::Value {
    serde_json::json!({
        "result": "ok",
        "out": r.out.display().to_string(),
        "build": r.build,
        "version_retry": r.version_retry,
        "user": r.user,
        "bytes": r.bytes,
        "chunks": r.chunks,
        "wait_seconds": r.wait_seconds,
        "seconds": r.seconds,
    })
}
