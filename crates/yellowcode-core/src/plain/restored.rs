use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use sha2::Digest;

pub const MARK: &str = "// Восстановлено из образа yellowcode; сверка: ";

const STATUSES: [&str; 4] = ["equal", "differ", "empty", "refused"];
pub const UNKNOWN: &str = "unknown";

#[derive(Debug, Default)]
pub struct RoundtripReport {
    by_image: HashMap<String, Vec<Entry>>,
}

#[derive(Debug)]
struct Entry {
    path: String,
    status: String,
    text_sha256: Option<String>,
}

impl RoundtripReport {
    pub fn read(path: &Path) -> crate::Result<Self> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()).into())
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let report: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| format!("not a round-trip report: {e}"))?;
        let modules = report
            .get("modules")
            .and_then(serde_json::Value::as_array)
            .ok_or("not a round-trip report: no modules")?;
        let mut by_image: HashMap<String, Vec<Entry>> = HashMap::new();
        for m in modules {
            let field = |name: &str| {
                m.get(name)
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| format!("round-trip report: a module without {name}"))
            };
            let (path, sha, status) = (field("path")?, field("image_sha256")?, field("status")?);
            if !STATUSES.contains(&status) {
                return Err(format!(
                    "round-trip report: unknown status {status:?} of {path}"
                ));
            }
            let text_sha256 = match m.get("text_sha256") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(s)) => Some(s.to_ascii_lowercase()),
                Some(_) => {
                    return Err(format!(
                        "round-trip report: text_sha256 of {path} is not a string"
                    ));
                }
            };
            by_image
                .entry(sha.to_ascii_lowercase())
                .or_default()
                .push(Entry {
                    path: path.to_string(),
                    status: status.to_string(),
                    text_sha256,
                });
        }
        Ok(RoundtripReport { by_image })
    }

    pub fn status(&self, path: &str, image: &[u8], file: &[u8]) -> Option<&str> {
        let entries = self.by_image.get(&sha256_hex(image))?;
        if let Some(e) = entries.iter().find(|e| e.path == path) {
            if e.status == "empty" {
                return Some(&e.status);
            }
            return (e.text_sha256.as_deref() == Some(sha256_hex(file).as_str()))
                .then_some(e.status.as_str());
        }
        entries
            .iter()
            .any(|e| e.status == "empty")
            .then_some("empty")
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub text: String,
    pub status: String,
}

impl Restored {
    pub fn file_bytes(&self) -> Vec<u8> {
        let mut out = "\u{feff}".as_bytes().to_vec();
        out.extend_from_slice(self.text.as_bytes());
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: String,
    pub detail: String,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "refused: {}", self.kind)?;
        if self.detail != self.kind {
            write!(f, " ({})", self.detail)?;
        }
        Ok(())
    }
}

pub fn image_of_container(container: &[u8]) -> Result<Vec<u8>, Refusal> {
    let refused = |detail: String| Refusal {
        kind: "container".to_string(),
        detail,
    };
    let c = v8cont::Container::open(container).map_err(|e| refused(e.to_string()))?;
    let entry = c
        .find("image")
        .ok_or_else(|| refused("no image record".to_string()))?;
    c.read_data(entry).map_err(|e| refused(e.to_string()))
}

pub fn restore(
    path: &str,
    image: &[u8],
    report: Option<&RoundtripReport>,
) -> Result<Restored, Refusal> {
    let img = bsl_image::parse_image(image).map_err(|e| Refusal {
        kind: e.kind(),
        detail: e.to_string(),
    })?;
    let text = bsl_image::restore(&img).map_err(|e| Refusal {
        kind: e.kind(),
        detail: e.to_string(),
    })?;
    let mut restored = Restored {
        text: text.replace("\r\n", "\n").replace('\n', "\r\n"),
        status: String::new(),
    };
    restored.status = match report.and_then(|r| r.status(path, image, &restored.file_bytes())) {
        Some(status) => status.to_string(),
        None if restored.text.trim().is_empty() => "empty".to_string(),
        None => UNKNOWN.to_string(),
    };
    Ok(restored)
}

#[derive(Debug)]
pub struct ReplicaRestorer {
    report: Option<RoundtripReport>,
    warnings: Mutex<Vec<String>>,
    restore: bool,
    restored: Mutex<Vec<String>>,
    unrestored: Mutex<Vec<String>>,
}

fn push(list: &Mutex<Vec<String>>, line: String) {
    match list.lock() {
        Ok(mut w) => w.push(line),
        Err(poisoned) => poisoned.into_inner().push(line),
    }
}

fn read(list: &Mutex<Vec<String>>) -> Vec<String> {
    list.lock()
        .map(|w| w.clone())
        .unwrap_or_else(|poisoned| poisoned.into_inner().clone())
}

impl ReplicaRestorer {
    pub fn new(report: Option<RoundtripReport>) -> Self {
        ReplicaRestorer {
            report,
            warnings: Mutex::new(Vec::new()),
            restore: true,
            restored: Mutex::new(Vec::new()),
            unrestored: Mutex::new(Vec::new()),
        }
    }

    pub fn refusing() -> Self {
        ReplicaRestorer {
            restore: false,
            ..Self::new(None)
        }
    }

    pub fn warnings(&self) -> Vec<String> {
        read(&self.warnings)
    }

    pub fn restored(&self) -> Vec<String> {
        read(&self.restored)
    }

    pub fn unrestored(&self) -> Vec<String> {
        read(&self.unrestored)
    }

    fn warn(&self, line: String) {
        push(&self.warnings, line);
    }
}

impl mdconf::ModuleRestorer for ReplicaRestorer {
    fn restore(&self, owner: &str, kind: mdconf::ModuleKind, image: &[u8]) -> Option<Vec<u8>> {
        use crate::viewer::names::module_name;
        use crate::viewer::out::Lang;
        let path = format!("{owner}.{}", module_name(kind, Lang::En));
        if !self.restore {
            push(&self.unrestored, path);
            return None;
        }
        match restore(&path, image, self.report.as_ref()) {
            Ok(r) => {
                if r.status != "equal" && r.status != "empty" {
                    self.warn(format!("{path}: restored text, round trip {}", r.status));
                }
                push(&self.restored, path);
                Some(r.file_bytes())
            }
            Err(e) => {
                self.warn(format!("{path}: no text, the restorer {e}"));
                push(&self.unrestored, path);
                None
            }
        }
    }
}
