use super::is_ncname;
use std::collections::HashMap;
use std::mem::size_of;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FiError {
    NotFastInfoset,
    Unsupported(&'static str),
    Budget,
}

pub(crate) struct FiText {
    pub text: String,
    pub has_root: bool,
}

#[derive(Clone)]
struct QName {
    prefix: String,
    ns: String,
    local: String,
}

impl QName {
    fn text(&self) -> String {
        if self.prefix.is_empty() {
            self.local.clone()
        } else {
            format!("{}:{}", self.prefix, self.local)
        }
    }
}

struct Tables {
    prefixes: Vec<String>,
    namespaces: Vec<String>,
    local_names: Vec<String>,
    other_ncnames: Vec<String>,
    attribute_values: Vec<String>,
    chunks: Vec<String>,
    other_strings: Vec<String>,
    element_names: Vec<QName>,
    attribute_names: Vec<QName>,
}

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

type R<T> = Result<T, FiError>;

fn bad<T>() -> R<T> {
    Err(FiError::NotFastInfoset)
}

fn at<T: Clone>(t: &[T], i: usize) -> R<T> {
    i.checked_sub(1)
        .and_then(|k| t.get(k))
        .cloned()
        .ok_or(FiError::NotFastInfoset)
}

fn add(a: usize, b: usize) -> R<usize> {
    a.checked_add(b).ok_or(FiError::NotFastInfoset)
}

struct Open {
    name: String,
    content: bool,
    scope: usize,
}

struct Dec<'a, 'g> {
    b: &'a [u8],
    p: usize,
    t: Tables,
    out: String,
    unpaid: usize,
    grow: &'g mut dyn FnMut(usize) -> bool,
    pending_end: u32,
    bindings: HashMap<String, Vec<String>>,
    declared: Vec<String>,
}

const PAY_EVERY: usize = 1 << 16;

impl Dec<'_, '_> {
    fn charge(&mut self, n: usize) -> R<()> {
        self.unpaid = add(self.unpaid, n)?;
        if self.unpaid >= PAY_EVERY {
            self.pay()?;
        }
        Ok(())
    }

    fn charge_string(&mut self, len: usize) -> R<()> {
        self.charge(add(size_of::<String>(), len)?.saturating_mul(2))
    }

    fn emit(&mut self, s: &str) -> R<()> {
        self.charge(s.len())?;
        self.out.push_str(s);
        Ok(())
    }

    fn pay(&mut self) -> R<()> {
        let n = std::mem::take(&mut self.unpaid);
        if n > 0 && !(self.grow)(n) {
            return Err(FiError::Budget);
        }
        Ok(())
    }

    fn byte(&mut self) -> R<u8> {
        let v = *self.b.get(self.p).ok_or(FiError::NotFastInfoset)?;
        self.p += 1;
        Ok(v)
    }

    fn peek(&self) -> R<u8> {
        self.b.get(self.p).copied().ok_or(FiError::NotFastInfoset)
    }

    fn bytes(&mut self, n: usize) -> R<&[u8]> {
        let end = add(self.p, n)?;
        let s = self.b.get(self.p..end).ok_or(FiError::NotFastInfoset)?;
        self.p = end;
        Ok(s)
    }

    fn be(&mut self, n: usize) -> R<usize> {
        let mut v = 0usize;
        for _ in 0..n {
            v = add(
                v.checked_mul(256).ok_or(FiError::NotFastInfoset)?,
                usize::from(self.byte()?),
            )?;
        }
        Ok(v)
    }

    fn utf8(&mut self, n: usize) -> R<String> {
        let s = self.bytes(n)?;
        String::from_utf8(s.to_vec()).map_err(|_| FiError::NotFastInfoset)
    }

    fn len_bit2(&mut self, first: u8) -> R<usize> {
        if first & 0x40 == 0 {
            Ok(usize::from(first & 0x3F) + 1)
        } else if first & 0x7F == 0x40 {
            Ok(usize::from(self.byte()?) + 65)
        } else if first & 0x7F == 0x60 {
            add(self.be(4)?, 321)
        } else {
            bad()
        }
    }

    fn len_bit5(&mut self, first: u8) -> R<usize> {
        let low = first & 0x0F;
        if low & 0x08 == 0 {
            Ok(usize::from(low & 0x07) + 1)
        } else if low == 0x08 {
            Ok(usize::from(self.byte()?) + 9)
        } else if low == 0x0C {
            add(self.be(4)?, 265)
        } else {
            bad()
        }
    }

    fn len_bit7(&mut self, first: u8) -> R<usize> {
        let low = first & 0x03;
        if low & 0x02 == 0 {
            Ok(usize::from(low & 0x01) + 1)
        } else if low == 0x02 {
            Ok(usize::from(self.byte()?) + 3)
        } else {
            add(self.be(4)?, 259)
        }
    }

    fn index_bit2(&mut self, first: u8) -> R<usize> {
        if first & 0x40 == 0 {
            Ok(usize::from(first & 0x3F) + 1)
        } else if first & 0x60 == 0x40 {
            let lo = self.byte()?;
            Ok(((usize::from(first & 0x1F) << 8) | usize::from(lo)) + 65)
        } else if first & 0x70 == 0x60 {
            let rest = self.be(2)?;
            Ok(((usize::from(first & 0x0F) << 16) | rest) + 8257)
        } else {
            bad()
        }
    }

    fn index_bit3(&mut self, first: u8) -> R<usize> {
        if first & 0x20 == 0 {
            Ok(usize::from(first & 0x1F) + 1)
        } else if first & 0x38 == 0x20 {
            let lo = self.byte()?;
            Ok(((usize::from(first & 0x07) << 8) | usize::from(lo)) + 33)
        } else if first & 0x38 == 0x28 {
            let rest = self.be(2)?;
            Ok(((usize::from(first & 0x07) << 16) | rest) + 2081)
        } else {
            bad()
        }
    }

    fn index_bit4(&mut self, first: u8) -> R<usize> {
        if first & 0x10 == 0 {
            Ok(usize::from(first & 0x0F) + 1)
        } else if first & 0x1C == 0x10 {
            let lo = self.byte()?;
            Ok(((usize::from(first & 0x03) << 8) | usize::from(lo)) + 17)
        } else if first & 0x1C == 0x14 {
            let rest = self.be(2)?;
            Ok(((usize::from(first & 0x03) << 16) | rest) + 1041)
        } else {
            bad()
        }
    }

    fn identifying(&mut self, which: fn(&mut Tables) -> &mut Vec<String>) -> R<String> {
        let first = self.byte()?;
        if first & 0x80 == 0 {
            let n = self.len_bit2(first)?;
            let s = self.utf8(n)?;
            self.charge_string(s.len())?;
            which(&mut self.t).push(s.clone());
            Ok(s)
        } else {
            let i = self.index_bit2(first)?;
            at(which(&mut self.t), i)
        }
    }

    fn non_identifying_bit1(&mut self, which: fn(&mut Tables) -> &mut Vec<String>) -> R<String> {
        let first = self.byte()?;
        if first & 0x80 != 0 {
            if first == 0xFF {
                return Ok(String::new());
            }
            let i = self.index_bit2(first)?;
            return at(which(&mut self.t), i);
        }
        let add_to_table = first & 0x40 != 0;
        let disc = (first >> 4) & 0x03;
        let (algorithm, n) = if disc >= 2 {
            let next = self.byte()?;
            let index = (usize::from(first & 0x0F) << 4) | usize::from(next >> 4);
            (Some(index + 1), self.len_bit5(next)?)
        } else {
            (None, self.len_bit5(first)?)
        };
        let s = characters(disc, self.bytes(n)?, algorithm, false)?;
        if add_to_table {
            self.charge_string(s.len())?;
            which(&mut self.t).push(s.clone());
        }
        Ok(s)
    }

    fn chunk(&mut self, first: u8) -> R<(String, bool)> {
        if first & 0x20 != 0 {
            let i = self.index_bit4(first)?;
            return Ok((at(&self.t.chunks, i)?, false));
        }
        let add_to_table = first & 0x10 != 0;
        let disc = (first >> 2) & 0x03;
        let (algorithm, n) = if disc >= 2 {
            let next = self.byte()?;
            let index = (usize::from(first & 0x03) << 6) | usize::from(next >> 2);
            (Some(index + 1), self.len_bit7(next)?)
        } else {
            (None, self.len_bit7(first)?)
        };
        let s = characters(disc, self.bytes(n)?, algorithm, true)?;
        if add_to_table {
            self.charge_string(s.len())?;
            self.t.chunks.push(s.clone());
        }
        Ok((s, disc == 3))
    }

    fn qname_literal(&mut self, prefix: bool, ns: bool) -> R<QName> {
        let prefix = if prefix {
            self.identifying(|t| &mut t.prefixes)?
        } else {
            String::new()
        };
        let ns = if ns {
            self.identifying(|t| &mut t.namespaces)?
        } else {
            String::new()
        };
        let local = self.identifying(|t| &mut t.local_names)?;
        if (!prefix.is_empty() && (ns.is_empty() || !is_ncname(&prefix))) || !is_ncname(&local) {
            return bad();
        }
        Ok(QName { prefix, ns, local })
    }

    fn charge_qname(&mut self, q: &QName) -> R<()> {
        let n = add(add(q.prefix.len(), q.ns.len())?, q.local.len())?;
        self.charge(add(size_of::<QName>(), n)?.saturating_mul(2))
    }

    fn element_name(&mut self, first: u8) -> R<QName> {
        if first & 0x3C == 0x3C {
            let q = self.qname_literal(first & 0x02 != 0, first & 0x01 != 0)?;
            self.charge_qname(&q)?;
            self.t.element_names.push(q.clone());
            Ok(q)
        } else {
            let i = self.index_bit3(first)?;
            at(&self.t.element_names, i)
        }
    }

    fn attribute_name(&mut self, first: u8) -> R<QName> {
        if first & 0x7C == 0x78 {
            let q = self.qname_literal(first & 0x02 != 0, first & 0x01 != 0)?;
            self.charge_qname(&q)?;
            self.t.attribute_names.push(q.clone());
            Ok(q)
        } else {
            let i = self.index_bit2(first)?;
            at(&self.t.attribute_names, i)
        }
    }

    fn end(&mut self) -> R<bool> {
        if self.pending_end > 0 {
            self.pending_end -= 1;
            return Ok(true);
        }
        match self.peek()? {
            0xF0 => {
                self.p += 1;
                Ok(true)
            }
            0xFF => {
                self.p += 1;
                self.pending_end += 1;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn bound(&self, prefix: &str) -> &str {
        self.bindings
            .get(prefix)
            .and_then(|v| v.last())
            .map_or("", String::as_str)
    }

    fn bind(&mut self, prefix: String, ns: String) -> R<()> {
        self.charge_string(add(prefix.len(), ns.len())?)?;
        self.charge_string(prefix.len())?;
        self.declared.push(prefix.clone());
        self.bindings.entry(prefix).or_default().push(ns);
        Ok(())
    }

    fn unbind(&mut self, scope: usize) {
        while self.declared.len() > scope {
            if let Some(p) = self.declared.pop()
                && let Some(v) = self.bindings.get_mut(&p)
            {
                v.pop();
            }
        }
    }

    fn start(&mut self, first: u8) -> R<Open> {
        let has_attributes = first & 0x40 != 0;
        let scope = self.declared.len();
        let mut decls = String::new();
        let first = if first & 0x3F == 0x38 {
            loop {
                let b = self.byte()?;
                if b == 0xF0 {
                    break;
                }
                if b & 0xFC != 0xCC {
                    return bad();
                }
                let prefix = if b & 0x02 != 0 {
                    self.identifying(|t| &mut t.prefixes)?
                } else {
                    String::new()
                };
                let ns = if b & 0x01 != 0 {
                    self.identifying(|t| &mut t.namespaces)?
                } else {
                    String::new()
                };
                let decl = if prefix.is_empty() {
                    format!(" xmlns=\"{}\"", escape_attr(&ns)?)
                } else {
                    if !is_ncname(&prefix)
                        || prefix == "xmlns"
                        || (prefix == "xml") != (ns == XML_NS)
                        || ns.is_empty()
                    {
                        return bad();
                    }
                    format!(" xmlns:{prefix}=\"{}\"", escape_attr(&ns)?)
                };
                self.charge(decl.len())?;
                decls.push_str(&decl);
                self.bind(prefix, ns)?;
            }
            let b = self.byte()?;
            if b & 0xC0 != 0 {
                return bad();
            }
            b
        } else {
            first
        };
        let q = self.element_name(first)?;
        if self.bound(&q.prefix) != q.ns {
            return bad();
        }
        let name = q.text();
        self.emit("<")?;
        self.emit(&name)?;
        self.out.push_str(&decls);
        if has_attributes {
            loop {
                if self.end()? {
                    break;
                }
                let b = self.byte()?;
                if b & 0x80 != 0 {
                    return bad();
                }
                let q = self.attribute_name(b)?;
                let in_scope = if q.prefix.is_empty() {
                    q.ns.is_empty()
                } else {
                    self.bound(&q.prefix) == q.ns
                };
                if !in_scope {
                    return bad();
                }
                let v = self.non_identifying_bit1(|t| &mut t.attribute_values)?;
                let text = format!(" {}=\"{}\"", q.text(), escape_attr(&v)?);
                self.emit(&text)?;
            }
        }
        Ok(Open {
            name,
            content: false,
            scope,
        })
    }

    fn close(&mut self, e: Open) -> R<()> {
        if e.content {
            self.emit("</")?;
            self.emit(&e.name)?;
            self.emit(">")?;
        } else {
            self.emit("/>")?;
        }
        self.unbind(e.scope);
        Ok(())
    }

    fn other_child(&mut self, b: u8, in_element: bool) -> R<()> {
        match b {
            0xE1 => {
                let target = self.identifying(|t| &mut t.other_ncnames)?;
                let data = self.non_identifying_bit1(|t| &mut t.other_strings)?;
                if !is_ncname(&target) || target.eq_ignore_ascii_case("xml") {
                    return bad();
                }
                if data.contains("?>") {
                    return Err(FiError::Unsupported("инструкция обработки с ?>"));
                }
                let text = if data.is_empty() {
                    format!("<?{target}?>")
                } else {
                    format!("<?{target} {}?>", checked_chars(&data)?)
                };
                self.emit(&text)
            }
            0xE2 => {
                let text = self.non_identifying_bit1(|t| &mut t.other_strings)?;
                if text.contains("--") || text.ends_with('-') {
                    return Err(FiError::Unsupported("комментарий с --"));
                }
                let text = format!("<!--{}-->", checked_chars(&text)?);
                self.emit(&text)
            }
            0xC4..=0xC7 => Err(FiError::Unsupported("объявление типа документа")),
            0xC8 => Err(FiError::Unsupported("ссылка на нераскрытую сущность")),
            _ if in_element && b & 0xC0 == 0x80 => {
                let (text, cdata) = self.chunk(b)?;
                if cdata {
                    if text.contains("]]>") {
                        return Err(FiError::Unsupported("секция CDATA с ]]>"));
                    }
                    let text = format!("<![CDATA[{}]]>", checked_chars(&text)?);
                    self.emit(&text)
                } else {
                    let text = escape_text(&text)?;
                    self.emit(&text)
                }
            }
            _ => bad(),
        }
    }

    fn document(&mut self) -> R<bool> {
        let mut stack: Vec<Open> = Vec::new();
        let mut has_root = false;
        loop {
            if self.end()? {
                match stack.pop() {
                    Some(e) => {
                        self.close(e)?;
                        continue;
                    }
                    None => return Ok(has_root),
                }
            }
            let b = self.byte()?;
            if let Some(top) = stack.last_mut()
                && !top.content
            {
                top.content = true;
                self.emit(">")?;
            }
            if b & 0x80 == 0 {
                has_root |= stack.is_empty();
                let e = self.start(b)?;
                self.charge(add(size_of::<Open>(), e.name.len())?.saturating_mul(2))?;
                stack.push(e);
            } else {
                self.other_child(b, !stack.is_empty())?;
            }
        }
    }
}

fn characters(disc: u8, octets: &[u8], algorithm: Option<usize>, chunk: bool) -> R<String> {
    match disc {
        0 => String::from_utf8(octets.to_vec()).map_err(|_| FiError::NotFastInfoset),
        1 => Err(FiError::Unsupported("UTF-16")),
        2 => Err(FiError::Unsupported("ограниченный алфавит")),
        _ => match algorithm {
            Some(10) if chunk => {
                String::from_utf8(octets.to_vec()).map_err(|_| FiError::NotFastInfoset)
            }
            _ => Err(FiError::Unsupported("алгоритм кодирования")),
        },
    }
}

fn forbidden(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{B}' | '\u{C}' | '\u{E}'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}')
}

fn checked_chars(s: &str) -> R<&str> {
    if s.chars().any(forbidden) {
        return Err(FiError::Unsupported("управляющий символ"));
    }
    Ok(s)
}

fn escape_text(s: &str) -> R<String> {
    let mut o = String::with_capacity(s.len());
    for c in checked_chars(s)?.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '\r' => o.push_str("&#13;"),
            c => o.push(c),
        }
    }
    Ok(o)
}

fn escape_attr(s: &str) -> R<String> {
    let mut o = String::with_capacity(s.len());
    for c in checked_chars(s)?.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' => o.push_str("&#9;"),
            '\n' => o.push_str("&#10;"),
            '\r' => o.push_str("&#13;"),
            c => o.push(c),
        }
    }
    Ok(o)
}

fn header(b: &[u8]) -> R<()> {
    match b {
        [0xE0, 0x00, 0x00, 0x01, ..] => Ok(()),
        [b'<', b'?', b'x', b'm', b'l', ..] => {
            Err(FiError::Unsupported("объявление XML перед документом"))
        }
        _ => bad(),
    }
}

pub(crate) fn decode(b: &[u8], grow: &mut dyn FnMut(usize) -> bool) -> Result<FiText, FiError> {
    header(b)?;
    let mut d = Dec {
        b,
        p: 4,
        t: Tables {
            prefixes: vec!["xml".to_string()],
            namespaces: vec![XML_NS.to_string()],
            local_names: Vec::new(),
            other_ncnames: Vec::new(),
            attribute_values: Vec::new(),
            chunks: Vec::new(),
            other_strings: Vec::new(),
            element_names: Vec::new(),
            attribute_names: Vec::new(),
        },
        out: String::new(),
        unpaid: 0,
        grow,
        pending_end: 0,
        bindings: HashMap::from([("xml".to_string(), vec![XML_NS.to_string()])]),
        declared: Vec::new(),
    };
    match d.byte()? {
        0x00 => {}
        b if b & 0x80 != 0 => return bad(),
        _ => return Err(FiError::Unsupported("необязательные компоненты документа")),
    }
    let has_root = d.document()?;
    if d.pending_end > 0 || d.p != b.len() {
        return bad();
    }
    d.pay()?;
    Ok(FiText {
        text: d.out,
        has_root,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FiWriteError {
    Ends,
    Unsupported(&'static str),
}

type W<T> = Result<T, FiWriteError>;

#[derive(Default)]
struct Index(HashMap<String, usize>);

impl Index {
    fn with(initial: &[&str]) -> Index {
        Index(
            initial
                .iter()
                .enumerate()
                .map(|(k, s)| ((*s).to_string(), k + 1))
                .collect(),
        )
    }

    fn get(&self, s: &str) -> Option<usize> {
        self.0.get(s).copied()
    }

    fn add(&mut self, s: &str) {
        let n = self.0.len() + 1;
        self.0.entry(s.to_string()).or_insert(n);
    }
}

#[derive(Default)]
struct EncTables {
    prefixes: Index,
    namespaces: Index,
    local_names: Index,
    other_ncnames: Index,
    attribute_values: Index,
    chunks: Index,
    other_strings: Index,
    element_names: HashMap<(String, String, String), usize>,
    attribute_names: HashMap<(String, String, String), usize>,
}

struct Pending {
    local: String,
    ns: String,
    prefix: Option<String>,
    preferred: Option<String>,
    decls: Vec<(String, String)>,
    attrs: Vec<(String, String, String)>,
    inherit_default: bool,
}

pub(crate) struct FiWriter {
    out: Vec<u8>,
    end_open: bool,
    t: EncTables,
    scopes: Vec<Vec<(String, String)>>,
    by_prefix: HashMap<String, Vec<String>>,
    by_ns: HashMap<String, Vec<(usize, String)>>,
    by_ns_named: HashMap<String, Vec<(usize, String)>>,
    pending: Option<Pending>,
}

fn innermost(v: Option<&Vec<(usize, String)>>) -> Option<&str> {
    let v = v?;
    let (depth, _) = v.last()?;
    v.iter()
        .rev()
        .take_while(|(d, _)| d == depth)
        .last()
        .map(|(_, p)| p.as_str())
}

fn container_order(decls: &[(String, String)]) -> W<Vec<(String, String)>> {
    if decls.len() > 8 {
        return Err(FiWriteError::Unsupported(
            "более 8 объявлений пространств имён на элементе",
        ));
    }
    let keys: Vec<String> = decls.iter().map(|d| d.0.clone()).collect();
    Ok(crate::collections::hash_walk(&keys)
        .into_iter()
        .filter_map(|i| decls.get(i).cloned())
        .collect())
}

fn put_decl(decls: &mut Vec<(String, String)>, prefix: &str, ns: &str) -> W<()> {
    if let Some(d) = decls.iter_mut().find(|d| d.0 == prefix) {
        d.1 = ns.to_string();
        return Ok(());
    }
    if decls.len() >= 8 {
        return Err(FiWriteError::Unsupported(
            "более 8 объявлений пространств имён на элементе",
        ));
    }
    decls.push((prefix.to_string(), ns.to_string()));
    Ok(())
}

impl FiWriter {
    pub(crate) fn new() -> FiWriter {
        FiWriter {
            out: vec![0xE0, 0x00, 0x00, 0x01, 0x00],
            end_open: false,
            t: EncTables {
                prefixes: Index::with(&["xml"]),
                namespaces: Index::with(&[XML_NS]),
                ..EncTables::default()
            },
            scopes: Vec::new(),
            by_prefix: HashMap::new(),
            by_ns: HashMap::new(),
            by_ns_named: HashMap::new(),
            pending: None,
        }
    }

    fn bind(&mut self, decls: Vec<(String, String)>) {
        let depth = self.scopes.len() + 1;
        for (p, ns) in &decls {
            self.by_prefix
                .entry(p.clone())
                .or_default()
                .push(ns.clone());
            self.by_ns
                .entry(ns.clone())
                .or_default()
                .push((depth, p.clone()));
            if !p.is_empty() {
                self.by_ns_named
                    .entry(ns.clone())
                    .or_default()
                    .push((depth, p.clone()));
            }
        }
        self.scopes.push(decls);
    }

    fn unbind(&mut self) {
        let Some(decls) = self.scopes.pop() else {
            return;
        };
        for (p, ns) in &decls {
            if let Some(v) = self.by_prefix.get_mut(p) {
                v.pop();
            }
            if let Some(v) = self.by_ns.get_mut(ns) {
                v.pop();
            }
            if !p.is_empty()
                && let Some(v) = self.by_ns_named.get_mut(ns)
            {
                v.pop();
            }
        }
    }

    pub(crate) fn depth(&self) -> usize {
        self.scopes.len() + usize::from(self.pending.is_some())
    }

    fn octet(&mut self, b: u8) {
        self.end_open = false;
        self.out.push(b);
    }

    fn octets(&mut self, b: &[u8]) {
        self.end_open = false;
        self.out.extend_from_slice(b);
    }

    fn end_nibble(&mut self) {
        if self.end_open {
            if let Some(last) = self.out.last_mut() {
                *last = 0xFF;
            }
            self.end_open = false;
        } else {
            self.out.push(0xF0);
            self.end_open = true;
        }
    }

    pub(crate) fn lookup_uri(&self, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some(XML_NS);
        }
        if let Some(p) = &self.pending
            && let Some(d) = p.decls.iter().rev().find(|d| d.0 == prefix)
        {
            return Some(&d.1);
        }
        self.by_prefix
            .get(prefix)
            .and_then(|v| v.last())
            .map(String::as_str)
    }

    fn bound_prefix(&self, uri: &str, default: bool, extra: &[(String, String)]) -> Option<String> {
        let ok = |d: &(String, String)| d.1 == uri && (default || !d.0.is_empty());
        if let Some(d) = extra.iter().find(|d| ok(d)) {
            return Some(d.0.clone());
        }
        if let Some(p) = &self.pending
            && let Some(d) = p.decls.iter().find(|d| ok(d))
        {
            return Some(d.0.clone());
        }
        let index = if default {
            &self.by_ns
        } else {
            &self.by_ns_named
        };
        innermost(index.get(uri)).map(str::to_string)
    }

    pub(crate) fn prefix_of(&self, uri: &str) -> Option<&str> {
        if uri == XML_NS {
            return Some("xml");
        }
        let unshadowed = |d: &(String, String)| d.1 == uri;
        if let Some(p) = &self.pending
            && let Some(d) = p.decls.iter().find(|d| unshadowed(d))
        {
            return Some(&d.0);
        }
        innermost(self.by_ns.get(uri))
    }

    pub(crate) fn declared_here(&self, uri: &str) -> Option<&str> {
        self.pending
            .as_ref()
            .and_then(|p| p.decls.iter().find(|d| d.1 == uri))
            .map(|d| d.0.as_str())
    }

    pub(crate) fn start_element(
        &mut self,
        local: &str,
        ns: &str,
        declare_default: bool,
        preferred: Option<&str>,
    ) -> W<()> {
        self.flush()?;
        let mut p = Pending {
            local: local.to_string(),
            ns: ns.to_string(),
            prefix: None,
            preferred: preferred.map(str::to_string),
            decls: Vec::new(),
            attrs: Vec::new(),
            inherit_default: false,
        };
        if ns.is_empty() {
            if declare_default {
                if self.lookup_uri("").is_some_and(|u| !u.is_empty()) {
                    put_decl(&mut p.decls, "", "")?;
                }
                p.prefix = Some(String::new());
            } else {
                p.inherit_default = true;
            }
        } else if declare_default
            && preferred.is_none()
            && self.bound_prefix(ns, true, &[]).is_none()
        {
            put_decl(&mut p.decls, "", ns)?;
        }
        self.pending = Some(p);
        Ok(())
    }

    pub(crate) fn start_element_full(&mut self, prefix: &str, local: &str) -> W<()> {
        if prefix.is_empty() {
            let ns = self.lookup_uri("").unwrap_or_default().to_string();
            self.flush()?;
            self.pending = Some(Pending {
                local: local.to_string(),
                ns,
                prefix: Some(String::new()),
                preferred: None,
                decls: Vec::new(),
                attrs: Vec::new(),
                inherit_default: false,
            });
            return Ok(());
        }
        let Some(ns) = self.lookup_uri(prefix).map(str::to_string) else {
            self.flush()?;
            self.pending = Some(Pending {
                local: local.to_string(),
                ns: String::new(),
                prefix: Some(prefix.to_string()),
                preferred: None,
                decls: Vec::new(),
                attrs: Vec::new(),
                inherit_default: false,
            });
            return Ok(());
        };
        self.flush()?;
        self.pending = Some(Pending {
            local: local.to_string(),
            ns,
            prefix: Some(prefix.to_string()),
            preferred: None,
            decls: Vec::new(),
            attrs: Vec::new(),
            inherit_default: false,
        });
        Ok(())
    }

    pub(crate) fn namespace(&mut self, prefix: &str, uri: &str) -> W<()> {
        let Some(p) = self.pending.as_mut() else {
            return Err(FiWriteError::Ends);
        };
        put_decl(&mut p.decls, prefix, uri)
    }

    pub(crate) fn attribute(&mut self, local: &str, ns: &str, value: &str) {
        if let Some(p) = self.pending.as_mut() {
            p.attrs
                .push((local.to_string(), ns.to_string(), value.to_string()));
        }
    }

    fn flush(&mut self) -> W<()> {
        let Some(mut p) = self.pending.take() else {
            return Ok(());
        };
        let depth = self.scopes.len() + 1;
        let mut generated = 0usize;
        let mut made = |decls: &[(String, String)], preferred: Option<&str>| -> String {
            match preferred {
                Some(pr) if !decls.iter().any(|d| d.0 == pr) => pr.to_string(),
                _ => loop {
                    generated += 1;
                    let pr = format!("d{depth}p{generated}");
                    if !decls.iter().any(|d| d.0 == pr) {
                        break pr;
                    }
                },
            }
        };
        if p.ns.is_empty()
            && let Some(pr) = p.prefix.as_deref().filter(|pr| !pr.is_empty())
        {
            p.ns = match p.decls.iter().rev().find(|d| d.0 == pr) {
                Some(d) => d.1.clone(),
                None => self
                    .lookup_uri(pr)
                    .map(str::to_string)
                    .ok_or(FiWriteError::Unsupported("префикс без пространства имён"))?,
            };
        }
        if p.inherit_default {
            p.ns = match p.decls.iter().find(|d| d.0.is_empty()) {
                Some(d) => d.1.clone(),
                None => self.lookup_uri("").unwrap_or_default().to_string(),
            };
            p.prefix = Some(String::new());
        }
        let prefix = match p.prefix.clone() {
            Some(pr) => pr,
            None if p.ns.is_empty() => String::new(),
            None => match self.bound_prefix(&p.ns, true, &p.decls) {
                Some(pr) => pr,
                None => {
                    let pr = made(&p.decls, p.preferred.as_deref());
                    put_decl(&mut p.decls, &pr, &p.ns.clone())?;
                    pr
                }
            },
        };
        let mut attrs = Vec::with_capacity(p.attrs.len());
        for (local, ns, value) in std::mem::take(&mut p.attrs) {
            let pr = if ns.is_empty() {
                String::new()
            } else {
                match self.bound_prefix(&ns, false, &p.decls) {
                    Some(pr) => pr,
                    None => {
                        let pr = made(&p.decls, None);
                        put_decl(&mut p.decls, &pr, &ns)?;
                        pr
                    }
                }
            };
            attrs.push((pr, ns, local, value));
        }
        let decls = container_order(&p.decls)?;
        let has_attrs = !attrs.is_empty();
        let first = if has_attrs { 0x40 } else { 0x00 };
        if decls.is_empty() {
            self.element_name(first, &prefix, &p.ns, &p.local)?;
        } else {
            self.octet(first | 0x38);
            for (pr, ns) in &decls {
                let b = 0xCC
                    | if pr.is_empty() { 0 } else { 0x02 }
                    | if ns.is_empty() { 0 } else { 0x01 };
                self.octet(b);
                if !pr.is_empty() {
                    self.identifying(Table::Prefix, pr)?;
                }
                if !ns.is_empty() {
                    self.identifying(Table::Namespace, ns)?;
                }
            }
            self.octet(0xF0);
            self.element_name(0x00, &prefix, &p.ns, &p.local)?;
        }
        for (pr, ns, local, value) in &attrs {
            self.attribute_name(pr, ns, local)?;
            self.attribute_value(value)?;
        }
        if has_attrs {
            self.end_nibble();
        }
        self.bind(decls);
        Ok(())
    }

    fn element_name(&mut self, first: u8, prefix: &str, ns: &str, local: &str) -> W<()> {
        let key = (prefix.to_string(), ns.to_string(), local.to_string());
        if let Some(&i) = self.t.element_names.get(&key) {
            return self.index_bit3(first, i);
        }
        self.octet(
            first
                | 0x3C
                | if prefix.is_empty() { 0 } else { 0x02 }
                | if ns.is_empty() { 0 } else { 0x01 },
        );
        self.qname_parts(prefix, ns, local)?;
        let n = self.t.element_names.len() + 1;
        self.t.element_names.insert(key, n);
        Ok(())
    }

    fn attribute_name(&mut self, prefix: &str, ns: &str, local: &str) -> W<()> {
        let key = (prefix.to_string(), ns.to_string(), local.to_string());
        if let Some(&i) = self.t.attribute_names.get(&key) {
            return self.index_bit2(0x00, i);
        }
        self.octet(
            0x78 | if prefix.is_empty() { 0 } else { 0x02 } | if ns.is_empty() { 0 } else { 0x01 },
        );
        self.qname_parts(prefix, ns, local)?;
        let n = self.t.attribute_names.len() + 1;
        self.t.attribute_names.insert(key, n);
        Ok(())
    }

    fn qname_parts(&mut self, prefix: &str, ns: &str, local: &str) -> W<()> {
        if !prefix.is_empty() {
            self.identifying(Table::Prefix, prefix)?;
        }
        if !ns.is_empty() {
            self.identifying(Table::Namespace, ns)?;
        }
        self.identifying(Table::LocalName, local)
    }

    fn table(&mut self, t: Table) -> &mut Index {
        match t {
            Table::Prefix => &mut self.t.prefixes,
            Table::Namespace => &mut self.t.namespaces,
            Table::LocalName => &mut self.t.local_names,
            Table::OtherNcname => &mut self.t.other_ncnames,
            Table::AttributeValue => &mut self.t.attribute_values,
            Table::OtherString => &mut self.t.other_strings,
        }
    }

    fn identifying(&mut self, t: Table, s: &str) -> W<()> {
        if s.is_empty() {
            return Err(FiWriteError::Unsupported("пустое имя"));
        }
        if let Some(i) = self.table(t).get(s) {
            return self.index_bit2(0x80, i);
        }
        let n = s.len();
        if n <= 64 {
            self.octet(u8::try_from(n - 1).unwrap_or(0));
        } else if n <= 320 {
            self.octets(&[0x40, u8::try_from(n - 65).unwrap_or(0)]);
        } else {
            let v =
                u32::try_from(n - 321).map_err(|_| FiWriteError::Unsupported("длина строки"))?;
            self.octet(0x60);
            self.octets(&v.to_be_bytes());
        }
        self.octets(s.as_bytes());
        self.table(t).add(s);
        Ok(())
    }

    fn index_bit2(&mut self, first: u8, i: usize) -> W<()> {
        if i <= 64 {
            self.octet(first | u8::try_from(i - 1).unwrap_or(0));
        } else if i <= 8256 {
            let v = i - 65;
            self.octets(&[
                first | 0x40 | u8::try_from(v >> 8).unwrap_or(0),
                (v & 0xFF) as u8,
            ]);
        } else if i <= 1_048_576 {
            let v = i - 8257;
            self.octets(&[
                first | 0x60 | u8::try_from(v >> 16).unwrap_or(0),
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            ]);
        } else {
            return Err(FiWriteError::Unsupported("индекс словаря больше 1048576"));
        }
        Ok(())
    }

    fn index_bit3(&mut self, first: u8, i: usize) -> W<()> {
        if i <= 32 {
            self.octet(first | u8::try_from(i - 1).unwrap_or(0));
        } else if i <= 2080 {
            let v = i - 33;
            self.octets(&[
                first | 0x20 | u8::try_from(v >> 8).unwrap_or(0),
                (v & 0xFF) as u8,
            ]);
        } else if i < 2081 + (1 << 19) {
            let v = i - 2081;
            self.octets(&[
                first | 0x28 | u8::try_from(v >> 16).unwrap_or(0),
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            ]);
        } else {
            return Err(FiWriteError::Unsupported("индекс словаря больше 526368"));
        }
        Ok(())
    }

    fn index_bit4(&mut self, first: u8, i: usize) -> W<()> {
        if i <= 16 {
            self.octet(first | u8::try_from(i - 1).unwrap_or(0));
        } else if i <= 1040 {
            let v = i - 17;
            self.octets(&[
                first | 0x10 | u8::try_from(v >> 8).unwrap_or(0),
                (v & 0xFF) as u8,
            ]);
        } else if i < 1041 + (1 << 18) {
            let v = i - 1041;
            self.octets(&[
                first | 0x14 | u8::try_from(v >> 16).unwrap_or(0),
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            ]);
        } else {
            return Err(FiWriteError::Unsupported("индекс словаря больше 263184"));
        }
        Ok(())
    }

    fn non_identifying(&mut self, t: Table, s: &str) -> W<()> {
        if s.is_empty() {
            self.octet(0xFF);
            return Ok(());
        }
        if let Some(i) = self.table(t).get(s) {
            return self.index_bit2(0x80, i);
        }
        let n = s.len();
        if n <= 8 {
            self.octet(0x40 | u8::try_from(n - 1).unwrap_or(0));
        } else if n <= 264 {
            self.octets(&[0x48, u8::try_from(n - 9).unwrap_or(0)]);
        } else {
            let v =
                u32::try_from(n - 265).map_err(|_| FiWriteError::Unsupported("длина строки"))?;
            self.octet(0x4C);
            self.octets(&v.to_be_bytes());
        }
        self.octets(s.as_bytes());
        self.table(t).add(s);
        Ok(())
    }

    fn attribute_value(&mut self, s: &str) -> W<()> {
        self.non_identifying(Table::AttributeValue, s)
    }

    pub(crate) fn text(&mut self, s: &str) -> W<()> {
        if s.is_empty() {
            return Ok(());
        }
        self.flush()?;
        if let Some(i) = self.t.chunks.get(s) {
            return self.index_bit4(0xA0, i);
        }
        let n = s.len();
        if n <= 2 {
            self.octet(0x90 | u8::try_from(n - 1).unwrap_or(0));
        } else if n <= 258 {
            self.octets(&[0x92, u8::try_from(n - 3).unwrap_or(0)]);
        } else {
            let v =
                u32::try_from(n - 259).map_err(|_| FiWriteError::Unsupported("длина строки"))?;
            self.octet(0x93);
            self.octets(&v.to_be_bytes());
        }
        self.octets(s.as_bytes());
        self.t.chunks.add(s);
        Ok(())
    }

    pub(crate) fn cdata(&mut self, s: &str) -> W<()> {
        self.flush()?;
        if s.is_empty() {
            return Err(FiWriteError::Unsupported("пустая секция CDATA"));
        }
        let n = s.len();
        if n <= 2 {
            self.octets(&[0x8C, 0x24 | u8::try_from(n - 1).unwrap_or(0)]);
        } else if n <= 258 {
            self.octets(&[0x8C, 0x26, u8::try_from(n - 3).unwrap_or(0)]);
        } else {
            let v =
                u32::try_from(n - 259).map_err(|_| FiWriteError::Unsupported("длина строки"))?;
            self.octets(&[0x8C, 0x27]);
            self.octets(&v.to_be_bytes());
        }
        self.octets(s.as_bytes());
        Ok(())
    }

    pub(crate) fn comment(&mut self, s: &str) -> W<()> {
        self.flush()?;
        self.octet(0xE2);
        self.non_identifying(Table::OtherString, s)
    }

    pub(crate) fn instruction(&mut self, target: &str, data: &str) -> W<()> {
        self.flush()?;
        self.octet(0xE1);
        self.identifying(Table::OtherNcname, target)?;
        self.non_identifying(Table::OtherString, data)
    }

    pub(crate) fn entity(&mut self, name: &str) -> W<()> {
        self.flush()?;
        self.octet(0xC8);
        self.identifying(Table::OtherNcname, name)
    }

    pub(crate) fn doctype(&mut self) -> W<()> {
        self.flush()?;
        self.octet(0xC4);
        self.end_nibble();
        Ok(())
    }

    pub(crate) fn end_element(&mut self) -> W<()> {
        if self.pending.is_none() && self.scopes.is_empty() {
            return Err(FiWriteError::Ends);
        }
        self.flush()?;
        self.unbind();
        self.end_nibble();
        Ok(())
    }

    pub(crate) fn finish(mut self) -> W<Vec<u8>> {
        self.flush()?;
        self.end_nibble();
        Ok(self.out)
    }
}

#[derive(Clone, Copy)]
enum Table {
    Prefix,
    Namespace,
    LocalName,
    OtherNcname,
    AttributeValue,
    OtherString,
}
