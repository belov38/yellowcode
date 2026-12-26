use super::record::{JobRecord, JobState, SentError, SentMessage};
use crate::session::{
    AppKind, CallOptions, JobFlags, NoHooks, SessionHooks, SessionStart, SessionUser,
};
use crate::{Application, ModuleTarget};
use bsl_vm::{
    Arg, BslDate, Exception, ExecOptions, Execution, FatalKind, Runtime, SessionEnv, SharedValue,
    Value,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Weak};

pub struct JobStart {
    pub(crate) record: Arc<JobRecord>,
    pub(crate) user: SessionUser,
    pub(crate) module: String,
    pub(crate) method: String,
    pub(crate) args: Vec<SharedValue>,
    pub(crate) parent_temp: Option<Arc<std::sync::Mutex<crate::temp_storage::JobSide>>>,
    pub(crate) safe_mode: bool,
    pub(crate) area_zone: Option<String>,
}

impl JobStart {
    pub fn cancel_flag(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.record.cancel.clone()
    }
}

impl std::fmt::Debug for JobStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobStart")
            .field("module", &self.module)
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

pub trait JobHost: Send + Sync {
    fn start(&self, job: JobStart) -> Result<(), String>;
}

pub fn run_job(
    app: &Application,
    ex: &mut Execution,
    job: JobStart,
    number: u32,
    hooks: &mut dyn SessionHooks,
) {
    let record = job.record.clone();
    let method = format!("{}.{}", job.module, job.method);
    let result = catch_unwind(AssertUnwindSafe(|| run_body(app, ex, job, number, hooks)));
    let (state, error) = match result {
        Ok(end) => end,
        Err(_) => (
            JobState::Failed,
            Some(SentError::text("Внутренняя ошибка реплики")),
        ),
    };
    if state == JobState::Failed {
        let mut why = String::new();
        let mut e = error.as_ref();
        while let Some(x) = e {
            if !why.is_empty() {
                why.push_str(" <- ");
            }
            why.push_str(&x.description);
            if !x.module_name.is_empty() {
                why.push_str(&format!(" ({}, line {})", x.module_name, x.line));
            }
            e = x.cause.as_deref();
        }
        eprintln!("yellowcode: the background job {method} failed: {why}");
    }
    let end = local_now(ex).unwrap_or(BslDate::EMPTY);
    if record.finish(state, end, error) {
        app.bg_jobs.notify();
    }
}

fn run_body(
    app: &Application,
    ex: &mut Execution,
    job: JobStart,
    number: u32,
    hooks: &mut dyn SessionHooks,
) -> (JobState, Option<SentError>) {
    let start = SessionStart {
        user: job.user.clone(),
        number,
        app: AppKind::BackgroundJob,
        computer: String::new(),
        started_at: ex.env().now_utc(),
    };
    let mut state = match app.start_session_of(
        ex,
        start,
        Some((job.record.clone(), job.area_zone.clone())),
        hooks,
    ) {
        Ok(s) => s,
        Err(e) => return (JobState::Failed, Some(SentError::text(&e.to_string()))),
    };
    if let Some(side) = &job.parent_temp {
        state.temp.set_parent(side.clone());
    }
    app.begin_call(
        ex,
        state,
        CallOptions {
            safe_mode_disabled: false,
            job: Some(JobFlags::default()),
        },
    );
    ex.set_caller_safe_mode(job.safe_mode);
    let r = call_method(app, ex, &job);
    ex.set_caller_safe_mode(false);
    move_messages(ex, &job.record);
    let _ = app.end_call(ex);
    match r {
        Ok(_) => (JobState::Completed, None),
        Err(Exception::Catchable(info)) => (JobState::Failed, Some(SentError::of(&info))),
        Err(Exception::Fatal(f)) if f.kind == FatalKind::Cancelled => {
            let text = format!("{} ", cancelled_text(ex));
            let mut e = SentError::text(&text);
            e.cause = Some(Box::new(SentError::text(&text)));
            (JobState::Canceled, Some(e))
        }
        Err(Exception::Fatal(f)) => (JobState::Failed, Some(SentError::text(&f.text))),
    }
}

const TOO_FEW: &str = "Недостаточно фактических параметров для метода фонового задания ";
const TOO_MANY: &str = "Слишком много фактических параметров для метода фонового задания ";

fn cancelled_text(ex: &mut Execution) -> String {
    let Ok(v) = super::object::state_value(JobState::Canceled) else {
        return String::new();
    };
    match ex.call_global("Строка", &mut [Arg::Val(v)]) {
        Ok(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

pub(crate) fn move_messages(ex: &mut Execution, record: &JobRecord) {
    let (messages, _dropped) = ex.take_messages();
    record.add_messages(messages.into_iter().map(|m| SentMessage {
        text: m.text,
        field: String::new(),
    }));
}

fn call_method(app: &Application, ex: &mut Execution, job: &JobStart) -> Result<Value, Exception> {
    let inst = app.module_instance(ex, ModuleTarget::Common(job.module.clone()))?;
    if let Some((_, code)) = inst.module().method(&job.method) {
        let required = code.params.iter().filter(|p| p.default.is_none()).count();
        let text = if job.args.len() > code.params.len() {
            Some(TOO_MANY)
        } else if job.args.len() < required {
            Some(TOO_FEW)
        } else {
            None
        };
        if let Some(t) = text {
            return Err(Exception::Catchable(std::rc::Rc::new(
                bsl_vm::ErrorInfo::new(t.into(), bsl_vm::CategorySet::default()),
            )));
        }
    }
    let mut args = Vec::with_capacity(job.args.len());
    for a in &job.args {
        args.push(Arg::Val(a.to_value(ex)?));
    }
    ex.call(&inst, &job.method, &mut args)
}

pub fn local_now(ex: &mut Execution) -> Option<BslDate> {
    match ex.call_global("ТекущаяДата", &mut []) {
        Ok(Value::Date(d)) => Some(d),
        _ => None,
    }
}

pub struct ThreadJobHost {
    runtime: Runtime,
    app: Weak<Application>,
    env: Arc<dyn SessionEnv>,
    exec: ExecOptions,
    numbers: Arc<dyn Fn() -> u32 + Send + Sync>,
}

const JOB_STACK: usize = 16 << 20;

impl ThreadJobHost {
    pub fn new(
        runtime: Runtime,
        app: &Arc<Application>,
        env: Arc<dyn SessionEnv>,
        exec: ExecOptions,
        numbers: Arc<dyn Fn() -> u32 + Send + Sync>,
    ) -> ThreadJobHost {
        ThreadJobHost {
            runtime,
            app: Arc::downgrade(app),
            env,
            exec,
            numbers,
        }
    }
}

impl JobHost for ThreadJobHost {
    fn start(&self, job: JobStart) -> Result<(), String> {
        let app = self.app.upgrade().ok_or("the application is gone")?;
        let runtime = self.runtime.clone();
        let env = self.env.clone();
        let mut exec = self.exec.clone();
        exec.cancel = Some(job.cancel_flag());
        exec.safe_mode_disabled = false;
        let number = (self.numbers)();
        std::thread::Builder::new()
            .name("background job".into())
            .stack_size(JOB_STACK)
            .spawn(move || {
                let made = catch_unwind(AssertUnwindSafe(|| runtime.execution(env, exec)));
                let Ok(mut ex) = made else {
                    let error = SentError::text("Внутренняя ошибка реплики");
                    job.record
                        .finish(JobState::Failed, BslDate::EMPTY, Some(error));
                    app.bg_jobs.notify();
                    return;
                };
                run_job(&app, &mut ex, job, number, &mut NoHooks);
            })
            .map(drop)
            .map_err(|e| e.to_string())
    }
}
