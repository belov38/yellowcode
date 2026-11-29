use brace::Guid;

use super::value::Value;
use super::wire::{self, Atom, Item, Limits, Node, T_U16};
use crate::native::{EXC_RETRY_CONNECT, NativeError};

fn malformed(what: impl Into<String>) -> NativeError {
    NativeError::Malformed(what.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    In = 0,
    Out = 1,
    InOut = 2,
    Neither = 3,
}

impl Kind {
    fn from_int(v: i128) -> Result<Kind, NativeError> {
        Ok(match v {
            0 => Kind::In,
            1 => Kind::Out,
            2 => Kind::InOut,
            3 => Kind::Neither,
            _ => return Err(malformed(format!("unknown parameter kind {v}"))),
        })
    }

    fn in_request(self) -> bool {
        matches!(self, Kind::In | Kind::InOut)
    }

    fn in_answer(self) -> bool {
        matches!(self, Kind::Out | Kind::InOut)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub kind: Kind,
    pub value: Option<Value>,
}

impl Param {
    pub fn input(v: Value) -> Param {
        Param {
            kind: Kind::In,
            value: Some(v),
        }
    }

    pub fn output() -> Param {
        Param {
            kind: Kind::Out,
            value: None,
        }
    }

    pub fn inout(v: Value) -> Param {
        Param {
            kind: Kind::InOut,
            value: Some(v),
        }
    }

    pub fn neither() -> Param {
        Param {
            kind: Kind::Neither,
            value: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallContext {
    pub counter: i128,
    pub mask: i128,
    pub list: Vec<Item>,
}

impl CallContext {
    pub fn reference() -> CallContext {
        CallContext {
            counter: 0,
            mask: 2,
            list: wire::seq([Node::Atom(Atom::int(0))]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub iface: Guid,
    pub method: u32,
    pub context: Option<CallContext>,
    pub ret_kind: u8,
    pub params: Vec<Param>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Release,
    Bind { iface: Guid },
    Call(Call),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub object: Guid,
    pub seq: u16,
    pub flag: bool,
    pub op: Op,
}

fn guid_sum(g: &Guid) -> u32 {
    let b = g.to_bytes_le();
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u32::from(u16::from_le_bytes([b[4], b[5]]));
    let d3 = u32::from(u16::from_le_bytes([b[6], b[7]]));
    b[8..]
        .iter()
        .fold(d1.wrapping_add(d2).wrapping_add(d3), |s, &x| {
            s.wrapping_add(u32::from(x))
        })
}

fn ret_kind(v: i128) -> Result<u8, NativeError> {
    match v {
        1..=3 => Ok(v as u8),
        _ => Err(malformed(format!("unknown return kind {v}"))),
    }
}

fn has_ret(k: u8) -> bool {
    matches!(k, 1 | 2)
}

fn int_at(items: &[Item], i: usize, what: &str) -> Result<i128, NativeError> {
    items
        .get(i)
        .and_then(Item::as_int)
        .ok_or_else(|| malformed(format!("{what} is not an integer")))
}

fn guid_at(items: &[Item], i: usize, what: &str) -> Result<Guid, NativeError> {
    items
        .get(i)
        .and_then(Item::as_atom)
        .and_then(Atom::as_guid)
        .ok_or_else(|| malformed(format!("{what} is not a GUID")))
}

fn params(
    items: &[Item],
    with_value: fn(Kind) -> bool,
) -> Result<(Vec<Param>, usize), NativeError> {
    let n = int_at(items, 0, "parameter count")?;
    let n = usize::try_from(n).map_err(|_| malformed(format!("parameter count {n}")))?;
    if n > items.len() {
        return Err(malformed(format!(
            "{n} parameters in {} elements",
            items.len()
        )));
    }
    let mut out = Vec::with_capacity(n);
    let mut i = 1;
    for _ in 0..n {
        let kind = Kind::from_int(int_at(items, i, "parameter kind")?)?;
        i += 1;
        let value = if with_value(kind) {
            let v = items
                .get(i)
                .ok_or_else(|| malformed("parameter value missing"))?;
            i += 1;
            Some(Value::from_item(v))
        } else {
            None
        };
        out.push(Param { kind, value });
    }
    Ok((out, i))
}

fn push_params(out: &mut Vec<Item>, params: &[Param]) {
    out.push(Item::atom(true, Atom::int(params.len() as i128)));
    for p in params {
        out.push(Item::atom(true, Atom::int(p.kind as i128)));
        if let Some(v) = &p.value {
            out.push(v.to_item(true));
        }
    }
}

fn call_tail(rest: &[Item]) -> Result<(Option<CallContext>, u8, Vec<Param>), NativeError> {
    let plain = |r: &[Item]| -> Result<(u8, Vec<Param>), NativeError> {
        let k = ret_kind(int_at(r, 0, "return kind")?)?;
        let (p, used) = params(r.get(1..).unwrap_or_default(), Kind::in_request)?;
        if used + 1 != r.len() {
            return Err(malformed(format!(
                "{} elements after the parameters",
                r.len() - used - 1
            )));
        }
        Ok((k, p))
    };
    if let [zero, counter, mask, list, after @ ..] = rest
        && zero.as_int() == Some(0)
        && let (Some(counter), Some(mask), Some(l)) =
            (counter.as_int(), mask.as_int(), list.as_list())
        && let Ok((k, p)) = plain(after)
    {
        let ctx = CallContext {
            counter,
            mask,
            list: l.to_vec(),
        };
        return Ok((Some(ctx), k, p));
    }
    let (k, p) = plain(rest)?;
    Ok((None, k, p))
}

impl Request {
    pub fn to_item(&self) -> Item {
        let mut v = vec![
            Item::atom(false, Atom::int(0)),
            Item::atom(true, Atom::guid(self.object)),
            Item::atom(
                true,
                Atom::int_tagged(T_U16, i128::from(self.seq))
                    .unwrap_or_else(|| Atom::int(i128::from(self.seq))),
            ),
        ];
        if self.flag {
            v.push(Item::atom(true, Atom::int(0)));
        }
        let op = |n| Item::atom(true, Atom::int(n));
        match &self.op {
            Op::Release => v.push(op(0)),
            Op::Bind { iface } => {
                v.push(op(1));
                v.push(Item::atom(true, Atom::guid(*iface)));
            }
            Op::Call(c) => {
                v.push(op(4));
                v.push(Item::atom(true, Atom::guid(c.iface)));
                v.push(Item::atom(true, Atom::int(i128::from(c.method))));
                if let Some(ctx) = &c.context {
                    v.push(Item::atom(true, Atom::int(0)));
                    v.push(Item::atom(true, Atom::int(ctx.counter)));
                    v.push(Item::atom(true, Atom::int(ctx.mask)));
                    v.push(Item::list(true, ctx.list.clone()));
                }
                v.push(Item::atom(true, Atom::int(i128::from(c.ret_kind))));
                push_params(&mut v, &c.params);
            }
        }
        Item::list(false, v)
    }

    pub fn encode(&self) -> Vec<u8> {
        wire::encode(&[self.to_item()])
    }

    pub fn decode(bytes: &[u8]) -> Result<Request, NativeError> {
        let items = wire::decode(bytes, Limits::default())?;
        match items.as_slice() {
            [frame] => Request::from_item(frame),
            _ => Err(malformed(format!(
                "a request of {} top-level elements",
                items.len()
            ))),
        }
    }

    pub fn from_item(frame: &Item) -> Result<Request, NativeError> {
        let f = frame
            .as_list()
            .ok_or_else(|| malformed("a request is not a list"))?;
        if int_at(f, 0, "request tag")? != 0 {
            return Err(malformed("not a request"));
        }
        let object = guid_at(f, 1, "object")?;
        let seq = int_at(f, 2, "seq")?;
        let seq = u16::try_from(seq).map_err(|_| malformed(format!("seq {seq}")))?;
        let (flag, i) = match (
            f.get(3).and_then(Item::as_int),
            f.get(4).and_then(Item::as_int),
        ) {
            (Some(0), Some(_)) => (true, 4),
            _ => (false, 3),
        };
        let end = |n: usize| {
            if f.len() == n {
                Ok(())
            } else {
                Err(malformed(format!(
                    "{} extra elements in the request",
                    f.len().saturating_sub(n)
                )))
            }
        };
        let op = match int_at(f, i, "op")? {
            0 => {
                end(i + 1)?;
                Op::Release
            }
            1 => {
                end(i + 2)?;
                Op::Bind {
                    iface: guid_at(f, i + 1, "interface")?,
                }
            }
            4 => {
                let iface = guid_at(f, i + 1, "interface")?;
                let m = int_at(f, i + 2, "method index")?;
                let method =
                    u32::try_from(m).map_err(|_| malformed(format!("method index {m}")))?;
                let (context, ret_kind, params) = call_tail(f.get(i + 3..).unwrap_or_default())?;
                Op::Call(Call {
                    iface,
                    method,
                    context,
                    ret_kind,
                    params,
                })
            }
            v => return Err(malformed(format!("unknown op {v}"))),
        };
        Ok(Request {
            object,
            seq,
            flag,
            op,
        })
    }

    pub fn answer_id(&self) -> u32 {
        let mut s = guid_sum(&self.object).wrapping_add(u32::from(self.seq));
        match &self.op {
            Op::Release => {}
            Op::Bind { iface } => s = s.wrapping_add(1).wrapping_add(guid_sum(iface)),
            Op::Call(c) => {
                s = s
                    .wrapping_add(4)
                    .wrapping_add(guid_sum(&c.iface))
                    .wrapping_add(c.method & 0xFFFF);
            }
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueReply {
    pub ret_kind: u8,
    pub ret: Option<Value>,
    pub params: Vec<Param>,
    pub tail: Vec<Item>,
}

impl ValueReply {
    pub fn param(&self, n: usize) -> Option<&Value> {
        self.params.get(n).and_then(|p| p.value.as_ref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerException {
    pub class: Guid,
    pub body: Vec<Item>,
}

impl ServerException {
    pub fn texts(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack: Vec<&Item> = self.body.iter().rev().collect();
        while let Some(it) = stack.pop() {
            match &it.node {
                Node::List(l) => stack.extend(l.iter().rev()),
                Node::Atom(a) => {
                    if matches!(
                        a.value(),
                        wire::AtomValue::Narrow(_) | wire::AtomValue::Wide(_)
                    ) && let Some(s) = a.as_str()
                        && s.chars().count() > 1
                    {
                        out.push(s);
                    }
                }
                Node::StrayClose => {}
            }
        }
        out
    }

    pub fn message(&self) -> String {
        self.texts()
            .into_iter()
            .next()
            .unwrap_or_else(|| format!("exception {} without a text", self.class))
    }

    pub fn into_error(self) -> NativeError {
        let retry = Guid::parse(EXC_RETRY_CONNECT) == Some(self.class);
        let text = self.message();
        if retry {
            NativeError::Retry(text)
        } else {
            NativeError::Server(text)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Released { id: u32 },
    Bound { id: u32, methods: u32 },
    Value { id: u32, value: ValueReply },
    Exception(ServerException),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub reply: Reply,
    pub after: Vec<Item>,
    pub early_close: Option<usize>,
}

fn id_at(f: &[Item]) -> Result<u32, NativeError> {
    let v = int_at(f, 1, "answer id")?;
    u32::try_from(v).map_err(|_| malformed(format!("answer id {v}")))
}

impl Answer {
    pub fn decode(bytes: &[u8]) -> Result<Answer, NativeError> {
        Answer::decode_with(bytes, Limits::default())
    }

    pub fn decode_with(bytes: &[u8], limits: Limits) -> Result<Answer, NativeError> {
        let mut items = wire::decode(bytes, limits)?;
        let strays: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.node == Node::StrayClose)
            .map(|(i, _)| i)
            .collect();
        let (frame, after, early_close) = match strays.as_slice() {
            [] => {
                if items.is_empty() {
                    return Err(malformed("empty answer"));
                }
                let after = items.split_off(1);
                (items.remove(0), after, None)
            }
            [s] if *s >= 1 => {
                let after = items.split_off(s + 1);
                items.pop();
                let mut rest = items.split_off(1);
                let mut frame = items.remove(0);
                let Node::List(l) = &mut frame.node else {
                    return Err(malformed(
                        "an unbalanced answer that does not start with a list",
                    ));
                };
                let early = l.len();
                l.append(&mut rest);
                (frame, after, Some(early))
            }
            _ => {
                return Err(malformed(format!(
                    "{} unbalanced closes in the answer",
                    strays.len()
                )));
            }
        };
        Ok(Answer {
            reply: Answer::reply(&frame)?,
            after,
            early_close,
        })
    }

    fn reply(frame: &Item) -> Result<Reply, NativeError> {
        let f = frame
            .as_list()
            .ok_or_else(|| malformed("an answer is not a list"))?;
        match int_at(f, 0, "answer tag")? {
            1 => match f.len() {
                2 => Ok(Reply::Released { id: id_at(f)? }),
                3 => {
                    let m = int_at(f, 2, "method count")?;
                    Ok(Reply::Bound {
                        id: id_at(f)?,
                        methods: u32::try_from(m)
                            .map_err(|_| malformed(format!("method count {m}")))?,
                    })
                }
                _ => {
                    let id = id_at(f)?;
                    let ret_kind = ret_kind(int_at(f, 2, "return kind")?)?;
                    let mut i = 3;
                    let ret = if has_ret(ret_kind) {
                        i += 1;
                        Some(Value::from_item(
                            f.get(3).ok_or_else(|| malformed("return value missing"))?,
                        ))
                    } else {
                        None
                    };
                    let (params, used) = params(f.get(i..).unwrap_or_default(), Kind::in_answer)?;
                    Ok(Reply::Value {
                        id,
                        value: ValueReply {
                            ret_kind,
                            ret,
                            params,
                            tail: f.get(i + used..).unwrap_or_default().to_vec(),
                        },
                    })
                }
            },
            2 => Ok(Reply::Exception(ServerException {
                class: guid_at(f, 1, "exception class")?,
                body: f.get(2..).unwrap_or_default().to_vec(),
            })),
            v => Err(malformed(format!("unknown answer tag {v}"))),
        }
    }

    fn frame_items(&self) -> Vec<Item> {
        let id = |id: u32| Item::atom(true, Atom::int(i128::from(id)));
        match &self.reply {
            Reply::Released { id: i } => vec![Item::atom(false, Atom::int(1)), id(*i)],
            Reply::Bound { id: i, methods } => vec![
                Item::atom(false, Atom::int(1)),
                id(*i),
                Item::atom(true, Atom::int(i128::from(*methods))),
            ],
            Reply::Value { id: i, value } => {
                let mut v = vec![
                    Item::atom(false, Atom::int(1)),
                    id(*i),
                    Item::atom(true, Atom::int(i128::from(value.ret_kind))),
                ];
                if let Some(r) = &value.ret {
                    v.push(r.to_item(true));
                }
                push_params(&mut v, &value.params);
                v.extend(value.tail.iter().cloned());
                v
            }
            Reply::Exception(e) => {
                let mut v = vec![
                    Item::atom(false, Atom::int(2)),
                    Item::atom(true, Atom::guid(e.class)),
                ];
                v.extend(e.body.iter().cloned());
                v
            }
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut frame = self.frame_items();
        let mut top = Vec::new();
        match self.early_close {
            Some(n) if n <= frame.len() => {
                let rest = frame.split_off(n);
                top.push(Item::list(false, frame));
                top.extend(rest);
                top.push(Item {
                    comma: false,
                    node: Node::StrayClose,
                });
            }
            _ => top.push(Item::list(false, frame)),
        }
        top.extend(self.after.iter().cloned());
        wire::encode(&top)
    }

    pub fn into_value(self, req: &Request) -> Result<ValueReply, NativeError> {
        match self.reply {
            Reply::Value { id, value } if id == req.answer_id() => Ok(value),
            Reply::Exception(e) => Err(e.into_error()),
            Reply::Value { id, .. } | Reply::Released { id } | Reply::Bound { id, .. } => {
                Err(malformed(format!(
                    "answer {id} does not match the call (expected a value answer {})",
                    req.answer_id()
                )))
            }
        }
    }

    pub fn into_bound(self, req: &Request) -> Result<u32, NativeError> {
        match self.reply {
            Reply::Bound { id, methods } if id == req.answer_id() => Ok(methods),
            Reply::Exception(e) => Err(e.into_error()),
            _ => Err(malformed("not the bind answer of the request")),
        }
    }

    pub fn into_released(self, req: &Request) -> Result<(), NativeError> {
        match self.reply {
            Reply::Released { id } if id == req.answer_id() => Ok(()),
            Reply::Exception(e) => Err(e.into_error()),
            _ => Err(malformed("not the release answer of the request")),
        }
    }
}
