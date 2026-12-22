use crate::session::{SessionState, call_ctx};
use crate::session_info::outside_call;
use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Cause, Execution, HostError, MsgRef, Registry, SharedValue, Value};
use platform_catalog::catalog;
use platform_catalog::messages::{Lang, text_key};
use std::collections::HashMap;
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
    written: Vec<([u8; 16], SharedValue)>,
    suffix: String,
}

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
        absorb_owned(&mut self.temp);
        self.temp.owned.retain(|_, (o, _)| o != owner);
        lock(&self.temp.jobs)
            .known
            .retain(|_, o| o.as_ref() != Some(owner));
    }

    pub fn temp_value(&self, address: &str) -> Option<&SharedValue> {
        let key = parse_address(address)?;
        self.temp.owned.get(&key).map(|(_, v)| v)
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

pub(crate) fn end_call(mut call: CallTemp, sess: &mut SessionState) {
    for (key, value) in std::mem::take(&mut lock(&sess.temp.jobs).written) {
        match call.live.remove(&key) {
            Some((Some(owner), _)) => {
                sess.temp.owned.insert(key, (owner, value));
            }
            Some((None, _)) => {}
            None => {
                if let Some((owner, _)) = sess.temp.owned.get(&key) {
                    let owner = *owner;
                    sess.temp.owned.insert(key, (owner, value));
                }
            }
        }
    }
    lock(&sess.temp.jobs).known.retain(|_, o| o.is_some());
    for (key, (owner, value)) in call.live {
        let Some(owner) = owner else { continue };
        let shared = SharedValue::from_value(&value)
            .unwrap_or_else(|| SharedValue::Object(std::sync::Arc::new(Untransferred)));
        sess.temp.owned.insert(key, (owner, shared));
    }
}

struct Untransferred;

impl bsl_vm::SharedObject for Untransferred {
    fn to_value(&self, ex: &mut Execution) -> Result<Value, bsl_vm::Exception> {
        Err(ex.error(refusal(
            "ПолучитьИзВременногоХранилища: объект без передачи между вызовами",
        )))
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

fn absorb_owned(temp: &mut TempStorage) {
    let mut side = lock(&temp.jobs);
    let JobSide { known, written, .. } = &mut *side;
    written.retain(|(key, value)| match known.get(key) {
        Some(Some(owner)) => {
            temp.owned.insert(*key, (*owner, value.clone()));
            false
        }
        _ => true,
    });
}

fn absorb(ex: &mut Execution) -> CallResult<()> {
    let c = call_temp(ex)?;
    let mut side = lock(&c.sess.temp.jobs);
    let written = std::mem::take(&mut side.written);
    let owners: Vec<Option<Option<[u8; 16]>>> = written
        .iter()
        .map(|(k, _)| side.known.get(k).copied())
        .collect();
    drop(side);
    for ((key, value), owner) in written.into_iter().zip(owners) {
        match owner {
            Some(Some(owner)) => {
                let c = call_temp(ex)?;
                c.temp.live.remove(&key);
                c.sess.temp.owned.insert(key, (owner, value));
            }
            Some(None) => {
                let v = value.to_value(ex)?;
                let c = call_temp(ex)?;
                c.temp.live.insert(key, (None, v));
            }
            None => {}
        }
    }
    Ok(())
}

fn parent_side(ex: &mut Execution, key: &[u8; 16]) -> CallResult<Option<Arc<Mutex<JobSide>>>> {
    let c = call_temp(ex)?;
    if c.temp.live.contains_key(key) || c.sess.temp.owned.contains_key(key) {
        return Ok(None);
    }
    Ok(c.sess
        .temp
        .parent
        .clone()
        .filter(|p| lock(p).known.contains_key(key)))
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
    let (key, owner) = match arg(ex, args, 1)? {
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
            absorb(ex)?;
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
    absorb(ex)?;
    let c = call_temp(ex)?;
    c.sess.temp.owned.remove(&key);
    c.temp.live.insert(key, (owner, data));
    lock(&c.sess.temp.jobs).known.insert(key, owner);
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
    side.written.retain(|(k, _)| *k != key);
    side.written.push((key, copy));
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
        let put = lock(&parent)
            .written
            .iter()
            .rev()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone());
        return match put {
            Some(v) => Ok(v.to_value(ex)?),
            None => Err(refusal(
                "ПолучитьИзВременногоХранилища: значение родительского сеанса задания",
            )
            .into()),
        };
    }
    absorb(ex)?;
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
    if parent_side(ex, &key)?.is_some() {
        return Err(refusal(&format!("{M}: адрес родительского сеанса задания")).into());
    }
    absorb(ex)?;
    let c = call_temp(ex)?;
    c.temp.live.remove(&key);
    c.sess.temp.owned.remove(&key);
    lock(&c.sess.temp.jobs).known.remove(&key);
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
