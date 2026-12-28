use crate::bak_report::{self, COMMIT, TRACE_VARIABLE};
use bak_trace::{
    Destination, Event, LiteralKind, Outcome, SchemaText, Scope, ServiceBytes, ServiceRecord, Trace,
};
use std::{cell::RefCell, io::Write, path::PathBuf};
use yellowcode_core::plain::convert::{
    Format, Layout, Request, Step,
    survey::{self, Reach, Record, Survey},
};
use yellowcode_core::viewer::source::SourceKind;

pub(crate) const HINT: &str = "yellowcode: hint: rerun with --trace <file> and send the file; it holds no table \
                               rows, module text or user names";

const SURVEY_MARGIN: u64 = 64 << 20;

pub(crate) struct Session {
    trace: Trace,
    state: RefCell<State>,
    _scope: Scope,
}

#[derive(Default)]
struct State {
    source: Option<(SourceKind, PathBuf)>,
    schema_failed: bool,
    stage: Option<(&'static str, u64)>,
    phase: Option<(&'static str, u64)>,
    last: Option<Counters>,
}

#[derive(Clone)]
struct Counters {
    phase: &'static str,
    source_read: u64,
    source_len: u64,
    table: Option<SchemaText>,
    rows: u64,
    files: u64,
    written: u64,
}

fn to_tag(format: Format) -> &'static str {
    match format {
        Format::Cf => "cf",
        Format::Dt => "dt",
        Format::Infobase => "1cd",
        Format::Xml => "xml",
        Format::Epf => "epf",
        Format::Erf => "erf",
        Format::Edt => "edt",
        Format::Cfe => "cfe",
    }
}

fn layout_tag(layout: Layout) -> &'static str {
    match layout {
        Layout::Users8 => "users8",
        Layout::UsersSpr11 => "users_spr11",
    }
}

pub(crate) fn wants_hint(command: Option<&crate::Command>) -> bool {
    match command {
        Some(crate::Command::Convert(args)) => {
            bak_report::requested(args.trace(), std::env::var_os(TRACE_VARIABLE)).is_none()
        }
        _ => false,
    }
}

fn declare_machine(trace: &Trace) {
    for variable in ["HOME", "USERPROFILE"] {
        if let Some(home) = std::env::var_os(variable) {
            let home = home.to_string_lossy();
            if home.len() > 1 {
                trace.sensitive(LiteralKind::Path, &home);
            }
        }
    }
    for variable in ["USER", "USERNAME", "LOGNAME"] {
        if let Some(user) = std::env::var_os(variable) {
            let user = user.to_string_lossy();
            if !user.is_empty() {
                trace.sensitive(LiteralKind::Name, &user);
            }
        }
    }
}

pub(crate) fn begin(command: Option<&crate::Command>) -> Result<Option<Session>, String> {
    let Some(crate::Command::Convert(args)) = command else {
        return Ok(None);
    };
    let Some((path, from)) = bak_report::requested(args.trace(), std::env::var_os(TRACE_VARIABLE))
    else {
        return Ok(None);
    };
    let trace = Trace::for_convert(crate::VERSION, COMMIT);
    let destination = Destination {
        explicit: Some(path.clone()),
        output: None,
    };
    if let Err(error) = trace.set_destination(destination) {
        return Err(bak_report::unusable(from, &path, &error));
    }
    let source = args.source().to_string_lossy();
    let output = args.output().to_string_lossy();
    trace.sensitive(LiteralKind::Path, &source);
    trace.sensitive(LiteralKind::Path, &output);
    declare_machine(&trace);
    trace.emit(
        Event::new("run")
            .tag("cmd", "convert")
            .tag("to", to_tag(args.target()))
            .flag("memory_limit", args.memory_limit_given())
            .flag("without_users", args.without_users())
            .flag("raw", args.raw())
            .opt_tag("users_layout", args.users_layout().map(layout_tag))
            .tag(
                "trace_from",
                match from {
                    bak_report::Source::Flag => "flag",
                    bak_report::Source::Variable => "variable",
                },
            )
            .tag("source_kind", bak_trace::classify_path(&source).tag())
            .hash("source", trace.hash(&source))
            .tag("output_kind", bak_trace::classify_path(&output).tag())
            .hash("output", trace.hash(&output)),
    );
    let (ram, bound) = yellowcode_core::service::memory::envelope().unwrap_or((None, None));
    trace.emit(
        Event::new("env")
            .opt_unum(
                "cpus",
                std::thread::available_parallelism()
                    .ok()
                    .map(|n| n.get() as u64),
            )
            .opt_unum("ram_bytes", ram)
            .opt_unum("memory_bound_bytes", bound)
            .flag(
                "memory_limit_variable",
                std::env::var_os("YELLOWCODE_MEMORY_LIMIT").is_some(),
            )
            .flag(
                "container_memory_variable",
                std::env::var_os("YELLOWCODE_CONTAINER_MEMORY_BYTES").is_some(),
            ),
    );
    bak_trace::install_panic_hook();
    let scope = trace.enter();
    Ok(Some(Session {
        trace,
        state: RefCell::new(State::default()),
        _scope: scope,
    }))
}

fn guarded(survey: impl FnOnce() -> Survey) -> Survey {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(survey)).unwrap_or_else(|_| Survey {
        error: Some("survey panicked".to_owned()),
        ..Survey::default()
    })
}

fn record_tags(record: Record) -> (&'static str, ServiceRecord, Option<u32>) {
    match record {
        Record::DtSchema => ("dbschema", ServiceRecord::DtSchema, None),
        Record::SchemaStorage { schema_id } => {
            ("schemastorage", ServiceRecord::SchemaStorage, schema_id)
        }
        Record::DbNames => ("dbnames", ServiceRecord::DbNames, None),
        Record::DbSchema => ("dbschema_1cd", ServiceRecord::DbSchema, None),
    }
}

impl Session {
    fn peak(&self) -> Option<u64> {
        bak_trace::peak_resident_bytes()
    }

    pub(crate) fn survey_before(&self, request: &Request) {
        let Some((kind, path)) = yellowcode_core::plain::convert::detect_source(request) else {
            return;
        };
        let survey = match kind {
            SourceKind::Dt => guarded(|| survey::dt(&path, Reach::Prefix)),
            SourceKind::Infobase => guarded(|| survey::infobase(&path)),
            _ => return,
        };
        self.emit_survey("before", &survey);
        let mut state = self.state.borrow_mut();
        state.source = Some((kind, path));
        state.schema_failed = survey.schema_failure.is_some();
    }

    pub(crate) fn step(&self, step: &Step<'_>) {
        let now = self.trace.elapsed_ms();
        match step {
            Step::Source(kind) => self.trace.emit(Event::new("source").tag("kind", kind)),
            Step::Memory { mode, budget } => self.trace.emit(
                Event::new("memory")
                    .tag("mode", mode)
                    .unum("budget_bytes", *budget),
            ),
            Step::Begin(stage) => {
                self.state.borrow_mut().stage = Some((stage, now));
                self.trace.emit(
                    Event::new("stage_begin")
                        .tag("stage", stage)
                        .opt_unum("peak_rss_bytes", self.peak()),
                );
            }
            Step::End(stage) => {
                let began = self
                    .state
                    .borrow_mut()
                    .stage
                    .take()
                    .map_or(now, |(_, at)| at);
                self.close_phase(now);
                self.trace.emit(
                    Event::new("stage_end")
                        .tag("stage", stage)
                        .unum("duration_ms", now.saturating_sub(began))
                        .opt_unum("peak_rss_bytes", self.peak()),
                );
            }
            Step::Progress(p) => {
                let counters = Counters {
                    phase: p.phase,
                    source_read: p.source_read,
                    source_len: p.source_len,
                    table: (!p.table.is_empty()).then(|| self.trace.schema_name(p.table)),
                    rows: p.rows,
                    files: p.files,
                    written: p.written,
                };
                let changed = self
                    .state
                    .borrow()
                    .phase
                    .is_none_or(|(phase, _)| phase != p.phase);
                if changed {
                    self.close_phase(now);
                    self.state.borrow_mut().phase = Some((p.phase, now));
                    self.trace
                        .emit(self.progress_event("phase_begin", &counters));
                }
                self.state.borrow_mut().last = Some(counters);
            }
            Step::Note(note) => self
                .trace
                .emit(Event::new("note").text("text", self.trace.redact(note))),
            Step::Restored {
                rows,
                files,
                tables,
                users_dropped,
                warnings,
                reduced_indexes,
            } => self.trace.emit(
                Event::new("restored")
                    .unum("rows", *rows)
                    .unum("files", *files)
                    .unum("tables", *tables)
                    .unum("users_dropped", *users_dropped)
                    .unum("warnings", *warnings)
                    .unum("reduced_indexes", *reduced_indexes),
            ),
        }
    }

    fn progress_event(&self, kind: &'static str, c: &Counters) -> Event {
        let event = Event::new(kind)
            .tag("phase", c.phase)
            .unum("source_read", c.source_read)
            .unum("source_len", c.source_len)
            .unum("rows", c.rows)
            .unum("files", c.files)
            .unum("written", c.written)
            .opt_unum("peak_rss_bytes", self.peak());
        match &c.table {
            Some(table) => event.schema("name", table.clone()),
            None => event.null("name"),
        }
    }

    fn close_phase(&self, now: u64) {
        let (phase, last) = {
            let mut state = self.state.borrow_mut();
            (state.phase.take(), state.last.clone())
        };
        if let (Some((_, began)), Some(last)) = (phase, last) {
            self.trace.emit(
                self.progress_event("phase_end", &last)
                    .unum("duration_ms", now.saturating_sub(began)),
            );
        }
    }

    fn emit_survey(&self, when: &'static str, survey: &Survey) {
        let trace = &self.trace;
        if let Some(dt) = &survey.dt {
            trace.emit(
                Event::new("input")
                    .tag("when", when)
                    .tag("format", "dt")
                    .unum("file_bytes", dt.file_bytes)
                    .unum("dt_format", u64::from(dt.format))
                    .flag("ev", dt.ev)
                    .opt_num("compatibility_mode", dt.compatibility_mode)
                    .unum("elements", dt.elements.len() as u64 + dt.more_elements)
                    .unum("database_tables", dt.database_tables)
                    .unum("extension_schemas", dt.extension_schemas)
                    .flag("complete", dt.complete)
                    .unum("stopped_inflated", dt.stopped_inflated)
                    .unum("stopped_compressed", dt.stopped_compressed)
                    .unum("survey_ms", survey.elapsed_ms),
            );
            for element in &dt.elements {
                let event = Event::new("record")
                    .tag("kind", element.kind)
                    .opt_unum("schema_id", element.schema_id.map(u64::from))
                    .unum("offset", element.offset)
                    .opt_unum("len", element.len)
                    .unum("compressed_at", element.compressed_at);
                let event = match &element.name {
                    Some(name) => event.schema("name", trace.schema_name(name)),
                    None => event,
                };
                trace.emit(event);
            }
        }
        if let Some(base) = &survey.infobase {
            let [a, b, c, d] = base.version;
            trace.emit(
                Event::new("input")
                    .tag("when", when)
                    .tag("format", "1cd")
                    .unum("file_bytes", base.file_bytes)
                    .unum("version_1", u64::from(a))
                    .unum("version_2", u64::from(b))
                    .unum("version_3", u64::from(c))
                    .unum("version_4", u64::from(d))
                    .unum("page_size", u64::from(base.page_size))
                    .unum("pages", u64::from(base.pages))
                    .unum("free_pages", u64::from(base.free_pages))
                    .unum("service_tables", base.service_tables.len() as u64)
                    .unum("data_tables", base.data_tables)
                    .unum("table_errors", base.table_errors)
                    .unum("survey_ms", survey.elapsed_ms),
            );
            for (name, slots) in &base.service_tables {
                trace.emit(
                    Event::new("record")
                        .tag("kind", "table")
                        .schema("name", trace.schema_name(name))
                        .opt_unum("slots", slots.map(u64::from)),
                );
            }
        }
        if let Some(failure) = &survey.schema_failure {
            let (record, kind, schema_id) = record_tags(failure.record);
            trace.emit(
                Event::new("schema_failure")
                    .tag("when", when)
                    .tag("record", record)
                    .tag("what", failure.what)
                    .opt_unum("schema_id", schema_id.map(u64::from))
                    .schema("at", trace.schema_path(&failure.at))
                    .text("text", trace.redact(&failure.why))
                    .opt_unum("element_offset", failure.element_offset)
                    .opt_unum("record_offset", failure.record_offset)
                    .opt_unum("node_offset", failure.node_offset)
                    .bytes("head", ServiceBytes::of(kind, &failure.head))
                    .unum("window_offset", failure.window_offset)
                    .bytes("window", ServiceBytes::of(kind, &failure.window)),
            );
        }
        if let Some(error) = &survey.error {
            trace.emit(
                Event::new("survey_error")
                    .tag("when", when)
                    .text("text", trace.redact(error)),
            );
        }
    }

    fn survey_after_failure(&self) {
        let (source, schema_failed, read) = {
            let state = self.state.borrow();
            (
                state.source.clone(),
                state.schema_failed,
                state.last.as_ref().map(|c| c.source_read),
            )
        };
        let Some((SourceKind::Dt, path)) = source else {
            return;
        };
        let Some(read) = read else {
            return;
        };
        if schema_failed {
            return;
        }
        let reach = Reach::Full {
            compressed: Some(read.saturating_add(SURVEY_MARGIN)),
        };
        let survey = guarded(|| survey::dt(&path, reach));
        self.emit_survey("after_failure", &survey);
    }
}

pub(crate) fn end(session: Option<Session>, code: i32, failure: Option<&str>, err: &mut dyn Write) {
    let Some(session) = session else {
        return;
    };
    let now = session.trace.elapsed_ms();
    let outcome = if code == 0 {
        Outcome::Ok
    } else {
        Outcome::Failed
    };
    if let Some(text) = failure {
        let (stage, last) = {
            let state = session.state.borrow();
            (state.stage, state.last.clone())
        };
        session.trace.emit(
            Event::new("stopped")
                .opt_tag("stage", stage.map(|(stage, _)| stage))
                .unum(
                    "stage_ms",
                    stage.map_or(0, |(_, began)| now.saturating_sub(began)),
                )
                .opt_unum("peak_rss_bytes", session.peak()),
        );
        if let Some(last) = &last {
            session
                .trace
                .emit(session.progress_event("last_progress", last));
        }
        session.survey_after_failure();
        session
            .trace
            .failure("convert", stage.map_or("start", |(stage, _)| stage), text);
    }
    let finished = session.trace.finish(outcome, code);
    let line = match (finished.path, finished.failure) {
        (Some(path), _) if outcome == Outcome::Ok => bak_trace::trace_written(&path),
        (Some(path), _) => bak_trace::failure_written(&path),
        (None, Some(failure)) => bak_trace::not_written(failure.os_error, failure.kind),
        (None, None) => return,
    };
    let _ = writeln!(err, "{line}");
}
