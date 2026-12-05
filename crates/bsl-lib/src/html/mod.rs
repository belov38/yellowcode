mod entities;
mod tables;

use tables::{ALLOW_PCDATA, ELEMENTS, EMPTY, END_PRIORITY, START_CLOSE};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HtmlError {
    Unobserved(&'static str),
}

fn unobserved<T>(what: &'static str) -> Result<T, HtmlError> {
    Err(HtmlError::Unobserved(what))
}

const DEFAULT_PUBLIC: &str = "-//W3C//DTD HTML 4.0 Transitional//EN";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Doctype {
        public: Option<String>,
    },
    Element {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Text(String),
    CData(String),
    Comment(String),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Doc {
    pub nodes: Vec<Node>,
    pub created: bool,
}

pub const DOCUMENT: usize = 0;

const BOOLEAN_ATTRS: &[&str] = &[
    "checked", "compact", "declare", "defer", "disabled", "ismap", "multiple", "nohref",
    "noresize", "noshade", "nowrap", "readonly", "selected",
];

const BIG_BUFFER: usize = 1000;

const HEAD_CONTENT: &[&str] = &["base", "link", "meta", "script", "style", "title"];

fn known(name: &str) -> bool {
    ELEMENTS.binary_search(&name).is_ok()
}

fn is_empty_element(name: &str) -> bool {
    EMPTY.binary_search(&name).is_ok()
}

fn closes(old: &str, new: &str) -> bool {
    START_CLOSE.binary_search(&(old, new)).is_ok()
}

fn end_priority(name: &str) -> u8 {
    END_PRIORITY
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(100, |(_, p)| *p)
}

impl Doc {
    fn empty() -> Doc {
        Doc {
            nodes: vec![Node {
                kind: Kind::Document,
                parent: None,
                children: Vec::new(),
            }],
            created: false,
        }
    }

    fn push(&mut self, kind: Kind) -> usize {
        self.nodes.push(Node {
            kind,
            parent: None,
            children: Vec::new(),
        });
        self.nodes.len() - 1
    }

    fn attach(&mut self, parent: usize, child: usize) {
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }

    pub fn name(&self, n: usize) -> String {
        match &self.nodes[n].kind {
            Kind::Document => "#document".into(),
            Kind::Doctype { .. } => "html".into(),
            Kind::Element { name, .. } => name.clone(),
            Kind::Text(_) => "#text".into(),
            Kind::CData(_) => "#cdata-section".into(),
            Kind::Comment(_) => "#comment".into(),
        }
    }

    pub fn element_name(&self, n: usize) -> Option<&str> {
        match &self.nodes[n].kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn document_element(&self) -> Option<usize> {
        self.nodes[DOCUMENT]
            .children
            .iter()
            .copied()
            .find(|&c| self.element_name(c).is_some())
    }

    pub fn body(&self) -> Option<usize> {
        let html = self.document_element()?;
        self.nodes[html]
            .children
            .iter()
            .copied()
            .find(|&c| self.element_name(c) == Some("body"))
    }

    fn descendants(&self, n: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack: Vec<usize> = self.nodes[n].children.iter().rev().copied().collect();
        while let Some(c) = stack.pop() {
            out.push(c);
            stack.extend(self.nodes[c].children.iter().rev().copied());
        }
        out
    }

    pub fn text_content(&self, n: usize) -> Result<String, HtmlError> {
        match &self.nodes[n].kind {
            Kind::Text(t) | Kind::CData(t) | Kind::Comment(t) => Ok(t.clone()),
            Kind::Element { .. } => {
                let mut out = String::new();
                for c in self.descendants(n) {
                    if let Kind::Text(t) | Kind::CData(t) = &self.nodes[c].kind {
                        out.push_str(t);
                    }
                }
                Ok(out)
            }
            Kind::Document | Kind::Doctype { .. } => unobserved("текстовое содержимое документа"),
        }
    }

    pub fn set_text_content(&mut self, n: usize, text: &str) -> Result<(), HtmlError> {
        match &mut self.nodes[n].kind {
            Kind::Text(t) => *t = text.to_string(),
            Kind::Element { .. } => {
                for c in std::mem::take(&mut self.nodes[n].children) {
                    self.nodes[c].parent = None;
                }
                let t = self.push(Kind::Text(text.to_string()));
                self.attach(n, t);
            }
            _ => return unobserved("установка текстового содержимого узла"),
        }
        Ok(())
    }

    pub fn create_element(&mut self, name: &str) -> usize {
        self.push(Kind::Element {
            name: name.to_string(),
            attrs: Vec::new(),
        })
    }

    pub fn set_body(&mut self, el: usize) -> Result<(), HtmlError> {
        let is_body = self.element_name(el).is_some_and(|n| n == "body");
        if !is_body || self.nodes[el].parent.is_some() || self.body().is_some() {
            return unobserved("присваивание тела документа");
        }
        let Some(html) = self.document_element() else {
            return unobserved("тело документа без элемента документа");
        };
        self.attach(html, el);
        Ok(())
    }

    pub fn create_text(&mut self, text: &str) -> usize {
        self.push(Kind::Text(text.to_string()))
    }

    pub fn attribute(&self, n: usize, name: &str) -> Option<&str> {
        match &self.nodes[n].kind {
            Kind::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }

    pub fn set_attribute(&mut self, n: usize, name: &str, value: &str) -> Result<(), HtmlError> {
        let Kind::Element { attrs, .. } = &mut self.nodes[n].kind else {
            return unobserved("атрибут не элемента");
        };
        match attrs.iter_mut().find(|(k, _)| k == name) {
            Some((_, v)) => *v = value.to_string(),
            None => attrs.push((name.to_string(), value.to_string())),
        }
        Ok(())
    }

    fn is_ancestor(&self, a: usize, mut n: usize) -> bool {
        loop {
            if n == a {
                return true;
            }
            match self.nodes[n].parent {
                Some(p) => n = p,
                None => return false,
            }
        }
    }

    fn detach(&mut self, n: usize) {
        if let Some(p) = self.nodes[n].parent.take() {
            self.nodes[p].children.retain(|&c| c != n);
        }
    }

    fn check_insert(&self, parent: usize, child: usize) -> Result<(), HtmlError> {
        if child == DOCUMENT || self.is_ancestor(child, parent) {
            return unobserved("вставка узла в самого себя или в потомка");
        }
        if !matches!(self.nodes[parent].kind, Kind::Element { .. })
            || matches!(self.nodes[child].kind, Kind::Doctype { .. })
        {
            return unobserved("дочерний узел не элемента");
        }
        Ok(())
    }

    pub fn append_child(&mut self, parent: usize, child: usize) -> Result<(), HtmlError> {
        self.check_insert(parent, child)?;
        self.detach(child);
        self.attach(parent, child);
        Ok(())
    }

    pub fn insert_before(
        &mut self,
        parent: usize,
        child: usize,
        before: usize,
    ) -> Result<(), HtmlError> {
        self.check_insert(parent, child)?;
        if self.nodes[before].parent != Some(parent) {
            return unobserved("узел, перед которым вставляют, не дочерний");
        }
        if child == before {
            return Ok(());
        }
        self.detach(child);
        let Some(i) = self.nodes[parent]
            .children
            .iter()
            .position(|&c| c == before)
        else {
            return unobserved("узел, перед которым вставляют, не дочерний");
        };
        self.nodes[parent].children.insert(i, child);
        self.nodes[child].parent = Some(parent);
        Ok(())
    }

    pub fn remove_child(&mut self, parent: usize, child: usize) -> Result<(), HtmlError> {
        if self.nodes[child].parent != Some(parent) {
            return unobserved("удаление узла, который не дочерний");
        }
        self.detach(child);
        Ok(())
    }

    pub fn sibling(&self, n: usize, next: bool) -> Option<usize> {
        let p = self.nodes[n].parent?;
        let ch = &self.nodes[p].children;
        let i = ch.iter().position(|&c| c == n)?;
        if next {
            ch.get(i + 1).copied()
        } else {
            i.checked_sub(1).and_then(|j| ch.get(j).copied())
        }
    }

    pub fn elements_by_name(&self, n: usize, name: &str) -> Vec<usize> {
        let name = name.to_ascii_lowercase();
        self.descendants(n)
            .into_iter()
            .filter(|&c| match self.element_name(c) {
                Some(e) => name == "*" || e == name,
                None => false,
            })
            .collect()
    }

    pub fn element_by_id(&self, id: &str) -> Option<usize> {
        self.descendants(DOCUMENT)
            .into_iter()
            .find(|&c| self.attribute(c, "id") == Some(id))
    }

    pub fn write(&self, n: usize) -> String {
        enum Step {
            Open(usize),
            Close(usize),
        }
        let mut out = String::new();
        let mut stack = vec![Step::Open(n)];
        while let Some(step) = stack.pop() {
            let node = match step {
                Step::Close(e) => {
                    if let Some(name) = self.element_name(e)
                        && name != "br"
                    {
                        out.push_str("</");
                        out.push_str(name);
                        out.push('>');
                    }
                    continue;
                }
                Step::Open(node) => node,
            };
            match &self.nodes[node].kind {
                Kind::Document => {}
                Kind::Doctype { public: Some(p) } => {
                    out.push_str("<!DOCTYPE html PUBLIC \"");
                    out.push_str(p);
                    out.push_str("\">");
                }
                Kind::Doctype { public: None } => out.push_str("<!DOCTYPE html>"),
                Kind::Element { name, attrs } => {
                    out.push('<');
                    out.push_str(name);
                    for (k, v) in attrs {
                        out.push(' ');
                        out.push_str(k);
                        out.push_str("=\"");
                        escape(v, true, &mut out);
                        out.push('"');
                    }
                    out.push('>');
                    stack.push(Step::Close(node));
                }
                Kind::Text(t) => escape(t, false, &mut out),
                Kind::CData(t) => out.push_str(t),
                Kind::Comment(t) => {
                    out.push_str("<!--");
                    out.push_str(t);
                    out.push_str("-->");
                }
            }
            stack.extend(
                self.nodes[node]
                    .children
                    .iter()
                    .rev()
                    .map(|&c| Step::Open(c)),
            );
        }
        out
    }
}

fn escape(s: &str, attribute: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

pub fn parse(src: &str) -> Result<Doc, HtmlError> {
    let mut p = Parser {
        doc: Doc::empty(),
        stack: Vec::new(),
        level: 0,
        depth: 0,
        html_made: false,
        strict: false,
        src,
        pos: 0,
    };
    p.run()?;
    Ok(p.doc)
}

pub fn new_document() -> Doc {
    let mut d = Doc::empty();
    d.created = true;
    let dt = d.push(Kind::Doctype {
        public: Some(DEFAULT_PUBLIC.to_string()),
    });
    d.attach(DOCUMENT, dt);
    let html = d.create_element("html");
    d.attach(DOCUMENT, html);
    d
}

pub fn exhausted() -> Doc {
    let mut d = Doc::empty();
    let dt = d.push(Kind::Doctype {
        public: Some(DEFAULT_PUBLIC.to_string()),
    });
    d.attach(DOCUMENT, dt);
    d
}

type Tag = (String, Vec<(String, String)>, bool);

struct Parser<'a> {
    doc: Doc,
    stack: Vec<usize>,
    level: u8,
    depth: u32,
    html_made: bool,
    strict: bool,
    src: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn current(&self) -> Option<usize> {
        self.stack.last().copied()
    }

    fn current_name(&self) -> Option<&str> {
        self.current().and_then(|c| self.doc.element_name(c))
    }

    fn push(&mut self, name: &str, attrs: Vec<(String, String)>) -> Result<usize, HtmlError> {
        let parent = match self.current() {
            Some(p) => p,
            None if self.html_made => {
                return unobserved("содержимое после закрытия элемента документа");
            }
            None => DOCUMENT,
        };
        if parent == DOCUMENT {
            self.html_made = true;
        }
        if name == "head" && self.level < 3 {
            self.level = 3;
        }
        if name == "body" && self.level < 10 {
            self.level = 10;
        }
        let e = self.doc.push(Kind::Element {
            name: name.to_string(),
            attrs,
        });
        self.doc.attach(parent, e);
        self.stack.push(e);
        Ok(e)
    }

    fn auto_close(&mut self, new: &str) {
        while let Some(cur) = self.current_name() {
            if !closes(cur, new) {
                return;
            }
            self.stack.pop();
        }
    }

    fn check_implied(&mut self, new: &str) -> Result<(), HtmlError> {
        if new == "html" {
            return Ok(());
        }
        if self.stack.is_empty() {
            self.push("html", Vec::new())?;
        }
        if new == "body" || new == "head" {
            return Ok(());
        }
        if self.stack.len() <= 1 && HEAD_CONTENT.contains(&new) {
            if self.level >= 3 {
                return Ok(());
            }
            self.push("head", Vec::new())?;
        } else if !matches!(new, "noframes" | "frame" | "frameset") {
            if self.level >= 10 {
                return Ok(());
            }
            let open = |n: &str| {
                self.stack
                    .iter()
                    .any(|&e| self.doc.element_name(e) == Some(n))
            };
            if open("body") || open("head") {
                return Ok(());
            }
            self.push("body", Vec::new())?;
        }
        Ok(())
    }

    fn check_paragraph(&mut self) -> Result<(), HtmlError> {
        if matches!(self.current_name(), None | Some("html") | Some("head")) {
            self.auto_close("p");
            self.check_implied("p")?;
            self.push("p", Vec::new())?;
        }
        Ok(())
    }

    fn characters(&mut self, text: &str) -> Result<(), HtmlError> {
        if text.is_empty() {
            return Ok(());
        }
        let Some(parent) = self.current() else {
            return unobserved("текст вне элементов");
        };
        if let Some(&last) = self.doc.nodes[parent].children.last()
            && let Kind::Text(t) = &mut self.doc.nodes[last].kind
        {
            t.push_str(text);
            return Ok(());
        }
        let t = self.doc.push(Kind::Text(text.to_string()));
        self.doc.attach(parent, t);
        Ok(())
    }

    fn are_blanks(&self, at_end: bool) -> bool {
        if at_end {
            return true;
        }
        let Some(name) = self.current_name() else {
            return true;
        };
        if name == "html" || name == "head" || (name == "body" && self.strict) {
            return true;
        }
        let Some(node) = self.current() else {
            return false;
        };
        let last = self.doc.nodes[node]
            .children
            .iter()
            .rev()
            .copied()
            .find(|&c| !matches!(self.doc.nodes[c].kind, Kind::Comment(_)));
        match last {
            None => !ALLOW_PCDATA.contains(&name),
            Some(c) => match &self.doc.nodes[c].kind {
                Kind::Text(_) => false,
                Kind::Element { name, .. } => !ALLOW_PCDATA.contains(&name.as_str()),
                _ => true,
            },
        }
    }

    fn run(&mut self) -> Result<(), HtmlError> {
        self.skip_ws();
        if starts_ci(self.rest(), "<!doctype") {
            self.doctype()?;
        }
        while self.pos < self.src.len() {
            let rest = self.rest();
            let next = rest.as_bytes().get(1).copied();
            if rest.starts_with('<') {
                match next {
                    Some(b'/') => self.end_tag()?,
                    Some(b'!') if rest.starts_with("<!--") => self.comment()?,
                    Some(b'!') | Some(b'?') => {
                        return unobserved("инструкция или объявление в тексте HTML");
                    }
                    Some(c) if c.is_ascii_alphabetic() => self.start_tag()?,
                    _ => {
                        self.pos += 1;
                        self.characters("<")?;
                    }
                }
            } else {
                self.text()?;
            }
        }
        if !self.doc.nodes[DOCUMENT]
            .children
            .iter()
            .any(|&c| matches!(self.doc.nodes[c].kind, Kind::Doctype { .. }))
        {
            let dt = self.doc.push(Kind::Doctype {
                public: Some(DEFAULT_PUBLIC.to_string()),
            });
            self.doc.nodes[dt].parent = Some(DOCUMENT);
            self.doc.nodes[DOCUMENT].children.insert(0, dt);
        }
        Ok(())
    }

    fn skip_ws(&mut self) {
        let n = self.rest().len() - self.rest().trim_start_matches(is_ws).len();
        self.pos += n;
    }

    fn doctype(&mut self) -> Result<(), HtmlError> {
        let rest = self.rest();
        let end = rest
            .find('>')
            .ok_or(HtmlError::Unobserved("незакрытый doctype"))?;
        let body = rest["<!doctype".len()..end].trim();
        self.pos += end + 1;
        let public = if body == "html" {
            None
        } else {
            let (name, tail) = body
                .split_once(is_ws)
                .ok_or(HtmlError::Unobserved("doctype, кроме html"))?;
            let tail = tail.trim_start();
            let id = tail
                .get(..6)
                .filter(|k| k.eq_ignore_ascii_case("public"))
                .map(|_| tail[6..].trim())
                .and_then(|q| q.strip_prefix('"')?.strip_suffix('"'))
                .filter(|id| !id.contains('"'));
            match (name == "html", id) {
                (true, Some(id)) => Some(id.to_string()),
                _ => return unobserved("doctype, кроме html с публичным идентификатором"),
            }
        };
        self.strict = public.as_deref().is_some_and(|p| {
            p.eq_ignore_ascii_case("-//W3C//DTD HTML 4.01//EN")
                || p.eq_ignore_ascii_case("-//W3C//DTD HTML 4//EN")
        });
        let dt = self.doc.push(Kind::Doctype { public });
        self.doc.attach(DOCUMENT, dt);
        Ok(())
    }

    fn comment(&mut self) -> Result<(), HtmlError> {
        let body = &self.rest()[4..];
        let end = body
            .find("-->")
            .ok_or(HtmlError::Unobserved("незакрытый комментарий"))?;
        let text = body[..end].to_string();
        self.pos += 4 + end + 3;
        let c = self.doc.push(Kind::Comment(text));
        let parent = self.current().unwrap_or(DOCUMENT);
        self.doc.attach(parent, c);
        Ok(())
    }

    fn text(&mut self) -> Result<(), HtmlError> {
        let rest = self.rest();
        let end = rest.find('<').unwrap_or(rest.len());
        let at_end = end == rest.len();
        let run = &rest[..end];
        self.pos += end;
        check_chars(run)?;
        let mut i = 0;
        while i < run.len() {
            let amp = run[i..].find('&').map_or(run.len(), |k| i + k);
            let plain = &run[i..amp];
            if !plain.is_empty() {
                let before_lt = amp == run.len();
                if plain.len() >= BIG_BUFFER && plain.chars().all(is_ws) {
                    return unobserved("пробельный кусок от 1000 байт");
                }
                if !(before_lt && plain.chars().all(is_ws) && self.are_blanks(at_end)) {
                    self.check_paragraph()?;
                    self.characters(plain)?;
                }
            }
            if amp == run.len() {
                break;
            }
            let (text, used) = reference(&run[amp..]);
            i = amp + used;
            if let Some(text) = text {
                self.check_paragraph()?;
                self.characters(&text)?;
            }
        }
        Ok(())
    }

    fn start_tag(&mut self) -> Result<(), HtmlError> {
        let (name, attrs, self_closing) = self.read_tag()?;
        if !known(&name) {
            return unobserved("элемент вне HTML 4.01");
        }
        self.auto_close(&name);
        self.check_implied(&name)?;
        let misplaced = (!self.stack.is_empty() && name == "html")
            || (self.stack.len() != 1 && name == "head")
            || (name == "body"
                && self
                    .stack
                    .iter()
                    .any(|&e| self.doc.element_name(e) == Some("body")));
        if misplaced {
            if self_closing {
                return unobserved("самозакрытый неуместный html, head или body");
            }
            if !attrs.is_empty() {
                return unobserved("атрибуты неуместного html, head или body");
            }
            self.depth += 1;
            return Ok(());
        }
        let e = self.push(&name, attrs)?;
        if is_empty_element(&name) || self_closing {
            self.stack.pop();
        } else if name == "script" || name == "style" {
            let close = format!("</{name}");
            let rest = self.rest();
            let end = find_ci(rest, &close).unwrap_or(rest.len());
            let text = rest[..end].to_string();
            self.pos += end;
            if !text.is_empty() {
                let t = self.doc.push(Kind::CData(text));
                self.doc.attach(e, t);
            }
        }
        Ok(())
    }

    fn end_tag(&mut self) -> Result<(), HtmlError> {
        let rest = self.rest();
        let end = rest
            .find('>')
            .ok_or(HtmlError::Unobserved("незакрытый конечный тег"))?;
        let raw = rest[2..end].trim_end();
        if !raw.starts_with(|c: char| c.is_ascii_alphabetic()) || !raw.bytes().all(name_byte) {
            return unobserved("конечный тег без имени");
        }
        let name = raw.to_ascii_lowercase();
        self.pos += end + 1;
        if self.depth > 0 && matches!(name.as_str(), "html" | "body" | "head") {
            self.depth -= 1;
            return Ok(());
        }
        if !self
            .stack
            .iter()
            .any(|&e| self.doc.element_name(e) == Some(name.as_str()))
        {
            return Ok(());
        }
        let priority = end_priority(&name);
        for &e in self.stack.iter().rev() {
            let n = self.doc.element_name(e).unwrap_or("");
            if n == name {
                break;
            }
            if end_priority(n) > priority {
                return Ok(());
            }
        }
        while self.current_name().is_some_and(|c| c != name) {
            self.stack.pop();
        }
        if self.current_name() == Some(name.as_str()) {
            self.stack.pop();
        }
        Ok(())
    }

    fn read_tag(&mut self) -> Result<Tag, HtmlError> {
        let bytes = self.src.as_bytes();
        let mut i = self.pos + 1;
        let start = i;
        while i < bytes.len() && name_byte(bytes[i]) {
            i += 1;
        }
        let name = self.src[start..i].to_ascii_lowercase();
        let mut attrs: Vec<(String, String)> = Vec::new();
        loop {
            while i < bytes.len() && is_ws(bytes[i] as char) {
                i += 1;
            }
            match bytes.get(i) {
                None => return unobserved("незакрытый тег"),
                Some(b'>') => {
                    self.pos = i + 1;
                    return Ok((name, attrs, false));
                }
                Some(b'/') if bytes.get(i + 1) == Some(&b'>') => {
                    self.pos = i + 2;
                    return Ok((name, attrs, true));
                }
                _ => {}
            }
            let a = i;
            while i < bytes.len() && name_byte(bytes[i]) {
                i += 1;
            }
            if i == a || !bytes[a].is_ascii_alphabetic() {
                return unobserved("недопустимое имя атрибута");
            }
            let key = self.src[a..i].to_ascii_lowercase();
            while i < bytes.len() && is_ws(bytes[i] as char) {
                i += 1;
            }
            let value = if bytes.get(i) == Some(&b'=') {
                i += 1;
                while i < bytes.len() && is_ws(bytes[i] as char) {
                    i += 1;
                }
                match bytes.get(i) {
                    Some(&q @ (b'"' | b'\'')) => {
                        let v0 = i + 1;
                        let len = self.src[v0..]
                            .find(q as char)
                            .ok_or(HtmlError::Unobserved("незакрытое значение атрибута"))?;
                        i = v0 + len + 1;
                        decode(&self.src[v0..v0 + len])?
                    }
                    Some(_) => {
                        let v0 = i;
                        while i < bytes.len() && !is_ws(bytes[i] as char) && bytes[i] != b'>' {
                            i += 1;
                        }
                        decode(&self.src[v0..i])?
                    }
                    None => return unobserved("незакрытый тег"),
                }
            } else if BOOLEAN_ATTRS.contains(&key.as_str()) {
                key.clone()
            } else {
                String::new()
            };
            if !attrs.iter().any(|(k, _)| *k == key) {
                attrs.push((key, value));
            }
        }
    }
}

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_' | b'.')
}

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn starts_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn find_ci(s: &str, needle: &str) -> Option<usize> {
    let n = needle.as_bytes();
    s.as_bytes()
        .windows(n.len())
        .position(|w| w.eq_ignore_ascii_case(n))
}

fn is_xml_char(c: u32) -> bool {
    matches!(c, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

fn reference(s: &str) -> (Option<String>, usize) {
    let b = s.as_bytes();
    if b.get(1) == Some(&b'#') {
        let hex = matches!(b.get(2), Some(b'x' | b'X'));
        let mut i = if hex { 3 } else { 2 };
        let mut val: u32 = 0;
        while let Some(&c) = b.get(i) {
            let d = match c {
                b';' => break,
                b'0'..=b'9' => u32::from(c - b'0'),
                b'a'..=b'f' if hex => u32::from(c - b'a') + 10,
                b'A'..=b'F' if hex => u32::from(c - b'A') + 10,
                _ => break,
            };
            if val < 0x11_0000 {
                val = val * if hex { 16 } else { 10 } + d;
            }
            i += 1;
        }
        if b.get(i) == Some(&b';') {
            i += 1;
        }
        let text = (is_xml_char(val))
            .then(|| char::from_u32(val))
            .flatten()
            .map(String::from);
        return (text, i);
    }
    let mut chars = s[1..].char_indices();
    match chars.next() {
        Some((_, c)) if c.is_alphabetic() || c == '_' || c == ':' => {}
        _ => return (Some("&".to_string()), 1),
    }
    let len = chars
        .find(|&(_, c)| !(c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':')))
        .map_or(s.len() - 1, |(k, _)| k);
    let i = 1 + len;
    let name = &s[1..i];
    if b.get(i) == Some(&b';')
        && let Ok(k) = entities::ENTITIES.binary_search_by(|(e, _)| (*e).cmp(name))
        && let Some(c) = char::from_u32(entities::ENTITIES[k].1)
    {
        return (Some(c.to_string()), i + 1);
    }
    (Some(format!("&{name}")), i)
}

fn decode(raw: &str) -> Result<String, HtmlError> {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while let Some(k) = raw[i..].find('&') {
        out.push_str(&raw[i..i + k]);
        let (text, used) = reference(&raw[i + k..]);
        match text {
            Some(t) => out.push_str(&t),
            None => return unobserved("недопустимая ссылка на символ в значении атрибута"),
        }
        i += k + used;
    }
    out.push_str(&raw[i..]);
    check_chars(&out)?;
    Ok(out)
}

fn check_chars(s: &str) -> Result<(), HtmlError> {
    if s.chars().all(|c| is_xml_char(c as u32)) {
        Ok(())
    } else {
        unobserved("недопустимый символ XML в тексте HTML")
    }
}
