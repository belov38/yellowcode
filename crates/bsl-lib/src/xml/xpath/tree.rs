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
    axes: Vec<Vec<(String, String)>>,
    ids: HashMap<String, u32>,
}

const NODE_BYTES: u64 = std::mem::size_of::<Node>() as u64 + 16;

fn new_node(kind: Kind, parent: u32, scope: u32) -> Node {
    Node {
        kind,
        parent,
        end: 0,
        scope,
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

impl Document {
    pub fn read<M: Meter>(text: String, meter: &mut M) -> Result<Document, ReadError<M::Error>> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let mut r = XmlReader::new(text);
        let mut nodes = vec![new_node(Kind::Root, 0, 0)];
        let mut scopes: Vec<Vec<(String, String)>> = vec![Vec::new()];
        let mut axes: Vec<Vec<(String, String)>> = vec![Vec::new()];
        let mut ids: HashMap<String, u32> = HashMap::new();
        let mut open: Vec<u32> = vec![0];
        let mut pending_text: Option<u32> = None;
        let push = |nodes: &mut Vec<Node>,
                    mut n: Node,
                    meter: &mut M|
         -> Result<u32, ReadError<M::Error>> {
            let bytes =
                NODE_BYTES + (n.ns.len() + n.prefix.len() + n.local.len() + n.value.len()) as u64;
            meter.reserve(bytes).map_err(ReadError::Meter)?;
            meter.charge(1).map_err(ReadError::Meter)?;
            let id = index(nodes.len());
            n.end = id + 1;
            nodes.push(n);
            Ok(id)
        };
        while let Some(ev) = r.next().map_err(ReadError::Xml)? {
            let parent = open.last().copied().unwrap_or(0);
            let scope = nodes[parent as usize].scope;
            match ev {
                XmlEvent::Text(s) | XmlEvent::Whitespace(s) | XmlEvent::CData(s) => {
                    if parent == 0 {
                        continue;
                    }
                    if let Some(t) = pending_text {
                        meter.reserve(s.len() as u64).map_err(ReadError::Meter)?;
                        nodes[t as usize].value.push_str(&s);
                        continue;
                    }
                    let mut n = new_node(Kind::Text, parent, scope);
                    n.value = s;
                    let id = push(&mut nodes, n, meter)?;
                    nodes[parent as usize].children.push(id);
                    pending_text = Some(id);
                    continue;
                }
                XmlEvent::Start {
                    prefix,
                    local,
                    ns,
                    attrs,
                    ..
                } => {
                    let declared: Vec<(String, String)> = attrs
                        .iter()
                        .filter(|a| is_xmlns(a))
                        .map(|a| {
                            let p = if a.prefix.is_empty() {
                                String::new()
                            } else {
                                a.local.clone()
                            };
                            (p, a.value.clone())
                        })
                        .collect();
                    let scope = if declared.is_empty() {
                        scope
                    } else {
                        let parent = &scopes[scope as usize];
                        meter
                            .charge((declared.len() + parent.len()) as u64)
                            .map_err(ReadError::Meter)?;
                        let mut seen: HashSet<String> = HashSet::new();
                        let mut list = Vec::with_capacity(declared.len() + parent.len());
                        for (p, u) in declared.into_iter().chain(parent.iter().cloned()) {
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
                        let bytes: usize =
                            list.iter().map(|(p, u)| 2 * (p.len() + u.len()) + 96).sum();
                        meter.reserve(bytes as u64).map_err(ReadError::Meter)?;
                        scopes.push(list);
                        axes.push(axis);
                        index(scopes.len() - 1)
                    };
                    let mut n = new_node(Kind::Element, parent, scope);
                    n.ns = ns;
                    n.prefix = prefix;
                    n.local = local;
                    let id = push(&mut nodes, n, meter)?;
                    nodes[parent as usize].children.push(id);
                    for a in attrs {
                        if is_xmlns(&a) {
                            continue;
                        }
                        if a.ns == XML_NS && a.local == "id" && is_ncname(&a.value) {
                            ids.entry(a.value.clone()).or_insert(id);
                        }
                        let mut at = new_node(Kind::Attribute, id, scope);
                        at.ns = a.ns;
                        at.prefix = a.prefix;
                        at.local = a.local;
                        at.value = a.value;
                        let aid = push(&mut nodes, at, meter)?;
                        nodes[id as usize].attributes.push(aid);
                    }
                    open.push(id);
                }
                XmlEvent::End { .. } => {
                    if let Some(e) = open.pop() {
                        nodes[e as usize].end = index(nodes.len());
                    }
                }
                XmlEvent::Comment(s) => {
                    let mut n = new_node(Kind::Comment, parent, scope);
                    n.value = s;
                    let id = push(&mut nodes, n, meter)?;
                    nodes[parent as usize].children.push(id);
                }
                XmlEvent::Pi { target, data } => {
                    let mut n = new_node(Kind::Pi, parent, scope);
                    n.local = target;
                    n.value = data;
                    let id = push(&mut nodes, n, meter)?;
                    nodes[parent as usize].children.push(id);
                }
                XmlEvent::Declaration { .. } | XmlEvent::Doctype(_) => {}
            }
            pending_text = None;
        }
        nodes[0].end = index(nodes.len());
        Ok(Document {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            nodes,
            axes,
            ids,
        })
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
