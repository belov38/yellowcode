use std::io::Write;
use std::time::Duration;

use brace::Guid;

use super::call::{Call, CallContext, Op, Param, Request, ValueReply};
use super::value::{FileStat, FileValue, Value};
use super::wire::{self, Atom, Item, Node};
use super::{
    DESIGNER_APP, IFACE_DATABASE_EX, IFACE_FILE, IFACE_FILE_HOST, IFACE_INFOBASE, T_AUTH_GROUP,
    T_CONFIG_VERSION, guid,
};
use crate::native::NativeError;

pub const READ_BLOCK: u64 = 0x8000;
pub const OPEN_READ: i128 = 264;

pub trait RemoteObjects {
    fn call(&mut self, object: Guid, call: Call) -> Result<ValueReply, NativeError>;
    fn bind(&mut self, object: Guid, iface: &str) -> Result<u32, NativeError>;
    fn release(&mut self, object: Guid) -> Result<(), NativeError>;
}

pub trait StreamedCalls: RemoteObjects {
    fn call_streamed(
        &mut self,
        object: Guid,
        call: Call,
        sink: &mut dyn Write,
        wait: Option<Duration>,
    ) -> Result<StreamedReply, NativeError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamedReply {
    pub value: ValueReply,
    pub written: u64,
    pub chunks: u64,
}

#[derive(Debug, Clone)]
pub struct Frames {
    first: bool,
}

impl Default for Frames {
    fn default() -> Frames {
        Frames { first: true }
    }
}

impl Frames {
    pub fn new() -> Frames {
        Frames::default()
    }

    pub fn request(&mut self, seq: u32, object: Guid, op: Op) -> Request {
        Request {
            object,
            seq: (seq & 0xFFFF) as u16,
            flag: !std::mem::take(&mut self.first),
            op,
        }
    }

    pub fn call(&mut self, seq: u32, object: Guid, call: Call) -> Request {
        self.request(seq, object, Op::Call(call))
    }

    pub fn bind(&mut self, seq: u32, object: Guid, iface: &str) -> Request {
        self.request(seq, object, Op::Bind { iface: guid(iface) })
    }

    pub fn release(&mut self, seq: u32, object: Guid) -> Request {
        self.request(seq, object, Op::Release)
    }
}

fn call(iface: &str, method: u32, ret_kind: u8, params: Vec<Param>) -> Call {
    Call {
        iface: guid(iface),
        method,
        context: Some(CallContext::reference()),
        ret_kind,
        params,
    }
}

fn s(t: &str) -> Value {
    Value::str(t)
}

pub fn version_number(version: &str) -> Option<i128> {
    let mut parts = version.split('.').map(|p| p.parse::<u16>().ok());
    let (a, b, c) = (parts.next()??, parts.next()??, parts.next()??);
    if b > 99 || c > 99 {
        return None;
    }
    Some(i128::from(a) * 10_000 + i128::from(b) * 100 + i128::from(c))
}

fn typed_list(ty: &str, nodes: Vec<Node>) -> Value {
    Value::Typed {
        ty: guid(ty),
        rest: vec![Item::list(true, wire::seq(nodes))],
    }
}

pub fn connect(conn_string: &str, version: &str, instance: Guid) -> Result<Call, NativeError> {
    let number = version_number(version).ok_or_else(|| {
        NativeError::Malformed(format!("platform version {version:?} is not a.b.c[.d]"))
    })?;
    let config_version = typed_list(
        T_CONFIG_VERSION,
        vec![Node::Atom(Atom::int(1)), Node::Atom(Atom::bytes(&[0; 20]))],
    );
    Ok(Call {
        iface: guid(IFACE_INFOBASE),
        method: 1,
        context: None,
        ret_kind: 1,
        params: vec![
            Param::input(s(conn_string)),
            Param::input(Value::number(1)),
            Param::input(s(DESIGNER_APP)),
            Param::input(s(version)),
            Param::input(Value::Bool(true)),
            Param::input(Value::GuidRef(Guid::NIL)),
            Param::input(Value::number(1)),
            Param::inout(config_version),
            Param::output(),
            Param::input(s("{0,\"\",0}")),
            Param::input(Value::number(0)),
            Param::input(Value::number(number)),
            Param::input(Value::GuidRef(instance)),
        ],
    })
}

pub fn start_seance(instance: Guid, pid: &str) -> Call {
    call(
        IFACE_INFOBASE,
        44,
        1,
        vec![
            Param::input(s("")),
            Param::input(Value::number(1)),
            Param::input(Value::GuidRef(instance)),
            Param::input(s(pid)),
            Param::input(s("")),
            Param::input(s("")),
            Param::neither(),
        ],
    )
}

pub fn authenticate(user: &str, password: &str) -> Call {
    call(
        IFACE_INFOBASE,
        4,
        3,
        vec![
            Param::input(s(user)),
            Param::input(s(password)),
            Param::inout(s("")),
            Param::input(Value::Bool(false)),
            Param::inout(s("")),
            Param::input(Value::Bool(false)),
            Param::input(typed_list(T_AUTH_GROUP, vec![Node::Atom(Atom::int(0))])),
            Param::input(Value::number(2)),
            Param::inout(Value::Bool(false)),
            Param::inout(Value::number(0)),
            Param::inout(Value::number(0)),
            Param::inout(Value::number(0)),
        ],
    )
}

pub fn finish_seance() -> Call {
    call(IFACE_INFOBASE, 45, 3, Vec::new())
}

pub fn file_host(table: &str) -> Call {
    call(IFACE_INFOBASE, 0, 1, vec![Param::input(s(table))])
}

pub fn dump(id: u64) -> Call {
    call(
        IFACE_INFOBASE,
        26,
        3,
        vec![Param::inout(Value::File(FileValue::request(id)))],
    )
}

pub(crate) fn set_update_mode(on: bool) -> Call {
    call(
        IFACE_INFOBASE,
        110,
        3,
        vec![
            Param::input(Value::Bool(on)),
            Param::input(Value::number(1)),
            Param::input(Value::Bool(false)),
            Param::output(),
        ],
    )
}

pub(crate) fn server_database() -> Call {
    call(IFACE_INFOBASE, 21, 1, Vec::new())
}

pub(crate) fn execute_sdbl_index(build: &str, methods: u32) -> Option<u32> {
    let mut parts = build.split('.');
    let branch = (parts.next()?, parts.next()?, parts.next()?);
    match (branch, methods) {
        (("8", "5", "1") | ("8", "3", "25"), 57) => Some(53),
        (("8", "3", "27"), 59) => Some(55),
        _ => None,
    }
}

pub(crate) fn execute_sdbl(index: u32, text: &str) -> Call {
    call(
        IFACE_DATABASE_EX,
        index,
        1,
        vec![Param::input(s(text)), Param::output(), Param::output()],
    )
}

pub fn find(name: &str, mask: Option<&str>) -> Call {
    let mask = match mask {
        None => "0".to_string(),
        Some(m) => format!("1{m}"),
    };
    call(
        IFACE_FILE_HOST,
        1,
        1,
        vec![
            Param::input(s(name)),
            Param::input(s(&mask)),
            Param::output(),
        ],
    )
}

pub fn open(name: &str) -> Call {
    call(
        IFACE_FILE_HOST,
        0,
        1,
        vec![
            Param::input(s(name)),
            Param::input(Value::number(OPEN_READ)),
        ],
    )
}

pub fn read(offset: u64, size: u64) -> Call {
    call(
        IFACE_FILE,
        1,
        1,
        vec![
            Param::input(Value::number(i128::from(offset))),
            Param::output(),
            Param::input(Value::number(i128::from(size))),
        ],
    )
}

fn malformed(what: impl Into<String>) -> NativeError {
    NativeError::Malformed(what.into())
}

fn kind_of(v: Option<&Value>) -> &'static str {
    match v {
        None => "nothing",
        Some(Value::Undefined) => "Undefined",
        Some(Value::Bool(_)) => "a boolean",
        Some(Value::Str(_)) => "a string",
        Some(Value::Number(_)) => "a number",
        Some(Value::ObjectRef(_)) => "an object",
        Some(Value::GuidRef(_)) => "a GUID",
        Some(Value::Binary(_)) => "binary data",
        Some(Value::File(_)) => "a file value",
        Some(Value::FileStat(_)) => "FileStatData",
        Some(Value::Typed { .. }) => "a typed value",
        Some(Value::Raw(_)) => "an unknown value",
    }
}

pub fn returned_object(r: &ValueReply) -> Result<Guid, NativeError> {
    r.ret.as_ref().and_then(Value::as_object).ok_or_else(|| {
        malformed(format!(
            "the call returned {} instead of an object",
            kind_of(r.ret.as_ref())
        ))
    })
}

pub fn found(r: &ValueReply) -> Result<(Option<Guid>, Vec<FileStat>), NativeError> {
    let object = match &r.ret {
        Some(Value::ObjectRef(g)) => Some(*g),
        Some(Value::Undefined) => None,
        other => {
            return Err(malformed(format!(
                "find returned {}",
                kind_of(other.as_ref())
            )));
        }
    };
    match r.param(2) {
        Some(Value::FileStat(entries)) => Ok((object, entries.clone())),
        other => Err(malformed(format!(
            "find gave {} instead of FileStatData",
            kind_of(other)
        ))),
    }
}

pub fn read_block(r: ValueReply) -> Result<Vec<u8>, NativeError> {
    let n = r.ret.as_ref().and_then(Value::as_int);
    let what = kind_of(r.param(1));
    match r.params.into_iter().nth(1).and_then(|p| p.value) {
        Some(Value::Binary(b)) if n == Some(b.len() as i128) => Ok(b),
        _ => Err(malformed(format!("read returned {n:?} bytes and {what}"))),
    }
}
