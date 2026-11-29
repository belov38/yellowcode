#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Visibility {
    #[default]
    Unknown,
    Visible,
    Partial,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalBound {
    pub source: String,
    pub bytes: u64,
}
#[derive(Clone, Debug, Default)]
pub struct Discovery {
    pub bounds: Vec<ExternalBound>,
    pub confirmed_unlimited: Vec<String>,
    pub physical_memory: Option<u64>,
    pub soft_limit: Option<u64>,
    pub visibility: Visibility,
    pub warnings: Vec<String>,
    pub membership: String,
    pub membership_confirmed: bool,
}
impl Discovery {
    pub fn finite(source: impl Into<String>, bytes: u64) -> Self {
        Self {
            bounds: vec![ExternalBound {
                source: source.into(),
                bytes,
            }],
            visibility: Visibility::Visible,
            membership_confirmed: true,
            ..Self::default()
        }
    }
}
pub(crate) mod host;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod windows_job;
pub const WINDOWS_JOB: &str = "windows-job";
pub fn discover() -> Discovery {
    #[cfg(target_os = "linux")]
    {
        linux::discover()
    }
    #[cfg(target_os = "windows")]
    {
        let (limit, visibility) = windows_job::discover();
        let mut d = Discovery {
            physical_memory: host::memory().0,
            visibility,
            membership_confirmed: visibility != Visibility::Unknown,
            ..Discovery::default()
        };
        match limit {
            Some(bytes) => d.bounds.push(ExternalBound {
                source: WINDOWS_JOB.into(),
                bytes,
            }),
            None if visibility != Visibility::Unknown => {
                d.confirmed_unlimited.push(WINDOWS_JOB.into())
            }
            None => {}
        }
        if visibility == Visibility::Unknown {
            d.warnings
                .push("The memory limits of the current Windows job could not be read".into());
        }
        d
    }
    #[cfg(target_os = "macos")]
    {
        Discovery {
            physical_memory: host::memory().0,
            visibility: Visibility::Visible,
            membership_confirmed: true,
            ..Discovery::default()
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Discovery { warnings: vec!["Native process/container memory discovery unavailable; use explicit deployment envelope".into()], ..Discovery::default() }
    }
}
