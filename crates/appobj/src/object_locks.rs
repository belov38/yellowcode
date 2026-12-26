use crate::Application;
use crate::errors::{self, keys};
use crate::model::{FieldRole, ObjKind, StdAttr};
use crate::session::{AppKind, SessionState, call_ctx, internal};
use crate::types::Category;
use crate::values::refs::as_ref;
use bsl_vm::{Arg, CallResult, Cause, Execution, HostError, MsgRef, Value};
use platform_catalog::messages::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

const GLOBAL: &str = "Глобальный контекст";
const LOCK: &str = "ЗаблокироватьДанныеДляРедактирования";
const UNLOCK: &str = "РазблокироватьДанныеДляРедактирования";
const TYPE_MISMATCH: &str = "core85:IDS_PARAMETER_N_TYPE_MISMATCH";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    Form { session: u32, form: [u8; 16] },
    Call { session: u32 },
    Object { session: u32, id: u64 },
}

impl Owner {
    fn session(self) -> u32 {
        match self {
            Owner::Form { session, .. }
            | Owner::Call { session }
            | Owner::Object { session, .. } => session,
        }
    }
}

#[derive(Clone)]
struct HolderInfo {
    computer: String,
    user: Option<String>,
    session: u32,
    started: bsl_prim::BslDate,
    app: AppKind,
}

#[derive(Clone)]
struct Holder {
    owner: Owner,
    info: HolderInfo,
}

#[derive(Default)]
struct Inner {
    held: HashMap<String, Holder>,
    in_call: HashMap<u32, usize>,
}

#[derive(Default)]
pub(crate) struct EditLocks {
    inner: Mutex<Inner>,
    next_object: AtomicU64,
}

impl EditLocks {
    fn state(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn object_id(&self) -> u64 {
        self.next_object.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(crate) fn call_begins(&self, session: u32) {
        *self.state().in_call.entry(session).or_default() += 1;
    }

    pub(crate) fn call_ends(&self, session: u32) {
        let mut s = self.state();
        match s.in_call.get_mut(&session) {
            Some(n) if *n > 1 => *n -= 1,
            _ => {
                s.in_call.remove(&session);
            }
        }
        s.held
            .retain(|_, h| h.owner.session() != session || matches!(h.owner, Owner::Form { .. }));
    }

    fn session_ends(&self, session: u32) {
        self.state()
            .held
            .retain(|_, h| h.owner.session() != session);
    }

    fn acquire(
        &self,
        key: String,
        owner: Owner,
        info: HolderInfo,
        steal_idle_form: bool,
    ) -> Result<(), HolderInfo> {
        let mut s = self.state();
        if let Some(h) = s.held.get(&key) {
            if h.owner == owner {
                return Ok(());
            }
            let idle = !s.in_call.contains_key(&h.owner.session());
            if !(steal_idle_form && idle && matches!(h.owner, Owner::Form { .. })) {
                return Err(h.info.clone());
            }
        }
        s.held.insert(key, Holder { owner, info });
        Ok(())
    }

    fn release(&self, key: &str, owner: Owner) -> Result<(), ()> {
        let mut s = self.state();
        match s.held.get(key) {
            Some(h) if h.owner == owner => {
                s.held.remove(key);
                Ok(())
            }
            Some(h) if h.owner.session() == owner.session() => Err(()),
            _ => Ok(()),
        }
    }

    fn take_off(&self, key: &str) {
        self.state().held.remove(key);
    }

    fn holds(&self, key: &str, owner: Owner) -> bool {
        self.state().held.get(key).is_some_and(|h| h.owner == owner)
    }

    pub(crate) fn object_ends(&self, id: u64) {
        self.state()
            .held
            .retain(|_, h| !matches!(h.owner, Owner::Object { id: i, .. } if i == id));
    }

    pub fn release_form(&self, session: u32, form: [u8; 16]) {
        let owner = Owner::Form { session, form };
        self.state().held.retain(|_, h| h.owner != owner);
    }
}

pub(crate) struct SessionLocks {
    locks: Arc<EditLocks>,
    session: u32,
}

impl Drop for SessionLocks {
    fn drop(&mut self) {
        self.locks.session_ends(self.session);
    }
}

fn platform_text(key: &str) -> HostError {
    HostError::text(
        &errors::render(key, &[], Lang::Ru),
        &errors::render(key, &[], Lang::En),
    )
}

fn refusal(what: &str) -> HostError {
    HostError::not_implemented(GLOBAL, what)
}

fn type_mismatch(n: usize) -> HostError {
    let mut e = HostError::key(TYPE_MISMATCH);
    if let MsgRef::Key(k) = &mut e.msg {
        k.args.push(n.to_string());
    }
    e
}

pub(crate) fn app_presentation(app: AppKind) -> Option<&'static str> {
    Some(match app {
        AppKind::HttpService => "Cоединение c HTTP-сервисом",
        AppKind::BackgroundJob => "Фоновое задание",
        AppKind::ThinClient => "Тонкий клиент",
        AppKind::Cli => return None,
    })
}

fn conflict(h: &HolderInfo, offset: i64) -> HostError {
    let Some(app) = app_presentation(h.app) else {
        return refusal(&format!(
            "{LOCK}: блокировка сеанса приложения без представления"
        ));
    };
    let started = if h.started == bsl_prim::BslDate::EMPTY {
        h.started
    } else {
        crate::session_info::local_time(h.started, offset)
    };
    let p = started.parts();
    let date = format!("{:02}.{:02}.{:04}", p.day, p.month, p.year);
    let time = format!("{}:{:02}:{:02}", p.hour, p.minute, p.second);
    let text = |lang| {
        let mut parts = vec![format!(
            "{}{}",
            errors::render(keys::OBJECT_LOCKED_COMPUTER, &[], lang),
            h.computer
        )];
        if let Some(user) = &h.user {
            parts.push(format!(
                "{}{user}",
                errors::render(keys::OBJECT_LOCKED_USER, &[], lang)
            ));
        }
        parts.push(format!(
            "{}{}",
            errors::render(keys::OBJECT_LOCKED_SESSION, &[], lang),
            h.session
        ));
        parts.push(errors::render(
            keys::OBJECT_LOCKED_STARTED,
            &[&date, &time],
            lang,
        ));
        parts.push(format!(
            "{}{app}",
            errors::render(keys::OBJECT_LOCKED_APPLICATION, &[], lang)
        ));
        format!(
            "{}\n{}",
            errors::render(keys::OBJECT_LOCKED, &[], lang),
            parts.join(", ")
        )
    };
    HostError::text(&text(Lang::Ru), &text(Lang::En))
}

fn current(ex: &mut Execution) -> CallResult<HolderInfo> {
    let ctx = call_ctx(ex).ok_or_else(|| internal("a lock outside a call"))?;
    Ok(info_of(&ctx.sess))
}

fn info_of(s: &SessionState) -> HolderInfo {
    HolderInfo {
        computer: s.computer().to_string(),
        user: (!s.user().no_users).then(|| s.user().name.clone()),
        session: s.number(),
        started: s.started_at(),
        app: s.app(),
    }
}

fn key_of(ex: &mut Execution, app: &Application, v: &Value) -> CallResult<Option<String>> {
    if let Some(r) = as_ref(v) {
        return Ok(Some(format!("ref {r:?}")));
    }
    let Value::Object(o) = v else {
        return Ok(None);
    };
    let ty = bsl_vm::HostObject::type_id(o.as_ref());
    let Some(types) = app.types() else {
        return Ok(None);
    };
    let model = app.model();
    let Some(reg) = model
        .of_kind(ObjKind::InformationRegister)
        .find(|d| types.type_of(d.id, Category::RecordKey) == Some(ty))
    else {
        return Ok(None);
    };
    let mut out = format!("key {}", reg.id.0);
    for f in &reg.fields {
        let in_key = (f.std.is_none() && f.role == FieldRole::Dimension)
            || matches!(f.std, Some(StdAttr::Period | StdAttr::Recorder));
        if !in_key {
            continue;
        }
        let value = ex.get_member(v, &f.name)?;
        let stored = crate::values::field::to_field(app, f, &value)?;
        out.push_str(&format!("|{stored:?}"));
    }
    Ok(Some(out))
}

fn form_of(ex: &mut Execution, args: &[Arg], i: usize, what: &str) -> CallResult<Option<[u8; 16]>> {
    if matches!(args.get(i), None | Some(Arg::Omitted)) {
        return Ok(None);
    }
    let v = crate::meta::arg_value(ex, args, i)?;
    if matches!(v, Value::Undefined) {
        return Ok(None);
    }
    bsl_stdlib::values::uuid_bytes(&v).map(Some).ok_or_else(|| {
        refusal(&format!(
            "{what}: идентификатор формы не УникальныйИдентификатор"
        ))
        .into()
    })
}

fn lock_for_edit(
    app: &Arc<Application>,
    ex: &mut Execution,
    args: &mut [Arg],
) -> CallResult<Value> {
    let key_value = crate::meta::arg_value(ex, args, 0)?;
    let Some(key) = key_of(ex, app, &key_value)? else {
        return Err(type_mismatch(1).into());
    };
    let mut stale = false;
    if !matches!(args.get(1), None | Some(Arg::Omitted)) {
        match crate::meta::arg_value(ex, args, 1)? {
            Value::Undefined => {}
            Value::String(s) if s.is_empty() => {}
            Value::String(s) if as_ref(&key_value).is_some() => {
                let current = ex.get_member(&key_value, "ВерсияДанных")?;
                stale = !matches!(&current, Value::String(c) if *c == s);
            }
            _ => return Err(refusal(&format!("{LOCK}: версия данных")).into()),
        }
    }
    let form = form_of(ex, args, 2, LOCK)?;
    let version_error = || platform_text(keys::OBJECT_VERSION_MISMATCH);
    if stale && form.is_none() {
        return Err(version_error().into());
    }
    let info = current(ex)?;
    let session = info.session;
    let owner = match form {
        Some(form) => Owner::Form { session, form },
        None => Owner::Call { session },
    };
    if form.is_some() {
        hold_session(ex, app)?;
    }
    let held_before = app.edit_locks().holds(&key, owner);
    let offset = crate::session_info::local_offset(ex)?;
    app.edit_locks()
        .acquire(key.clone(), owner, info, false)
        .map_err(|h| conflict(&h, offset))?;
    if stale {
        if !held_before {
            let _ = app.edit_locks().release(&key, owner);
        }
        return Err(version_error().into());
    }
    Ok(Value::Undefined)
}

fn hold_session(ex: &mut Execution, app: &Arc<Application>) -> CallResult<()> {
    let locks = app.edit_locks().clone();
    let ctx = call_ctx(ex).ok_or_else(|| internal("a lock outside a call"))?;
    if ctx.sess.edit_locks.is_none() {
        ctx.sess.edit_locks = Some(SessionLocks {
            locks,
            session: ctx.sess.number(),
        });
    }
    Ok(())
}

fn unlock_for_edit(
    app: &Arc<Application>,
    ex: &mut Execution,
    args: &mut [Arg],
) -> CallResult<Value> {
    let key_value = crate::meta::arg_value(ex, args, 0)?;
    if matches!(key_value, Value::Undefined) {
        return Ok(Value::Undefined);
    }
    let Some(key) = key_of(ex, app, &key_value)? else {
        return Err(type_mismatch(1).into());
    };
    let form = form_of(ex, args, 1, UNLOCK)?;
    let session = current(ex)?.session;
    let owner = match form {
        Some(form) => Owner::Form { session, form },
        None => Owner::Call { session },
    };
    if app.edit_locks().release(&key, owner).is_err() {
        return Err(refusal(&format!("{UNLOCK}: ключ сеанса другого владельца (формы)")).into());
    }
    Ok(Value::Undefined)
}

pub fn lock_form_data(
    ex: &mut Execution,
    reference: &Value,
    version: Value,
    form: Value,
    on: bool,
) -> CallResult<()> {
    let app = crate::values::refs::app_of(reference)
        .ok_or_else(|| internal("the lock of a form without a reference"))?;
    let key = Arg::Val(reference.clone());
    if on {
        lock_for_edit(&app, ex, &mut [key, Arg::Val(version), Arg::Val(form)])?;
    } else {
        unlock_for_edit(&app, ex, &mut [key, Arg::Val(form)])?;
    }
    Ok(())
}

pub fn force_unlock(app: &Application, ex: &mut Execution, key_value: &Value) -> CallResult<()> {
    if matches!(key_value, Value::Undefined) {
        return Ok(());
    }
    let Some(key) = key_of(ex, app, key_value)? else {
        return Err(type_mismatch(1).into());
    };
    app.edit_locks().take_off(&key);
    Ok(())
}

pub(crate) fn lock_object(
    ex: &mut Execution,
    app: &Arc<Application>,
    r: Option<crate::values::refs::RefValue>,
    id: u64,
) -> CallResult<Value> {
    let Some(r) = r else {
        return Ok(Value::Undefined);
    };
    let info = current(ex)?;
    let owner = Owner::Object {
        session: info.session,
        id,
    };
    if let Err(h) = app
        .edit_locks()
        .acquire(format!("ref {r:?}"), owner, info, true)
    {
        let mut e = platform_text(keys::RECORD_LOCKING);
        e.cause = Some(Cause::Host(Box::new(conflict(
            &h,
            crate::session_info::local_offset(ex)?,
        ))));
        return Err(e.into());
    }
    Ok(Value::Undefined)
}

pub(crate) fn object_locked(
    ex: &mut Execution,
    app: &Arc<Application>,
    r: Option<crate::values::refs::RefValue>,
    id: u64,
) -> CallResult<Value> {
    let Some(r) = r else {
        return Ok(Value::Bool(false));
    };
    let session = current(ex)?.session;
    Ok(Value::Bool(app.edit_locks().holds(
        &format!("ref {r:?}"),
        Owner::Object { session, id },
    )))
}

pub(crate) fn unlock_object(
    ex: &mut Execution,
    app: &Arc<Application>,
    r: Option<crate::values::refs::RefValue>,
    id: u64,
) -> CallResult<Value> {
    if let Some(r) = r {
        let session = current(ex)?.session;
        if app
            .edit_locks()
            .release(&format!("ref {r:?}"), Owner::Object { session, id })
            .is_err()
        {
            return Err(HostError::not_implemented(
                "ОбъектДанных",
                "Разблокировать: ключ сеанса другого владельца",
            )
            .into());
        }
    }
    Ok(Value::Undefined)
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut bsl_vm::Registry) {
    let a = app.clone();
    reg.global_fn(
        LOCK,
        "LockDataForEdit",
        Arc::new(move |ex, args| lock_for_edit(&a, ex, args)),
    );
    let a = app.clone();
    reg.global_fn(
        UNLOCK,
        "UnlockDataForEdit",
        Arc::new(move |ex, args| unlock_for_edit(&a, ex, args)),
    );
}
