use std::cell::RefCell;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

use config_rows::ext_root::{self, AppliedVersion};
use config_rows::extensions::{self, Extension};
use config_rows::{CasRowSource, CasTable, CasTables, CfeError, CfeView};
use onec_client::NativeOptions;
use onec_client::NativeTarget;
use onec_client::native::NativeError;
use onec_client::native::designer::{Credentials, DesignerOptions, DesignerSession};
use onec_client::native::extinfo::{self, ExtInfoError, ExtensionsInfoRow};
use onec_client::native::filehost::{FileHost, FileHostError, FileStat, ReadOptions, Table};

use super::cf::{self, Counted, Shared, host_fail, native_fail, refusal_kind, rows};
use super::outfile::{self, PersistError};
use super::{Login, native_options, password_of};
use crate::Result;
use crate::output::Out;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CfeVersion {
    #[default]
    Applied,
    Saved,
}

impl CfeVersion {
    fn name(self) -> &'static str {
        match self {
            CfeVersion::Applied => "applied",
            CfeVersion::Saved => "saved",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExtensionsRequest {
    pub login: Login,
    pub stdin_terminal: bool,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct CfeRequest {
    pub login: Login,
    pub name: String,
    pub out: PathBuf,
    pub view: CfeVersion,
    pub force: bool,
    pub read_block: Option<u64>,
    pub stdin_terminal: bool,
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    Common(cf::FailKind),
    ExtensionNotFound,
    NoSavedVersion,
    NeverApplied,
    Refused,
}

impl FailKind {
    pub fn code(self) -> &'static str {
        match self {
            FailKind::Common(k) => k.code(),
            FailKind::ExtensionNotFound => "extension_not_found",
            FailKind::NoSavedVersion => "no_saved_version",
            FailKind::NeverApplied => "never_applied",
            FailKind::Refused => "refused",
        }
    }
}

#[derive(Debug)]
pub struct Fail {
    pub kind: FailKind,
    pub message: String,
    pub names: Option<Vec<String>>,
}

impl Fail {
    fn new(kind: FailKind, message: impl Into<String>) -> Fail {
        Fail {
            kind,
            message: message.into(),
            names: None,
        }
    }

    fn common(kind: cf::FailKind, message: impl Into<String>) -> Fail {
        Fail::new(FailKind::Common(kind), message)
    }
}

impl From<cf::Fail> for Fail {
    fn from(f: cf::Fail) -> Fail {
        Fail::common(f.kind, f.message)
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Fail {}

#[derive(Debug, Clone, PartialEq)]
pub struct Connected {
    pub build: String,
    pub version_retry: bool,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionsReport {
    pub connected: Connected,
    pub extensions: Vec<Listed>,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub extension: Extension,
    pub saved_partial: bool,
    pub version: AppliedVersion,
}

fn saved_partial(ext: &Extension, config_cas_save: &[config_rows::Row]) -> bool {
    let prefix = format!("{}__", ext.id);
    !ext.pending
        && config_cas_save.iter().any(|r| {
            r.name
                .get(..prefix.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(&prefix))
        })
}

#[derive(Debug, Clone, PartialEq)]
pub struct CfeReport {
    pub out: PathBuf,
    pub view: CfeVersion,
    pub connected: Connected,
    pub name: String,
    pub generation: Option<[u8; 20]>,
    pub config_cas_files: usize,
    pub config_cas_save_files: Option<usize>,
    pub entries: usize,
    pub bytes: u64,
    pub seconds: f64,
}

pub fn run_extensions(
    r: ExtensionsRequest,
    out: &mut Out,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32> {
    let json = r.json;
    match list(&r, err, input) {
        Ok(report) => {
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&extensions_json(&report))?
                )?;
            } else {
                for line in extensions_lines(&report) {
                    writeln!(out, "{line}")?;
                }
                for l in &report.extensions {
                    if let AppliedVersion::Unreadable(why) = &l.version {
                        writeln!(
                            err,
                            "warning: extension {}: version: {why}",
                            l.extension.name
                        )?;
                    }
                }
            }
            Ok(0)
        }
        Err(fail) => fail_out(fail, json, out),
    }
}

pub fn run_cfe(
    r: CfeRequest,
    out: &mut Out,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32> {
    let json = r.json;
    match download(&r, err, input) {
        Ok(report) => {
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&cfe_json(&report))?)?;
            } else {
                for line in cfe_lines(&report) {
                    writeln!(out, "{line}")?;
                }
            }
            Ok(0)
        }
        Err(fail) => fail_out(fail, json, out),
    }
}

fn fail_out(fail: Fail, json: bool, out: &mut Out) -> Result<i32> {
    if json {
        let mut j = serde_json::json!({
            "result": "fail",
            "kind": fail.kind.code(),
            "error": fail.message,
        });
        if let (Some(names), Some(o)) = (&fail.names, j.as_object_mut()) {
            o.insert("names".into(), serde_json::json!(names));
        }
        let _ = writeln!(out, "{}", serde_json::to_string_pretty(&j)?);
    } else {
        let _ = writeln!(out, "RESULT FAIL kind={}", fail.kind.code());
    }
    Err(fail.into())
}

fn target(
    login: &Login,
    command: &str,
) -> std::result::Result<(NativeTarget, NativeOptions), Fail> {
    if !NativeTarget::is_native(&login.url) {
        return Err(Fail::common(
            cf::FailKind::Usage,
            format!(
                "remote {command} reads the extensions over /S only: give Srvr=\"host[:port]\";Ref=\"base\"; or \
                 tcp://host[:port]/base"
            ),
        ));
    }
    let target = NativeTarget::parse(&login.url)
        .map_err(|e| Fail::common(cf::FailKind::Usage, e.to_string()))?;
    let native =
        native_options(login).map_err(|e| Fail::common(cf::FailKind::Usage, e.to_string()))?;
    Ok((target, native))
}

fn credentials(
    login: &Login,
    stdin_terminal: bool,
    input: &mut dyn BufRead,
) -> std::result::Result<Credentials, Fail> {
    if login.user.is_some() && login.password == super::Password::Stdin && stdin_terminal {
        return Err(Fail::common(
            cf::FailKind::Password,
            "the password of --user is not read from a terminal: give --password-env VAR, or pipe the password \
             into stdin",
        ));
    }
    let password = password_of(login, |v| std::env::var(v), input)
        .map_err(|e| Fail::common(cf::FailKind::Password, e.to_string()))?;
    Ok(match (&login.user, password) {
        (Some(user), Some(password)) => Credentials::new(user.clone(), password),
        _ => Credentials::anonymous(),
    })
}

const NEED_USER: &str = "the server gives the extensions only to an infobase user: give --user";

fn connect(
    target: NativeTarget,
    native: NativeOptions,
    login: Credentials,
) -> std::result::Result<(DesignerSession, Connected), Fail> {
    let anonymous = login.user().is_empty();
    let user = login.user().to_string();
    let session = DesignerSession::connect(
        target,
        DesignerOptions {
            native,
            login: Some(login),
        },
    )
    .map_err(|e| match e {
        NativeError::LoginFailed(_) if anonymous => {
            Fail::common(cf::FailKind::LoginFailed, format!("{e}; {NEED_USER}"))
        }
        e => native_fail(e).into(),
    })?;
    let connected = Connected {
        build: session.version().to_string(),
        version_retry: session.server_build().is_some(),
        user,
    };
    Ok((session, connected))
}

fn extinfo_fail(e: ExtInfoError, anonymous: bool) -> Fail {
    let text = e.to_string();
    match e {
        ExtInfoError::Server { message, .. } => match refusal_kind(&message) {
            Some(cf::FailKind::LoginFailed) if anonymous => {
                Fail::common(cf::FailKind::LoginFailed, format!("{text}; {NEED_USER}"))
            }
            Some(kind) => Fail::common(kind, text),
            None => Fail::common(cf::FailKind::Server, text),
        },
        ExtInfoError::NoDatabase
        | ExtInfoError::UnknownDatabase { .. }
        | ExtInfoError::NoTable { .. } => Fail::common(cf::FailKind::Server, text),
        ExtInfoError::Rows(_) => Fail::common(cf::FailKind::InvalidRows, text),
        ExtInfoError::Native { source, .. } => Fail::common(native_fail(source).kind, text),
    }
}

fn info_rows(
    session: &RefCell<DesignerSession>,
    anonymous: bool,
) -> std::result::Result<Vec<ExtensionsInfoRow>, Fail> {
    let mut s = session.borrow_mut();
    let (infobase, build) = (s.infobase(), s.version().to_string());
    extinfo::extensions_info(&mut *s, infobase, &build).map_err(|e| extinfo_fail(e, anonymous))
}

fn extension(
    row: &ExtensionsInfoRow,
    config_cas_save: &[config_rows::Row],
) -> std::result::Result<Extension, Fail> {
    let raw = config_rows::ExtensionsInfoRow {
        id: row.id,
        order: row.order,
        name: row.name.clone(),
        purpose: row.purpose,
        scope: row.scope,
        zipped_info: row.zipped_info.clone(),
    };
    extensions::extension(&raw, config_cas_save).map_err(|e| {
        Fail::common(
            cf::FailKind::InvalidRows,
            format!("extension {}: {e}", row.name),
        )
    })
}

fn listing(
    session: &RefCell<DesignerSession>,
    table: Table,
) -> std::result::Result<Vec<FileStat>, Fail> {
    let infobase = session.borrow().infobase();
    let mut remote = Shared(session);
    let mut host = FileHost::open(&mut remote, infobase, table).map_err(host_fail)?;
    let files = host.list().map_err(host_fail)?;
    host.close().map_err(host_fail)?;
    Ok(files)
}

fn finish<T>(
    session: RefCell<DesignerSession>,
    result: std::result::Result<T, Fail>,
    err: &mut dyn Write,
) -> std::result::Result<T, Fail> {
    let closed = session.into_inner().close();
    let value = result?;
    if let Err(e) = closed {
        let _ = writeln!(err, "warning: ending the Designer session: {e}");
    }
    Ok(value)
}

fn list(
    r: &ExtensionsRequest,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> std::result::Result<ExtensionsReport, Fail> {
    let (target, native) = target(&r.login, "extensions")?;
    let login = credentials(&r.login, r.stdin_terminal, input)?;
    let started = Instant::now();
    let (session, connected) = connect(target, native, login)?;
    let anonymous = connected.user.is_empty();
    let session = RefCell::new(session);
    let result = (|| {
        let info = info_rows(&session, anonymous)?;
        let save = rows(&listing(&session, Table::ConfigCasSave)?);
        let listed = info
            .iter()
            .map(|row| extension(row, &save))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let versions = versions(&session, &listed)?;
        let mut list: Vec<Listed> = listed
            .into_iter()
            .zip(versions)
            .map(|(extension, version)| Listed {
                saved_partial: saved_partial(&extension, &save),
                extension,
                version,
            })
            .collect();
        list.sort_by_key(|l| l.extension.order);
        Ok(list)
    })();
    let extensions = finish(session, result, err)?;
    Ok(ExtensionsReport {
        connected,
        extensions,
        seconds: started.elapsed().as_secs_f64(),
    })
}

fn versions(
    session: &RefCell<DesignerSession>,
    list: &[Extension],
) -> std::result::Result<Vec<AppliedVersion>, Fail> {
    if list.iter().all(|e| e.generation.is_none()) {
        return Ok(vec![AppliedVersion::NeverApplied; list.len()]);
    }
    let infobase = session.borrow().infobase();
    let mut remote = Shared(session);
    let mut cas = FileHost::open(&mut remote, infobase, Table::ConfigCas).map_err(host_fail)?;
    let cas_files = cas.list().map_err(host_fail)?;
    let cas_rows = rows(&cas_files);
    let mut source = Source {
        cas,
        cas_files,
        save: None,
        save_files: Vec::new(),
        opt: ReadOptions::default(),
        error: None,
    };
    let mut versions = Vec::with_capacity(list.len());
    for ext in list {
        match ext_root::applied_version(&cas_rows, ext, &mut source) {
            Ok(v) => versions.push(v),
            Err(e) => {
                return Err(match source.error.take() {
                    Some(read) => host_fail(read).into(),
                    None => Fail::common(
                        cf::FailKind::InvalidRows,
                        format!("extension {}: the version: {e}", ext.name),
                    ),
                });
            }
        }
    }
    source.cas.close().map_err(host_fail)?;
    Ok(versions)
}

fn find<'a>(
    info: &'a [ExtensionsInfoRow],
    name: &str,
) -> std::result::Result<&'a ExtensionsInfoRow, Fail> {
    let want = name.to_lowercase();
    info.iter()
        .find(|r| r.name.to_lowercase() == want)
        .ok_or_else(|| {
            let mut names: Vec<String> = info.iter().map(|r| r.name.clone()).collect();
            names.sort();
            let there = if names.is_empty() {
                "the base has no extensions".to_string()
            } else {
                format!("the extensions: {}", names.join(", "))
            };
            Fail {
                kind: FailKind::ExtensionNotFound,
                message: format!("no extension {name} on the server; {there}"),
                names: Some(names),
            }
        })
}

fn download(
    r: &CfeRequest,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> std::result::Result<CfeReport, Fail> {
    let (target, native) = target(&r.login, "cfe")?;
    let opt = match r.read_block {
        Some(b) => ReadOptions::with_block(b)
            .map_err(|e| Fail::common(cf::FailKind::Usage, e.to_string()))?,
        None => ReadOptions::default(),
    };
    if !r.force && std::fs::symlink_metadata(&r.out).is_ok() {
        return Err(Fail::common(
            cf::FailKind::OutputExists,
            outfile::exists_error(&r.out),
        ));
    }
    let login = credentials(&r.login, r.stdin_terminal, input)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".yellowcode-")
        .suffix(".cfe.part")
        .tempfile_in(outfile::parent(&r.out))
        .map_err(|e| output_error(&r.out, &e))?;
    let started = Instant::now();
    let (session, connected) = connect(target, native, login)?;
    let anonymous = connected.user.is_empty();
    let session = RefCell::new(session);
    let result = (|| {
        let info = info_rows(&session, anonymous)?;
        let row = find(&info, &r.name)?;
        let save_files = match r.view {
            CfeVersion::Saved => Some(listing(&session, Table::ConfigCasSave)?),
            CfeVersion::Applied => None,
        };
        let save_rows = rows(save_files.as_deref().unwrap_or_default());
        let ext = extension(row, &save_rows)?;
        match r.view {
            CfeVersion::Applied if ext.generation.is_none() => {
                return Err(Fail::new(
                    FailKind::NeverApplied,
                    format!(
                        "extension {} was never applied: ConfigCAS has no generation of it. Its saved version: \
                         --view saved",
                        ext.name
                    ),
                ));
            }
            CfeVersion::Saved if !ext.pending && !saved_partial(&ext, &save_rows) => {
                return Err(Fail::new(
                    FailKind::NoSavedVersion,
                    format!(
                        "extension {} has no saved, not applied version in ConfigCASSave. The applied one: \
                         --view applied",
                        ext.name
                    ),
                ));
            }
            _ => {}
        }
        let mut sink = Counted {
            inner: BufWriter::new(temp.as_file_mut()),
            bytes: 0,
        };
        let (summary, cas_files) = write_cfe(
            &session,
            &ext,
            r.view,
            save_files.unwrap_or_default(),
            opt,
            &mut sink,
        )?;
        sink.flush().map_err(|e| output_error(&r.out, &e))?;
        Ok((ext, summary, cas_files, sink.bytes))
    })();
    let (ext, summary, (cas_files, save_count), bytes) = finish(session, result, err)?;
    temp.as_file()
        .sync_all()
        .map_err(|e| output_error(&r.out, &e))?;
    let entries = v8cont::Container::open(temp.as_file())
        .map_err(|e| {
            Fail::common(
                cf::FailKind::Output,
                format!("the CFE written does not read back: {e}"),
            )
        })?
        .entries()
        .len();
    debug_assert_eq!(entries, summary.entries);
    persist(temp, &r.out, r.force)?;
    Ok(CfeReport {
        out: r.out.clone(),
        view: r.view,
        connected,
        name: ext.name,
        generation: ext.generation,
        config_cas_files: cas_files,
        config_cas_save_files: save_count,
        entries,
        bytes,
        seconds: started.elapsed().as_secs_f64(),
    })
}

fn persist(
    temp: tempfile::NamedTempFile,
    out: &std::path::Path,
    force: bool,
) -> std::result::Result<(), Fail> {
    outfile::persist(temp, out, force).map_err(|e| match e {
        PersistError::Exists => {
            Fail::common(cf::FailKind::OutputExists, outfile::exists_error(out))
        }
        PersistError::Io(e) => output_error(out, &e),
    })
}

fn output_error(out: &std::path::Path, e: &io::Error) -> Fail {
    Fail::common(cf::FailKind::Output, outfile::write_error(out, e))
}

type Counts = (usize, Option<usize>);

fn write_cfe(
    session: &RefCell<DesignerSession>,
    ext: &Extension,
    view: CfeVersion,
    save_files: Vec<FileStat>,
    opt: ReadOptions,
    out: &mut dyn Write,
) -> std::result::Result<(config_rows::cfe::CfeSummary, Counts), Fail> {
    let infobase = session.borrow().infobase();
    let (mut a, mut b) = (Shared(session), Shared(session));
    let mut cas = FileHost::open(&mut a, infobase, Table::ConfigCas).map_err(host_fail)?;
    let cas_files = cas.list().map_err(host_fail)?;
    let save = match view {
        CfeVersion::Saved => {
            Some(FileHost::open(&mut b, infobase, Table::ConfigCasSave).map_err(host_fail)?)
        }
        CfeVersion::Applied => None,
    };
    let (cas_rows, save_rows) = (rows(&cas_files), rows(&save_files));
    let counts = (cas_files.len(), save.is_some().then_some(save_files.len()));
    let mut source = Source {
        cas,
        cas_files,
        save,
        save_files,
        opt,
        error: None,
    };
    let written = config_rows::write_cfe(
        CasTables {
            config_cas: &cas_rows,
            config_cas_save: &save_rows,
        },
        ext,
        match view {
            CfeVersion::Applied => CfeView::Database,
            CfeVersion::Saved => CfeView::Main,
        },
        &mut source,
        out,
    );
    let Source {
        cas, save, error, ..
    } = source;
    let summary = match (written, error) {
        (Ok(summary), _) => summary,
        (Err(_), Some(e)) => return Err(host_fail(e).into()),
        (Err(e), None) => return Err(cfe_fail(e, &ext.name)),
    };
    if let Some(save) = save {
        save.close().map_err(host_fail)?;
    }
    cas.close().map_err(host_fail)?;
    Ok((summary, counts))
}

struct Source<'h, 's> {
    cas: FileHost<'h, Shared<'s>>,
    cas_files: Vec<FileStat>,
    save: Option<FileHost<'h, Shared<'s>>>,
    save_files: Vec<FileStat>,
    opt: ReadOptions,
    error: Option<FileHostError>,
}

impl CasRowSource for Source<'_, '_> {
    fn write_row(
        &mut self,
        table: CasTable,
        index: usize,
        out: &mut dyn Write,
    ) -> v8cont::Result<()> {
        let (host, files) = match table {
            CasTable::ConfigCas => (Some(&mut self.cas), &self.cas_files),
            CasTable::ConfigCasSave => (self.save.as_mut(), &self.save_files),
        };
        let (Some(host), Some(file)) = (host, files.get(index)) else {
            return Err(v8cont::Error::LayoutMismatch("extension row index".into()));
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

fn cfe_fail(e: CfeError, name: &str) -> Fail {
    let text = format!("extension {name}: {e}");
    match e {
        CfeError::NoVersion => Fail::new(FailKind::NeverApplied, text),
        CfeError::NoManifest | CfeError::MissingEntries(_) => Fail::common(
            cf::FailKind::InvalidRows,
            format!("{text}; the extension may be changing: run again"),
        ),
        CfeError::PartialSave(_)
        | CfeError::ManifestTooLong
        | CfeError::Manifest(_)
        | CfeError::Order(_)
        | CfeError::TooLarge => Fail::new(
            FailKind::Refused,
            format!("{text}: a form of the extension not verified yet"),
        ),
        CfeError::Io(_) | CfeError::Container(v8cont::Error::Io(_)) => {
            Fail::common(cf::FailKind::Output, text)
        }
        CfeError::Container(_) => Fail::common(cf::FailKind::InvalidRows, text),
    }
}

fn purpose(code: i64) -> String {
    match code {
        0 => "patch".into(),
        1 => "customization".into(),
        2 => "add-on".into(),
        n => n.to_string(),
    }
}

fn scope(code: i64) -> String {
    match code {
        1 => "infobase".into(),
        2 => "data-separation".into(),
        n => n.to_string(),
    }
}

fn hex(g: &Option<[u8; 20]>) -> Option<String> {
    g.map(|h| h.iter().map(|b| format!("{b:02x}")).collect())
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

fn quoted(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn connected_lines(c: &Connected) -> [String; 2] {
    [
        format!(
            "build {}{}",
            c.build,
            if c.version_retry {
                " (connected again under the build of the server)"
            } else {
                ""
            }
        ),
        if c.user.is_empty() {
            "login empty name".to_string()
        } else {
            format!("login {}", c.user)
        },
    ]
}

fn extensions_lines(r: &ExtensionsReport) -> Vec<String> {
    let mut lines: Vec<String> = connected_lines(&r.connected).into();
    for l in &r.extensions {
        let e = &l.extension;
        let mut line = format!(
            "extension {} purpose={} scope={} active={} generation={} saved={}",
            e.name,
            purpose(e.purpose),
            scope(e.scope),
            yes(e.active),
            hex(&e.generation).unwrap_or_else(|| "none".into()),
            if l.saved_partial {
                "partial"
            } else {
                yes(e.pending)
            },
        );
        match (l.version.value(), l.version.note()) {
            (Some(v), _) => line.push_str(&format!(" version={}", quoted(v))),
            (None, note) => line.push_str(&format!(" version=none({})", note.unwrap_or_default())),
        }
        for (lang, text) in &e.synonym {
            line.push_str(&format!(" synonym.{lang}={}", quoted(text)));
        }
        lines.push(line);
    }
    lines.push(format!("extensions {}", r.extensions.len()));
    lines.push(format!("time {:.1} s", r.seconds));
    lines.push("RESULT OK".to_string());
    lines
}

fn connected_json(c: &Connected) -> serde_json::Value {
    serde_json::json!({
        "build": c.build,
        "version_retry": c.version_retry,
        "user": c.user,
    })
}

fn extensions_json(r: &ExtensionsReport) -> serde_json::Value {
    let list: Vec<serde_json::Value> = r
        .extensions
        .iter()
        .map(|l| {
            let e = &l.extension;
            serde_json::json!({
                "name": e.name,
                "id": e.id.to_string(),
                "order": e.order,
                "synonym": e.synonym.iter().map(|(language, text)| serde_json::json!({
                    "language": language,
                    "text": text,
                })).collect::<Vec<_>>(),
                "purpose": purpose(e.purpose),
                "scope": scope(e.scope),
                "active": e.active,
                "safe_mode": e.safe_mode,
                "security_profile": e.security_profile,
                "unsafe_action_warnings": e.unsafe_action_warnings,
                "generation": hex(&e.generation),
                "saved": e.pending,
                "saved_partial": l.saved_partial,
                "version": l.version.value(),
                "version_note": l.version.note(),
                "version_error": match &l.version {
                    AppliedVersion::Unreadable(why) => Some(why.as_str()),
                    _ => None,
                },
            })
        })
        .collect();
    serde_json::json!({
        "result": "ok",
        "session": connected_json(&r.connected),
        "extensions": list,
        "seconds": r.seconds,
    })
}

fn cfe_lines(r: &CfeReport) -> Vec<String> {
    let mut lines = vec![
        format!("cfe {}", r.out.display()),
        format!("extension {}", r.name),
        format!(
            "view {} ({})",
            r.view.name(),
            match r.view {
                CfeVersion::Applied => "the applied generation, /DumpCfg -Extension",
                CfeVersion::Saved => "the saved version, not applied",
            }
        ),
        format!(
            "generation {}",
            hex(&r.generation).unwrap_or_else(|| "none".into())
        ),
    ];
    lines.extend(connected_lines(&r.connected));
    lines.push(match r.config_cas_save_files {
        Some(n) => format!("files ConfigCAS {}, ConfigCASSave {n}", r.config_cas_files),
        None => format!("files ConfigCAS {}", r.config_cas_files),
    });
    lines.push(format!("entries {}", r.entries));
    lines.push(format!("bytes {}", r.bytes));
    lines.push(format!("time {:.1} s", r.seconds));
    lines.push("RESULT OK".to_string());
    lines
}

fn cfe_json(r: &CfeReport) -> serde_json::Value {
    serde_json::json!({
        "result": "ok",
        "out": r.out.display().to_string(),
        "extension": r.name,
        "view": r.view.name(),
        "generation": hex(&r.generation),
        "session": connected_json(&r.connected),
        "files": {
            "config_cas": r.config_cas_files,
            "config_cas_save": r.config_cas_save_files,
        },
        "entries": r.entries,
        "bytes": r.bytes,
        "seconds": r.seconds,
    })
}
