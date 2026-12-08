use std::sync::Arc;

use appobj::Application;
use bsl_prim::{BslDate, Collation, CompatMode, Number};
use bsl_vm::{IbRegionalSettings, Lang, SessionEnv};

pub fn at_clock(base: Arc<dyn SessionEnv>, clock: Option<&str>) -> Arc<dyn SessionEnv> {
    match clock.and_then(utc_of) {
        Some(start) => Arc::new(Running {
            base,
            start,
            since: std::time::Instant::now(),
        }),
        None => base,
    }
}

pub fn session_now(app: &Arc<Application>, env: Arc<dyn SessionEnv>) -> BslDate {
    let fallback = env.now_utc();
    let catalog = platform_catalog::catalog();
    let mut reg = bsl_vm::Registry::new(catalog);
    bsl_stdlib::register(&mut reg);
    let rt = bsl_vm::Runtime::new(catalog, reg, app.host());
    let mut ex = rt.execution(env, bsl_vm::ExecOptions::default());
    match ex.call_global("ТекущаяДата", &mut []) {
        Ok(bsl_vm::Value::Date(d)) => d,
        _ => fallback,
    }
}

pub fn session_today(app: &Arc<Application>, env: Arc<dyn SessionEnv>) -> Option<String> {
    let p = session_now(app, env).parts();
    (p.year > 0).then(|| format!("{:02}.{:02}.{:04}", p.day, p.month, p.year))
}

struct Running {
    base: Arc<dyn SessionEnv>,
    start: BslDate,
    since: std::time::Instant,
}

impl SessionEnv for Running {
    fn reuse_clock(&self) -> std::time::Duration {
        self.base.reuse_clock()
    }
    fn locale(&self) -> &str {
        self.base.locale()
    }
    fn ib_locale(&self) -> &str {
        self.base.ib_locale()
    }
    fn collation(&self) -> &dyn Collation {
        self.base.collation()
    }
    fn interface_language(&self) -> Lang {
        self.base.interface_language()
    }
    fn presentation_language(&self) -> Lang {
        self.base.presentation_language()
    }
    fn config_language(&self) -> &str {
        self.base.config_language()
    }
    fn ib_regional_settings(&self) -> Option<Arc<IbRegionalSettings>> {
        self.base.ib_regional_settings()
    }
    fn time_zone(&self) -> &str {
        self.base.time_zone()
    }
    fn now_utc(&self) -> BslDate {
        let ms = self.since.elapsed().as_millis();
        match Number::parse(&format!("{}.{:03}", ms / 1000, ms % 1000)) {
            Some(n) => self.start.add_seconds(&n),
            None => self.start,
        }
    }
    fn compat(&self) -> CompatMode {
        self.base.compat()
    }
    fn code_pages(&self) -> [&str; 3] {
        self.base.code_pages()
    }
}

fn utc_of(t: &str) -> Option<BslDate> {
    let n = |a: usize, b: usize| t.get(a..b)?.parse::<u32>().ok();
    if t.len() != 19 {
        return None;
    }
    BslDate::from_parts(
        n(0, 4)?,
        n(5, 7)?,
        n(8, 10)?,
        n(11, 13)?,
        n(14, 16)?,
        n(17, 19)?,
    )
}
