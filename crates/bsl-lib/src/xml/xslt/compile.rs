use super::output::Output;
use super::pattern::{self, PatternError};
use super::{Error, Meter, XsltError};
use crate::xml::xpath::{Namespaces, XPath, XPathError};
use crate::xml::{XmlError, XmlEvent, XmlReader};
use std::collections::HashMap;
use std::rc::Rc;

pub(super) const XSL_NS: &str = "http://www.w3.org/1999/XSL/Transform";
const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";
pub(super) const MAX_XML_DEPTH: usize = 2048;

pub(super) type QName = (String, String);

#[derive(Debug, Default)]
pub(super) struct Scope {
    pub decls: Vec<(String, String)>,
    pub ordered: Vec<(String, String)>,
}

impl Scope {
    pub fn lookup(&self, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some(crate::xml::xpath::XML_NS);
        }
        self.decls
            .iter()
            .find(|(p, _)| p == prefix)
            .map(|(_, u)| u.as_str())
    }
}

impl Namespaces for Scope {
    fn uri(&self, prefix: &str) -> Option<String> {
        if prefix.is_empty() {
            return None;
        }
        self.lookup(prefix).map(str::to_string)
    }
}

#[derive(Debug)]
pub(super) enum AvtPart {
    Text(String),
    Expr(XPath),
}

#[derive(Debug)]
pub(super) struct Binding {
    pub name: QName,
    pub select: Option<XPath>,
    pub body: Vec<Instr>,
    pub empty: bool,
    pub line: u32,
}

#[derive(Debug)]
pub(super) struct WithParam {
    pub binding: Binding,
}

#[derive(Debug)]
pub(super) enum Instr {
    Text(String),
    Literal {
        ns: String,
        prefix: String,
        local: String,
        decls: Rc<[(String, String)]>,
        attrs: Vec<(String, String, String, Vec<AvtPart>)>,
        body: Vec<Instr>,
    },
    ValueOf(XPath, u32),
    ApplyTemplates {
        select: Option<XPath>,
        mode: Option<QName>,
        params: Vec<WithParam>,
        line: u32,
    },
    CallTemplate {
        name: QName,
        params: Vec<WithParam>,
        line: u32,
    },
    Choose(Vec<(XPath, Vec<Instr>)>, Option<Vec<Instr>>),
    If(XPath, Vec<Instr>),
    ForEach(XPath, Vec<Instr>, u32),
    Variable(Binding),
    Element {
        name: Vec<AvtPart>,
        namespace: Option<Vec<AvtPart>>,
        scope: Rc<Scope>,
        body: Vec<Instr>,
        line: u32,
    },
    Attribute {
        name: Vec<AvtPart>,
        namespace: Option<Vec<AvtPart>>,
        scope: Rc<Scope>,
        body: Vec<Instr>,
        line: u32,
    },
    Copy(Vec<Instr>),
}

#[derive(Debug)]
pub(super) struct Template {
    pub params: Vec<Binding>,
    pub body: Vec<Instr>,
}

#[derive(Debug)]
pub(super) struct Rule {
    pub template: usize,
    pub path: pattern::Path,
    pub priority: f64,
    pub mode: Option<QName>,
}

#[derive(Debug, Default)]
pub(super) struct Sheet {
    pub output: Output,
    pub templates: Vec<Template>,
    pub named: HashMap<QName, usize>,
    pub rules: Vec<Rule>,
    pub globals: Vec<Binding>,
}

#[derive(Debug)]
struct Node {
    line: u32,
    ns: String,
    prefix: String,
    local: String,
    attrs: Vec<(String, String, String)>,
    scope: Rc<Scope>,
    children: Vec<Item>,
}

#[derive(Debug)]
enum Item {
    Element(Node),
    Text(String),
}

fn unsupported(what: impl Into<String>) -> XsltError {
    XsltError::Unsupported(what.into())
}

pub(super) fn compile_error(line: u32, local: &str, message: &str) -> XsltError {
    XsltError::Compile(vec![
        format!("compilation error: file  line {line} element {local}\n"),
        format!("{message}\n"),
    ])
}

fn is_space(s: &str) -> bool {
    s.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

fn xml_error<E>(e: XmlError) -> Error<E> {
    Error::Xml(e)
}

fn read<M: Meter>(text: String, meter: &mut M) -> Result<Node, Error<M::Error>> {
    let mut r = XmlReader::new(text);
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    loop {
        let (line, _) = r.position();
        let Some(ev) = r.next().map_err(xml_error)? else {
            break;
        };
        meter.charge(1).map_err(Error::Meter)?;
        match ev {
            XmlEvent::Start {
                prefix,
                local,
                ns,
                attrs,
                ..
            } => {
                if stack.len() >= MAX_XML_DEPTH {
                    return Err(Error::Xml(XmlError {
                        message: format!(
                            "Excessive depth in document: {MAX_XML_DEPTH}, use XML_PARSE_HUGE option"
                        ),
                        line,
                        col: 0,
                        fatal: true,
                    }));
                }
                let parent_scope = stack.last().map(|n| n.scope.clone()).unwrap_or_default();
                let declared: Vec<(String, String)> = attrs
                    .iter()
                    .filter(|a| a.ns == XMLNS_NS || (a.prefix.is_empty() && a.local == "xmlns"))
                    .map(|a| {
                        (
                            if a.prefix.is_empty() {
                                String::new()
                            } else {
                                a.local.clone()
                            },
                            a.value.clone(),
                        )
                    })
                    .collect();
                let scope = if declared.is_empty() {
                    parent_scope
                } else {
                    let mut ordered: Vec<(String, String)> = parent_scope
                        .ordered
                        .iter()
                        .filter(|(p, _)| !declared.iter().any(|(q, _)| q == p))
                        .cloned()
                        .collect();
                    ordered.extend(declared.iter().cloned());
                    let mut decls = declared;
                    for d in &parent_scope.decls {
                        if !decls.iter().any(|(p, _)| *p == d.0) {
                            decls.push(d.clone());
                        }
                    }
                    meter
                        .reserve(
                            decls
                                .iter()
                                .map(|(p, u)| (p.len() + u.len() + 48) as u64)
                                .sum(),
                        )
                        .map_err(Error::Meter)?;
                    Rc::new(Scope { decls, ordered })
                };
                let attrs: Vec<(String, String, String)> = attrs
                    .into_iter()
                    .filter(|a| !(a.ns == XMLNS_NS || (a.prefix.is_empty() && a.local == "xmlns")))
                    .map(|a| (a.ns, a.local, a.value))
                    .collect();
                meter
                    .reserve(
                        (attrs
                            .iter()
                            .map(|(n, l, v)| n.len() + l.len() + v.len() + 72)
                            .sum::<usize>()
                            + ns.len()
                            + local.len()
                            + 160) as u64,
                    )
                    .map_err(Error::Meter)?;
                stack.push(Node {
                    line,
                    ns,
                    prefix,
                    local,
                    attrs,
                    scope,
                    children: Vec::new(),
                });
            }
            XmlEvent::End { .. } => {
                if let Some(done) = stack.pop() {
                    match stack.last_mut() {
                        Some(p) => p.children.push(Item::Element(done)),
                        None => root = Some(done),
                    }
                }
            }
            XmlEvent::Text(s) | XmlEvent::Whitespace(s) | XmlEvent::CData(s) => {
                if let Some(p) = stack.last_mut() {
                    meter.reserve(s.len() as u64).map_err(Error::Meter)?;
                    match p.children.last_mut() {
                        Some(Item::Text(t)) => t.push_str(&s),
                        _ => p.children.push(Item::Text(s)),
                    }
                }
            }
            XmlEvent::Comment(_) | XmlEvent::Pi { .. } | XmlEvent::Declaration { .. } => {}
            XmlEvent::Doctype(_) => return Err(unsupported("DOCTYPE таблицы стилей").into()),
        }
    }
    root.ok_or_else(|| unsupported("пустая таблица стилей").into())
}

struct C<'a, M: Meter> {
    meter: &'a mut M,
    sheet: Sheet,
    excluded: Vec<String>,
    copied: HashMap<*const Scope, Rc<[(String, String)]>>,
}

fn attr<'n>(n: &'n Node, local: &str) -> Option<&'n str> {
    n.attrs
        .iter()
        .find(|(ns, l, _)| ns.is_empty() && l == local)
        .map(|(_, _, v)| v.as_str())
}

impl<M: Meter> C<'_, M> {
    fn xpath(&mut self, n: &Node, attr_name: &str, text: &str) -> Result<XPath, Error<M::Error>> {
        self.meter
            .charge(1 + text.len() as u64 / 16)
            .map_err(Error::Meter)?;
        XPath::compile(text, &*n.scope).map_err(|e| match e {
            XPathError::Unsupported(what) => unsupported(what).into(),
            XPathError::Xpath(_) => XsltError::Compile(vec![
                format!(
                    "compilation error: file  line {} element {}\n",
                    n.line, n.local
                ),
                format!(
                    "xsl:{} : could not compile {attr_name} expression '{text}'\n",
                    n.local
                ),
            ])
            .into(),
        })
    }

    fn only(&self, n: &Node, allowed: &[&str]) -> Result<(), Error<M::Error>> {
        for (ns, l, _) in &n.attrs {
            if !ns.is_empty() || !allowed.contains(&l.as_str()) {
                return Err(unsupported(format!("атрибут {l} xsl:{}", n.local)).into());
            }
        }
        Ok(())
    }

    fn required<'n>(&self, n: &'n Node, a: &str) -> Result<&'n str, Error<M::Error>> {
        attr(n, a).ok_or_else(|| {
            compile_error(
                n.line,
                &n.local,
                &format!("xsl:{} : {a} is missing", n.local),
            )
            .into()
        })
    }

    fn qname(&self, n: &Node, v: &str) -> Result<QName, Error<M::Error>> {
        let v = v.trim();
        if !is_qname(v) {
            return Err(unsupported(format!("имя «{v}» xsl:{}", n.local)).into());
        }
        match v.split_once(':') {
            Some((p, l)) => match n.scope.lookup(p) {
                Some(u) => Ok((u.to_string(), l.to_string())),
                None => Err(compile_error(
                    n.line,
                    &n.local,
                    &format!("Undefined namespace prefix: {p}"),
                )
                .into()),
            },
            None => Ok((String::new(), v.to_string())),
        }
    }

    fn avt(&mut self, n: &Node, text: &str) -> Result<Vec<AvtPart>, Error<M::Error>> {
        let mut parts = Vec::new();
        let mut lit = String::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '{' && chars.get(i + 1) == Some(&'{') {
                lit.push('{');
                i += 2;
            } else if c == '}' && chars.get(i + 1) == Some(&'}') {
                lit.push('}');
                i += 2;
            } else if c == '{' {
                let start = i + 1;
                let mut j = start;
                let mut quote: Option<char> = None;
                while j < chars.len() && (quote.is_some() || chars[j] != '}') {
                    match (quote, chars[j]) {
                        (None, q @ ('\'' | '"')) => quote = Some(q),
                        (Some(q), d) if d == q => quote = None,
                        _ => {}
                    }
                    j += 1;
                }
                if j >= chars.len() {
                    return Err(unsupported("незакрытая { в шаблоне значения атрибута").into());
                }
                if !lit.is_empty() {
                    parts.push(AvtPart::Text(std::mem::take(&mut lit)));
                }
                let e: String = chars[start..j].iter().collect();
                parts.push(AvtPart::Expr(self.xpath(n, "avt", &e)?));
                i = j + 1;
            } else {
                lit.push(c);
                i += 1;
            }
        }
        if !lit.is_empty() {
            parts.push(AvtPart::Text(lit));
        }
        Ok(parts)
    }

    fn binding(&mut self, n: &Node) -> Result<Binding, Error<M::Error>> {
        self.only(n, &["name", "select"])?;
        let name = self.qname(n, self.required(n, "name")?)?;
        let select = match attr(n, "select") {
            Some(s) => Some(self.xpath(n, "select", s)?),
            None => None,
        };
        let empty = select.is_none() && n.children.is_empty();
        let body = if select.is_some() {
            Vec::new()
        } else {
            self.body(n)?
        };
        Ok(Binding {
            name,
            select,
            body,
            empty,
            line: n.line,
        })
    }

    fn with_params(&mut self, n: &Node) -> Result<Vec<WithParam>, Error<M::Error>> {
        let mut out = Vec::new();
        for item in &n.children {
            match item {
                Item::Element(c) if c.ns == XSL_NS && c.local == "with-param" => {
                    out.push(WithParam {
                        binding: self.binding(c)?,
                    });
                }
                Item::Text(t) if is_space(t) => {}
                Item::Element(c) => {
                    return Err(unsupported(format!("{} в xsl:{}", c.local, n.local)).into());
                }
                Item::Text(_) => return Err(unsupported(format!("текст в xsl:{}", n.local)).into()),
            }
        }
        Ok(out)
    }

    fn body(&mut self, n: &Node) -> Result<Vec<Instr>, Error<M::Error>> {
        let mut out = Vec::new();
        for item in &n.children {
            match item {
                Item::Text(t) => {
                    if !is_space(t) {
                        out.push(Instr::Text(t.clone()));
                    }
                }
                Item::Element(c) => out.push(self.instr(c)?),
            }
        }
        Ok(out)
    }

    fn instr(&mut self, n: &Node) -> Result<Instr, Error<M::Error>> {
        self.meter.charge(1).map_err(Error::Meter)?;
        if n.ns != XSL_NS {
            return self.literal(n);
        }
        Ok(match n.local.as_str() {
            "value-of" => {
                self.only(n, &["select"])?;
                let s = self.required(n, "select")?;
                Instr::ValueOf(self.xpath(n, "select", s)?, n.line)
            }
            "text" => {
                self.only(n, &[])?;
                let mut t = String::new();
                for item in &n.children {
                    match item {
                        Item::Text(s) => t.push_str(s),
                        Item::Element(_) => return Err(unsupported("элемент в xsl:text").into()),
                    }
                }
                Instr::Text(t)
            }
            "apply-templates" => {
                self.only(n, &["select", "mode"])?;
                let select = match attr(n, "select") {
                    Some(s) => Some(self.xpath(n, "select", s)?),
                    None => None,
                };
                let mode = match attr(n, "mode") {
                    Some(m) => Some(self.qname(n, m)?),
                    None => None,
                };
                Instr::ApplyTemplates {
                    select,
                    mode,
                    params: self.with_params(n)?,
                    line: n.line,
                }
            }
            "call-template" => {
                self.only(n, &["name"])?;
                Instr::CallTemplate {
                    name: self.qname(n, self.required(n, "name")?)?,
                    params: self.with_params(n)?,
                    line: n.line,
                }
            }
            "choose" => {
                self.only(n, &[])?;
                let mut whens = Vec::new();
                let mut otherwise = None;
                for item in &n.children {
                    match item {
                        Item::Element(c)
                            if c.ns == XSL_NS && c.local == "when" && otherwise.is_none() =>
                        {
                            self.only(c, &["test"])?;
                            let t = self.required(c, "test")?;
                            whens.push((self.xpath(c, "test", t)?, self.body(c)?));
                        }
                        Item::Element(c)
                            if c.ns == XSL_NS && c.local == "otherwise" && otherwise.is_none() =>
                        {
                            self.only(c, &[])?;
                            otherwise = Some(self.body(c)?);
                        }
                        Item::Text(t) if is_space(t) => {}
                        _ => return Err(unsupported("содержимое xsl:choose").into()),
                    }
                }
                Instr::Choose(whens, otherwise)
            }
            "if" => {
                self.only(n, &["test"])?;
                let t = self.required(n, "test")?;
                Instr::If(self.xpath(n, "test", t)?, self.body(n)?)
            }
            "for-each" => {
                self.only(n, &["select"])?;
                let s = self.required(n, "select")?;
                let select = self.xpath(n, "select", s)?;
                if n.children
                    .iter()
                    .any(|c| matches!(c, Item::Element(e) if e.ns == XSL_NS && e.local == "sort"))
                {
                    return Err(unsupported("xsl:sort").into());
                }
                Instr::ForEach(select, self.body(n)?, n.line)
            }
            "variable" => Instr::Variable(self.binding(n)?),
            "element" => {
                self.only(n, &["name", "namespace"])?;
                let name = self.required(n, "name")?;
                let name_avt = self.avt(n, name)?;
                if let [AvtPart::Text(t)] = name_avt.as_slice()
                    && !is_qname(t)
                {
                    return Err(compile_error(
                        n.line,
                        &n.local,
                        &format!("xsl:element: The value '{t}' of the attribute 'name' is not a valid QName."),
                    )
                    .into());
                }
                let namespace = match attr(n, "namespace") {
                    Some(v) => Some(self.avt(n, v)?),
                    None => None,
                };
                Instr::Element {
                    name: name_avt,
                    namespace,
                    scope: n.scope.clone(),
                    body: self.body(n)?,
                    line: n.line,
                }
            }
            "attribute" => {
                self.only(n, &["name", "namespace"])?;
                let name = self.required(n, "name")?;
                let name_avt = self.avt(n, name)?;
                let namespace = match attr(n, "namespace") {
                    Some(v) => Some(self.avt(n, v)?),
                    None => None,
                };
                Instr::Attribute {
                    name: name_avt,
                    namespace,
                    scope: n.scope.clone(),
                    body: self.body(n)?,
                    line: n.line,
                }
            }
            "copy" => {
                self.only(n, &[])?;
                Instr::Copy(self.body(n)?)
            }
            "param" => return Err(unsupported("xsl:param не в начале шаблона").into()),
            other @ ("copy-of"
            | "sort"
            | "number"
            | "message"
            | "comment"
            | "processing-instruction"
            | "fallback"
            | "apply-imports"
            | "attribute-set"
            | "decimal-format"
            | "key"
            | "namespace-alias"
            | "strip-space"
            | "preserve-space"
            | "import"
            | "include") => {
                return Err(unsupported(format!("xsl:{other}")).into());
            }
            other => {
                return Err(compile_error(
                    n.line,
                    other,
                    &format!("xsltStylePreCompute: unknown xsl:{other}"),
                )
                .into());
            }
        })
    }

    fn literal(&mut self, n: &Node) -> Result<Instr, Error<M::Error>> {
        let key = Rc::as_ptr(&n.scope);
        let decls = match self.copied.get(&key) {
            Some(d) => d.clone(),
            None => {
                let list: Vec<(String, String)> = n
                    .scope
                    .ordered
                    .iter()
                    .filter(|(_, u)| u != XSL_NS && !self.excluded.contains(u))
                    .cloned()
                    .collect();
                let bytes: usize = list.iter().map(|(p, u)| p.len() + u.len() + 48).sum();
                self.meter.reserve(bytes as u64).map_err(Error::Meter)?;
                self.meter
                    .charge(1 + list.len() as u64)
                    .map_err(Error::Meter)?;
                let d: Rc<[(String, String)]> = list.into();
                self.copied.insert(key, d.clone());
                d
            }
        };
        let mut attrs = Vec::new();
        for (ns, local, value) in &n.attrs {
            if ns == XSL_NS {
                return Err(
                    unsupported(format!("атрибут xsl:{local} литерального элемента")).into(),
                );
            }
            let prefix = if ns.is_empty() {
                String::new()
            } else if ns == crate::xml::xpath::XML_NS {
                "xml".to_string()
            } else {
                let mut bound = n
                    .scope
                    .decls
                    .iter()
                    .filter(|(p, u)| u == ns && !p.is_empty());
                let first = bound.next().map(|(p, _)| p.clone()).unwrap_or_default();
                if bound.next().is_some() {
                    return Err(unsupported(format!(
                        "атрибут литерального элемента в пространстве имён {ns} с несколькими префиксами"
                    ))
                    .into());
                }
                first
            };
            attrs.push((ns.clone(), prefix, local.clone(), self.avt(n, value)?));
        }
        Ok(Instr::Literal {
            ns: n.ns.clone(),
            prefix: n.prefix.clone(),
            local: n.local.clone(),
            decls,
            attrs,
            body: self.body(n)?,
        })
    }

    fn template(&mut self, n: &Node) -> Result<(), Error<M::Error>> {
        self.only(n, &["match", "name", "mode", "priority"])?;
        let name = match attr(n, "name") {
            Some(v) => Some(self.qname(n, v)?),
            None => None,
        };
        let mode = match attr(n, "mode") {
            Some(v) => Some(self.qname(n, v)?),
            None => None,
        };
        let mut params = Vec::new();
        let mut rest = Vec::new();
        let mut in_params = true;
        for item in &n.children {
            match item {
                Item::Element(c) if c.ns == XSL_NS && c.local == "param" && in_params => {
                    let b = self.binding(c)?;
                    if params.iter().any(|p: &Binding| p.name == b.name) {
                        return Err(unsupported(format!(
                            "повторный параметр шаблона {}",
                            b.name.1
                        ))
                        .into());
                    }
                    params.push(b)
                }
                Item::Text(t) if is_space(t) => {}
                Item::Text(t) => {
                    in_params = false;
                    rest.push(Instr::Text(t.clone()));
                }
                Item::Element(c) => {
                    in_params = false;
                    rest.push(self.instr(c)?);
                }
            }
        }
        let index = self.sheet.templates.len();
        if let Some(m) = attr(n, "match") {
            let scope = n.scope.clone();
            let resolve = move |p: &str| scope.lookup(p).map(str::to_string);
            let paths = pattern::parse(m, &resolve).map_err(|e| -> Error<M::Error> {
                match e {
                    PatternError::Unsupported(w) => unsupported(w).into(),
                    PatternError::Invalid => compile_error(
                        n.line,
                        &n.local,
                        &format!("xsltCompilePattern : failed to compile '{m}'"),
                    )
                    .into(),
                    PatternError::Prefix(p) => XsltError::Compile(vec![
                        "error\n".to_string(),
                        format!("xsltCompileStepPattern : no namespace bound to prefix {p}\n"),
                        format!(
                            "compilation error: file  line {} element {}\n",
                            n.line, n.local
                        ),
                        format!("xsltCompilePattern : failed to compile '{m}'\n"),
                    ])
                    .into(),
                }
            })?;
            let explicit = match attr(n, "priority") {
                Some(p) => Some(
                    p.trim()
                        .parse::<f64>()
                        .map_err(|_| unsupported("priority шаблона"))?,
                ),
                None => None,
            };
            for path in paths {
                let priority = explicit.unwrap_or(path.priority);
                self.sheet.rules.push(Rule {
                    template: index,
                    path,
                    priority,
                    mode: mode.clone(),
                });
            }
        } else if name.is_none() {
            return Err(compile_error(
                n.line,
                &n.local,
                "xsl:template : template has not name nor match",
            )
            .into());
        }
        if let Some(nm) = &name {
            if self.sheet.named.insert(nm.clone(), index).is_some() {
                return Err(unsupported(format!("повторное имя шаблона {}", nm.1)).into());
            }
        }
        self.sheet.templates.push(Template { params, body: rest });
        Ok(())
    }

    fn output(&mut self, n: &Node) -> Result<(), Error<M::Error>> {
        for (ns, l, v) in &n.attrs {
            if !ns.is_empty() {
                return Err(unsupported(format!("атрибут {l} xsl:output")).into());
            }
            let o = &mut self.sheet.output;
            match (l.as_str(), v.as_str()) {
                ("method", "xml") => o.text = false,
                ("method", "text") => o.text = true,
                ("encoding", e) if e.eq_ignore_ascii_case("utf-8") => {
                    o.encoding = Some(e.to_string())
                }
                ("version", v) => o.version = Some(v.to_string()),
                ("standalone", v @ ("yes" | "no")) => o.standalone = Some(v.to_string()),
                ("omit-xml-declaration", "yes") => o.omit_declaration = true,
                ("omit-xml-declaration", "no") => o.omit_declaration = false,
                ("indent", "no") => (o.indent_no, o.indent) = (true, false),
                ("indent", "yes") => (o.indent_no, o.indent) = (false, true),
                _ => return Err(unsupported(format!("xsl:output {l}=\"{v}\"")).into()),
            }
        }
        Ok(())
    }
}

pub(super) fn is_qname(s: &str) -> bool {
    let nc = |p: &str| {
        let mut cs = p.chars();
        cs.next()
            .is_some_and(|c| c != ':' && crate::xml::is_name_start(c))
            && cs.all(|c| c != ':' && crate::xml::is_name_char(c))
    };
    match s.split_once(':') {
        Some((p, l)) => nc(p) && nc(l),
        None => nc(s),
    }
}

pub(super) fn compile<M: Meter>(text: String, meter: &mut M) -> Result<Sheet, Error<M::Error>> {
    let root = read(text, meter)?;
    if root.ns != XSL_NS || !(root.local == "stylesheet" || root.local == "transform") {
        return Err(unsupported("корень не xsl:stylesheet").into());
    }
    let mut c = C {
        meter,
        sheet: Sheet::default(),
        excluded: Vec::new(),
        copied: HashMap::new(),
    };
    for (ns, l, v) in &root.attrs {
        if !ns.is_empty() {
            return Err(unsupported(format!("атрибут {l} таблицы стилей")).into());
        }
        match l.as_str() {
            "version" if v == "1.0" => {}
            "extension-element-prefixes" | "exclude-result-prefixes" => {
                for p in v.split_whitespace() {
                    let p = if p == "#default" { "" } else { p };
                    match root.scope.lookup(p) {
                        Some(u) => c.excluded.push(u.to_string()),
                        None => {
                            return Err(compile_error(
                                root.line,
                                &root.local,
                                &format!("Undefined namespace prefix: {p}"),
                            )
                            .into());
                        }
                    }
                }
            }
            _ => return Err(unsupported(format!("атрибут {l} таблицы стилей")).into()),
        }
    }
    for item in &root.children {
        match item {
            Item::Text(t) if is_space(t) => {}
            Item::Text(_) => return Err(unsupported("текст в таблице стилей").into()),
            Item::Element(n) if n.ns == XSL_NS => match n.local.as_str() {
                "template" => c.template(n)?,
                "output" => c.output(n)?,
                "variable" | "param" => {
                    let b = c.binding(n)?;
                    if c.sheet.globals.iter().any(|g| g.name == b.name) {
                        return Err(unsupported(format!(
                            "повторная глобальная переменная {}",
                            b.name.1
                        ))
                        .into());
                    }
                    c.sheet.globals.push(b);
                }
                other => return Err(unsupported(format!("xsl:{other}")).into()),
            },
            Item::Element(n) if n.ns.is_empty() => {
                return Err(unsupported(format!(
                    "элемент верхнего уровня {} без пространства имён",
                    n.local
                ))
                .into());
            }
            Item::Element(_) => {}
        }
    }
    Ok(c.sheet)
}
