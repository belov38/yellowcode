use brace::binary::{Atom, BinNode, decode_all, encode_all};
use bsl_prim::{BslDate, Number};
use bsl_vm::Value;

pub(super) fn to_bytes(values: &[Value]) -> Result<Vec<u8>, &'static str> {
    let mut items = Vec::with_capacity(values.len().saturating_add(1));
    items.push(atom(Atom::int(
        i128::try_from(values.len()).unwrap_or(i128::MAX),
    )));
    for v in values {
        items.push(BinNode::List(value(v)?));
    }
    Ok(encode_all(&[BinNode::List(items)]))
}

pub(super) fn from_bytes(bytes: &[u8]) -> Option<Vec<Value>> {
    let top = decode_all(bytes).ok()?;
    let [BinNode::List(items)] = top.as_slice() else {
        return None;
    };
    let (count, rest) = items.split_first()?;
    let count = usize::try_from(plain(count)?.as_int()?).ok()?;
    if count != rest.len() {
        return None;
    }
    rest.iter().map(read).collect()
}

pub(super) fn from_container(bytes: &[u8]) -> Option<Vec<Value>> {
    let c = v8cont::Container::open(bytes).ok()?;
    let data = c.read_data(c.find("$Stream$")?).ok()?;
    let text = std::str::from_utf8(&data).ok()?;
    let node = brace::parse(
        text.trim_start_matches('\u{feff}')
            .trim_end_matches('\0')
            .trim(),
    )
    .ok()?;
    match node.as_list()? {
        [count] if count.text() == Some("0") => Some(Vec::new()),
        _ => None,
    }
}

fn atom(a: Atom) -> BinNode {
    BinNode::Atom(a)
}

fn plain(item: &BinNode) -> Option<&Atom> {
    match item {
        BinNode::Atom(atom) => Some(atom),
        BinNode::List(_) => None,
    }
}

fn value(v: &Value) -> Result<Vec<BinNode>, &'static str> {
    Ok(match v {
        Value::Undefined => vec![atom(Atom::str("U"))],
        Value::Null => vec![atom(Atom::str("L"))],
        Value::Bool(b) => vec![atom(Atom::str("B")), atom(Atom::int(i128::from(*b)))],
        Value::Number(n) => vec![
            atom(Atom::str("N")),
            atom(Atom::numeric_text(&n.to_string()).ok_or("Число")?),
        ],
        Value::String(s) => vec![atom(Atom::str("S")), atom(Atom::str(&s.to_string_lossy()))],
        Value::Date(d) => vec![atom(Atom::str("D")), atom(Atom::int(i128::from(d.ticks())))],
        Value::Object(_) => return Err("объект"),
        _ => return Err("значение"),
    })
}

fn read(item: &BinNode) -> Option<Value> {
    let BinNode::List(parts) = item else {
        return None;
    };
    let atoms: Vec<&Atom> = parts.iter().map(plain).collect::<Option<_>>()?;
    let (kind, rest) = atoms.split_first()?;
    Some(match (kind.as_str()?.as_str(), rest) {
        ("U", []) => Value::Undefined,
        ("L", []) => Value::Null,
        ("B", [b]) => Value::Bool(b.as_int()? != 0),
        ("N", [n]) => Value::Number(Number::parse(&n.as_decimal()?)?),
        ("S", [s]) => Value::from(s.as_str()?.as_str()),
        ("D", [d]) => Value::Date(BslDate::from_ticks(i64::try_from(d.as_int()?).ok()?)?),
        _ => return None,
    })
}
