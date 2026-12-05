use super::compile::{AvtPart, Binding, Instr, MAX_XML_DEPTH, QName, Sheet, WithParam, is_qname};
use super::output::{self, RAttr, RKind, Tree};
use super::{Error, Meter, XsltError};
use crate::xml::xpath::{
    Context, Document, EvalError, Extensions, Kind, NewAttr, NodeRef, ReadError, Value, Variables,
    XPath, XPathError, boolean_of,
};

const MAX_TEMPLATE_DEPTH: u32 = 3000;

const MAX_NATIVE_NESTING: u32 = 4096;

type R<T, E> = Result<T, Error<E>>;

#[derive(Clone, Copy)]
struct X {
    node: NodeRef,
    pos: usize,
    size: usize,
    current: NodeRef,
}

fn runtime(line: u32, el: &str, message: &str) -> XsltError {
    XsltError::Apply(vec![
        format!("runtime error: file  line {line} element {el}\n"),
        format!("{message}\n"),
    ])
}

fn unsupported(what: impl Into<String>) -> XsltError {
    XsltError::Unsupported(what.into())
}

struct Vars<'a> {
    locals: &'a [(QName, Value)],
    globals: &'a [(QName, Value)],
    missing: std::cell::RefCell<Option<String>>,
}

impl Variables for Vars<'_> {
    fn get(&self, ns: &str, local: &str) -> Option<Value> {
        let found = self
            .locals
            .iter()
            .rev()
            .chain(self.globals.iter().rev())
            .find(|((u, l), _)| u == ns && l == local)
            .map(|(_, v)| v.clone());
        if found.is_none() {
            *self.missing.borrow_mut() = Some(local.to_string());
        }
        found
    }
}

const EXSLT_COMMON: &str = "http://exslt.org/common";
const EXSLT_STRINGS: &str = "http://exslt.org/strings";

enum Make {
    Copy(NodeRef),
    Text(Value),
    Tokens(Value, Option<Value>),
}

struct Ext<'a> {
    current: NodeRef,
    copies: &'a std::collections::HashMap<NodeRef, NodeRef>,
    made: &'a [Value],
    calls: std::cell::Cell<usize>,
    wanted: std::cell::RefCell<Option<Make>>,
}

impl Ext<'_> {
    fn made_or(&self, make: impl FnOnce() -> Make) -> Option<Result<Value, XPathError>> {
        let k = self.calls.get();
        self.calls.set(k + 1);
        if let Some(v) = self.made.get(k) {
            return Some(Ok(v.clone()));
        }
        *self.wanted.borrow_mut() = Some(make());
        Some(Err(XPathError::Unsupported(
            "узлы функции расширения".into(),
        )))
    }
}

impl Extensions for Ext<'_> {
    fn call(
        &self,
        doc: &Document,
        ns: &str,
        local: &str,
        args: Vec<Value>,
    ) -> Option<Result<Value, XPathError>> {
        let arity = || {
            Some(Err(XPathError::new(
                crate::xml::xpath::XPathErrorKind::InvalidArity,
            )))
        };
        match (ns, local) {
            (EXSLT_COMMON, "node-set") => {
                let Ok([v]) = <[Value; 1]>::try_from(args) else {
                    return arity();
                };
                return match v {
                    Value::NodeSet(ns) if ns.len() == 1 && doc.is_fragment(ns[0]) => {
                        match self.copies.get(&ns[0]) {
                            Some(t) => Some(Ok(Value::NodeSet(vec![*t]))),
                            None => {
                                *self.wanted.borrow_mut() = Some(Make::Copy(ns[0]));
                                Some(Err(XPathError::Unsupported(
                                    "узлы функции расширения".into(),
                                )))
                            }
                        }
                    }
                    Value::NodeSet(ns) => Some(Ok(Value::NodeSet(ns))),
                    other => self.made_or(|| Make::Text(other)),
                };
            }
            (EXSLT_STRINGS, "tokenize") => {
                if args.is_empty() || args.len() > 2 {
                    return arity();
                }
                let mut args = args.into_iter();
                let text = args.next().unwrap_or(Value::Boolean(false));
                let delimiters = args.next();
                return self.made_or(|| Make::Tokens(text, delimiters));
            }
            _ => {}
        }
        if !ns.is_empty() {
            return Some(Err(XPathError::Unsupported(format!(
                "функция {{{ns}}}{local}"
            ))));
        }
        match local {
            "current" if args.is_empty() => Some(Ok(Value::NodeSet(vec![self.current]))),
            "current" => Some(Err(XPathError::new(
                crate::xml::xpath::XPathErrorKind::InvalidArity,
            ))),
            "format-number"
            | "key"
            | "document"
            | "generate-id"
            | "system-property"
            | "element-available"
            | "function-available"
            | "unparsed-entity-uri" => Some(Err(XPathError::Unsupported(format!(
                "функция XSLT {local}()"
            )))),
            _ => None,
        }
    }
}

struct T<'s, 'm, M: Meter> {
    sheet: &'s Sheet,
    doc: Document,
    tree: Tree,
    meter: &'m mut M,
    globals: Vec<(QName, Value)>,
    copies: std::collections::HashMap<NodeRef, NodeRef>,
    depth: u32,
    literals: u32,
    invoker: (&'static str, u32),
}

pub(super) fn transform<M: Meter>(
    sheet: &Sheet,
    input: String,
    meter: &mut M,
) -> R<String, M::Error> {
    let doc = Document::read_limited(input, MAX_XML_DEPTH, meter).map_err(|e| match e {
        ReadError::Xml(x) => Error::Xml(x),
        ReadError::Meter(m) => Error::Meter(m),
    })?;
    let root_node = doc.root();
    let mut t = T {
        sheet,
        doc,
        tree: Tree::default(),
        meter,
        globals: Vec::new(),
        copies: std::collections::HashMap::new(),
        depth: 0,
        literals: 0,
        invoker: ("apply-templates", 0),
    };
    let x = X {
        node: root_node,
        pos: 1,
        size: 1,
        current: root_node,
    };
    for b in &sheet.globals {
        let v = t.binding(b, x, &mut Vec::new())?;
        t.globals.push((b.name.clone(), v));
    }
    let root = t.tree.root(t.meter).map_err(Error::Meter)?;
    t.apply_one(x, None, &[], root)?;
    output::save(&t.tree, root, &sheet.output, t.meter).map_err(Error::Meter)
}

impl<M: Meter> T<'_, '_, M> {
    fn charge(&mut self, units: u64) -> R<(), M::Error> {
        self.meter.charge(units).map_err(Error::Meter)
    }

    fn eval(
        &mut self,
        e: &XPath,
        x: X,
        locals: &[(QName, Value)],
        line: u32,
        el: &str,
    ) -> R<Value, M::Error> {
        let mut made: Vec<Value> = Vec::new();
        loop {
            let vars = Vars {
                locals,
                globals: &self.globals,
                missing: std::cell::RefCell::new(None),
            };
            let ext = Ext {
                current: x.current,
                copies: &self.copies,
                made: &made,
                calls: std::cell::Cell::new(0),
                wanted: std::cell::RefCell::new(None),
            };
            let ctx = Context {
                node: x.node,
                position: x.pos,
                size: x.size,
            };
            let r = e.evaluate(&self.doc, ctx, &vars, &ext, &mut *self.meter);
            if r.is_err()
                && let Some(make) = ext.wanted.into_inner()
            {
                self.make(make, &mut made)?;
                continue;
            }
            return r.map_err(|err| match err {
                EvalError::Meter(m) => Error::Meter(m),
                EvalError::XPath(XPathError::Unsupported(w)) => unsupported(w).into(),
                EvalError::XPath(XPathError::Xpath(kind)) => {
                    let mut messages = Vec::new();
                    if kind == crate::xml::xpath::XPathErrorKind::UndefinedVariable
                        && let Some(name) = vars.missing.borrow().as_ref()
                    {
                        messages.push(format!("runtime error: file  line {line} element {el}\n"));
                        messages.push(format!("Variable '{name}' has not been declared.\n"));
                    }
                    messages.push(format!("runtime error: file  line {line} element {el}\n"));
                    messages.push("XPath evaluation returned no result.\n".to_string());
                    XsltError::Apply(messages).into()
                }
            });
        }
    }

    fn make(&mut self, make: Make, made: &mut Vec<Value>) -> R<(), M::Error> {
        match make {
            Make::Copy(from) => {
                let Self { doc, meter, .. } = self;
                let t = doc.copy_to_tree(from, &mut **meter).map_err(Error::Meter)?;
                self.meter.reserve(48).map_err(Error::Meter)?;
                self.copies.insert(from, t);
            }
            Make::Text(v) => {
                let s = self.string(&v)?;
                let Self { doc, meter, .. } = self;
                let meter = &mut **meter;
                let mut t = doc.tree(meter).map_err(Error::Meter)?;
                t.text(s, meter).map_err(Error::Meter)?;
                let root = t.finish();
                made.push(Value::NodeSet(doc.children(root).collect()));
            }
            Make::Tokens(text, delimiters) => {
                let text = self.string(&text)?;
                let delimiters: Vec<char> = match delimiters {
                    Some(d) => self.string(&d)?.chars().collect(),
                    None => vec!['\t', '\r', '\n', ' '],
                };
                self.charge((text.len() as u64).saturating_mul(delimiters.len().max(1) as u64))?;
                let Self { doc, meter, .. } = self;
                let meter = &mut **meter;
                let mut t = doc.tree(meter).map_err(Error::Meter)?;
                let mut token =
                    |s: String, t: &mut crate::xml::xpath::Fragment<'_>| -> R<(), M::Error> {
                        t.element(
                            (String::new(), String::new(), "token".to_string()),
                            Vec::new(),
                            Vec::new(),
                            meter,
                        )
                        .map_err(Error::Meter)?;
                        t.text(s, meter).map_err(Error::Meter)?;
                        t.end();
                        Ok(())
                    };
                if delimiters.is_empty() {
                    for c in text.chars() {
                        token(c.to_string(), &mut t)?;
                    }
                } else {
                    for part in text
                        .split(|c| delimiters.contains(&c))
                        .filter(|p| !p.is_empty())
                    {
                        token(part.to_string(), &mut t)?;
                    }
                }
                let root = t.finish();
                made.push(Value::NodeSet(doc.children(root).collect()));
            }
        }
        Ok(())
    }

    fn string(&mut self, v: &Value) -> R<String, M::Error> {
        match v {
            Value::NodeSet(ns) => match ns.first() {
                Some(n) => self
                    .doc
                    .string_value_metered(*n, &mut *self.meter)
                    .map_err(Error::Meter),
                None => Ok(String::new()),
            },
            other => Ok(crate::xml::xpath::string_of(&self.doc, other)),
        }
    }

    fn nodes(&self, v: Value, line: u32, el: &str) -> R<Vec<NodeRef>, M::Error> {
        match v {
            Value::NodeSet(ns) if !ns.iter().any(|n| self.doc.is_fragment(*n)) => Ok(ns),
            _ if el == "for-each" => Err(runtime(
                line,
                el,
                "The 'select' expression does not evaluate to a node set.",
            )
            .into()),
            _ => Err(runtime(
                line,
                el,
                "The 'select' expression did not evaluate to a node set.",
            )
            .into()),
        }
    }

    fn avt(
        &mut self,
        parts: &[AvtPart],
        x: X,
        locals: &[(QName, Value)],
        line: u32,
        el: &str,
    ) -> R<String, M::Error> {
        let mut out = String::new();
        for p in parts {
            match p {
                AvtPart::Text(t) => out.push_str(t),
                AvtPart::Expr(e) => {
                    let v = self.eval(e, x, locals, line, el)?;
                    out.push_str(&self.string(&v)?);
                }
            }
        }
        Ok(out)
    }

    fn binding(
        &mut self,
        b: &Binding,
        x: X,
        locals: &mut Vec<(QName, Value)>,
    ) -> R<Value, M::Error> {
        if let Some(s) = &b.select {
            return self.eval(s, x, locals, b.line, "variable");
        }
        if b.empty {
            return Ok(Value::String(String::new()));
        }
        let root = self.tree.root(self.meter).map_err(Error::Meter)?;
        self.seq(&b.body, x, root, locals, "variable", b.line)?;
        self.fragment(root)
    }

    fn fragment(&mut self, root: u32) -> R<Value, M::Error> {
        let Self {
            doc, tree, meter, ..
        } = self;
        let mut f = doc.fragment(&mut **meter).map_err(Error::Meter)?;
        let mut stack: Vec<(u32, bool)> = tree.nodes[root as usize]
            .children
            .iter()
            .rev()
            .map(|c| (*c, false))
            .collect();
        while let Some((i, closing)) = stack.pop() {
            if closing {
                f.end();
                continue;
            }
            let node = &tree.nodes[i as usize];
            match &node.kind {
                RKind::Element {
                    ns,
                    prefix,
                    local,
                    decls,
                    attrs,
                } => {
                    let a: Vec<NewAttr> = attrs
                        .iter()
                        .map(|a| {
                            (
                                a.ns.clone(),
                                a.prefix.clone(),
                                a.local.clone(),
                                a.value.clone(),
                            )
                        })
                        .collect();
                    f.element(
                        (ns.clone(), prefix.clone(), local.clone()),
                        decls.clone(),
                        a,
                        &mut **meter,
                    )
                    .map_err(Error::Meter)?;
                    stack.push((i, true));
                    stack.extend(node.children.iter().rev().map(|c| (*c, false)));
                }
                RKind::Text(t) => f.text(t.clone(), &mut **meter).map_err(Error::Meter)?,
                RKind::Comment(c) => f.comment(c.clone(), &mut **meter).map_err(Error::Meter)?,
                RKind::Pi(t, d) => f
                    .pi(t.clone(), d.clone(), &mut **meter)
                    .map_err(Error::Meter)?,
                RKind::Root => {}
            }
        }
        Ok(Value::NodeSet(vec![f.finish()]))
    }

    fn params(
        &mut self,
        ps: &[WithParam],
        x: X,
        locals: &mut Vec<(QName, Value)>,
    ) -> R<Vec<(QName, Value)>, M::Error> {
        let mut out = Vec::with_capacity(ps.len());
        for p in ps {
            let v = self.binding(&p.binding, x, locals)?;
            out.push((p.binding.name.clone(), v));
        }
        Ok(out)
    }

    fn body(
        &mut self,
        instrs: &[Instr],
        x: X,
        parent: u32,
        locals: &mut Vec<(QName, Value)>,
    ) -> R<(), M::Error> {
        let mark = locals.len();
        for i in instrs {
            self.instr(i, x, parent, locals)?;
        }
        locals.truncate(mark);
        Ok(())
    }

    fn apply_one(
        &mut self,
        x: X,
        mode: Option<&QName>,
        params: &[(QName, Value)],
        parent: u32,
    ) -> R<(), M::Error> {
        let mut work = 0u64;
        let mut best: Option<(usize, f64)> = None;
        for r in &self.sheet.rules {
            if r.mode.as_ref() != mode {
                continue;
            }
            if best.is_some_and(|(_, p)| r.priority < p) {
                continue;
            }
            if super::pattern::matches(&self.doc, x.node, &r.path, &mut work) {
                best = Some((r.template, r.priority));
            }
        }
        self.charge(work + self.sheet.rules.len() as u64)?;
        if let Some((t, _)) = best {
            return self.invoke(t, x, params, parent);
        }
        match self.doc.kind(x.node) {
            Kind::Root | Kind::Element => {
                let (el, line) = self.invoker;
                self.enter(el, line)?;
                let children: Vec<NodeRef> = self.doc.children(x.node).collect();
                let r = self.apply_list(&children, mode, params, parent);
                self.depth -= 1;
                r
            }
            Kind::Text | Kind::Attribute => {
                let s = self
                    .doc
                    .string_value_metered(x.node, &mut *self.meter)
                    .map_err(Error::Meter)?;
                self.tree.text(parent, &s, self.meter).map_err(Error::Meter)
            }
            _ => Ok(()),
        }
    }

    fn apply_list(
        &mut self,
        nodes: &[NodeRef],
        mode: Option<&QName>,
        params: &[(QName, Value)],
        parent: u32,
    ) -> R<(), M::Error> {
        let size = nodes.len();
        for (i, n) in nodes.iter().enumerate() {
            let x = X {
                node: *n,
                pos: i + 1,
                size,
                current: *n,
            };
            self.apply_one(x, mode, params, parent)?;
        }
        Ok(())
    }

    fn invoke(
        &mut self,
        t: usize,
        x: X,
        params: &[(QName, Value)],
        parent: u32,
    ) -> R<(), M::Error> {
        let template = &self.sheet.templates[t];
        let mut locals: Vec<(QName, Value)> = Vec::new();
        for p in &template.params {
            let v = match params.iter().rev().find(|(n, _)| *n == p.name) {
                Some((_, v)) => v.clone(),
                None => self.binding(p, x, &mut locals)?,
            };
            locals.push((p.name.clone(), v));
        }
        let (el, line) = self.invoker;
        self.seq(&template.body, x, parent, &mut locals, el, line)
    }

    fn seq(
        &mut self,
        instrs: &[Instr],
        x: X,
        parent: u32,
        locals: &mut Vec<(QName, Value)>,
        el: &'static str,
        line: u32,
    ) -> R<(), M::Error> {
        self.enter(el, line)?;
        let r = self.body(instrs, x, parent, locals);
        self.depth -= 1;
        r
    }

    fn enter(&mut self, el: &'static str, line: u32) -> R<(), M::Error> {
        if self.depth >= MAX_TEMPLATE_DEPTH {
            return Err(runtime(
                line,
                el,
                &format!(
                    "xsltApplySequenceConstructor: A potential infinite template recursion was detected.\nYou can \
                     adjust xsltMaxDepth (--maxdepth) in order to raise the maximum number of nested template calls \
                     and variables/params (currently set to {MAX_TEMPLATE_DEPTH})."
                ),
            )
            .into());
        }
        self.native()?;
        self.depth += 1;
        Ok(())
    }

    fn native(&self) -> R<(), M::Error> {
        if self.depth + self.literals >= MAX_NATIVE_NESTING {
            return Err(unsupported(format!(
                "вложенность шаблонов и литеральных элементов результата глубже {MAX_NATIVE_NESTING}"
            ))
            .into());
        }
        Ok(())
    }

    fn split(name: &str) -> (&str, &str) {
        name.split_once(':').unwrap_or(("", name))
    }

    fn add_attribute(&mut self, parent: u32, a: RAttr, line: u32) -> R<(), M::Error> {
        if !self.tree.is_element(parent) {
            return Err(unsupported("атрибут вне элемента").into());
        }
        if self.tree.has_children(parent) {
            return Err(runtime(
                line,
                "attribute",
                "xsl:attribute: Cannot add attributes to an element if children have been already added to the element.",
            )
            .into());
        }
        if !a.ns.is_empty() {
            if a.prefix.is_empty() {
                return Err(unsupported("атрибут в пространстве имён без префикса").into());
            }
            if self.tree.conflicts(parent, &a.prefix, &a.ns) {
                return Err(unsupported(format!(
                    "префикс атрибута {} занят на элементе другим пространством имён",
                    a.prefix
                ))
                .into());
            }
            self.tree
                .declare(parent, &a.prefix, &a.ns, self.meter)
                .map_err(Error::Meter)?;
        }
        self.tree
            .attribute(parent, a, self.meter)
            .map_err(Error::Meter)
    }

    fn instr(
        &mut self,
        i: &Instr,
        x: X,
        parent: u32,
        locals: &mut Vec<(QName, Value)>,
    ) -> R<(), M::Error> {
        self.charge(1)?;
        match i {
            Instr::Text(s) => self.tree.text(parent, s, self.meter).map_err(Error::Meter),
            Instr::Literal {
                ns,
                prefix,
                local,
                decls,
                attrs,
                body,
            } => {
                let el = self
                    .tree
                    .element(
                        parent,
                        ns.clone(),
                        prefix.clone(),
                        local.clone(),
                        self.meter,
                    )
                    .map_err(Error::Meter)?;
                for (p, u) in decls.iter() {
                    self.tree
                        .declare(el, p, u, self.meter)
                        .map_err(Error::Meter)?;
                }
                self.tree
                    .declare(el, prefix, ns, self.meter)
                    .map_err(Error::Meter)?;
                for (ans, ap, al, value) in attrs {
                    let v = self.avt(value, x, locals, 0, local)?;
                    self.add_attribute(
                        el,
                        RAttr {
                            ns: ans.clone(),
                            prefix: ap.clone(),
                            local: al.clone(),
                            value: v,
                        },
                        0,
                    )?;
                }
                self.native()?;
                self.literals += 1;
                let r = self.body(body, x, el, locals);
                self.literals -= 1;
                r
            }
            Instr::ValueOf(e, line) => {
                let v = self.eval(e, x, locals, *line, "value-of")?;
                let s = self.string(&v)?;
                self.tree.text(parent, &s, self.meter).map_err(Error::Meter)
            }
            Instr::ApplyTemplates {
                select,
                mode,
                params,
                line,
            } => {
                let nodes = match select {
                    Some(e) => {
                        let v = self.eval(e, x, locals, *line, "apply-templates")?;
                        self.nodes(v, *line, "apply-templates")?
                    }
                    None => self.doc.children(x.node).collect(),
                };
                let ps = self.params(params, x, locals)?;
                let saved = std::mem::replace(&mut self.invoker, ("apply-templates", *line));
                let r = self.apply_list(&nodes, mode.as_ref(), &ps, parent);
                self.invoker = saved;
                r
            }
            Instr::CallTemplate { name, params, line } => {
                let Some(&t) = self.sheet.named.get(name) else {
                    return Err(runtime(
                        *line,
                        "call-template",
                        &format!("The called template '{}' was not found.", name.1),
                    )
                    .into());
                };
                let ps = self.params(params, x, locals)?;
                let saved = std::mem::replace(&mut self.invoker, ("call-template", *line));
                let r = self.invoke(t, x, &ps, parent);
                self.invoker = saved;
                r
            }
            Instr::Choose(whens, otherwise) => {
                for (test, body) in whens {
                    let v = self.eval(test, x, locals, 0, "when")?;
                    if boolean_of(&v) {
                        return self.seq(body, x, parent, locals, "when", 0);
                    }
                }
                match otherwise {
                    Some(body) => self.seq(body, x, parent, locals, "otherwise", 0),
                    None => Ok(()),
                }
            }
            Instr::If(test, body) => {
                let v = self.eval(test, x, locals, 0, "if")?;
                if boolean_of(&v) {
                    self.seq(body, x, parent, locals, "if", 0)?;
                }
                Ok(())
            }
            Instr::ForEach(e, body, line) => {
                let v = self.eval(e, x, locals, *line, "for-each")?;
                let nodes = self.nodes(v, *line, "for-each")?;
                let size = nodes.len();
                for (k, n) in nodes.iter().enumerate() {
                    let xi = X {
                        node: *n,
                        pos: k + 1,
                        size,
                        current: *n,
                    };
                    self.seq(body, xi, parent, locals, "for-each", *line)?;
                }
                Ok(())
            }
            Instr::Variable(b) => {
                if locals.iter().any(|(n, _)| *n == b.name) {
                    return Err(runtime(
                        b.line,
                        "variable",
                        &format!("XSLT-variable: Redefinition of variable '{}'.", b.name.1),
                    )
                    .into());
                }
                let v = self.binding(b, x, locals)?;
                locals.push((b.name.clone(), v));
                Ok(())
            }
            Instr::Element {
                name,
                namespace,
                scope,
                body,
                line,
            } => {
                let qn = self.avt(name, x, locals, *line, "element")?;
                if !is_qname(&qn) {
                    return Err(runtime(
                        *line,
                        "element",
                        &format!("xsl:element: The effective name '{qn}' is not a valid QName."),
                    )
                    .into());
                }
                let (prefix, local) = Self::split(&qn);
                let uri = match namespace {
                    Some(n) => self.avt(n, x, locals, *line, "element")?,
                    None => match scope.lookup(prefix) {
                        Some(u) => u.to_string(),
                        None if prefix.is_empty() => String::new(),
                        None => {
                            return Err(runtime(
                                *line,
                                "element",
                                &format!(
                                    "xsl:element: The QName '{qn}' has no namespace binding in scope in the stylesheet; \
                                     this is an error, since the namespace was not specified by the instruction itself."
                                ),
                            )
                            .into());
                        }
                    },
                };
                let el = self
                    .tree
                    .element(
                        parent,
                        uri.clone(),
                        prefix.to_string(),
                        local.to_string(),
                        self.meter,
                    )
                    .map_err(Error::Meter)?;
                self.tree
                    .declare(el, prefix, &uri, self.meter)
                    .map_err(Error::Meter)?;
                self.seq(body, x, el, locals, "element", *line)
            }
            Instr::Attribute {
                name,
                namespace,
                scope,
                body,
                line,
            } => {
                let qn = self.avt(name, x, locals, *line, "attribute")?;
                if !is_qname(&qn) || qn == "xmlns" {
                    return Err(unsupported(format!("имя атрибута «{qn}»")).into());
                }
                let (prefix, local) = Self::split(&qn);
                let uri = match namespace {
                    Some(n) => self.avt(n, x, locals, *line, "attribute")?,
                    None if prefix.is_empty() => String::new(),
                    None => match scope.lookup(prefix) {
                        Some(u) => u.to_string(),
                        None => return Err(unsupported(format!("префикс атрибута «{qn}»")).into()),
                    },
                };
                let tmp = self.tree.root(self.meter).map_err(Error::Meter)?;
                self.seq(body, x, tmp, locals, "attribute", *line)?;
                let value = self
                    .tree
                    .string_value(tmp, self.meter)
                    .map_err(Error::Meter)?;
                self.add_attribute(
                    parent,
                    RAttr {
                        ns: uri,
                        prefix: prefix.to_string(),
                        local: local.to_string(),
                        value,
                    },
                    *line,
                )
            }
            Instr::Copy(body) => self.copy(x, body, parent, locals),
        }
    }

    fn copy(
        &mut self,
        x: X,
        body: &[Instr],
        parent: u32,
        locals: &mut Vec<(QName, Value)>,
    ) -> R<(), M::Error> {
        let n = x.node;
        match self.doc.kind(n) {
            Kind::Root => self.seq(body, x, parent, locals, "copy", 0),
            Kind::Element => {
                let (ns, prefix, local) = (
                    self.doc.namespace_uri(n).to_string(),
                    self.doc.prefix(n).to_string(),
                    self.doc.local_name(n).to_string(),
                );
                let el = self
                    .tree
                    .element(parent, ns.clone(), prefix.clone(), local, self.meter)
                    .map_err(Error::Meter)?;
                let decls: Vec<(String, String)> = self.doc.declared(n).to_vec();
                for (p, u) in &decls {
                    self.tree
                        .copy_declaration(el, p, u, self.meter)
                        .map_err(Error::Meter)?;
                }
                self.tree
                    .declare(el, &prefix, &ns, self.meter)
                    .map_err(Error::Meter)?;
                self.seq(body, x, el, locals, "copy", 0)
            }
            Kind::Attribute => {
                let a = RAttr {
                    ns: self.doc.namespace_uri(n).to_string(),
                    prefix: self.doc.prefix(n).to_string(),
                    local: self.doc.local_name(n).to_string(),
                    value: self
                        .doc
                        .string_value_metered(n, &mut *self.meter)
                        .map_err(Error::Meter)?,
                };
                self.add_attribute(parent, a, 0)
            }
            Kind::Text => {
                let s = self
                    .doc
                    .string_value_metered(n, &mut *self.meter)
                    .map_err(Error::Meter)?;
                self.tree.text(parent, &s, self.meter).map_err(Error::Meter)
            }
            Kind::Comment => {
                let s = self.doc.string_value(n);
                self.tree
                    .comment(parent, &s, self.meter)
                    .map_err(Error::Meter)
            }
            Kind::Pi => {
                let (t, d) = (self.doc.local_name(n).to_string(), self.doc.string_value(n));
                self.tree
                    .pi(parent, &t, &d, self.meter)
                    .map_err(Error::Meter)
            }
            Kind::Namespace => {
                let (p, u) = (self.doc.local_name(n).to_string(), self.doc.string_value(n));
                if self.tree.conflicts(parent, &p, &u) {
                    return Err(unsupported(format!(
                        "копия узла пространства имён {p}: префикс занят на элементе"
                    ))
                    .into());
                }
                if self.tree.is_element(parent) {
                    self.tree
                        .declare(parent, &p, &u, self.meter)
                        .map_err(Error::Meter)?;
                }
                Ok(())
            }
        }
    }
}
