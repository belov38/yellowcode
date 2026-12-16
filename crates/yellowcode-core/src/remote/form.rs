use std::io::{BufRead, Write};

use onec_client::auth::printable;
use onec_client::{
    Assign, AttrValue, CallOutcome, Called, Cell, Changed, ClientEvent, ClientOutcome, ClientRun,
    CommandRun, CurrentView, EventHandler, FormAction, FormAttr, FormCommand, FormModule,
    FormRequest, FormStep, FormTarget, FormValue, FormView, HandlerPlace, Input, ItemEvent,
    MethodPlace, ObjectChange, PropValue, Ran, Ref, ServerMethod, Session, SessionError, SetValue,
    UserMessage, Value,
};
use serde_json::{Value as Json, json};

use super::write::{Edit, add_edits};
use super::{
    Param, Shown, enum_presentation_json, open_session, presentation_json, show, steps_line, values,
};
use crate::Result;
use crate::output::Out;

pub const UNKNOWN_EXIT: i32 = 3;

pub const NEEDS_ANSWER_EXIT: i32 = 4;

pub const UNSUPPORTED_EXIT: i32 = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum FormEdit {
    Edit(Edit),
    Json { name: String, value: Value },
}

impl FormEdit {
    pub fn parse_json(arg: &str) -> std::result::Result<FormEdit, String> {
        match arg.split_once('=') {
            Some((name, j)) if !name.trim().is_empty() => Ok(FormEdit::Json {
                name: name.trim().to_string(),
                value: super::parse_param_json(j)?,
            }),
            _ => Err(format!("not a change: {arg:?} (Реквизит=<typed JSON>)")),
        }
    }
}

#[derive(Debug, Clone)]
pub enum FormRun {
    Command(String),
    Event {
        target: String,
        page: Option<String>,
        text: Option<String>,
    },
    Call {
        name: String,
        params: Vec<Param>,
    },
    Close(Option<Param>),
    Choose(Param),
}

#[derive(Debug, Clone)]
pub struct FormCall {
    pub edits: Vec<FormEdit>,
    pub run: FormRun,
    pub in_form: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FormCommandRequest {
    pub login: super::Login,
    pub form: Option<String>,
    pub reference: Option<Ref>,
    pub ext_proc: Option<String>,
    pub calls: Vec<FormCall>,
    pub json: bool,
    pub presentations: bool,
    pub init: Option<super::InitCall>,
    pub selections: Vec<super::client::Selection>,
    pub answers: super::client::Answers,
    pub idle: super::client::IdleOptions,
    pub start: super::client::StartMode,
    pub documents: bool,
}

fn change_of(edits: &[FormEdit]) -> std::result::Result<ObjectChange, String> {
    let mut change = ObjectChange::default();
    let plain: Vec<Edit> = edits
        .iter()
        .filter_map(|e| match e {
            FormEdit::Edit(e) => Some(e.clone()),
            FormEdit::Json { .. } => None,
        })
        .collect();
    add_edits(&mut change, &plain, None)?;
    for e in edits {
        if let FormEdit::Json { name, value } = e {
            change.set.push(Assign {
                name: name.clone(),
                input: Input::Value(value.clone()),
            });
        }
    }
    Ok(change)
}

pub(super) fn run(
    r: FormCommandRequest,
    out: &mut Out,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32> {
    let target = match (&r.reference, &r.form, &r.ext_proc) {
        (Some(_), _, Some(_)) => {
            return Err("--ext-proc opens a form by --form, not by --ref".into());
        }
        (Some(reference), key, None) => FormTarget::Object {
            reference: reference.clone(),
            key: key.clone(),
        },
        (None, Some(key), Some(processor)) => FormTarget::External {
            key: key.clone(),
            processor: processor.clone(),
        },
        (None, Some(key), None) => FormTarget::Form(key.clone()),
        (None, None, _) => return Err("--form or --ref is needed".into()),
    };
    let mut steps = Vec::new();
    let mut in_form = Vec::new();
    for c in &r.calls {
        let change = change_of(&c.edits)?;
        if let Some(form) = &c.in_form {
            let Some(at) = steps.len().checked_sub(1) else {
                return Err(
                    "--in-form follows the --command whose client code opens the form".into(),
                );
            };
            let action = match &c.run {
                FormRun::Command(name) => super::client::InFormAction::Command(name.clone()),
                FormRun::Close(v) => {
                    super::client::InFormAction::Close(v.as_ref().map(|Param(v)| v.clone()))
                }
                FormRun::Choose(Param(v)) => super::client::InFormAction::Choose(v.clone()),
                FormRun::Call { .. } => {
                    return Err("--call is not run in a form the code opened: use --command".into());
                }
                FormRun::Event { .. } => {
                    return Err(
                        "--event is not run in a form the code opened (not implemented): use --command".into(),
                    );
                }
            };
            in_form.push((
                at,
                super::client::InFormStep {
                    form: form.clone(),
                    change,
                    action,
                },
            ));
            continue;
        }
        let action = match &c.run {
            FormRun::Command(name) => FormAction::Command(name.clone()),
            FormRun::Event { target, page, text } => FormAction::Event {
                target: target.clone(),
                page: page.clone(),
                text: text.clone(),
            },
            FormRun::Call { name, params } => FormAction::Call {
                name: name.clone(),
                params: params.iter().map(|Param(v)| v.clone()).collect(),
            },
            FormRun::Close(_) | FormRun::Choose(_) => {
                return Err(
                    "--close and --choose act in a form the code opened: put --in-form before them"
                        .into(),
                );
            }
        };
        steps.push(FormStep { change, action });
    }
    let opts = super::client::ClientOptions {
        answers: r.answers.clone(),
        in_form,
        selections: r.selections.clone(),
        idle: r.idle.clone(),
        coverage: Default::default(),
        observe: false,
        start: r.start,
        connection: super::client::connection_of(&r.login.url),
        documents: r.documents,
    };
    let req = FormRequest { target, steps };
    let (session, login) = open_session(&r.login, input)?;
    let presentations = r.presentations;
    let init = r.init.clone();
    let (session, outcome, shown) = super::on_value_stack(move || {
        let mut session = session;
        let outcome = match super::start(&mut session, login, init.as_ref()) {
            Ok(init) => {
                let (s, view) = super::client::run_form(session, &req, &opts);
                session = s;
                view.map(|v| (init, v))
            }
            Err(e) => Err(e),
        };
        let shown = match &outcome {
            Ok((_, v)) if presentations => Some(ask(&mut session, v).map_err(|e| e.to_string())),
            _ => None,
        };
        let _ = session.logout();
        (session, outcome, shown)
    })?;
    let (init, view) = match outcome {
        Ok(v) => v,
        Err(e) => return super::session_failed(&r.login.user, e, &session, r.json, out, err),
    };
    let (pres, pres_error) = match shown {
        None => (None, None),
        Some(Ok(p)) => (Some(p), None),
        Some(Err(e)) => (None, Some(e)),
    };
    let unknown = view
        .calls
        .iter()
        .find_map(|c| match &c.outcome {
            CallOutcome::Unknown(t) => Some(t.clone()),
            _ => None,
        })
        .or_else(|| {
            view.clients.iter().find_map(|c| match &c.outcome {
                ClientOutcome::Unknown(t) => Some(t.clone()),
                _ => None,
            })
        });
    let failed = view
        .calls
        .iter()
        .filter(|c| !c.client)
        .find_map(|c| match &c.outcome {
            CallOutcome::Failed { reason, text, .. } => Some(format!(
                "the call {} failed on the server: {}{}",
                c.method,
                reason.as_ref().map_or(String::new(), |r| format!("{r}: ")),
                printable(text)
            )),
            _ => None,
        });
    let server_failed = failed.is_some();
    let failed = failed.or_else(|| view.clients.iter().find_map(client_failure));
    let refused = view
        .refused
        .as_ref()
        .map(|t| format!("refused before the call: {}", printable(t)));
    if r.json {
        let mut j = view_json(&view);
        match (&pres, &pres_error) {
            (Some(p), _) => put(&mut j, "presentations", presentations_json(p)),
            (None, Some(e)) => put(&mut j, "presentations_error", json!(e)),
            (None, None) => {}
        }
        put(&mut j, "steps", steps_json(&session));
        if let Some(c) = &init {
            put(&mut j, "init", super::init_json(c));
        }
        if let Some(u) = &unknown {
            put(&mut j, "outcome", json!({ "unknown": { "text": u } }));
        }
        writeln!(out, "{}", serde_json::to_string_pretty(&j)?)?;
    } else {
        for line in init.iter().map(super::init_line) {
            writeln!(out, "{line}")?;
        }
        let target = report_target(&r);
        for line in view_lines_for(&view, pres.as_ref(), Some(&target)) {
            writeln!(out, "{line}")?;
        }
        let status = match (&unknown, failed.is_some() || refused.is_some()) {
            (Some(_), _) => "UNKNOWN",
            (None, true) => "FAIL",
            (None, false) => "OK",
        };
        writeln!(out, "RESULT {status} {}", steps_line(&session))?;
    }
    for w in view.warnings.iter().chain(
        view.clients
            .iter()
            .flat_map(|c| c.forms.iter().flat_map(|f| f.warnings.iter())),
    ) {
        writeln!(err, "warning: {}", printable(w))?;
    }
    if let Some(e) = &pres_error {
        writeln!(err, "warning: presentations not shown: {e}")?;
    }
    if let Some(u) = unknown {
        writeln!(
            err,
            "yellowcode: the call was sent and its outcome is not known ({}); the method may have run on the server",
            printable(&u)
        )?;
        return Ok(UNKNOWN_EXIT);
    }
    let stopped = view.clients.iter().find_map(|c| match &c.outcome {
        _ if server_failed || refused.is_some() || (c.command.is_empty() && c.event.is_none()) => {
            None
        }
        ClientOutcome::NeedsAnswer { .. } => Some((NEEDS_ANSWER_EXIT, c)),
        ClientOutcome::Unsupported { .. } => Some((UNSUPPORTED_EXIT, c)),
        _ => None,
    });
    if let Some((code, c)) = stopped {
        if let Some(f) = client_failure(c) {
            writeln!(err, "yellowcode: {f}")?;
        }
        return Ok(code);
    }
    match failed.or(refused) {
        Some(f) => Err(f.into()),
        None => Ok(0),
    }
}

fn values_of(v: &FormView) -> Vec<&Value> {
    fn form_value(x: &FormValue) -> Option<&Cell> {
        match x {
            FormValue::Cell(c) => Some(c),
            FormValue::Period(_) => None,
        }
    }
    let mut cells: Vec<&Cell> = Vec::new();
    for a in &v.attributes {
        match &a.value {
            AttrValue::Cell(c) => cells.push(c),
            AttrValue::Object { fields, tables } => {
                cells.extend(fields.iter().map(|(_, c)| c));
                cells.extend(tables.iter().flat_map(|(_, _, r)| r.iter().flatten()));
            }
            AttrValue::Rows { rows, .. } => cells.extend(rows.iter().flatten()),
            _ => {}
        }
    }
    for c in &v.calls {
        for s in &c.set {
            cells.extend(s.old.iter().chain(&s.new).filter_map(form_value));
        }
        let changed = match &c.outcome {
            CallOutcome::Done { ret, changed } => {
                cells.extend(ret);
                changed.as_slice()
            }
            CallOutcome::Failed { changed, .. } => changed.as_slice(),
            CallOutcome::Unknown(_) => &[],
        };
        for x in changed {
            match x {
                Changed::Value { old, new, .. } => cells.extend(
                    old.iter()
                        .chain(std::iter::once(new))
                        .filter_map(form_value),
                ),
                Changed::Rows { rows, .. } => cells.extend(rows.iter().flat_map(|(_, r)| r)),
                _ => {}
            }
        }
    }
    for r in &v.clients {
        for s in &r.pending {
            cells.extend(s.old.iter().chain(&s.new).filter_map(form_value));
        }
    }
    let mut out: Vec<&Value> = cells
        .into_iter()
        .filter_map(|c| match c {
            Cell::Value(v) => Some(v),
            Cell::Raw(_) => None,
        })
        .collect();
    out.extend(v.calls.iter().flat_map(|c| c.params.iter()));
    for f in v.clients.iter().flat_map(|c| c.forms.iter()) {
        out.extend(values_of(f));
    }
    for r in &v.clients {
        out.extend(r.events.iter().filter_map(|e| match e {
            ClientEvent::Module { ret: Some(v), .. } => Some(v),
            _ => None,
        }));
    }
    out
}

fn ask(session: &mut Session, v: &FormView) -> std::result::Result<Shown, SessionError> {
    let values = values_of(v);
    let refs = session.presentations(&onec_client::refs::collect(values.iter().copied()))?;
    let enums = session.enum_presentations(&onec_client::enums::collect(values.iter().copied()))?;
    Ok(Shown { refs, enums })
}

fn presentations_json(p: &Shown) -> Json {
    Json::Array(
        p.refs
            .items()
            .iter()
            .map(|(r, x)| presentation_json(r, x))
            .chain(
                p.enums
                    .items()
                    .iter()
                    .map(|(e, x)| enum_presentation_json(e, x)),
            )
            .collect(),
    )
}

fn put(j: &mut Json, key: &str, value: Json) {
    if let Some(o) = j.as_object_mut() {
        o.insert(key.to_string(), value);
    }
}

fn steps_json(session: &onec_client::Session) -> Json {
    json!(
        session
            .steps()
            .iter()
            .map(|s| json!({ "name": s.name, "status": s.status }))
            .collect::<Vec<_>>()
    )
}

fn cell_text(c: &Cell, inner: bool, pres: Option<&Shown>) -> String {
    match c {
        Cell::Value(onec_client::Value::String(t)) if !inner => printable(t),
        Cell::Value(v) => show(v, inner, pres),
        Cell::Raw(t) => format!("raw:{t:?}"),
    }
}

fn value_text(v: &FormValue, inner: bool, pres: Option<&Shown>) -> String {
    match v {
        FormValue::Cell(c) => cell_text(c, inner, pres),
        FormValue::Period(p) => format!("period:{}", printable(&p.to_string())),
    }
}

fn row_text(cells: &[Cell], pres: Option<&Shown>) -> String {
    cells
        .iter()
        .map(|c| cell_text(c, true, pres))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn columns_text(columns: &[onec_client::FormField]) -> String {
    columns
        .iter()
        .map(|c| printable(c.display_name()))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn rows_lines(
    head: String,
    columns: &[onec_client::FormField],
    rows: &[Vec<Cell>],
    pres: Option<&Shown>,
    l: &mut Vec<String>,
) {
    l.push(format!("{head}: {} rows", rows.len()));
    if !rows.is_empty() {
        l.push(format!("    {}", columns_text(columns)));
        l.extend(rows.iter().map(|r| format!("    {}", row_text(r, pres))));
    }
}

fn attribute_lines(a: &FormAttr, pres: Option<&Shown>, l: &mut Vec<String>) {
    let name = printable(a.attribute.field.display_name());
    match &a.value {
        AttrValue::Cell(c) => l.push(format!("attribute: {name}: {}", cell_text(c, false, pres))),
        AttrValue::Period(p) => l.push(format!(
            "attribute: {name}: period:{}",
            printable(&p.to_string())
        )),
        AttrValue::Sheet => l.push(format!("attribute: {name}: (spreadsheet document)")),
        AttrValue::Other(_) => l.push(format!("attribute: {name}: (a value not shown)")),
        AttrValue::Rows { columns, rows } => {
            rows_lines(format!("attribute: {name}"), columns, rows, pres, l);
        }
        AttrValue::Object { fields, tables } => {
            l.push(format!(
                "attribute: {name}{}",
                if a.main { " (main)" } else { "" }
            ));
            for (f, c) in fields {
                l.push(format!(
                    "  {name}.{}: {}",
                    printable(f.display_name()),
                    cell_text(c, false, pres)
                ));
            }
            for (t, columns, rows) in tables {
                rows_lines(
                    format!("  {name}.{}", printable(t.display_name())),
                    columns,
                    rows,
                    pres,
                    l,
                );
            }
        }
    }
}

fn place_text(p: MethodPlace) -> &'static str {
    match p {
        MethodPlace::Server => "server",
        MethodPlace::ServerWithoutContext => "server without context",
    }
}

fn method_line(m: &ServerMethod) -> String {
    let optional = m.params.saturating_sub(m.required);
    format!(
        "method: {} {}({}{}) {}",
        if m.function { "function" } else { "procedure" },
        printable(&m.name),
        m.params,
        if optional > 0 {
            format!(", {optional} optional")
        } else {
            String::new()
        },
        place_text(m.place)
    )
}

fn command_line(c: &FormCommand) -> String {
    let name = printable(&c.name);
    match &c.run {
        CommandRun::Server(m) => format!("command: {name}: server (handler {})", printable(m)),
        CommandRun::ClientCallsServer { handler, method } => format!(
            "command: {name}: server (client handler {} calls {})",
            printable(handler),
            printable(method)
        ),
        CommandRun::Client {
            handler,
            calls,
            reason,
        } => {
            let handler = handler
                .as_ref()
                .map_or(String::new(), |h| format!(" (handler {})", printable(h)));
            let calls = if calls.is_empty() {
                String::new()
            } else {
                format!(
                    "; calls {}",
                    calls
                        .iter()
                        .map(|c| printable(c))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            format!(
                "command: {name}: client{handler}: {}{calls}",
                printable(reason)
            )
        }
    }
}

fn module_lines(m: &FormModule, l: &mut Vec<String>) {
    l.push(format!(
        "module: {} (its text: remote modules --out <dir> --id <part>)",
        printable(&m.name)
    ));
    l.push(format!("module part: client {}", printable(&m.context)));
    if let Some(wo) = &m.without_context {
        l.push(format!("module part: out of context {}", printable(wo)));
    }
}

fn handler_lines(h: &EventHandler, target: Option<&str>, l: &mut Vec<String>) {
    let event = match h.item_shown() {
        Some(i) => format!("{}.{}", printable(i), printable(h.event_name())),
        None => printable(h.event_name()).to_string(),
    };
    let mut place = match &h.place {
        HandlerPlace::Server => "server".to_string(),
        HandlerPlace::Client => "client".to_string(),
        HandlerPlace::Unknown(r) => format!("not known: {}", printable(r)),
    };
    if let (Some(_), Some(item)) = (&h.path, &h.item) {
        place.push_str(&format!(", item {}", printable(item)));
    }
    let ext = h
        .call_type
        .as_ref()
        .map_or(String::new(), |c| format!(", extension {}", printable(c)));
    let calls = if h.calls.is_empty() {
        String::new()
    } else {
        format!(
            "; calls {}",
            h.calls
                .iter()
                .map(|c| printable(c))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    l.push(format!(
        "event: {event} -> {} ({place}{ext}){calls}",
        printable(&h.handler)
    ));
    for r in &h.reports {
        let read = match target {
            Some(t) => format!(
                "remote report {t} --call {} --attribute {}",
                shell_word(&r.method),
                shell_word(&r.attribute)
            ),
            None => format!(
                "remote report with the same --form/--ref, --call {} --attribute {}",
                printable(&r.method),
                printable(&r.attribute)
            ),
        };
        l.push(format!(
            "report: {} <- {} (the page change calls it by the client code; remote form --call {} shows what it \
             changes): {read}",
            printable(&r.attribute),
            printable(&r.method),
            printable(&r.method),
        ));
    }
}

fn shell_word(w: &str) -> String {
    let plain = !w.is_empty()
        && w.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, '_' | '.' | ':' | '/' | '-' | '=' | ',' | '@')
        });
    if plain {
        w.to_string()
    } else {
        format!("'{}'", w.replace('\'', "'\\''"))
    }
}

fn report_target(r: &FormCommandRequest) -> String {
    let mut t = vec![shell_word(&r.login.url)];
    if let Some(u) = &r.login.user {
        t.push(format!("--user {}", shell_word(u)));
    }
    if let super::Password::Env(n) = &r.login.password {
        t.push(format!("--password-env {}", shell_word(n)));
    }
    if r.login.strong {
        t.push("--strong-password".to_string());
    }
    if let Some(w) = &r.login.worker {
        t.push(format!("--worker {}", shell_word(w)));
    }
    if let Some(reference) = &r.reference {
        t.push(format!(
            "--ref {}",
            shell_word(&format!("{}({})", reference.type_name(), reference.uuid()))
        ));
    }
    if let Some(f) = &r.form {
        t.push(format!("--form {}", shell_word(f)));
    }
    t.join(" ")
}

fn handler_json(h: &EventHandler) -> Json {
    let (place, reason) = match &h.place {
        HandlerPlace::Server => ("server", None),
        HandlerPlace::Client => ("client", None),
        HandlerPlace::Unknown(r) => ("unknown", Some(r)),
    };
    json!({
        "item": h.item,
        "event": h.event,
        "event_en": h.event_en,
        "event_id": h.event_id,
        "handler": h.handler,
        "call_type": h.call_type,
        "place": place,
        "reason": reason,
        "calls": h.calls,
        "path": h.path,
        "reports": h
            .reports
            .iter()
            .map(|r| json!({ "method": r.method, "attribute": r.attribute }))
            .collect::<Vec<_>>(),
    })
}

fn set_line(s: &SetValue, pres: Option<&Shown>) -> String {
    let old = s.old.as_ref().map_or(String::new(), |c| {
        format!("{} -> ", value_text(c, true, pres))
    });
    let new = match &s.new {
        Some(v) => value_text(v, true, pres),
        None if s.path.ends_with(']') && !s.path.contains("[+") => "(removed)".to_string(),
        None if s.path.ends_with(']') => "(added)".to_string(),
        None => "(cleared)".to_string(),
    };
    format!("set: {}: {old}{new}", printable(&s.path))
}

fn changed_lines(c: &Changed, call: &Called, pres: Option<&Shown>, l: &mut Vec<String>) {
    match c {
        Changed::Value { path, old, new } => {
            let old = old.as_ref().map_or(String::new(), |c| {
                format!("{} -> ", value_text(c, true, pres))
            });
            l.push(format!(
                "changed: {}: {old}{}",
                printable(path),
                value_text(new, true, pres)
            ));
        }
        Changed::Rows {
            path,
            count,
            columns,
            rows,
        } => {
            l.push(format!(
                "changed: {}: {count} rows, {} given",
                printable(path),
                rows.len()
            ));
            if !rows.is_empty() {
                l.push(format!("  N | {}", columns_text(columns)));
                l.extend(
                    rows.iter()
                        .map(|(i, r)| format!("  {} | {}", i + 1, row_text(r, pres))),
                );
            }
        }
        Changed::Sheet { path } => l.push(format!(
            "changed: {}: (spreadsheet document; read it with remote report, the same --form/--ref and --call {}{} \
             --attribute {})",
            printable(path),
            printable(&call.method),
            if call.params.is_empty() {
                ""
            } else {
                " (with the same parameters)"
            },
            printable(path)
        )),
        Changed::Other { path } => {
            l.push(format!("changed: {}: (a value not shown)", printable(path)))
        }
    }
}

fn message_line(m: &UserMessage) -> String {
    match &m.field {
        Some(f) => format!("message: [{}] {}", printable(f), printable(&m.text)),
        None => format!("message: {}", printable(&m.text)),
    }
}

pub(super) fn view_lines_for(
    v: &FormView,
    pres: Option<&Shown>,
    target: Option<&str>,
) -> Vec<String> {
    let mut l = vec![format!("form: {}", printable(&v.form_id))];
    if let Some(n) = v.names.last() {
        l.push(format!("name: {}", printable(n)));
    }
    if let Some(t) = &v.title {
        l.push(format!("title: {}", printable(t)));
    }
    if v.read_only {
        l.push("read only: the user may not change the data of the form".to_string());
    }
    for a in &v.attributes {
        attribute_lines(a, pres, &mut l);
    }
    l.extend(v.methods.iter().map(method_line));
    l.extend(v.commands.iter().map(command_line));
    if let Some(m) = &v.module {
        module_lines(m, &mut l);
    }
    for h in &v.handlers {
        handler_lines(h, target, &mut l);
    }
    l.extend(
        v.opening_messages
            .iter()
            .map(|m| message_line(m).replacen("message:", "message (opening):", 1)),
    );
    if v.runs.is_empty() {
        for c in &v.calls {
            call_lines(c, pres, &mut l);
        }
    }
    for r in &v.runs {
        match *r {
            Ran::Call(i) => {
                if let Some(c) = v.calls.get(i) {
                    call_lines(c, pres, &mut l);
                }
            }
            Ran::Client(i) => {
                if let Some(c) = v.clients.get(i) {
                    client_lines(c, v, pres, &mut l);
                }
            }
        }
    }
    for d in &v.documents {
        document_lines(v, d, &mut l);
    }
    l.extend(v.items.iter().map(|e| item_line(e, pres)));
    if let Some(c) = &v.current {
        current_lines(c, pres, &mut l);
    }
    if let Some(r) = &v.refused {
        l.push(format!("refused: {}", printable(r)));
    }
    l.extend(
        v.not_run
            .iter()
            .map(|s| format!("not run: {}", printable(s))),
    );
    l
}

const DOCUMENT_ROWS: usize = 200;

fn attribute_at(v: &FormView, position: usize) -> String {
    v.attributes
        .iter()
        .find(|a| a.attribute.position == position)
        .map_or_else(
            || format!("#{position}"),
            |a| a.attribute.field.display_name().to_string(),
        )
}

fn document_lines(v: &FormView, d: &onec_client::ReportSheet, l: &mut Vec<String>) {
    l.push(format!(
        "document: {}: {} rows, {} columns",
        printable(&attribute_at(v, d.position)),
        d.sheet.height,
        d.sheet.width
    ));
    let rows = d.sheet.rows();
    for row in rows.iter().take(DOCUMENT_ROWS) {
        l.push(format!("  {}", super::report::text_row(row)));
    }
    if rows.len() > DOCUMENT_ROWS {
        l.push(format!(
            "  ... {} more rows (remote report with the same --form/--ref and --call reads the whole document)",
            rows.len() - DOCUMENT_ROWS
        ));
    }
}

fn document_json(v: &FormView, d: &onec_client::ReportSheet) -> Json {
    let all = d.sheet.rows();
    let rows: Vec<Vec<String>> = all
        .iter()
        .take(DOCUMENT_ROWS)
        .map(|r| {
            super::report::text_row(r)
                .split(" | ")
                .map(str::to_string)
                .collect()
        })
        .collect();
    json!({
        "attribute": attribute_at(v, d.position),
        "rows_count": d.sheet.height,
        "columns_count": d.sheet.width,
        "rows": rows,
        "truncated": all.len() > DOCUMENT_ROWS,
    })
}

fn prop_text(p: &PropValue, pres: Option<&Shown>) -> String {
    match p {
        PropValue::Bool(b) => b.to_string(),
        PropValue::Text(t) => format!("{:?}", printable(t.as_deref().unwrap_or(""))),
        PropValue::List(l) => format!(
            "[{}]",
            l.items()
                .iter()
                .map(|i| show(&i.value, true, pres))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        PropValue::Value(Some(v)) => show(v, true, pres),
        PropValue::Value(None) => "Неопределено".to_string(),
        PropValue::Period(Some(p)) => p.to_string(),
        PropValue::Period(None) => "Неопределено".to_string(),
    }
}

fn item_line(e: &ItemEvent, pres: Option<&Shown>) -> String {
    match e {
        ItemEvent::Changed {
            item,
            property,
            before,
            after,
            by_server,
            sent,
        } => {
            let by = match (by_server, sent) {
                (true, _) => "server",
                (false, true) => "client",
                (false, false) => "client, kept on the client",
            };
            if property.ends_with("()") {
                return format!(
                    "item: {}.{} (client: not sent, the client shows nothing)",
                    printable(item),
                    printable(property)
                );
            }
            let before = match before {
                PropValue::Value(None) if !by_server && !sent => String::new(),
                b => format!("{} -> ", prop_text(b, pres)),
            };
            format!(
                "item: {}.{}: {before}{} ({by})",
                printable(item),
                printable(property),
                prop_text(after, pres)
            )
        }
        ItemEvent::Created {
            item,
            tag,
            kind,
            parent,
        } => format!(
            "item: +{} ({}{}){} (server)",
            printable(item),
            printable(tag.as_deref().unwrap_or("?")),
            kind.as_ref()
                .map_or(String::new(), |k| format!(" {}", printable(k))),
            parent
                .as_ref()
                .map_or(String::new(), |p| format!(" in {}", printable(p)))
        ),
    }
}

fn current_lines(c: &CurrentView, pres: Option<&Shown>, l: &mut Vec<String>) {
    if let Some(i) = &c.item {
        l.push(format!("current: item {}", printable(i)));
    }
    for (g, p) in &c.pages {
        l.push(format!("current: page {}: {}", printable(g), printable(p)));
    }
    for t in &c.tables {
        let row = t.row.as_ref().map_or("Неопределено".to_string(), |r| {
            show(r, true, pres)
        });
        let selected: Vec<String> = t.selected.iter().map(|r| show(r, true, pres)).collect();
        l.push(format!(
            "current: table {}: row {row}{}, selected [{}]",
            printable(&t.table),
            t.column
                .as_ref()
                .map_or(String::new(), |c| format!(", column {}", printable(c))),
            selected.join(", ")
        ));
    }
}

fn prop_json(p: &PropValue) -> Json {
    match p {
        PropValue::Bool(b) => json!(b),
        PropValue::Text(t) => json!(t),
        PropValue::List(l) => json!(
            l.items()
                .iter()
                .map(|i| values::to_json(&i.value))
                .collect::<Vec<_>>()
        ),
        PropValue::Value(v) => v.as_ref().map_or(Json::Null, values::to_json),
        PropValue::Period(p) => p.as_ref().map_or(Json::Null, |p| json!(p.to_string())),
    }
}

fn item_json(e: &ItemEvent) -> Json {
    match e {
        ItemEvent::Changed {
            item,
            property,
            before,
            after,
            by_server,
            sent,
        } => json!({
            "name": item,
            "property": property,
            "before": prop_json(before),
            "after": prop_json(after),
            "by": if *by_server { "server" } else { "client" },
            "sent": *by_server || *sent,
        }),
        ItemEvent::Created {
            item,
            tag,
            kind,
            parent,
        } => json!({ "created": { "name": item, "tag": tag, "kind": kind, "parent": parent } }),
    }
}

fn current_json(c: &CurrentView) -> Json {
    json!({
        "item": c.item,
        "pages": c.pages.iter().map(|(g, p)| json!({ "pages": g, "page": p })).collect::<Vec<_>>(),
        "tables": c.tables.iter().map(|t| json!({
            "table": t.table,
            "row": t.row.as_ref().map_or(Json::Null, values::to_json),
            "column": t.column,
            "selected": t.selected.iter().map(values::to_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn at_text(module: Option<&str>, line: Option<u32>) -> String {
    match (module, line) {
        (Some(m), Some(n)) => format!(" ({}, line {n})", printable(m)),
        (Some(m), None) => format!(" ({})", printable(m)),
        (None, Some(n)) => format!(" (line {n})"),
        (None, None) => String::new(),
    }
}

fn callback_kind(k: &onec_client::CallbackKind) -> String {
    match k {
        onec_client::CallbackKind::Notify => "notify".to_string(),
        onec_client::CallbackKind::Queued => "queued".to_string(),
        onec_client::CallbackKind::Idle { run } => format!("idle #{run}"),
        onec_client::CallbackKind::Resumed => "after Ждать".to_string(),
    }
}

fn ms_text(ms: u64) -> String {
    if ms.is_multiple_of(1000) {
        format!("{} s", ms / 1000)
    } else {
        let s = format!("{:.3}", ms as f64 / 1000.0);
        format!("{} s", s.trim_end_matches('0'))
    }
}

fn client_failure(c: &ClientRun) -> Option<String> {
    let of = match &c.event {
        Some(e) => format!("the event {}", printable(e)),
        None if c.command.is_empty() => return None,
        None => format!("the command {}", printable(&c.command)),
    };
    let h = printable(&c.handler);
    match &c.outcome {
        ClientOutcome::Failed {
            text, module, line, ..
        } => Some(format!(
            "the client handler {h} of {of} failed: {}{}",
            printable(text),
            at_text(Some(module), Some(*line))
        )),
        ClientOutcome::Refused { text, module, line } => Some(format!(
            "the client handler {h} of {of} was stopped: {}{}",
            printable(text),
            at_text(module.as_deref(), *line)
        )),
        ClientOutcome::NeedsAnswer { text, module, line } => Some(format!(
            "the client handler {h} of {of} needs an answer: {}{}",
            printable(text),
            at_text(module.as_deref(), *line)
        )),
        ClientOutcome::Unsupported { text, module, line } => Some(format!(
            "the client handler {h} of {of} reached what a client without a user does not do: {}{}",
            printable(text),
            at_text(Some(module), Some(*line))
        )),
        ClientOutcome::Done | ClientOutcome::Unknown(_) => None,
    }
}

pub(super) fn client_lines(c: &ClientRun, v: &FormView, pres: Option<&Shown>, l: &mut Vec<String>) {
    l.push(if let Some(e) = &c.event {
        format!(
            "client: event {} (handler {})",
            printable(e),
            printable(&c.handler)
        )
    } else if !c.command.is_empty() {
        format!(
            "client: command {} (handler {})",
            printable(&c.command),
            printable(&c.handler)
        )
    } else if super::client::is_start_handler(&c.handler) {
        format!("client: start ({})", printable(&c.handler))
    } else {
        format!("client: opening (handler {})", printable(&c.handler))
    });
    for e in &c.events {
        match e {
            ClientEvent::Call(i) => {
                if let Some(x) = v.calls.get(*i) {
                    call_lines(x, pres, l);
                }
            }
            ClientEvent::Module {
                module,
                method,
                ret,
                failed,
            } => {
                let name = format!("{}.{}", printable(module), printable(method));
                l.push(match (ret, failed) {
                    (_, Some(f)) => format!("module call: {name}: failed: {}", printable(f)),
                    (Some(r), None) => {
                        format!("module call: {name}: return: {}", show(r, true, pres))
                    }
                    (None, None) => format!("module call: {name}"),
                });
            }
            ClientEvent::Output { kind, text } if text.is_empty() => {
                l.push(format!("shown: {}", printable(kind)));
            }
            ClientEvent::Output { kind, text } => {
                l.push(format!("shown: {}: {}", printable(kind), printable(text)));
            }
            ClientEvent::Dialog {
                kind,
                text,
                answer,
                by,
                ..
            } => l.push(format!(
                "dialog: {}: {} -> {} ({})",
                printable(kind),
                printable(text),
                printable(answer),
                printable(by)
            )),
            ClientEvent::Form {
                what,
                form,
                name,
                detail,
            } => {
                let at = if *form == 0 {
                    printable(name).to_string()
                } else {
                    format!("{} {}", form, printable(name))
                };
                l.push(match detail {
                    Some(d) => format!("form {}: {at}: {}", printable(what), printable(d)),
                    None => format!("form {}: {at}", printable(what)),
                });
            }
            ClientEvent::FormCall { form, call } => {
                if let Some(x) = form
                    .checked_sub(1)
                    .and_then(|i| c.forms.get(i))
                    .and_then(|f| f.calls.get(*call))
                {
                    let mut lines = Vec::new();
                    call_lines(x, pres, &mut lines);
                    l.extend(lines.into_iter().map(|x| format!("form {form}: {x}")));
                }
            }
            ClientEvent::Callback {
                kind,
                procedure,
                module,
            } => l.push(format!(
                "callback: {} {}{}",
                callback_kind(kind),
                printable(procedure),
                at_text(
                    Some(module).filter(|m| !m.is_empty()).map(String::as_str),
                    None
                )
            )),
            ClientEvent::CallbackFailed {
                procedure,
                text,
                module,
                line,
            } => l.push(format!(
                "callback failed: {}: {}{} (the caller gets «Непредвиденная ошибка»)",
                printable(procedure),
                printable(text),
                at_text(module.as_deref(), *line)
            )),
            ClientEvent::IdleLeft {
                procedure,
                module,
                interval_ms,
                once,
                due_ms,
                skipped,
            } => l.push(format!(
                "idle {}: {} ({}), {} {}, due in {}",
                if *skipped { "skipped" } else { "left" },
                printable(procedure),
                printable(module),
                if *once { "once after" } else { "every" },
                ms_text(*interval_ms),
                ms_text(*due_ms)
            )),
            ClientEvent::AwaitLeft { procedure, module } => l.push(format!(
                "await left: {} ({}): the promise it waits for was not settled",
                printable(procedure),
                printable(module)
            )),
        }
    }
    l.extend(
        c.pending
            .iter()
            .map(|s| set_line(s, pres).replacen("set:", "changed (on the client):", 1)),
    );
    l.push(match &c.outcome {
        ClientOutcome::Done => "client: done".to_string(),
        ClientOutcome::Failed {
            text, module, line, ..
        } => format!(
            "client failed: {}{}",
            printable(text),
            at_text(Some(module), Some(*line))
        ),
        ClientOutcome::Refused { text, module, line } => format!(
            "client refused: {}{}",
            printable(text),
            at_text(module.as_deref(), *line)
        ),
        ClientOutcome::Unknown(t) => format!("unknown: {}", printable(t)),
        ClientOutcome::NeedsAnswer { text, module, line } => format!(
            "client needs an answer: {}{}",
            printable(text),
            at_text(module.as_deref(), *line)
        ),
        ClientOutcome::Unsupported { text, module, line } => format!(
            "client unsupported: {}{}",
            printable(text),
            at_text(Some(module), Some(*line))
        ),
    });
}

fn call_lines(c: &Called, pres: Option<&Shown>, l: &mut Vec<String>) {
    {
        l.extend(c.set.iter().map(|s| set_line(s, pres)));
        l.push(format!(
            "call: {} ({}{})",
            printable(&c.method),
            place_text(c.place),
            c.command
                .as_ref()
                .filter(|n| !n.is_empty())
                .map_or(String::new(), |n| format!(", command {}", printable(n)))
        ));
        l.extend(
            c.params
                .iter()
                .enumerate()
                .map(|(i, p)| format!("param {}: {}", i + 1, show(p, true, pres))),
        );
        match &c.outcome {
            CallOutcome::Done { ret, changed } => {
                if let Some(r) = ret {
                    l.push(format!("return: {}", cell_text(r, true, pres)));
                }
                for x in changed {
                    changed_lines(x, c, pres, l);
                }
            }
            CallOutcome::Failed {
                reason,
                text,
                changed,
                ..
            } => {
                l.push(format!(
                    "failed: {}{}",
                    reason.as_ref().map_or(String::new(), |r| format!("{r}: ")),
                    printable(text)
                ));
                for x in changed {
                    let mut one = Vec::new();
                    changed_lines(x, c, pres, &mut one);
                    if let Some(first) = one.first_mut() {
                        *first = first.replacen("changed:", "changed (after the exception):", 1);
                    }
                    l.extend(one);
                }
            }
            CallOutcome::Unknown(t) => l.push(format!("unknown: {}", printable(t))),
        }
        l.extend(c.messages.iter().map(message_line));
    }
}

fn cell_json(c: &Cell) -> Json {
    match c {
        Cell::Value(v) => values::to_json(v),
        Cell::Raw(t) => json!({ "raw": t }),
    }
}

fn value_json(v: &FormValue) -> Json {
    match v {
        FormValue::Cell(c) => cell_json(c),
        FormValue::Period(p) => period_json(p),
    }
}

fn period_json(p: &onec_client::Period) -> Json {
    json!({ "period": { "variant": p.variant, "start": p.start, "end": p.end } })
}

fn rows_json(columns: &[onec_client::FormField], rows: &[Vec<Cell>]) -> (Json, Json) {
    (
        json!(columns.iter().map(|c| c.display_name()).collect::<Vec<_>>()),
        json!(
            rows.iter()
                .map(|r| r.iter().map(cell_json).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        ),
    )
}

fn attribute_json(a: &FormAttr) -> Json {
    let mut j = json!({
        "id": a.attribute.field.id,
        "name": a.attribute.field.display_name(),
        "main": a.main,
    });
    match &a.value {
        AttrValue::Cell(c) => put(&mut j, "value", cell_json(c)),
        AttrValue::Period(p) => put(&mut j, "value", period_json(p)),
        AttrValue::Sheet => put(&mut j, "kind", json!("spreadsheet")),
        AttrValue::Other(_) => put(&mut j, "kind", json!("not shown")),
        AttrValue::Rows { columns, rows } => {
            let (c, r) = rows_json(columns, rows);
            put(&mut j, "columns", c);
            put(&mut j, "rows", r);
        }
        AttrValue::Object { fields, tables } => {
            put(&mut j, "fields", json!(fields
                .iter()
                .map(|(f, c)| json!({ "id": f.id, "name": f.display_name(), "value": cell_json(c) }))
                .collect::<Vec<_>>()));
            put(
                &mut j,
                "tables",
                json!(
                    tables
                        .iter()
                        .map(|(t, cols, rows)| {
                            let (c, r) = rows_json(cols, rows);
                            json!({ "id": t.id, "name": t.display_name(), "columns": c, "rows": r })
                        })
                        .collect::<Vec<_>>()
                ),
            );
        }
    }
    j
}

fn place_json(p: MethodPlace) -> &'static str {
    match p {
        MethodPlace::Server => "server",
        MethodPlace::ServerWithoutContext => "server_without_context",
    }
}

fn command_json(c: &FormCommand) -> Json {
    let run = match &c.run {
        CommandRun::Server(m) => json!({ "server": { "method": m } }),
        CommandRun::ClientCallsServer { handler, method } => {
            json!({ "client_calls_server": { "handler": handler, "method": method } })
        }
        CommandRun::Client {
            handler,
            calls,
            reason,
        } => json!({ "client": { "handler": handler, "calls": calls, "reason": reason } }),
    };
    json!({ "name": c.name, "handlers": c.handlers, "runs": c.run.runs(), "run": run })
}

fn changed_json(c: &Changed) -> Json {
    match c {
        Changed::Value { path, old, new } => json!({
            "path": path,
            "old": old.as_ref().map_or(Json::Null, value_json),
            "new": value_json(new),
        }),
        Changed::Rows {
            path,
            count,
            columns,
            rows,
        } => json!({
            "path": path,
            "count": count,
            "columns": columns.iter().map(|c| c.display_name()).collect::<Vec<_>>(),
            "rows": rows.iter().map(|(i, r)| json!({
                "line": i + 1,
                "values": r.iter().map(cell_json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        Changed::Sheet { path } => json!({ "path": path, "kind": "spreadsheet" }),
        Changed::Other { path } => json!({ "path": path, "kind": "not shown" }),
    }
}

pub(super) fn client_json(c: &ClientRun) -> Json {
    let events: Vec<Json> = c
        .events
        .iter()
        .map(|e| match e {
            ClientEvent::Call(i) => json!({ "call": i }),
            ClientEvent::Module {
                module,
                method,
                ret,
                failed,
            } => json!({ "module": {
                "module": module,
                "method": method,
                "return": ret.as_ref().map_or(Json::Null, values::to_json),
                "failed": failed,
            } }),
            ClientEvent::Output { kind, text } => {
                json!({ "shown": { "kind": kind, "text": text } })
            }
            ClientEvent::Dialog {
                kind,
                text,
                answer,
                by,
                ..
            } => json!({ "dialog": { "kind": kind, "text": text, "answer": answer, "by": by } }),
            ClientEvent::Form {
                what,
                form,
                name,
                detail,
            } => json!({ "form": { "what": what, "form": form, "name": name, "detail": detail } }),
            ClientEvent::FormCall { form, call } => {
                json!({ "form_call": { "form": form, "call": call } })
            }
            ClientEvent::Callback {
                kind,
                procedure,
                module,
            } => {
                let (k, run) = match kind {
                    onec_client::CallbackKind::Notify => ("notify", None),
                    onec_client::CallbackKind::Queued => ("queued", None),
                    onec_client::CallbackKind::Idle { run } => ("idle", Some(*run)),
                    onec_client::CallbackKind::Resumed => ("resumed", None),
                };
                json!({ "callback": { "kind": k, "run": run, "procedure": procedure, "module": module } })
            }
            ClientEvent::CallbackFailed {
                procedure,
                text,
                module,
                line,
            } => json!({ "callback_failed": {
                "procedure": procedure, "text": text, "module": module, "line": line,
            } }),
            ClientEvent::IdleLeft {
                procedure,
                module,
                interval_ms,
                once,
                due_ms,
                skipped,
            } => json!({ "idle_left": {
                "procedure": procedure, "module": module, "interval_ms": interval_ms, "once": once,
                "due_ms": due_ms, "skipped": skipped,
            } }),
            ClientEvent::AwaitLeft { procedure, module } => {
                json!({ "await_left": { "procedure": procedure, "module": module } })
            }
        })
        .collect();
    let outcome = match &c.outcome {
        ClientOutcome::Done => json!("done"),
        ClientOutcome::Failed {
            text, module, line, ..
        } => {
            json!({ "failed": { "text": text, "module": module, "line": line } })
        }
        ClientOutcome::Refused { text, module, line } => {
            json!({ "refused": { "text": text, "module": module, "line": line } })
        }
        ClientOutcome::Unknown(t) => json!({ "unknown": { "text": t } }),
        ClientOutcome::NeedsAnswer { text, module, line } => {
            json!({ "needs_answer": { "text": text, "module": module, "line": line } })
        }
        ClientOutcome::Unsupported { text, module, line } => {
            json!({ "unsupported": { "text": text, "module": module, "line": line } })
        }
    };
    json!({
        "forms": c.forms.iter().map(view_json).collect::<Vec<_>>(),
        "command": c.command,
        "event": c.event,
        "handler": c.handler,
        "events": events,
        "pending": c.pending.iter().map(|s| json!({
            "path": s.path,
            "old": s.old.as_ref().map_or(Json::Null, value_json),
            "new": s.new.as_ref().map_or(Json::Null, value_json),
        })).collect::<Vec<_>>(),
        "outcome": outcome,
    })
}

fn call_json(c: &Called) -> Json {
    let mut j = json!({
        "method": c.method,
        "place": place_json(c.place),
        "command": c.command,
        "client": c.client,
        "params": c.params.iter().map(values::to_json).collect::<Vec<_>>(),
        "set": c.set.iter().map(|s| json!({
            "path": s.path,
            "old": s.old.as_ref().map_or(Json::Null, value_json),
            "new": s.new.as_ref().map_or(Json::Null, value_json),
        })).collect::<Vec<_>>(),
        "messages": c.messages.iter().map(|m| json!({ "text": m.text, "field": m.field })).collect::<Vec<_>>(),
    });
    match &c.outcome {
        CallOutcome::Done { ret, changed } => {
            put(&mut j, "return", ret.as_ref().map_or(Json::Null, cell_json));
            put(
                &mut j,
                "changed",
                json!(changed.iter().map(changed_json).collect::<Vec<_>>()),
            );
        }
        CallOutcome::Failed {
            reason,
            text,
            changed,
            ..
        } => {
            put(&mut j, "failed", json!({ "reason": reason, "text": text }));
            put(
                &mut j,
                "changed",
                json!(changed.iter().map(changed_json).collect::<Vec<_>>()),
            );
        }
        CallOutcome::Unknown(t) => put(&mut j, "unknown", json!({ "text": t })),
    }
    j
}

pub(super) fn view_json(v: &FormView) -> Json {
    let mut j = json!({
        "form_id": v.form_id,
        "names": v.names,
        "title": v.title,
        "read_only": v.read_only,
        "attributes": v.attributes.iter().map(attribute_json).collect::<Vec<_>>(),
        "methods": v.methods.iter().map(|m| json!({
            "name": m.name,
            "function": m.function,
            "params": m.params,
            "required": m.required,
            "place": place_json(m.place),
        })).collect::<Vec<_>>(),
        "commands": v.commands.iter().map(command_json).collect::<Vec<_>>(),
        "module": v.module.as_ref().map(|m| json!({
            "name": m.name,
            "context": m.context,
            "without_context": m.without_context,
        })),
        "handlers": v.handlers.iter().map(handler_json).collect::<Vec<_>>(),
        "documents": v.documents.iter().map(|d| document_json(v, d)).collect::<Vec<_>>(),
        "opening_messages": v.opening_messages.iter().map(|m| json!({ "text": m.text, "field": m.field })).collect::<Vec<_>>(),
        "calls": v.calls.iter().map(call_json).collect::<Vec<_>>(),
        "clients": v.clients.iter().map(client_json).collect::<Vec<_>>(),
        "runs": v.runs.iter().map(|r| match r {
            Ran::Call(i) => json!({ "call": i }),
            Ran::Client(i) => json!({ "client": i }),
        }).collect::<Vec<_>>(),
        "refused": v.refused,
        "not_run": v.not_run,
        "warnings": v.warnings,
        "items": v.items.iter().map(item_json).collect::<Vec<_>>(),
    });
    if let Some(c) = &v.current {
        put(&mut j, "current", current_json(c));
    }
    if let [c] = v.calls.as_slice() {
        let call = call_json(c);
        put(
            &mut j,
            "set",
            call.get("set").cloned().unwrap_or(Json::Null),
        );
        put(&mut j, "call", call);
    }
    j
}
