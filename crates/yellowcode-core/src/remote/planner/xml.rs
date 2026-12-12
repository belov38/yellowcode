pub const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XText {
    Plain(String),
    QName(String, String),
}

impl XText {
    pub fn plain(&self) -> &str {
        match self {
            XText::Plain(s) => s,
            XText::QName(_, l) => l,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X {
    pub ns: String,
    pub name: String,
    pub attrs: Vec<(String, String, XText)>,
    pub text: XText,
    pub kids: Vec<X>,
}

impl X {
    pub fn new(ns: &str, name: &str) -> X {
        X {
            ns: ns.to_string(),
            name: name.to_string(),
            attrs: Vec::new(),
            text: XText::Plain(String::new()),
            kids: Vec::new(),
        }
    }

    pub fn with_text(ns: &str, name: &str, text: &str) -> X {
        let mut x = X::new(ns, name);
        x.text = XText::Plain(text.to_string());
        x
    }

    pub fn from_node(n: onec_client::roxmltree::Node, qname_text: bool) -> X {
        let name = n.tag_name().name();
        let color = qname_text && (name.ends_with("Color") || name == "color");
        let mut x = X::new(n.tag_name().namespace().unwrap_or(""), n.tag_name().name());
        for a in n.attributes() {
            let ns = a.namespace().unwrap_or("");
            let v = if ns == NS_XSI && a.name() == "type" {
                qname(n, a.value())
            } else {
                XText::Plain(a.value().to_string())
            };
            x.attrs.push((ns.to_string(), a.name().to_string(), v));
        }
        let mut text = String::new();
        for c in n.children() {
            if c.is_element() {
                x.kids.push(X::from_node(c, qname_text));
            } else if let Some(t) = c.text() {
                text.push_str(t);
            }
        }
        if !x.kids.is_empty() && text.trim().is_empty() {
            text.clear();
        }
        x.text = match (color, text.split_once(':')) {
            (true, Some((p, l))) if n.lookup_namespace_uri(Some(p)).is_some() => XText::QName(
                n.lookup_namespace_uri(Some(p))
                    .unwrap_or_default()
                    .to_string(),
                l.to_string(),
            ),
            _ => XText::Plain(text),
        };
        x
    }

    pub fn attr(&self, name: &str) -> Option<&XText> {
        self.attrs
            .iter()
            .find(|(ns, n, _)| ns.is_empty() && n == name)
            .map(|(_, _, v)| v)
    }

    pub fn xsi(&self, name: &str) -> Option<&XText> {
        self.attrs
            .iter()
            .find(|(ns, n, _)| ns == NS_XSI && n == name)
            .map(|(_, _, v)| v)
    }

    pub fn kid(&self, name: &str) -> Option<&X> {
        self.kids.iter().find(|k| k.name == name)
    }

    pub fn inherit(&mut self, ns: &str) {
        for k in &mut self.kids {
            if k.ns.is_empty() {
                k.ns = ns.to_string();
                k.inherit(ns);
            }
        }
    }

    pub fn renamed(mut self, ns: &str, name: &str) -> X {
        self.ns = ns.to_string();
        self.name = name.to_string();
        self
    }
}

fn qname(n: onec_client::roxmltree::Node, v: &str) -> XText {
    match v.split_once(':') {
        Some((p, l)) => XText::QName(
            n.lookup_namespace_uri(Some(p))
                .unwrap_or_default()
                .to_string(),
            l.to_string(),
        ),
        None => XText::QName(
            n.lookup_namespace_uri(None).unwrap_or_default().to_string(),
            v.to_string(),
        ),
    }
}

pub type Prefixes<'a> = &'a [(&'a str, &'a str)];

pub const ANSWER_PREFIXES: &[(&str, &str)] = &[
    ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    (
        "hlfl",
        "http://v8.1c.ru/8.3/managed-application/logform/hippo",
    ),
    ("lf", "http://v8.1c.ru/8.2/managed-application/logform"),
    (
        "lfl",
        "http://v8.1c.ru/8.2/managed-application/logform/layouter",
    ),
    ("uo", "http://v8.1c.ru/8.2/uobjects"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", NS_XSI),
];

pub const REQUEST_PREFIXES: &[(&str, &str)] = &[
    ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
    (
        "hlfl",
        "http://v8.1c.ru/8.3/managed-application/logform/hippo",
    ),
    ("lf", "http://v8.1c.ru/8.2/managed-application/logform"),
    (
        "lfl",
        "http://v8.1c.ru/8.2/managed-application/logform/layouter",
    ),
    ("uo", "http://v8.1c.ru/8.2/uobjects"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", NS_XSI),
];

pub(crate) fn escape_into(s: &str, out: &mut String, attr: bool) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
}

pub struct Writer<'a> {
    pub out: &'a mut String,
    pub root: Prefixes<'a>,
    generated: u32,
    depth: Option<usize>,
    local: u32,
    scope: Vec<(String, String)>,
    declared: Vec<(String, String)>,
}

impl<'a> Writer<'a> {
    pub fn new(out: &'a mut String, root: Prefixes<'a>) -> Writer<'a> {
        Writer {
            out,
            root,
            generated: 0,
            depth: None,
            local: 0,
            scope: Vec::new(),
            declared: Vec::new(),
        }
    }

    pub fn at_depth(out: &'a mut String, root: Prefixes<'a>, depth: usize) -> Writer<'a> {
        Writer {
            depth: Some(depth),
            ..Writer::new(out, root)
        }
    }

    fn generate(&mut self) -> String {
        match self.depth {
            Some(d) => {
                self.local += 1;
                format!("d{d}p{}", self.local)
            }
            None => {
                self.generated += 1;
                format!("d{}p1", self.generated)
            }
        }
    }

    fn prefix(&self, ns: &str) -> Option<String> {
        self.scope
            .iter()
            .rev()
            .find(|(_, n)| n == ns)
            .map(|(p, _)| p.clone())
            .or_else(|| {
                self.root
                    .iter()
                    .find(|(_, n)| *n == ns)
                    .map(|(p, _)| (*p).to_string())
            })
    }

    fn qname_text(&mut self, ns: &str, local: &str, default: &str, decls: &mut String) -> String {
        if ns == default && !ns.is_empty() {
            return local.to_string();
        }
        if let Some(p) = self.prefix(ns) {
            return format!("{p}:{local}");
        }
        let p = self.generate();
        decls.push_str(&format!(" xmlns:{p}=\""));
        escape_into(ns, decls, true);
        decls.push('"');
        self.declared.push((p.clone(), ns.to_string()));
        format!("{p}:{local}")
    }

    pub fn element(&mut self, x: &X, default: &str) {
        self.local = 0;
        self.declared.clear();
        let mut decls = String::new();
        let (tag, inner_default) = if x.ns == default {
            (x.name.clone(), default.to_string())
        } else if let Some(p) = self.prefix(&x.ns) {
            (format!("{p}:{}", x.name), default.to_string())
        } else {
            decls.push_str(" xmlns=\"");
            escape_into(&x.ns, &mut decls, true);
            decls.push('"');
            (x.name.clone(), x.ns.clone())
        };
        let mut attrs = String::new();
        for (ns, name, v) in &x.attrs {
            let value = match v {
                XText::Plain(s) => s.clone(),
                XText::QName(n, l) => self.qname_text(n, l, &inner_default, &mut decls),
            };
            attrs.push(' ');
            if !ns.is_empty() {
                let p = match self.prefix(ns) {
                    Some(p) => p.to_string(),
                    None => {
                        let p = self.generate();
                        decls.push_str(&format!(" xmlns:{p}=\"{ns}\""));
                        self.declared.push((p.clone(), ns.to_string()));
                        p
                    }
                };
                attrs.push_str(&p);
                attrs.push(':');
            }
            attrs.push_str(name);
            attrs.push_str("=\"");
            escape_into(&value, &mut attrs, true);
            attrs.push('"');
        }
        let text = match &x.text {
            XText::Plain(s) => s.clone(),
            XText::QName(n, l) => self.qname_text(n, l, &inner_default, &mut decls),
        };
        self.out.push('<');
        self.out.push_str(&tag);
        self.out.push_str(&decls);
        self.out.push_str(&attrs);
        if x.kids.is_empty() && text.is_empty() {
            self.out.push_str("/>");
            return;
        }
        self.out.push('>');
        escape_into(&text, self.out, false);
        let depth = self.depth;
        self.depth = depth.map(|d| d + 1);
        let declared = std::mem::take(&mut self.declared);
        let mark = self.scope.len();
        self.scope.extend(declared);
        for k in &x.kids {
            self.element(k, &inner_default);
        }
        self.scope.truncate(mark);
        self.depth = depth;
        self.out.push_str("</");
        self.out.push_str(&tag);
        self.out.push('>');
    }
}

pub(crate) fn wrapped(text: &str, more: &[(&str, &str)]) -> String {
    let mut s = String::from("<w");
    for (p, ns) in ANSWER_PREFIXES.iter().chain(more) {
        s.push_str(&format!(" xmlns:{p}=\"{ns}\""));
    }
    s.push('>');
    s.push_str(text);
    s.push_str("</w>");
    s
}
