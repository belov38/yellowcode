use crate::reason::{self, Reason};
use crate::{
    Result,
    viewer::source::{self, SourceKind},
};
use infobase::{
    dump::{UsersLayout, write_dt},
    raw::RawIb,
};
use mdconf::EntrySource;
use std::{
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub mod external;
pub mod form_renderer;
pub mod survey;

#[derive(Debug)]
pub enum Step<'a> {
    Source(&'static str),
    Memory {
        mode: &'static str,
        budget: u64,
    },
    Begin(&'static str),
    End(&'static str),
    Progress(Progress<'a>),
    Note(&'a str),
    Restored {
        rows: u64,
        files: u64,
        tables: u64,
        users_dropped: u64,
        warnings: u64,
        reduced_indexes: u64,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Progress<'a> {
    pub phase: &'static str,
    pub source_read: u64,
    pub source_len: u64,
    pub table: &'a str,
    pub rows: u64,
    pub files: u64,
    pub written: u64,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
pub enum Format {
    Cf,
    Dt,
    #[cfg_attr(feature = "clap", value(name = "1cd"))]
    Infobase,
    Xml,
    Epf,
    Erf,
    Edt,
    Cfe,
}
#[derive(Clone, Copy)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
pub enum Layout {
    Users8,
    UsersSpr11,
}
pub struct Request {
    pub source: PathBuf,
    pub to: Format,
    pub output: PathBuf,
    pub users_layout: Option<Layout>,
    pub memory_limit: Option<String>,
    pub without_users: bool,
}

const CARRIED_AS_STORED: &str = "Строки конфигурации перенесены как хранятся; режим совместимости, блокировки данных и \
                                 разделение пользователей взяты из конфигурации до обновления";

const RAW_ONLY_CF: &str = "--raw applies only to DT to CF and 1CD to CF";

fn refuse(code: &'static str, message: impl Into<crate::Error>) -> crate::Error {
    reason::note(Reason::new(code));
    message.into()
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn file(output: &Path, write: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    let mut temp = tempfile::Builder::new()
        .prefix(".yellowcode-")
        .tempfile_in(parent(output))?;
    {
        let mut buffer = BufWriter::new(temp.as_file_mut());
        write(&mut buffer)?;
        buffer.flush()?;
    }
    temp.as_file().sync_all()?;
    temp.persist_noclobber(output).map_err(|error| {
        let tempfile::PersistError { error, file } = error;
        drop(file);
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            reason::note(Reason::new("user.output_exists"));
        }
        error
    })?;
    Ok(())
}

const RAW_CHUNK: usize = 1 << 20;

struct RawData<'a> {
    source: &'a dyn EntrySource,
    names: Vec<String>,
    lens: Vec<u64>,
    ranged: bool,
}
impl RawData<'_> {
    fn copy_ranges(&self, name: &str, len: u64, out: &mut dyn Write) -> Result<()> {
        let mut offset = 0u64;
        while offset < len {
            let chunk = self
                .source
                .stored_range_owned(name, offset, RAW_CHUNK)?
                .ok_or_else(|| {
                    refuse("convert.write", format!("CONFIG entry disappeared: {name}"))
                })?;
            if chunk.is_empty() {
                return Err(refuse(
                    "convert.write",
                    format!("CONFIG entry shorter than its size: {name}"),
                ));
            }
            out.write_all(&chunk)?;
            offset += u64::try_from(chunk.len())?;
        }
        Ok(())
    }
}
impl v8cont::DataSource for RawData<'_> {
    fn write_data(&mut self, index: usize, out: &mut dyn Write) -> v8cont::Result<()> {
        let (Some(name), Some(&len)) = (self.names.get(index), self.lens.get(index)) else {
            reason::note(Reason::new("convert.write"));
            return Err(v8cont::Error::LayoutMismatch("CONFIG entry index".into()));
        };
        if self.ranged {
            return self
                .copy_ranges(name, len, out)
                .map_err(|e| v8cont::Error::Io(std::io::Error::other(e)));
        }
        let bytes = self
            .source
            .stored_owned(name)
            .map_err(|e| v8cont::Error::Io(std::io::Error::other(e)))?
            .ok_or_else(|| {
                reason::note(Reason::new("convert.write"));
                v8cont::Error::LayoutMismatch(format!("CONFIG entry disappeared: {name}"))
            })?;
        out.write_all(&bytes)?;
        Ok(())
    }
}

struct ConfigRows<'a, 'b>(&'a mut RawData<'b>);
impl config_rows::RowSource for ConfigRows<'_, '_> {
    fn write_row(
        &mut self,
        table: config_rows::Table,
        index: usize,
        out: &mut dyn Write,
    ) -> v8cont::Result<()> {
        match table {
            config_rows::Table::Config => v8cont::DataSource::write_data(self.0, index, out),
            config_rows::Table::ConfigSave => Err(v8cont::Error::LayoutMismatch(
                "CONFIGSAVE is not read by a conversion".into(),
            )),
        }
    }
}

fn leftovers_bytes(rows: &[config_rows::Row]) -> u64 {
    let copied: std::collections::HashSet<String> = rows
        .iter()
        .filter_map(|row| {
            let (base, generation) = row.name.split_once("_dynupdate_")?;
            let suffix = generation.split_once('.').map(|(_, k)| k);
            Some(suffix.map_or_else(|| base.to_owned(), |k| format!("{base}.{k}")))
        })
        .collect();
    let (mut held, mut largest, mut names) = (0u64, 0u64, 0u64);
    for row in rows {
        let name = u64::try_from(row.name.len()).unwrap_or(u64::MAX);
        names = names.saturating_add(name.saturating_mul(8).saturating_add(512));
        if copied.contains(&row.name) {
            held = held.saturating_add(row.size);
            largest = largest.max(row.size);
        }
    }
    held.saturating_add(largest).saturating_add(names)
}

fn write_config(
    source: &Path,
    kind: SourceKind,
    memory: Option<&source::OpenMemory>,
    raw: bool,
    out: &mut dyn Write,
) -> Result<Option<config_rows::dynamic_update::Summary>> {
    let ranged = kind == SourceKind::Dt;
    let mut consume = |entries: &dyn EntrySource| {
        let list = entries.list_owned()?;
        let mut specs = Vec::new();
        let mut lens = Vec::new();
        for meta in list.iter() {
            let missing = || {
                refuse(
                    "convert.write",
                    format!("CONFIG missing entry: {}", meta.name),
                )
            };
            let len = if ranged {
                entries.stored_len(&meta.name)?.ok_or_else(missing)?
            } else {
                u64::try_from(entries.stored_owned(&meta.name)?.ok_or_else(missing)?.len())?
            };
            specs.push(v8cont::EntrySpec {
                name: meta.name.clone(),
                ctime: meta.ctime,
                mtime: meta.mtime,
                attrs: meta.attrs,
                data_len: Some(len),
            });
            lens.push(len);
        }
        if specs.is_empty() {
            return Err(refuse(
                "convert.write",
                "CONFIG has no configuration entries",
            ));
        }
        let mut data = RawData {
            source: entries,
            names: specs.iter().map(|s| s.name.clone()).collect(),
            lens,
            ranged,
        };
        let updated = !raw
            && specs
                .iter()
                .any(|s| s.name == config_rows::dynamic_update::MARKER_NAME);
        if !updated {
            v8cont::write_container(
                out,
                &specs,
                &mut data,
                &v8cont::WriteOptions::top_level(v8cont::Format::F16),
            )?;
            return Ok(None);
        }
        let rows: Vec<config_rows::Row> = specs
            .into_iter()
            .map(|spec| config_rows::Row {
                name: spec.name,
                creation: spec.ctime,
                modified: spec.mtime,
                size: spec.data_len.unwrap_or_default(),
                parts: usize::try_from(
                    spec.data_len
                        .unwrap_or_default()
                        .div_ceil(infobase::folder::PART_SIZE as u64)
                        .max(1),
                )
                .unwrap_or(usize::MAX),
            })
            .collect();
        let _held = memory
            .map(|memory| {
                memory
                    .ledger()
                    .try_reserve(memory_budget::Category::Metadata, leftovers_bytes(&rows))
            })
            .transpose()?;
        let storage = if kind == SourceKind::Infobase {
            config_rows::Storage::File
        } else {
            config_rows::Storage::Dbms
        };
        let written = config_rows::write_cf(
            config_rows::Tables {
                config: &rows,
                config_save: &[],
            },
            config_rows::View::Database,
            storage,
            &mut ConfigRows(&mut data),
            out,
        )
        .map_err(|error| refuse("convert.write", error))?;
        Ok(written.dynamic_update)
    };
    match (kind, memory) {
        (SourceKind::Infobase, _) => {
            let mut options = onecd::OpenOptions::read_only();
            options.locking = onecd::Locking::None;
            let base = RawIb::open_with(source, options)?;
            consume(&infobase::config::ConfigSource::read_stored(
                &base, "CONFIG",
            )?)
        }
        (SourceKind::Dt, Some(memory)) => source::with_stored_dt_entries(source, memory, consume),
        (_, Some(memory)) => source::with_config_entries_with_memory(source, memory, consume),
        (_, None) => source::with_config_entries(source, consume),
    }
}

pub fn interrupted(error: &crate::Error) -> Option<process_containment::interrupt::Kind> {
    error
        .downcast_ref::<external::Interrupted>()
        .map(|error| error.kind)
}

pub(super) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}

fn external_limits(budget: &memory_budget::MemoryBudget) {
    budget.set_limits(memory_budget::Limits::new(budget.snapshot().admission));
}

fn note_missing_source(source: &Path) {
    if matches!(std::fs::symlink_metadata(source), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        reason::note(Reason::new("user.file_not_found"));
    }
}

fn is_edt_project(path: &std::path::Path) -> bool {
    path.join("DT-INF").join("PROJECT.PMF").is_file()
}

fn run_write_edt(
    args: &Request,
    base_project: Option<String>,
    out: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<i32> {
    if args.users_layout.is_some() || args.without_users || args.memory_limit.is_some() {
        return Err(refuse(
            "user.args",
            "--users-layout, --without-users and --memory-limit do not apply to writing an EDT project",
        ));
    }
    note_missing_source(&args.source);
    if !args.source.join("Configuration.xml").is_file() && !edt::is_external_dump(&args.source) {
        return Err(refuse(
            "convert.direction.other",
            "an EDT project is written from a designer XML dump (a directory with Configuration.xml, or \
             external data processors: <name>.xml and <name>/)",
        ));
    }
    match std::fs::symlink_metadata(&args.output) {
        Ok(_) => return Err(output_exists(&args.output)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let name = args
        .output
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| {
            refuse(
                "user.args",
                "the output needs a directory name: it names the EDT project",
            )
        })?;
    observe(&Step::Begin("write_edt"));
    if base_project.is_some() && !edt::is_extension_dump(&args.source) {
        return Err(refuse(
            "user.args",
            "--base-project applies only to a dump of an extension",
        ));
    }
    if edt::is_extension_dump(&args.source) && base_project.is_none() {
        return Err(refuse(
            "user.args",
            "an extension is written as an EDT project with --base-project <name of the project of its base configuration>",
        ));
    }
    let options = edt::Options {
        base_project,
        ..edt::Options::default()
    };
    let t = edt::write_project(&args.source, &name, &options)?;
    if let Some((path, what)) = t.refused.first() {
        return Err(refuse(
            "convert.edt.not_written",
            format!("{path}: not written: {what}"),
        ));
    }
    let parent = match args.output.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let staging = tempfile::Builder::new()
        .prefix(".yellowcode-edt-")
        .tempdir_in(&parent)?;
    for (rel, bytes) in &t.files {
        let path = rel
            .split('/')
            .fold(staging.path().to_path_buf(), |p, c| p.join(c));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, bytes)?;
    }
    std::fs::rename(staging.path(), &args.output)?;
    let _ = staging.keep();
    observe(&Step::End("write_edt"));
    writeln!(out, "XML -> EDT: {} files", t.files.len())?;
    Ok(0)
}

fn edt_direction(code: &'static str) -> crate::Error {
    refuse(code, "unsupported conversion direction for an EDT project")
}

fn output_exists(output: &Path) -> crate::Error {
    refuse(
        "user.output_exists",
        format!("output already exists: {}", output.display()),
    )
}

fn run_edt(args: &Request, out: &mut dyn Write, observe: &mut dyn FnMut(&Step<'_>)) -> Result<i32> {
    match args.to {
        Format::Xml => {}
        Format::Cf => {
            return Err(refuse(
                "convert.direction.edt_cf",
                "EDT to CF needs building a configuration from XML, which is not implemented yet",
            ));
        }
        Format::Dt => return Err(edt_direction("convert.direction.edt_dt")),
        Format::Infobase => return Err(edt_direction("convert.direction.edt_1cd")),
        Format::Epf => return Err(edt_direction("convert.direction.edt_epf")),
        Format::Erf => return Err(edt_direction("convert.direction.edt_erf")),
        Format::Edt => return Err(edt_direction("convert.direction.edt_edt")),
        Format::Cfe => return Err(edt_direction("convert.direction.edt_cfe")),
    }
    if args.users_layout.is_some() || args.without_users || args.memory_limit.is_some() {
        return Err(refuse(
            "user.args",
            "--users-layout, --without-users and --memory-limit do not apply to an EDT project",
        ));
    }
    match std::fs::symlink_metadata(&args.output) {
        Ok(_) => return Err(output_exists(&args.output)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    observe(&Step::Begin("edt"));
    let t = edt::translate(&args.source, &edt::Options::default())?;
    let parent = match args.output.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let staging = tempfile::Builder::new()
        .prefix(".yellowcode-edt-")
        .tempdir_in(&parent)?;
    for (rel, bytes) in &t.files {
        let path = rel
            .split('/')
            .fold(staging.path().to_path_buf(), |p, c| p.join(c));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, bytes)?;
    }
    std::fs::rename(staging.path(), &args.output)?;
    let _ = staging.keep();
    observe(&Step::End("edt"));
    writeln!(out, "EDT -> XML: {} files", t.files.len())?;
    Ok(0)
}

fn run_external(
    args: &Request,
    out: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<i32> {
    external::validate(args)?;
    note_missing_source(&args.source);
    let (context, _reserve) =
        crate::service::memory::Settings::memory_only(args.memory_limit.clone()).resolve()?;
    let (budget_bytes, mode, _) = context.restore_budget();
    observe(&Step::Memory {
        mode,
        budget: budget_bytes,
    });
    observe(&Step::Begin("external"));
    let budget = context.ledger();
    external_limits(budget);
    let _control = budget.try_reserve(memory_budget::Category::Execution, 1 << 20)?;
    let _watch = process_containment::interrupt::watch()?;
    let executable = std::env::current_exe()?;
    let spill = tempfile::Builder::new()
        .prefix("yellowcode-external-")
        .tempdir()?;
    let spill_path = std::fs::canonicalize(spill.path())?;
    let discovery = crate::platform::DiscoverySnapshot::capture(budget)?;
    let (catalog, _catalog_owner) = crate::platform::catalog_with_memory(budget)?;
    let renderer = form_renderer::SupervisedFormRenderer {
        executable: &executable,
        spill_dir: &spill_path,
        platform: catalog.platform(),
        platform_resources: discovery.roots().override_root,
    };
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let bridge = external::InterruptBridge::new(cancelled.clone(), budget)?;
    let result = external::run(
        args,
        &external::Options {
            budget,
            cancelled,
            form_renderer: &renderer,
        },
    );
    drop(bridge);
    if result.is_ok() {
        observe(&Step::End("external"));
    }
    if let Err(source) = result {
        if let Some(kind) = process_containment::interrupt::requested() {
            return Err(Box::new(external::Interrupted { kind, source }));
        }
        return Err(source);
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Published {
        schema_version: u32,
        output: String,
        complete: bool,
    }
    let status = Published {
        schema_version: 1,
        output: display_path(&args.output),
        complete: true,
    };
    if let Err(error) = serde_json::to_writer(&mut *out, &status) {
        return if error.io_error_kind() == Some(std::io::ErrorKind::BrokenPipe) {
            Ok(0)
        } else {
            Err(error.into())
        };
    }
    match writeln!(out) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(0),
    }
}

pub fn run_write_edt_observed(
    args: Request,
    base_project: String,
    out: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<i32> {
    if !matches!(args.to, Format::Edt) || is_edt_project(&args.source) {
        return Err(refuse(
            "user.args",
            "--base-project applies only to writing an EDT project from a designer XML dump",
        ));
    }
    observe(&Step::Source("xml_dir"));
    run_write_edt(&args, Some(base_project), out, observe)
}

pub fn run(args: Request, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32> {
    run_observed(args, out, err, &mut |_| {})
}

pub fn source_tag(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Cf => "cf",
        SourceKind::Dt => "dt",
        SourceKind::Infobase => "1cd",
        SourceKind::XmlDir => "xml_dir",
    }
}

fn run_write_cfe(
    args: &Request,
    out: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<i32> {
    if args.users_layout.is_some() || args.without_users || args.memory_limit.is_some() {
        return Err(refuse(
            "user.args",
            "--users-layout, --without-users and --memory-limit do not apply to building a CFE extension",
        ));
    }
    note_missing_source(&args.source);
    if !args.source.join("Configuration.xml").is_file() {
        return Err(refuse(
            "convert.direction.other",
            "a CFE extension is built from a designer extension XML dump (a directory with Configuration.xml)",
        ));
    }
    match std::fs::symlink_metadata(&args.output) {
        Ok(_) => return Err(output_exists(&args.output)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    observe(&Step::Begin("write_cfe"));
    let report = mdconf::cfe_build::build_cfe(
        &args.source,
        &args.output,
        &mdconf::cfe_build::CfeBuildOptions::default(),
    )?;
    observe(&Step::End("write_cfe"));
    writeln!(
        out,
        "XML -> CFE: {} (объектов: {}, модулей: {}, записей: {})",
        report.extension_name, report.objects, report.modules, report.entries
    )?;
    Ok(0)
}

pub fn detect_source(args: &Request) -> Option<(SourceKind, PathBuf)> {
    if matches!(
        args.to,
        Format::Xml | Format::Epf | Format::Erf | Format::Edt | Format::Cfe
    ) {
        return None;
    }
    let source = source::resolve(&args.source);
    source::detect(&source).ok().map(|kind| (kind, source))
}

pub fn run_observed(
    args: Request,
    out: &mut dyn Write,
    err: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<i32> {
    run_with(args, false, out, err, observe)
}

pub fn run_stored(
    args: Request,
    out: &mut dyn Write,
    err: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<i32> {
    if !matches!(args.to, Format::Cf) {
        return Err(refuse("user.args", RAW_ONLY_CF));
    }
    run_with(args, true, out, err, observe)
}

fn run_with(
    args: Request,
    raw: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<i32> {
    if is_edt_project(&args.source) {
        observe(&Step::Source("edt"));
        return run_edt(&args, out, observe);
    }
    if matches!(args.to, Format::Edt) {
        observe(&Step::Source("xml_dir"));
        return run_write_edt(&args, None, out, observe);
    }
    if matches!(args.to, Format::Cfe) {
        observe(&Step::Source("xml_dir"));
        return run_write_cfe(&args, out, observe);
    }
    if matches!(args.to, Format::Xml | Format::Epf | Format::Erf) {
        observe(&Step::Source("external"));
        return run_external(&args, out, observe);
    }
    let source = source::resolve(&args.source);
    let kind = source::detect(&source).map_err(source::Reasoned::note)?;
    observe(&Step::Source(source_tag(kind)));
    match (kind, args.to) {
        (SourceKind::XmlDir, to) => {
            let code = match to {
                Format::Cf => "convert.direction.xml_cf",
                Format::Dt => "convert.direction.xml_dt",
                Format::Infobase => "convert.direction.xml_1cd",
                _ => "convert.direction.other",
            };
            return Err(refuse(
                code,
                "XML conversion is deferred until the complete feature is ready",
            ));
        }
        (SourceKind::Dt, Format::Infobase) => {}
        (from, Format::Infobase) => {
            let code = match from {
                SourceKind::Cf => "convert.direction.cf_1cd",
                _ => "convert.direction.1cd_1cd",
            };
            return Err(refuse(
                code,
                "CF to 1CD needs D6 (configuration acceptance)",
            ));
        }
        (SourceKind::Dt | SourceKind::Infobase, Format::Cf)
        | (SourceKind::Infobase, Format::Dt) => {}
        (from, to) => {
            let code = match (from, to) {
                (SourceKind::Cf, Format::Cf) => "convert.direction.cf_cf",
                (SourceKind::Cf, Format::Dt) => "convert.direction.cf_dt",
                (SourceKind::Dt, Format::Dt) => "convert.direction.dt_dt",
                _ => "convert.direction.other",
            };
            return Err(refuse(code, "unsupported conversion direction"));
        }
    }
    if matches!(args.to, Format::Dt) && args.users_layout.is_none() {
        return Err(refuse(
            "user.args",
            "1CD to DT requires --users-layout users8|users-spr11",
        ));
    }
    if !matches!(args.to, Format::Dt) && args.users_layout.is_some() {
        return Err(refuse(
            "user.args",
            "--users-layout applies only to 1CD to DT",
        ));
    }
    let restore = kind == SourceKind::Dt && matches!(args.to, Format::Infobase);
    if !restore && args.without_users {
        return Err(refuse(
            "user.args",
            "--without-users applies only to DT to 1CD",
        ));
    }
    if kind != SourceKind::Dt && args.memory_limit.is_some() {
        return Err(refuse(
            "user.args",
            "--memory-limit applies only to DT conversion",
        ));
    }
    let memory = if kind == SourceKind::Dt {
        Some(crate::service::memory::Settings::memory_only(args.memory_limit.clone()).resolve()?)
    } else {
        None
    };
    if let Some((context, _)) = &memory {
        let (budget, mode, _) = context.restore_budget();
        observe(&Step::Memory { mode, budget });
    }
    match std::fs::symlink_metadata(&args.output) {
        Ok(_) => return Err(output_exists(&args.output)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    if kind == SourceKind::Dt && !matches!(args.to, Format::Infobase) {
        writeln!(
            err,
            "yellowcode: DT metadata prefix only; later folders and tail are not validated"
        )?;
    }
    let mut report = None;
    let mut dynamic_update = None;
    let mut not_applied = None;
    match args.to {
        Format::Cf => {
            let opening = memory
                .as_ref()
                .map(|(context, _)| source::OpenMemory::from_context(context));
            observe(&Step::Begin("write_cf"));
            file(&args.output, |out| {
                dynamic_update = write_config(&source, kind, opening.as_ref(), raw, out)
                    .map_err(source::Reasoned::note)?;
                Ok(())
            })?;
            observe(&Step::End("write_cf"));
        }
        Format::Dt => {
            let layout = match args
                .users_layout
                .ok_or_else(|| refuse("user.args", "missing --users-layout"))?
            {
                Layout::Users8 => UsersLayout::Users8,
                Layout::UsersSpr11 => UsersLayout::UsersSpr11,
            };
            let mut opts = onecd::OpenOptions::read_only();
            opts.locking = onecd::Locking::None;
            observe(&Step::Begin("write_dt"));
            let raw = RawIb::open_with(&source, opts)?;
            let txn = raw.db().read();
            file(&args.output, |out| {
                not_applied = write_dt(&txn, layout, out)?.updates_refused;
                Ok(())
            })?;
            observe(&Step::End("write_dt"));
        }
        Format::Xml | Format::Epf | Format::Erf | Format::Edt | Format::Cfe => {
            return Err(refuse(
                "convert.direction.other",
                "unsupported conversion direction",
            ));
        }
        Format::Infobase => {
            let (context, _reserve) = memory.ok_or("memory settings")?;
            observe(&Step::Begin("restore"));
            let restored = restore_dt(
                &source,
                &args.output,
                &context,
                args.without_users,
                err,
                observe,
            )?;
            let r = &restored.0;
            observe(&Step::Restored {
                rows: r.rows,
                files: r.files,
                tables: r.tables as u64,
                users_dropped: r.users_dropped,
                warnings: r.warnings.len() as u64,
                reduced_indexes: r.reduced_indexes.len() as u64,
            });
            observe(&Step::End("restore"));
            report = Some(restored);
        }
    };
    let code = 0;
    let mut status =
        serde_json::json!({"schemaVersion": 1, "output": args.output, "complete": true});
    if let Some(why) = &not_applied {
        let _ = writeln!(err, "предупреждение: {why}. {CARRIED_AS_STORED}");
        if let Some(map) = status.as_object_mut() {
            map.insert(
                "warnings".into(),
                serde_json::json!([{"kind": "DynamicUpdateNotApplied", "items": 1}]),
            );
        }
    }
    if let Some((r, _)) = &report
        && r.warnings
            .iter()
            .any(|w| w.kind == "DynamicUpdateNotApplied")
    {
        let _ = writeln!(
            err,
            "предупреждение: база хранит динамические обновления конфигурации, которые не удалось применить. \
             {CARRIED_AS_STORED}"
        );
    }
    if let Some(summary) = &dynamic_update {
        let _ = writeln!(err, "{}", super::bak::dynamic_update_notice(summary));
        if let Some(map) = status.as_object_mut() {
            map.insert(
                "dynamicUpdate".into(),
                super::bak::dynamic_update_counts(summary),
            );
        }
    }
    if let Some((r, _)) = &report {
        for reduced in &r.reduced_indexes {
            let _ = writeln!(err, "{}", reduced_warning(reduced, true));
        }
    }
    if let (Some((r, seconds)), Some(map)) = (&report, status.as_object_mut()) {
        map.insert("rows".into(), r.rows.into());
        map.insert("files".into(), r.files.into());
        map.insert("tables".into(), r.tables.into());
        map.insert("usersDropped".into(), r.users_dropped.into());
        map.insert("sourceSha256".into(), r.source_sha256.clone().into());
        map.insert("seconds".into(), (*seconds).into());
        map.insert(
            "indexConstraints".into(),
            serde_json::json!({
                "duplicateEntries": r.index_constraints.duplicate_entries,
                "duplicateGroups": r.index_constraints.duplicate_groups,
                "indexesWithDuplicates": r.index_constraints.indexes_with_duplicates,
                "omittedIndexes": r.index_constraints.omitted_indexes,
            }),
        );
        map.insert("reducedIndexes".into(), reduced_json(&r.reduced_indexes));
        map.insert("warningCount".into(), r.warnings.len().into());
        map.insert(
            "warnings".into(),
            r.warnings
                .iter()
                .map(|w| serde_json::json!({"kind": w.kind, "items": w.items}))
                .collect::<Vec<_>>()
                .into(),
        );
    }
    if let Err(error) = serde_json::to_writer(&mut *out, &status) {
        return if error.io_error_kind() == Some(std::io::ErrorKind::BrokenPipe) {
            Ok(code)
        } else {
            Err(error.into())
        };
    }
    match writeln!(out) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(code),
    }
}

fn reduced_warning(r: &infobase::restore::ReducedIndexes, done: bool) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    let kept = if r.clustered_kept {
        "с кластерным и служебными индексами"
    } else {
        "со служебными индексами"
    };
    let table = match reduced_object(r) {
        Some(o) => format!("{} ({o})", r.table),
        None => r.table.clone(),
    };
    let (loaded, dropped) = if done {
        ("загружена", "сняты")
    } else {
        ("будет загружена", "будут сняты")
    };
    let mut line = format!(
        "предупреждение: таблица {table}, {} строк: индексы не помещаются в файловую базу \
         (оценка {:.1} ГиБ при пределе {:.1} ГиБ); {loaded} только {kept} \
         (оценка {:.1} ГиБ), {dropped}: {}",
        r.rows,
        r.estimate_bytes as f64 / GIB,
        r.cap_bytes as f64 / GIB,
        r.kept_estimate_bytes as f64 / GIB,
        r.dropped.join(", ")
    );
    if done {
        line.push_str(
            ". Чтение и запись в 1С работают, но отборы и соединения по снятым индексам идут \
             просмотром всей таблицы и медленнее; -ReIndex в 1С снятые индексы не восстанавливает, \
             полный набор индексов даёт только клиент-серверная база",
        );
    }
    line
}

fn md_name_ru(md_name: &str) -> String {
    md_name
        .split('.')
        .enumerate()
        .map(|(i, part)| match (i, part) {
            (0, "Catalog") => "Справочник",
            (0, "Document") => "Документ",
            (0, "DocumentJournal") => "ЖурналДокументов",
            (0, "Enum") => "Перечисление",
            (0, "Constant") => "Константа",
            (0, "ChartOfCharacteristicTypes") => "ПланВидовХарактеристик",
            (0, "ChartOfAccounts") => "ПланСчетов",
            (0, "ChartOfCalculationTypes") => "ПланВидовРасчета",
            (0, "InformationRegister") => "РегистрСведений",
            (0, "AccumulationRegister") => "РегистрНакопления",
            (0, "AccountingRegister") => "РегистрБухгалтерии",
            (0, "CalculationRegister") => "РегистрРасчета",
            (0, "BusinessProcess") => "БизнесПроцесс",
            (0, "Task") => "Задача",
            (0, "ExchangePlan") => "ПланОбмена",
            (0, "Sequence") => "Последовательность",
            (i, "TabularSection") if i % 2 == 0 => "ТабличнаяЧасть",
            (i, "Recalculation") if i % 2 == 0 => "Перерасчет",
            (_, other) => other,
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn reduced_object(r: &infobase::restore::ReducedIndexes) -> Option<String> {
    let name = md_name_ru(r.object.as_deref()?);
    Some(match &r.service {
        Some(purpose) => format!("{name}, служебная таблица {purpose}"),
        None => name,
    })
}

fn reduced_json(rs: &[infobase::restore::ReducedIndexes]) -> serde_json::Value {
    rs.iter()
        .map(|r| {
            serde_json::json!({
                "table": r.table,
                "object": reduced_object(r),
                "rows": r.rows,
                "kept": r.kept,
                "dropped": r.dropped,
                "estimateBytes": r.estimate_bytes,
                "keptEstimateBytes": r.kept_estimate_bytes,
                "capBytes": r.cap_bytes,
            })
        })
        .collect::<Vec<_>>()
        .into()
}

fn phase_tag(phase: infobase::restore::Phase) -> &'static str {
    use infobase::restore::Phase;
    match phase {
        Phase::Fit => "fit",
        Phase::Read => "read",
        Phase::Metadata => "metadata",
        Phase::Sync => "sync",
        Phase::Verify => "verify",
        Phase::Publish => "publish",
    }
}

fn restore_dt(
    source: &Path,
    output: &Path,
    memory: &crate::service::memory::Context,
    without_users: bool,
    err: &mut dyn Write,
    observe: &mut dyn FnMut(&Step<'_>),
) -> Result<(infobase::restore::RestoreReport, f64)> {
    use infobase::restore::{
        Phase, RestoreEvent, RestoreLimits, RestoreOptions, restore_dt_new_file_with,
    };
    let (budget, mode, ledger) = memory.restore_budget();
    let limits = RestoreLimits::from_budget(budget);
    writeln!(
        err,
        "yellowcode: memory mode={mode} B={budget} cache={} dirty={} row={} schema-nodes={} metadata={}",
        limits.cache_bytes,
        limits.max_dirty_bytes,
        limits.row_bytes,
        limits.schema_nodes,
        limits.metadata_bytes
    )?;
    let started = std::time::Instant::now();
    let mut last: Option<(Phase, std::time::Instant)> = None;
    let mut write_error = None;
    let mut sink = |event: &RestoreEvent| {
        match event {
            RestoreEvent::Note(note) => observe(&Step::Note(note)),
            RestoreEvent::Progress(p) => observe(&Step::Progress(Progress {
                phase: phase_tag(p.phase),
                source_read: p.source_read,
                source_len: p.source_len,
                table: &p.table,
                rows: p.rows,
                files: p.files,
                written: p.written,
            })),
            RestoreEvent::Reduced(_) => {}
        }
        let line = match event {
            RestoreEvent::Note(note) => format!("yellowcode: restore: {note}"),
            RestoreEvent::Reduced(r) => {
                format!("yellowcode: restore: {}", reduced_warning(r, false))
            }
            RestoreEvent::Progress(p) => {
                let now = std::time::Instant::now();
                if let Some((phase, at)) = last
                    && phase == p.phase
                    && now.duration_since(at) < std::time::Duration::from_secs(5)
                {
                    return;
                }
                last = Some((p.phase, now));
                let phase = phase_tag(p.phase);
                let percent = (p.source_read * 100).checked_div(p.source_len).unwrap_or(0);
                let secs = p.elapsed.as_secs();
                format!(
                    "yellowcode: restore: {phase} {percent}% ({}/{} MB of DT), table {}, {} rows, {} files, {:.1} GB written, {}m{:02}s",
                    p.source_read / 1_000_000,
                    p.source_len / 1_000_000,
                    if p.table.is_empty() { "-" } else { &p.table },
                    p.rows,
                    p.files,
                    p.written as f64 / 1e9,
                    secs / 60,
                    secs % 60
                )
            }
        };
        if write_error.is_none()
            && let Err(e) = writeln!(err, "{line}")
        {
            write_error = Some(e);
        }
    };
    let mut opts = RestoreOptions {
        limits,
        memory_budget: Some(ledger.clone()),
        without_users,
        events: Some(&mut sink),
        fit: Default::default(),
    };
    let report = restore_dt_new_file_with(source, output, &mut opts);
    drop(opts);
    let report = report?;
    let peak = ledger.snapshot().peak;
    let _ = writeln!(
        err,
        "yellowcode: memory peak ledger={peak} batch={}",
        report.peak_pending_bytes
    );
    if report.users_dropped > 0 {
        let _ = writeln!(
            err,
            "yellowcode: restore: WARNING: {} users not transferred (--without-users), nor the legacy user list \
             Params/users.usr. The base has no users: \
             anyone with the file opens it without login and with full rights, and users of the БСП \
             (SSL) catalog lose their infobase accounts",
            report.users_dropped
        );
    }
    Ok((report, started.elapsed().as_secs_f64()))
}
