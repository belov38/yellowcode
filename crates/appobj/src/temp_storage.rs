use crate::session::{SessionState, call_ctx};
use crate::session_info::outside_call;
use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Cause, Execution, HostError, MsgRef, Registry, SharedValue, Value};
use platform_catalog::catalog;
use platform_catalog::messages::{Lang, text_key};
use std::collections::HashMap;
use std::sync::Arc;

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
}

impl Default for TempStorage {
    fn default() -> TempStorage {
        let id = crate::history::random_v4();
        let mut raw = id.to_string().into_bytes();
        let mut tail = [0u8; 20];
        rand::RngCore::fill_bytes(&mut rand::rng(), &mut tail);
        raw.extend_from_slice(&tail);
        TempStorage {
            owned: HashMap::new(),
            suffix: format!("?seanceId={}", base64url(&raw)),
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
    }

    pub fn temp_value(&self, address: &str) -> Option<&SharedValue> {
        let key = parse_address(address)?;
        self.temp.owned.get(&key).map(|(_, v)| v)
    }

    pub fn put_temp_value(&mut self, value: SharedValue, owner: [u8; 16]) -> String {
        let key = *crate::history::random_v4().as_bytes();
        self.temp.owned.insert(key, (owner, value));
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

pub(crate) fn end_call(call: CallTemp, sess: &mut SessionState) {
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
    let suffix = c.sess.temp.suffix.clone();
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
    let c = call_temp(ex)?;
    c.temp.live.remove(&key);
    c.sess.temp.owned.remove(&key);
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
