use brace::Guid;

use super::wire::{Atom, Item, Node, T_BSTR8, T_BSTR16};
use super::{T_BINARY, T_FILE, T_FILESTAT, T_GUIDREF, T_NUMBER, T_OBJREF, guid};

pub const FILE_CHUNK: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Number {
    Int(i128),
    Decimal(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileValue {
    pub fields: [i128; 4],
    pub chunks: Option<Vec<Vec<u8>>>,
}

impl FileValue {
    pub fn request(id: u64) -> FileValue {
        FileValue {
            fields: [0, i128::from(id), 0, 0],
            chunks: None,
        }
    }

    pub fn with_data(fields: [i128; 4], data: &[u8]) -> FileValue {
        FileValue {
            fields,
            chunks: Some(data.chunks(FILE_CHUNK).map(<[u8]>::to_vec).collect()),
        }
    }

    pub fn data(&self) -> Vec<u8> {
        self.chunks.iter().flatten().flatten().copied().collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    pub name: String,
    pub created: u64,
    pub modified: u64,
    pub size: u64,
    pub attributes: i128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Undefined,
    Bool(bool),
    Str(String),
    Number(Number),
    ObjectRef(Guid),
    GuidRef(Guid),
    Binary(Vec<u8>),
    File(FileValue),
    FileStat(Vec<FileStat>),
    Typed { ty: Guid, rest: Vec<Item> },
    Raw(Item),
}

fn node_atom(a: Atom) -> Node {
    Node::Atom(a)
}

fn int(v: i128) -> Node {
    node_atom(Atom::int(v))
}

fn mark(c: &str) -> Node {
    node_atom(Atom::str(c))
}

fn list(comma: bool, nodes: Vec<Node>) -> Item {
    Item::list(comma, super::wire::seq(nodes))
}

fn typed_item(comma: bool, ty: &str, rest: Vec<Item>) -> Item {
    let mut items = super::wire::seq([mark("#"), node_atom(Atom::guid(guid(ty)))]);
    items.extend(rest);
    Item::list(comma, items)
}

fn rest(nodes: Vec<Node>) -> Vec<Item> {
    nodes
        .into_iter()
        .map(|node| Item { comma: true, node })
        .collect()
}

impl Value {
    pub fn str(s: &str) -> Value {
        Value::Str(s.to_string())
    }

    pub fn number(n: i128) -> Value {
        Value::Number(Number::Int(n))
    }

    pub fn to_item(&self, comma: bool) -> Item {
        match self {
            Value::Undefined => list(comma, vec![mark("U")]),
            Value::Bool(b) => list(comma, vec![mark("B"), node_atom(Atom::bool(*b))]),
            Value::Str(s) => list(comma, vec![mark("S"), node_atom(Atom::str(s))]),
            Value::Number(Number::Int(n)) => typed_item(comma, T_NUMBER, rest(vec![int(*n)])),
            Value::Number(Number::Decimal(t)) => typed_item(
                comma,
                T_NUMBER,
                rest(vec![node_atom(Atom::numeric_text(t))]),
            ),
            Value::ObjectRef(g) => typed_item(
                comma,
                T_OBJREF,
                vec![list(true, vec![node_atom(Atom::guid(*g))])],
            ),
            Value::GuidRef(g) => typed_item(
                comma,
                T_GUIDREF,
                vec![list(true, vec![int(1), node_atom(Atom::guid(*g))])],
            ),
            Value::Binary(b) if b.is_empty() => typed_item(comma, T_BINARY, rest(vec![int(0)])),
            Value::Binary(b) => {
                let len = i128::try_from(b.len()).unwrap_or(i128::MAX);
                let mut r = rest(vec![int(len)]);
                r.push(list(true, vec![int(0), node_atom(Atom::bytes(b))]));
                typed_item(comma, T_BINARY, r)
            }
            Value::File(f) => {
                let mut r = rest(f.fields.iter().map(|&v| int(v)).collect());
                if let Some(chunks) = &f.chunks {
                    r.push(Item::list(true, chunk_items(chunks)));
                }
                typed_item(comma, T_FILE, r)
            }
            Value::FileStat(entries) => {
                let mut r = vec![int(entries.len() as i128)];
                for e in entries {
                    r.extend([
                        node_atom(Atom::str(&e.name)),
                        int(i128::from(e.created)),
                        int(i128::from(e.modified)),
                        int(i128::from(e.size)),
                        int(e.attributes),
                    ]);
                }
                typed_item(comma, T_FILESTAT, rest(r))
            }
            Value::Typed { ty, rest } => {
                let mut items = super::wire::seq([mark("#"), node_atom(Atom::guid(*ty))]);
                items.extend(rest.iter().cloned());
                Item::list(comma, items)
            }
            Value::Raw(item) => Item {
                comma,
                node: item.node.clone(),
            },
        }
    }

    pub fn from_item(item: &Item) -> Value {
        let candidate = Value::parse(item);
        match candidate {
            Some(v) if v.to_item(item.comma) == *item => v,
            _ => Value::fallback(item),
        }
    }

    fn fallback(item: &Item) -> Value {
        if let Some(l) = item.as_list()
            && let [head, ty, rest @ ..] = l
            && head.as_atom().and_then(Atom::as_str).as_deref() == Some("#")
            && let Some(g) = ty.as_atom().and_then(Atom::as_guid)
        {
            let v = Value::Typed {
                ty: g,
                rest: rest.to_vec(),
            };
            if v.to_item(item.comma) == *item {
                return v;
            }
        }
        Value::Raw(item.clone())
    }

    fn parse(item: &Item) -> Option<Value> {
        let l = item.as_list()?;
        let head = l.first()?.as_atom()?;
        if head.tag() != super::wire::T_U8 {
            return None;
        }
        let atom = |i: usize| l.get(i).and_then(Item::as_atom);
        Some(match (head.as_str()?.as_str(), l.len()) {
            ("U", 1) => Value::Undefined,
            ("B", 2) => Value::Bool(match atom(1)?.as_int()? {
                0 => false,
                1 => true,
                _ => return None,
            }),
            ("S", 2) => Value::Str(atom(1)?.as_str()?),
            ("#", _) => {
                let ty = atom(1)?.as_guid()?;
                Value::parse_typed(ty, l.get(2..)?)?
            }
            _ => return None,
        })
    }

    fn parse_typed(ty: Guid, r: &[Item]) -> Option<Value> {
        let is = |t: &str| ty == guid(t);
        let a = |i: usize| r.get(i).and_then(Item::as_atom);
        let inner = |i: usize| r.get(i).and_then(Item::as_list);
        if is(T_NUMBER) && r.len() == 1 {
            let x = a(0)?;
            return Some(Value::Number(match x.as_numeric_text() {
                Some(t) => Number::Decimal(t),
                None => Number::Int(x.as_int()?),
            }));
        }
        if is(T_OBJREF) && r.len() == 1 {
            return match inner(0)? {
                [g] => Some(Value::ObjectRef(g.as_atom()?.as_guid()?)),
                _ => None,
            };
        }
        if is(T_GUIDREF) && r.len() == 1 {
            return match inner(0)? {
                [one, g] if one.as_int() == Some(1) => {
                    Some(Value::GuidRef(g.as_atom()?.as_guid()?))
                }
                _ => None,
            };
        }
        if is(T_BINARY) {
            return match r.len() {
                1 if a(0)?.as_int() == Some(0) => Some(Value::Binary(Vec::new())),
                2 => match inner(1)? {
                    [zero, data] if zero.as_int() == Some(0) => {
                        Some(Value::Binary(data.as_atom()?.as_bytes()?.into_owned()))
                    }
                    _ => None,
                },
                _ => None,
            };
        }
        if is(T_FILE) && (r.len() == 4 || r.len() == 5) {
            let mut fields = [0i128; 4];
            for (i, f) in fields.iter_mut().enumerate() {
                *f = a(i)?.as_int()?;
            }
            let chunks = match r.len() {
                5 => Some(
                    inner(4)?
                        .iter()
                        .map(|c| {
                            c.as_atom()
                                .and_then(Atom::as_bytes)
                                .map(std::borrow::Cow::into_owned)
                        })
                        .collect::<Option<Vec<_>>>()?,
                ),
                _ => None,
            };
            return Some(Value::File(FileValue { fields, chunks }));
        }
        if is(T_FILESTAT) {
            let n = usize::try_from(a(0)?.as_int()?).ok()?;
            if n.checked_mul(5).and_then(|x| x.checked_add(1)) != Some(r.len()) {
                return None;
            }
            let u = |i: usize| {
                a(i).and_then(Atom::as_int)
                    .and_then(|v| u64::try_from(v).ok())
            };
            let entries = (0..n)
                .map(|k| {
                    let b = 1 + 5 * k;
                    Some(FileStat {
                        name: a(b)?.as_str()?,
                        created: u(b + 1)?,
                        modified: u(b + 2)?,
                        size: u(b + 3)?,
                        attributes: a(b + 4)?.as_int()?,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            return Some(Value::FileStat(entries));
        }
        None
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i128> {
        match self {
            Value::Number(Number::Int(n)) => Some(*n),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<Guid> {
        match self {
            Value::ObjectRef(g) => Some(*g),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

fn chunk_items(chunks: &[Vec<u8>]) -> Vec<Item> {
    chunks
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let preferred = if i == 0 && c.len() < 0x100 {
                T_BSTR8
            } else {
                T_BSTR16
            };
            let atom = Atom::narrow_with_tag(preferred, c).unwrap_or_else(|| Atom::bytes(c));
            Item::atom(false, atom)
        })
        .collect()
}
