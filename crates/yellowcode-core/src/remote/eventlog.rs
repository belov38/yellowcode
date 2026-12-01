use std::io::{BufRead, Write};

use onec_client::auth::printable;
use onec_client::object::Cell;
use onec_client::{ColumnValues, Event, EventLog, EventLogColumn, EventLogQuery, Value};
use serde_json::{Value as Json, json};

use super::{Login, open_session, session_failed, start, steps_line, values};
use crate::Result;
use crate::output::Out;

#[derive(Debug, Clone)]
pub struct EventLogRequest {
    pub login: Login,
    pub query: EventLogQuery,
    pub values: Option<Vec<EventLogColumn>>,
    pub json: bool,
}

const COLUMNS: &[(&str, &str)] = &[
    ("Дата", "Date"),
    ("Уровень", "Level"),
    ("Событие", "EventPresentation"),
    ("Пользователь", "UserName"),
    ("Компьютер", "Computer"),
    ("Приложение", "ApplicationPresentation"),
    ("Метаданные", "MetadataPresentation"),
    ("Данные", "DataPresentation"),
    ("Комментарий", "Comment"),
    ("Сеанс", "Session"),
    ("Транзакция", "TransactionStatus"),
];

pub(super) fn run(
    r: EventLogRequest,
    out: &mut Out,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32> {
    if let (Some(from), Some(to)) = (r.query.filter.start, r.query.filter.end)
        && from > to
    {
        return Err(format!("--from {from} is after --to {to}").into());
    }
    let (session, login) = open_session(&r.login, input)?;
    let (query, columns) = (r.query.clone(), r.values.clone());
    let (session, outcome) = super::on_value_stack(move || {
        let mut session = session;
        let outcome = start(&mut session, login, None).and_then(|_| match &columns {
            Some(c) => session.event_log_values(c).map(Read::Values),
            None => session.run_event_log(&query).map(Read::Log),
        });
        let _ = session.logout();
        (session, outcome)
    })?;
    match outcome {
        Ok(read) => {
            let steps = steps_line(&session);
            let steps_json = Json::Array(
                session
                    .steps()
                    .iter()
                    .map(|s| json!({"name": s.name, "status": s.status}))
                    .collect(),
            );
            let with_steps = |mut j: Json| {
                if let Some(o) = j.as_object_mut() {
                    o.insert("steps".into(), steps_json.clone());
                }
                serde_json::to_string_pretty(&j)
            };
            let lines = match (&read, r.json) {
                (Read::Log(log), true) => vec![with_steps(log_json(log, &r))?],
                (Read::Log(log), false) => log_lines(log, &r, &steps),
                (Read::Values(v), true) => vec![with_steps(values_json(v))?],
                (Read::Values(v), false) => values_lines(v, &steps),
            };
            if let Read::Log(log) = &read {
                for w in &log.warnings {
                    writeln!(err, "warning: {}", printable(w))?;
                }
            }
            for line in lines {
                writeln!(out, "{line}")?;
            }
            Ok(0)
        }
        Err(e) => session_failed(&r.login.user, e, &session, r.json, out, err),
    }
}

enum Read {
    Log(EventLog),
    Values(Vec<(String, ColumnValues)>),
}

fn field_text(e: &Event, name: &str) -> String {
    match e.get(name) {
        Some(Cell::Value(Value::Date(d))) => super::list::show_date(d),
        Some(Cell::Value(Value::String(s))) => s.clone(),
        Some(Cell::Value(Value::Bool(b))) => (if *b { "Да" } else { "Нет" }).to_string(),
        Some(Cell::Value(v)) => v.lexical().unwrap_or_default(),
        Some(Cell::Raw(raw)) => raw.clone(),
        None => String::new(),
    }
}

fn transaction_text(e: &Event) -> String {
    let (status, id) = (e.text("TransactionStatus"), e.text("TransactionID"));
    [status, id]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn heading(log: &EventLog, r: &EventLogRequest) -> String {
    let limit = match r.query.limit {
        0 => "все события".to_string(),
        n => format!("последние не больше {n}"),
    };
    let filter = log
        .filter
        .as_deref()
        .map(|f| format!(", отбор: {}", printable(f)))
        .unwrap_or_default();
    format!(
        "Журнал регистрации: событий {} ({limit}{filter})",
        log.events.len()
    )
}

fn log_lines(log: &EventLog, r: &EventLogRequest, steps: &str) -> Vec<String> {
    let mut l = vec![heading(log, r)];
    l.push(
        COLUMNS
            .iter()
            .map(|(t, _)| *t)
            .collect::<Vec<_>>()
            .join(" | "),
    );
    for e in &log.events {
        let cells: Vec<String> = COLUMNS
            .iter()
            .map(|(_, f)| {
                let text = if *f == "TransactionStatus" {
                    transaction_text(e)
                } else {
                    field_text(e, f)
                };
                printable(&text)
            })
            .collect();
        l.push(cells.join(" | "));
    }
    l.push(format!("RESULT OK {steps}"));
    l
}

fn field_json(name: &str, c: &Cell) -> Json {
    match c {
        Cell::Value(v) if name == "Data" => values::to_json(v),
        Cell::Value(Value::String(s)) => json!(s),
        Cell::Value(Value::Bool(b)) => json!(b),
        Cell::Value(Value::Date(d)) => json!(d.to_string()),
        Cell::Value(Value::Number(n)) => n
            .as_str()
            .parse::<serde_json::Number>()
            .map_or_else(|_| json!(n.as_str()), Json::Number),
        Cell::Value(v) => values::to_json(v),
        Cell::Raw(raw) => json!({ "raw": raw }),
    }
}

fn log_json(log: &EventLog, r: &EventLogRequest) -> Json {
    let events: Vec<Json> = log
        .events
        .iter()
        .map(|e| {
            Json::Object(
                e.fields
                    .iter()
                    .map(|(n, c)| (n.clone(), field_json(n, c)))
                    .collect(),
            )
        })
        .collect();
    json!({
        "count": events.len(),
        "limit": r.query.limit,
        "filter": log.filter,
        "events": events,
        "warnings": log.warnings,
    })
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        v => v.lexical().unwrap_or_default(),
    }
}

fn values_lines(v: &[(String, ColumnValues)], steps: &str) -> Vec<String> {
    let mut l = Vec::new();
    for (column, values) in v {
        let lines: Vec<String> = match values {
            ColumnValues::Pairs(p) => p
                .iter()
                .map(|(k, x)| {
                    format!(
                        "  {} | {}",
                        printable(&value_text(k)),
                        printable(&value_text(x))
                    )
                })
                .collect(),
            ColumnValues::List(items) => items
                .iter()
                .map(|x| format!("  {}", printable(&value_text(x))))
                .collect(),
            ColumnValues::Other(x) => vec![format!("  {}", printable(&value_text(x)))],
        };
        l.push(format!("{}: {}", printable(column), lines.len()));
        l.extend(lines);
    }
    l.push(format!("RESULT OK {steps}"));
    l
}

fn values_json(v: &[(String, ColumnValues)]) -> Json {
    let columns: serde_json::Map<String, Json> = v
        .iter()
        .map(|(column, values)| {
            let j = match values {
                ColumnValues::Pairs(p) => Json::Array(
                    p.iter()
                        .map(|(k, x)| json!({"value": values::to_json(k), "presentation": values::to_json(x)}))
                        .collect(),
                ),
                ColumnValues::List(items) => {
                    Json::Array(items.iter().map(values::to_json).collect())
                }
                ColumnValues::Other(x) => values::to_json(x),
            };
            (column.clone(), j)
        })
        .collect();
    json!({ "values": columns })
}
