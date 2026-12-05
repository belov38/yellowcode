use super::Meter;

#[derive(Clone, Debug)]
pub(super) enum RKind {
    Root,
    Element {
        ns: String,
        prefix: String,
        local: String,
        decls: Vec<(String, String)>,
        attrs: Vec<RAttr>,
    },
    Text(String),
    Comment(String),
    Pi(String, String),
}

#[derive(Clone, Debug)]
pub(super) struct RAttr {
    pub ns: String,
    pub prefix: String,
    pub local: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub(super) struct RNode {
    pub kind: RKind,
    pub parent: u32,
    pub children: Vec<u32>,
}

#[derive(Debug, Default)]
pub(super) struct Tree {
    pub nodes: Vec<RNode>,
}

const NODE_BYTES: u64 = std::mem::size_of::<RNode>() as u64 + 16;

impl Tree {
    pub fn root<M: Meter>(&mut self, meter: &mut M) -> Result<u32, M::Error> {
        self.push(u32::MAX, RKind::Root, meter)
    }

    fn push<M: Meter>(&mut self, parent: u32, kind: RKind, meter: &mut M) -> Result<u32, M::Error> {
        let strings = match &kind {
            RKind::Element {
                ns, prefix, local, ..
            } => ns.len() + prefix.len() + local.len(),
            RKind::Text(s) | RKind::Comment(s) => s.len(),
            RKind::Pi(t, d) => t.len() + d.len(),
            RKind::Root => 0,
        };
        meter.reserve(NODE_BYTES + strings as u64)?;
        meter.charge(1)?;
        let id = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        self.nodes.push(RNode {
            kind,
            parent,
            children: Vec::new(),
        });
        if let Some(p) = self.nodes.get_mut(parent as usize) {
            p.children.push(id);
        }
        Ok(id)
    }

    pub fn element<M: Meter>(
        &mut self,
        parent: u32,
        ns: String,
        prefix: String,
        local: String,
        meter: &mut M,
    ) -> Result<u32, M::Error> {
        self.push(
            parent,
            RKind::Element {
                ns,
                prefix,
                local,
                decls: Vec::new(),
                attrs: Vec::new(),
            },
            meter,
        )
    }

    pub fn text<M: Meter>(&mut self, parent: u32, s: &str, meter: &mut M) -> Result<(), M::Error> {
        if s.is_empty() {
            return Ok(());
        }
        let last = self
            .nodes
            .get(parent as usize)
            .and_then(|p| p.children.last().copied());
        if let Some(l) = last
            && let RKind::Text(t) = &mut self.nodes[l as usize].kind
        {
            meter.reserve(s.len() as u64)?;
            meter.charge(1 + s.len() as u64 / 64)?;
            t.push_str(s);
            return Ok(());
        }
        self.push(parent, RKind::Text(s.to_string()), meter)
            .map(|_| ())
    }

    pub fn comment<M: Meter>(
        &mut self,
        parent: u32,
        s: &str,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        self.push(parent, RKind::Comment(s.to_string()), meter)
            .map(|_| ())
    }

    pub fn pi<M: Meter>(
        &mut self,
        parent: u32,
        target: &str,
        data: &str,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        self.push(
            parent,
            RKind::Pi(target.to_string(), data.to_string()),
            meter,
        )
        .map(|_| ())
    }

    pub fn is_element(&self, n: u32) -> bool {
        matches!(
            self.nodes.get(n as usize).map(|n| &n.kind),
            Some(RKind::Element { .. })
        )
    }

    pub fn has_children(&self, n: u32) -> bool {
        self.nodes
            .get(n as usize)
            .is_some_and(|n| !n.children.is_empty())
    }

    fn lookup(&self, mut n: u32, prefix: &str, work: &mut u64) -> Option<&str> {
        if prefix == "xml" {
            return Some(crate::xml::xpath::XML_NS);
        }
        while let Some(node) = self.nodes.get(n as usize) {
            *work += 1;
            if let RKind::Element { decls, .. } = &node.kind {
                *work += decls.len() as u64;
                if let Some((_, u)) = decls.iter().find(|(p, _)| p == prefix) {
                    return Some(u);
                }
            }
            n = node.parent;
        }
        None
    }

    pub fn conflicts(&self, n: u32, prefix: &str, uri: &str) -> bool {
        match self.nodes.get(n as usize).map(|n| &n.kind) {
            Some(RKind::Element {
                ns,
                prefix: own,
                decls,
                ..
            }) => {
                (own == prefix && ns != uri) || decls.iter().any(|(p, u)| p == prefix && u != uri)
            }
            _ => false,
        }
    }

    pub fn declare<M: Meter>(
        &mut self,
        n: u32,
        prefix: &str,
        uri: &str,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        let mut work = 0;
        let bound = self.lookup(n, prefix, &mut work);
        let needed = match (prefix.is_empty(), uri.is_empty()) {
            (true, true) => bound.is_some_and(|u| !u.is_empty()),
            _ => bound != Some(uri),
        };
        meter.charge(work)?;
        self.put_declaration(n, needed, prefix, uri, meter)
    }

    pub fn copy_declaration<M: Meter>(
        &mut self,
        n: u32,
        prefix: &str,
        uri: &str,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        let mut work = 0;
        let needed = self.lookup(n, prefix, &mut work) != Some(uri);
        meter.charge(work)?;
        self.put_declaration(n, needed, prefix, uri, meter)
    }

    fn put_declaration<M: Meter>(
        &mut self,
        n: u32,
        needed: bool,
        prefix: &str,
        uri: &str,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        if !needed {
            return Ok(());
        }
        meter.reserve((prefix.len() + uri.len() + 48) as u64)?;
        if let Some(RNode {
            kind: RKind::Element { decls, .. },
            ..
        }) = self.nodes.get_mut(n as usize)
        {
            match decls.iter_mut().find(|(p, _)| p == prefix) {
                Some(d) => d.1 = uri.to_string(),
                None => decls.push((prefix.to_string(), uri.to_string())),
            }
        }
        Ok(())
    }

    pub fn attribute<M: Meter>(&mut self, n: u32, a: RAttr, meter: &mut M) -> Result<(), M::Error> {
        meter.reserve((a.ns.len() + a.prefix.len() + a.local.len() + a.value.len() + 64) as u64)?;
        meter.charge(1)?;
        if let Some(RNode {
            kind: RKind::Element { attrs, .. },
            ..
        }) = self.nodes.get_mut(n as usize)
        {
            match attrs
                .iter_mut()
                .find(|x| x.ns == a.ns && x.local == a.local)
            {
                Some(x) => *x = a,
                None => attrs.push(a),
            }
        }
        Ok(())
    }

    pub fn string_value<M: Meter>(&self, n: u32, meter: &mut M) -> Result<String, M::Error> {
        let mut out = String::new();
        let mut stack = vec![n];
        while let Some(i) = stack.pop() {
            meter.charge(1)?;
            let Some(node) = self.nodes.get(i as usize) else {
                continue;
            };
            match &node.kind {
                RKind::Text(t) => {
                    meter.reserve(t.len() as u64)?;
                    out.push_str(t);
                }
                RKind::Root | RKind::Element { .. } => stack.extend(node.children.iter().rev()),
                _ => {}
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub text: bool,
    pub version: Option<String>,
    pub encoding: Option<String>,
    pub standalone: Option<String>,
    pub omit_declaration: bool,
    pub indent_no: bool,
    pub indent: bool,
}

fn escape_text(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
}

fn escape_attribute(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
}

fn qname(prefix: &str, local: &str) -> String {
    if prefix.is_empty() {
        local.to_string()
    } else {
        format!("{prefix}:{local}")
    }
}

pub(super) fn save<M: Meter>(
    tree: &Tree,
    root: u32,
    out: &Output,
    meter: &mut M,
) -> Result<String, M::Error> {
    let Some(r) = tree.nodes.get(root as usize) else {
        return Ok(String::new());
    };
    if out.text {
        return tree.string_value(root, meter);
    }
    if r.children.is_empty() {
        return Ok(String::new());
    }
    let mut s = String::new();
    if !out.omit_declaration {
        s.push_str("<?xml version=\"");
        s.push_str(out.version.as_deref().unwrap_or("1.0"));
        s.push('"');
        if let Some(e) = &out.encoding {
            s.push_str(" encoding=\"");
            s.push_str(e);
            s.push('"');
        }
        if let Some(st) = &out.standalone {
            s.push_str(" standalone=\"");
            s.push_str(st);
            s.push('"');
        }
        s.push_str("?>\n");
    }
    let n = r.children.len();
    for (i, &c) in r.children.iter().enumerate() {
        dump(tree, c, out.indent, &mut s, meter)?;
        let comment = matches!(tree.nodes[c as usize].kind, RKind::Comment(_));
        if comment && !out.indent_no && i + 1 < n {
            s.push('\n');
        }
    }
    if !out.indent_no {
        s.push('\n');
    }
    Ok(s)
}

enum Op {
    Open(u32, usize, bool),
    Close(u32),
    Indent(usize),
}

fn dump<M: Meter>(
    tree: &Tree,
    n: u32,
    format: bool,
    s: &mut String,
    meter: &mut M,
) -> Result<(), M::Error> {
    let mut stack: Vec<Op> = vec![Op::Open(n, 0, format)];
    while let Some(op) = stack.pop() {
        meter.charge(1)?;
        let before = s.len();
        match op {
            Op::Indent(level) => {
                s.push('\n');
                for _ in 0..level.min(30) {
                    s.push_str("  ");
                }
            }
            Op::Close(i) => {
                if let RKind::Element { prefix, local, .. } = &tree.nodes[i as usize].kind {
                    s.push_str("</");
                    s.push_str(&qname(prefix, local));
                    s.push('>');
                }
            }
            Op::Open(i, level, format) => {
                let node = &tree.nodes[i as usize];
                match &node.kind {
                    RKind::Element {
                        prefix,
                        local,
                        decls,
                        attrs,
                        ..
                    } => {
                        s.push('<');
                        s.push_str(&qname(prefix, local));
                        for (p, u) in decls {
                            s.push_str(if p.is_empty() { " xmlns" } else { " xmlns:" });
                            s.push_str(p);
                            s.push_str("=\"");
                            escape_attribute(s, u);
                            s.push('"');
                        }
                        for a in attrs {
                            s.push(' ');
                            s.push_str(&qname(&a.prefix, &a.local));
                            s.push_str("=\"");
                            escape_attribute(s, &a.value);
                            s.push('"');
                        }
                        if node.children.is_empty() {
                            s.push_str("/>");
                        } else {
                            s.push('>');
                            let inner = format
                                && !node.children.iter().any(|c| {
                                    matches!(tree.nodes[*c as usize].kind, RKind::Text(_))
                                });
                            stack.push(Op::Close(i));
                            if inner {
                                stack.push(Op::Indent(level));
                            }
                            for c in node.children.iter().rev() {
                                stack.push(Op::Open(*c, level + 1, inner));
                                if inner {
                                    stack.push(Op::Indent(level + 1));
                                }
                            }
                        }
                    }
                    RKind::Text(t) => escape_text(s, t),
                    RKind::Comment(c) => {
                        s.push_str("<!--");
                        s.push_str(c);
                        s.push_str("-->");
                    }
                    RKind::Pi(t, d) => {
                        s.push_str("<?");
                        s.push_str(t);
                        if !d.is_empty() {
                            s.push(' ');
                            s.push_str(d);
                        }
                        s.push_str("?>");
                    }
                    RKind::Root => {
                        for c in node.children.iter().rev() {
                            stack.push(Op::Open(*c, level, format));
                        }
                    }
                }
            }
        }
        meter.reserve((s.len() - before) as u64)?;
    }
    Ok(())
}
