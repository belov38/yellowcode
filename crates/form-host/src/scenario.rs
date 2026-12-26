use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const SCENARIO_FORMAT: &str = "form-scenario/1";
pub const OBSERVATION_FORMAT: &str = "form-observation/1";

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Settle {
    pub quiet_s: u32,
    pub max_s: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct JobSign {
    pub id: String,
    pub status: String,
    pub running: String,
}

impl std::str::FromStr for JobSign {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.split(',').map(str::trim).collect::<Vec<_>>()[..] {
            [id, status, running] if ![id, status, running].contains(&"") => Ok(Self {
                id: id.into(),
                status: status.into(),
                running: running.into(),
            }),
            _ => Err(format!("a job sign is `id,status,running`: {s}")),
        }
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu: Option<MenuArg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_current: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cols: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MenuArg {
    Panel(String),
    FunctionMenu(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct StandFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex: Option<String>,
}

impl StandFile {
    pub fn bytes(&self) -> Option<Vec<u8>> {
        match (&self.text, &self.hex) {
            (Some(t), None) => Some(t.as_bytes().to_vec()),
            (None, Some(h)) => {
                let h = h.as_bytes();
                if h.len() % 2 != 0 {
                    return None;
                }
                h.chunks(2)
                    .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
                    .collect()
            }
            _ => None,
        }
    }
}

fn stand_path_ok(p: &str) -> bool {
    !p.is_empty()
        && p.split('/').all(|c| !matches!(c, "" | "." | ".."))
        && !p
            .chars()
            .any(|c| c.is_whitespace() || "\\:*?\"<>|".contains(c))
}

pub const STAND_MARK: &str = "<stand>";

pub fn mask_stand(text: &str) -> String {
    const STOP: &str = "\"'<>|*?";
    let b: Vec<char> = text.chars().collect();
    let at = |i: usize, s: &str| s.chars().enumerate().all(|(k, c)| b.get(i + k) == Some(&c));
    let mut out = String::with_capacity(text.len());
    let (mut prev, mut i) = (0, 0);
    while i < b.len() {
        if !(matches!(b[i], '\\' | '/') && at(i + 1, "stand")) {
            i += 1;
            continue;
        }
        let end = i + 6;
        if b.get(end).is_some_and(|c| !matches!(c, '\\' | '/')) {
            i = end;
            continue;
        }
        let mut start = i;
        while start > prev && !b[start - 1].is_whitespace() && !STOP.contains(b[start - 1]) {
            start -= 1;
        }
        let drive = b.get(start).is_some_and(|c| c.is_ascii_alphabetic())
            && b.get(start + 1) == Some(&':')
            && b.get(start + 2).is_some_and(|c| matches!(c, '\\' | '/'));
        if !(b[start] == '/' || drive) {
            i = end;
            continue;
        }
        let mut j = end;
        while j < b.len() && !b[j].is_whitespace() {
            j += 1;
        }
        out.extend(&b[prev..start]);
        out.push_str(STAND_MARK);
        out.extend(b[end..j].iter().map(|&c| if c == '/' { '\\' } else { c }));
        prev = j;
        i = j;
    }
    out.extend(&b[prev..]);
    out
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
    "row_next",
    "row_prev",
    "row_first",
    "row_last",
    "type",
    "window_next",
    "window_prev",
    "table_choose",
    "table_add",
    "table_change",
    "table_copy",
    "table_delete",
    "table_end_edit",
    "table_mark",
    "table_expand",
    "table_rows",
    "table_sort",
    "table_level_down",
    "table_level_up",
    "answer",
    "close_error",
    "close",
    "close_all",
    "html_click",
    "global_search",
    "drop_files",
    "nav",
    "section",
    "list_menus",
    "click_menu",
    "ui_click",
    "ui_dump",
    "open_external",
    "sheet_text",
];

pub const LIVE_ACTIONS: &[&str] = &["global_search", "drop_files"];

pub const DRAWN_ACTIONS: &[&str] = &["global_search", "drop_files", "ui_click", "ui_dump"];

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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stand: BTreeMap<String, StandFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobSign>,
}

pub const CLIENT_DRIVER: &str = "client";

#[derive(Debug, PartialEq, Eq)]
pub enum ScenarioError {
    Json(String),
    Format(String),
    Id(String),
    Action(usize, String),
    Stand(String),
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
            ScenarioError::Stand(e) => write!(f, "the stand: {e}"),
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
        s.check_stand()?;
        Ok(s)
    }

    fn check_stand(&self) -> Result<(), ScenarioError> {
        for (p, f) in &self.stand {
            if !stand_path_ok(p) {
                return Err(ScenarioError::Stand(format!("the path {p:?}")));
            }
            if f.bytes().is_none() {
                return Err(ScenarioError::Stand(format!(
                    "{p:?}: one of text or hex (whole bytes)"
                )));
            }
        }
        for (k, a) in self.actions.iter().enumerate() {
            if a.kind == "drop_files" && a.files.is_none() {
                return Err(ScenarioError::Stand(format!(
                    "action {}: drop_files without files",
                    k + 1
                )));
            }
            let Some(files) = &a.files else { continue };
            if files.is_empty() {
                return Err(ScenarioError::Stand(format!("action {}: no files", k + 1)));
            }
            for p in files {
                let dir = format!("{p}/");
                if !self.stand.contains_key(p) && !self.stand.keys().any(|q| q.starts_with(&dir)) {
                    return Err(ScenarioError::Stand(format!(
                        "action {}: {p:?} is not in the stand",
                        k + 1
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn write_stand(&self, root: &Path) -> std::io::Result<()> {
        for (p, f) in &self.stand {
            let dst = p.split('/').fold(root.to_path_buf(), |d, c| d.join(c));
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&dst, f.bytes().unwrap_or_default())?;
        }
        Ok(())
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
