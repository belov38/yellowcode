use crate::session::{SessionState, call_ctx};
use crate::session_info::outside_call;
use crate::transfer::Kept;
use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Cause, Execution, HostError, MsgRef, Registry, SharedValue, Value};
use platform_catalog::catalog;
use platform_catalog::messages::{Lang, text_key};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub const ADDRESS_PREFIX: &str = "e1cib/tempstorage/";

const GLOBAL: &str = "Глобальный контекст";
const BAD_ADDRESS: &str = "mngcore:IDS_FS_PARENT_SEANCE_NOT_FOUND_OR_EXPIRED_URL";
const UNSERIALIZABLE: &str = "mngcore:IDS_FS_UNSERIALIZABLE_VALUE";
const GET_FAILED: &str = "mngbase:IDS_ERR_GETFILETOTEMPSTORAGE";
const DELETE_FAILED: &str = "mngbase:IDS_ERR_REMOVEFILEFROMTEMPSTORAGE";
const BAD_PATH: &str = "core85:IDS_FERROR_BADPATH";
const VALUE_MISMATCH: &str = "core85:IDS_PARAMETER_N_VALUE_MISMATCH";

pub struct TempStorage {
    owned: HashMap<[u8; 16], ([u8; 16], SharedValue)>,
    suffix: String,
    jobs: Arc<Mutex<JobSide>>,
    parent: Option<Arc<Mutex<JobSide>>>,
}

#[derive(Default)]
pub(crate) struct JobSide {
    known: HashMap<[u8; 16], Option<[u8; 16]>>,
    job_values: HashMap<[u8; 16], SharedValue>,
    suffix: String,
}

const SESSION_OWNER: [u8; 16] = [0x7f, 0x66, 0x72, 0xbf, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn lock(side: &Mutex<JobSide>) -> MutexGuard<'_, JobSide> {
    side.lock().unwrap_or_else(|e| e.into_inner())
}

impl Default for TempStorage {
    fn default() -> TempStorage {
        let id = crate::history::random_v4();
        let mut raw = id.to_string().into_bytes();
        let mut tail = [0u8; 20];
        rand::RngCore::fill_bytes(&mut rand::rng(), &mut tail);
        raw.extend_from_slice(&tail);
        let suffix = format!("?seanceId={}", base64url(&raw));
        TempStorage {
            owned: HashMap::new(),
            jobs: Arc::new(Mutex::new(JobSide {
                suffix: suffix.clone(),
                ..JobSide::default()
            })),
            suffix,
            parent: None,
        }
    }
}

impl TempStorage {
    pub(crate) fn set_token(&mut self, token: &str) {
        self.suffix = format!("?seanceId={token}");
        lock(&self.jobs).suffix = self.suffix.clone();
    }
}

fn base64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        let digits = chunk.len() + 1;
        for i in 0..digits {
            let k = (n >> (18 - 6 * i)) & 63;
            out.push(char::from(A.get(k as usize).copied().unwrap_or(b'A')));
        }
    }
    out
}

impl TempStorage {
    pub(crate) fn job_side(&self) -> Arc<Mutex<JobSide>> {
        self.jobs.clone()
    }

    pub(crate) fn set_parent(&mut self, side: Arc<Mutex<JobSide>>) {
        self.parent = Some(side);
    }

    pub fn len(&self) -> usize {
        self.owned.len()
    }

    pub fn is_empty(&self) -> bool {
        self.owned.is_empty()
    }
}

impl SessionState {
    pub fn release_temp_owner(&mut self, owner: &[u8; 16]) {
        self.temp.owned.retain(|_, (o, _)| o != owner);
        let mut side = lock(&self.temp.jobs);
        let JobSide {
            known, job_values, ..
        } = &mut *side;
        job_values.retain(|k, _| known.get(k).is_none_or(|o| o.as_ref() != Some(owner)));
        known.retain(|_, o| o.as_ref() != Some(owner));
    }

    pub fn temp_value(&self, address: &str) -> Option<SharedValue> {
        let key = parse_address(address)?;
        if let Some(v) = lock(&self.temp.jobs).job_values.get(&key) {
            return Some(v.clone());
        }
        self.temp.owned.get(&key).map(|(_, v)| v.clone())
    }

    pub fn put_temp_value(&mut self, value: SharedValue, owner: [u8; 16]) -> String {
        let key = *crate::history::random_v4().as_bytes();
        self.temp.owned.insert(key, (owner, value));
        lock(&self.temp.jobs).known.insert(key, Some(owner));
        address_of(&key, &self.temp.suffix)
    }

    pub fn temp_storage(&self) -> &TempStorage {
        &self.temp
    }
}

#[derive(Default)]
pub(crate) struct CallTemp {
    live: HashMap<[u8; 16], (Option<[u8; 16]>, Value)>,
}

pub fn release_owner(ex: &mut Execution, owner: &[u8; 16]) {
    if let Some(c) = call_ctx(ex) {
        c.temp.live.retain(|_, (o, _)| o.as_ref() != Some(owner));
        c.sess.release_temp_owner(owner);
    }
}

pub(crate) fn end_call(ex: &mut Execution, call: CallTemp, sess: &mut SessionState) {
    lock(&sess.temp.jobs).known.retain(|_, o| o.is_some());
    for (key, (owner, value)) in call.live {
        let Some(owner) = owner else { continue };
        let shared = SharedValue::from_value(&value)
            .or_else(|| SharedValue::kept(&value))
            .or_else(|| crate::transfer::kept_copy(ex, &value).ok().flatten())
            .unwrap_or_else(|| stay(ex, &value));
        sess.temp.owned.insert(key, (owner, shared));
    }
}

fn stay(ex: &mut Execution, value: &Value) -> SharedValue {
    let forms = LIVE.with_borrow(Option::is_some);
    let what = match crate::transfer::kept_as_is(ex, value) {
        Ok(Kept::AsItIs) if forms => {
            return SharedValue::Object(Arc::new(Live::keep(value.clone())));
        }
        Ok(Kept::AsItIs) => crate::transfer::unmoved(ex, value, None),
        Ok(Kept::Not(o)) => crate::transfer::unmoved(ex, value, Some(&o)),
        Err(e) => Err(e),
    };
    SharedValue::Object(Arc::new(Untransferred(what.ok())))
}

thread_local! {
    static LIVE: RefCell<Option<HashMap<u64, Value>>> = const { RefCell::new(None) };
}

pub fn on_forms_thread() {
    LIVE.with_borrow_mut(|all| _ = all.get_or_insert_default());
}

struct Live(u64);

impl Live {
    fn keep(value: Value) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        LIVE.with_borrow_mut(|all| all.get_or_insert_default().insert(id, value));
        Self(id)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let value = LIVE.try_with(|all| all.borrow_mut().as_mut()?.remove(&self.0));
        drop(value);
    }
}

impl bsl_vm::SharedObject for Live {
    fn to_value(&self, ex: &mut Execution) -> Result<Value, bsl_vm::Exception> {
        let value = LIVE.with_borrow(|all| all.as_ref()?.get(&self.0).cloned());
        value.ok_or_else(|| {
            ex.error(refusal(
                "ПолучитьИзВременногоХранилища: данные формы в вызове не из формы",
            ))
        })
    }
}

struct Untransferred(Option<String>);

impl bsl_vm::SharedObject for Untransferred {
    fn to_value(&self, ex: &mut Execution) -> Result<Value, bsl_vm::Exception> {
        let mut text =
            "ПолучитьИзВременногоХранилища: объект без передачи между вызовами".to_string();
        if let Some(what) = &self.0 {
            text = format!("{text}: {what}");
        }
        Err(ex.error(refusal(&text)))
    }
}

fn address_of(key: &[u8; 16], suffix: &str) -> String {
    format!(
        "{ADDRESS_PREFIX}{}{suffix}",
        bsl_stdlib::values::uuid_string(key)
    )
}

fn parse_address(address: &str) -> Option<[u8; 16]> {
    let head = address.get(..ADDRESS_PREFIX.len())?;
    if !head.eq_ignore_ascii_case(ADDRESS_PREFIX) {
        return None;
    }
    let rest = address.get(ADDRESS_PREFIX.len()..)?;
    let id = rest.split_once('?').map_or(rest, |(id, _)| id);
    if id.len() != 36 {
        return None;
    }
    let units: Vec<u16> = id.encode_utf16().collect();
    bsl_stdlib::values::parse_uuid(&units)
}

fn refusal(what: &str) -> HostError {
    HostError::not_implemented(GLOBAL, what)
}

fn with_args(key: &'static str, args: &[&str]) -> HostError {
    let mut e = HostError::key(key);
    if let MsgRef::Key(k) = &mut e.msg {
        k.args.extend(args.iter().map(|a| a.to_string()));
    }
    e
}

fn bad_path(path: &str) -> HostError {
    let text = |lang| {
        format!(
            "{} '{path}'",
            text_key(BAD_PATH, lang).unwrap_or("Неправильный путь к файлу")
        )
    };
    HostError::text(&text(Lang::Ru), &text(Lang::En))
}

fn arg(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<Value> {
    crate::meta::arg_value(ex, args, i)
}

fn call_temp(ex: &mut Execution) -> CallResult<&mut crate::session::CallContext> {
    Ok(call_ctx(ex).ok_or_else(outside_call)?)
}

fn parent_side(ex: &mut Execution, key: &[u8; 16]) -> CallResult<Option<Arc<Mutex<JobSide>>>> {
    let c = call_temp(ex)?;
    if c.temp.live.contains_key(key) || c.sess.temp.owned.contains_key(key) {
        return Ok(None);
    }
    Ok(c.sess.temp.parent.clone())
}

fn storable(ex: &Execution, v: &Value) -> bool {
    let Value::Object(_) = v else {
        return true;
    };
    match ex.runtime().types().catalog_type(v.type_id()) {
        Some(t) => catalog().type_info(t).serializable,
        None => true,
    }
}

fn put(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const M: &str = "ПоместитьВоВременноеХранилище";
    let data = arg(ex, args, 0)?;
    if !storable(ex, &data) {
        return Err(HostError::key(UNSERIALIZABLE).into());
    }
    let omitted = args.len() < 2;
    let (key, owner) = match arg(ex, args, 1)? {
        Value::Undefined if omitted => {
            (*crate::history::random_v4().as_bytes(), Some(SESSION_OWNER))
        }
        Value::Undefined | Value::Number(_) | Value::Bool(_) => {
            (*crate::history::random_v4().as_bytes(), None)
        }
        Value::String(s) if s.is_empty() => (*crate::history::random_v4().as_bytes(), None),
        Value::String(s) => {
            let text = s.to_string_lossy();
            let Some(key) = parse_address(&text) else {
                return Err(refusal(&format!("{M}: адрес не временного хранилища")).into());
            };
            if let Some(parent) = parent_side(ex, &key)? {
                return put_to_parent(ex, &parent, key, &data);
            }
            let c = call_temp(ex)?;
            let owner = match c.temp.live.get(&key) {
                Some((owner, _)) => *owner,
                None => match c.sess.temp.owned.get(&key) {
                    Some((owner, _)) => Some(*owner),
                    None => return Err(HostError::key(BAD_ADDRESS).into()),
                },
            };
            (key, owner)
        }
        other => match bsl_stdlib::values::uuid_bytes(&other) {
            Some(owner) => (*crate::history::random_v4().as_bytes(), Some(owner)),
            None => return Err(refusal(&format!("{M}: тип адреса")).into()),
        },
    };
    let c = call_temp(ex)?;
    c.sess.temp.owned.remove(&key);
    c.temp.live.insert(key, (owner, data));
    let mut side = lock(&c.sess.temp.jobs);
    side.known.insert(key, owner);
    if owner.is_some() {
        side.job_values.remove(&key);
    }
    let suffix = c.sess.temp.suffix.clone();
    Ok(Value::String(Str::from(address_of(&key, &suffix))))
}

fn put_to_parent(
    ex: &mut Execution,
    parent: &Mutex<JobSide>,
    key: [u8; 16],
    data: &Value,
) -> CallResult<Value> {
    let Some(copy) = crate::transfer::shared_copy(ex, data)? else {
        return Err(refusal(
            "ПоместитьВоВременноеХранилище: значение без передачи в родительский сеанс задания",
        )
        .into());
    };
    let mut side = lock(parent);
    side.job_values.insert(key, copy);
    let suffix = side.suffix.clone();
    Ok(Value::String(Str::from(address_of(&key, &suffix))))
}

fn get(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let address = match arg(ex, args, 0)? {
        Value::String(s) if !s.is_empty() => s.to_string_lossy(),
        Value::String(_) | Value::Undefined => {
            return Err(with_args(VALUE_MISMATCH, &["1"]).into());
        }
        other => ex.present(&other)?.to_string_lossy(),
    };
    let Some(key) = parse_address(&address) else {
        let mut e = HostError::key(GET_FAILED);
        e.cause = Some(Cause::Host(Box::new(bad_path(&address))));
        return Err(e.into());
    };
    if let Some(parent) = parent_side(ex, &key)? {
        let (put, known) = {
            let side = lock(&parent);
            (
                side.job_values.get(&key).cloned(),
                side.known.contains_key(&key),
            )
        };
        match put {
            Some(v) => return Ok(v.to_value(ex)?),
            None if known => {
                return Err(refusal(
                    "ПолучитьИзВременногоХранилища: значение родительского сеанса задания",
                )
                .into());
            }
            None => {}
        }
    }
    let c = call_temp(ex)?;
    let job = lock(&c.sess.temp.jobs).job_values.get(&key).cloned();
    if let Some(v) = job {
        return Ok(v.to_value(ex)?);
    }
    let c = call_temp(ex)?;
    if let Some((_, v)) = c.temp.live.get(&key) {
        return Ok(v.clone());
    }
    let shared = c.sess.temp.owned.get(&key).map(|(_, v)| v.clone());
    match shared {
        Some(v) => Ok(v.to_value(ex)?),
        None => Ok(Value::Undefined),
    }
}

fn is_address(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    Ok(Value::Bool(match arg(ex, args, 0)? {
        Value::String(s) => parse_address(&s.to_string_lossy()).is_some(),
        _ => false,
    }))
}

fn delete(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const M: &str = "УдалитьИзВременногоХранилища";
    let address = match arg(ex, args, 0)? {
        Value::String(s) => s.to_string_lossy(),
        Value::Undefined => return Err(HostError::key(DELETE_FAILED).into()),
        _ => return Err(refusal(&format!("{M}: адрес не строка")).into()),
    };
    let Some(key) = parse_address(&address) else {
        return Err(refusal(&format!("{M}: адрес не временного хранилища")).into());
    };
    if parent_side(ex, &key)?.is_some_and(|p| lock(&p).known.contains_key(&key)) {
        return Err(refusal(&format!("{M}: адрес родительского сеанса задания")).into());
    }
    let c = call_temp(ex)?;
    c.temp.live.remove(&key);
    c.sess.temp.owned.remove(&key);
    let mut side = lock(&c.sess.temp.jobs);
    side.known.remove(&key);
    side.job_values.remove(&key);
    Ok(Value::Undefined)
}

pub(crate) fn register(reg: &mut Registry) {
    reg.global_fn(
        "ПоместитьВоВременноеХранилище",
        "PutToTempStorage",
        Arc::new(put),
    );
    reg.global_fn(
        "ПолучитьИзВременногоХранилища",
        "GetFromTempStorage",
        Arc::new(get),
    );
    reg.global_fn(
        "ЭтоАдресВременногоХранилища",
        "IsTempStorageURL",
        Arc::new(is_address),
    );
    reg.global_fn(
        "УдалитьИзВременногоХранилища",
        "DeleteFromTempStorage",
        Arc::new(delete),
    );
}
