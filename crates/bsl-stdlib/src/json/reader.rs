use super::{msg, types};
use crate::bind::{arg_str, arg_value, lib_error};
use crate::collections::{ctor_not_implemented, method_name, not_implemented, property_name};
use crate::enums::enum_value;
use crate::fs::{fs, fs_error};
use crate::globals::data::encoding_from_value;
use crate::globals::reserve_units;
use bsl_lib::codec;
use bsl_lib::json::{After, OwnedReader, Token};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::messages::text_key;
use std::any::Any;
use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::sync::Arc;

pub(crate) struct JsonReaderState {
    pub reader: OwnedReader,
    pub current: Option<Token>,
    pub consumed: bool,
}

fn reader_encoding(ex: &mut Execution, v: &Value) -> CallResult<bsl_lib::codec::Encoding> {
    let (enc, _) = encoding_from_value(ex, v, 2)?;
    if let Value::String(name) = v {
        let plain: String = name
            .to_string_lossy()
            .chars()
            .filter(|c| !matches!(c, '-' | '_' | ' '))
            .flat_map(char::to_lowercase)
            .collect();
        if plain == "utf16" {
            return Ok(bsl_lib::codec::Encoding::Utf16Be);
        }
    }
    Ok(enc)
}

impl JsonReaderState {
    pub(crate) fn current_clone_bound(&self) -> Option<u64> {
        let backing = match &self.current {
            Some(Token::String(s) | Token::PropertyName(s)) => {
                u64::try_from(s.capacity()).ok()?.checked_mul(2)?
            }
            Some(Token::Number(n)) => u64::try_from(n.backing_capacity_limbs())
                .ok()?
                .checked_mul(4)?,
            _ => 0,
        };
        backing.checked_add(std::mem::size_of::<Token>() as u64)
    }

    pub(crate) fn retained_bytes(&self) -> Option<u64> {
        let token = match &self.current {
            Some(Token::String(s) | Token::PropertyName(s)) => {
                u64::try_from(s.capacity()).ok()?.checked_mul(2)?
            }
            Some(Token::Number(n)) => u64::try_from(n.backing_capacity_limbs())
                .ok()?
                .checked_mul(4)?,
            _ => 0,
        };
        self.reader.retained_bytes()?.checked_add(token)
    }
}

pub(crate) struct JsonReader {
    st: RefCell<Option<JsonReaderState>>,
}

fn no_source() -> HostError {
    crate::bind::with_other(HostError::key(msg::NO_SOURCE), false)
}

pub(crate) fn json_reader<'a>(
    _ex: &mut Execution,
    v: &'a Value,
) -> CallResult<RefMut<'a, JsonReaderState>> {
    let Some(r) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<JsonReader>())
    else {
        return Err(crate::bind::type_mismatch(1).into());
    };
    state(r)
}

pub(crate) fn reader_live_bytes(v: &Value) -> Option<u64> {
    let reader = v.as_object()?.as_any().downcast_ref::<JsonReader>()?;
    let state = reader.st.try_borrow().ok()?;
    match &*state {
        Some(state) => state.retained_bytes(),
        None => Some(0),
    }
}

fn state(r: &JsonReader) -> CallResult<RefMut<'_, JsonReaderState>> {
    let g = r.st.try_borrow_mut().map_err(|_| no_source())?;
    RefMut::filter_map(g, Option::as_mut).map_err(|_| no_source().into())
}

pub(crate) fn token_type(t: Option<&Token>) -> &'static str {
    match t {
        None => "None",
        Some(Token::StartObject) => "ObjectStart",
        Some(Token::EndObject) => "ObjectEnd",
        Some(Token::StartArray) => "ArrayStart",
        Some(Token::EndArray) => "ArrayEnd",
        Some(Token::PropertyName(_)) => "PropertyName",
        Some(Token::Null) => "Null",
        Some(Token::Bool(_)) => "Boolean",
        Some(Token::Number(_)) => "Number",
        Some(Token::String(_)) => "String",
    }
}

pub(crate) fn value_type_text(
    name_en: &str,
    lang: platform_catalog::messages::Lang,
) -> Option<Str> {
    let key = match name_en {
        "None" => "json:IDS_JSON_VALUE_TYPE_NONE",
        "ObjectStart" => "json:IDS_JSON_VALUE_TYPE_OBJECT_START",
        "ObjectEnd" => "json:IDS_JSON_VALUE_TYPE_OBJECT_END",
        "ArrayStart" => "json:IDS_JSON_VALUE_TYPE_ARRAY_START",
        "ArrayEnd" => "json:IDS_JSON_VALUE_TYPE_ARRAY_END",
        "PropertyName" => "json:IDS_JSON_VALUE_TYPE_PROPERTY_NAME",
        "Null" => "json:IDS_JSON_VALUE_TYPE_NULL",
        "Boolean" => "json:IDS_JSON_VALUE_TYPE_BOOLEAN",
        "Number" => "json:IDS_JSON_VALUE_TYPE_NUMBER",
        "String" => "json:IDS_JSON_VALUE_TYPE_STRING",
        "Comment" => "json:IDS_JSON_VALUE_TYPE_COMMENT",
        _ => return None,
    };
    text_key(key, lang).map(Str::from)
}

impl JsonReader {
    fn open(&self, ex: &mut Execution, text: &Str) -> CallResult<()> {
        reserve_units(ex, text.len(), 1)?;
        let r = OwnedReader::new(Arc::from(text.units()));
        *self.st.try_borrow_mut().map_err(|_| no_source())? = Some(JsonReaderState {
            reader: r,
            current: None,
            consumed: false,
        });
        Ok(())
    }

    fn open_file(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let path = arg_str(ex, args.first())?.to_string_lossy();
        let ev = arg_value(ex, args.get(1))?;
        let enc = reader_encoding(ex, &ev)?;
        let f = fs(ex, &path)?;
        if let Some(st) = f.get().stat(&path).map_err(fs_error)? {
            let n = usize::try_from(st.size).unwrap_or(usize::MAX);
            reserve_units(ex, n, 3)?;
        }
        let bytes = match f.get().read(&path) {
            Err(e) if e.kind == bsl_vm::FsErrorKind::NotFound => {
                return Err(crate::fs::file_not_found(&path).into());
            }
            r => r.map_err(fs_error)?,
        };
        let units = codec::bytes_to_string(&bytes, enc);
        drop(bytes);
        self.open(ex, &Str::from_vec(units))
    }

    fn open_stream(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let first = arg_value(ex, args.first())?;
        let Some(stream) = crate::binary::stream_of(&first) else {
            return Err(crate::bind::type_mismatch(1).into());
        };
        let ev = arg_value(ex, args.get(1))?;
        let enc = reader_encoding(ex, &ev)?;
        let start = ex
            .call_method(&first, "CurrentPosition", &mut [], true)
            .map_err(bsl_vm::CallError::Exc)?;
        let bytes = crate::binary::read_stream(ex, &stream, u64::MAX)?;
        if matches!(ex.get_member(&first, "CanSeek"), Ok(Value::Bool(true))) {
            ex.call_method(&first, "Seek", &mut [Arg::Val(start)], true)
                .map_err(bsl_vm::CallError::Exc)?;
        }
        reserve_units(ex, bytes.len(), 3)?;
        let units = codec::bytes_to_string(&bytes, enc);
        drop(bytes);
        self.open(ex, &Str::from_vec(units))
    }

    fn read(&self) -> CallResult<bool> {
        let mut s = state(self)?;
        s.consumed = false;
        match s.reader.next().map_err(lib_error)? {
            Some(t) => {
                s.current = Some(t);
                Ok(true)
            }
            None => {
                s.current = None;
                Ok(false)
            }
        }
    }

    fn skip(&self, ex: &mut Execution) -> CallResult<bool> {
        let mut s = state(self)?;
        s.consumed = false;
        let mut depth: usize = match &s.current {
            None => return Ok(false),
            Some(Token::StartObject | Token::StartArray) => 1,
            Some(Token::PropertyName(_)) => {
                ex.charge(1)?;
                match s.reader.next() {
                    Ok(Some(Token::StartObject | Token::StartArray)) => 1,
                    Ok(Some(_)) => 0,
                    Ok(None) | Err(_) => {
                        s.current = None;
                        return Ok(false);
                    }
                }
            }
            Some(_) => 0,
        };
        loop {
            ex.charge(1)?;
            match s.reader.next() {
                Ok(Some(t)) if depth == 0 => {
                    s.current = Some(t);
                    return Ok(true);
                }
                Ok(Some(t)) => match t {
                    Token::StartObject | Token::StartArray => depth += 1,
                    Token::EndObject | Token::EndArray => depth -= 1,
                    _ => {}
                },
                Ok(None) | Err(_) => {
                    s.current = None;
                    return Ok(false);
                }
            }
        }
    }

    fn position(&self) -> CallResult<(u64, u64)> {
        let mut s = state(self)?;
        let after = match &s.current {
            None => After::Comma,
            Some(Token::StartObject | Token::StartArray) => After::Nothing,
            Some(Token::PropertyName(_)) => After::Colon,
            Some(_) => After::Comma,
        };
        Ok(s.reader.position(after))
    }

    fn current_value(&self, ex: &mut Execution) -> CallResult<Value> {
        let s = state(self)?;
        match &s.current {
            Some(Token::PropertyName(u) | Token::String(u)) => {
                ex.charge(u.len() as u64 / 64)?;
                Ok(Value::String(Str::from_units(u)))
            }
            Some(Token::Number(n)) => Ok(Value::Number(n.clone())),
            Some(Token::Bool(b)) => Ok(Value::Bool(*b)),
            Some(Token::Null) => Ok(Value::Undefined),
            _ => Err(HostError::key(msg::NO_CURRENT).into()),
        }
    }
}

impl HostObject for JsonReader {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().reader)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match property_name(types().reader, m) {
            Some("CurrentValue") => self.current_value(ex),
            Some(p @ ("CurrentLine" | "CurrentPosition")) => {
                let (line, col) = self.position()?;
                let n = if p == "CurrentLine" { line } else { col };
                Ok(Value::Number(bsl_prim::Number::from_u64(n)))
            }
            Some("CurrentValueType") => {
                let name = token_type(state(self)?.current.as_ref());
                enum_value(types().value_type, name)
                    .ok_or_else(|| not_implemented(types().reader, m).into())
            }
            _ => Err(not_implemented(types().reader, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(not_implemented(types().reader, m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match method_name(types().reader, m) {
            Some("SetString") => {
                let Value::String(s) = crate::bind::arg_value(ex, args.first())? else {
                    return Err(crate::bind::type_mismatch(1).into());
                };
                self.open(ex, &s)?;
                Ok(Value::Undefined)
            }
            Some("OpenFile") => {
                self.open_file(ex, args)?;
                Ok(Value::Undefined)
            }
            Some("OpenStream") => {
                self.open_stream(ex, args)?;
                Ok(Value::Undefined)
            }
            Some("Read") => Ok(Value::Bool(self.read()?)),
            Some("Skip") => Ok(Value::Bool(self.skip(ex)?)),
            Some("Close") => {
                if let Ok(mut g) = self.st.try_borrow_mut() {
                    *g = None;
                }
                Ok(Value::Undefined)
            }
            _ => Err(not_implemented(types().reader, m).into()),
        }
    }
}

fn ctor(_ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(ctor_not_implemented(types().reader).into());
    }
    Ok(Value::Object(Rc::new(JsonReader {
        st: RefCell::new(None),
    })))
}

pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        types().reader,
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
}
