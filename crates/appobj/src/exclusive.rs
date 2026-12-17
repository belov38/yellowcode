use crate::Application;
use crate::errors::{self, keys};
use crate::session::{AppKind, SessionState, SessionUser, call_ctx};
use crate::session_info::outside_call;
use bsl_vm::{Arg, CallResult, Execution, HostError, Lang, MsgRef, Registry, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const GLOBAL: &str = "Глобальный контекст";
const SET: &str = "УстановитьМонопольныйРежим";
const TYPE_MISMATCH: &str = "core85:IDS_PARAMETER_N_TYPE_MISMATCH";

#[derive(Clone)]
pub(crate) struct LiveSessionRecord {
    pub number: u32,
    pub app: AppKind,
    pub user: SessionUser,
    pub started_at: bsl_prim::BslDate,
    pub job: Option<Arc<crate::bgjobs::record::JobRecord>>,
    pub computer: String,
}

#[derive(Default)]
struct ExclusiveInner {
    holder: Option<u64>,
    sessions: Vec<(u64, LiveSessionRecord)>,
}

#[derive(Default)]
pub(crate) struct ExclusiveState {
    next_id: AtomicU64,
    inner: Mutex<ExclusiveInner>,
}

impl ExclusiveState {
    #[allow(dead_code)]
    pub(crate) fn live(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sessions
            .len()
    }

    pub(crate) fn live_records(&self) -> Vec<LiveSessionRecord> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sessions
            .iter()
            .map(|(_, r)| r.clone())
            .collect()
    }

    fn set_job(&self, id: u64, job: Arc<crate::bgjobs::record::JobRecord>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, record)) = inner.sessions.iter_mut().find(|(k, _)| *k == id) {
            record.job = Some(job);
        }
    }

    fn holder(&self) -> Option<u64> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).holder
    }

    fn release_holder(&self, id: u64) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.holder == Some(id) {
            inner.holder = None;
        }
    }

    fn try_acquire(&self, id: u64) -> Result<(), Vec<LiveSessionRecord>> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.holder == Some(id) {
            return Ok(());
        }
        let others: Vec<LiveSessionRecord> = inner
            .sessions
            .iter()
            .filter(|(k, _)| *k != id)
            .map(|(_, r)| r.clone())
            .collect();
        if inner.holder.is_some() || !others.is_empty() {
            return Err(others);
        }
        inner.holder = Some(id);
        Ok(())
    }
}

pub struct SessionPresence {
    state: Arc<ExclusiveState>,
    id: u64,
}

impl SessionPresence {
    pub(crate) fn new(state: &Arc<ExclusiveState>, record: LiveSessionRecord) -> SessionPresence {
        let id = state.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        state
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sessions
            .push((id, record));
        SessionPresence {
            state: state.clone(),
            id,
        }
    }

    pub(crate) fn set_job(&self, job: Arc<crate::bgjobs::record::JobRecord>) {
        self.state.set_job(self.id, job);
    }

    fn holds(&self) -> bool {
        self.state.holder() == Some(self.id)
    }

    pub(crate) fn blocked(&self) -> bool {
        self.state.holder().is_some_and(|h| h != self.id)
    }
}

impl Drop for SessionPresence {
    fn drop(&mut self) {
        let mut inner = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.holder == Some(self.id) {
            inner.holder = None;
        }
        inner.sessions.retain(|(k, _)| *k != self.id);
    }
}

fn params_type() -> Option<platform_catalog::TypeIdx> {
    platform_catalog::catalog().find_type("ПараметрыМонопольногоРежима")
}

fn refusal(what: &str) -> HostError {
    HostError::not_implemented(GLOBAL, what)
}

fn mismatch(n: u32) -> HostError {
    let mut e = HostError::key(TYPE_MISMATCH);
    if let MsgRef::Key(k) = &mut e.msg {
        k.args.push(n.to_string());
    }
    e
}

fn presence(sess: &SessionState) -> CallResult<&SessionPresence> {
    sess.presence
        .as_ref()
        .ok_or_else(|| refusal(&format!("{SET}: сеанс без учёта в приложении")).into())
}

fn get(ex: &mut Execution, _args: &mut [Arg]) -> CallResult<Value> {
    let c = call_ctx(ex).ok_or_else(outside_call)?;
    Ok(Value::Bool(
        c.sess.presence.as_ref().is_some_and(SessionPresence::holds),
    ))
}

pub(crate) fn held(ex: &mut Execution) -> bool {
    call_ctx(ex).is_some_and(|c| c.sess.presence.as_ref().is_some_and(SessionPresence::holds))
}

fn set(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let on = match crate::meta::arg_value(ex, args, 0)? {
        Value::Bool(b) => b,
        Value::Number(n) => !n.is_zero(),
        Value::String(s) => match bsl_vm::ops::string_to_bool(s.units()) {
            Some(b) => b,
            None => return Err(refusal(&format!("{SET}: режим строкой")).into()),
        },
        _ => return Err(mismatch(1).into()),
    };
    match crate::meta::arg_value(ex, args, 1)? {
        Value::Undefined => {}
        v if params_type().is_some()
            && ex.runtime().types().catalog_type(v.type_id()) == params_type() => {}
        _ => return Err(mismatch(2).into()),
    }
    let c = call_ctx(ex).ok_or_else(outside_call)?;
    let p = presence(&c.sess)?;
    if !on {
        p.state.release_holder(p.id);
        return Ok(Value::Undefined);
    }
    if let Err(others) = p.state.try_acquire(p.id) {
        return Err(shared_access(&others, crate::session_info::local_offset(ex)?)?.into());
    }
    Ok(Value::Undefined)
}

fn shared_access(holders: &[LiveSessionRecord], offset: i64) -> CallResult<HostError> {
    if holders.is_empty() {
        return Err(refusal(&format!("{SET}: режим другого сеанса")).into());
    }
    let mut lines = Vec::with_capacity(holders.len());
    for h in holders {
        let Some(app) = crate::object_locks::app_presentation(h.app) else {
            return Err(refusal(&format!("{SET}: сеанс приложения без представления")).into());
        };
        let started = if h.started_at == bsl_prim::BslDate::EMPTY {
            h.started_at
        } else {
            crate::session_info::local_time(h.started_at, offset)
        };
        let p = started.parts();
        let date = format!("{:02}.{:02}.{:04}", p.day, p.month, p.year);
        let time = format!("{}:{:02}:{:02}", p.hour, p.minute, p.second);
        lines.push((h.computer.clone(), date, time, app));
    }
    let locked = |lang| {
        let mut s = format!("{}:\n", errors::render(keys::DB_LOCKED, &[], lang));
        let words: Vec<String> = lines
            .iter()
            .map(|(computer, date, time, app)| {
                let mut parts = Vec::new();
                if !computer.is_empty() {
                    parts.push(format!(
                        "{}{computer}",
                        errors::render(keys::DB_LOCKED_COMPUTER, &[], lang)
                    ));
                }
                parts.push(errors::render(keys::DB_LOCKED_STARTED, &[date, time], lang));
                parts.push(format!(
                    "{}{app}",
                    errors::render(keys::DB_LOCKED_APPLICATION, &[], lang)
                ));
                parts.join(", ")
            })
            .collect();
        s.push_str(&words.join(";\n"));
        s
    };
    let (ru, en) = (locked(Lang::Ru), locked(Lang::En));
    let cause = HostError::text(&ru, &en);
    Ok(HostError::text(
        &format!(
            "{}\n{ru}",
            errors::render(keys::DB_SHARING_ERROR, &[], Lang::Ru)
        ),
        &format!(
            "{}\n{en}",
            errors::render(keys::DB_SHARING_ERROR, &[], Lang::En)
        ),
    )
    .caused_by(bsl_vm::error::Cause::Host(Box::new(cause))))
}

pub(crate) fn register(_app: &Arc<Application>, reg: &mut Registry) {
    reg.global_fn("МонопольныйРежим", "ExclusiveMode", Arc::new(get));
    reg.global_fn(SET, "SetExclusiveMode", Arc::new(set));
}
