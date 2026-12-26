pub(crate) mod tags {
    pub(crate) const UNDEFINED: u64 = 10;
    pub(crate) const NULL: u64 = 11;
    pub(crate) const BOOL: u64 = 12;
    pub(crate) const INT: u64 = 13;
    pub(crate) const STR: u64 = 14;
    pub(crate) const DATE: u64 = 15;
    pub(crate) const UUID: u64 = 16;
    pub(crate) const DECIMAL: u64 = 17;
    pub(crate) const REF: u64 = 18;
    pub(crate) const STORAGE: u64 = 19;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    New = 0,
    Changed = 1,
    Deleted = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Std(i64),
    Item([u8; 16]),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Val {
    Bool(bool),
    Int(i64),
    Str(String),
    Date(u64),
    Uuid([u8; 16]),
    Decimal(String),
    Ref { id: [u8; 16], table: u32 },
    EmptyRef { table: u32 },
    Storage(Vec<u8>),
    Undefined,
    Null,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tab {
    pub md: [u8; 16],
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub(crate) struct Header {
    pub version: [u8; 16],
    pub key: Vec<u8>,
    pub user: [u8; 16],
    pub user_name: String,
    pub full_name: String,
    pub utc_ticks: u64,
    pub txn: [u8; 16],
    pub changed_by_extension: bool,
    pub no_tail: bool,
    pub separators: Vec<([u8; 16], Val)>,
}

fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push(u8::try_from(n & 0x7f).unwrap_or(0) | 0x80);
        n >>= 7;
    }
    out.push(u8::try_from(n).unwrap_or(0));
}

fn tag(out: &mut Vec<u8>, field: u64, wire: u64) {
    varint(out, (field << 3) | wire);
}

fn bytes(out: &mut Vec<u8>, field: u64, b: &[u8]) {
    tag(out, field, 2);
    varint(out, b.len() as u64);
    out.extend_from_slice(b);
}

fn number(out: &mut Vec<u8>, field: u64, n: u64) {
    tag(out, field, 0);
    varint(out, n);
}

fn header(h: &Header) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    bytes(&mut out, 1, &h.version);
    bytes(&mut out, 2, &h.key);
    bytes(&mut out, 3, &h.user);
    bytes(&mut out, 4, h.user_name.as_bytes());
    bytes(&mut out, 5, h.full_name.as_bytes());
    number(&mut out, 6, h.utc_ticks);
    bytes(&mut out, 7, &h.txn);
    let mut node = Vec::with_capacity(20);
    bytes(&mut node, 1, &[0; 16]);
    number(&mut node, 2, 0);
    bytes(&mut out, 8, &node);
    for (uuid, v) in &h.separators {
        let mut item = Vec::with_capacity(32);
        bytes(&mut item, 2, uuid);
        item.extend(value(v));
        bytes(&mut out, 10, &item);
    }
    if h.changed_by_extension {
        number(&mut out, 11, 1);
    }
    if !h.no_tail {
        number(&mut out, 14, 0);
    }
    out
}

fn value(v: &Val) -> Vec<u8> {
    let mut out = Vec::new();
    match v {
        Val::Bool(b) => number(&mut out, tags::BOOL, u64::from(*b)),
        Val::Int(n) => number(&mut out, tags::INT, u64::from_ne_bytes(n.to_ne_bytes())),
        Val::Str(s) => bytes(&mut out, tags::STR, s.as_bytes()),
        Val::Date(t) => number(&mut out, tags::DATE, *t),
        Val::Uuid(u) => bytes(&mut out, tags::UUID, u),
        Val::Decimal(s) => bytes(&mut out, tags::DECIMAL, s.as_bytes()),
        Val::Ref { id, table } => {
            let mut r = Vec::with_capacity(24);
            bytes(&mut r, 1, id);
            number(&mut r, 2, u64::from(*table));
            bytes(&mut out, tags::REF, &r);
        }
        Val::EmptyRef { table } => {
            let mut r = Vec::with_capacity(4);
            number(&mut r, 2, u64::from(*table));
            bytes(&mut out, tags::REF, &r);
        }
        Val::Storage(b) => bytes(&mut out, tags::STORAGE, b),
        Val::Undefined => number(&mut out, tags::UNDEFINED, 1),
        Val::Null => number(&mut out, tags::NULL, 1),
    }
    out
}

fn item(f: &Field) -> Vec<u8> {
    let mut item = Vec::with_capacity(18);
    match f {
        Field::Std(n) => number(&mut item, 2, u64::from_ne_bytes(n.to_ne_bytes())),
        Field::Item(u) => bytes(&mut item, 1, u),
    }
    item
}

pub(crate) struct Body<'a> {
    pub fields: &'a [Field],
    pub tabs: &'a [Tab],
    pub values: &'a [Val],
    pub lines: &'a [Vec<Vec<Val>>],
}

pub(crate) fn encode(h: &Header, md: &[u8; 16], change: Change, body: &Body<'_>) -> Vec<u8> {
    let mut out = Vec::with_capacity(256);
    bytes(&mut out, 1, &header(h));
    let mut desc = Vec::with_capacity(18 + body.fields.len() * 20);
    bytes(&mut desc, 1, md);
    if change != Change::Deleted {
        for f in body.fields {
            bytes(&mut desc, 2, &item(f));
        }
        for t in body.tabs {
            let mut tab = Vec::with_capacity(18 + t.fields.len() * 20);
            bytes(&mut tab, 1, &t.md);
            for f in &t.fields {
                bytes(&mut tab, 2, &item(f));
            }
            bytes(&mut desc, 3, &tab);
        }
    }
    bytes(&mut out, 2, &desc);
    number(&mut out, 3, change as u64);
    number(&mut out, 4, 1);
    if change != Change::Deleted {
        for v in body.values {
            bytes(&mut out, 5, &value(v));
        }
        for lines in body.lines {
            let mut tab = Vec::new();
            for line in lines {
                let mut row = Vec::new();
                for v in line {
                    bytes(&mut row, 2, &value(v));
                }
                bytes(&mut tab, 1, &row);
            }
            bytes(&mut out, 6, &tab);
        }
    }
    out
}

pub(crate) enum Wire<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

fn read_varint(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut n = 0u64;
    for shift in (0..64).step_by(7) {
        let c = *b.get(*at)?;
        *at += 1;
        n |= u64::from(c & 0x7f) << shift;
        if c < 0x80 {
            return Some(n);
        }
    }
    None
}

pub(crate) fn fields_of(b: &[u8]) -> Option<Vec<(u64, Wire<'_>)>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let key = read_varint(b, &mut at)?;
        let wire = match key & 7 {
            0 => Wire::Varint(read_varint(b, &mut at)?),
            2 => {
                let n = usize::try_from(read_varint(b, &mut at)?).ok()?;
                let end = at.checked_add(n)?;
                let v = b.get(at..end)?;
                at = end;
                Wire::Bytes(v)
            }
            _ => return None,
        };
        out.push((key >> 3, wire));
    }
    Some(out)
}

fn header_and_rest(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut at = 0;
    if read_varint(b, &mut at)? != 0x0a {
        return None;
    }
    let n = usize::try_from(read_varint(b, &mut at)?).ok()?;
    let end = at.checked_add(n)?;
    Some((b.get(at..end)?, b.get(end..)?))
}

#[derive(Debug)]
pub(crate) struct Queued<'a> {
    pub version: [u8; 16],
    pub user: [u8; 16],
    pub utc_ticks: u64,
    pub txn: [u8; 16],
    pub change: Change,
    pub tail: &'a [u8],
}

struct Parts<'a> {
    desc: &'a [u8],
    change: Change,
    values: Vec<&'a [u8]>,
    lines: Vec<&'a [u8]>,
}

fn change_of(n: u64) -> Option<Change> {
    match n {
        0 => Some(Change::New),
        1 => Some(Change::Changed),
        2 => Some(Change::Deleted),
        _ => None,
    }
}

fn parts(tail: &[u8]) -> Result<Parts<'_>, &'static str> {
    let fields = fields_of(tail).ok_or("содержимое версии не разобрано")?;
    let mut it = fields.into_iter().peekable();
    let desc = match it.next() {
        Some((2, Wire::Bytes(d))) => d,
        _ => return Err("содержимое версии без описания"),
    };
    let change = match it.peek() {
        Some((3, Wire::Varint(n))) => {
            let c = change_of(*n).ok_or("вид изменения строки очереди")?;
            it.next();
            c
        }
        _ => Change::New,
    };
    if !matches!(it.next(), Some((4, Wire::Varint(1)))) {
        return Err("поле 4 содержимого версии");
    }
    let mut values = Vec::new();
    while let Some((5, Wire::Bytes(v))) = it.peek() {
        values.push(*v);
        it.next();
    }
    let mut lines = Vec::new();
    while let Some((6, Wire::Bytes(v))) = it.peek() {
        lines.push(*v);
        it.next();
    }
    if it.next().is_some() {
        return Err("поле содержимого версии");
    }
    Ok(Parts {
        desc,
        change,
        values,
        lines,
    })
}

pub(crate) fn queued(content: &[u8]) -> Result<Queued<'_>, &'static str> {
    let Some((h, tail)) = header_and_rest(content) else {
        return Err("строка очереди без заголовка");
    };
    let (mut version, mut user, mut ticks, mut txn) = (None, None, None, None);
    let mut node = None;
    let mut tail_of_header = None;
    for (k, w) in fields_of(h).ok_or("заголовок строки очереди не разобран")?
    {
        match (k, w) {
            (1, Wire::Bytes(b)) if version.is_none() => {
                version = Some(<[u8; 16]>::try_from(b).ok())
            }
            (2, Wire::Bytes(_)) => {}
            (3, Wire::Bytes(b)) if user.is_none() => user = Some(<[u8; 16]>::try_from(b).ok()),
            (4 | 5, Wire::Bytes([])) => {}
            (4 | 5, Wire::Bytes(_)) => return Err("имя пользователя в строке очереди"),
            (6, Wire::Varint(t)) if ticks.is_none() => ticks = Some(t),
            (7, Wire::Bytes(b)) if txn.is_none() => txn = Some(<[u8; 16]>::try_from(b).ok()),
            (8, Wire::Bytes(b)) if node.is_none() => node = Some(b),
            (10, _) => return Err("строка очереди разделённого объекта"),
            (11, _) => return Err("строка очереди объекта, изменённого расширением"),
            (14, Wire::Varint(0)) if tail_of_header.is_none() => tail_of_header = Some(()),
            _ => return Err("поле заголовка строки очереди"),
        }
    }
    let mut empty_node = Vec::with_capacity(20);
    bytes(&mut empty_node, 1, &[0; 16]);
    number(&mut empty_node, 2, 0);
    if node != Some(empty_node.as_slice()) {
        return Err("узел в строке очереди");
    }
    let change = parts(tail)?.change;
    let tail_of_header = tail_of_header.or((change == Change::Deleted).then_some(()));
    let (Some(Some(version)), Some(Some(user)), Some(utc_ticks), Some(Some(txn)), Some(())) =
        (version, user, ticks, txn, tail_of_header)
    else {
        return Err("заголовок строки очереди неполон");
    };
    Ok(Queued {
        version,
        user,
        utc_ticks,
        txn,
        change,
        tail,
    })
}

pub(crate) fn delta(before: &[u8], after: &[u8]) -> Result<Vec<u8>, &'static str> {
    let (b, a) = (parts(before)?, parts(after)?);
    if b.change == Change::Deleted {
        return Err("изменение после удаления");
    }
    if b.desc != a.desc {
        return Err("описание версии изменилось");
    }
    if b.lines != a.lines {
        return Err("изменение строк табличной части");
    }
    let mut items = Vec::new();
    let mut tabs = false;
    for (k, w) in fields_of(a.desc).ok_or("описание версии не разобрано")?
    {
        match (k, w) {
            (1, Wire::Bytes(_)) => {}
            (2, Wire::Bytes(item)) => items.push(item),
            (3, Wire::Bytes(_)) => tabs = true,
            _ => return Err("поле описания версии"),
        }
    }
    if items.len() != a.values.len() || items.len() != b.values.len() {
        return Err("значения версии не по описанию");
    }
    let changed: Vec<usize> = (0..items.len())
        .filter(|&i| b.values.get(i) != a.values.get(i))
        .collect();
    let mut out = Vec::new();
    if !changed.is_empty() || tabs {
        let mut desc = Vec::new();
        for &i in &changed {
            if let Some(item) = items.get(i) {
                bytes(&mut desc, 2, item);
            }
        }
        bytes(&mut out, 2, &desc);
    }
    number(&mut out, 4, 2);
    for &i in &changed {
        if let Some(v) = a.values.get(i) {
            bytes(&mut out, 5, v);
        }
    }
    Ok(out)
}

fn described_item(item: &[u8]) -> Option<Field> {
    let mut field = None;
    for (k, v) in fields_of(item)? {
        match (k, v) {
            (1, Wire::Bytes(u)) if field.is_none() => field = Some(Field::Item(u.try_into().ok()?)),
            (2, Wire::Varint(x)) if field.is_none() => {
                field = Some(Field::Std(i64::from_ne_bytes(x.to_ne_bytes())));
            }
            _ => {}
        }
    }
    field
}

pub(crate) fn described(content: &[u8]) -> Option<(Vec<Field>, Vec<Tab>)> {
    let mut fields = Vec::new();
    let mut tabs = Vec::new();
    for (n, w) in fields_of(content)? {
        match (n, w) {
            (2, Wire::Bytes(item)) => fields.push(described_item(item)?),
            (3, Wire::Bytes(tab)) => {
                let mut md = None;
                let mut columns = Vec::new();
                for (k, v) in fields_of(tab)? {
                    match (k, v) {
                        (1, Wire::Bytes(u)) if md.is_none() => md = Some(u.try_into().ok()?),
                        (2, Wire::Bytes(item)) => columns.push(described_item(item)?),
                        _ => {}
                    }
                }
                tabs.push(Tab {
                    md: md?,
                    fields: columns,
                });
            }
            _ => {}
        }
    }
    Some((fields, tabs))
}
