use crate::Application;
use crate::session::{AppKind, SessionState, SessionUser, call_ctx};
use crate::session_info::outside_call;
use bsl_vm::{Arg, CallResult, Execution, HostError, MsgRef, Registry, Value};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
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
}

#[derive(Default)]
pub(crate) struct ExclusiveState {
    live: AtomicUsize,
    next_id: AtomicU64,
    holder: Mutex<Option<u64>>,
    sessions: Mutex<Vec<(u64, LiveSessionRecord)>>,
}

impl ExclusiveState {
    #[allow(dead_code)]
    pub(crate) fn live(&self) -> usize {
        self.live.load(Ordering::SeqCst)
    }

    pub(crate) fn live_records(&self) -> Vec<LiveSessionRecord> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(_, r)| r.clone())
            .collect()
    }

    fn set_job(&self, id: u64, job: Arc<crate::bgjobs::record::JobRecord>) {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, record)) = sessions.iter_mut().find(|(k, _)| *k == id) {
            record.job = Some(job);
        }
    }

    fn holder(&self) -> Option<u64> {
        *self.holder.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_holder(&self, h: Option<u64>) {
        *self.holder.lock().unwrap_or_else(|e| e.into_inner()) = h;
    }

    fn try_acquire(&self, id: u64) -> bool {
        let mut holder = self.holder.lock().unwrap_or_else(|e| e.into_inner());
        if holder.is_some() || self.live.load(Ordering::SeqCst) > 1 {
            return false;
        }
        *holder = Some(id);
        true
    }
}

pub struct SessionPresence {
    state: Arc<ExclusiveState>,
    id: u64,
}

impl SessionPresence {
    pub(crate) fn new(state: &Arc<ExclusiveState>, record: LiveSessionRecord) -> SessionPresence {
        state.live.fetch_add(1, Ordering::SeqCst);
        let id = state.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        state
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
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
        if self.holds() {
            self.state.set_holder(None);
        }
        self.state
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(k, _)| *k != self.id);
        self.state.live.fetch_sub(1, Ordering::SeqCst);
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
        if p.holds() {
            p.state.set_holder(None);
        }
        return Ok(Value::Undefined);
    }
    if p.holds() {
        return Ok(Value::Undefined);
    }
    if !p.state.try_acquire(p.id) {
        return Err(refusal(&format!("{SET}: работают другие сеансы")).into());
    }
    Ok(Value::Undefined)
}

pub(crate) fn register(_app: &Arc<Application>, reg: &mut Registry) {
    reg.global_fn("МонопольныйРежим", "ExclusiveMode", Arc::new(get));
    reg.global_fn(SET, "SetExclusiveMode", Arc::new(set));
}
