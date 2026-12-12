use crate::Fail;
use crate::write::{self, Lines};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

type Node<'a, 'i> = roxmltree::Node<'a, 'i>;

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const V8: &str = "http://v8.1c.ru/8.1/data/core";
const XR: &str = "http://v8.1c.ru/8.3/xcf/readable";
const DCSSET: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";

type Key = Vec<Option<String>>;

#[derive(Debug, Deserialize)]
struct RawLeaf {
    #[serde(default, rename = "const", deserialize_with = "present")]
    constant: Option<Option<String>>,
    source: Option<String>,
    sources: Option<Vec<String>>,
    #[serde(default)]
    table: Vec<(serde_json::Value, Option<String>)>,
    #[serde(default)]
    identity: bool,
    #[serde(default, deserialize_with = "present")]
    default: Option<Option<String>>,
    #[serde(default)]
    refuse: bool,
    #[serde(default)]
    strict: bool,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Debug)]
enum Leaf {
    Refuse,
    Const(Option<String>),
    Table {
        sources: Vec<String>,
        table: Vec<(Key, Option<String>)>,
        identity: bool,
        default: Option<Option<String>>,
        strict: bool,
    },
}

#[derive(Debug, Deserialize)]
struct RawClass {
    order: Vec<String>,
    ext_order: Vec<String>,
    kind: Vec<Vec<Option<String>>>,
    lists: BTreeMap<String, String>,
    ext_events: BTreeSet<String>,
    pairs: BTreeSet<String>,
    ext_pairs: BTreeSet<String>,
    fixed: BTreeMap<String, String>,
    always: Vec<String>,
    absent: BTreeMap<String, Option<String>>,
    #[serde(default)]
    absent_refuse: BTreeSet<String>,
    leaves: BTreeMap<String, RawLeaf>,
}

struct Class {
    raw: RawClass,
    leaves: BTreeMap<String, Leaf>,
}

pub(crate) struct WForms {
    classes: BTreeMap<String, Class>,
    pairs: BTreeSet<String>,
    ext_pairs: BTreeSet<String>,
}

fn leaf_of(r: &RawLeaf) -> Result<Leaf, String> {
    if r.refuse {
        return Ok(Leaf::Refuse);
    }
    if let Some(c) = &r.constant {
        return Ok(Leaf::Const(c.clone()));
    }
    let sources = match (&r.source, &r.sources) {
        (Some(s), None) => vec![s.clone()],
        (None, Some(s)) if s.len() == 2 => s.clone(),
        _ => return Err("a leaf without a source".into()),
    };
    let mut table = Vec::new();
    for (k, v) in &r.table {
        let key: Key = match k {
            serde_json::Value::Null => vec![None],
            serde_json::Value::String(s) => vec![Some(s.clone())],
            serde_json::Value::Array(a) => a
                .iter()
                .map(|z| match z {
                    serde_json::Value::Null => Ok(None),
                    serde_json::Value::String(s) => Ok(Some(s.clone())),
                    _ => Err("a key of another type".to_string()),
                })
                .collect::<Result<_, _>>()?,
            _ => return Err("a key of another type".into()),
        };
        if key.len() != sources.len() {
            return Err("a key of another length".into());
        }
        table.push((key, v.clone()));
    }
    Ok(Leaf::Table {
        sources,
        table,
        identity: r.identity,
        default: r.default.clone(),
        strict: r.strict,
    })
}

static RULES: OnceLock<Result<WForms, String>> = OnceLock::new();

pub(crate) fn rules() -> Result<&'static WForms, crate::Error> {
    RULES
        .get_or_init(|| {
            let raw: BTreeMap<String, RawClass> =
                serde_json::from_str(include_str!("../data/wforms.json"))
                    .map_err(|e| e.to_string())?;
            let mut classes = BTreeMap::new();
            let (mut pairs, mut ext_pairs) = (BTreeSet::new(), BTreeSet::new());
            for (name, c) in raw {
                let mut leaves = BTreeMap::new();
                for (p, l) in &c.leaves {
                    leaves.insert(
                        p.clone(),
                        leaf_of(l).map_err(|e| format!("{name}.{p}: {e}"))?,
                    );
                }
                pairs.extend(c.pairs.iter().cloned());
                ext_pairs.extend(c.ext_pairs.iter().cloned());
                classes.insert(name, Class { raw: c, leaves });
            }
            Ok(WForms {
                classes,
                pairs,
                ext_pairs,
            })
        })
        .as_ref()
        .map_err(|e| crate::Error::Rules(format!("wforms: {e}")))
}

fn fail(what: impl Into<String>) -> Fail {
    Fail::rule(what)
}

fn local<'a>(n: Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn kids<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(|c| c.is_element())
}

fn text<'a>(n: Node<'a, '_>) -> &'a str {
    n.text().unwrap_or_default()
}

fn xsi<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attribute((XSI, name))
}

fn find_text<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    kids(n).find(|c| local(*c) == name).map(text)
}

fn find_v8<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    kids(n)
        .find(|c| c.tag_name().namespace() == Some(V8) && local(*c) == name)
        .map(text)
        .unwrap_or_default()
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

use write::eesc;

fn wrap(n: &str, body: Lines) -> Lines {
    let mut out = vec![format!("<{n}>")];
    out.extend(body.into_iter().map(|l| format!("  {l}")));
    out.push(format!("</{n}>"));
    out
}

fn indented(lines: Lines, by: &str) -> impl Iterator<Item = String> + '_ {
    lines.into_iter().map(move |l| format!("{by}{l}"))
}

fn retag(mut lines: Lines, n: &str) -> Lines {
    if let Some(f) = lines.first_mut() {
        *f = f.replacen("<value", &format!("<{n}"), 1);
    }
    if lines.len() > 1
        && let Some(l) = lines.last_mut()
    {
        *l = l.replace("</value>", &format!("</{n}>"));
    }
    lines
}

const NESTED: [(&str, &str); 6] = [
    ("ExtendedTooltip", "extendedTooltip"),
    ("ContextMenu", "contextMenu"),
    ("AutoCommandBar", "autoCommandBar"),
    ("SearchStringAddition", "searchStringAddition"),
    ("ViewStatusAddition", "viewStatusAddition"),
    ("SearchControlAddition", "searchControlAddition"),
];
const FLAGS: [(&str, &str); 4] = [
    ("userVisible", "UserVisible"),
    ("view", "View"),
    ("edit", "Edit"),
    ("use", "Use"),
];
const LISTS: [(&str, &str, &str); 3] = [
    ("attributes", "Attributes", "Attribute"),
    ("formCommands", "Commands", "Command"),
    ("parameters", "Parameters", "Parameter"),
];

fn scalars(x: Node) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for c in kids(x) {
        *counts.entry(local(c)).or_default() += 1;
    }
    for c in kids(x) {
        let typed_only = c
            .attributes()
            .all(|a| a.namespace() == Some(XSI) && a.name() == "type");
        if counts[local(c)] == 1 && kids(c).next().is_none() && typed_only {
            out.insert(local(c).to_string(), text(c).to_string());
        }
    }
    if let Some(p) = x.parent_element() {
        out.insert("@parent".into(), local(p).to_string());
    }
    for a in x.attributes() {
        if !matches!(a.name(), "name" | "id") {
            out.insert(format!("@{}", a.name()), a.value().to_string());
        }
    }
    for c in kids(x) {
        out.insert(format!("has:{}", local(c)), "1".into());
        for a in c.attributes().filter(|a| a.namespace().is_none()) {
            out.insert(format!("{}@{}", local(c), a.name()), a.value().to_string());
        }
        let mut gcounts: HashMap<&str, usize> = HashMap::new();
        for g in kids(c) {
            *gcounts.entry(local(g)).or_default() += 1;
        }
        for g in kids(c) {
            if gcounts[local(g)] == 1 && kids(g).next().is_none() && g.attributes().next().is_none()
            {
                out.insert(format!("{}/{}", local(c), local(g)), text(g).to_string());
            }
        }
    }
    let typ = kids(x).find(|c| local(*c) == "Type");
    if let Some(t) = typ {
        let types: Vec<&str> = kids(t)
            .filter(|z| matches!(local(*z), "Type" | "TypeSet"))
            .map(|z| text(z).trim())
            .collect();
        if kids(t).next().is_some() {
            out.insert("Type#".into(), types.join(" "));
        }
        let all = out.get("Type#").cloned().unwrap_or_default();
        let first = all.split(' ').next().unwrap_or_default();
        let head = first.split('.').next().unwrap_or_default();
        let head = match head.split_once(':') {
            Some((p, rest)) if dnp1(p) => format!("dNp1:{rest}"),
            _ => head.to_string(),
        };
        let more = if types.len() > 1 { "+more" } else { "" };
        out.insert("Type#head".into(), format!("{head}{more}"));
    }
    if local(x) == "Form" {
        let head = kids(x)
            .find(|c| local(*c) == "Attributes")
            .into_iter()
            .flat_map(kids)
            .filter(|a| find_text(*a, "MainAttribute") == Some("true"))
            .flat_map(|a| {
                kids(a)
                    .find(|c| local(*c) == "Type")
                    .into_iter()
                    .flat_map(kids)
            })
            .next()
            .map(|z| {
                text(z)
                    .trim()
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            });
        if let Some(h) = head {
            out.insert("Main#head".into(), h);
        }
    }
    if let Some(st) = kids(x).find(|c| local(*c) == "Settings") {
        out.insert(
            "Settings@type".into(),
            xsi(st, "type").unwrap_or_default().to_string(),
        );
    }
    out
}

fn dnp1(p: &str) -> bool {
    p.len() > 3
        && p.starts_with('d')
        && p.ends_with("p1")
        && p[1..p.len() - 2].bytes().all(|b| b.is_ascii_digit())
}

fn lists(x: Node) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    for c in kids(x) {
        if kids(c).next().is_some() && kids(c).all(|g| kids(g).next().is_none()) {
            let tags: BTreeSet<&str> = kids(c).map(local).collect();
            if tags.len() == 1 {
                let t = tags.into_iter().next().unwrap_or_default();
                out.insert(
                    format!("{}/{t}", local(c)),
                    kids(c).map(|g| text(g).trim().to_string()).collect(),
                );
            }
        }
    }
    out
}

fn consumes(leaf: &str, src: &str, l: &Leaf) -> bool {
    let base = norm(leaf.rsplit('/').next().unwrap_or_default());
    let name = norm(
        src.rsplit('/')
            .next()
            .unwrap_or_default()
            .trim_start_matches('@'),
    );
    if name == base || (base.len() > 4 && name.contains(&base)) {
        return true;
    }
    match l {
        Leaf::Table {
            sources,
            table,
            identity,
            ..
        } if sources.len() == 1 => {
            let present: Vec<&Option<String>> = table
                .iter()
                .filter(|(k, _)| k[0].is_some())
                .map(|(_, v)| v)
                .collect();
            let distinct: BTreeSet<&Option<String>> = present.iter().copied().collect();
            *identity || (!present.is_empty() && distinct.len() == present.len())
        }
        _ => false,
    }
}

struct Wr<'r> {
    w: &'r WForms,
    r: &'r crate::rules::Rules,
    form_types: &'r BTreeMap<String, String>,
    used: RefCell<HashMap<roxmltree::NodeId, BTreeSet<String>>>,
    cur: RefCell<Vec<roxmltree::NodeId>>,
    events: RefCell<HashMap<roxmltree::NodeId, BTreeSet<String>>>,
    lstr: RefCell<HashMap<roxmltree::NodeId, BTreeSet<String>>>,
    copies: RefCell<Vec<String>>,
}

impl<'r> Wr<'r> {
    fn child<'a, 'i>(&self, x: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
        let c = kids(x).find(|c| local(*c) == tag);
        if c.is_some() {
            self.used
                .borrow_mut()
                .entry(x.id())
                .or_default()
                .insert(tag.to_string());
        }
        c
    }

    fn mark(&self, x: roxmltree::NodeId, tag: &str) {
        self.used
            .borrow_mut()
            .entry(x)
            .or_default()
            .insert(tag.to_string());
    }

    fn prop<'a, 'i>(&self, x: Node<'a, 'i>, n: &str) -> Option<Node<'a, 'i>> {
        let cap = match n {
            "valueType" => "Type".to_string(),
            "itemValueType" => "Settings".to_string(),
            _ => {
                let mut c = n.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        };
        self.child(x, &cap)
            .or_else(|| kids(x).find(|z| local(*z).to_lowercase() == n.to_lowercase()))
    }

    fn mark_sources(&self, l: &Leaf, leaf: &str) {
        let Leaf::Table { sources, .. } = l else {
            return;
        };
        let Some(cur) = self.cur.borrow().last().copied() else {
            return;
        };
        for src in sources {
            if !leaf.is_empty() && !consumes(leaf, src, l) {
                continue;
            }
            let tag = src.strip_prefix("has:").unwrap_or(src);
            let tag = if tag.starts_with('@') {
                tag
            } else {
                tag.split(['/', '@', '#']).next().unwrap_or_default()
            };
            if !tag.is_empty() {
                self.mark(cur, tag);
            }
            let full = src.strip_prefix("has:").unwrap_or(src);
            if !full.starts_with('@') && full.contains('@') && !full.contains('/') {
                self.mark(cur, full);
            }
            let full = full.split(['@', '#']).next().unwrap_or_default();
            if full.contains('/') && !full.starts_with('@') {
                self.mark(cur, full);
            }
        }
    }

    fn value(
        &self,
        l: &Leaf,
        x: Node,
        xs: &HashMap<String, String>,
        leaf: &str,
    ) -> Result<Option<String>, Fail> {
        self.mark_sources(l, leaf);
        match l {
            Leaf::Refuse => Err(fail(format!("no rule for {leaf}"))),
            Leaf::Const(v) => Ok(v.clone()),
            Leaf::Table {
                sources,
                table,
                identity: _,
                default,
                strict,
            } => {
                let key: Key = sources.iter().map(|s| xs.get(s).cloned()).collect();
                for (s, k) in sources.iter().zip(&key) {
                    let s = s.strip_prefix("has:").unwrap_or(s);
                    if k.is_none()
                        && !s.starts_with('@')
                        && let Some((outer, inner)) = s.split_once('/')
                        && kids(x)
                            .filter(|z| local(*z) == outer)
                            .any(|z| kids(z).any(|g| local(g) == inner))
                    {
                        return Err(fail(format!("{s}: repeated or not a leaf")));
                    }
                }
                if let Some((_, v)) = table.iter().find(|(k, _)| *k == key) {
                    return Ok(v.clone());
                }
                if sources.len() == 1
                    && !strict
                    && let Some(k) = &key[0]
                {
                    if table
                        .iter()
                        .filter(|(kk, _)| kk[0].is_some())
                        .all(|(kk, v)| v.is_none() || *v == kk[0])
                    {
                        return Ok(Some(k.clone()));
                    }
                    if let Some(d) = default {
                        return Ok(d.clone());
                    }
                }
                Err(fail(format!("value {key:?} of {}", sources.join("+"))))
            }
        }
    }

    fn check_order(&self, cls: &str, c: &Class, names: &[&str], ext: bool) -> Result<(), Fail> {
        let (own, all) = if ext {
            (&c.raw.ext_pairs, &self.w.ext_pairs)
        } else {
            (&c.raw.pairs, &self.w.pairs)
        };
        for w in names.windows(2) {
            if w[0] == w[1] {
                continue;
            }
            let p = format!("{}>{}", w[0], w[1]);
            if !own.contains(&p) && !all.contains(&p) {
                return Err(fail(format!("order {cls}.{}/{}", w[0], w[1])));
            }
        }
        Ok(())
    }

    fn type_name(&self, c: Node) -> Result<String, Fail> {
        if let Ok(n) = write::type_name(self.r, c) {
            return Ok(n);
        }
        let el = format!("v8:{}", local(c));
        let mut v = text(c).trim().to_string();
        if let Some((pre, rest)) = v.split_once(':')
            && dnp1(pre)
            && c.lookup_namespace_uri(Some(pre))
                == Some("http://v8.1c.ru/8.1/data/enterprise/current-config")
        {
            v = format!("cfg:{rest}");
        }
        let inv = |val: &str| {
            self.form_types
                .iter()
                .find(|(_, f)| f.split_once('|') == Some((el.as_str(), val)))
                .map(|(k, _)| k.clone())
        };
        if let Some(k) = inv(&v) {
            return Ok(k.strip_prefix("cat:").unwrap_or(&k).to_string());
        }
        if let Some((head, rest)) = v.split_once('.')
            && let Some(k) = inv(head)
            && let Some(cat) = k.strip_prefix("cat:")
        {
            return Ok(format!("{cat}.{rest}"));
        }
        if local(c) == "Type"
            && let Some(rest) = v.strip_prefix("cfg:")
            && let Some((kind, name)) = rest.split_once('.')
            && kind.starts_with(|ch: char| ch.is_ascii_uppercase())
            && kind.chars().all(|ch| ch.is_ascii_alphabetic())
            && [
                "Object",
                "Ref",
                "Manager",
                "RecordSet",
                "RecordManager",
                "List",
            ]
            .iter()
            .any(|s| kind.ends_with(s))
            && !name.is_empty()
        {
            let kind = match kind {
                "ExternalDataProcessorObject" => "ExternalDataProcessor",
                k if k.starts_with("ExternalDataProcessor") || k.starts_with("ExternalReport") => {
                    return Err(fail(format!("type {el} {v}")));
                }
                k => k,
            };
            return Ok(format!("{kind}.{name}"));
        }
        Err(fail(format!("type {el} {v}")))
    }

    fn type_lines(&self, n: &str, v: Node) -> Result<Lines, Fail> {
        write::type_lines_by(n, v, &|c| self.type_name(c))
    }
}

fn lstr_lines(n: &str, v: Node) -> Result<Lines, Fail> {
    let mut out = Vec::new();
    for it in kids(v) {
        if it.tag_name().namespace() != Some(V8) || local(it) != "item" {
            return Err(fail(format!("local string {n}")));
        }
        out.push(format!("<{n}>"));
        out.push(format!("  <key>{}</key>", eesc(find_v8(it, "lang"))));
        out.push(format!("  <value>{}</value>", eesc(find_v8(it, "content"))));
        out.push(format!("</{n}>"));
    }
    Ok(out)
}

fn flag_lines(n: &str, v: Option<Node>) -> Result<Lines, Fail> {
    let Some(v) = v else {
        return Ok(vec![
            format!("<{n}>"),
            "  <common>true</common>".into(),
            format!("</{n}>"),
        ]);
    };
    let bool_text = |z: Node| matches!(text(z), "true" | "false");
    if v.attributes().next().is_some()
        || kids(v).any(|z| {
            z.tag_name().namespace() != Some(XR)
                || !matches!(local(z), "Common" | "Value")
                || kids(z).next().is_some()
                || !bool_text(z)
                || (local(z) == "Value" && !z.attributes().map(|a| a.name()).eq(["name"]))
                || (local(z) == "Common" && z.attributes().next().is_some())
        })
        || kids(v).filter(|z| local(*z) == "Common").count() > 1
    {
        return Err(fail(format!("{n}: flag of another shape")));
    }
    let common = find_text(v, "Common")
        .filter(|t| !t.is_empty())
        .unwrap_or("false");
    let mut body = Vec::new();
    if common == "true" {
        body.push(format!("  <common>{common}</common>"));
    }
    for val in kids(v).filter(|z| local(*z) == "Value") {
        body.push("  <for>".into());
        body.push(format!(
            "    <role>{}</role>",
            eesc(val.attribute("name").unwrap_or_default())
        ));
        if text(val) == "true" {
            body.push("    <value>true</value>".into());
        }
        body.push("  </for>".into());
    }
    if body.is_empty() {
        return Ok(vec![format!("<{n}/>")]);
    }
    let mut out = vec![format!("<{n}>")];
    out.extend(body);
    out.push(format!("</{n}>"));
    Ok(out)
}

fn path_lines(n: &str, t: &str) -> Lines {
    let t = t.strip_prefix('~').unwrap_or(t);
    vec![
        format!("<{n} xsi:type=\"form:DataPath\">"),
        format!("  <segments>{}</segments>", eesc(t)),
        format!("</{n}>"),
    ]
}

fn struct_lines(wr: &Wr, n: &str, v: Node) -> Result<Option<Lines>, Fail> {
    let names: Vec<&str> = kids(v).map(local).collect();
    if names.first() == Some(&"Ref")
        && names
            .iter()
            .all(|z| matches!(*z, "Ref" | "LoadTransparent"))
    {
        let r = find_text(v, "Ref").unwrap_or_default();
        return Ok(Some(vec![
            format!("<{n} xsi:type=\"core:PictureRef\">"),
            format!("  <picture>{}</picture>", eesc(r)),
            format!("</{n}>"),
        ]));
    }
    if names.first() == Some(&"Abs")
        && names
            .iter()
            .all(|z| matches!(*z, "Abs" | "LoadTransparent"))
        && names.iter().filter(|z| **z == "Abs").count() == 1
    {
        let file = find_text(v, "Abs").unwrap_or_default();
        let item = v
            .parent_element()
            .and_then(|x| x.attribute("name"))
            .unwrap_or_default();
        if !write::plain_name(file) || !write::plain_name(item) {
            return Err(fail("item picture of another shape"));
        }
        wr.copies.borrow_mut().push(format!("Items/{item}/{file}"));
        return Ok(Some(vec![format!("<{n} xsi:type=\"form:FormPicture\"/>")]));
    }
    let leaf = names.is_empty();
    if xsi(v, "nil") == Some("true") && leaf {
        return Ok(Some(vec![format!(
            "<{n} xsi:type=\"core:UndefinedValue\"/>"
        )]));
    }
    if n == "action" && leaf {
        return Ok(Some(vec![
            format!("<{n} xsi:type=\"form:FormCommandHandlerContainer\">"),
            "  <handler>".into(),
            format!("    <name>{}</name>", eesc(text(v))),
            "  </handler>".into(),
            format!("</{n}>"),
        ]));
    }
    if n.ends_with("Color") && leaf {
        return Ok(Some(retag(write::color_lines(text(v).trim())?, n)));
    }
    if local(v).ends_with("Font") || n == "font" {
        if !leaf {
            return Ok(None);
        }
        return Ok(Some(retag(write::font_lines(v)?, n)));
    }
    if n == "period" {
        if v.attributes().next().is_some()
            || kids(v).any(|z| {
                z.tag_name().namespace() != Some(V8)
                    || !matches!(local(z), "variant" | "startDate" | "endDate")
                    || kids(z).next().is_some()
            })
        {
            return Err(fail("period of another shape"));
        }
        let mut seen = BTreeSet::new();
        if !kids(v).all(|z| seen.insert(local(z))) {
            return Err(fail("period of another shape"));
        }
        let var = Some(find_v8(v, "variant"))
            .filter(|t| !t.is_empty())
            .unwrap_or("Custom");
        let mut body = Vec::new();
        if var != "Custom" {
            body.push(format!("  <variant>{}</variant>", eesc(var)));
        }
        for d in ["startDate", "endDate"] {
            let t = Some(find_v8(v, d))
                .filter(|t| !t.is_empty())
                .unwrap_or("0001-01-01T00:00:00");
            body.push(format!("  <{d}>{}</{d}>", eesc(t)));
        }
        let mut out = vec![format!("<{n}>")];
        out.extend(body);
        out.push(format!("</{n}>"));
        return Ok(Some(out));
    }
    let typed = xsi(v, "type").is_some_and(|t| t.starts_with("xs:") || t == "xr:MDObjectRef");
    if matches!(n, "minValue" | "maxValue") || (typed && leaf) {
        return Ok(Some(write::value_lines(n, v)?));
    }
    if n == "border"
        && v.attributes()
            .all(|a| a.namespace().is_none() && a.name() == "width")
        && (names.is_empty() || names == ["style"])
    {
        let st = find_text(v, "style")
            .filter(|t| !t.is_empty())
            .unwrap_or("WithoutBorder");
        let w = v
            .attribute("width")
            .filter(|t| !t.is_empty())
            .unwrap_or("0");
        let mut body = Vec::new();
        if st != "WithoutBorder" {
            body.push(format!("  <style>{}</style>", eesc(st)));
        }
        if w != "0" {
            body.push(format!("  <width>{}</width>", eesc(w)));
        }
        if body.is_empty() {
            return Ok(Some(vec![format!("<{n} xsi:type=\"core:BorderDef\"/>")]));
        }
        let mut out = vec![format!("<{n} xsi:type=\"core:BorderDef\">")];
        out.extend(body);
        out.push(format!("</{n}>"));
        return Ok(Some(out));
    }
    if matches!(n, "valueType" | "availableTypes" | "itemValueType") {
        return Ok(Some(wr.type_lines(n, v)?));
    }
    Ok(None)
}

fn cmi_lines(wr: &Wr, v: Option<Node>) -> Result<Lines, Fail> {
    let unique = |n: Node| {
        let mut seen = BTreeSet::new();
        kids(n).all(|z| seen.insert(local(z)))
    };
    if let Some(v) = v
        && (kids(v).any(|z| {
            !matches!(local(z), "NavigationPanel" | "CommandBar") || z.attributes().next().is_some()
        }) || v.attributes().next().is_some()
            || !unique(v)
            || v.descendants()
                .filter(|z| z.is_element() && local(*z) == "Item")
                .any(|it| {
                    !unique(it)
                        || it.attributes().next().is_some()
                        || kids(it).any(|f| {
                            f.attributes().next().is_some()
                                || (local(f) != "Visible" && kids(f).next().is_some())
                        })
                }))
    {
        return Err(fail("form command interface of another shape"));
    }
    let mut out = vec!["<commandInterface>".to_string()];
    for (sec, tag) in [
        ("navigationPanel", "NavigationPanel"),
        ("commandBar", "CommandBar"),
    ] {
        let recs: Vec<Node> = v
            .and_then(|v| wr.child(v, tag))
            .map(|x| kids(x).collect())
            .unwrap_or_default();
        if recs.is_empty() {
            out.push(format!("  <{sec}/>"));
            continue;
        }
        out.push(format!("  <{sec}>"));
        for r in recs {
            let known = [
                "Command",
                "Type",
                "CommandGroup",
                "Index",
                "DefaultVisible",
                "Visible",
            ];
            if local(r) != "Item" || kids(r).any(|z| !known.contains(&local(z))) {
                return Err(fail("form command interface record"));
            }
            let mut body = vec![format!(
                "<command>{}</command>",
                eesc(find_text(r, "Command").unwrap_or_default())
            )];
            let t = find_text(r, "Type")
                .filter(|t| !t.is_empty())
                .unwrap_or("Auto");
            if t != "Auto" {
                body.push(format!("<type>{}</type>", eesc(t)));
            }
            let g = find_text(r, "CommandGroup").filter(|t| !t.is_empty());
            if let Some(g) = g {
                body.push(format!("<group>{}</group>", eesc(g)));
            }
            let i = find_text(r, "Index")
                .filter(|t| !t.is_empty())
                .unwrap_or("0");
            if g.is_some() || i != "0" {
                body.push(format!("<index>{}</index>", eesc(i)));
            }
            let dv = find_text(r, "DefaultVisible");
            let vis = kids(r).find(|z| local(*z) == "Visible");
            match (dv, vis) {
                (Some("false"), None) => body.extend([
                    "<userVisible>".into(),
                    "  <common>true</common>".into(),
                    "</userVisible>".into(),
                ]),
                (Some("false"), Some(vis)) => {
                    if kids(vis).any(|z| local(z) != "Common")
                        || find_text(vis, "Common") != Some("false")
                    {
                        return Err(fail("form command interface visibility"));
                    }
                    body.push("<userVisible/>".into());
                }
                (Some(_), _) => return Err(fail("form command interface default visibility")),
                (None, Some(_)) => {
                    return Err(fail("form command interface visibility without default"));
                }
                (None, None) => {}
            }
            out.push("    <cmiFragmentRecord>".into());
            out.extend(indented(body, "      "));
            out.push("    </cmiFragmentRecord>".into());
        }
        out.push(format!("  </{sec}>"));
    }
    out.push("</commandInterface>".into());
    Ok(out)
}

fn dcs_lstr_lines(n: &str, v: Node) -> Result<Lines, Fail> {
    if xsi(v, "type") == Some("xs:string") && kids(v).next().is_none() {
        return Ok(vec![
            format!("<{n}>"),
            format!("  <value>{}</value>", eesc(text(v))),
            format!("</{n}>"),
        ]);
    }
    if xsi(v, "type") != Some("v8:LocalStringType") {
        return Err(fail("dcs title type"));
    }
    let mut out = vec![format!("<{n}>"), "  <localValue>".into()];
    for it in kids(v) {
        if it.tag_name().namespace() != Some(V8) || local(it) != "item" {
            return Err(fail("dcs title shape"));
        }
        out.push("    <content>".into());
        out.push(format!("      <key>{}</key>", eesc(find_v8(it, "lang"))));
        out.push(format!(
            "      <value>{}</value>",
            eesc(find_v8(it, "content"))
        ));
        out.push("    </content>".into());
    }
    out.push("  </localValue>".into());
    out.push(format!("</{n}>"));
    Ok(out)
}

fn dl_field(f: Node) -> Result<Lines, Fail> {
    if xsi(f, "type") != Some("dcssch:DataSetFieldField") {
        return Err(fail(format!(
            "dynamic list field {}",
            xsi(f, "type").unwrap_or_default()
        )));
    }
    let mut body = Vec::new();
    for z in kids(f) {
        let n = local(z);
        match n {
            "dataPath" | "field" if kids(z).next().is_none() => {
                body.push(format!("<{n}>{}</{n}>", eesc(text(z))))
            }
            "title" => body.extend(dcs_lstr_lines("title", z)?),
            "useRestriction" | "attributeUseRestriction" => {
                if kids(z).any(|k| !matches!(local(k), "field" | "condition" | "group" | "order")) {
                    return Err(fail("dcs restriction shape"));
                }
                body.push(format!("<{n}>"));
                for k in kids(z) {
                    body.push(format!("  <{0}>{1}</{0}>", local(k), eesc(text(k))));
                }
                body.push(format!("</{n}>"));
            }
            _ => return Err(fail(format!("dynamic list field part {n}"))),
        }
    }
    let mut out =
        vec!["<fields xsi:type=\"schema:DataCompositionSchemaDataSetField\">".to_string()];
    out.extend(indented(body, "  "));
    out.push("</fields>".into());
    Ok(out)
}

fn dl_parameter(wr: &Wr, f: Node) -> Result<Lines, Fail> {
    let mut body = Vec::new();
    for z in kids(f) {
        match local(z) {
            "name" => body.push(format!("<name>{}</name>", eesc(text(z)))),
            "title" => body.extend(dcs_lstr_lines("title", z)?),
            "valueType" => body.extend(wr.type_lines("valueType", z)?),
            "value" => match xsi(z, "type") {
                Some("v8:UUID") => body.push(format!(
                    "<values xsi:type=\"core:UuidValue\" value=\"{}\"/>",
                    eesc(text(z))
                )),
                Some("xs:string") if text(z).is_empty() => body.extend([
                    "<values xsi:type=\"core:StringValue\">".to_string(),
                    "  <value></value>".into(),
                    "</values>".into(),
                ]),
                _ => body.extend(write::value_lines("values", z)?),
            },
            "useRestriction" => {
                if text(z) != "false" {
                    body.push(format!(
                        "<useRestriction>{}</useRestriction>",
                        eesc(text(z))
                    ));
                }
            }
            n @ ("valueListAllowed" | "availableAsField") => {
                body.push(format!("<{n}>{}</{n}>", eesc(text(z))))
            }
            n => return Err(fail(format!("dynamic list parameter part {n}"))),
        }
    }
    Ok(wrap("parameters", body))
}

fn des_time_body(v: Node) -> Result<Lines, Fail> {
    if xsi(v, "type") != Some("FormChoiceListDesTimeValue")
        || kids(v).any(|z| !matches!(local(z), "Presentation" | "Value"))
    {
        return Err(fail("design time value shape"));
    }
    let mut body = Vec::new();
    if let Some(pr) = kids(v).find(|z| local(*z) == "Presentation") {
        for it in kids(pr) {
            if it.tag_name().namespace() != Some(V8) || local(it) != "item" {
                return Err(fail("presentation shape"));
            }
            body.push("<presentation>".into());
            body.push(format!("  <key>{}</key>", eesc(find_v8(it, "lang"))));
            body.push(format!("  <value>{}</value>", eesc(find_v8(it, "content"))));
            body.push("</presentation>".into());
        }
    }
    if let Some(val) = kids(v).find(|z| local(*z) == "Value") {
        body.extend(write::value_lines("value", val)?);
    }
    Ok(body)
}

fn item_with_value<'a, 'i>(it: Node<'a, 'i>) -> Result<Node<'a, 'i>, Fail> {
    let names: Vec<&str> = kids(it).map(local).collect();
    if local(it) != "Item" || names != ["Presentation", "CheckState", "Value"] {
        return Err(fail("list item shape"));
    }
    let pr = kids(it).next().ok_or_else(|| fail("list item shape"))?;
    if kids(pr).next().is_some() || find_text(it, "CheckState") != Some("0") {
        return Err(fail("list item presentation"));
    }
    kids(it).nth(2).ok_or_else(|| fail("list item shape"))
}

impl Wr<'_> {
    fn element(&self, cls: &str, x: Node, tag: &str, attrs: &str) -> Result<Lines, Fail> {
        let c = self
            .w
            .classes
            .get(cls)
            .ok_or_else(|| fail(format!("class {cls}")))?;
        let xs = scalars(x);
        if let Some(k) = c.raw.always.iter().find(|k| !xs.contains_key(*k)) {
            return Err(fail(format!(
                "absent {cls}.{}",
                k.strip_prefix("has:").unwrap_or(k)
            )));
        }
        let direct: BTreeSet<String> = kids(x)
            .find(|z| local(*z) == "Events")
            .into_iter()
            .flat_map(kids)
            .filter_map(|e| e.attribute("name"))
            .filter(|n| !c.raw.ext_events.contains(*n))
            .map(str::to_string)
            .collect();
        self.cur.borrow_mut().push(x.id());
        let result = (|| -> Result<Lines, Fail> {
            let mut body = Vec::new();
            let mut emitted = Vec::new();
            for n in &c.raw.order {
                if let Some(got) = self.emit(cls, c, x, &xs, n, "", &direct)?
                    && !got.is_empty()
                {
                    emitted.push(n.as_str());
                    body.extend(got);
                }
            }
            self.check_order(cls, c, &emitted, false)?;
            Ok(body)
        })();
        self.cur.borrow_mut().pop();
        let body = result?;
        let skip: &[&str] = if cls == "Form" {
            &["name", "id", "version"]
        } else {
            &["name", "id"]
        };
        let mut props: BTreeSet<String> = kids(x).map(|z| local(z).to_string()).collect();
        props.extend(
            x.attributes()
                .filter(|a| a.namespace().is_none() && !skip.contains(&a.name()))
                .map(|a| format!("@{}", a.name())),
        );
        let used = self.used.borrow().get(&x.id()).cloned().unwrap_or_default();
        let mut seen = BTreeSet::new();
        if let Some(z) = kids(x).find(|z| !seen.insert(local(*z))) {
            return Err(fail(format!("{cls}.{}: given twice", local(z))));
        }
        let lstr = self.lstr.borrow().get(&x.id()).cloned().unwrap_or_default();
        for z in kids(x).filter(|z| lstr.contains(local(*z))) {
            for a in z.attributes() {
                let key = format!("{}@{}", local(z), a.name());
                let fixed = c.raw.fixed.get(&key).map(String::as_str) == Some(a.value());
                if a.namespace().is_some() || !(used.contains(&key) || fixed) {
                    return Err(fail(format!("{cls}.{}: attribute {}", local(z), a.name())));
                }
            }
        }
        if let Some(ev) = kids(x).find(|z| local(*z) == "Events") {
            if ev.attributes().next().is_some() {
                return Err(fail(format!("{cls}: events with attributes")));
            }
            let written = self
                .events
                .borrow()
                .get(&x.id())
                .cloned()
                .unwrap_or_default();
            for e in kids(ev) {
                let name = e.attribute("name").unwrap_or_default();
                if local(e) != "Event"
                    || e.attributes()
                        .any(|a| a.name() != "name" || a.namespace().is_some())
                    || kids(e).next().is_some()
                    || !written.contains(name)
                {
                    return Err(fail(format!("{cls}: event {name} not written")));
                }
            }
        }
        for z in kids(x) {
            let t = local(z);
            let marked = used
                .iter()
                .any(|u| u.strip_prefix(t).is_some_and(|r| r.starts_with('/')));
            if !(marked || (t == "Settings" && xsi(z, "type") != Some("v8:TypeDescription"))) {
                continue;
            }
            if t == "Settings"
                && z.attributes()
                    .any(|a| !(a.namespace() == Some(XSI) && a.name() == "type"))
            {
                return Err(fail(format!("{cls}.Settings: attributes")));
            }
            if t == "Settings" && xsi(z, "type") == Some("v8:TypeDescription") {
                continue;
            }
            let mut parts = BTreeSet::new();
            for g in kids(z) {
                let gt = local(g);
                let again = !parts.insert(gt);
                let key = format!("{t}/{gt}");
                let taken = match (t, gt) {
                    ("Settings", "ListSettings") => !again,
                    ("Settings", "Field" | "Parameter") => used.contains(&key),
                    _ => {
                        !again
                            && (used.contains(&key)
                                || (c
                                    .raw
                                    .fixed
                                    .get(&key)
                                    .is_some_and(|f| xs.get(&key) == Some(f))))
                    }
                };
                if !taken {
                    return Err(fail(format!("unused {cls}.{key}")));
                }
            }
        }
        for t in props.difference(&used) {
            let left = match c.raw.fixed.get(t) {
                None => true,
                Some(f) => xs.get(t) != Some(f),
            };
            if left {
                return Err(fail(format!("unused {cls}.{t}")));
            }
        }
        if cls == "Form" {
            return Ok(body);
        }
        if body.is_empty() {
            return Ok(vec![format!("<{tag}{attrs}/>")]);
        }
        let mut out = vec![format!("<{tag}{attrs}>")];
        out.extend(indented(body, "  "));
        out.push(format!("</{tag}>"));
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn emit(
        &self,
        cls: &str,
        c: &Class,
        x: Node,
        xs: &HashMap<String, String>,
        n: &str,
        prefix: &str,
        events: &BTreeSet<String>,
    ) -> Result<Option<Lines>, Fail> {
        let name = x.attribute("name");
        let path = format!("{prefix}{n}");
        let lines: Lines = match n {
            "name" if name.is_some() => {
                let nm = name.unwrap_or_default();
                let nm = if nm.is_empty()
                    && cls == "AutoCommandBar"
                    && x.parent_element().map(local) == Some("Form")
                {
                    "FormCommandBar"
                } else {
                    nm
                };
                vec![format!("<name>{}</name>", eesc(nm))]
            }
            "id" if x.attribute("id").is_some() => {
                vec![format!(
                    "<id>{}</id>",
                    eesc(x.attribute("id").unwrap_or_default())
                )]
            }
            "items" => {
                let mut out = Vec::new();
                if let Some(ci) = self.child(x, "ChildItems") {
                    for it in kids(ci) {
                        let k = self
                            .w
                            .classes
                            .get(local(it))
                            .and_then(|k| k.raw.kind.first())
                            .and_then(|k| k.first().cloned().flatten())
                            .ok_or_else(|| fail(format!("item kind {}", local(it))))?;
                        out.extend(self.element(
                            local(it),
                            it,
                            "items",
                            &format!(" xsi:type=\"{k}\""),
                        )?);
                    }
                }
                out
            }
            _ if NESTED.iter().any(|(_, e)| *e == n) => {
                let (xn, _) = NESTED
                    .iter()
                    .find(|(_, e)| *e == n)
                    .copied()
                    .unwrap_or_default();
                match self.child(x, xn) {
                    Some(z) => self.element(xn, z, n, "")?,
                    None => return Ok(None),
                }
            }
            "handlers" => {
                let mut out = Vec::new();
                if let Some(ev) = self.child(x, "Events") {
                    for e in kids(ev) {
                        let en = e.attribute("name").unwrap_or_default();
                        if events.contains(en) {
                            self.events
                                .borrow_mut()
                                .entry(x.id())
                                .or_default()
                                .insert(en.to_string());
                            out.extend([
                                "<handlers>".to_string(),
                                format!("  <event>{}</event>", eesc(en)),
                                format!("  <name>{}</name>", eesc(text(e))),
                                "</handlers>".into(),
                            ]);
                        }
                    }
                }
                out
            }
            _ if prefix.is_empty() && c.raw.lists.contains_key(n) => {
                let src = &c.raw.lists[n];
                let outer = src.split('/').next().unwrap_or_default();
                match lists(x).get(src) {
                    Some(v) => {
                        self.mark(x.id(), outer);
                        v.iter()
                            .map(|t| format!("<{n}>{}</{n}>", eesc(t)))
                            .collect()
                    }
                    None => Vec::new(),
                }
            }
            _ if FLAGS.iter().any(|(e, d)| {
                *e == n && !self.child(x, d).is_some_and(|z| kids(z).next().is_none())
            }) =>
            {
                let (_, d) = FLAGS
                    .iter()
                    .find(|(e, _)| *e == n)
                    .copied()
                    .unwrap_or_default();
                let v = self.child(x, d);
                if v.is_none() {
                    let l = c
                        .leaves
                        .get(&format!("@flag:{n}"))
                        .ok_or_else(|| fail(format!("{cls} flag {n}")))?;
                    if self.value(l, x, xs, "@")?.is_none() {
                        return Ok(None);
                    }
                }
                flag_lines(n, v)?
            }
            _ if cls == "Form" && LISTS.iter().any(|(e, _, _)| *e == n) => {
                let (_, d, item) = LISTS
                    .iter()
                    .find(|(e, _, _)| *e == n)
                    .copied()
                    .unwrap_or_default();
                let mut out = Vec::new();
                if let Some(lst) = self.child(x, d) {
                    for z in kids(lst) {
                        out.extend(self.element(item, z, n, "")?);
                    }
                }
                out
            }
            "extInfo" => {
                let l = c
                    .leaves
                    .get("@extInfo")
                    .ok_or_else(|| fail(format!("{cls} extInfo type")))?;
                let Some(t) = self.value(l, x, xs, "@")? else {
                    return Ok(None);
                };
                let mut body = Vec::new();
                let mut emitted = Vec::new();
                for m in &c.raw.ext_order {
                    if let Some(got) = self.emit(cls, c, x, xs, m, "extInfo/", &c.raw.ext_events)?
                        && !got.is_empty()
                    {
                        emitted.push(m.as_str());
                        body.extend(got);
                    }
                }
                self.check_order(cls, c, &emitted, true)?;
                if body.is_empty() {
                    vec![format!("<extInfo xsi:type=\"{}\"/>", eesc(&t))]
                } else {
                    let mut out = vec![format!("<extInfo xsi:type=\"{}\">", eesc(&t))];
                    out.extend(indented(body, "  "));
                    out.push("</extInfo>".into());
                    out
                }
            }
            "notDefaultUseAlwaysAttributes" | "settingsSavedData" => {
                let d = if n == "settingsSavedData" {
                    "Save"
                } else {
                    "UseAlways"
                };
                let mut out = Vec::new();
                if let Some(v) = self.child(x, d) {
                    for f in kids(v) {
                        if local(f) != "Field" || kids(f).next().is_some() {
                            return Err(fail(format!("{n} shape")));
                        }
                        out.extend(path_lines(n, text(f)));
                    }
                }
                out
            }
            "fields" | "parameters" | "calculatedFields"
                if cls == "Attribute" && prefix == "extInfo/" =>
            {
                let mut out = Vec::new();
                if let Some(st) = self.child(x, "Settings") {
                    for f in kids(st) {
                        match (n, local(f)) {
                            ("fields", "Field") => {
                                self.mark(x.id(), "Settings/Field");
                                out.extend(dl_field(f)?)
                            }
                            ("parameters", "Parameter") => {
                                self.mark(x.id(), "Settings/Parameter");
                                out.extend(dl_parameter(self, f)?)
                            }
                            ("calculatedFields", "CalculatedField") => {
                                return Err(fail("calculated field"));
                            }
                            _ => {}
                        }
                    }
                }
                out
            }
            "mobileDeviceCommandBarContent" => {
                let mut out = Vec::new();
                if let Some(v) = self.child(x, "MobileDeviceCommandBarContent") {
                    for it in kids(v) {
                        out.extend(wrap(n, write::value_lines("value", item_with_value(it)?)?));
                    }
                }
                out
            }
            "choiceParameters" => {
                let mut out = Vec::new();
                if let Some(v) = self.child(x, "ChoiceParameters") {
                    for it in kids(v) {
                        let names: Vec<&str> = kids(it).map(local).collect();
                        let attrs: Vec<&str> = it.attributes().map(|a| a.name()).collect();
                        if local(it) != "item" || names != ["value"] || attrs != ["name"] {
                            return Err(fail("choice parameter shape"));
                        }
                        let val = kids(it)
                            .next()
                            .ok_or_else(|| fail("choice parameter shape"))?;
                        let body = des_time_body(val)?;
                        let mut inner = vec![format!(
                            "<name>{}</name>",
                            eesc(it.attribute("name").unwrap_or_default())
                        )];
                        if body.is_empty() {
                            inner.push(
                                "<value xsi:type=\"form:FormChoiceListDesTimeValue\"/>".into(),
                            );
                        } else {
                            inner.push(
                                "<value xsi:type=\"form:FormChoiceListDesTimeValue\">".into(),
                            );
                            inner.extend(indented(body, "  "));
                            inner.push("</value>".into());
                        }
                        out.extend(wrap(n, inner));
                    }
                }
                out
            }
            "choiceParameterLinks" => {
                let mut out = Vec::new();
                if let Some(v) = self.child(x, "ChoiceParameterLinks") {
                    for it in kids(v) {
                        let names: Vec<&str> = kids(it).map(local).collect();
                        if local(it) != "Link" || names != ["Name", "DataPath", "ValueChange"] {
                            return Err(fail("choice parameter link shape"));
                        }
                        let mut body = vec![format!(
                            "<name>{}</name>",
                            eesc(find_text(it, "Name").unwrap_or_default())
                        )];
                        body.extend(path_lines(
                            "datapath",
                            find_text(it, "DataPath").unwrap_or_default(),
                        ));
                        let ch = find_text(it, "ValueChange")
                            .filter(|t| !t.is_empty())
                            .unwrap_or("Clear");
                        if ch != "Clear" {
                            body.push(format!("<changeMode>{}</changeMode>", eesc(ch)));
                        }
                        out.extend(wrap(n, body));
                    }
                }
                out
            }
            "typeLink" => {
                let Some(v) = self.child(x, "TypeLink") else {
                    return Ok(None);
                };
                let names: Vec<&str> = kids(v).map(local).collect();
                if names != ["DataPath", "LinkItem"] {
                    return Err(fail("type link shape"));
                }
                let li = find_text(v, "LinkItem")
                    .filter(|t| !t.is_empty())
                    .unwrap_or("0");
                let mut body = Vec::new();
                if li != "0" {
                    body.push(format!("<linkItem>{}</linkItem>", eesc(li)));
                }
                body.extend(path_lines(
                    "datapath",
                    find_text(v, "DataPath").unwrap_or_default(),
                ));
                wrap(n, body)
            }
            "choiceList" => {
                let mut out = Vec::new();
                if let Some(v) = self.child(x, "ChoiceList") {
                    for it in kids(v) {
                        out.extend(wrap(n, des_time_body(item_with_value(it)?)?));
                    }
                }
                out
            }
            "commandInterface" if cls == "Form" => {
                let v = self.child(x, "CommandInterface");
                cmi_lines(self, v)?
            }
            "columns" if cls == "Attribute" => {
                let mut out = Vec::new();
                let mut adds = Vec::new();
                if let Some(lst) = self.child(x, "Columns") {
                    for z in kids(lst) {
                        match local(z) {
                            "Column" => out.extend(self.element("Column", z, "columns", "")?),
                            "AdditionalColumns" => adds.push(z),
                            _ => return Err(fail("attribute columns shape")),
                        }
                    }
                }
                for a in adds {
                    let attrs: Vec<&str> = a.attributes().map(|z| z.name()).collect();
                    if attrs != ["table"] {
                        return Err(fail("additional columns shape"));
                    }
                    let mut body =
                        path_lines("tablePath", a.attribute("table").unwrap_or_default());
                    for z in kids(a) {
                        if local(z) != "Column" {
                            return Err(fail("additional columns item"));
                        }
                        body.extend(self.element("Column", z, "columns", "")?);
                    }
                    out.extend(wrap("additionalColumns", body));
                }
                out
            }
            "valueType" | "availableTypes" => match self.prop(x, n) {
                Some(v) => self.type_lines(n, v)?,
                None => return Ok(None),
            },
            "itemValueType" => match self.child(x, "Settings") {
                None if xs.get("Type#head").map(String::as_str) == Some("v8:ValueListType") => {
                    vec!["<itemValueType/>".into()]
                }
                None => return Ok(None),
                Some(v) if xsi(v, "type") != Some("v8:TypeDescription") => return Ok(None),
                Some(v) => self.type_lines(n, v)?,
            },
            _ => {
                if let Some(l) = c.leaves.get(&path) {
                    match self.value(l, x, xs, &path)? {
                        Some(v) if v.is_empty() => vec![format!("<{n}/>")],
                        Some(v) => vec![format!("<{n}>{}</{n}>", eesc(&v))],
                        None => return Ok(None),
                    }
                } else {
                    let Some(v) = self.prop(x, n) else {
                        if c.raw.absent_refuse.contains(&path) {
                            return Err(fail(format!("no rule for {cls}.{path}")));
                        }
                        return Ok(match c.raw.absent.get(&path) {
                            Some(Some(d)) => Some(d.split('\n').map(str::to_string).collect()),
                            _ => None,
                        });
                    };
                    let has_kids = kids(v).next().is_some();
                    if has_kids
                        && kids(v)
                            .all(|z| z.tag_name().namespace() == Some(V8) && local(z) == "item")
                    {
                        self.lstr
                            .borrow_mut()
                            .entry(x.id())
                            .or_default()
                            .insert(local(v).to_string());
                        lstr_lines(n, v)?
                    } else if !has_kids
                        && text(v).trim().is_empty()
                        && v.attributes().map(|a| a.name()).eq(["formatted"])
                    {
                        return Ok(None);
                    } else if n.ends_with("DataPath") || n == "dataPath" {
                        path_lines(n, text(v))
                    } else {
                        struct_lines(self, n, v)
                            .map_err(|Fail(e)| fail(format!("{cls}.{path}: {e}")))?
                            .ok_or_else(|| fail(format!("{cls}.{path}")))?
                    }
                }
            }
        };
        Ok(Some(lines))
    }
}

const DCSS_HEAD: &str = "<Settings xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">";

fn dcss_markup(m: &str) -> Result<String, Fail> {
    let (open, rest) = if let Some(r) = m.strip_prefix("</") {
        ("</", r)
    } else {
        ("<", m.strip_prefix('<').unwrap_or(m))
    };
    let Some(rest) = rest.strip_prefix("dcsset:").or_else(|| {
        rest.split_once(':')
            .filter(|(p, _)| matches!(*p, "v8" | "v8ui" | "xs" | "dcscor") || dnp1(p))
            .map(|_| rest)
    }) else {
        return Err(fail("dcss element without a known prefix"));
    };
    let name_end = rest
        .find(|ch: char| ch.is_whitespace() || ch == '>' || ch == '/')
        .unwrap_or(rest.len());
    if let Some((pre, _)) = rest[..name_end].split_once(':')
        && !(matches!(pre, "v8" | "v8ui" | "xs" | "dcscor") || dnp1(pre))
    {
        return Err(fail("dcss foreign element"));
    }
    Ok(format!(
        "{open}{}",
        rest.replace("xsi:type=\"dcsset:", "xsi:type=\"")
    ))
}

fn renumber(t: &str, depth: usize) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    while i < b.len() {
        if b[i] == b'd' && (i == 0 || !word(b[i - 1])) {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && t[j..].starts_with("p1") && (j + 2 == b.len() || !word(b[j + 2])) {
                out.push_str(&format!("d{depth}p1"));
                i = j + 2;
                continue;
            }
        }
        let ch = t[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn dcss_line(z: &str) -> Result<String, Fail> {
    let depth = z.len() - z.trim_start_matches('\t').len();
    let mut conv = String::with_capacity(z.len());
    let mut rest = z;
    while let Some(s) = rest.find('<') {
        let between = &rest[..s];
        let qname = between.split_once(':').is_some_and(|(p, n)| {
            dnp1(p)
                && !n.is_empty()
                && n.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        });
        conv.push_str(&if qname {
            renumber(between, depth + 1)
        } else {
            between.to_string()
        });
        let e = rest[s..]
            .find('>')
            .ok_or_else(|| fail("dcss markup over lines"))?
            + s;
        conv.push_str(&renumber(&dcss_markup(&rest[s..=e])?, depth + 1));
        rest = &rest[e + 1..];
    }
    if !rest.trim().is_empty() {
        return Err(fail("dcss text after the markup"));
    }
    conv.push_str(rest);
    Ok(conv)
}

fn resolved(n: Node, v: &str, type_value: bool) -> Result<String, ()> {
    let name_like = |t: &str| {
        !t.is_empty()
            && t.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
    };
    match v.split_once(':') {
        Some((p, l))
            if name_like(p)
                && name_like(l)
                && p.chars().next().is_some_and(|c| c.is_alphabetic()) =>
        {
            match n.lookup_namespace_uri(Some(p)) {
                Some(u) => Ok(format!("{{{u}}}{l}")),
                None if type_value || dnp1(p) => Err(()),
                None => Ok(v.to_string()),
            }
        }
        _ if type_value && name_like(v) => Ok(format!(
            "{{{}}}{v}",
            n.lookup_namespace_uri(None).unwrap_or_default()
        )),
        _ => Ok(v.to_string()),
    }
}

fn same_tree(a: Node, b: Node) -> bool {
    if local(a) != local(b) || a.tag_name().namespace() != b.tag_name().namespace() {
        return false;
    }
    let attrs = |n: Node| -> Result<BTreeSet<(Option<String>, String, String)>, ()> {
        n.attributes()
            .map(|x| {
                let typed = x.namespace() == Some(XSI) && x.name() == "type";
                Ok((
                    x.namespace().map(str::to_string),
                    x.name().to_string(),
                    resolved(n, x.value(), typed)?,
                ))
            })
            .collect()
    };
    match (attrs(a), attrs(b)) {
        (Ok(x), Ok(y)) if x == y => {}
        _ => return false,
    }
    let (ka, kb): (Vec<Node>, Vec<Node>) = (kids(a).collect(), kids(b).collect());
    if ka.len() != kb.len() {
        return false;
    }
    if ka.is_empty() {
        return match (resolved(a, text(a), false), resolved(b, text(b), false)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        };
    }
    let mixed = |n: Node| {
        n.children()
            .any(|z| z.is_text() && !z.text().unwrap_or_default().trim().is_empty())
    };
    if mixed(a) || mixed(b) {
        return false;
    }
    ka.into_iter().zip(kb).all(|(x, y)| same_tree(x, y))
}

fn dcss_files(root: Node, form_xml: &str) -> Result<Vec<(String, Vec<u8>)>, Fail> {
    let mut out = Vec::new();
    for ls in root
        .descendants()
        .filter(|z| z.is_element() && local(*z) == "ListSettings")
    {
        let st = ls.parent_element();
        let attr = st.and_then(|s| s.parent_element());
        let ok = st.is_some_and(|s| local(s) == "Settings")
            && attr.is_some_and(|a| {
                local(a) == "Attribute"
                    && a.parent_element().is_some_and(|p| {
                        local(p) == "Attributes" && p.parent_element() == Some(root)
                    })
            });
        let name = attr.and_then(|a| a.attribute("name")).unwrap_or_default();
        if !ok || !write::plain_name(name) {
            return Err(fail("list settings outside an attribute of the form"));
        }
        if ls.children().any(|z| !z.is_element() && !z.is_text())
            || ls.attributes().next().is_some()
        {
            return Err(fail("list settings of another shape"));
        }
        if kids(ls).next().is_none() {
            if !text(ls).trim().is_empty() {
                return Err(fail("list settings of another shape"));
            }
            continue;
        }
        if kids(ls).any(|z| z.tag_name().namespace() != Some(DCSSET))
            || ls
                .children()
                .any(|z| z.is_text() && !z.text().unwrap_or_default().trim().is_empty())
            || ls.descendants().any(|z| !z.is_element() && !z.is_text())
        {
            return Err(fail("list settings with comments or instructions"));
        }
        let r = ls.range();
        let line_start = form_xml[..r.start].rfind('\n').map_or(0, |i| i + 1);
        let ind = &form_xml[line_start..r.start];
        if !ind.bytes().all(|b| b == b'\t') {
            return Err(fail("list settings indent"));
        }
        let ind = ind.len();
        let src = &form_xml[r.start..r.end];
        let lines: Vec<&str> = src
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        let close = format!("{}</ListSettings>", "\t".repeat(ind));
        if lines.len() < 3 || lines[0] != "<ListSettings>" || lines[lines.len() - 1] != close {
            return Err(fail("list settings of another layout"));
        }
        let mut file = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n");
        file.push_str(DCSS_HEAD);
        file.push_str("\r\n");
        for z in &lines[1..lines.len() - 1] {
            if !z.starts_with(&"\t".repeat(ind + 1)) {
                return Err(fail("dcss indent"));
            }
            file.push_str(&dcss_line(&z[ind..])?);
            file.push_str("\r\n");
        }
        file.push_str("</Settings>\r\n");
        let back = roxmltree::Document::parse(&file).map_err(|e| fail(format!("dcss: {e}")))?;
        let br = back.root_element();
        let (ka, kb): (Vec<Node>, Vec<Node>) = (kids(ls).collect(), kids(br).collect());
        if ka.len() != kb.len() || !ka.into_iter().zip(kb).all(|(a, b)| same_tree(a, b)) {
            return Err(fail("dcss: the settings file would differ from the dump"));
        }
        out.push((name.to_string(), file.into_bytes()));
    }
    Ok(out)
}

pub(crate) fn form(
    r: &crate::rules::Rules,
    t: &str,
    read: &dyn Fn(&str) -> Result<Vec<u8>, Fail>,
) -> Result<Vec<(String, Vec<u8>)>, Fail> {
    let w = rules().map_err(|e| fail(e.to_string()))?;
    let fr = crate::forms::rules().map_err(|e| fail(e.to_string()))?;
    crate::depth_within(t, crate::MAX_DEPTH).map_err(Fail)?;
    let doc = roxmltree::Document::parse(t).map_err(|e| fail(format!("form: {e}")))?;
    let root = doc.root_element();
    if root.descendants().any(|z| z.is_comment() || z.is_pi()) {
        return Err(fail("form: comments or processing instructions"));
    }
    if local(root) != "Form"
        || root.tag_name().namespace() != Some("http://v8.1c.ru/8.3/xcf/logform")
    {
        return Err(fail("form: root element of another shape"));
    }
    let wr = Wr {
        w,
        r,
        form_types: fr.form_types(),
        used: Default::default(),
        cur: Default::default(),
        events: Default::default(),
        lstr: Default::default(),
        copies: Default::default(),
    };
    let body = wr.element("Form", root, "Form", "")?;
    let text: Vec<String> = body.into_iter().map(|l| format!("  {l}")).collect();
    let text = text.join("\r\n");
    let mut ns = Vec::new();
    if text.contains("xsi:") {
        ns.push("xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"");
    }
    if text.contains("core:") {
        ns.push("xmlns:core=\"http://g5.1c.ru/v8/dt/mcore\"");
    }
    ns.push("xmlns:form=\"http://g5.1c.ru/v8/dt/form\"");
    if text.contains("schema:") {
        ns.push("xmlns:schema=\"http://g5.1c.ru/v8/dt/data-composition-system/schema\"");
    }
    let mut out = vec![(
        "Form.form".to_string(),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<form:Form {}>\r\n{text}\r\n</form:Form>\r\n",
            ns.join(" ")
        )
        .into_bytes(),
    )];
    let copies = wr.copies.borrow().clone();
    let mut seen = BTreeSet::new();
    for c in copies {
        if !seen.insert(c.clone()) {
            return Err(fail(format!("item picture {c} given twice")));
        }
        out.push((c.clone(), read(&c)?));
    }
    for (name, bytes) in dcss_files(root, t)? {
        out.push((
            format!("Attributes/{name}/ExtInfo/ListSettings.dcss"),
            bytes,
        ));
    }
    Ok(out)
}
