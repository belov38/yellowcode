use std::io::Write;
use std::path::PathBuf;

use mdconf::Configuration;
use serde_json::json;

use super::metadata::Format;
use super::modules::{ImageModule, image_address, image_modules, modules, resolve_module};
use super::restored::{self, Restored, RoundtripReport};
use super::scope::{Scope, ScopeArgs};
use crate::reason;
use crate::viewer::names::{fold_path_name, module_name};
use crate::viewer::out::Lang;
use crate::viewer::outline::{OutlineItem, outline, render_text};
use crate::viewer::source;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Whole,
    Lines { first: usize, last: Option<usize> },
    Procedure(String),
}

pub enum Command {
    List {
        source: PathBuf,
        scope: ScopeArgs,
        format: Format,
    },
    Show {
        source: PathBuf,
        module: String,
        selection: Selection,
        numbers: bool,
        format: Format,
        restore: bool,
        roundtrip_report: Option<PathBuf>,
    },
    Outline {
        source: PathBuf,
        module: String,
        format: Format,
    },
}

pub fn parse_lines(s: &str) -> Result<Selection, String> {
    let (a, b) = s
        .split_once(':')
        .ok_or_else(|| format!("--lines: expected FIRST:LAST or FIRST:, got {s:?}"))?;
    let number = |part: &str| {
        part.trim()
            .parse::<usize>()
            .map_err(|_| format!("--lines: {part:?} is not a line number"))
    };
    let first = number(a)?;
    if first < 1 {
        return Err("--lines: line numbers start at 1".into());
    }
    let last = if b.trim().is_empty() {
        None
    } else {
        Some(number(b)?)
    };
    if let Some(last) = last
        && first > last
    {
        return Err(format!(
            "--lines: the first line {first} is after the last {last}"
        ));
    }
    Ok(Selection::Lines { first, last })
}

pub fn line_spans(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < b.len() {
        let len = crate::viewer::module::break_len(b, i);
        if len == 0 {
            i += 1;
            continue;
        }
        let end = i + len;
        out.push(text.get(start..end).unwrap_or_default());
        start = end;
        i = end;
    }
    if start < text.len() {
        out.push(text.get(start..).unwrap_or_default());
    }
    out
}

pub(super) fn write_json(out: &mut dyn Write, value: &serde_json::Value) -> crate::Result<()> {
    serde_json::to_writer_pretty(&mut *out, value)?;
    writeln!(out)?;
    Ok(())
}

fn procedure_start(spans: &[&str], line: usize) -> usize {
    let mut first = line.max(1);
    while first > 1 {
        let above = spans.get(first - 2).map_or("", |s| s.trim_start());
        if above.starts_with("//") || above.starts_with('&') {
            first -= 1;
        } else {
            break;
        }
    }
    first
}

fn procedure_range(
    path: &str,
    spans: &[&str],
    name: &str,
    items: &[OutlineItem],
    syntax_error: Option<&str>,
) -> crate::Result<(usize, usize)> {
    let wanted = fold_path_name(name);
    let found: Vec<&OutlineItem> = items
        .iter()
        .filter(|i| fold_path_name(&i.name) == wanted)
        .collect();
    match found.as_slice() {
        [] => Err(reason::tag(
            "user.procedure.not_found",
            format!("no procedure or function {name} in {path}"),
        )),
        [item] => {
            let Some(end) = item.end_line else {
                return Err(reason::tag(
                    "config.module.syntax",
                    format!(
                        "{name} in {path} is cut by a syntax error: {}",
                        syntax_error.unwrap_or("no end of the method")
                    ),
                ));
            };
            let end = end as usize;
            if end > spans.len() {
                return Err(reason::tag(
                    "internal.module.outline",
                    format!(
                        "procedure {name} ends at line {end}, past the end of the module ({} lines)",
                        spans.len()
                    ),
                ));
            }
            Ok((procedure_start(spans, item.line as usize), end))
        }
        several => {
            let lines: Vec<String> = several.iter().map(|i| i.line.to_string()).collect();
            Err(reason::tag(
                "user.procedure.ambiguous",
                format!(
                    "several procedures {name} at lines {}; choose with --lines",
                    lines.join(", ")
                ),
            ))
        }
    }
}

fn show_module(
    cfg: &Configuration,
    module: &str,
    selection: &Selection,
    numbers: bool,
    format: Format,
    out: &mut dyn Write,
) -> crate::Result<()> {
    let m = resolve_module(cfg, module)?;
    let text = m.module.text();
    show_text(
        &m.path, m.kind, &text, None, selection, numbers, format, out,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "one printer for both texts; the arguments are the options of `show`"
)]
fn show_text(
    path: &str,
    kind: mdconf::ModuleKind,
    text: &str,
    restored: Option<&str>,
    selection: &Selection,
    numbers: bool,
    format: Format,
    out: &mut dyn Write,
) -> crate::Result<()> {
    let spans = line_spans(text);
    let count = spans.len();
    let (first, last) = match selection {
        Selection::Whole => (usize::from(count > 0), count),
        Selection::Lines { first, last } => {
            if *first == 0 {
                return Err(reason::tag("user.lines", "--lines: lines start at 1"));
            }
            if let Some(last) = last
                && first > last
            {
                return Err(reason::tag(
                    "user.lines",
                    format!("--lines: the first line {first} is after the last {last}"),
                ));
            }
            if *first > count {
                return Err(reason::tag(
                    "user.lines",
                    format!("line {first} is past the end of the module ({count} lines)"),
                ));
            }
            (*first, last.map_or(count, |l| l.min(count)))
        }
        Selection::Procedure(name) => {
            let (items, error) = outline(text);
            procedure_range(path, &spans, name, &items, error.as_deref())?
        }
    };
    let selected = if first == 0 {
        &[][..]
    } else {
        spans.get(first - 1..last).unwrap_or_default()
    };
    match format {
        Format::Json => {
            let mut value = json!({
                "schemaVersion": 1,
                "path": path,
                "module": module_name(kind, Lang::En),
                "firstLine": first,
                "lastLine": last,
                "lineCount": count,
                "text": selected.concat(),
            });
            if let (Some(status), Some(map)) = (restored, value.as_object_mut()) {
                map.insert("restored".into(), true.into());
                map.insert("roundtrip".into(), status.into());
            }
            write_json(out, &value)?;
        }
        Format::Text => {
            if let Some(status) = restored {
                write!(out, "{}{status}\r\n", restored::MARK)?;
            }
            if numbers {
                for (n, line) in (first..).zip(selected) {
                    write!(out, "{n:>6}\t{line}")?;
                }
            } else {
                out.write_all(selected.concat().as_bytes())?;
            }
        }
    }
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "the options of `show` and the report"
)]
fn show_restored(
    source: &std::path::Path,
    module: &str,
    selection: &Selection,
    numbers: bool,
    format: Format,
    report: Option<&RoundtripReport>,
    memory: &source::OpenMemory,
    out: &mut dyn Write,
) -> crate::Result<()> {
    let options = super::load_options(super::Reads::Modules);
    let mut images = Vec::new();
    let mut open = |options: &mdconf::LoadOptions| {
        let (cfg, found) =
            source::open_with_entries_and_memory(source, options, None, memory, |cfg, src| {
                image_modules(cfg, src, &super::scope::Scope::all())
            })?;
        images = found;
        Ok(cfg)
    };
    let cfg = super::load_objects(
        &[module],
        false,
        &options,
        &|cfg| resolve_module(cfg, module).is_ok(),
        &mut open,
    )?;
    if resolve_module(&cfg, module).is_ok() {
        return show_module(&cfg, module, selection, numbers, format, out);
    }
    let Some(m) = image_address(&cfg, &images, module) else {
        return resolve_module(&cfg, module).map(|_| ());
    };
    let image = restored::image_of_container(&m.image)
        .map_err(|e| reason::tag("config.module.image", format!("{}: {e}", m.path)))?;
    let Restored { text, status } = restored::restore(&m.path, &image, report)
        .map_err(|e| reason::tag("config.module.restore", format!("{}: {e}", m.path)))?;
    show_text(
        &m.path,
        m.kind,
        &text,
        Some(&status),
        selection,
        numbers,
        format,
        out,
    )
}

fn list_modules(
    cfg: &Configuration,
    images: &[ImageModule],
    scope: &ScopeArgs,
    format: Format,
    out: &mut dyn Write,
) -> crate::Result<()> {
    let scope = Scope::resolve(cfg, scope)?;
    let refs = modules(cfg, &scope);
    match format {
        Format::Text => {
            for r in &refs {
                writeln!(out, "{}", r.path)?;
            }
            for m in images {
                writeln!(out, "{}\tno source text", m.path)?;
            }
        }
        Format::Json => {
            let rows: Vec<_> = refs
                .iter()
                .map(|r| {
                    json!({
                        "path": r.path,
                        "owner": r.owner,
                        "module": module_name(r.kind, Lang::En),
                        "lines": line_spans(&r.module.text()).len(),
                        "text": true,
                    })
                })
                .chain(images.iter().map(|m| {
                    json!({
                        "path": m.path,
                        "owner": m.owner,
                        "module": module_name(m.kind, Lang::En),
                        "lines": null,
                        "text": false,
                    })
                }))
                .collect();
            write_json(out, &json!({"schemaVersion": 1, "modules": rows}))?;
        }
    }
    Ok(())
}

fn outline_module(
    cfg: &Configuration,
    module: &str,
    format: Format,
    out: &mut dyn Write,
) -> crate::Result<()> {
    let m = resolve_module(cfg, module)?;
    let (items, error) = outline(&m.module.text());
    match format {
        Format::Text => render_text(&items, error.as_deref(), out, Lang::Ru)?,
        Format::Json => write_json(
            out,
            &json!({
                "schemaVersion": 1,
                "path": m.path,
                "items": items,
                "syntaxError": error,
            }),
        )?,
    }
    Ok(())
}

pub fn run_with_memory_limit(
    command: Command,
    limit: Option<String>,
    out: &mut dyn Write,
) -> crate::Result<()> {
    let memory = source::OpenMemory::resolve(limit)?;
    match command {
        Command::List {
            source,
            scope,
            format,
        } => {
            let (cfg, images) = source::open_with_entries_and_memory(
                &source,
                &super::load_options(super::Reads::Modules),
                None,
                &memory,
                |cfg, src| image_modules(cfg, src, &Scope::resolve(cfg, &scope)?),
            )?;
            list_modules(&cfg, &images, &scope, format, out)
        }
        Command::Show {
            source,
            module,
            selection,
            numbers,
            format,
            restore: true,
            roundtrip_report,
        } => {
            let report = roundtrip_report
                .as_deref()
                .map(RoundtripReport::read)
                .transpose()?;
            show_restored(
                &source,
                &module,
                &selection,
                numbers,
                format,
                report.as_ref(),
                &memory,
                out,
            )
        }
        Command::Show {
            source,
            module,
            selection,
            numbers,
            format,
            restore: false,
            roundtrip_report: _,
        } => show_module(
            &open_module(&source, &module, &memory)?,
            &module,
            &selection,
            numbers,
            format,
            out,
        ),
        Command::Outline {
            source,
            module,
            format,
        } => outline_module(
            &open_module(&source, &module, &memory)?,
            &module,
            format,
            out,
        ),
    }
}

fn open_module(
    source: &std::path::Path,
    module: &str,
    memory: &source::OpenMemory,
) -> crate::Result<Configuration> {
    super::load_objects(
        &[module],
        false,
        &super::load_options(super::Reads::Modules),
        &|cfg| resolve_module(cfg, module).is_ok(),
        &mut |options| source::open_with_memory(source, options, memory, &mut |_| Ok(())),
    )
}
