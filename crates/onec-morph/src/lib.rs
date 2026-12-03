#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
#![forbid(unsafe_code)]

pub mod dict;
mod names;
mod number;
mod params;
mod words;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub use dict::Dict;
pub use number::{Num, number_declensions};
pub use words::string_declensions;

pub const VERSION: &str = "8.5.1.1529";
pub const FILE: &str = "dec_ru.dat";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Native {
    BadParameterValue(String),
    UnitWithNumber,
    UnitWithPhrase,
    OrdinalFraction,
    IncompatibleParameters,
    FractionDigits,
}

impl Native {
    pub fn message(&self) -> String {
        match self {
            Native::BadParameterValue(k) => {
                format!("Ошибка в переданном параметре: Значение параметра \"{k}\" не поддерживается")
            }
            Native::UnitWithNumber => "Переданная единица измерения не может употребляться с переданным числом".into(),
            Native::UnitWithPhrase => {
                "Переданная единица измерения не может употребляться с переданным словосочетанием".into()
            }
            Native::OrdinalFraction => "Переданное число не может быть порядковым числительным".into(),
            Native::IncompatibleParameters => {
                "Переданные значения параметров \"ПЧ\" и \"ЧС\" не могут использоваться вместе".into()
            }
            Native::FractionDigits => "Число разрядов дробной части, указанное в параметре \
                                       \"СклоняемыеЕдиницыИзмерения\", не может иметь переданное значение"
                .into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Native(Native),
    Refused(String),
    Dictionary(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Native(n) => f.write_str(&n.message()),
            Error::Refused(why) => write!(f, "declension not reproduced: {why}"),
            Error::Dictionary(why) => write!(f, "declension dictionary {FILE}: {why}"),
        }
    }
}

impl std::error::Error for Error {}

pub fn candidates() -> Vec<PathBuf> {
    candidates_with(|k| std::env::var_os(k))
}

fn candidates_with(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(root) = env("ONEC_PLATFORM_DATA") {
        v.push(
            PathBuf::from(root)
                .join(VERSION)
                .join("extra")
                .join("morph")
                .join(FILE),
        );
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(p) = env(var) {
            roots.push(PathBuf::from(p).join("1cv8"));
        }
    }
    roots.push(PathBuf::from("/opt/1cv8/x86_64"));
    roots.push(PathBuf::from("/opt/1cv8/aarch64"));
    roots.push(PathBuf::from("/Applications/1cv8.localized"));
    for r in roots {
        v.extend(installed(&r));
    }
    v
}

fn installed(r: &Path) -> Vec<PathBuf> {
    let mut v = vec![
        r.join(VERSION).join("bin").join(FILE),
        r.join(VERSION).join(FILE),
    ];
    let mut others: Vec<PathBuf> = std::fs::read_dir(r)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()) != Some(VERSION))
        .collect();
    others.sort();
    for o in others.into_iter().rev() {
        v.push(o.join("bin").join(FILE));
        v.push(o.join(FILE));
    }
    v
}

pub fn locate() -> Option<PathBuf> {
    first_file(candidates())
}

fn first_file(c: Vec<PathBuf>) -> Option<PathBuf> {
    c.into_iter().find(|p| p.is_file())
}

pub fn shared(path: &Path) -> Result<Arc<Dict>, Error> {
    type Opened = Vec<(PathBuf, Arc<Dict>)>;
    static CACHE: OnceLock<Mutex<Opened>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut g = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, d)) = g.iter().find(|(p, _)| p == path) {
        return Ok(Arc::clone(d));
    }
    let d = Arc::new(Dict::open(path)?);
    g.push((path.to_path_buf(), Arc::clone(&d)));
    Ok(d)
}

pub fn default_dict() -> Result<Arc<Dict>, Error> {
    DEFAULT
        .get_or_init(|| {
            let p = default_path().ok_or_else(|| {
                Error::Dictionary("not found (ONEC_PLATFORM_DATA or an installed platform)".into())
            })?;
            shared(p)
        })
        .clone()
}

pub fn default_path() -> Option<&'static Path> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(locate).as_deref()
}

static DEFAULT: OnceLock<Result<Arc<Dict>, Error>> = OnceLock::new();

pub const RESIDENT_ESTIMATE: u64 = 48 << 20;

pub fn default_resident_bytes() -> u64 {
    match DEFAULT.get() {
        Some(Ok(d)) => d.resident_bytes(),
        Some(Err(_)) => 0,
        None if default_path().is_none() => 0,
        None => RESIDENT_ESTIMATE,
    }
}
