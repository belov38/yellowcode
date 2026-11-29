use std::borrow::Cow;
use std::io::{self, Read, Write};

use brace::Guid;

use crate::native::NativeError;

pub const F_CLOSE: u8 = 0x20;
pub const F_COMMA: u8 = 0x80;
pub const F_OPEN: u8 = 0x40;
pub const CODE_MASK: u8 = 0x1F;

pub const T_DIGIT0: u8 = 0x01;
const T_DIGIT9: u8 = 0x0A;
pub const T_U8: u8 = 0x0B;
const T_NEG_U8: u8 = 0x0C;
pub const T_U16: u8 = 0x0D;
const T_NEG_U16: u8 = 0x0E;
const T_U32: u8 = 0x0F;
const T_NEG_U32: u8 = 0x10;
const T_U64: u8 = 0x11;
const T_NEG_U64: u8 = 0x12;
const T_F32: u8 = 0x13;
const T_F64: u8 = 0x14;
const T_GUID: u8 = 0x15;
const T_NUMERIC: u8 = 0x16;
const T_WSTR8: u8 = 0x17;
const T_WSTR64: u8 = 0x19;
pub const T_BSTR8: u8 = 0x1A;
pub const T_BSTR16: u8 = 0x1B;
const T_BSTR64: u8 = 0x1C;

fn codec(offset: u64, what: impl Into<String>) -> NativeError {
    NativeError::Codec {
        offset,
        what: what.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtomValue {
    Int(i128),
    F32(u32),
    F64(u64),
    Guid(Guid),
    Numeric(Box<Atom>),
    Wide(Vec<u16>),
    Narrow(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Atom {
    tag: u8,
    value: AtomValue,
}

fn class_of(len: usize) -> u8 {
    match len {
        0..0x100 => 0,
        0x100..0x1_0000 => 1,
        _ => 2,
    }
}

fn fits_class(len: usize, class: u8) -> bool {
    match class {
        0 => len < 0x100,
        1 => len < 0x1_0000,
        _ => true,
    }
}

impl Atom {
    pub fn tag(&self) -> u8 {
        self.tag
    }

    pub fn value(&self) -> &AtomValue {
        &self.value
    }

    pub fn int(v: i128) -> Atom {
        let Ok(m) = u64::try_from(v.unsigned_abs()) else {
            return Atom::numeric_unchecked(v.to_string().into_bytes());
        };
        let tag = match (v < 0, m) {
            (false, 0..10) => T_DIGIT0.saturating_add(u8::try_from(m).unwrap_or(0)),
            (false, 10..0x100) => T_U8,
            (false, 0x100..0x1_0000) => T_U16,
            (false, 0x1_0000..0x1_0000_0000) => T_U32,
            (false, _) => T_U64,
            (true, 0..0x100) => T_NEG_U8,
            (true, 0x100..0x1_0000) => T_NEG_U16,
            (true, 0x1_0000..0x1_0000_0000) => T_NEG_U32,
            (true, _) => T_NEG_U64,
        };
        Atom {
            tag,
            value: AtomValue::Int(v),
        }
    }

    pub fn bool(v: bool) -> Atom {
        Atom::int(i128::from(v))
    }

    pub fn int_tagged(tag: u8, v: i128) -> Option<Atom> {
        let a = Atom {
            tag,
            value: AtomValue::Int(v),
        };
        a.is_valid().then_some(a)
    }

    pub fn str(s: &str) -> Atom {
        match s.chars().map(|c| u8::try_from(c).ok()).collect() {
            Some(latin1) => Atom::bytes_vec(latin1),
            None => Atom::wide(s.encode_utf16().collect()),
        }
    }

    pub fn bytes(b: &[u8]) -> Atom {
        Atom::bytes_vec(b.to_vec())
    }

    fn bytes_vec(b: Vec<u8>) -> Atom {
        match b.as_slice() {
            [] => Atom::int(0),
            [one] => Atom {
                tag: T_U8,
                value: AtomValue::Int(i128::from(*one)),
            },
            _ => Atom::narrow_tagged(T_BSTR8.saturating_add(class_of(b.len())), b),
        }
    }

    fn narrow_tagged(tag: u8, b: Vec<u8>) -> Atom {
        Atom {
            tag,
            value: AtomValue::Narrow(b),
        }
    }

    pub fn narrow_with_tag(tag: u8, b: &[u8]) -> Option<Atom> {
        let a = Atom::narrow_tagged(tag, b.to_vec());
        a.is_valid().then_some(a)
    }

    fn wide(u: Vec<u16>) -> Atom {
        Atom {
            tag: T_WSTR8.saturating_add(class_of(u.len())),
            value: AtomValue::Wide(u),
        }
    }

    fn numeric_unchecked(text: Vec<u8>) -> Atom {
        Atom {
            tag: T_NUMERIC,
            value: AtomValue::Numeric(Box::new(Atom::bytes_vec(text))),
        }
    }

    pub fn guid(g: Guid) -> Atom {
        if g.is_nil() {
            Atom::int(0)
        } else {
            Atom {
                tag: T_GUID,
                value: AtomValue::Guid(g),
            }
        }
    }

    fn is_valid(&self) -> bool {
        match (&self.value, self.tag) {
            (AtomValue::Int(v), T_DIGIT0..=T_DIGIT9) => *v == i128::from(self.tag - T_DIGIT0),
            (AtomValue::Int(v), T_U8) => (0..=0xFF).contains(v),
            (AtomValue::Int(v), T_U16) => (0..=0xFFFF).contains(v),
            (AtomValue::Int(v), T_U32) => (0..=0xFFFF_FFFF).contains(v),
            (AtomValue::Int(v), T_U64) => (0..=i128::from(u64::MAX)).contains(v),
            (AtomValue::Int(v), T_NEG_U8) => (-0xFF..=0).contains(v),
            (AtomValue::Int(v), T_NEG_U16) => (-0xFFFF..=0).contains(v),
            (AtomValue::Int(v), T_NEG_U32) => (-0xFFFF_FFFF..=0).contains(v),
            (AtomValue::Int(v), T_NEG_U64) => (-i128::from(u64::MAX)..=0).contains(v),
            (AtomValue::Narrow(b), T_BSTR8..=T_BSTR64) => fits_class(b.len(), self.tag - T_BSTR8),
            _ => false,
        }
    }

    pub fn as_int(&self) -> Option<i128> {
        match self.value {
            AtomValue::Int(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<String> {
        match (&self.value, self.tag) {
            (AtomValue::Int(0), T_DIGIT0) => Some(String::new()),
            (AtomValue::Int(v), T_U8) => u8::try_from(*v).ok().map(|b| char::from(b).to_string()),
            (AtomValue::Narrow(b), _) => Some(b.iter().map(|&c| char::from(c)).collect()),
            (AtomValue::Wide(u), _) => Some(String::from_utf16_lossy(u)),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<Cow<'_, [u8]>> {
        match (&self.value, self.tag) {
            (AtomValue::Int(0), T_DIGIT0) => Some(Cow::Borrowed(&[])),
            (AtomValue::Int(v), T_U8) => u8::try_from(*v).ok().map(|b| Cow::Owned(vec![b])),
            (AtomValue::Narrow(b), _) => Some(Cow::Borrowed(b)),
            _ => None,
        }
    }

    pub fn numeric_text(t: &str) -> Atom {
        Atom::numeric_unchecked(t.as_bytes().to_vec())
    }

    pub fn as_guid(&self) -> Option<Guid> {
        match (&self.value, self.tag) {
            (AtomValue::Int(0), T_DIGIT0) => Some(Guid::NIL),
            (AtomValue::Guid(g), _) => Some(*g),
            _ => None,
        }
    }

    pub fn as_numeric_text(&self) -> Option<String> {
        match &self.value {
            AtomValue::Numeric(inner) => inner.as_str(),
            _ => None,
        }
    }

    fn encode_into(&self, first: u8, out: &mut Vec<u8>) {
        out.push(first | self.tag);
        match &self.value {
            AtomValue::Int(v) => {
                let m = v.unsigned_abs();
                let le = m.to_le_bytes();
                let width = match self.tag {
                    T_U8 | T_NEG_U8 => 1,
                    T_U16 | T_NEG_U16 => 2,
                    T_U32 | T_NEG_U32 => 4,
                    T_U64 | T_NEG_U64 => 8,
                    _ => 0,
                };
                out.extend_from_slice(le.get(..width).unwrap_or_default());
            }
            AtomValue::F32(bits) => out.extend_from_slice(&bits.to_le_bytes()),
            AtomValue::F64(bits) => out.extend_from_slice(&bits.to_le_bytes()),
            AtomValue::Guid(g) => out.extend_from_slice(&g.to_bytes_le()),
            AtomValue::Numeric(inner) => inner.encode_into(0, out),
            AtomValue::Wide(u) => {
                push_len(out, u.len(), self.tag - T_WSTR8);
                for unit in u {
                    out.extend_from_slice(&unit.to_le_bytes());
                }
            }
            AtomValue::Narrow(b) => {
                push_len(out, b.len(), self.tag - T_BSTR8);
                out.extend_from_slice(b);
            }
        }
    }
}

fn push_len(out: &mut Vec<u8>, len: usize, class: u8) {
    let le = (len as u64).to_le_bytes();
    let width = match class {
        0 => 1,
        1 => 2,
        _ => 8,
    };
    out.extend_from_slice(le.get(..width).unwrap_or_default());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub atom_bytes: u64,
    pub retained_bytes: u64,
    pub nodes: u64,
    pub depth: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            atom_bytes: 128 * 1024 * 1024,
            retained_bytes: 160 * 1024 * 1024,
            nodes: 1 << 20,
            depth: 64,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Open { comma: bool },
    Close,
    Atom { comma: bool, atom: Atom },
    Narrow { comma: bool, tag: u8, len: u64 },
}

const BUF: usize = 16 * 1024;

pub struct Lexer<R> {
    src: R,
    buf: Vec<u8>,
    pos: usize,
    end: usize,
    offset: u64,
    pend: u8,
    tag_off: u64,
    comma: bool,
    depth: usize,
    strays: u64,
    payload_left: u64,
    limits: Limits,
}

impl<R: Read> Lexer<R> {
    pub fn new(src: R, limits: Limits) -> Lexer<R> {
        Lexer {
            src,
            buf: vec![0; BUF],
            pos: 0,
            end: 0,
            offset: 0,
            pend: 0,
            tag_off: 0,
            comma: false,
            depth: 0,
            strays: 0,
            payload_left: 0,
            limits,
        }
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn strays(&self) -> u64 {
        self.strays
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    fn fill(&mut self) -> Result<bool, NativeError> {
        if self.pos < self.end {
            return Ok(true);
        }
        loop {
            match self.src.read(&mut self.buf) {
                Ok(0) => return Ok(false),
                Ok(n) => {
                    self.pos = 0;
                    self.end = n.min(self.buf.len());
                    return Ok(true);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(NativeError::Io(e)),
            }
        }
    }

    fn byte(&mut self) -> Result<Option<u8>, NativeError> {
        if !self.fill()? {
            return Ok(None);
        }
        let b = self.buf.get(self.pos).copied();
        self.pos += 1;
        self.offset += 1;
        Ok(b)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], NativeError> {
        let mut out = [0u8; N];
        for slot in &mut out {
            *slot = self.byte()?.ok_or_else(|| self.eof())?;
        }
        Ok(out)
    }

    fn payload(
        &mut self,
        mut n: u64,
        mut sink: impl FnMut(&[u8]) -> Result<(), NativeError>,
    ) -> Result<(), NativeError> {
        while n > 0 {
            if !self.fill()? {
                return Err(self.eof());
            }
            let avail = self.end - self.pos;
            let k = usize::try_from(n).map_or(avail, |n| n.min(avail));
            sink(self.buf.get(self.pos..self.pos + k).unwrap_or_default())?;
            self.pos += k;
            self.offset += k as u64;
            n -= k as u64;
        }
        Ok(())
    }

    fn eof(&self) -> NativeError {
        codec(self.offset, "unexpected end of stream")
    }

    fn check_atom_len(&self, bytes: u64) -> Result<(), NativeError> {
        if bytes > self.limits.atom_bytes {
            return Err(codec(
                self.tag_off,
                format!("atom of {bytes} bytes exceeds {}", self.limits.atom_bytes),
            ));
        }
        Ok(())
    }

    pub fn next_token(&mut self) -> Result<Option<Token>, NativeError> {
        match self.next_raw()? {
            Some(Token::Narrow { comma, tag, len }) => {
                let bytes = self.take_payload(len)?;
                Ok(Some(Token::Atom {
                    comma,
                    atom: Atom::narrow_tagged(tag, bytes),
                }))
            }
            t => Ok(t),
        }
    }

    pub fn next_raw(&mut self) -> Result<Option<Token>, NativeError> {
        if self.payload_left > 0 {
            return Err(codec(
                self.offset,
                "the payload of a narrow string was not read",
            ));
        }
        loop {
            if self.pend == 0 {
                let at = self.offset;
                let Some(b) = self.byte()? else {
                    return if self.depth > 0 {
                        Err(codec(
                            self.offset,
                            format!("end of stream in {} open list(s)", self.depth),
                        ))
                    } else if self.comma {
                        Err(codec(self.offset, "end of stream after a comma"))
                    } else {
                        Ok(None)
                    };
                };
                self.pend = b;
                self.tag_off = at;
            }
            let t = self.pend;
            if t & F_CLOSE != 0 {
                self.pend = t & !F_CLOSE;
                if self.comma {
                    return Err(codec(self.tag_off, "a comma before a close"));
                }
                match self.depth.checked_sub(1) {
                    Some(d) => self.depth = d,
                    None => self.strays += 1,
                }
                return Ok(Some(Token::Close));
            }
            if t & F_COMMA != 0 {
                self.comma = true;
            }
            if t & F_OPEN != 0 {
                self.pend = t & !(F_OPEN | F_COMMA);
                if self.depth >= self.limits.depth {
                    return Err(codec(
                        self.tag_off,
                        format!("lists nested deeper than {}", self.limits.depth),
                    ));
                }
                self.depth += 1;
                let comma = std::mem::take(&mut self.comma);
                return Ok(Some(Token::Open { comma }));
            }
            let code = t & CODE_MASK;
            self.pend = 0;
            if code == 0 {
                if t == 0 {
                    return Err(codec(self.tag_off, "an empty byte"));
                }
                continue;
            }
            let comma = std::mem::take(&mut self.comma);
            return self.atom(code, comma).map(Some);
        }
    }

    fn atom(&mut self, tag: u8, comma: bool) -> Result<Token, NativeError> {
        let value = match tag {
            T_DIGIT0..=T_DIGIT9 => AtomValue::Int(i128::from(tag - T_DIGIT0)),
            T_U8 => AtomValue::Int(i128::from(u8::from_le_bytes(self.fixed()?))),
            T_NEG_U8 => AtomValue::Int(-i128::from(u8::from_le_bytes(self.fixed()?))),
            T_U16 => AtomValue::Int(i128::from(u16::from_le_bytes(self.fixed()?))),
            T_NEG_U16 => AtomValue::Int(-i128::from(u16::from_le_bytes(self.fixed()?))),
            T_U32 => AtomValue::Int(i128::from(u32::from_le_bytes(self.fixed()?))),
            T_NEG_U32 => AtomValue::Int(-i128::from(u32::from_le_bytes(self.fixed()?))),
            T_U64 => AtomValue::Int(i128::from(u64::from_le_bytes(self.fixed()?))),
            T_NEG_U64 => AtomValue::Int(-i128::from(u64::from_le_bytes(self.fixed()?))),
            T_F32 => AtomValue::F32(u32::from_le_bytes(self.fixed()?)),
            T_F64 => AtomValue::F64(u64::from_le_bytes(self.fixed()?)),
            T_GUID => AtomValue::Guid(Guid::from_bytes_le(self.fixed()?)),
            T_NUMERIC => {
                let inner_at = self.offset;
                let b = self.byte()?.ok_or_else(|| self.eof())?;
                if !matches!(b, T_DIGIT0 | T_U8 | T_WSTR8..=T_BSTR64) {
                    return Err(codec(inner_at, format!("bad numeric text tag {b:#04x}")));
                }
                let inner = match self.atom(b, false)? {
                    Token::Atom { atom, .. } => atom,
                    Token::Narrow { tag, len, .. } => {
                        Atom::narrow_tagged(tag, self.take_payload(len)?)
                    }
                    _ => return Err(codec(inner_at, "bad numeric text")),
                };
                AtomValue::Numeric(Box::new(inner))
            }
            T_WSTR8..=T_WSTR64 => {
                let units = self.length(tag - T_WSTR8)?;
                self.check_atom_len(units.saturating_mul(2))?;
                let mut u = Vec::new();
                let mut odd: Option<u8> = None;
                self.payload(units.saturating_mul(2), |piece| {
                    for &b in piece {
                        match odd.take() {
                            None => odd = Some(b),
                            Some(lo) => u.push(u16::from_le_bytes([lo, b])),
                        }
                    }
                    Ok(())
                })?;
                AtomValue::Wide(u)
            }
            T_BSTR8..=T_BSTR64 => {
                let len = self.length(tag - T_BSTR8)?;
                self.check_atom_len(len)?;
                self.payload_left = len;
                return Ok(Token::Narrow { comma, tag, len });
            }
            _ => return Err(codec(self.tag_off, format!("unknown code {tag:#04x}"))),
        };
        Ok(Token::Atom {
            comma,
            atom: Atom { tag, value },
        })
    }

    fn length(&mut self, class: u8) -> Result<u64, NativeError> {
        Ok(match class {
            0 => u64::from(u8::from_le_bytes(self.fixed()?)),
            1 => u64::from(u16::from_le_bytes(self.fixed()?)),
            _ => u64::from_le_bytes(self.fixed()?),
        })
    }

    pub fn take_payload(&mut self, len: u64) -> Result<Vec<u8>, NativeError> {
        if len != self.payload_left {
            return Err(codec(
                self.offset,
                "payload length does not match the narrow string",
            ));
        }
        self.payload_left = 0;
        let mut out = Vec::new();
        self.payload(len, |piece| {
            out.extend_from_slice(piece);
            Ok(())
        })?;
        Ok(out)
    }

    pub fn copy_payload(&mut self, sink: &mut (impl Write + ?Sized)) -> Result<u64, NativeError> {
        let len = std::mem::take(&mut self.payload_left);
        self.payload(len, |piece| sink.write_all(piece).map_err(NativeError::Io))?;
        Ok(len)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub comma: bool,
    pub node: Node,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Atom(Atom),
    List(Vec<Item>),
    StrayClose,
}

impl Item {
    pub fn atom(comma: bool, atom: Atom) -> Item {
        Item {
            comma,
            node: Node::Atom(atom),
        }
    }

    pub fn list(comma: bool, items: Vec<Item>) -> Item {
        Item {
            comma,
            node: Node::List(items),
        }
    }

    pub fn as_atom(&self) -> Option<&Atom> {
        match &self.node {
            Node::Atom(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Item]> {
        match &self.node {
            Node::List(l) => Some(l),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i128> {
        self.as_atom().and_then(Atom::as_int)
    }
}

pub fn seq(atoms: impl IntoIterator<Item = Node>) -> Vec<Item> {
    atoms
        .into_iter()
        .enumerate()
        .map(|(i, node)| Item { comma: i > 0, node })
        .collect()
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Budget {
    pub nodes: u64,
    pub bytes: u64,
}

impl Budget {
    pub fn charge(
        &mut self,
        limits: &Limits,
        atom: Option<&Atom>,
        at: u64,
    ) -> Result<(), NativeError> {
        self.nodes += 1;
        if self.nodes > limits.nodes {
            return Err(codec(at, format!("more than {} elements", limits.nodes)));
        }
        let bytes = match atom.map(Atom::value) {
            Some(AtomValue::Narrow(b)) => b.len() as u64,
            Some(AtomValue::Wide(u)) => 2 * u.len() as u64,
            _ => 0,
        };
        self.bytes += bytes;
        if self.bytes > limits.retained_bytes {
            return Err(codec(
                at,
                format!("more than {} bytes retained", limits.retained_bytes),
            ));
        }
        Ok(())
    }
}

pub fn finish_list<R: Read>(
    lx: &mut Lexer<R>,
    comma: bool,
    items: Vec<Item>,
    budget: &mut Budget,
) -> Result<Item, NativeError> {
    let limits = lx.limits();
    let mut stack: Vec<(bool, Vec<Item>)> = vec![(comma, items)];
    loop {
        let at = lx.offset();
        let tok = lx
            .next_token()?
            .ok_or_else(|| codec(at, "unexpected end of stream"))?;
        match tok {
            Token::Open { comma } => {
                budget.charge(&limits, None, at)?;
                stack.push((comma, Vec::new()));
            }
            Token::Atom { comma, atom } => {
                budget.charge(&limits, Some(&atom), at)?;
                if let Some((_, top)) = stack.last_mut() {
                    top.push(Item::atom(comma, atom));
                }
            }
            Token::Close => {
                let Some((comma, items)) = stack.pop() else {
                    return Err(codec(at, "unbalanced close"));
                };
                let done = Item::list(comma, items);
                match stack.last_mut() {
                    Some((_, top)) => top.push(done),
                    None => return Ok(done),
                }
            }
            Token::Narrow { .. } => return Err(codec(at, "unexpected raw token")),
        }
    }
}

pub fn read_all<R: Read>(lx: &mut Lexer<R>, budget: &mut Budget) -> Result<Vec<Item>, NativeError> {
    let limits = lx.limits();
    let mut out = Vec::new();
    loop {
        let at = lx.offset();
        let Some(tok) = lx.next_token()? else {
            return Ok(out);
        };
        match tok {
            Token::Open { comma } => {
                budget.charge(&limits, None, at)?;
                out.push(finish_list(lx, comma, Vec::new(), budget)?);
            }
            Token::Atom { comma, atom } => {
                budget.charge(&limits, Some(&atom), at)?;
                out.push(Item::atom(comma, atom));
            }
            Token::Close => {
                budget.charge(&limits, None, at)?;
                out.push(Item {
                    comma: false,
                    node: Node::StrayClose,
                });
            }
            Token::Narrow { .. } => return Err(codec(at, "unexpected raw token")),
        }
    }
}

pub fn decode(bytes: &[u8], limits: Limits) -> Result<Vec<Item>, NativeError> {
    let mut lx = Lexer::new(bytes, limits);
    read_all(&mut lx, &mut Budget::default())
}

#[derive(Debug, Default)]
pub struct Encoder {
    out: Vec<u8>,
    pend: u8,
}

impl Encoder {
    pub fn new() -> Encoder {
        Encoder::default()
    }

    fn flush(&mut self) {
        self.out.push(self.pend);
        self.pend = 0;
    }

    fn comma(&mut self) {
        if self.pend & !F_CLOSE != 0 {
            self.flush();
        }
        self.pend |= F_COMMA;
    }

    pub fn open(&mut self, comma: bool) {
        if self.pend & (F_OPEN | CODE_MASK) != 0 {
            self.flush();
        }
        if comma {
            self.comma();
        }
        self.pend |= F_OPEN;
    }

    pub fn close(&mut self) {
        if self.pend != 0 {
            self.flush();
        }
        self.pend = F_CLOSE;
    }

    pub fn atom(&mut self, comma: bool, a: &Atom) {
        if comma {
            self.comma();
        }
        let first = std::mem::take(&mut self.pend);
        a.encode_into(first, &mut self.out);
    }

    pub fn item(&mut self, item: &Item) {
        enum Step<'a> {
            Item(&'a Item),
            Close,
        }
        let mut stack = vec![Step::Item(item)];
        while let Some(step) = stack.pop() {
            match step {
                Step::Close => self.close(),
                Step::Item(it) => match &it.node {
                    Node::Atom(a) => self.atom(it.comma, a),
                    Node::StrayClose => self.close(),
                    Node::List(items) => {
                        self.open(it.comma);
                        stack.push(Step::Close);
                        stack.extend(items.iter().rev().map(Step::Item));
                    }
                },
            }
        }
    }

    pub fn finish(mut self) -> Vec<u8> {
        if self.pend != 0 {
            self.flush();
        }
        self.out
    }
}

pub fn encode(items: &[Item]) -> Vec<u8> {
    let mut e = Encoder::new();
    for it in items {
        e.item(it);
    }
    e.finish()
}
