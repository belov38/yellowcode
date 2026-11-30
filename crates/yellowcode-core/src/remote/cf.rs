use std::cell::RefCell;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use onec_client::NativeTarget;
use onec_client::native::NativeError;
use onec_client::native::binary::call::{Call, ValueReply};
use onec_client::native::designer::{self, Credentials, DesignerOptions, DesignerSession};
use onec_client::native::filehost::{
    FileHost, FileHostError, FileStat, ReadOptions, RemoteObjects, Table,
};

use super::outfile::{self, PersistError};
use super::{Login, native_options, password_of};
use crate::Result;
use crate::output::Out;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CfView {
    #[default]
    Main,
    Database,
}

impl CfView {
    fn name(self) -> &'static str {
        match self {
            CfView::Main => "main",
            CfView::Database => "db",
        }
    }

    fn rows(self) -> config_rows::View {
        match self {
            CfView::Main => config_rows::View::Main,
            CfView::Database => config_rows::View::Database,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CfRequest {
    pub login: Login,
    pub out: PathBuf,
    pub view: CfView,
    pub force: bool,
    pub read_block: Option<u64>,
    pub stdin_terminal: bool,
    pub storage: Option<config_rows::Storage>,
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
    TableNotFound,
    FileGone,
    MainRefused,
    InvalidRows,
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
            FailKind::TableNotFound => "table_not_found",
            FailKind::FileGone => "file_gone",
            FailKind::MainRefused => "main_refused",
            FailKind::InvalidRows => "invalid_rows",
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
}

impl Fail {
    fn new(kind: FailKind, message: impl Into<String>) -> Fail {
        Fail {
            kind,
            message: message.into(),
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
pub struct CfReport {
    pub out: PathBuf,
    pub view: CfView,
    pub build: String,
    pub version_retry: bool,
    pub user: Option<String>,
    pub config_files: usize,
    pub config_save_files: Option<usize>,
    pub entries: usize,
    pub bytes: u64,
    pub dynamic_update: Option<config_rows::dynamic_update::Summary>,
    pub block_order: config_rows::BlockOrder,
    pub storage: config_rows::Storage,
    pub storage_given: bool,
    pub storage_ver: u32,
    pub seconds: f64,
}

pub fn run(
    r: CfRequest,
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
                let j = serde_json::json!({
                    "result": "fail",
                    "kind": fail.kind.code(),
                    "error": fail.message,
                });
                let _ = writeln!(out, "{}", serde_json::to_string_pretty(&j)?);
            } else {
                let _ = writeln!(out, "RESULT FAIL kind={}", fail.kind.code());
            }
            Err(fail.into())
        }
    }
}

fn download(
    r: &CfRequest,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> std::result::Result<CfReport, Fail> {
    let login = &r.login;
    if !NativeTarget::is_native(&login.url) {
        return Err(Fail::new(
            FailKind::Usage,
            "remote cf reads the configuration over /S only: give Srvr=\"host[:port]\";Ref=\"base\"; or \
             tcp://host[:port]/base",
        ));
    }
    let target =
        NativeTarget::parse(&login.url).map_err(|e| Fail::new(FailKind::Usage, e.to_string()))?;
    let native = native_options(login).map_err(|e| Fail::new(FailKind::Usage, e.to_string()))?;
    let opt = match r.read_block {
        Some(b) => {
            ReadOptions::with_block(b).map_err(|e| Fail::new(FailKind::Usage, e.to_string()))?
        }
        None => ReadOptions::default(),
    };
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
        (Some(user), Some(password)) => Some(Credentials::new(user.clone(), password)),
        _ => None,
    };
    let mut temp = tempfile::Builder::new()
        .prefix(".yellowcode-")
        .suffix(".cf.part")
        .tempfile_in(outfile::parent(&r.out))
        .map_err(|e| output_error(&r.out, &e))?;
    let started = Instant::now();
    let session = DesignerSession::connect(
        target,
        DesignerOptions {
            native,
            login: credentials,
        },
    )
    .map_err(native_fail)?;
    let (build, version_retry, logged_in) = (
        session.version().to_string(),
        session.server_build().is_some(),
        session.logged_in(),
    );
    let session = RefCell::new(session);
    let written = {
        let mut sink = Counted {
            inner: BufWriter::new(temp.as_file_mut()),
            bytes: 0,
        };
        let written = write_cf(
            &session,
            r.view,
            r.storage.unwrap_or_default(),
            opt,
            &mut sink,
        );
        written.and_then(|w| {
            sink.flush().map_err(|e| output_error(&r.out, &e))?;
            Ok((w, sink.bytes))
        })
    };
    let closed = session.into_inner().close();
    let ((tables, written), bytes) = written?;
    if let Err(e) = closed {
        let _ = writeln!(err, "warning: ending the Designer session: {e}");
    }
    temp.as_file()
        .sync_all()
        .map_err(|e| output_error(&r.out, &e))?;
    let entries = v8cont::Container::open(temp.as_file())
        .map_err(|e| {
            Fail::new(
                FailKind::Output,
                format!("the CF written does not read back: {e}"),
            )
        })?
        .entries()
        .len();
    persist(temp, &r.out, r.force)?;
    Ok(CfReport {
        out: r.out.clone(),
        view: r.view,
        build,
        version_retry,
        user: logged_in.then(|| login.user.clone()).flatten(),
        config_files: tables.0,
        config_save_files: tables.1,
        entries,
        bytes,
        dynamic_update: written.dynamic_update,
        block_order: written.block_order,
        storage: written.storage,
        storage_given: r.storage.is_some(),
        storage_ver: written.storage_ver,
        seconds: started.elapsed().as_secs_f64(),
    })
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

type Counts = (usize, Option<usize>);

fn write_cf(
    session: &RefCell<DesignerSession>,
    view: CfView,
    storage: config_rows::Storage,
    opt: ReadOptions,
    out: &mut dyn Write,
) -> std::result::Result<(Counts, config_rows::Written), Fail> {
    let infobase = session.borrow().infobase();
    let (mut a, mut b) = (Shared(session), Shared(session));
    let mut config = FileHost::open(&mut a, infobase, Table::Config).map_err(host_fail)?;
    let config_files = config.list().map_err(host_fail)?;
    let (save, save_files) = match view {
        CfView::Main => {
            let mut host =
                FileHost::open(&mut b, infobase, Table::ConfigSave).map_err(host_fail)?;
            let files = host.list().map_err(host_fail)?;
            (Some(host), files)
        }
        CfView::Database => (None, Vec::new()),
    };
    let (config_rows, save_rows) = (rows(&config_files), rows(&save_files));
    let counts = (
        config_files.len(),
        save.is_some().then_some(save_files.len()),
    );
    let mut source = Source {
        config,
        config_files,
        save,
        save_files,
        opt,
        error: None,
    };
    let written = config_rows::write_cf(
        config_rows::Tables {
            config: &config_rows,
            config_save: &save_rows,
        },
        view.rows(),
        storage,
        &mut source,
        out,
    );
    let Source {
        config,
        save,
        error,
        ..
    } = source;
    let written = match (written, error) {
        (Ok(written), _) => written,
        (Err(_), Some(e)) => return Err(host_fail(e)),
        (Err(e), None) => return Err(rows_fail(e)),
    };
    if let Some(save) = save {
        save.close().map_err(host_fail)?;
    }
    config.close().map_err(host_fail)?;
    Ok((counts, written))
}

pub(super) fn rows(files: &[FileStat]) -> Vec<config_rows::Row> {
    files
        .iter()
        .map(|f| config_rows::Row {
            name: f.name.clone(),
            creation: config_rows::V8Time(f.created),
            modified: config_rows::V8Time(f.modified),
            size: f.size,
            parts: 1,
        })
        .collect()
}

pub(super) struct Shared<'s>(pub(super) &'s RefCell<DesignerSession>);

impl RemoteObjects for Shared<'_> {
    fn call(
        &mut self,
        object: brace::Guid,
        call: Call,
    ) -> std::result::Result<ValueReply, NativeError> {
        self.0.borrow_mut().call(object, call)
    }

    fn bind(&mut self, object: brace::Guid, iface: &str) -> std::result::Result<u32, NativeError> {
        self.0.borrow_mut().bind(object, iface)
    }

    fn release(&mut self, object: brace::Guid) -> std::result::Result<(), NativeError> {
        self.0.borrow_mut().release(object)
    }
}

struct Source<'h, 's> {
    config: FileHost<'h, Shared<'s>>,
    config_files: Vec<FileStat>,
    save: Option<FileHost<'h, Shared<'s>>>,
    save_files: Vec<FileStat>,
    opt: ReadOptions,
    error: Option<FileHostError>,
}

impl config_rows::RowSource for Source<'_, '_> {
    fn write_row(
        &mut self,
        table: config_rows::Table,
        index: usize,
        out: &mut dyn Write,
    ) -> v8cont::Result<()> {
        let (host, files) = match table {
            config_rows::Table::Config => (Some(&mut self.config), &self.config_files),
            config_rows::Table::ConfigSave => (self.save.as_mut(), &self.save_files),
        };
        let (Some(host), Some(file)) = (host, files.get(index)) else {
            return Err(v8cont::Error::LayoutMismatch(
                "configuration row index".into(),
            ));
        };
        match host.read_to(file, out, self.opt) {
            Ok(_) => Ok(()),
            Err(e) => {
                let text = e.to_string();
                self.error.get_or_insert(e);
                Err(v8cont::Error::Io(io::Error::other(text)))
            }
        }
    }
}

pub(super) struct Counted<W: Write> {
    pub(super) inner: W,
    pub(super) bytes: u64,
}

impl<W: Write> Write for Counted<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(super) fn native_fail(e: NativeError) -> Fail {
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
        NativeError::LoginFailed(_) => {
            format!("{e}; check --user and the password")
        }
        _ => e.to_string(),
    };
    Fail::new(kind, message)
}

pub(super) fn host_fail(e: FileHostError) -> Fail {
    if let FileHostError::FileGone { message, .. } | FileHostError::Server { message, .. } = &e
        && let Some(kind) = refusal_kind(message)
    {
        return Fail::new(kind, e.to_string());
    }
    match e {
        FileHostError::TableNotFound { table, message } => match designer::kind_of(message) {
            NativeError::AccessDenied(text) => Fail::new(
                FailKind::AccessDenied,
                format!("the server refused table {table} to this user: {text}"),
            ),
            NativeError::LoginFailed(text) => Fail::new(
                FailKind::LoginFailed,
                format!("the server refused table {table}: {text}"),
            ),
            other => Fail::new(
                FailKind::TableNotFound,
                format!(
                    "table {table} not found on the server or not available: {}",
                    refusal_text(other)
                ),
            ),
        },
        e @ (FileHostError::FileGone { .. } | FileHostError::SizeMismatch { .. }) => Fail::new(
            FailKind::FileGone,
            format!("{e}; the configuration may be changing: run again"),
        ),
        FileHostError::Write { .. } => Fail::new(FailKind::Output, e.to_string()),
        FileHostError::UnknownTable(_) | FileHostError::BadBlock(_) => {
            Fail::new(FailKind::Usage, e.to_string())
        }
        FileHostError::Server { .. } => Fail::new(FailKind::Server, e.to_string()),
        FileHostError::Native { .. } | FileHostError::ConnectionLost { .. } => {
            Fail::new(FailKind::Connection, e.to_string())
        }
    }
}

pub(super) fn refusal_kind(text: &str) -> Option<FailKind> {
    match designer::kind_of(text.to_string()) {
        NativeError::AccessDenied(_) => Some(FailKind::AccessDenied),
        NativeError::LoginFailed(_) => Some(FailKind::LoginFailed),
        _ => None,
    }
}

fn refusal_text(e: NativeError) -> String {
    match e {
        NativeError::Server(text) | NativeError::InfobaseNotFound(text) => text,
        e => e.to_string(),
    }
}

fn rows_fail(e: config_rows::Error) -> Fail {
    match &e {
        config_rows::Error::Main { refusal, .. } => Fail::new(
            FailKind::MainRefused,
            format!(
                "{e}. {} The database configuration of this base is available: --view db",
                main_refusal_text(*refusal)
            ),
        ),
        config_rows::Error::Io(_) | config_rows::Error::Container(v8cont::Error::Io(_)) => {
            Fail::new(FailKind::Output, e.to_string())
        }
        _ => Fail::new(FailKind::InvalidRows, e.to_string()),
    }
}

fn main_refusal_text(refusal: config_rows::MainRefusal) -> &'static str {
    match refusal {
        config_rows::MainRefusal::DynamicUpdate => {
            "ConfigSave holds the files of a dynamic update; how the platform lays them over the database \
             configuration is not verified yet."
        }
        config_rows::MainRefusal::DeletedList => {
            "The list of deleted objects in ConfigSave does not read as the verified lists do."
        }
        config_rows::MainRefusal::DeletedMissing => {
            "The list of deleted objects in ConfigSave names a file the database configuration does not have, or \
             one that ConfigSave itself has."
        }
        config_rows::MainRefusal::DeletedAfterDynamicUpdate => {
            "ConfigSave deletes an object that is still in the configuration once the leftovers of a dynamic \
             update are applied; that combination is not verified yet."
        }
    }
}

fn report_lines(r: &CfReport) -> Vec<String> {
    let mut lines = vec![
        format!("cf {}", r.out.display()),
        format!(
            "view {} ({})",
            r.view.name(),
            match r.view {
                CfView::Main => "main configuration, /DumpCfg",
                CfView::Database => "database configuration, /DumpDBCfg",
            }
        ),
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
            None => "login none (anonymous session)".to_string(),
        },
        match r.config_save_files {
            Some(n) => format!("files Config {}, ConfigSave {n}", r.config_files),
            None => format!("files Config {}", r.config_files),
        },
        format!("entries {}", r.entries),
        format!("bytes {}", r.bytes),
    ];
    if let Some(d) = &r.dynamic_update {
        lines.push(format!(
            "dynamic update applied: generations {}, replaced {}, added {}, deleted {}",
            d.generations, d.replaced, d.added, d.deleted
        ));
    }
    lines.push(format!(
        "storage {} ({}), storage_ver {}",
        storage_name(r.storage),
        if r.storage_given {
            "--storage"
        } else {
            "default; give --storage file for a file infobase of ibsrv"
        },
        r.storage_ver
    ));
    if r.block_order == config_rows::BlockOrder::Approximate {
        lines.push(
            "block order approximate: a ConfigSave name is outside lower-case ASCII, its files are placed by name \
             (the entries and their bytes are those of the dump)"
                .to_string(),
        );
    }
    lines.push(format!("time {:.1} s", r.seconds));
    lines.push("RESULT OK".to_string());
    lines
}

fn report_json(r: &CfReport) -> serde_json::Value {
    serde_json::json!({
        "result": "ok",
        "out": r.out.display().to_string(),
        "view": r.view.name(),
        "build": r.build,
        "version_retry": r.version_retry,
        "logged_in": r.user.is_some(),
        "user": r.user,
        "files": {
            "config": r.config_files,
            "config_save": r.config_save_files,
        },
        "entries": r.entries,
        "bytes": r.bytes,
        "dynamic_update": r.dynamic_update.as_ref().map(|d| serde_json::json!({
            "generations": d.generations,
            "replaced": d.replaced,
            "added": d.added,
            "deleted": d.deleted,
        })),
        "block_order": block_order_name(r.block_order),
        "storage": storage_name(r.storage),
        "storage_source": if r.storage_given { "flag" } else { "default" },
        "storage_ver": r.storage_ver,
        "seconds": r.seconds,
    })
}

fn storage_name(storage: config_rows::Storage) -> &'static str {
    match storage {
        config_rows::Storage::Dbms => "dbms",
        config_rows::Storage::File => "file",
    }
}

fn block_order_name(order: config_rows::BlockOrder) -> &'static str {
    match order {
        config_rows::BlockOrder::Names => "names",
        config_rows::BlockOrder::Platform => "platform",
        config_rows::BlockOrder::Approximate => "approximate",
    }
}
