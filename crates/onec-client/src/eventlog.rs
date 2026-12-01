use crate::formcall::{AttrValue, CallOutcome, FormRun, FormTarget};
use crate::object::Cell;
use crate::session::{Session, SessionError};
use crate::tabular::{ListItem, ValueList};
use crate::value::{Date, Decimal, Structure, Value, ValueError};
use crate::write::{Assign, Input, ObjectChange};

pub const FORM: &str = "ExternalDataProcessor.StandardEventLog.Form";
pub const PROCESSOR: &str = "v8res://mngbase/StandardEventLog.epf";
pub const DEFAULT_LIMIT: u64 = 200;

const SET_FILTER: &str = "SetFilterItems";
const FILL: &str = "FillJournalList";
const FILTER_VALUES: &str = "GetEventLogFilterValuesEnglishKeys";
const FILTER_ADDRESS: &str = "CommonFilterInfoAddr";
const LIMIT: &str = "VisibleEventsNumber";
const JOURNAL: &str = "Journal";
const FILTER_PRESENTATION: &str = "FilterPresentation";
const FORM_UNAVAILABLE: &str = "-16";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Information,
    Note,
}

impl Level {
    pub const ALL: [Level; 4] = [
        Level::Error,
        Level::Warning,
        Level::Information,
        Level::Note,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Level::Error => "Error",
            Level::Warning => "Warning",
            Level::Information => "Information",
            Level::Note => "Note",
        }
    }

    fn name_ru(self) -> &'static str {
        match self {
            Level::Error => "Ошибка",
            Level::Warning => "Предупреждение",
            Level::Information => "Информация",
            Level::Note => "Примечание",
        }
    }

    pub fn parse(s: &str) -> Option<Level> {
        let s = s.trim().to_lowercase();
        Level::ALL
            .into_iter()
            .find(|l| l.name().to_lowercase() == s || l.name_ru().to_lowercase() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionStatus {
    Committed,
    RolledBack,
    Unfinished,
    NotApplicable,
}

impl TransactionStatus {
    pub const ALL: [TransactionStatus; 4] = [
        TransactionStatus::Committed,
        TransactionStatus::RolledBack,
        TransactionStatus::Unfinished,
        TransactionStatus::NotApplicable,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TransactionStatus::Committed => "Committed",
            TransactionStatus::RolledBack => "RolledBack",
            TransactionStatus::Unfinished => "Unfinished",
            TransactionStatus::NotApplicable => "NotApplicable",
        }
    }

    fn name_ru(self) -> &'static str {
        match self {
            TransactionStatus::Committed => "Зафиксирована",
            TransactionStatus::RolledBack => "Отменена",
            TransactionStatus::Unfinished => "НеЗавершена",
            TransactionStatus::NotApplicable => "НетТранзакции",
        }
    }

    pub fn parse(s: &str) -> Option<TransactionStatus> {
        let s: String = s
            .trim()
            .chars()
            .filter(|c| *c != '-' && *c != '_')
            .collect::<String>()
            .to_lowercase();
        TransactionStatus::ALL
            .into_iter()
            .find(|t| t.name().to_lowercase() == s || t.name_ru().to_lowercase() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    User,
    Event,
    ApplicationName,
    Computer,
    Metadata,
    ServerName,
    Port,
    SyncPort,
    SessionDataSeparation,
}

impl Column {
    pub const ALL: [Column; 9] = [
        Column::User,
        Column::Event,
        Column::ApplicationName,
        Column::Computer,
        Column::Metadata,
        Column::ServerName,
        Column::Port,
        Column::SyncPort,
        Column::SessionDataSeparation,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Column::User => "User",
            Column::Event => "Event",
            Column::ApplicationName => "ApplicationName",
            Column::Computer => "Computer",
            Column::Metadata => "Metadata",
            Column::ServerName => "ServerName",
            Column::Port => "Port",
            Column::SyncPort => "SyncPort",
            Column::SessionDataSeparation => "SessionDataSeparation",
        }
    }

    pub fn parse(s: &str) -> Option<Column> {
        let s = s.trim();
        Column::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(s))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventFilter {
    pub start: Option<Date>,
    pub end: Option<Date>,
    pub users: Vec<String>,
    pub events: Vec<String>,
    pub levels: Vec<Level>,
    pub applications: Vec<String>,
    pub computers: Vec<String>,
    pub servers: Vec<String>,
    pub metadata: Vec<String>,
    pub transaction_statuses: Vec<TransactionStatus>,
    pub sessions: Vec<u64>,
    pub comment: Option<String>,
    pub data: Option<Value>,
}

impl EventFilter {
    pub fn is_empty(&self) -> bool {
        *self == EventFilter::default()
    }

    pub fn structure(&self) -> Result<Structure, ValueError> {
        let strings = |v: &[String]| list(v.iter().map(|s| Value::String(s.clone())));
        let mut s = Structure::new();
        let mut put =
            |key: &str, value: Option<Result<Value, ValueError>>| -> Result<(), ValueError> {
                if let Some(v) = value {
                    s.insert(key, v?)?;
                }
                Ok(())
            };
        let some = |v: &[String]| (!v.is_empty()).then(|| strings(v));
        put(
            "Level",
            (!self.levels.is_empty())
                .then(|| list(self.levels.iter().map(|l| Value::String(l.name().into())))),
        )?;
        put("User", some(&self.users))?;
        put("Event", some(&self.events))?;
        put("ApplicationName", some(&self.applications))?;
        put("Computer", some(&self.computers))?;
        put("ServerName", some(&self.servers))?;
        put("Metadata", some(&self.metadata))?;
        put(
            "TransactionStatus",
            (!self.transaction_statuses.is_empty()).then(|| {
                list(
                    self.transaction_statuses
                        .iter()
                        .map(|t| Value::String(t.name().into())),
                )
            }),
        )?;
        put(
            "Session",
            (!self.sessions.is_empty()).then(|| {
                list(
                    self.sessions
                        .iter()
                        .map(|n| Value::Number(Decimal::from_u64(*n))),
                )
            }),
        )?;
        put(
            "Comment",
            self.comment.as_ref().map(|c| Ok(Value::String(c.clone()))),
        )?;
        put("Data", self.data.clone().map(Ok))?;
        put("StartDate", self.start.map(|d| Ok(Value::Date(d))))?;
        put("EndDate", self.end.map(|d| Ok(Value::Date(d))))?;
        Ok(s)
    }
}

fn list(values: impl Iterator<Item = Value>) -> Result<Value, ValueError> {
    let mut l = ValueList::default();
    for v in values {
        l.push(ListItem::new(v))?;
    }
    Ok(Value::ValueList(l))
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventLogQuery {
    pub filter: EventFilter,
    pub limit: u64,
    pub transactions: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub fields: Vec<(String, Cell)>,
}

impl Event {
    pub fn get(&self, name: &str) -> Option<&Cell> {
        self.fields.iter().find(|(n, _)| n == name).map(|(_, c)| c)
    }

    pub fn text(&self, name: &str) -> &str {
        match self.get(name) {
            Some(Cell::Value(Value::String(s))) => s,
            _ => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EventLog {
    pub events: Vec<Event>,
    pub filter: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ColumnValues {
    Pairs(Vec<(Value, Value)>),
    List(Vec<Value>),
    Other(Value),
}

#[derive(Debug, thiserror::Error)]
pub enum EventLogError {
    #[error(
        "no right «Журнал регистрации» (ЖурналРегистрации): the server refused to open the event log form ({0})"
    )]
    NoRight(String),
    #[error("{method}: {text}")]
    Failed { method: &'static str, text: String },
    #[error("{method}: {text}")]
    Unknown { method: &'static str, text: String },
    #[error("the event log form: {0}")]
    Shape(String),
}

impl Session {
    pub fn run_event_log(&mut self, q: &EventLogQuery) -> Result<EventLog, SessionError> {
        let mut run = self.open_event_log()?;
        match self.read_event_log(&mut run, q) {
            Ok(mut log) => {
                let view = self.form_close(run);
                log.warnings.extend(view.warnings);
                Ok(log)
            }
            Err(e) => Err(self.form_abort(run, e)),
        }
    }

    pub fn event_log_values(
        &mut self,
        columns: &[Column],
    ) -> Result<Vec<(String, ColumnValues)>, SessionError> {
        let mut run = self.open_event_log()?;
        match self.filter_values(&mut run, columns) {
            Ok(v) => {
                self.form_close(run);
                Ok(v)
            }
            Err(e) => Err(self.form_abort(run, e)),
        }
    }

    fn open_event_log(&mut self) -> Result<FormRun, SessionError> {
        let target = FormTarget::External {
            key: FORM.into(),
            processor: PROCESSOR.into(),
        };
        self.form_open(&target, false).map_err(|e| match e {
            SessionError::Step {
                status: 400,
                message,
                ..
            } if message.starts_with(FORM_UNAVAILABLE) => EventLogError::NoRight(message).into(),
            e => e,
        })
    }

    fn read_event_log(
        &mut self,
        run: &mut FormRun,
        q: &EventLogQuery,
    ) -> Result<EventLog, SessionError> {
        let mut filter = q.filter.clone();
        if q.transactions && filter.events.is_empty() {
            let values = self.filter_values(run, &[Column::Event])?;
            filter.events = values
                .into_iter()
                .filter(|(c, _)| c == Column::Event.name())
                .flat_map(|(_, v)| match v {
                    ColumnValues::Pairs(p) => p.into_iter().map(|(k, _)| k).collect(),
                    ColumnValues::List(l) => l,
                    ColumnValues::Other(_) => Vec::new(),
                })
                .filter_map(|k| match k {
                    Value::String(s) => Some(s),
                    _ => None,
                })
                .collect();
        }
        if !filter.is_empty() {
            let address = match attribute(run, FILTER_ADDRESS) {
                Some(AttrValue::Cell(Cell::Value(Value::String(s)))) => s.clone(),
                other => {
                    return Err(EventLogError::Shape(format!(
                        "no address of the filter ({FILTER_ADDRESS}): {other:?}"
                    ))
                    .into());
                }
            };
            let s = filter
                .structure()
                .map_err(|e| EventLogError::Shape(e.to_string()))?;
            self.event_log_call(
                run,
                SET_FILTER,
                &ObjectChange::default(),
                &[Value::String(address), Value::Structure(s)],
            )?;
        }
        let limit = Value::Number(Decimal::from_u64(q.limit));
        let change = match attribute(run, LIMIT) {
            Some(AttrValue::Cell(Cell::Value(v))) if *v == limit => ObjectChange::default(),
            _ => ObjectChange {
                set: vec![Assign {
                    name: LIMIT.into(),
                    input: Input::Value(limit),
                }],
                tables: Vec::new(),
            },
        };
        self.event_log_call(run, FILL, &change, &[])?;
        let events = match attribute(run, JOURNAL) {
            Some(AttrValue::Rows { columns, rows }) => rows
                .iter()
                .map(|row| Event {
                    fields: columns
                        .iter()
                        .zip(row)
                        .map(|(c, v)| {
                            let name = c.name.as_deref().unwrap_or(c.display_name());
                            (name.to_string(), v.clone())
                        })
                        .collect(),
                })
                .collect(),
            other => {
                return Err(
                    EventLogError::Shape(format!("{JOURNAL} is not a table: {other:?}")).into(),
                );
            }
        };
        let filter = attribute(run, FILTER_PRESENTATION).and_then(filter_text);
        Ok(EventLog {
            events,
            filter,
            warnings: Vec::new(),
        })
    }

    fn filter_values(
        &mut self,
        run: &mut FormRun,
        columns: &[Column],
    ) -> Result<Vec<(String, ColumnValues)>, SessionError> {
        let names: Vec<&str> = columns.iter().map(|c| c.name()).collect();
        let ret = self.event_log_call(
            run,
            FILTER_VALUES,
            &ObjectChange::default(),
            &[Value::String(names.join(", "))],
        )?;
        let Some(Cell::Value(Value::Structure(s))) = ret else {
            return Err(EventLogError::Shape(format!(
                "{FILTER_VALUES} gave no structure: {ret:?}"
            ))
            .into());
        };
        Ok(s.props()
            .iter()
            .map(|(k, v)| {
                let values = match v {
                    Value::Map(m) => ColumnValues::Pairs(m.pairs().to_vec()),
                    Value::Array(a) => ColumnValues::List(a.items.clone()),
                    other => ColumnValues::Other(other.clone()),
                };
                (k.clone(), values)
            })
            .collect())
    }

    fn event_log_call(
        &mut self,
        run: &mut FormRun,
        name: &'static str,
        change: &ObjectChange,
        params: &[Value],
    ) -> Result<Option<Cell>, SessionError> {
        let method = run
            .method(name)
            .cloned()
            .ok_or_else(|| EventLogError::Shape(format!("no server method {name}")))?;
        let at = self.form_method_call(run, change, &method, params, None, false)?;
        match &run.view().calls[at].outcome {
            CallOutcome::Done { ret, .. } => Ok(ret.clone()),
            CallOutcome::Failed { text, .. } => Err(EventLogError::Failed {
                method: name,
                text: text.clone(),
            }
            .into()),
            CallOutcome::Unknown(text) => Err(EventLogError::Unknown {
                method: name,
                text: text.clone(),
            }
            .into()),
        }
    }
}

fn attribute<'r>(run: &'r FormRun, name: &str) -> Option<&'r AttrValue> {
    run.attributes()
        .iter()
        .find(|a| a.attribute.field.name.as_deref() == Some(name))
        .map(|a| &a.value)
}

fn filter_text(v: &AttrValue) -> Option<String> {
    let raw = match v {
        AttrValue::Cell(Cell::Value(Value::String(s)) | Cell::Raw(s)) | AttrValue::Other(s) => s,
        _ => return None,
    };
    let text = raw
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    let link = text
        .find("<link")
        .and_then(|a| text[a..].find("</>").map(|e| (a, a + e + "</>".len())));
    let text = match link {
        Some((a, b)) => format!("{}{}", &text[..a], &text[b..]),
        None => text,
    };
    let mut plain = String::with_capacity(text.len());
    let mut in_mark = false;
    for c in text.chars() {
        match c {
            '<' => in_mark = true,
            '>' if in_mark => in_mark = false,
            c if !in_mark => plain.push(c),
            _ => {}
        }
    }
    let plain = plain.trim();
    (!plain.is_empty()).then(|| plain.to_string())
}
