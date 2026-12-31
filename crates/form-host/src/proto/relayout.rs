use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use bsl_vm::{Execution, Value};
use form_model::{Item, ItemKind};
use roxmltree::Node;

use super::query::{Opened, QueryError};
use super::xml::leaf;

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

const PARTS: [&str; 7] = ["e", "fe", "fex", "fg", "vg", "ewcm", "ewsiap"];

struct Property {
    numbers: Vec<u32>,
    place: &'static str,
    default: Option<String>,
}

#[derive(Default)]
struct Kind {
    pre: Vec<Property>,
    post: Vec<Property>,
    numbered: bool,
}

struct Table {
    kinds: HashMap<&'static str, Kind>,
    silent: Vec<(u32, u32)>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let mut kinds: HashMap<&'static str, Kind> = HashMap::new();
    let mut silent = Vec::new();
    let mut at = ("", false);
    for line in include_str!("hippo/node_properties.txt").lines() {
        if let Some(names) = line.strip_prefix("! ") {
            for n in names.split(' ') {
                kinds.entry(n).or_default().numbered = true;
            }
        } else if let Some(ranges) = line.strip_prefix("- ") {
            silent.extend(ranges.split(',').filter_map(|r| {
                let (a, b) = r.split_once('-').unwrap_or((r, r));
                Some((a.parse().ok()?, b.parse().ok()?))
            }));
        } else if let Some(head) = line.strip_prefix("= ") {
            let (kind, phase) = head.split_once(' ').unwrap_or((head, "pre"));
            at = (kind, phase == "post");
        } else {
            let mut f = line.split('\t');
            let (Some(numbers), Some(place), Some(default)) = (f.next(), f.next(), f.next()) else {
                continue;
            };
            let k = kinds.entry(at.0).or_default();
            let p = Property {
                numbers: numbers.split(',').filter_map(|n| n.parse().ok()).collect(),
                place,
                default: (default != "?").then(|| prefixed(place, default)),
            };
            if at.1 { &mut k.post } else { &mut k.pre }.push(p);
        }
    }
    Table { kinds, silent }
});

pub(super) fn default_of(kind: &str, place: &str) -> Option<&'static str> {
    let kind = TABLE.kinds.get(kind.trim_start_matches("hlfl:"));
    let kind = kind.or_else(|| TABLE.kinds.get("*"))?;
    let mut all = kind.pre.iter().chain(&kind.post);
    all.find(|p| p.place == place)?.default.as_deref()
}

fn prefixed(place: &str, text: &str) -> String {
    match place.split_once('<') {
        Some((_, name)) => text
            .replacen(&format!("<{name}"), &format!("<hlfl:{name}"), 1)
            .replace(&format!("</{name}>"), &format!("</hlfl:{name}>")),
        None => text.to_string(),
    }
}

#[derive(Clone)]
pub(crate) struct LaidNode {
    name: String,
    kind: String,
    of: String,
    props: Vec<(String, String)>,
}

impl LaidNode {
    fn get(&self, place: &str) -> Option<&str> {
        self.props
            .iter()
            .find(|(p, _)| p == place)
            .map(|(_, v)| v.as_str())
    }

    fn set(&mut self, place: &str, value: String) {
        match self.props.iter_mut().find(|(p, _)| p == place) {
            Some(p) => p.1 = value,
            None => self.props.push((place.to_string(), value)),
        }
    }
}

fn escaped(v: &str) -> String {
    let mut out = String::new();
    super::xml::escape(v, &mut out);
    out
}

const TOOLTIP: &str = "РасширеннаяПодсказка";

fn skipped(what: std::fmt::Arguments<'_>) {
    eprintln!("yellowcode: logForm?cmd=queryLayouter: not laid out: {what}");
}

#[derive(Default)]
pub(crate) struct Added {
    made: Vec<(String, String)>,
    changed: Vec<(String, String, String)>,
}

fn live_place(place: &str) -> bool {
    matches!(
        place,
        "e@visible"
            | "e@groupVisible"
            | "e@enabled"
            | "e@groupEnabled"
            | "e@readOnly"
            | "e@groupReadOnly"
            | "e<title"
            | "e<cats"
            | "fe@stretch"
            | "@formatted"
            | "@hyper"
            | "@choiceBtn"
            | "@buttonsCount"
    )
}

pub(crate) fn note_added(added: &mut Added, body: &str) {
    let text = body.trim_start_matches('\u{feff}');
    let Ok(doc) = xml_tree::parse(text) else {
        return;
    };
    for item in doc.root_element().descendants().filter(|n| {
        n.is_element()
            && n.tag_name().name() == "item"
            && n.parent()
                .is_some_and(|p| matches!(p.tag_name().name(), "pre" | "post"))
    }) {
        let Some(name) = item.attribute("name") else {
            continue;
        };
        let (create, remove) = (
            item.attribute("create") == Some("true"),
            item.attribute("remove") == Some("true"),
        );
        if create || remove {
            added.made.retain(|(n, _)| n != name);
            added.changed.retain(|(n, _, _)| n != name);
        }
        let Some(node) = node_of(text, item) else {
            continue;
        };
        if create {
            added
                .made
                .push((name.to_string(), text[item.range()].to_string()));
            continue;
        }
        for (place, value) in node.props {
            let of_tooltip = matches!(place.as_str(), "e@visible" | "e@groupVisible")
                && (name.contains("#extTooltip")
                    || name.split('#').next().is_some_and(|n| n.ends_with(TOOLTIP)));
            if !live_place(&place) || (name.is_empty() && place == "e<title") || of_tooltip {
                added.changed.retain(|(n, p, _)| n != name || *p != place);
                added.changed.push((name.to_string(), place, value));
            }
        }
    }
}

pub(crate) fn global_groups(text: Option<&str>) -> HashSet<String> {
    let Some(Ok(doc)) = text.map(|t| xml_tree::parse(t.trim_start_matches('\u{feff}'))) else {
        return HashSet::new();
    };
    doc.descendants()
        .filter(|n| {
            n.is_element()
                && n.tag_name().name() == "ButtonGroup"
                && child(*n, "CommandSource").and_then(|c| c.text())
                    == Some("FormCommandPanelGlobalCommands")
        })
        .filter_map(|n| n.attribute("name").map(str::to_string))
        .collect()
}

pub(crate) struct Laid {
    text: String,
    buttons: HashMap<String, Vec<String>>,
    keep_choice: HashSet<String>,
    global: HashSet<String>,
}

impl Laid {
    pub(crate) fn of(
        elements: &str,
        layout: String,
        added: &Added,
        global: HashSet<String>,
    ) -> Laid {
        let mut buttons = HashMap::new();
        let mut keep_choice = HashSet::new();
        if let Ok(doc) = xml_tree::parse(elements.trim_start_matches('\u{feff}')) {
            for f in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "field")
            {
                let asked =
                    child(f, "inputData").is_some_and(|d| d.attribute("choiceBtn") == Some("true"));
                let types = child(f, "tdp").map_or(0, |t| {
                    t.children()
                        .filter(|c| c.is_element())
                        .map(|c| match c.tag_name().name() {
                            "Type" => 1,
                            "TypeSet" => 2,
                            _ => 0,
                        })
                        .sum()
                });
                if asked || types > 1 {
                    keep_choice.extend(f.attribute("name").map(str::to_string));
                }
            }
            for g in doc
                .descendants()
                .filter(|n| n.attribute("kind") == Some("ButtonGroup"))
            {
                let under = g
                    .descendants()
                    .skip(1)
                    .filter(|n| matches!(n.tag_name().name(), "button" | "group"))
                    .filter_map(|n| n.attribute("name"))
                    .map(str::to_string)
                    .collect();
                buttons.insert(g.attribute("name").unwrap_or_default().to_string(), under);
            }
        }
        Laid {
            text: with_added(once(layout), added),
            buttons,
            keep_choice,
            global,
        }
    }
}

fn once(layout: String) -> String {
    let shift = layout.len() - layout.trim_start_matches('\u{feff}').len();
    let mut twice: Vec<std::ops::Range<usize>> = Vec::new();
    {
        let Ok(doc) = xml_tree::parse(&layout[shift..]) else {
            return layout;
        };
        let mut seen: HashMap<&str, std::ops::Range<usize>> = HashMap::new();
        for n in doc.descendants().filter(|n| {
            n.is_element() && n.tag_name().name() == "item" && child(*n, "elem").is_some()
        }) {
            if let Some(old) = n
                .attribute("name")
                .and_then(|name| seen.insert(name, n.range()))
            {
                twice.push(old);
            }
        }
    }
    let mut out = layout;
    twice.sort_by_key(|r| std::cmp::Reverse(r.start));
    for r in twice {
        out.replace_range(r.start + shift..r.end + shift, "");
    }
    out
}

fn with_added(layout: String, added: &Added) -> String {
    let Some(at) = layout.rfind("</hippo>").filter(|_| !added.made.is_empty()) else {
        return layout;
    };
    let mut out = layout[..at].to_string();
    for (name, text) in &added.made {
        if !layout.contains(&format!("<hlfl:item name=\"{}\"", escaped(name))) {
            out.push_str(text);
        }
    }
    out.push_str(&layout[at..]);
    if xml_tree::parse(out.trim_start_matches('\u{feff}')).is_ok() {
        out
    } else {
        skipped(format_args!("the elements the answers added"));
        layout
    }
}

fn node_of(text: &str, item: Node) -> Option<LaidNode> {
    let elem = child(item, "elem")?;
    let mut node = LaidNode {
        name: item.attribute("name")?.to_string(),
        kind: String::new(),
        of: String::new(),
        props: Vec::new(),
    };
    for a in elem.attributes() {
        if a.name() == "type" && a.namespace().is_some() {
            node.kind = a.value().trim_start_matches("hlfl:").to_string();
        } else {
            node.set(&format!("@{}", a.name()), escaped(a.value()));
        }
    }
    for c in elem.children().filter(|c| c.is_element()) {
        let part = c.tag_name().name();
        if !PARTS.contains(&part) {
            node.set(&format!("<{part}"), text[c.range()].to_string());
            continue;
        }
        if part == "e" {
            node.of = c.attribute("formItem").unwrap_or_default().to_string();
        }
        for a in c.attributes() {
            node.set(&format!("{part}@{}", a.name()), escaped(a.value()));
        }
        for d in c.children().filter(|d| d.is_element()) {
            node.set(
                &format!("{part}<{}", d.tag_name().name()),
                text[d.range()].to_string(),
            );
        }
    }
    Some(node)
}

fn nodes_of(text: &str) -> Result<Vec<LaidNode>, QueryError> {
    let text = text.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| unobserved(format!("the layout: {e}")))?;
    let mut out: Vec<LaidNode> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .filter_map(|n| node_of(text, n))
    {
        match at.get(&node.name) {
            Some(i) => out[*i] = node,
            None => {
                at.insert(node.name.clone(), out.len());
                out.push(node);
            }
        }
    }
    Ok(out)
}

fn lay_over(nodes: &mut [LaidNode], part: &str) -> Result<(), QueryError> {
    if part.is_empty() {
        return Ok(());
    }
    let wrapped = format!(
        "<r xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{part}</r>"
    );
    let at: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.name.clone(), i))
        .collect();
    for change in nodes_of(&wrapped)? {
        if let Some(i) = at.get(&change.name) {
            for (place, value) in change.props {
                nodes[*i].set(&place, value);
            }
        }
    }
    Ok(())
}

fn asks_all(
    node: &LaidNode,
    kind: &Kind,
    listed: bool,
    numbers: &[u32],
) -> Result<bool, QueryError> {
    let has = |k: &Kind, n: &u32| k.pre.iter().chain(&k.post).any(|p| p.numbers.contains(n));
    let mut all = false;
    for n in numbers {
        let known = TABLE.kinds.values().any(|k| has(k, n))
            || TABLE.silent.iter().any(|(a, b)| (a..=b).contains(&n));
        if (known && !has(kind, n) && !kind.numbered) || (!known && !listed) {
            return Err(unobserved(format!(
                "queryLayouter: the property {n} of the element {} of the kind {}",
                node.name, node.kind
            )));
        }
        all |= !known;
    }
    Ok(all)
}

type Forced = HashMap<String, Vec<u32>>;

#[derive(Default)]
struct Place {
    attrs: String,
    parent: String,
}

fn entry(node: &LaidNode, place: &Place, props: &[(&str, &str)]) -> String {
    let mut attrs = String::new();
    let mut inner = String::new();
    let mut parts: Vec<(&str, String, String)> = Vec::new();
    for (place, value) in props {
        if let Some(a) = place.strip_prefix('@') {
            attrs.push_str(&format!(" {a}=\"{value}\""));
        } else if place.starts_with('<') {
            inner.push_str(value);
        } else if let Some(at) = place.find(['@', '<']) {
            let (part, rest) = place.split_at(at);
            if parts.last().is_none_or(|p| p.0 != part) {
                parts.push((part, String::new(), String::new()));
            }
            if let Some(p) = parts.last_mut() {
                match rest.strip_prefix('@') {
                    Some(a) => p.1.push_str(&format!(" {a}=\"{value}\"")),
                    None => p.2.push_str(value),
                }
            }
        }
    }
    for (part, a, children) in parts {
        inner.push_str(&format!("<hlfl:{part}{a}"));
        if children.is_empty() {
            inner.push_str("/>");
        } else {
            inner.push_str(&format!(">{children}</hlfl:{part}>"));
        }
    }
    let elem = if props.is_empty() && place.attrs.is_empty() {
        String::new()
    } else {
        let kind = if node.kind.is_empty() {
            String::new()
        } else {
            format!(" xsi:type=\"hlfl:{}\"", node.kind)
        };
        format!("<hlfl:elem{kind}{attrs}>{inner}</hlfl:elem>")
    };
    format!(
        "<hlfl:item name=\"{}\"{}>{}{elem}</hlfl:item>",
        escaped(&node.name),
        place.attrs,
        place.parent
    )
}

fn moved(before: &str, after: &str) -> Result<(HashMap<String, Place>, String), QueryError> {
    let mut places = HashMap::new();
    let mut removed = String::new();
    if before == after {
        return Ok((places, removed));
    }
    let diff = super::query::hippo_diff(before, after);
    let wrapped = format!(
        "<r xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{diff}</r>"
    );
    let doc = xml_tree::parse(&wrapped).map_err(|e| unobserved(format!("the layout: {e}")))?;
    for item in doc.root_element().children().filter(|n| n.is_element()) {
        let Some(name) = item.attribute("name") else {
            continue;
        };
        if item.attribute("remove") == Some("true") && item.attribute("create").is_none() {
            removed.push_str(&wrapped[item.range()]);
            continue;
        }
        let attrs: String = item
            .attributes()
            .filter(|a| a.name() != "name")
            .map(|a| format!(" {}=\"{}\"", a.name(), escaped(a.value())))
            .collect();
        let parent = child(item, "parent")
            .map(|p| wrapped[p.range()].to_string())
            .unwrap_or_default();
        if !attrs.is_empty() || !parent.is_empty() {
            places.insert(name.to_string(), Place { attrs, parent });
        }
    }
    Ok((places, removed))
}

fn change_of(
    before: &[LaidNode],
    after: &[LaidNode],
    forced: &Forced,
    (places, removed): &(HashMap<String, Place>, String),
) -> Result<(String, String), QueryError> {
    let old: HashMap<&str, &LaidNode> = before.iter().map(|n| (n.name.as_str(), n)).collect();
    let mut out = (String::new(), String::new());
    for new in after {
        let stays = Place::default();
        let place = places.get(&new.name).unwrap_or(&stays);
        let Some(old) = old.get(new.name.as_str()) else {
            let later = TABLE
                .kinds
                .get(new.kind.as_str())
                .map_or(&[][..], |k| &k.post);
            let (post, pre): (Vec<_>, Vec<_>) = new
                .props
                .iter()
                .map(|(p, v)| (p.as_str(), v.as_str()))
                .partition(|(p, _)| later.iter().any(|l| l.place == *p));
            out.0.push_str(&entry(new, place, &pre));
            if !post.is_empty() {
                out.1.push_str(&entry(new, &stays, &post));
            }
            continue;
        };
        let numbers = forced.get(&new.name).map_or(&[][..], Vec::as_slice);
        let listed = TABLE.kinds.get(new.kind.as_str());
        let Some(kind) = listed.or_else(|| TABLE.kinds.get("*")) else {
            continue;
        };
        let all = asks_all(new, kind, listed.is_some(), numbers)?;
        if listed.is_none() {
            let props: Vec<(&str, &str)> = new
                .props
                .iter()
                .filter(|(p, v)| {
                    old.get(p) != Some(v.as_str())
                        && !kind.pre.iter().chain(&kind.post).any(|k| k.place == p)
                })
                .map(|(p, v)| (p.as_str(), v.as_str()))
                .collect();
            if !props.is_empty() {
                out.0.push_str(&entry(new, &stays, &props));
            }
        }
        for (phase, to, place) in [
            (&kind.pre, &mut out.0, place),
            (&kind.post, &mut out.1, &stays),
        ] {
            let props: Vec<(&str, &str)> = phase
                .iter()
                .filter_map(|p| {
                    let value = |n: &'_ LaidNode| -> Option<String> {
                        n.get(p.place)
                            .map(str::to_string)
                            .or_else(|| p.default.clone())
                    };
                    let now = new.get(p.place).or(p.default.as_deref())?;
                    let given = all
                        || p.numbers.iter().any(|n| numbers.contains(n))
                        || value(old).as_deref() != Some(now);
                    given.then_some((p.place, now))
                })
                .collect();
            if !props.is_empty() || !place.attrs.is_empty() || !place.parent.is_empty() {
                to.push_str(&entry(new, place, &props));
            }
        }
    }
    out.0.push_str(removed);
    Ok(out)
}

pub(crate) fn of_layouts(before: &str, after: &str) -> Result<(String, String), QueryError> {
    let (old, new) = (nodes_of(before)?, nodes_of(after)?);
    let (mut places, removed) = moved(before, after)?;
    let kinds: HashMap<&str, &str> = new
        .iter()
        .map(|n| (n.name.as_str(), n.kind.as_str()))
        .collect();
    let (same, other): (Vec<LaidNode>, Vec<LaidNode>) = old
        .into_iter()
        .partition(|n| kinds.get(n.name.as_str()).is_none_or(|k| *k == n.kind));
    if !other.is_empty() {
        let doc = xml_tree::parse(after.trim_start_matches('\u{feff}'))
            .map_err(|e| unobserved(format!("the layout: {e}")))?;
        let text = after.trim_start_matches('\u{feff}');
        for item in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "item")
        {
            let Some(name) = item.attribute("name") else {
                continue;
            };
            if other.iter().any(|n| n.name == name) {
                places.insert(
                    name.to_string(),
                    Place {
                        attrs: " create=\"true\" remove=\"true\"".to_string(),
                        parent: child(item, "parent")
                            .map(|p| text[p.range()].to_string())
                            .unwrap_or_default(),
                    },
                );
            }
        }
    }
    change_of(&same, &new, &Forced::new(), &(places, removed))
}

fn described<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
    for i in items {
        out.push(i);
        described(&i.children, out);
        described(&i.parts, out);
    }
}

#[derive(PartialEq)]
pub(crate) struct LiveItem {
    id: i32,
    name: String,
    title: String,
}

pub(crate) fn live_items(o: &Opened) -> Vec<LiveItem> {
    let Some(all) = super::call::items_of(o) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    described(&o.spec_items, &mut items);
    items
        .into_iter()
        .filter(|d| d.id > 0)
        .filter_map(|d| {
            let it = all.by_name(&d.name)?;
            let Some(Value::String(t)) = it.property("Заголовок") else {
                return None;
            };
            let t = t.to_string_lossy();
            let was = d.props.title.as_ref().and_then(|t| t.any()).unwrap_or("");
            (t != was).then(|| LiveItem {
                id: d.id,
                name: d.name.clone(),
                title: t.to_string(),
            })
        })
        .collect()
}

pub(crate) fn emptied_titles(
    cfg: &md_model::Configuration,
    form_id: &str,
    live: &[LiveItem],
    titles: &mut Vec<(String, String)>,
) {
    let emptied: Vec<&LiveItem> = live.iter().filter(|l| l.title.is_empty()).collect();
    if emptied.is_empty() {
        return;
    }
    for (name, title) in super::elements::data_titles(cfg, form_id) {
        if emptied.iter().any(|l| l.name == name) {
            match titles.iter_mut().find(|(n, _)| *n == name) {
                Some(t) => t.1 = title,
                None => titles.push((name, title)),
            }
        }
    }
}

pub(crate) fn with_live_items(elements: String, live: &[LiveItem]) -> String {
    if live.is_empty() {
        return elements;
    }
    let shift = elements.len() - elements.trim_start_matches('\u{feff}').len();
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    {
        let text = &elements[shift..];
        let Ok(doc) = xml_tree::parse(text) else {
            return elements;
        };
        let by_id: HashMap<String, &LiveItem> =
            live.iter().map(|l| (l.id.to_string(), l)).collect();
        let live_of = |n: &Node| n.attribute("id").and_then(|id| by_id.get(id)).copied();
        for n in doc.descendants().filter(|n| n.is_element()) {
            let tag = n.tag_name().name();
            if !matches!(
                tag,
                "field" | "group" | "table" | "button" | "decoration" | "addition"
            ) {
                continue;
            }
            let Some(t) = live_of(&n).map(|l| &l.title) else {
                continue;
            };
            let r = n.range();
            let head = n.first_child().map_or(r.end, |c| c.range().start);
            let mut start = text[r.start..head].to_string();
            let made = if t.is_empty() {
                String::new()
            } else if tag == "decoration" {
                format!("<lf:title><lf:str>{}</lf:str></lf:title>", escaped(t))
            } else {
                format!("<lf:title>{}</lf:title>", escaped(t))
            };
            if let Some(old) = child(n, "title") {
                let o = old.range();
                edits.push((o.start + shift..o.end + shift, made));
            } else if let Some(empty) = start.strip_suffix("/>") {
                start = format!("{empty}>{made}</lf:{tag}>");
            } else {
                let at = start.rfind("</").unwrap_or(start.len());
                start.insert_str(at, &made);
            }
            edits.push((r.start + shift..head + shift, start));
        }
    }
    let mut out = elements;
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    for (r, t) in edits {
        out.replace_range(r, &t);
    }
    out
}

fn states(
    ex: &mut Execution,
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    laid: &Laid,
    added: &Added,
) -> Result<Vec<LaidNode>, QueryError> {
    let layout = laid.text.as_str();
    let mut nodes = nodes_of(layout)?;
    let at: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.name.clone(), i))
        .collect();
    for (name, place, value) in &added.changed {
        if let Some(i) = at.get(name) {
            nodes[*i].set(place, value.clone());
        }
    }
    let Some(all) = super::call::items_of(o) else {
        return Ok(nodes);
    };
    let mut items = Vec::new();
    described(&o.spec_items, &mut items);
    let (mut off, mut on, mut read_only) = (Vec::new(), Vec::new(), Vec::new());
    for d in items.iter().filter(|d| !d.name.is_empty()) {
        let Some(it) = all.by_name(&d.name) else {
            continue;
        };
        for (property, word, was) in [
            ("Видимость", "visible", d.props.visible.unwrap_or(true)),
            ("Доступность", "enabled", d.props.enabled.unwrap_or(true)),
        ] {
            match it.property(property) {
                Some(Value::Bool(false)) => off.push((d.name.clone(), word)),
                Some(Value::Bool(true)) if !was => on.push((d.name.clone(), word)),
                _ => {}
            }
        }
        if let Some(Value::Bool(now)) = it.property("ТолькоПросмотр") {
            if now {
                off.push((d.name.clone(), "readOnly"));
                read_only.push((d.name.clone(), "readOnly"));
            } else if let Some(n) = nodes.iter_mut().find(|n| n.name == d.name)
                && n.get("e@readOnly").is_some()
            {
                n.set("e@readOnly", "false".to_string());
            }
        }
    }
    for (it, _) in all.created() {
        let name = it.name().to_string();
        for (property, word) in [("Видимость", "visible"), ("Доступность", "enabled")]
        {
            match it.property(property) {
                Some(Value::Bool(false)) => off.push((name.clone(), word)),
                Some(Value::Bool(true)) => on.push((name.clone(), word)),
                _ => {}
            }
        }
        if let Some(Value::Bool(true)) = it.property("ТолькоПросмотр") {
            off.push((name.clone(), "readOnly"));
            read_only.push((name.clone(), "readOnly"));
        }
        let grouped = nodes.iter().any(|n| n.name == format!("{name}#richGroup"));
        for n in nodes
            .iter_mut()
            .filter(|n| n.kind.is_empty() && n.name.split('#').next() == Some(&name))
        {
            n.kind = match n.name.split_once('#').map(|(_, part)| part) {
                Some("richGroup") => "RichElement",
                Some("title" | "text") => "Label",
                Some(_) => "",
                None => match it.current_kind() {
                    ItemKind::LabelDecoration => "Label",
                    ItemKind::InputField | ItemKind::LabelField | ItemKind::CheckBoxField
                        if !grouped =>
                    {
                        "TableColumn"
                    }
                    ItemKind::InputField => "TextBox",
                    ItemKind::LabelField => "Label",
                    ItemKind::CheckBoxField => "CheckBox",
                    _ => "",
                },
            }
            .to_string();
        }
        if let Some(Value::String(t)) = it.property("Заголовок")
            && let t = t.to_string_lossy()
            && !t.is_empty()
            && let Some(n) = [
                format!("{name}#title"),
                format!("{name}#text"),
                name.clone(),
            ]
            .iter()
            .find_map(|n| nodes.iter().position(|x| &x.name == n))
            && (nodes[n].name != name || nodes[n].get("e<title").is_some())
        {
            nodes[n].set(
                "e<title",
                format!("<hlfl:title>{}</hlfl:title>", escaped(&t)),
            );
        }
    }
    let of_groups = |states: &[(String, &'static str)], word: &str| -> HashSet<String> {
        let mut names: HashSet<String> = HashSet::new();
        for (name, _) in states.iter().filter(|(_, w)| *w == word) {
            if let Some(d) = items
                .iter()
                .find(|d| &d.name == name && d.kind == ItemKind::ButtonGroup)
            {
                let mut under = Vec::new();
                described(&d.children, &mut under);
                names.extend(under.iter().map(|u| u.name.clone()));
                names.extend(laid.buttons.get(name).into_iter().flatten().cloned());
                names.insert(format!("{name}\u{0}"));
            } else if all
                .by_name(name)
                .is_some_and(|it| it.current_kind() == ItemKind::ButtonGroup)
            {
                names.insert(format!("{name}\u{0}"));
            }
        }
        loop {
            let more: Vec<String> = all
                .created()
                .iter()
                .filter(|(it, c)| {
                    !names.contains(it.name())
                        && c.parent.as_ref().is_some_and(|p| {
                            names.contains(p) || names.contains(&format!("{p}\u{0}"))
                        })
                })
                .map(|(it, _)| it.name().to_string())
                .collect();
            if more.is_empty() {
                return names;
            }
            names.extend(more);
        }
    };
    let marks: Vec<(&str, HashSet<String>, HashSet<String>)> =
        [("e@groupVisible", "visible"), ("e@groupEnabled", "enabled")]
            .into_iter()
            .map(|(place, word)| (place, of_groups(&on, word), of_groups(&off, word)))
            .collect();
    let hidden_names: HashSet<&str> = off
        .iter()
        .filter(|(_, w)| *w == "visible")
        .map(|(n, _)| n.as_str())
        .collect();
    let hidden = |name: &str| hidden_names.contains(name);
    let parent: HashMap<String, String> = all
        .all()
        .iter()
        .filter_map(|it| Some((it.name().to_string(), it.parent_name()?)))
        .collect();
    let in_hidden = |item: &str| {
        let mut at = parent.get(item);
        while let Some(p) = at {
            if hidden(p) {
                return true;
            }
            at = parent.get(p);
        }
        false
    };
    let links: HashSet<String> = nodes
        .iter()
        .filter_map(|n| n.name.strip_suffix("#text"))
        .filter(|n| hidden(n))
        .map(str::to_string)
        .collect();
    let searches: HashSet<&str> = items
        .iter()
        .filter(|d| d.kind == ItemKind::SearchStringAddition)
        .map(|d| d.name.as_str())
        .collect();
    let mut untouched: Vec<(usize, &str, Option<String>)> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let tooltip = n.of.ends_with(TOOLTIP) || n.name.contains("#extTooltip");
        let owner = n.of.strip_suffix(TOOLTIP).unwrap_or(&n.of);
        let keep = |place: &'static str| (i, place, n.get(place).map(str::to_string));
        if tooltip || n.name.ends_with("#group") {
            untouched.push(keep("e@groupEnabled"));
        }
        if tooltip {
            if in_hidden(owner) || links.contains(owner) {
                untouched.push((i, "e@groupVisible", Some("false".to_string())));
            } else {
                untouched.push(keep("e@groupVisible"));
            }
        }
        if searches.contains(n.of.as_str()) {
            untouched.push(keep("e@groupReadOnly"));
        }
    }
    for (place, shown, _) in &marks {
        for n in nodes.iter_mut().filter(|n| shown.contains(&n.of)) {
            n.set(place, "true".to_string());
        }
    }
    lay_over(
        &mut nodes,
        &super::hippo::opening_pre_states(layout, &off, &on),
    )?;
    for (i, place, was) in untouched {
        match was {
            Some(v) => nodes[i].set(place, v),
            None => nodes[i].props.retain(|(p, _)| p != place),
        }
    }
    for n in nodes.iter_mut().filter(|n| {
        matches!(n.kind.as_str(), "TextBox" | "TableColumn")
            && n.get("@choiceBtn") == Some("true")
            && !laid.keep_choice.contains(&n.name)
    }) {
        let own = all
            .by_name(&n.name)
            .and_then(|it| it.property("ТолькоПросмотр"));
        if matches!(own, Some(Value::Bool(true))) || n.get("e@groupReadOnly") == Some("true") {
            n.set("@choiceBtn", "false".to_string());
            if let Some(count) = n
                .get("@buttonsCount")
                .and_then(|c| c.parse::<u32>().ok())
                .filter(|c| *c > 0)
            {
                n.set("@buttonsCount", (count - 1).to_string());
            }
        }
    }
    for (place, _, hidden) in &marks {
        for n in nodes.iter_mut().filter(|n| hidden.contains(&n.of)) {
            n.set(place, "false".to_string());
        }
    }
    lay_over(
        &mut nodes,
        &super::hippo::read_only_post(layout, &read_only),
    )?;
    let formatted: Vec<_> = super::call::item_state(o, flat)
        .into_iter()
        .filter(|(_, p, v)| {
            *p == "Гиперссылка" || (*p == "Заголовок" && !matches!(v, Value::String(_)))
        })
        .collect();
    for one in &formatted {
        match super::call::title_layout(
            ex,
            &o.form,
            &o.spec_items,
            flat,
            &[],
            std::slice::from_ref(one),
        ) {
            Ok(t) => lay_over(&mut nodes, &t)?,
            Err(e) => skipped(format_args!("{} of the item {}: {e:?}", one.1, one.0)),
        }
    }
    Ok(nodes)
}

fn asked(r: Node) -> Result<Forced, QueryError> {
    if child(r, "needReexpand").is_some_and(|n| n.text() == Some("true")) {
        return Err(unobserved("queryLayouter with needReexpand"));
    }
    for e in child(r, "elchs")
        .into_iter()
        .flat_map(|e| e.children())
        .filter(|c| c.is_element())
    {
        let id = e.attribute("id").and_then(|v| v.parse::<i32>().ok());
        if id == Some(0) {
            return Err(unobserved(
                "queryLayouter with a change of the form itself on the client",
            ));
        }
    }
    let mut forced = Forced::new();
    for c in r
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "cecp")
    {
        let name = c.attribute("name").unwrap_or_default();
        let of = forced.entry(name.to_string()).or_default();
        for p in c.children().filter(|p| p.is_element()) {
            let n = p
                .text()
                .and_then(|t| t.trim().parse().ok())
                .ok_or_else(|| {
                    QueryError::Request(format!("queryLayouter: cecp of the element {name}"))
                })?;
            of.push(n);
        }
    }
    Ok(forced)
}

pub(crate) struct Before {
    forced: Forced,
    nodes: Option<Vec<LaidNode>>,
    layout: String,
    items: Vec<(i32, &'static str, Value)>,
}

pub(crate) fn begin(
    ex: &mut Execution,
    o: &Opened,
    body: &str,
    layout: Option<&Laid>,
    added: &Added,
) -> Result<Before, QueryError> {
    let text = body.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let mut flat = Vec::new();
    super::call::flat_items(&o.spec_items, &mut flat);
    let forced = asked(r)?;
    let mut items = Vec::new();
    described(&o.spec_items, &mut items);
    for e in child(r, "elchs")
        .into_iter()
        .flat_map(|e| e.children())
        .filter(|e| e.is_element())
    {
        let id = e.attribute("id").and_then(|v| v.parse::<i32>().ok());
        let Some(d) = items.iter().find(|d| Some(d.id) == id) else {
            continue;
        };
        let it = super::call::items_of(o).and_then(|all| all.by_name(&d.name));
        let changed = e.children().filter(|c| c.is_element()).any(|c| {
            [("visible", "Видимость"), ("enabled", "Доступность")]
                .into_iter()
                .any(|(a, property)| {
                    let now = match it.as_ref().and_then(|it| it.property(property)) {
                        Some(Value::Bool(now)) => now,
                        _ => true,
                    };
                    c.attribute(a).is_some_and(|v| (v == "true") != now)
                })
        });
        if changed
            && layout.is_some_and(|l| {
                l.global.contains(&d.name) && l.buttons.get(&d.name).is_none_or(Vec::is_empty)
            })
        {
            return Err(unobserved(format!(
                "queryLayouter: the visibility of the group {} of the commands of the platform",
                d.name
            )));
        }
    }
    let nodes = layout.map(|l| states(ex, o, &flat, l, added)).transpose()?;
    for n in nodes.iter().flatten() {
        if let Some(numbers) = forced.get(&n.name) {
            let listed = TABLE.kinds.get(n.kind.as_str());
            if let Some(kind) = listed.or_else(|| TABLE.kinds.get("*")) {
                asks_all(n, kind, listed.is_some(), numbers)?;
            }
        }
    }
    let items = super::call::item_state(o, &flat);
    if let Some(elchs) = child(r, "elchs")
        && let Some(e) = super::call::apply_elchs(ex, o, &flat, elchs, false)?.refused
    {
        return Err(e);
    }
    Ok(Before {
        forced,
        nodes,
        layout: layout.map(|l| l.text.clone()).unwrap_or_default(),
        items,
    })
}

fn empty_titles(nodes: &mut [LaidNode], flat: &[(i32, String, ItemKind)], r: Node) {
    for e in child(r, "elchs")
        .into_iter()
        .flat_map(|e| e.children())
        .filter(|e| e.is_element())
    {
        let emptied = e
            .children()
            .find(|c| c.is_element())
            .and_then(|c| child(c, "title"))
            .is_some_and(|t| {
                t.descendants()
                    .all(|d| d.text().unwrap_or_default().is_empty())
            });
        let id = e.attribute("id").and_then(|v| v.parse::<i32>().ok());
        let Some((_, name, kind)) = flat.iter().find(|(i, _, _)| emptied && Some(*i) == id) else {
            continue;
        };
        if !matches!(kind, ItemKind::Page | ItemKind::Popup) {
            continue;
        }
        if let Some(n) = nodes.iter_mut().find(|n| &n.name == name) {
            n.set("e<title", "<hlfl:title/>".to_string());
            if *kind == ItemKind::Popup && n.get("<pic").is_some() {
                n.set("@repres", "Picture".to_string());
            }
        }
    }
}

pub(crate) fn finish(
    ex: &mut Execution,
    o: &Opened,
    body: &str,
    before: &Before,
    layout: Option<&Laid>,
    added: &Added,
) -> Result<String, QueryError> {
    let text = body.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let mut flat = Vec::new();
    super::call::flat_items(&o.spec_items, &mut flat);
    let (pre, post) = match (&before.nodes, layout) {
        (Some(nodes), Some(layout)) => change_of(
            nodes,
            &{
                let mut after = states(ex, o, &flat, layout, added)?;
                empty_titles(&mut after, &flat, doc.root_element());
                after
            },
            &before.forced,
            &moved(&before.layout, &layout.text)?,
        )?,
        _ => {
            let now = super::call::item_state(o, &flat);
            let titles =
                super::call::title_layout(ex, &o.form, &o.spec_items, &flat, &before.items, &now)?;
            (titles, String::new())
        }
    };
    Ok(answer(text, doc.root_element(), &pre, &post))
}

fn answer(text: &str, r: Node, pre: &str, post: &str) -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for name in ["id", "fid", "fop", "puKey", "fover", "usver"] {
        for n in r
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == name)
        {
            out.push_str(&text[n.range()]);
        }
    }
    out.push_str("<props/>");
    if let Some(dd) = child(r, "dd") {
        out.push_str(&text[dd.range()].replace(
            "<v8:Type>{http://v8.1c.ru/8.1/data/enterprise/current-config}",
            "<v8:Type>cfg:",
        ));
    }
    if let Some(c) = child(r, "curElm").and_then(|c| c.text())
        && c != "0"
    {
        leaf(&mut out, "curElm", &[], c);
    }
    out.push_str("<ucDsc/>");
    if !pre.is_empty() || !post.is_empty() {
        out.push_str("<hippo>");
        if !pre.is_empty() {
            leaf(&mut out, "key", &[], &super::dcs::patch_key(pre, ""));
            out.push_str(&format!("<pre>{pre}</pre>"));
        }
        if !post.is_empty() {
            out.push_str(&format!("<post>{post}</post>"));
        }
        out.push_str("</hippo>");
    }
    out.push_str("</request>");
    out
}
