use super::Meter;
use crate::xml::{XmlAttr, XmlError, XmlEvent, XmlReader};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};

pub const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Root,
    Element,
    Attribute,
    Text,
    Comment,
    Pi,
    Namespace,
}

#[derive(Clone, Debug)]
struct Node {
    kind: Kind,
    parent: u32,
    end: u32,
    scope: u32,
    own: u32,
    ns: String,
    prefix: String,
    local: String,
    value: String,
    children: Vec<u32>,
    attributes: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeRef {
    doc: u32,
    node: u32,
    ns: u32,
}

#[derive(Debug)]
pub struct Document {
    id: u32,
    nodes: Vec<Node>,
    scopes: Vec<Vec<(String, String)>>,
    axes: Vec<Vec<(String, String)>>,
    ids: HashMap<String, u32>,
    roots: Vec<(u32, bool)>,
    trees: u32,
}

const NODE_BYTES: u64 = std::mem::size_of::<Node>() as u64 + 16;

fn new_node(kind: Kind, parent: u32, scope: u32) -> Node {
    Node {
        kind,
        parent,
        end: 0,
        scope,
        own: 0,
        ns: String::new(),
        prefix: String::new(),
        local: String::new(),
        value: String::new(),
        children: Vec::new(),
        attributes: Vec::new(),
    }
}

#[derive(Debug)]
pub enum ReadError<E> {
    Xml(XmlError),
    Meter(E),
}

fn is_ncname(v: &str) -> bool {
    let mut cs = v.chars();
    cs.next()
        .is_some_and(|c| c != ':' && crate::xml::is_name_start(c))
        && cs.all(|c| c != ':' && crate::xml::is_name_char(c))
}

fn index(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn is_xmlns(a: &XmlAttr) -> bool {
    a.ns == XMLNS_NS || (a.prefix.is_empty() && a.local == "xmlns")
}

pub type NewAttr = (String, String, String, String);

impl Document {
    fn empty() -> Document {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        Document {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            nodes: vec![new_node(Kind::Root, 0, 0)],
            scopes: vec![Vec::new()],
            axes: vec![Vec::new()],
            ids: HashMap::new(),
            roots: Vec::new(),
            trees: 0,
        }
    }

    fn push<M: Meter>(&mut self, parent: u32, mut n: Node, meter: &mut M) -> Result<u32, M::Error> {
        let bytes =
            NODE_BYTES + (n.ns.len() + n.prefix.len() + n.local.len() + n.value.len()) as u64;
        meter.reserve(bytes)?;
        meter.charge(1)?;
        let id = index(self.nodes.len());
        n.end = id + 1;
        self.nodes.push(n);
        if parent != id {
            match self.nodes[id as usize].kind {
                Kind::Attribute => self.nodes[parent as usize].attributes.push(id),
                _ => self.nodes[parent as usize].children.push(id),
            }
        }
        Ok(id)
    }

    fn open_element<M: Meter>(
        &mut self,
        parent: u32,
        name: (String, String, String),
        declared: Vec<(String, String)>,
        attrs: Vec<NewAttr>,
        register_ids: bool,
        meter: &mut M,
    ) -> Result<u32, M::Error> {
        let (ns, prefix, local) = name;
        let inherited = self.nodes[parent as usize].scope;
        let own = index(declared.len());
        let scope = if declared.is_empty() {
            inherited
        } else {
            let parent_list = &self.scopes[inherited as usize];
            meter.charge((declared.len() + parent_list.len()) as u64)?;
            let mut seen: HashSet<String> = HashSet::new();
            let mut list = Vec::with_capacity(declared.len() + parent_list.len());
            for (p, u) in declared.into_iter().chain(parent_list.iter().cloned()) {
                if seen.insert(p.clone()) {
                    list.push((p, u));
                }
            }
            let axis: Vec<(String, String)> = list
                .iter()
                .rev()
                .filter(|(_, u)| !u.is_empty())
                .cloned()
                .collect();
            let bytes: usize = list.iter().map(|(p, u)| 2 * (p.len() + u.len()) + 96).sum();
            meter.reserve(bytes as u64)?;
            self.scopes.push(list);
            self.axes.push(axis);
            index(self.scopes.len() - 1)
        };
        let mut n = new_node(Kind::Element, parent, scope);
        n.ns = ns;
        n.prefix = prefix;
        n.local = local;
        n.own = own;
        let id = self.push(parent, n, meter)?;
        for (ns, prefix, local, value) in attrs {
            if register_ids && ns == XML_NS && local == "id" && is_ncname(&value) {
                self.ids.entry(value.clone()).or_insert(id);
            }
            let mut at = new_node(Kind::Attribute, id, scope);
            at.ns = ns;
            at.prefix = prefix;
            at.local = local;
            at.value = value;
            self.push(id, at, meter)?;
        }
        Ok(id)
    }

    fn close(&mut self, id: u32) {
        let end = index(self.nodes.len());
        if let Some(n) = self.nodes.get_mut(id as usize) {
            n.end = end;
        }
    }

    fn add_text<M: Meter>(
        &mut self,
        parent: u32,
        s: String,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        if let Some(&last) = self.nodes[parent as usize].children.last()
            && self.nodes[last as usize].kind == Kind::Text
            && last + 1 == index(self.nodes.len())
        {
            meter.reserve(s.len() as u64)?;
            self.nodes[last as usize].value.push_str(&s);
            return Ok(());
        }
        let scope = self.nodes[parent as usize].scope;
        let mut n = new_node(Kind::Text, parent, scope);
        n.value = s;
        self.push(parent, n, meter).map(|_| ())
    }

    fn add_leaf<M: Meter>(
        &mut self,
        parent: u32,
        kind: Kind,
        local: String,
        value: String,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        let scope = self.nodes[parent as usize].scope;
        let mut n = new_node(kind, parent, scope);
        n.local = local;
        n.value = value;
        self.push(parent, n, meter).map(|_| ())
    }

    pub fn read<M: Meter>(text: String, meter: &mut M) -> Result<Document, ReadError<M::Error>> {
        Self::read_limited(text, usize::MAX, meter)
    }

    pub fn read_limited<M: Meter>(
        text: String,
        max_depth: usize,
        meter: &mut M,
    ) -> Result<Document, ReadError<M::Error>> {
        let mut d = Document::empty();
        let mut r = XmlReader::new(text);
        let mut open: Vec<u32> = vec![0];
        loop {
            let (line, col) = r.position();
            let Some(ev) = r.next().map_err(ReadError::Xml)? else {
                break;
            };
            let parent = open.last().copied().unwrap_or(0);
            match ev {
                XmlEvent::Text(s) | XmlEvent::Whitespace(s) | XmlEvent::CData(s) => {
                    if parent != 0 {
                        d.add_text(parent, s, meter).map_err(ReadError::Meter)?;
                    }
                }
                XmlEvent::Start {
                    prefix,
                    local,
                    ns,
                    attrs,
                    ..
                } => {
                    if open.len() > max_depth {
                        return Err(ReadError::Xml(XmlError {
                            message: format!(
                                "Excessive depth in document: {max_depth}, use XML_PARSE_HUGE option"
                            ),
                            line,
                            col,
                            fatal: true,
                        }));
                    }
                    let mut declared = Vec::new();
                    let mut plain = Vec::new();
                    for a in attrs {
                        if is_xmlns(&a) {
                            declared.push((
                                if a.prefix.is_empty() {
                                    String::new()
                                } else {
                                    a.local
                                },
                                a.value,
                            ));
                        } else {
                            plain.push((a.ns, a.prefix, a.local, a.value));
                        }
                    }
                    let id = d
                        .open_element(parent, (ns, prefix, local), declared, plain, true, meter)
                        .map_err(ReadError::Meter)?;
                    open.push(id);
                }
                XmlEvent::End { .. } => {
                    if open.len() > 1
                        && let Some(e) = open.pop()
                    {
                        d.close(e);
                    }
                }
                XmlEvent::Comment(s) => d
                    .add_leaf(parent, Kind::Comment, String::new(), s, meter)
                    .map_err(ReadError::Meter)?,
                XmlEvent::Pi { target, data } => d
                    .add_leaf(parent, Kind::Pi, target, data, meter)
                    .map_err(ReadError::Meter)?,
                XmlEvent::Declaration { .. } | XmlEvent::Doctype(_) => {}
            }
        }
        d.close(0);
        Ok(d)
    }

    pub fn fragment<M: Meter>(&mut self, meter: &mut M) -> Result<Fragment<'_>, M::Error> {
        self.new_root(false, meter)
    }

    pub fn tree<M: Meter>(&mut self, meter: &mut M) -> Result<Fragment<'_>, M::Error> {
        self.new_root(true, meter)
    }

    fn new_root<M: Meter>(&mut self, tree: bool, meter: &mut M) -> Result<Fragment<'_>, M::Error> {
        let id = index(self.nodes.len());
        let n = new_node(Kind::Root, id, 0);
        self.push(id, n, meter)?;
        meter.reserve(8)?;
        self.roots.push((id, tree));
        self.trees += u32::from(tree);
        Ok(Fragment {
            doc: self,
            open: vec![id],
        })
    }

    pub fn is_fragment(&self, r: NodeRef) -> bool {
        r.ns == 0
            && r.node != 0
            && self.n(r).kind == Kind::Root
            && !self
                .roots
                .binary_search_by_key(&r.node, |(i, _)| *i)
                .is_ok_and(|k| self.roots[k].1)
    }

    pub fn has_trees(&self) -> bool {
        self.trees > 0
    }

    pub fn root_of(&self, r: NodeRef) -> u32 {
        self.root_range(r).0
    }

    pub fn root_range(&self, r: NodeRef) -> (u32, u32) {
        let k = self.roots.partition_point(|(i, _)| *i <= r.node);
        let start = if k == 0 { 0 } else { self.roots[k - 1].0 };
        let end = match self.roots.get(k) {
            Some((i, _)) => *i,
            None => index(self.nodes.len()),
        };
        (start, end)
    }

    pub fn copy_to_tree<M: Meter>(
        &mut self,
        from: NodeRef,
        meter: &mut M,
    ) -> Result<NodeRef, M::Error> {
        enum Ev {
            Start(
                (String, String, String),
                Vec<(String, String)>,
                Vec<NewAttr>,
            ),
            End,
            Text(String),
            Comment(String),
            Pi(String, String),
        }
        let mut events: Vec<Ev> = Vec::new();
        let mut stack: Vec<(u32, bool)> = self.nodes[from.node as usize]
            .children
            .iter()
            .rev()
            .map(|c| (*c, false))
            .collect();
        while let Some((i, closing)) = stack.pop() {
            meter.charge(1)?;
            if closing {
                events.push(Ev::End);
                continue;
            }
            let n = &self.nodes[i as usize];
            meter.reserve(
                NODE_BYTES + (n.ns.len() + n.prefix.len() + n.local.len() + n.value.len()) as u64,
            )?;
            match n.kind {
                Kind::Element => {
                    let attrs = n
                        .attributes
                        .iter()
                        .map(|a| {
                            let a = &self.nodes[*a as usize];
                            (
                                a.ns.clone(),
                                a.prefix.clone(),
                                a.local.clone(),
                                a.value.clone(),
                            )
                        })
                        .collect();
                    let declared = self.scopes[n.scope as usize][..n.own as usize].to_vec();
                    events.push(Ev::Start(
                        (n.ns.clone(), n.prefix.clone(), n.local.clone()),
                        declared,
                        attrs,
                    ));
                    stack.push((i, true));
                    stack.extend(n.children.iter().rev().map(|c| (*c, false)));
                }
                Kind::Text => events.push(Ev::Text(n.value.clone())),
                Kind::Comment => events.push(Ev::Comment(n.value.clone())),
                Kind::Pi => events.push(Ev::Pi(n.local.clone(), n.value.clone())),
                Kind::Root | Kind::Attribute | Kind::Namespace => {}
            }
        }
        let mut t = self.tree(meter)?;
        for e in events {
            match e {
                Ev::Start(name, declared, attrs) => t.element(name, declared, attrs, meter)?,
                Ev::End => t.end(),
                Ev::Text(s) => t.text(s, meter)?,
                Ev::Comment(s) => t.comment(s, meter)?,
                Ev::Pi(target, data) => t.pi(target, data, meter)?,
            }
        }
        Ok(t.finish())
    }

    pub fn declared(&self, element: NodeRef) -> &[(String, String)] {
        if element.ns != 0 || self.n(element).kind != Kind::Element {
            return &[];
        }
        let n = self.n(element);
        &self.scopes[n.scope as usize][..n.own as usize]
    }

    fn at(&self, node: u32) -> NodeRef {
        NodeRef {
            doc: self.id,
            node,
            ns: 0,
        }
    }

    pub fn root(&self) -> NodeRef {
        self.at(0)
    }

    pub fn root_node(&self, r: NodeRef) -> NodeRef {
        self.at(self.root_of(r))
    }

    pub fn owns(&self, r: NodeRef) -> bool {
        r.doc == self.id
            && (r.node as usize) < self.nodes.len()
            && (r.ns == 0 || (r.ns as usize) <= self.namespace_count(self.at(r.node)))
    }

    fn n(&self, r: NodeRef) -> &Node {
        &self.nodes[r.node as usize]
    }

    pub fn kind(&self, r: NodeRef) -> Kind {
        if r.ns != 0 {
            Kind::Namespace
        } else {
            self.n(r).kind
        }
    }

    pub fn parent(&self, r: NodeRef) -> Option<NodeRef> {
        if r.ns != 0 {
            return Some(self.at(r.node));
        }
        match self.n(r).kind {
            Kind::Root => None,
            _ => Some(self.at(self.n(r).parent)),
        }
    }

    pub fn children(&self, r: NodeRef) -> impl Iterator<Item = NodeRef> + '_ {
        let list: &[u32] = if r.ns == 0 { &self.n(r).children } else { &[] };
        list.iter().map(|&c| self.at(c))
    }

    pub fn attributes(&self, r: NodeRef) -> impl Iterator<Item = NodeRef> + '_ {
        let list: &[u32] = if r.ns == 0 {
            &self.n(r).attributes
        } else {
            &[]
        };
        list.iter().map(|&c| self.at(c))
    }

    fn axis_list(&self, element: NodeRef) -> &[(String, String)] {
        if element.ns != 0 || self.n(element).kind != Kind::Element {
            return &[];
        }
        &self.axes[self.n(element).scope as usize]
    }

    pub fn namespace_count(&self, element: NodeRef) -> usize {
        if element.ns != 0 || self.n(element).kind != Kind::Element {
            return 0;
        }
        1 + self.axis_list(element).len()
    }

    fn namespace_at(&self, element: NodeRef, k: u32) -> (&str, &str) {
        if k == 1 {
            return ("xml", XML_NS);
        }
        self.axis_list(element)
            .get(k as usize - 2)
            .map_or(("", ""), |(p, u)| (p.as_str(), u.as_str()))
    }

    pub fn namespace_nodes(&self, element: NodeRef) -> impl Iterator<Item = NodeRef> + use<> {
        let count = index(self.namespace_count(element));
        let (doc, node) = (self.id, element.node);
        (1..=count).map(move |ns| NodeRef { doc, node, ns })
    }

    pub fn namespace_uri(&self, r: NodeRef) -> &str {
        match self.kind(r) {
            Kind::Element | Kind::Attribute => &self.n(r).ns,
            _ => "",
        }
    }

    pub fn local_name(&self, r: NodeRef) -> &str {
        match self.kind(r) {
            Kind::Element | Kind::Attribute | Kind::Pi => &self.n(r).local,
            Kind::Namespace => self.namespace_at(self.at(r.node), r.ns).0,
            _ => "",
        }
    }

    pub fn prefix(&self, r: NodeRef) -> &str {
        match self.kind(r) {
            Kind::Element | Kind::Attribute => &self.n(r).prefix,
            _ => "",
        }
    }

    pub fn qname(&self, r: NodeRef) -> String {
        let p = self.prefix(r);
        if p.is_empty() {
            self.local_name(r).to_string()
        } else {
            format!("{p}:{}", self.local_name(r))
        }
    }

    pub fn string_value_metered<M: Meter>(
        &self,
        r: NodeRef,
        meter: &mut M,
    ) -> Result<String, M::Error> {
        match self.kind(r) {
            Kind::Root | Kind::Element => {
                let range = r.node as usize..self.n(r).end as usize;
                meter.charge(range.len() as u64)?;
                let len: usize = self.nodes[range.clone()]
                    .iter()
                    .filter(|n| n.kind == Kind::Text)
                    .map(|n| n.value.len())
                    .sum();
                meter.reserve(len as u64)?;
                let mut out = String::with_capacity(len);
                for n in &self.nodes[range] {
                    if n.kind == Kind::Text {
                        out.push_str(&n.value);
                    }
                }
                Ok(out)
            }
            Kind::Namespace => {
                let u = self.namespace_at(self.at(r.node), r.ns).1;
                meter.reserve(u.len() as u64)?;
                Ok(u.to_string())
            }
            _ => {
                let v = &self.n(r).value;
                meter.reserve(v.len() as u64)?;
                Ok(v.clone())
            }
        }
    }

    pub fn string_value(&self, r: NodeRef) -> String {
        match self.string_value_metered(r, &mut super::Unmetered) {
            Ok(s) => s,
            Err(never) => match never {},
        }
    }

    pub fn lang<M: Meter>(&self, r: NodeRef, meter: &mut M) -> Result<Option<&str>, M::Error> {
        let mut cur = if r.ns == 0 && self.n(r).kind == Kind::Attribute {
            self.n(r).parent
        } else {
            r.node
        };
        loop {
            let n = &self.nodes[cur as usize];
            meter.charge(1 + n.attributes.len() as u64)?;
            if n.kind == Kind::Element {
                for &a in &n.attributes {
                    let a = &self.nodes[a as usize];
                    if a.ns == XML_NS && a.local == "lang" {
                        return Ok(Some(&a.value));
                    }
                }
            }
            if n.kind == Kind::Root {
                return Ok(None);
            }
            cur = n.parent;
        }
    }

    pub fn by_id(&self, ids: &[&str]) -> Vec<NodeRef> {
        let mut out: Vec<NodeRef> = ids
            .iter()
            .filter_map(|i| self.ids.get(*i))
            .map(|&n| self.at(n))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn by_id_in_tree(&self, r: NodeRef, ids: &[&str], work: &mut u64) -> Option<Vec<NodeRef>> {
        let (start, end) = self.root_range(r);
        let mut first: HashMap<&str, u32> = HashMap::new();
        for i in start + 1..end {
            *work += 1;
            let n = &self.nodes[i as usize];
            if n.kind == Kind::Attribute && n.ns == XML_NS && n.local == "id" {
                if !is_ncname(&n.value) {
                    return None;
                }
                first.entry(n.value.as_str()).or_insert(n.parent);
            }
        }
        let mut out: Vec<NodeRef> = ids
            .iter()
            .filter_map(|i| first.get(*i))
            .map(|&n| self.at(n))
            .collect();
        out.sort_unstable();
        out.dedup();
        Some(out)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    pub(super) fn arena_kind(&self, i: u32) -> Kind {
        self.nodes[i as usize].kind
    }

    pub(super) fn subtree_end(&self, i: u32) -> u32 {
        self.nodes[i as usize].end
    }

    pub(super) fn is_ancestor(&self, a: u32, b: u32) -> bool {
        a < b && b < self.nodes[a as usize].end
    }

    pub(super) fn arena(&self, i: u32) -> NodeRef {
        self.at(i)
    }

    pub(super) fn arena_index(r: NodeRef) -> u32 {
        r.node
    }
}

pub struct Fragment<'d> {
    doc: &'d mut Document,
    open: Vec<u32>,
}

impl Fragment<'_> {
    fn top(&self) -> u32 {
        self.open.last().copied().unwrap_or(0)
    }

    pub fn element<M: Meter>(
        &mut self,
        name: (String, String, String),
        declared: Vec<(String, String)>,
        attrs: Vec<NewAttr>,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        let id = self
            .doc
            .open_element(self.top(), name, declared, attrs, false, meter)?;
        self.open.push(id);
        Ok(())
    }

    pub fn end(&mut self) {
        if self.open.len() > 1
            && let Some(e) = self.open.pop()
        {
            self.doc.close(e);
        }
    }

    pub fn text<M: Meter>(&mut self, s: String, meter: &mut M) -> Result<(), M::Error> {
        self.doc.add_text(self.top(), s, meter)
    }

    pub fn comment<M: Meter>(&mut self, s: String, meter: &mut M) -> Result<(), M::Error> {
        self.doc
            .add_leaf(self.top(), Kind::Comment, String::new(), s, meter)
    }

    pub fn pi<M: Meter>(
        &mut self,
        target: String,
        data: String,
        meter: &mut M,
    ) -> Result<(), M::Error> {
        self.doc.add_leaf(self.top(), Kind::Pi, target, data, meter)
    }

    pub fn finish(mut self) -> NodeRef {
        while self.open.len() > 1 {
            self.end();
        }
        let root = self.open[0];
        self.doc.close(root);
        self.doc.at(root)
    }
}
