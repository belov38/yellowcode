#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason(Box<str>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanicKind {
    Crash,
    Caught,
}

const UNCLASSIFIED: &str = "unclassified.bad_code";
pub const UNCLASSIFIED_NONE: &str = "unclassified.none";
const MAX_PANIC_CODE_BYTES: usize = 120;
const MAX_CODE_BYTES: usize = 64;
const MAX_SLUG_BYTES: usize = 40;
const MAX_PANIC_LINE: u32 = 999_999;
const DEPTH_LIMIT: usize = 32;

impl Reason {
    pub fn new(code: &'static str) -> Reason {
        Reason::checked(code)
    }

    pub fn derived(prefix: &'static str, part: &'static str, fallback: &'static str) -> Reason {
        let head = part.split(':').next().unwrap_or_default();
        match slug(head) {
            Some(slug) => Reason::checked(&format!("{prefix}.{slug}")),
            None => Reason::new(fallback),
        }
    }

    pub(crate) fn panic_at(kind: PanicKind, file: &str, line: u32) -> Reason {
        let head = match kind {
            PanicKind::Crash => "crash",
            PanicKind::Caught => "panic",
        };
        let place = match workspace_path(file) {
            Some(path) if line <= MAX_PANIC_LINE => {
                let place = format!("{head}.{path}:{line}");
                if place.len() > MAX_PANIC_CODE_BYTES {
                    format!("{head}.external")
                } else {
                    place
                }
            }
            _ => format!("{head}.external"),
        };
        Reason(place.into_boxed_str())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn checked(code: &str) -> Reason {
        if grammar_ok(code) {
            Reason(code.into())
        } else {
            Reason(UNCLASSIFIED.into())
        }
    }
}

fn grammar_ok(code: &str) -> bool {
    if code.len() > MAX_CODE_BYTES {
        return false;
    }
    let mut segments = code.split('.');
    let first_ok = segments.next().is_some_and(|first| {
        first.starts_with(|c: char| c.is_ascii_lowercase())
            && first
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    });
    let rest = segments
        .map(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
        .collect::<Vec<_>>();
    first_ok && (1..=3).contains(&rest.len()) && rest.iter().all(|ok| *ok)
}

fn slug(text: &str) -> Option<String> {
    if text.chars().any(|c| !c.is_ascii() && c.is_alphabetic()) {
        return None;
    }
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.truncate(MAX_SLUG_BYTES);
    let trimmed = out.trim_matches('_');
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn workspace_path(file: &str) -> Option<String> {
    let path = file.replace('\\', "/");
    if path.contains("/.cargo/") || path.contains("/rustc/") {
        return None;
    }
    let start = path
        .match_indices("crates/")
        .filter(|(at, _)| *at == 0 || path.as_bytes().get(at - 1) == Some(&b'/'))
        .map(|(at, _)| at)
        .last()?;
    let tail = path.get(start..)?;
    let stem = tail.strip_suffix(".rs")?;
    let allowed = stem
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'/' | b'-'));
    (allowed && stem.len() > "crates/".len()).then(|| tail.to_owned())
}

#[derive(Default)]
struct Slot {
    reason: Option<Reason>,
    panic: Option<(Box<str>, u32)>,
}

static SLOT: std::sync::Mutex<Slot> = std::sync::Mutex::new(Slot {
    reason: None,
    panic: None,
});

fn slot() -> std::sync::MutexGuard<'static, Slot> {
    SLOT.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn note(reason: Reason) {
    let mut slot = slot();
    if slot.reason.is_none() {
        slot.reason = Some(reason);
    }
}

type Place = (Box<str>, u32);

thread_local! {
    static THREAD_PANIC: std::cell::RefCell<Option<Place>> = const { std::cell::RefCell::new(None) };
}

fn set_thread_panic(place: Option<Place>) -> Option<Place> {
    THREAD_PANIC
        .try_with(|cell| {
            cell.try_borrow_mut()
                .map(|mut stored| std::mem::replace(&mut *stored, place))
                .ok()
                .flatten()
        })
        .ok()
        .flatten()
}

pub(crate) fn note_panic(file: &str, line: u32) {
    set_thread_panic(Some((file.into(), line)));
    let mut slot = slot();
    if slot.panic.is_none() {
        slot.panic = Some((file.into(), line));
    }
}

pub fn install_panic_hook() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(at) = info.location() {
                note_panic(at.file(), at.line());
            }
            previous(info);
        }));
    });
}

pub fn take() -> Option<Reason> {
    set_thread_panic(None);
    let (reason, panic) = {
        let mut slot = slot();
        (slot.reason.take(), slot.panic.take())
    };
    reason.or_else(|| panic.map(|(file, line)| Reason::panic_at(PanicKind::Caught, &file, line)))
}

pub fn take_crash() -> Reason {
    let (file, line) = set_thread_panic(None).unwrap_or_else(|| ("".into(), 0));
    Reason::panic_at(PanicKind::Crash, &file, line)
}

#[doc(hidden)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug)]
pub struct Tagged {
    code: &'static str,
    error: crate::Error,
}

impl std::fmt::Display for Tagged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for Tagged {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.error.source()
    }
}

pub fn tag(code: &'static str, error: impl Into<crate::Error>) -> crate::Error {
    Box::new(Tagged {
        code,
        error: error.into(),
    })
}

enum Hit {
    Strong(&'static str),
    Weak(&'static str),
}

pub fn classify(error: &(dyn std::error::Error + 'static)) -> Option<Reason> {
    let mut weak = None;
    let mut current = Some(error);
    for _ in 0..DEPTH_LIMIT {
        let Some(error) = current else { break };
        match code_of(error) {
            Some(Hit::Strong(code)) => return Some(Reason::new(code)),
            Some(Hit::Weak(code)) => {
                weak.get_or_insert(code);
            }
            None => {}
        }
        current = error.source();
    }
    weak.map(Reason::new)
}

fn code_of(error: &(dyn std::error::Error + 'static)) -> Option<Hit> {
    use Hit::{Strong, Weak};
    if let Some(error) = error.downcast_ref::<Tagged>() {
        return Some(Strong(error.code));
    }
    if error.is::<crate::viewer::path::PathError>() {
        return Some(Strong("user.path"));
    }
    if let Some(error) = error.downcast_ref::<std::io::Error>() {
        return match error.kind() {
            std::io::ErrorKind::NotFound => Some(Strong("user.file_not_found")),
            std::io::ErrorKind::PermissionDenied => Some(Strong("user.access_denied")),
            _ => None,
        };
    }
    if error.is::<query_console::NotABase>() {
        return Some(Strong("ib.open.path"));
    }
    if error.is::<memory_budget::policy::ConfigError>() {
        return Some(Strong("user.memory_config"));
    }
    if error.is::<memory_budget::BudgetError>() || error.is::<memory_budget::MemoryLimit>() {
        return Some(Strong("limit.memory"));
    }
    if let Some(error) = error.downcast_ref::<crate::service::input::InputError>() {
        return Some(Strong(match error {
            crate::service::input::InputError::Memory(_) => "limit.memory",
            _ => "user.input",
        }));
    }
    if let Some(error) = error.downcast_ref::<infobase::Error>() {
        return Some(match error {
            infobase::Error::Memory(_) => Strong("limit.memory"),
            infobase::Error::Engine(inner) => engine_code(inner).unwrap_or(Weak("ib.open")),
            infobase::Error::Unsupported(_)
            | infobase::Error::UnsupportedStatic(_)
            | infobase::Error::DynamicUpdate(_) => Strong("ib.unsupported"),
            infobase::Error::Config(_) | infobase::Error::ConfigTable { .. } => Weak("config.read"),
            _ => Weak("ib.open"),
        });
    }
    if let Some(error) = error.downcast_ref::<onecd::Error>() {
        return engine_code(error);
    }
    if error.is::<mdconf::Error>() {
        return Some(Weak("config.read"));
    }
    if let Some(error) = error.downcast_ref::<edt::Error>() {
        return Some(match error {
            edt::Error::Refused { .. } => Strong("convert.edt.refused"),
            _ => Weak("convert.edt"),
        });
    }
    None
}

fn engine_code(error: &onecd::Error) -> Option<Hit> {
    match error {
        onecd::Error::Corrupt { .. } | onecd::Error::CorruptStatic { .. } => {
            Some(Hit::Strong("ib.corrupt"))
        }
        onecd::Error::Unsupported(_) => Some(Hit::Strong("ib.unsupported")),
        onecd::Error::Locked { .. } => Some(Hit::Strong("ib.locked")),
        onecd::Error::Memory(_) => Some(Hit::Strong("limit.memory")),
        _ => None,
    }
}
