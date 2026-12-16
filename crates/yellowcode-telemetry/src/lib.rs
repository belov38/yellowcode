#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const URL: Option<&str> = option_env!("YELLOWCODE_TELEMETRY_URL");

pub const ENV: &str = "YELLOWCODE_TELEMETRY";

pub const PAGE: &str = "https://yellowcode.dev/telemetry/";

pub const SEND_TIMEOUT: Duration = Duration::from_millis(2500);

const KEEP_DAYS: i64 = 35;
const MAX_PENDING: usize = 2000;
const MAX_COUNTERS: usize = 500;
const MAX_WORDS: usize = 10;
const MAX_COMMAND: usize = 80;
const MAX_N: u64 = 1_000_000;
const CHANNELS: &[&str] = &[
    "npm",
    "pypi",
    "scoop",
    "deb",
    "rpm",
    "appimage",
    "macos-app",
    "windows-installer",
    "docker",
    "archive",
    "unknown",
];
const OUTCOMES: &[&str] = &["ok", "error", "usage", "refused", "interrupted", "crash"];
const UNCLASSIFIED: &str = "unclassified.bad_code";
const MAX_CODE: usize = 64;
const MAX_PLACE: usize = 120;
const LANGS: &[&str] = &["ru", "en", "other"];

const CI_VARS: &[&str] = &[
    "CI",
    "GITHUB_ACTIONS",
    "GITLAB_CI",
    "TF_BUILD",
    "BUILDKITE",
    "JENKINS_URL",
    "TEAMCITY_VERSION",
    "BITBUCKET_BUILD_NUMBER",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Cli,
    Desktop,
    Server,
}

impl Product {
    fn as_str(self) -> &'static str {
        match self {
            Product::Cli => "cli",
            Product::Desktop => "desktop",
            Product::Server => "server",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Console,
    Window,
}

impl Program {
    fn name(self) -> &'static str {
        match self {
            Program::Console => "console",
            Program::Window => "window",
        }
    }

    fn products(self) -> &'static [&'static str] {
        match self {
            Program::Console => &["cli", "server"],
            Program::Window => &["desktop"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Error,
    Usage,
    Refused,
    Interrupted,
    Crash,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Error => "error",
            Outcome::Usage => "usage",
            Outcome::Refused => "refused",
            Outcome::Interrupted => "interrupted",
            Outcome::Crash => "crash",
        }
    }

    fn has_reason(self) -> bool {
        matches!(self, Outcome::Error | Outcome::Refused | Outcome::Crash)
    }
}

pub fn reason_ok(code: &str) -> bool {
    dotted_ok(code) || place_ok(code)
}

fn dotted_ok(code: &str) -> bool {
    let word = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    let mut parts = code.split('.');
    let head = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    code.len() <= MAX_CODE
        && head.starts_with(|c: char| c.is_ascii_lowercase())
        && word(head)
        && (1..=3).contains(&rest.len())
        && rest.iter().all(|s| word(s))
}

fn place_ok(code: &str) -> bool {
    let Some(rest) = code
        .strip_prefix("crash.")
        .or_else(|| code.strip_prefix("panic."))
    else {
        return false;
    };
    if code.len() > MAX_PLACE {
        return false;
    }
    if rest == "external" {
        return true;
    }
    let Some((path, line)) = rest
        .strip_prefix("crates/")
        .and_then(|r| r.rsplit_once(".rs:"))
    else {
        return false;
    };
    !path.is_empty()
        && path.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'/' | b'-')
        })
        && (1..=6).contains(&line.len())
        && line.bytes().all(|b| b.is_ascii_digit())
}

fn clean_reason(outcome: Outcome, reason: Option<&str>) -> Option<&str> {
    let reason = reason.filter(|_| outcome.has_reason())?;
    Some(if reason_ok(reason) {
        reason
    } else {
        UNCLASSIFIED
    })
}

pub type Known = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Off {
    NotBuilt,
    Env(&'static str),
    User,
    NoDir,
}

pub fn dir() -> Option<PathBuf> {
    dir_from(&|name| std::env::var_os(name))
}

fn dir_from(var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = if cfg!(windows) {
        absolute("APPDATA")?
    } else if cfg!(target_os = "macos") {
        absolute("HOME")?
            .join("Library")
            .join("Application Support")
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|h| h.join(".config")))?
    };
    Some(base.join("yellowcode").join("telemetry"))
}

pub fn state(
    url: Option<&str>,
    dir: Option<&Path>,
    var: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), Off> {
    if url.is_none_or(str::is_empty) {
        return Err(Off::NotBuilt);
    }
    let value = |name: &str| var(name).map(|v| v.to_string_lossy().trim().to_ascii_lowercase());
    if value(ENV).is_some_and(|v| matches!(v.as_str(), "0" | "off" | "false" | "no")) {
        return Err(Off::Env(ENV));
    }
    let set = |v: &String| !v.is_empty() && v != "0" && v != "false";
    if value("DO_NOT_TRACK").is_some_and(|v| set(&v)) {
        return Err(Off::Env("DO_NOT_TRACK"));
    }
    if let Some(name) = CI_VARS
        .iter()
        .find(|name| value(name).is_some_and(|v| set(&v)))
    {
        return Err(Off::Env(name));
    }
    if var("CARGO_MANIFEST_DIR").is_some() {
        return Err(Off::Env("CARGO_MANIFEST_DIR"));
    }
    let dir = dir.ok_or(Off::NoDir)?;
    if is_off(dir) {
        return Err(Off::User);
    }
    Ok(())
}

fn is_off(dir: &Path) -> bool {
    dir.join("off").exists()
}

fn locked<T>(dir: &Path, f: impl FnOnce() -> T) -> Option<T> {
    fs::create_dir_all(dir).ok()?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("lock"))
        .ok()?;
    file.lock().ok()?;
    let result = f();
    let _ = file.unlock();
    Some(result)
}

pub fn set_enabled(dir: &Path, on: bool) -> io::Result<()> {
    if on {
        return match fs::remove_file(dir.join("off")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(dir)?;
    fs::write(dir.join("off"), b"")?;
    let clear = || -> io::Result<()> {
        let entries = match fs::read_dir(dir.join("pending")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        for entry in entries {
            let path = entry?.path();
            match fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    return Err(io::Error::new(e.kind(), format!("{}: {e}", path.display())));
                }
                _ => {}
            }
        }
        Ok(())
    };
    locked(dir, clear).unwrap_or_else(|| {
        Err(io::Error::other(
            "the lock of the directory cannot be taken",
        ))
    })
}

pub fn stored_id(dir: &Path) -> Option<String> {
    let text = read_small(&dir.join("id"), 64)?;
    let id = String::from_utf8(text).ok()?;
    let id = id.trim();
    is_uuid4(id).then(|| id.to_owned())
}

fn read_small(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

#[allow(clippy::too_many_arguments, reason = "one call per finished command")]
pub fn count(
    program: Program,
    product: Product,
    version: &str,
    lang: &'static str,
    known: Known,
    command: Vec<String>,
    outcome: Outcome,
    reason: Option<&str>,
    timeout: Duration,
) -> Option<String> {
    let deadline = Instant::now() + timeout;
    let version = version.to_owned();
    let reason = reason.map(str::to_owned);
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("telemetry".into())
        .spawn(move || {
            let Some(telemetry) = Telemetry::start(program, &version, lang, known) else {
                let _ = tx.send(None);
                return;
            };
            let _ = tx.send(Some(telemetry.notice()));
            telemetry.record(
                product,
                command.iter().map(String::as_str),
                outcome,
                reason.as_deref(),
            );
            telemetry.send_due(deadline);
            let _ = tx.send(None);
        });
    if spawned.is_err() {
        return None;
    }
    let left = || deadline.saturating_duration_since(Instant::now());
    let notice = rx.recv_timeout(left()).ok().flatten().flatten();
    let _ = rx.recv_timeout(left());
    notice
}

#[derive(Clone)]
pub struct Telemetry {
    dir: PathBuf,
    endpoint: Endpoint,
    program: Program,
    version: String,
    lang: &'static str,
    channel: &'static str,
    id: String,
    first_run: bool,
    known: Known,
}

impl Telemetry {
    pub fn start(
        program: Program,
        version: &str,
        lang: &'static str,
        known: Known,
    ) -> Option<Self> {
        let dir = dir();
        let var = |name: &str| std::env::var_os(name);
        state(URL, dir.as_deref(), &var).ok()?;
        Self::with(URL?, dir?, program, version, lang, channel(&var), known)
    }

    fn with(
        url: &str,
        dir: PathBuf,
        program: Program,
        version: &str,
        lang: &'static str,
        channel: &'static str,
        known: Known,
    ) -> Option<Self> {
        let endpoint = Endpoint::parse(url)?;
        let (id, first_run) = ensure_id(&dir).ok()?;
        Some(Self {
            dir,
            endpoint,
            program,
            version: version.to_owned(),
            lang,
            channel,
            id,
            first_run,
            known,
        })
    }

    pub fn notice(&self) -> Option<String> {
        self.first_run.then(|| {
            format!(
                "yellowcode: раз в день отправляется анонимная статистика: какие команды запускались и чем \
                 закончились, версия и ОС; без путей, имён, текстов и данных баз. Отключить: {ENV}=off или \
                 yellowcode telemetry off. Подробнее: {PAGE}"
            )
        })
    }

    pub fn is_off(&self) -> bool {
        is_off(&self.dir)
    }

    pub fn record<'a>(
        &self,
        product: Product,
        command: impl IntoIterator<Item = &'a str>,
        outcome: Outcome,
        reason: Option<&str>,
    ) {
        let Some(command) = command_path(command) else {
            return;
        };
        if !self.program.products().contains(&product.as_str())
            || !(self.known)(product.as_str(), &command)
        {
            return;
        }
        let day = utc_day(SystemTime::now());
        let reason = clean_reason(outcome, reason);
        let mut line = serde_json::json!({
            "day": day,
            "product": product.as_str(),
            "version": self.version,
            "channel": self.channel,
            "lang": self.lang,
            "command": command,
            "outcome": outcome.as_str(),
            "n": 1,
        });
        if let (Some(reason), Some(fields)) = (reason, line.as_object_mut()) {
            fields.insert("reason".to_owned(), reason.into());
        }
        let line = line.to_string();
        let suffix = if reason.is_some() || outcome == Outcome::Crash {
            ".r.json"
        } else {
            ".json"
        };
        let pending = self.dir.join("pending");
        locked(&self.dir, || {
            if self.is_off() || queued(&pending) >= MAX_PENDING {
                return;
            }
            let _ = fs::create_dir_all(&pending).and_then(|()| {
                write_new(
                    &pending.join(format!("{day}-{}{suffix}", hex(&random::<8>()))),
                    line.as_bytes(),
                )
            });
        });
    }

    pub fn send_if_due(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let this = self.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("telemetry-send".into())
            .spawn(move || {
                let _ = tx.send(this.send_due(deadline));
            });
        spawned.is_ok()
            && rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or(false)
    }

    pub fn daily(self: Arc<Self>, product: Product, command: &'static [&'static str]) {
        let _ = std::thread::Builder::new()
            .name("telemetry-daily".into())
            .spawn(move || {
                let mut counted = String::new();
                loop {
                    std::thread::sleep(Duration::from_secs(3600));
                    if self.is_off() {
                        return;
                    }
                    let today = utc_day(SystemTime::now());
                    if today != counted {
                        self.record(product, command.iter().copied(), Outcome::Ok, None);
                        counted = today;
                    }
                    self.send_due(Instant::now() + SEND_TIMEOUT);
                }
            });
    }

    fn send_due(&self, deadline: Instant) -> bool {
        let today = utc_day(SystemTime::now());
        if self.is_off() || Instant::now() >= deadline || !self.claim_day(&today) {
            return false;
        }
        let Ok(addrs) = (self.endpoint.host.as_str(), self.endpoint.port).to_socket_addrs() else {
            return false;
        };
        let addrs: Vec<SocketAddr> = addrs.collect();
        locked(&self.dir, || {
            if self.is_off() {
                return false;
            }
            let (counters, files) = collect(
                &self.dir.join("pending"),
                &today,
                self.program,
                &self.version,
                &*self.known,
            );
            if counters.is_empty() {
                return false;
            }
            let body = serde_json::json!({
                "install_id": self.id,
                "os": os(),
                "arch": arch(),
                "counts": counters,
            })
            .to_string();
            match post(
                &self.endpoint,
                &addrs,
                &self.version,
                body.as_bytes(),
                deadline,
            ) {
                Ok(status) if (200..300).contains(&status) => {
                    for file in files {
                        let _ = fs::remove_file(file);
                    }
                    true
                }
                _ => false,
            }
        })
        .unwrap_or(false)
    }

    fn claim_day(&self, today: &str) -> bool {
        let prefix = format!("attempt-{}-", self.program.name());
        let name = format!("{prefix}{today}");
        locked(&self.dir, || {
            if write_new(&self.dir.join(&name), b"").is_err() {
                return false;
            }
            if let Ok(entries) = fs::read_dir(&self.dir) {
                for entry in entries.flatten() {
                    let other = entry.file_name();
                    let other = other.to_string_lossy();
                    if other.starts_with(&prefix) && other != name {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
            true
        })
        .unwrap_or(false)
    }
}

fn ensure_id(dir: &Path) -> io::Result<(String, bool)> {
    if let Some(id) = stored_id(dir) {
        return Ok((id, false));
    }
    fs::create_dir_all(dir)?;
    let id = uuid4(random::<16>());
    let path = dir.join("id");
    match write_new(&path, id.as_bytes()) {
        Ok(()) => Ok((id, true)),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => match stored_id(dir) {
            Some(id) => Ok((id, false)),
            None => {
                fs::remove_file(&path)?;
                write_new(&path, id.as_bytes())?;
                Ok((id, true))
            }
        },
        Err(e) => Err(e),
    }
}

fn queue_name(name: &str) -> Option<&str> {
    let stem = name.strip_suffix(".json")?;
    let stem = stem.strip_suffix(".r").unwrap_or(stem);
    let (day, tag) = (stem.get(..10)?, stem.get(10..)?);
    let tag = tag.strip_prefix('-')?;
    let valid = tag.len() == 16
        && tag
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && real_day(day);
    valid.then_some(day)
}

fn real_day(day: &str) -> bool {
    days_from_civil(day)
        .and_then(|n| u64::try_from(n).ok())
        .is_some_and(|n| utc_day(UNIX_EPOCH + Duration::from_secs(n * 86_400)) == day)
}

fn queued(pending: &Path) -> usize {
    fs::read_dir(pending).map_or(0, |entries| {
        entries
            .flatten()
            .filter(|e| e.file_name().to_str().and_then(queue_name).is_some())
            .take(MAX_PENDING)
            .count()
    })
}

fn version_ok(version: &str) -> bool {
    let (core, pre) = version.split_once('-').unwrap_or((version, ""));
    let mut parts = core.split('.');
    let numbers = (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
    }) && parts.next().is_none();
    numbers
        && version.len() <= 32
        && pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        && (version.contains('-') != pre.is_empty())
}

struct Entry {
    day: String,
    product: &'static str,
    version: String,
    channel: &'static str,
    lang: &'static str,
    command: String,
    outcome: &'static str,
    reason: Option<String>,
    n: u64,
}

fn entry(bytes: &[u8], file_day: &str, oldest: i64, newest: i64) -> Option<Entry> {
    let v = serde_json::from_slice::<serde_json::Value>(bytes).ok()?;
    let text = |name: &str| v.get(name).and_then(serde_json::Value::as_str);
    let pick = |name: &str, list: &[&'static str]| {
        let value = text(name)?;
        list.iter().copied().find(|item| *item == value)
    };
    let day = text("day")?;
    let age = days_from_civil(day)?;
    let version = text("version")?;
    let n = v.get("n")?.as_u64()?;
    let valid = day == file_day
        && (oldest..=newest).contains(&age)
        && version_ok(version)
        && (1..=MAX_N).contains(&n);
    if !valid {
        return None;
    }
    let outcome = pick("outcome", OUTCOMES)?;
    let reason = match v.get("reason") {
        None => None,
        Some(r) => {
            let r = r.as_str().filter(|r| reason_ok(r))?;
            if !matches!(outcome, "error" | "refused" | "crash") {
                return None;
            }
            Some(r.to_owned())
        }
    };
    Some(Entry {
        day: day.to_owned(),
        product: pick("product", &["cli", "desktop", "server"])?,
        version: version.to_owned(),
        channel: pick("channel", CHANNELS)?,
        lang: pick("lang", LANGS)?,
        command: command_path(text("command")?.split(' '))?,
        outcome,
        reason,
        n,
    })
}

fn collect(
    pending: &Path,
    today: &str,
    program: Program,
    version: &str,
    known: &(dyn Fn(&str, &str) -> bool + Send + Sync),
) -> (Vec<serde_json::Value>, Vec<PathBuf>) {
    let (Ok(entries), Some(now)) = (fs::read_dir(pending), days_from_civil(today)) else {
        return (Vec::new(), Vec::new());
    };
    let mut counters: Vec<(Entry, Vec<PathBuf>)> = Vec::new();
    for dirent in entries.flatten() {
        let name = dirent.file_name();
        let Some(file_day) = name.to_str().and_then(queue_name) else {
            continue;
        };
        if !dirent.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let path = dirent.path();
        let entry = read_small(&path, 1024)
            .and_then(|bytes| entry(&bytes, file_day, now - KEEP_DAYS, now + 1));
        let Some(entry) = entry else {
            let _ = fs::remove_file(&path);
            continue;
        };
        if !program.products().contains(&entry.product) {
            continue;
        }
        if !known(entry.product, &entry.command) {
            if entry.version == version {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        let same = |e: &Entry| {
            (
                e.day.as_str(),
                e.product,
                e.version.as_str(),
                e.channel,
                e.lang,
                e.command.as_str(),
                e.outcome,
                e.reason.as_deref(),
            ) == (
                entry.day.as_str(),
                entry.product,
                entry.version.as_str(),
                entry.channel,
                entry.lang,
                entry.command.as_str(),
                entry.outcome,
                entry.reason.as_deref(),
            )
        };
        let full = counters.len() >= MAX_COUNTERS;
        match counters.iter_mut().find(|(e, _)| same(e)) {
            Some((total, files)) => {
                total.n = total.n.saturating_add(entry.n).min(MAX_N);
                files.push(path);
            }
            None if !full => counters.push((entry, vec![path])),
            None => {}
        }
    }
    let mut files = Vec::new();
    let counters = counters
        .into_iter()
        .map(|(e, paths)| {
            files.extend(paths);
            let mut counter = serde_json::json!({
                "day": e.day,
                "product": e.product,
                "version": e.version,
                "channel": e.channel,
                "lang": e.lang,
                "command": e.command,
                "outcome": e.outcome,
                "n": e.n,
            });
            if let (Some(reason), Some(fields)) = (e.reason, counter.as_object_mut()) {
                fields.insert("reason".to_owned(), reason.into());
            }
            counter
        })
        .collect();
    (counters, files)
}

pub fn command_path<'a>(words: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut path = String::new();
    for (i, word) in words.into_iter().enumerate() {
        let word = word.to_ascii_lowercase();
        let valid = i < MAX_WORDS
            && word.starts_with(|c: char| c.is_ascii_alphanumeric())
            && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !valid {
            return None;
        }
        if !path.is_empty() {
            path.push(' ');
        }
        path.push_str(&word);
    }
    (!path.is_empty() && path.len() <= MAX_COMMAND).then_some(path)
}

pub fn system_lang() -> &'static str {
    let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if value.starts_with("ru") {
        "ru"
    } else if value.starts_with("en") {
        "en"
    } else {
        "other"
    }
}

fn channel(var: &dyn Fn(&str) -> Option<OsString>) -> &'static str {
    let Ok(exe) = std::env::current_exe() else {
        return "unknown";
    };
    channel_of(&exe, var, &|p: &Path| p.exists())
}

fn channel_of(
    exe: &Path,
    var: &dyn Fn(&str) -> Option<OsString>,
    exists: &dyn Fn(&Path) -> bool,
) -> &'static str {
    let path = exe.to_string_lossy().replace('\\', "/").to_lowercase();
    if path.contains("/node_modules/") {
        "npm"
    } else if path.contains("/site-packages/") || path.contains("/dist-packages/") {
        "pypi"
    } else if path.contains("/scoop/apps/") {
        "scoop"
    } else if var("APPIMAGE").is_some() {
        "appimage"
    } else if path.contains(".app/contents/macos/") {
        "macos-app"
    } else if exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && exe
            .parent()
            .is_some_and(|d| exists(&d.join("uninstall.exe")))
    {
        "windows-installer"
    } else if path.starts_with("/usr/bin/") {
        if exists(Path::new("/var/lib/dpkg")) {
            "deb"
        } else {
            "rpm"
        }
    } else if exists(Path::new("/.dockerenv")) || var("container").is_some() {
        "docker"
    } else {
        "archive"
    }
}

fn os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

fn arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "other"
    }
}

#[derive(Clone)]
struct Endpoint {
    tls: bool,
    host: String,
    port: u16,
    authority: String,
    path: String,
}

impl Endpoint {
    fn parse(url: &str) -> Option<Self> {
        let (tls, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else {
            (false, url.strip_prefix("http://").filter(|_| cfg!(test))?)
        };
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !port.contains(']') => (host, port.parse::<u16>().ok()?),
            _ => (authority, if tls { 443 } else { 80 }),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        (!host.is_empty()).then(|| Self {
            tls,
            host: host.to_owned(),
            port,
            authority: authority.to_owned(),
            path: if path.is_empty() {
                "/".to_owned()
            } else {
                path.to_owned()
            },
        })
    }
}

struct Timed {
    sock: TcpStream,
    deadline: Instant,
}

impl Timed {
    fn arm(&self) -> io::Result<()> {
        let left = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        self.sock.set_read_timeout(Some(left))?;
        self.sock.set_write_timeout(Some(left))
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.arm()?;
        self.sock.read(buf)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.arm()?;
        self.sock.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.sock.flush()
    }
}

fn post(
    endpoint: &Endpoint,
    addrs: &[SocketAddr],
    version: &str,
    body: &[u8],
    deadline: Instant,
) -> io::Result<u16> {
    let left = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))
    };
    let mut sock = None;
    for addr in addrs {
        if let Ok(s) = TcpStream::connect_timeout(addr, left()?) {
            sock = Some(s);
            break;
        }
    }
    let sock = Timed {
        sock: sock.ok_or_else(|| io::Error::from(io::ErrorKind::ConnectionRefused))?,
        deadline,
    };
    let head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: yellowcode/{version}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        endpoint.path,
        endpoint.authority,
        body.len()
    );
    let answer = if endpoint.tls {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(endpoint.host.clone())
            .map_err(io::Error::other)?;
        let conn =
            rustls::ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
        exchange(
            &mut rustls::StreamOwned::new(conn, sock),
            head.as_bytes(),
            body,
        )?
    } else {
        let mut sock = sock;
        exchange(&mut sock, head.as_bytes(), body)?
    };
    let line = answer.split(|&b| b == b'\n').next().unwrap_or_default();
    let line = String::from_utf8_lossy(line);
    let mut parts = line.split_whitespace();
    match (
        parts.next(),
        parts.next().and_then(|code| code.parse().ok()),
    ) {
        (Some(v), Some(code)) if v.starts_with("HTTP/1.") => Ok(code),
        _ => Err(io::Error::other("bad answer")),
    }
}

fn exchange(stream: &mut (impl Read + Write), head: &[u8], body: &[u8]) -> io::Result<Vec<u8>> {
    stream.write_all(head)?;
    stream.write_all(body)?;
    stream.flush()?;
    let mut answer = Vec::new();
    let mut buf = [0u8; 512];
    while !answer.contains(&b'\n') && answer.len() < 4096 {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        answer.extend_from_slice(buf.get(..n).unwrap_or_default());
    }
    Ok(answer)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
            ^ u128::from(std::process::id());
        for (b, n) in bytes.iter_mut().zip(nanos.to_le_bytes().iter().cycle()) {
            *b = *n;
        }
    }
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn uuid4(mut b: [u8; 16]) -> String {
    if let Some(v) = b.get_mut(6) {
        *v = (*v & 0x0f) | 0x40;
    }
    if let Some(v) = b.get_mut(8) {
        *v = (*v & 0x3f) | 0x80;
    }
    let h = hex(&b);
    let part = |r: std::ops::Range<usize>| h.get(r).unwrap_or_default();
    format!(
        "{}-{}-{}-{}-{}",
        part(0..8),
        part(8..12),
        part(12..16),
        part(16..20),
        part(20..32)
    )
}

fn is_uuid4(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, &c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            14 => c == b'4',
            19 => matches!(c, b'8' | b'9' | b'a' | b'b'),
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(&c),
        })
}

fn utc_day(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let days = i64::try_from(secs / 86_400).unwrap_or_default();
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn days_from_civil(day: &str) -> Option<i64> {
    if day.len() != 10 {
        return None;
    }
    let mut it = day.splitn(3, '-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}
