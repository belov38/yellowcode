use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, ErrorInfo, Exception, Execution, FatalError, FatalKind, HostError,
    ModuleInstanceRef, Place, PromiseOutcome, Registry, Value,
};
use onec_client::{CallbackKind, ClientEvent};

use super::values::arg_value;
use super::{Stop, flush_messages, host_data, notify};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IdleMode {
    #[default]
    Wait,
    Skip,
    Refuse,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IdleOptions {
    pub idle: IdleMode,
    pub horizon: Duration,
    pub notification_wait: Duration,
    pub timeout: Duration,
    pub max_idle_runs: u32,
    pub max_callbacks: u64,
    #[doc(hidden)]
    pub virtual_clock: bool,
    #[doc(hidden)]
    pub step_clock: Option<StepClock>,
}

#[derive(Debug, Clone)]
pub struct StepClock {
    base: Instant,
    waited: Arc<AtomicU64>,
}

impl Default for StepClock {
    fn default() -> StepClock {
        StepClock {
            base: Instant::now(),
            waited: Arc::default(),
        }
    }
}

impl PartialEq for StepClock {
    fn eq(&self, other: &StepClock) -> bool {
        Arc::ptr_eq(&self.waited, &other.waited)
    }
}

impl StepClock {
    pub fn now(&self) -> Instant {
        self.base + Duration::from_nanos(self.waited.load(Ordering::Relaxed))
    }

    pub fn wait_until(&self, t: Instant) {
        let to = t.saturating_duration_since(self.base).as_nanos();
        self.waited
            .fetch_max(u64::try_from(to).unwrap_or(u64::MAX), Ordering::Relaxed);
    }
}

impl IdleOptions {
    pub(crate) fn instant(&self) -> Instant {
        self.step_clock
            .as_ref()
            .map_or_else(Instant::now, StepClock::now)
    }
}

impl Default for IdleOptions {
    fn default() -> IdleOptions {
        IdleOptions {
            idle: IdleMode::Wait,
            horizon: Duration::from_secs(15),
            notification_wait: Duration::from_secs(15),
            timeout: Duration::from_secs(600),
            max_idle_runs: 200,
            max_callbacks: 10_000,
            virtual_clock: false,
            step_clock: None,
        }
    }
}

const AT_ONCE: Duration = Duration::from_millis(200);

enum Task {
    Notify {
        notify: Value,
        args: Vec<Value>,
    },
    Notified {
        notify: Value,
        args: Vec<Value>,
    },
    Settle {
        promise: Value,
        outcome: PromiseOutcome,
        form: usize,
    },
    Error {
        notify: Value,
        info: Rc<ErrorInfo>,
    },
}

type Owner = Option<(usize, ModuleInstanceRef)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IdleOwner {
    Global,
    Form(String),
}

#[derive(Clone, Debug)]
pub(crate) struct PersistedIdle {
    pub(crate) owner: IdleOwner,
    pub(crate) name: String,
    pub(crate) interval: Duration,
    pub(crate) once: bool,
    pub(crate) due_at: Option<Instant>,
    pub(crate) seq: u64,
}

#[derive(Clone)]
struct Idle {
    owner: Owner,
    owner_key: IdleOwner,
    name: String,
    interval: Duration,
    once: bool,
    due: Duration,
    due_at: Option<Instant>,
    seq: u64,
}

impl Idle {
    fn same(&self, owner_key: &IdleOwner, name: &str) -> bool {
        fold_name(&self.name) == fold_name(name) && self.owner_key == *owner_key
    }

    fn at_once(&self) -> bool {
        self.once && self.interval <= AT_ONCE
    }

    fn module(&self) -> String {
        self.owner.as_ref().map_or_else(
            || match &self.owner_key {
                IdleOwner::Global => "global".to_string(),
                IdleOwner::Form(fid) => format!("form:{fid}"),
            },
            |(_, i)| i.module().name.clone(),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationError {
    pub text: String,
    pub module: String,
    pub line: u32,
    pub raised: bool,
}

pub(crate) type LateNotifications = Vec<(Value, onec_client::Value)>;

pub(crate) struct Queue {
    opts: IdleOptions,
    persist: bool,
    started: Instant,
    waited: Duration,
    front: VecDeque<Task>,
    tasks: VecDeque<Task>,
    failed: Vec<Exception>,
    late: Vec<(Value, onec_client::Value)>,
    arrived: Vec<Task>,
    idle: Vec<Idle>,
    seq: u64,
    runs: HashMap<String, u32>,
    done: u64,
    notified_none: bool,
}

impl Queue {
    pub(crate) fn new(opts: IdleOptions) -> Queue {
        Queue {
            persist: false,
            started: opts.instant(),
            opts,
            waited: Duration::ZERO,
            front: VecDeque::new(),
            tasks: VecDeque::new(),
            failed: Vec::new(),
            late: Vec::new(),
            arrived: Vec::new(),
            idle: Vec::new(),
            seq: 0,
            runs: HashMap::new(),
            done: 0,
            notified_none: false,
        }
    }

    pub(crate) fn new_persisted(opts: IdleOptions, saved: Vec<PersistedIdle>, seq: u64) -> Queue {
        let started = opts.instant();
        let idle = saved
            .into_iter()
            .map(|p| {
                let due = p
                    .due_at
                    .map_or(Duration::MAX, |t| t.saturating_duration_since(started));
                Idle {
                    owner: None,
                    owner_key: p.owner,
                    name: p.name,
                    interval: p.interval,
                    once: p.once,
                    due,
                    due_at: p.due_at,
                    seq: p.seq,
                }
            })
            .collect();
        Queue {
            opts,
            persist: true,
            started,
            waited: Duration::ZERO,
            front: VecDeque::new(),
            tasks: VecDeque::new(),
            failed: Vec::new(),
            late: Vec::new(),
            arrived: Vec::new(),
            idle,
            seq,
            runs: HashMap::new(),
            done: 0,
            notified_none: false,
        }
    }

    pub(crate) fn take_persisted(&mut self) -> (Vec<PersistedIdle>, u64) {
        let saved = std::mem::take(&mut self.idle)
            .into_iter()
            .map(|h| PersistedIdle {
                owner: h.owner_key,
                name: h.name,
                interval: h.interval,
                once: h.once,
                due_at: h.due_at,
                seq: h.seq,
            })
            .collect();
        (saved, self.seq)
    }

    pub(crate) fn keep_late(&mut self, late: LateNotifications) {
        self.late = late;
    }

    pub(crate) fn take_late(&mut self) -> LateNotifications {
        std::mem::take(&mut self.late)
    }

    pub(crate) fn take_failed(&mut self) -> Vec<NotificationError> {
        std::mem::take(&mut self.failed)
            .into_iter()
            .filter_map(|e| match e {
                Exception::Catchable(i) => Some(NotificationError {
                    text: i.description.to_string_lossy(),
                    module: i.module_name.to_string_lossy(),
                    line: i.line,
                    raised: i
                        .categories
                        .contains(bsl_vm::Category::ExceptionRaisedFromScript),
                }),
                Exception::Fatal(_) => None,
            })
            .collect()
    }

    fn now(&self) -> Duration {
        if self.opts.virtual_clock {
            self.waited
        } else if let Some(clock) = &self.opts.step_clock {
            clock.now().saturating_duration_since(self.started)
        } else {
            self.started.elapsed()
        }
    }

    fn sleep(&mut self, d: Duration) {
        if self.opts.virtual_clock {
            self.waited += d;
        } else if let Some(clock) = &self.opts.step_clock {
            clock.wait_until(clock.now() + d);
        } else {
            std::thread::sleep(d);
        }
    }

    fn next_idle(&self) -> Option<&Idle> {
        if self.persist {
            self.idle
                .iter()
                .filter(|h| {
                    h.at_once()
                        && (h.owner_key == IdleOwner::Global || h.owner.is_some())
                        && !self.runs.contains_key(fold_name(&h.name).as_str())
                })
                .min_by_key(|h| (h.due, h.seq))
        } else {
            self.idle.iter().min_by_key(|h| (h.due, h.seq))
        }
    }
}

fn queue(ex: &mut Execution) -> Option<&mut Queue> {
    host_data(ex).map(|d| &mut d.queue)
}

fn event(ex: &mut Execution, e: ClientEvent) {
    flush_messages(ex);
    if let Some(d) = host_data(ex) {
        d.bridge.borrow_mut().events.push(e);
    }
}

fn refuse(ex: &mut Execution, text: String) -> Exception {
    if let Some(d) = host_data(ex) {
        let mut b = d.bridge.borrow_mut();
        if b.stop.is_none() {
            b.stop = Some(Stop::Refused {
                text: text.clone(),
                module: None,
                line: None,
            });
        }
    }
    Exception::Fatal(Rc::new(FatalError {
        kind: FatalKind::Later {
            what: "client code",
            stage: "remote form",
        },
        text,
        cause: None,
    }))
}

fn unexpected(ex: &mut Execution, procedure: &str, e: Exception) -> Exception {
    let Exception::Catchable(i) = e else {
        return e;
    };
    let module = i.module_name.to_string_lossy();
    event(
        ex,
        ClientEvent::CallbackFailed {
            procedure: procedure.to_string(),
            text: i.description.to_string_lossy(),
            module: (!module.is_empty()).then_some(module),
            line: (i.line != 0).then_some(i.line),
        },
    );
    ex.error(HostError::text("Непредвиденная ошибка", "Unexpected error"))
}

fn target(ex: &mut Execution, notify: &Value) -> Option<(String, Value)> {
    let Value::Object(o) = notify else {
        return None;
    };
    let mut field = |name: &str| {
        let m = o.find_member(name)?;
        o.get(ex, m).ok()
    };
    let procedure = match field("ИмяПроцедуры")? {
        Value::String(s) => s.to_string_lossy(),
        _ => return None,
    };
    Some((procedure, field("Модуль")?))
}

fn checked(
    ex: &mut Execution,
    procedure: &str,
    module: &Value,
    given: usize,
) -> Result<ModuleInstanceRef, Exception> {
    let Some(inst) = notify::instance_of(ex, module) else {
        let t = format!(
            "{procedure}: the module of the description is not a form or a client common module"
        );
        return Err(ex.error(HostError::text(&t, &t)));
    };
    let wrong = match inst.module().method(procedure) {
        None => Some("there is no such procedure in the module"),
        Some((_, m)) if m.callable_only => Some("the procedure is a server method"),
        Some((_, m)) if !m.export => Some("the procedure is not an export one"),
        Some((_, m)) => {
            let required = m
                .params
                .iter()
                .rposition(|p| p.default.is_none())
                .map_or(0, |i| i + 1);
            (given < required || given > m.params.len())
                .then_some("the procedure takes another number of parameters")
        }
    };
    match wrong {
        None => Ok(inst),
        Some(w) => {
            let t = format!("{procedure} ({}): {w} (given {given})", inst.module().name);
            Err(ex.error(HostError::text(&t, &t)))
        }
    }
}

fn run_notify(
    ex: &mut Execution,
    kind: CallbackKind,
    notify: &Value,
    args: &mut [Arg],
) -> Result<Value, Exception> {
    let Some((procedure, module)) = target(ex, notify) else {
        return notify::call(ex, notify, args);
    };
    let label =
        notify::instance_of(ex, &module).map_or_else(String::new, |i| i.module().name.clone());
    event(
        ex,
        ClientEvent::Callback {
            kind,
            procedure: procedure.clone(),
            module: label,
        },
    );
    let r =
        checked(ex, &procedure, &module, args.len()).and_then(|_| notify::call(ex, notify, args));
    if kind == CallbackKind::Queued {
        return r;
    }
    r.map_err(|e| unexpected(ex, &procedure, e))
}

pub(crate) fn notify_now(
    ex: &mut Execution,
    notify: &Value,
    result: Value,
) -> Result<Value, Exception> {
    if !notify::is_notify(notify) {
        return Ok(Value::Undefined);
    }
    let mut args = [Arg::Val(result), Arg::Val(notify::extra(notify))];
    let form = notify_form(ex, notify);
    super::running_as(ex, form, |ex| {
        run_notify(ex, CallbackKind::Notify, notify, &mut args)
    })
}

fn notify_form(ex: &mut Execution, notify: &Value) -> usize {
    target(ex, notify)
        .and_then(|(_, m)| notify::form_index_of(ex, &m))
        .unwrap_or(0)
}

pub(crate) fn later(ex: &mut Execution, notify: Value, args: Vec<Value>) {
    if let Some(q) = queue(ex) {
        q.tasks.push_back(Task::Notify { notify, args });
    }
}

pub(crate) fn settle_later(ex: &mut Execution, promise: Value, outcome: PromiseOutcome) {
    let form = super::running_form(ex);
    if let Some(q) = queue(ex) {
        q.tasks.push_back(Task::Settle {
            promise,
            outcome,
            form,
        });
    }
}

pub(crate) fn fail_later(ex: &mut Execution, notify: Value, info: Rc<ErrorInfo>) {
    if let Some(q) = queue(ex) {
        q.tasks.push_back(Task::Error { notify, info });
    }
}

fn text_arg(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<String> {
    let v = match args.get(i) {
        Some(a) => arg_value(ex, a)?,
        None => Value::Undefined,
    };
    Ok(ex.present(&v)?.to_string_lossy())
}

fn attach(
    ex: &mut Execution,
    owner: Owner,
    owner_key: IdleOwner,
    args: &[Arg],
) -> CallResult<Value> {
    let name = text_arg(ex, args, 0)?;
    let interval = match args.get(1) {
        Some(a) => {
            let v = arg_value(ex, a)?;
            bsl_vm::ops::to_number(ex, &v)?.to_f64()
        }
        None => 0.0,
    };
    let once = match args.get(2) {
        Some(Arg::Omitted) | None => false,
        Some(a) => {
            let v = arg_value(ex, a)?;
            if matches!(v, Value::Undefined) {
                false
            } else {
                bsl_vm::ops::to_bool(ex, &v)?
            }
        }
    };
    if !interval.is_finite() || interval <= 0.0 {
        return Err(HostError::text(
            "Недопустимое значение параметра (параметр номер '2')",
            "Invalid parameter value (parameter number '2')",
        )
        .into());
    }
    if !once && interval < 1.0 {
        let t = format!("a repeating idle handler with an interval below 1 s ({interval} s)");
        event(
            ex,
            ClientEvent::CallbackFailed {
                procedure: name,
                text: t,
                module: None,
                line: None,
            },
        );
        return Err(HostError::text("Непредвиденная ошибка", "Unexpected error").into());
    }
    let tenths = (interval * 10.0).floor();
    let interval = if tenths <= f64::from(u32::MAX) {
        Duration::from_millis((tenths as u64).saturating_mul(100))
    } else {
        Duration::MAX
    };
    if let Some(q) = queue(ex) {
        q.idle.retain(|h| !h.same(&owner_key, &name));
        q.seq += 1;
        let due = q.now().saturating_add(interval);
        let due_at = (interval != Duration::MAX).then(|| q.opts.instant() + interval);
        let seq = q.seq;
        q.idle.push(Idle {
            owner,
            owner_key,
            name,
            interval,
            once,
            due,
            due_at,
            seq,
        });
    }
    Ok(Value::Undefined)
}

fn detach(ex: &mut Execution, owner_key: IdleOwner, args: &[Arg]) -> CallResult<Value> {
    let name = text_arg(ex, args, 0)?;
    if let Some(q) = queue(ex) {
        q.idle.retain(|h| !h.same(&owner_key, &name));
    }
    Ok(Value::Undefined)
}

const FORM_METHODS: [&str; 2] = [
    "ПодключитьОбработчикОжидания",
    "ОтключитьОбработчикОжидания",
];

pub(crate) fn form_method(name: &str) -> Option<usize> {
    let n = fold_name(name);
    FORM_METHODS
        .iter()
        .position(|m| fold_name(m) == n || en(m).is_some_and(|e| fold_name(&e) == n))
}

pub(crate) fn form_call(
    ex: &mut Execution,
    form: usize,
    k: usize,
    args: &[Arg],
) -> CallResult<Value> {
    let (owner, owner_key) = match host_data(ex) {
        Some(d) => {
            let owner = d.forms.iter().find(|(i, _)| *i == form).cloned();
            let fid = d.bridge.borrow().frm(form).instance_id().to_string();
            let key = if fid.is_empty() {
                IdleOwner::Form(format!("#{form}"))
            } else {
                IdleOwner::Form(fid)
            };
            (owner, key)
        }
        None => (None, IdleOwner::Form(format!("#{form}"))),
    };
    if owner.is_none() {
        return Err(HostError::text("Форма не открыта", "The form is not open").into());
    }
    match k {
        0 => attach(ex, owner, owner_key, args),
        _ => detach(ex, owner_key, args),
    }
}

fn en(ru: &str) -> Option<String> {
    platform_catalog::catalog()
        .find_global_method(ru)
        .map(|m| m.info.name_en.clone())
}

fn add(reg: &mut Registry, ru: &str, f: bsl_vm::GlobalFn) {
    let taken = reg.global_fn_names().contains(&fold_name(ru).to_string());
    if let (Some(en), false) = (en(ru), taken) {
        reg.global_fn(ru, &en, f);
    }
}

pub(super) fn register(reg: &mut Registry) {
    add(
        reg,
        "ВыполнитьОбработкуОповещения",
        Arc::new(|ex, args| {
            let notify = match args.first() {
                Some(a) => arg_value(ex, a)?,
                None => Value::Undefined,
            };
            if matches!(notify, Value::Undefined) {
                return Ok(Value::Undefined);
            }
            if !notify::is_notify(&notify) {
                return Err(HostError::text(
                    "Неверный тип параметра (1)",
                    "Invalid parameter type (1)",
                )
                .into());
            }
            let result = match args.get(1) {
                Some(a) => arg_value(ex, a)?,
                None => Value::Undefined,
            };
            let mut call = [Arg::Val(result), Arg::Val(notify::extra(&notify))];
            Ok(run_notify(ex, CallbackKind::Notify, &notify, &mut call)?)
        }),
    );
    add(
        reg,
        "ПодключитьОбработчикОжидания",
        Arc::new(|ex, args| attach(ex, None, IdleOwner::Global, args)),
    );
    add(
        reg,
        "ОтключитьОбработчикОжидания",
        Arc::new(|ex, args| detach(ex, IdleOwner::Global, args)),
    );
    add(
        reg,
        "ПодключитьОбработчикОповещения",
        Arc::new(attach_notify),
    );
    add(
        reg,
        "ОтключитьОбработчикОповещения",
        Arc::new(detach_notify),
    );
}

fn value_mismatch_1() -> bsl_vm::CallError {
    let mut e = HostError::key(bsl_stdlib::bind::msg::VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: bsl_stdlib::bind::msg::VALUE_MISMATCH,
        args: vec!["1".to_string()],
        suffix: String::new(),
    });
    e.into()
}

fn notify_handler_name(
    ex: &mut Execution,
    args: &[Arg],
    what: &str,
) -> Result<String, bsl_vm::CallError> {
    match args.first().map(|a| arg_value(ex, a)).transpose()? {
        Some(Value::String(s)) => Ok(s.to_string_lossy()),
        _ => Err(super::stop(
            ex,
            &format!("{what}: a name that is not a string (not implemented)"),
            false,
        )
        .into()),
    }
}

fn attach_notify(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let name = notify_handler_name(ex, args, "ПодключитьОбработчикОповещения")?;
    let key = fold_name(&name).to_string();
    if let Some(d) = host_data(ex) {
        d.global_notify.retain(|n| *fold_name(n) != *key);
    }
    let found = global_instance(ex, &name)?.is_some_and(|i| {
        i.module()
            .method(&name)
            .is_some_and(|(_, m)| !m.callable_only && m.params.len() == 3)
    });
    if !found {
        return Err(value_mismatch_1());
    }
    if let Some(d) = host_data(ex) {
        d.global_notify.push(name);
    }
    Ok(Value::Undefined)
}

fn detach_notify(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let name = notify_handler_name(ex, args, "ОтключитьОбработчикОповещения")?;
    let key = fold_name(&name).to_string();
    if let Some(d) = host_data(ex) {
        d.global_notify.retain(|n| *fold_name(n) != *key);
    }
    Ok(Value::Undefined)
}

pub(crate) fn run_global_notify(ex: &mut Execution, values: [Value; 3]) -> Result<(), Exception> {
    let names = host_data(ex)
        .map(|d| d.global_notify.clone())
        .unwrap_or_default();
    for name in names {
        let Some(inst) = global_instance(ex, &name)? else {
            continue;
        };
        let mut a = values.clone().map(Arg::Val);
        if ex.call(&inst, &name, &mut a).is_err() {
            let t = format!(
                "{name}: an exception of a global notification handler is shown by 1C in an error window, not made \
                 on this client (not implemented)"
            );
            return Err(super::stop(ex, &t, false));
        }
    }
    Ok(())
}

pub(crate) fn run_global_procedure(ex: &mut Execution, name: &str) -> Result<(), Exception> {
    let inst = global_instance(ex, name)?;
    let Some(inst) = inst.filter(|i| {
        i.module()
            .method(name)
            .is_some_and(|(_, m)| !m.callable_only)
    }) else {
        let t = format!(
            "the procedure {name} of the idle handler is not a client procedure of its module (global)"
        );
        return Err(ex.error(HostError::text(&t, &t)));
    };
    event(
        ex,
        ClientEvent::Callback {
            kind: CallbackKind::Idle { run: 1 },
            procedure: name.to_string(),
            module: inst.module().name.clone(),
        },
    );
    ex.call(&inst, name, &mut []).map(drop)
}

fn run_idle(ex: &mut Execution, h: &Idle, run: u32) -> Result<(), Exception> {
    let inst = match &h.owner {
        Some((_, i)) => Some(i.clone()),
        None => global_instance(ex, &h.name)?,
    };
    let Some(inst) = inst.filter(|i| {
        i.module()
            .method(&h.name)
            .is_some_and(|(_, m)| !m.callable_only)
    }) else {
        let t = format!(
            "the procedure {} of the idle handler is not a client procedure of its module ({})",
            h.name,
            h.module()
        );
        return Err(ex.error(HostError::text(&t, &t)));
    };
    event(
        ex,
        ClientEvent::Callback {
            kind: CallbackKind::Idle { run },
            procedure: h.name.clone(),
            module: inst.module().name.clone(),
        },
    );
    ex.call(&inst, &h.name, &mut []).map(drop)
}

fn global_instance(ex: &mut Execution, name: &str) -> Result<Option<ModuleInstanceRef>, Exception> {
    if let Some(app_inst) = host_data(ex).and_then(|d| d.app.clone())
        && app_inst
            .module()
            .method(name)
            .is_some_and(|(_, m)| !m.callable_only)
    {
        return Ok(Some(app_inst));
    }
    let globals = host_data(ex).map(|d| d.globals.clone()).unwrap_or_default();
    let app = ex.runtime().app().clone();
    for g in globals {
        let Some(r) = app.module_ref(&g) else {
            continue;
        };
        let inst = app.module(ex, r)?;
        if inst.module().method(name).is_some_and(|(_, m)| m.export) {
            return Ok(Some(inst));
        }
    }
    Ok(None)
}

fn run_task(ex: &mut Execution, t: Task) -> Result<(), Exception> {
    match t {
        Task::Notified { notify, args } => match run_task(ex, Task::Notify { notify, args }) {
            Err(e @ Exception::Catchable(_)) => {
                if let Some(q) = queue(ex) {
                    q.failed.push(e);
                }
                Ok(())
            }
            r => r,
        },
        Task::Notify { notify, args } => {
            let mut args: Vec<Arg> = args.into_iter().map(Arg::Val).collect();
            let form = notify_form(ex, &notify);
            super::running_as(ex, form, |ex| {
                run_notify(ex, CallbackKind::Queued, &notify, &mut args)
            })
            .map(drop)
        }
        Task::Settle {
            promise,
            outcome,
            form,
        } => super::running_as(ex, form, |ex| {
            ex.settle_promise(&promise, outcome);
            Ok(())
        }),
        Task::Error { notify, info } => {
            let Some((procedure, module)) = notify::error_handler(&notify) else {
                return Err(Exception::Catchable(info));
            };
            let standard = Place::temp(Value::Bool(true));
            let mut args = [
                Arg::Val(bsl_vm::error_info_value(info.clone())),
                Arg::Place(standard.clone()),
                Arg::Val(notify::extra(&notify)),
            ];
            let label = notify::instance_of(ex, &module)
                .map_or_else(String::new, |i| i.module().name.clone());
            event(
                ex,
                ClientEvent::Callback {
                    kind: CallbackKind::Queued,
                    procedure: procedure.clone(),
                    module: label,
                },
            );
            let inst = checked(ex, &procedure, &module, args.len())?;
            let form = notify::form_index_of(ex, &module).unwrap_or(0);
            super::running_as(ex, form, |ex| ex.call(&inst, &procedure, &mut args))?;
            match standard.temp_value() {
                Some(Value::Bool(false)) => Ok(()),
                _ => Err(Exception::Catchable(info)),
            }
        }
    }
}

fn count(ex: &mut Execution) -> Result<(), Exception> {
    let Some(q) = queue(ex) else {
        return Ok(());
    };
    q.done += 1;
    let (done, max) = (q.done, q.opts.max_callbacks);
    let (now, timeout) = (q.now(), q.opts.timeout);
    if done > max {
        let t = format!("the client code ran more than {max} callbacks (--max-callbacks)");
        return Err(refuse(ex, t));
    }
    if now > timeout {
        return Err(timed_out(ex));
    }
    Ok(())
}

fn secs(d: Duration) -> String {
    let ms = d.as_millis();
    if ms.is_multiple_of(1000) {
        format!("{} s", ms / 1000)
    } else {
        format!("{:.1} s", d.as_secs_f64())
    }
}

fn waiting_text(q: &Queue) -> String {
    let now = q.now();
    let all: Vec<String> = q
        .idle
        .iter()
        .map(|h| {
            format!(
                "{} ({}, due in {})",
                h.name,
                h.module(),
                secs(h.due.saturating_sub(now))
            )
        })
        .collect();
    if all.is_empty() {
        "none".to_string()
    } else {
        all.join(", ")
    }
}

fn timed_out(ex: &mut Execution) -> Exception {
    let t = queue(ex).map_or_else(String::new, |q| {
        format!(
            "the command ran past --timeout {}; idle handlers waiting: {}",
            secs(q.opts.timeout),
            waiting_text(q)
        )
    });
    refuse(ex, t)
}

enum Next {
    Run(u64, Duration),
    End { skipped: bool },
}

fn next(ex: &mut Execution) -> Result<Next, Exception> {
    let Some(q) = queue(ex) else {
        return Ok(Next::End { skipped: false });
    };
    let Some(h) = q.next_idle() else {
        return Ok(Next::End { skipped: false });
    };
    let wait = h.due.saturating_sub(q.now());
    if h.at_once() || wait.is_zero() {
        return Ok(Next::Run(h.seq, Duration::ZERO));
    }
    if wait > q.opts.horizon {
        return Ok(Next::End { skipped: false });
    }
    match q.opts.idle {
        IdleMode::Wait if q.now() + wait > q.opts.timeout => Err(timed_out(ex)),
        IdleMode::Wait => Ok(Next::Run(h.seq, wait)),
        IdleMode::Skip => Ok(Next::End { skipped: true }),
        IdleMode::Refuse => {
            let t = format!(
                "the idle handler {} ({}) needs a wait of {} (--idle refuse; --idle wait runs it)",
                h.name,
                h.module(),
                secs(wait)
            );
            Err(refuse(ex, t))
        }
    }
}

pub(crate) fn drain(ex: &mut Execution) -> Result<(), Exception> {
    let r = drain_inner(ex);
    for (module, procedure) in ex.suspended_methods() {
        event(ex, ClientEvent::AwaitLeft { procedure, module });
    }
    ex.drop_suspended();
    let failed = queue(ex)
        .filter(|q| !q.persist)
        .map(|q| std::mem::take(&mut q.failed));
    match (r, failed.into_iter().flatten().next()) {
        (Ok(()), Some(e)) => Err(e),
        (r, _) => r,
    }
}

fn stopped(ex: &mut Execution) -> bool {
    host_data(ex).is_some_and(|d| d.bridge.borrow().stop.is_some())
}

fn drain_inner(ex: &mut Execution) -> Result<(), Exception> {
    place_arrived(ex, 0);
    loop {
        if stopped(ex) {
            return Ok(());
        }
        if let Some(t) = queue(ex).and_then(|q| q.front.pop_front()) {
            count(ex)?;
            run_task(ex, t)?;
            place_arrived(ex, 0);
            continue;
        }
        if let Some(r) = ex.take_ready() {
            count(ex)?;
            let (module, procedure) = r.method();
            event(
                ex,
                ClientEvent::Callback {
                    kind: CallbackKind::Resumed,
                    procedure,
                    module: module.clone(),
                },
            );
            let form = host_data(ex)
                .and_then(|d| {
                    d.forms
                        .iter()
                        .find(|(_, inst)| inst.module().name == module)
                        .map(|(k, _)| *k)
                })
                .unwrap_or(0);
            let before = queue(ex).map_or(0, |q| q.tasks.len());
            if let Some(e) = super::running_as(ex, form, |ex| ex.resume(r))? {
                return Err(Exception::Catchable(e));
            }
            place_arrived(ex, before);
            continue;
        }
        if let Some(t) = queue(ex).and_then(|q| q.tasks.pop_front()) {
            count(ex)?;
            let before = queue(ex).map_or(0, |q| q.tasks.len());
            run_task(ex, t)?;
            place_arrived(ex, before);
            continue;
        }
        if place_arrived(ex, 0) {
            continue;
        }
        let (seq, wait) = match next(ex)? {
            Next::Run(seq, wait) => (seq, wait),
            Next::End { skipped } => {
                if !skipped && !queue(ex).is_some_and(|q| q.persist) && wait_for_notification(ex) {
                    continue;
                }
                if !queue(ex).is_some_and(|q| q.persist) {
                    left(ex, skipped);
                }
                return Ok(());
            }
        };
        if sleep_or_notified(ex, wait) {
            continue;
        }
        count(ex)?;
        let Some(q) = queue(ex) else {
            return Ok(());
        };
        let Some(h) = q.idle.iter().find(|h| h.seq == seq).cloned() else {
            continue;
        };
        if h.once {
            q.idle.retain(|x| x.seq != seq);
        }
        let key = fold_name(&h.name).to_string();
        let run = {
            let n = q.runs.entry(key).or_insert(0);
            *n += 1;
            *n
        };
        let max = q.opts.max_idle_runs;
        if run > max {
            let t = format!(
                "the idle handler {} ({}) ran {max} times (--max-idle-runs)",
                h.name,
                h.module()
            );
            return Err(refuse(ex, t));
        }
        run_idle(ex, &h, run)?;
        place_arrived(ex, 0);
        if !h.once
            && let Some(q) = queue(ex)
        {
            let now = q.now();
            if let Some(x) = q.idle.iter_mut().find(|x| x.seq == h.seq) {
                x.due = next_due(h.due, h.interval, now);
            }
        }
    }
}

fn sleep_or_notified(ex: &mut Execution, wait: Duration) -> bool {
    let Some(d) = host_data(ex) else {
        return false;
    };
    let real = !d.queue.opts.virtual_clock && d.queue.opts.step_clock.is_none();
    if real && !wait.is_zero() && d.bridge.borrow().session.waits_in_background() {
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let got =
                host_data(ex).and_then(|d| d.bridge.borrow().session.client_notification(left));
            if let Some(got) = got {
                receive(ex, got);
                if place_arrived(ex, 0) {
                    return true;
                }
            }
        }
    }
    d.queue.sleep(wait);
    place_arrived(ex, 0)
}

pub(super) fn receive_notifications(ex: &mut Execution) {
    while let Some(got) = host_data(ex).and_then(|d| {
        d.bridge
            .borrow()
            .session
            .client_notification(Duration::ZERO)
    }) {
        receive(ex, got);
    }
}

fn failed_notification(ex: &mut Execution, text: String) {
    event(
        ex,
        ClientEvent::CallbackFailed {
            procedure: "УведомленияКлиента".into(),
            text,
            module: None,
            line: None,
        },
    );
}

fn receive(ex: &mut Execution, got: onec_client::notification_poll::Received) {
    match got {
        onec_client::notification_poll::Received::Notification(body) => {
            notification_arrived(ex, &body);
        }
        onec_client::notification_poll::Received::Failed(e) => failed_notification(
            ex,
            format!("the wait for a client notification failed: {e}"),
        ),
    }
}

fn notification_arrived(ex: &mut Execution, body: &[u8]) {
    let n = match onec_client::client_notify::read_client_notification(body) {
        Ok(n) => n,
        Err(e) => {
            failed_notification(ex, format!("a client notification not read: {e}"));
            return;
        }
    };
    let Some(d) = host_data(ex) else { return };
    let any = |h: &&super::NotificationHandler| h.key.as_deref().is_none_or(str::is_empty);
    let kept: Vec<super::NotificationHandler> = d
        .notification_handlers
        .iter()
        .filter(|h| !any(h) && h.key.as_deref() == Some(n.key.as_str()))
        .chain(d.notification_handlers.iter().filter(any))
        .cloned()
        .collect();
    let server = d.types.server;
    let handlers: Vec<Value> = kept
        .into_iter()
        .map(|h| match h.module {
            Some(m) => notify::in_this_execution(ex, &h.notify, m).unwrap_or(h.notify),
            None => h.notify,
        })
        .collect();
    if handlers.is_empty() {
        return;
    }
    let persist = queue(ex).is_some_and(|q| q.persist);
    let elsewhere: Vec<_> = handlers
        .iter()
        .filter(|h| persist && !reached(ex, h))
        .map(|h| h.as_object().map(|o| Rc::as_ptr(o).cast::<()>()))
        .collect();
    let value = super::values::to_vm(ex, &n.value, server);
    if let Some(q) = queue(ex) {
        for h in handlers {
            if elsewhere.contains(&h.as_object().map(|o| Rc::as_ptr(o).cast::<()>())) {
                q.late.push((h, n.value.clone()));
                continue;
            }
            let extra = notify::extra(&h);
            q.arrived.push(Task::Notified {
                notify: h,
                args: vec![value.clone(), extra],
            });
        }
    }
}

fn reached(ex: &mut Execution, notify: &Value) -> bool {
    match notify::owner_form(notify) {
        Some((fid, false)) => super::host_form_index_by_fid(ex, &fid).is_some(),
        _ => true,
    }
}

fn place_arrived(ex: &mut Execution, before: usize) -> bool {
    for (notify, value) in queue(ex).map(Queue::take_late).unwrap_or_default() {
        if !reached(ex, &notify) {
            if let Some(q) = queue(ex) {
                q.late.push((notify, value));
            }
            continue;
        }
        let Some(server) = host_data(ex).map(|d| d.types.server) else {
            continue;
        };
        let args = vec![
            super::values::to_vm(ex, &value, server),
            notify::extra(&notify),
        ];
        if let Some(q) = queue(ex) {
            q.arrived.push(Task::Notified { notify, args });
        }
    }
    receive_notifications(ex);
    let Some(q) = queue(ex) else { return false };
    if q.arrived.is_empty() {
        return false;
    }
    let came = std::mem::take(&mut q.arrived);
    if before == 0 {
        q.front.extend(came);
    } else {
        for (k, t) in came.into_iter().enumerate() {
            q.tasks.insert((before + k).min(q.tasks.len()), t);
        }
    }
    true
}

fn wait_for_notification(ex: &mut Execution) -> bool {
    let Some(d) = host_data(ex) else {
        return false;
    };
    if d.notification_handlers.is_empty()
        || d.queue.notified_none
        || !d.bridge.borrow().session.client_notifications_registered()
    {
        return false;
    }
    let left = d.queue.opts.timeout.saturating_sub(d.queue.now());
    let background = d.bridge.borrow().session.waits_in_background();
    let wait = d.queue.opts.notification_wait.min(left);
    let ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
    if ms == 0 {
        return false;
    }
    let got = if background {
        d.bridge.borrow().session.client_notification(wait)
    } else {
        match d.bridge.borrow_mut().session.poll_client_notification(ms) {
            Ok(b) => b.map(onec_client::notification_poll::Received::Notification),
            Err(e) => Some(onec_client::notification_poll::Received::Failed(
                e.to_string(),
            )),
        }
    };
    let over = !matches!(
        got,
        Some(onec_client::notification_poll::Received::Notification(_))
    );
    if over && let Some(d) = host_data(ex) {
        d.queue.notified_none = true;
    }
    if let Some(got) = got {
        receive(ex, got);
    }
    place_arrived(ex, 0) || !over
}

fn next_due(due: Duration, interval: Duration, now: Duration) -> Duration {
    due.saturating_add(interval).max(now)
}

fn left(ex: &mut Execution, skipped: bool) {
    let Some(q) = queue(ex) else {
        return;
    };
    let now = q.now();
    let horizon = q.opts.horizon;
    let mut idle = std::mem::take(&mut q.idle);
    idle.sort_by_key(|h| (h.due, h.seq));
    for h in idle {
        let due = h.due.saturating_sub(now);
        let e = ClientEvent::IdleLeft {
            procedure: h.name.clone(),
            module: h.module(),
            interval_ms: u64::try_from(h.interval.as_millis()).unwrap_or(u64::MAX),
            once: h.once,
            due_ms: u64::try_from(due.as_millis()).unwrap_or(u64::MAX),
            skipped: skipped && due <= horizon,
        };
        event(ex, e);
    }
}
