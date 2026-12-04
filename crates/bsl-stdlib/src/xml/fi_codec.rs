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
            Err(FiError::Unsupported("индекс словаря больше 2080"))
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
            Err(FiError::Unsupported("индекс словаря больше 1040"))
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
