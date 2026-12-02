use serde::{Deserialize, Serialize};

pub const SCENARIO_FORMAT: &str = "form-scenario/1";
pub const OBSERVATION_FORMAT: &str = "form-observation/1";

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Settle {
    pub quiet_s: u32,
    pub max_s: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Action {
    #[serde(rename = "do")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}

pub const ACTIONS: &[&str] = &[
    "open",
    "command",
    "click",
    "set",
    "pick",
    "select",
    "check",
    "clear",
    "start_choice",
    "calendar_next",
    "open_value",
    "create_value",
    "activate",
    "activate_item",
    "row",
    "table_choose",
    "table_add",
    "table_change",
    "table_copy",
    "table_delete",
    "table_end_edit",
    "table_mark",
    "table_expand",
    "answer",
    "close_error",
    "close",
    "close_all",
];

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Scenario {
    pub format: String,
    pub id: String,
    pub base: String,
    pub settle: Settle,
    pub actions: Vec<Action>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mask: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<String>,
}

pub const CLIENT_DRIVER: &str = "client";

#[derive(Debug, PartialEq, Eq)]
pub enum ScenarioError {
    Json(String),
    Format(String),
    Id(String),
    Action(usize, String),
}

impl std::fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScenarioError::Json(e) => write!(f, "not a scenario: {e}"),
            ScenarioError::Format(v) => write!(f, "the format {v:?} is not {SCENARIO_FORMAT}"),
            ScenarioError::Id(v) => write!(f, "the id {v:?} is empty or has / or \\"),
            ScenarioError::Action(n, k) => {
                write!(f, "action {n}: the kind {k:?} is not of {SCENARIO_FORMAT}")
            }
        }
    }
}

impl Scenario {
    pub fn parse(text: &str) -> Result<Scenario, ScenarioError> {
        let s: Scenario =
            serde_json::from_str(text).map_err(|e| ScenarioError::Json(e.to_string()))?;
        if s.format != SCENARIO_FORMAT {
            return Err(ScenarioError::Format(s.format));
        }
        if s.id.is_empty() || s.id.contains(['/', '\\']) {
            return Err(ScenarioError::Id(s.id));
        }
        for (k, a) in s.actions.iter().enumerate() {
            if !ACTIONS.contains(&a.kind.as_str()) {
                return Err(ScenarioError::Action(k + 1, a.kind.clone()));
            }
        }
        Ok(s)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ObservationHeader {
    pub format: String,
    pub id: String,
    pub side: String,
    pub started_utc: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ErrorInfo {
    pub description: String,
    pub module: Option<String>,
    pub line: Option<u32>,
    pub source: Option<String>,
    pub cause: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ItemObs {
    pub d: u32,
    pub t: String,
    pub name: String,
    pub title: Option<String>,
    pub kind: Option<String>,
    pub visible: Option<bool>,
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readonly: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FormObs {
    pub name: String,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readonly: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ItemObs>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct WindowObs {
    pub caption: String,
    pub main: bool,
    #[serde(default)]
    pub home: bool,
    pub forms: Vec<FormObs>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ObservationLine {
    pub n: u32,
    #[serde(rename = "do")]
    pub kind: String,
    pub fail: Option<String>,
    pub settled: bool,
    pub ms: u64,
    pub error: Option<ErrorInfo>,
    pub messages: Vec<String>,
    pub active: Option<String>,
    pub windows: Vec<WindowObs>,
}

impl ObservationLine {
    pub fn compared(&self) -> serde_json::Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("ms");
            let failed = o.get("fail").is_some_and(|f| !f.is_null());
            o.insert("fail".into(), serde_json::Value::Bool(failed));
        }
        v
    }
}

pub trait FormDriver {
    fn act(&mut self, a: &Action) -> Result<(), String>;
    fn observe(&mut self) -> ObservationLine;
    fn settled(&self) -> bool;
}

pub fn run(s: &Scenario, d: &mut dyn FormDriver) -> Vec<ObservationLine> {
    let mut out = Vec::with_capacity(s.actions.len() + 1);
    let mut first = d.observe();
    first.n = 0;
    first.kind = "start".into();
    first.settled = d.settled();
    out.push(first);
    for (k, a) in s.actions.iter().enumerate() {
        let started = std::time::Instant::now();
        let fail = d.act(a).err();
        let mut line = d.observe();
        line.n = k as u32 + 1;
        line.kind = a.kind.clone();
        line.fail = fail;
        line.settled = d.settled();
        line.ms = started.elapsed().as_millis() as u64;
        out.push(line);
    }
    out
}
