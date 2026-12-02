use std::collections::{HashMap, HashSet};

use onec_client::auth::printable;
use onec_client::dcs::{DcsForm, DetailsItem, FieldItem, SettingKind, UserSetting, Variant};
use onec_client::formdescr::platform_type;
use onec_client::spreadsheet::Cell;
use onec_client::{FormAttribute, ReportSheet, ReportView, Sheet, Step};
use serde_json::{Value as Json, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Text,
    Csv,
    Json,
}

pub(super) fn report_lines(
    view: &ReportView,
    attribute: Option<&str>,
    format: ReportFormat,
    steps: &[Step],
) -> Result<Vec<String>, String> {
    let sheets = chosen(view, attribute)?;
    match format {
        ReportFormat::Text => Ok(text_lines(view, &sheets)),
        ReportFormat::Csv => match sheets.as_slice() {
            [one] => Ok(csv_lines(&one.sheet)),
            [] => Err("--format csv: the call changed no spreadsheet document".into()),
            many => Err(format!(
                "--format csv writes one spreadsheet document, the call changed {}: choose one with --attribute ({})",
                many.len(),
                many.iter()
                    .map(|s| attribute_name(view, s.position))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        },
        ReportFormat::Json => {
            let j = report_json(view, &sheets, steps);
            serde_json::to_string_pretty(&j)
                .map(|s| vec![s])
                .map_err(|e| e.to_string())
        }
    }
}

pub(super) fn report_file<'v>(
    view: &'v ReportView,
    attribute: Option<&str>,
) -> Result<(String, &'v [u8]), String> {
    let found: Vec<&ReportSheet> =
        onec_client::session::writable(&view.attributes, &view.sheets, attribute)
            .into_iter()
            .filter_map(|i| view.sheets.get(i))
            .collect();
    match (found.as_slice(), attribute) {
        ([one], _) => {
            let name = attribute_name(view, one.position);
            match one.file.as_deref() {
                Some(data) => Ok((name, data)),
                None => Err(format!(
                    "{name}: the server did not write the document to a file"
                )),
            }
        }
        ([], None) => Err("the form has no spreadsheet document with rows to write".into()),
        ([], Some(a)) => Err(format!(
            "--attribute {a}: the form has no spreadsheet document with rows of that name"
        )),
        (many, _) => Err(format!(
            "the form has {} spreadsheet documents with rows: choose one with --attribute ({})",
            many.len(),
            many.iter()
                .map(|s| attribute_name(view, s.position))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

pub(super) fn notes_lines(view: &ReportView) -> Vec<String> {
    let mut l = Vec::new();
    for t in &view.states {
        l.push(format!("state: {}", printable(t)));
    }
    for m in &view.messages {
        l.push(match &m.field {
            Some(f) => format!("message: {}: {}", printable(f), printable(&m.text)),
            None => format!("message: {}", printable(&m.text)),
        });
    }
    for w in &view.warnings {
        l.push(format!("warning: {}", printable(w)));
    }
    l
}

pub(super) fn file_line(name: &str, file_type: onec_client::SheetFileType, len: usize) -> String {
    format!(
        "file: {}: {}, {len} bytes",
        printable(name),
        file_type.wire()
    )
}

pub(super) fn write_file(out: &std::path::Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    let fail = |e: std::io::Error| format!("{}: {e}", out.display());
    let dir = match out.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => std::path::Path::new("."),
    };
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(fail)?;
    tmp.write_all(data).map_err(fail)?;
    tmp.as_file().sync_all().map_err(fail)?;
    tmp.persist(out).map_err(|e| fail(e.error))?;
    Ok(())
}

fn chosen<'v>(
    view: &'v ReportView,
    attribute: Option<&str>,
) -> Result<Vec<&'v ReportSheet>, String> {
    let Some(want) = attribute else {
        return Ok(view.sheets.iter().collect());
    };
    let lower = want.to_lowercase();
    let found: Vec<&ReportSheet> = view
        .sheets
        .iter()
        .filter(|s| attribute_name(view, s.position).to_lowercase() == lower)
        .collect();
    if found.is_empty() {
        let changed: Vec<String> = view
            .sheets
            .iter()
            .map(|s| attribute_name(view, s.position))
            .collect();
        return Err(format!(
            "--attribute {want}: the call changed no spreadsheet document of that name (changed: {})",
            if changed.is_empty() {
                "none".to_string()
            } else {
                changed.join(", ")
            }
        ));
    }
    Ok(found)
}

fn attribute_name(view: &ReportView, position: usize) -> String {
    onec_client::report::attribute_name(&view.attributes, position)
}

fn type_text(a: &FormAttribute) -> String {
    if let Some(s) = &a.object {
        return format!("object {s}");
    }
    if a.field.ty.ids.is_empty() {
        return "Произвольный".into();
    }
    a.field
        .ty
        .ids
        .iter()
        .map(|id| platform_type(id).map_or_else(|| id.clone(), |(_, ru)| ru.to_string()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn text_lines(view: &ReportView, sheets: &[&ReportSheet]) -> Vec<String> {
    let mut l = vec![format!(
        "[form] {} {}",
        view.form
            .names
            .get(1)
            .or(view.form.names.first())
            .map_or_else(|| "-".to_string(), |n| printable(n)),
        printable(&view.form.id)
    )];
    for a in &view.attributes {
        let mark = if a.is_spreadsheet() {
            " (spreadsheet)"
        } else {
            ""
        };
        l.push(format!(
            "attribute: {}: {}{mark}",
            printable(a.field.display_name()),
            printable(&type_text(a))
        ));
    }
    if let Some(d) = &view.dcs {
        l.extend(settings_lines(&d.form));
        if let Some(dd) = &d.drilldown {
            l.push(format!("drilldown: #{} by {}", dd.id, printable(&dd.field)));
        }
    }
    if let Some(r) = &view.recipe {
        l.push(recipe_line(r));
    }
    for c in view.init.iter().chain(&view.calls) {
        l.push(format!(
            "call: {} -> {}",
            printable(&c.procedure),
            c.returned.as_ref().map_or_else(
                || "-".to_string(),
                |v| printable(&super::values::to_json(v).to_string())
            )
        ));
    }
    l.extend(notes_lines(view));
    for s in sheets {
        l.push(format!(
            "[spreadsheet] {}: {} rows, {} columns{}",
            printable(&attribute_name(view, s.position)),
            s.sheet.height,
            s.sheet.width,
            if s.rows_asked {
                ", cells asked by rows"
            } else {
                ""
            }
        ));
        for row in s.sheet.rows() {
            l.push(text_row(row));
        }
    }
    if let Some(d) = view.dcs.as_ref().filter(|d| !d.details.is_empty()) {
        l.push(format!("[details] {} items", d.details.len()));
        let by_id: HashMap<u32, &DetailsItem> = d.details.iter().map(|i| (i.id, i)).collect();
        for s in sheets {
            for c in &s.sheet.cells {
                if let Some(id) = c.details_id {
                    l.push(details_line(c, id, &by_id));
                }
            }
        }
    }
    l
}

pub(super) fn with_client(
    mut lines: Vec<String>,
    format: ReportFormat,
    report: Option<&super::client::ClientReport>,
) -> Vec<String> {
    let Some(r) = report else {
        return lines;
    };
    match format {
        ReportFormat::Csv => lines,
        ReportFormat::Text => {
            let mut l = Vec::new();
            for c in &r.view.clients {
                super::form::client_lines(c, &r.view, None, &mut l);
            }
            if let Some(why) = &r.recipe_instead {
                l.push(format!("recipe instead: {}", printable(why)));
            }
            let at = lines
                .iter()
                .position(|x| x.starts_with("[spreadsheet] "))
                .unwrap_or(lines.len());
            lines.splice(at..at, l);
            lines
        }
        ReportFormat::Json => {
            let Some(mut j) = lines
                .first()
                .and_then(|t| serde_json::from_str::<Json>(t).ok())
            else {
                return lines;
            };
            if let Some(o) = j.as_object_mut() {
                o.insert(
                    "clients".into(),
                    Json::Array(
                        r.view
                            .clients
                            .iter()
                            .map(super::form::client_json)
                            .collect(),
                    ),
                );
                if let Some(why) = &r.recipe_instead {
                    o.insert("recipe_instead".into(), json!(why));
                }
            }
            serde_json::to_string_pretty(&j).map_or(lines, |t| vec![t])
        }
    }
}

fn recipe_line(r: &onec_client::Recipe) -> String {
    let params: Vec<String> = r
        .params
        .iter()
        .map(|v| super::values::to_json(v).to_string())
        .collect();
    let running = r
        .poll
        .running
        .as_deref()
        .map_or_else(String::new, |f| format!(" while {f}"));
    printable(&format!(
        "recipe: command {} (handler {}): start {}({}), poll {}{running} (idle handler {})",
        r.command,
        r.handler,
        r.start,
        params.join(", "),
        r.poll.procedure,
        r.poll.idle_handler
    ))
}

fn variant_text(v: &Variant) -> String {
    if v.key == v.presentation {
        printable(&v.key)
    } else {
        format!("{} ({})", printable(&v.key), printable(&v.presentation))
    }
}

fn settings_lines(f: &DcsForm) -> Vec<String> {
    let mut l = vec![format!(
        "variant: {}",
        f.variant.as_ref().map_or_else(|| "-".into(), variant_text)
    )];
    if !f.variants.is_empty() {
        l.push(format!(
            "variants: {}",
            f.variants
                .iter()
                .map(|v| {
                    let mark = if f.variant.as_ref().is_some_and(|c| c.key == v.key) {
                        "*"
                    } else {
                        ""
                    };
                    format!("{}{mark}", variant_text(v))
                })
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for s in &f.settings {
        l.push(format!("setting: {}", setting_text(s)));
    }
    l
}

fn setting_text(s: &UserSetting) -> String {
    let name = match &s.title {
        Some(t) if t != s.label() => format!("{} ({})", printable(s.label()), printable(t)),
        _ => printable(s.label()),
    };
    let name = match &s.grouping {
        Some(g) => format!("[{}] {name}", printable(&g.path)),
        None => name,
    };
    let kind = match &s.kind {
        SettingKind::Parameter { .. } => "parameter".to_string(),
        SettingKind::Filter { comparison, .. } => format!("filter {}", printable(comparison)),
        SettingKind::Selection { items } => {
            return format!("{name}: selection: {}", items_text(items));
        }
        SettingKind::Order { items } => return format!("{name}: order: {}", items_text(items)),
        SettingKind::Filters => return format!("{name}: filter as a whole (--filter adds to it)"),
        SettingKind::Group { fields } => format!(
            "grouping {}",
            fields
                .iter()
                .map(|f| printable(f))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        SettingKind::Other(t) if t == "SettingStructure" => {
            return format!("{name}: structure (--group-add adds a grouping)");
        }
        SettingKind::Other(t) if t == "ConditionalAppearance" => {
            return format!("{name}: conditional appearance (--appearance adds to it)");
        }
        SettingKind::Other(t) => return format!("{name}: {} (not changed here)", printable(t)),
    };
    let used = if s.used { "used" } else { "not used" };
    match &s.value {
        Some(v) => format!(
            "{name}: {kind}, {used}, {}{}",
            one_line(&v.text),
            v.type_name
                .as_ref()
                .map_or_else(String::new, |t| format!(" [{}]", printable(t)))
        ),
        None => format!("{name}: {kind}, {used}"),
    }
}

fn items_text(items: &[FieldItem]) -> String {
    if items.is_empty() {
        return "-".into();
    }
    items
        .iter()
        .map(|i| match &i.field {
            Some(f) => format!(
                "{}{}{}",
                if i.used { "" } else { "-" },
                printable(f),
                i.direction.as_deref().map_or_else(String::new, |d| format!(
                    " {}",
                    printable(&d.to_lowercase())
                ))
            ),
            None => "(auto)".into(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn details_line(c: &Cell, id: u32, items: &HashMap<u32, &DetailsItem>) -> String {
    let mut parts = Vec::new();
    let mut action = None;
    let mut next = Some(id);
    let mut seen = HashSet::new();
    while let Some(i) = next {
        if !seen.insert(i) {
            break;
        }
        let Some(item) = items.get(&i) else {
            break;
        };
        if action.is_none() {
            action = item.main_action.clone();
        }
        for v in &item.values {
            let part = match &v.text {
                Some(t) => format!(
                    "{}={}{}",
                    printable(&v.field),
                    one_line(t),
                    v.type_name
                        .as_ref()
                        .map_or_else(String::new, |t| format!(" [{}]", printable(t)))
                ),
                None => printable(&v.field),
            };
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
        next = item.parent;
    }
    format!(
        "details: R{}C{} #{id}: {}{}",
        c.row + 1,
        c.column + 1,
        if parts.is_empty() {
            "-".to_string()
        } else {
            parts.join("; ")
        },
        action.map_or_else(String::new, |a| format!(" ({})", printable(&a)))
    )
}

fn dcs_json(f: &DcsForm, details: &[DetailsItem]) -> Json {
    let variant = |v: &Variant| json!({"key": v.key, "presentation": v.presentation});
    json!({
        "variant": f.variant.as_ref().map(variant),
        "variants": f.variants.iter().map(variant).collect::<Vec<_>>(),
        "settings": f.settings.iter().map(|s| {
            let items_json = |items: &[FieldItem]| {
                items
                    .iter()
                    .map(|i| json!({"field": i.field, "used": i.used, "direction": i.direction}))
                    .collect::<Vec<_>>()
            };
            let (kind, comparison, items, fields) = match &s.kind {
                SettingKind::Parameter { .. } => ("parameter".to_string(), None, None, None),
                SettingKind::Filter { comparison, .. } => {
                    ("filter".to_string(), Some(comparison.clone()), None, None)
                }
                SettingKind::Selection { items } => ("Selection".to_string(), None, Some(items_json(items)), None),
                SettingKind::Order { items } => ("Order".to_string(), None, Some(items_json(items)), None),
                SettingKind::Filters => ("Filter".to_string(), None, None, None),
                SettingKind::Group { fields } => {
                    ("StructureItemGroup".to_string(), None, None, Some(fields.clone()))
                }
                SettingKind::Other(t) => (t.clone(), None, None, None),
            };
            let mut o = json!({
                "id": s.id,
                "kind": kind,
                "name": s.name(),
                "title": s.title,
                "grouping": s.grouping.as_ref().map(|g| g.path.clone()),
                "used": s.used,
                "comparison": comparison,
                "value": s.value.as_ref().map(|v| json!({"type": v.type_name, "text": v.text})),
            });
            if let Some(m) = o.as_object_mut() {
                if let Some(items) = items {
                    m.insert("items".into(), Json::from(items));
                }
                if let Some(fields) = fields {
                    m.insert("fields".into(), json!(fields));
                }
            }
            o
        }).collect::<Vec<_>>(),
        "parameters": f.parameters.iter().map(|p| json!({
            "name": p.name, "title": p.title, "types": p.types, "visible": p.visible,
        })).collect::<Vec<_>>(),
        "fields": f.fields.iter().filter(|p| !p.folder).map(|p| json!({
            "name": p.name, "title": p.title, "types": p.types,
        })).collect::<Vec<_>>(),
        "details": details.iter().map(|d| json!({
            "id": d.id,
            "parent": d.parent,
            "values": d.values.iter().map(|v| json!({"field": v.field, "type": v.type_name, "text": v.text})).collect::<Vec<_>>(),
            "main_action": d.main_action,
        })).collect::<Vec<_>>(),
    })
}

fn one_line(s: &str) -> String {
    printable(
        &s.replace('\\', "\\\\")
            .replace("\r\n", "\\n")
            .replace(['\n', '\r'], "\\n"),
    )
}

pub(super) fn text_row(row: &[Cell]) -> String {
    let Some(last) = row
        .iter()
        .filter(|c| !c.text.is_empty())
        .map(|c| c.column)
        .max()
    else {
        return String::new();
    };
    let mut fields = vec![String::new(); last as usize + 1];
    for c in row {
        if let Some(f) = fields.get_mut(c.column as usize) {
            *f = one_line(&c.text);
        }
    }
    fields.join(" | ")
}

fn csv_lines(sheet: &Sheet) -> Vec<String> {
    sheet
        .rows()
        .into_iter()
        .map(|row| {
            let mut fields = vec![String::new(); sheet.width as usize];
            for c in row {
                if let Some(f) = fields.get_mut(c.column as usize) {
                    *f = csv_field(&c.text);
                }
            }
            let mut line = fields.join(",");
            line.push('\r');
            line
        })
        .collect()
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn report_json(view: &ReportView, sheets: &[&ReportSheet], steps: &[Step]) -> Json {
    let mut j = report_json_of(view, sheets, steps);
    let Some(o) = j.as_object_mut() else {
        return j;
    };
    if let Some(d) = &view.dcs {
        o.insert("dcs".into(), dcs_json(&d.form, &d.details));
        if let (Some(dd), Some(dcs)) =
            (&d.drilldown, o.get_mut("dcs").and_then(Json::as_object_mut))
        {
            dcs.insert(
                "drilldown".into(),
                json!({
                    "id": dd.id,
                    "field": dd.field,
                    "main_action": dd.menu.main_action,
                    "restricted": dd.menu.restricted,
                }),
            );
        }
    }
    let call_json = |c: &onec_client::FormCall| {
        json!({
            "procedure": c.procedure,
            "returned": c.returned.as_ref().map(super::values::to_json),
        })
    };
    if let Some(c) = &view.init {
        o.insert("init".into(), call_json(c));
    }
    if let Some(r) = &view.recipe {
        o.insert(
            "recipe".into(),
            json!({
                "command": r.command,
                "handler": r.handler,
                "start": r.start,
                "params": r.params.iter().map(super::values::to_json).collect::<Vec<_>>(),
                "poll": r.poll.procedure,
                "running": r.poll.running,
                "idle_handler": r.poll.idle_handler,
            }),
        );
    }
    if !view.calls.is_empty() {
        o.insert(
            "calls".into(),
            Json::Array(view.calls.iter().map(call_json).collect()),
        );
    }
    if !view.states.is_empty() {
        o.insert("states".into(), json!(view.states));
    }
    if !view.messages.is_empty() {
        o.insert(
            "messages".into(),
            Json::Array(
                view.messages
                    .iter()
                    .map(|m| json!({"text": m.text, "field": m.field}))
                    .collect(),
            ),
        );
    }
    if !view.warnings.is_empty() {
        o.insert("warnings".into(), json!(view.warnings));
    }
    j
}

fn report_json_of(view: &ReportView, sheets: &[&ReportSheet], steps: &[Step]) -> Json {
    json!({
        "form": {"id": view.form.id, "names": view.form.names},
        "attributes": view.attributes.iter().map(|a| json!({
            "position": a.position,
            "name": a.field.name,
            "name_ru": a.field.name_ru,
            "types": a.field.ty.ids,
            "object": a.object,
            "spreadsheet": a.is_spreadsheet(),
        })).collect::<Vec<_>>(),
        "sheets": sheets.iter().map(|s| json!({
            "attribute": attribute_name(view, s.position),
            "position": s.position,
            "rows": s.sheet.height,
            "columns": s.sheet.width,
            "rows_asked": s.rows_asked,
            "cells": s.sheet.cells.iter().map(|c| json!({
                "row": c.row,
                "column": c.column,
                "text": c.text,
                "details": c.details.as_ref().map(|d| json!({"type": d.type_name, "text": d.text})),
                "details_id": c.details_id,
            })).collect::<Vec<_>>(),
            "merges": s.sheet.merges.iter().map(|m| json!({
                "row": m.row, "column": m.column, "columns": m.columns, "rows": m.rows,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "steps": steps.iter().map(|s| json!({"name": s.name, "status": s.status})).collect::<Vec<_>>(),
    })
}
