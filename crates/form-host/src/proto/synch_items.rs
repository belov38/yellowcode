use roxmltree::Node;
use std::collections::HashMap;

struct Made<'a, 'i> {
    id: &'a str,
    name: &'a str,
    pid: &'a str,
    aid: &'a str,
    whole: Node<'a, 'i>,
    tooltip: Option<Node<'a, 'i>>,
}

fn tag_of(text: &str) -> &str {
    text.trim_start_matches('<')
        .split([' ', '>', '/', '\n', '\r', '\t'])
        .next()
        .unwrap_or("")
}

fn with_inside(text: &str, inner: &str) -> Result<String, String> {
    if inner.is_empty() {
        return Ok(text.to_string());
    }
    let tag = tag_of(text);
    let close = format!("</{tag}>");
    if let Some(head) = text.strip_suffix(&close) {
        return Ok(format!("{head}{inner}{close}"));
    }
    match text.strip_suffix("/>") {
        Some(head) => Ok(format!("{head}>{inner}{close}")),
        None => Err(format!("the element {tag} is not closed")),
    }
}

const PREFIXES: &[(&str, &str)] = &[
    ("app", "http://v8.1c.ru/8.2/managed-application/core"),
    ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    (
        "dcssch",
        "http://v8.1c.ru/8.1/data-composition-system/schema",
    ),
    (
        "dcsset",
        "http://v8.1c.ru/8.1/data-composition-system/settings",
    ),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    (
        "hlfl",
        "http://v8.1c.ru/8.3/managed-application/logform/hippo",
    ),
    ("lf", "http://v8.1c.ru/8.2/managed-application/logform"),
    ("mxl", "http://v8.1c.ru/8.2/data/spreadsheet"),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("uo", "http://v8.1c.ru/8.2/uobjects"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
];

fn in_scope(tag: &str, part: &str) -> String {
    let names: String = PREFIXES
        .iter()
        .map(|(p, uri)| format!(" xmlns:{p}=\"{uri}\""))
        .collect();
    format!("<{tag}{names}>{part}</{tag}>")
}

fn declaring(text: &str, there: impl Fn(&str) -> bool) -> String {
    let Some(end) = text.find('>') else {
        return text.to_string();
    };
    let end = if text[..end].ends_with('/') {
        end - 1
    } else {
        end
    };
    let names: String = PREFIXES
        .iter()
        .filter(|(p, _)| {
            !there(p)
                && !text[..end].contains(&format!(" xmlns:{p}="))
                && ['<', '"', '>', ' ']
                    .iter()
                    .any(|c| text.contains(&format!("{c}{p}:")))
        })
        .map(|(p, uri)| format!(" xmlns:{p}=\"{uri}\""))
        .collect();
    format!("{}{names}{}", &text[..end], &text[end..])
}

fn all_declared(was: &str, now: &str) -> Result<(), String> {
    let wrong = xml_tree::undeclared_in_values(now);
    if wrong.is_empty() || wrong.len() <= xml_tree::undeclared_in_values(was).len() {
        return Ok(());
    }
    Err(format!(
        "the prefixes are not declared: {}",
        wrong.join(", ")
    ))
}

const DATA: [&str; 16] = [
    "usualData",
    "pagesData",
    "pageData",
    "columnGroupData",
    "buttonGroupData",
    "popupData",
    "menuData",
    "inputData",
    "textData",
    "checkData",
    "radioData",
    "imageData",
    "pictureData",
    "calendarData",
    "spereadsheetData",
    "htmlDocumentData",
];

fn item_text(
    source: &str,
    made: &[Made],
    under: &HashMap<&str, Vec<usize>>,
    at: usize,
) -> Result<String, String> {
    let m = &made[at];
    let mut n = String::new();
    super::xml::escape(m.name, &mut n);
    let number: i64 = m.id.parse().map_err(|_| format!("the id {}", m.id))?;
    let kind = m.whole.tag_name().name();
    let menu = matches!(kind, "field" | "decoration");
    if !matches!(kind, "field" | "decoration" | "group" | "button") {
        return Err(format!("the item {} ({kind})", m.name));
    }
    let tip_id = number + if menu { 2 } else { 1 };
    let inside = |id: &str| -> Result<String, String> {
        under
            .get(id)
            .into_iter()
            .flatten()
            .map(|k| item_text(source, made, under, *k))
            .collect()
    };
    let mut parts = String::new();
    if menu {
        let id = (number + 1).to_string();
        parts.push_str("<lf:predefined>");
        parts.push_str(&context_menu(
            &format!(" id=\"{id}\" name=\"{n}КонтекстноеМеню\""),
            &inside(&id)?,
        ));
        parts.push_str("</lf:predefined>");
    }
    let tip_name = format!("id=\"{tip_id}\" name=\"{n}РасширеннаяПодсказка\"");
    parts.push_str("<lf:predefined>");
    match m.tooltip {
        Some(t) => {
            let own = &source[t.range()];
            let tag = tag_of(own);
            let rest = &own[1 + tag.len()..];
            let rest = rest
                .strip_suffix(&format!("</{tag}>"))
                .map_or_else(|| rest.to_string(), |r| format!("{r}</lf:extTooltip>"));
            parts.push_str(&format!("<lf:extTooltip {tip_name}{rest}"));
        }
        None => parts.push_str(&format!("<lf:extTooltipRef {tip_name}/>")),
    }
    parts.push_str("</lf:predefined>");
    let text = &source[m.whole.range()];
    let tag = tag_of(text);
    let named = format!(" id=\"{}\" name=\"{n}\"", m.id);
    let data = m
        .whole
        .children()
        .find(|c| c.is_element() && DATA.contains(&c.tag_name().name()));
    let out = match data {
        Some(d) => {
            let cut = d.range().start - m.whole.range().start;
            format!(
                "<{tag}{named}{}{parts}{}",
                &text[1 + tag.len()..cut],
                &text[cut..]
            )
        }
        None => with_inside(&format!("<{tag}{named}{}", &text[1 + tag.len()..]), &parts)?,
    };
    with_inside(&out, &inside(m.id)?)
}

fn context_menu(attributes: &str, items: &str) -> String {
    if items.is_empty() {
        format!("<lf:contextMenuRef{attributes}/>")
    } else {
        format!("<lf:contextMenu{attributes} kind=\"ContextMenu\">{items}</lf:contextMenu>")
    }
}

pub(super) fn with_elements(elements: &str, elchs: &str) -> Result<String, String> {
    let source = in_scope("elchs", elchs);
    let doc = xml_tree::parse(&source).map_err(|e| format!("the items of the code: {e}"))?;
    let changes: Vec<Node> = doc
        .root_element()
        .children()
        .filter(Node::is_element)
        .collect();
    let whole_of = |id: &str| {
        changes
            .iter()
            .filter(|c| c.attribute("type") == Some("3") && c.attribute("id") == Some(id))
            .find_map(|c| c.children().find(Node::is_element))
    };
    let mut made = Vec::new();
    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        let of = |a: &str| c.attribute(a).ok_or_else(|| format!("an item without {a}"));
        let (id, name) = (of("id")?, of("name")?);
        let whole =
            whole_of(id).ok_or_else(|| format!("the item {name} without its description"))?;
        let next = |by: i64| id.parse::<i64>().map(|n| (n + by).to_string());
        let by = if matches!(whole.tag_name().name(), "group" | "button") {
            1
        } else {
            2
        };
        let tooltip = next(by).ok().and_then(|t| whole_of(&t));
        made.push(Made {
            id,
            name,
            pid: of("pid")?,
            aid: c.attribute("aid").unwrap_or("0"),
            whole,
            tooltip,
        });
    }
    if made.is_empty() {
        return Ok(elements.to_string());
    }
    let mut under: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut before: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, m) in made.iter().enumerate() {
        let sibling = made.iter().position(|x| x.id == m.aid);
        if m.aid == "0" {
            under.entry(m.pid).or_default().push(k);
        } else if let Some(s) = sibling {
            let list = under
                .values_mut()
                .chain(before.values_mut())
                .find(|l| l.contains(&s))
                .ok_or_else(|| format!("the item {} before one not made yet", m.name))?;
            let at = list.iter().position(|x| *x == s).unwrap_or(list.len());
            list.insert(at, k);
        } else {
            before.entry(m.aid).or_default().push(k);
        }
    }
    let text = elements.trim_start_matches('\u{feff}');
    let bom = &elements[..elements.len() - text.len()];
    let form = xml_tree::parse(text).map_err(|e| format!("the items of the form: {e}"))?;
    let described = |id: &str| {
        form.descendants()
            .find(|n| n.attribute("id") == Some(id) && n.attribute("name").is_some())
    };
    let root = form.root_element();
    let declared =
        |p: &str| matches!(p, "xs" | "xsi") || root.namespaces().any(|n| n.name() == Some(p));
    let texts = |list: &[usize]| -> Result<String, String> {
        list.iter()
            .map(|k| Ok(declaring(&item_text(&source, &made, &under, *k)?, declared)))
            .collect()
    };
    let mut inserts: Vec<(usize, usize, String)> = Vec::new();
    for (id, list) in &before {
        let n = described(id).ok_or_else(|| format!("no item {id} to put others before"))?;
        inserts.push((n.range().start, n.range().start, texts(list)?));
    }
    let of_code: std::collections::HashSet<String> = made
        .iter()
        .flat_map(|m| {
            let menu = matches!(m.whole.tag_name().name(), "field" | "decoration");
            let menu = m.id.parse::<i64>().ok().filter(|_| menu);
            [Some(m.id.to_string()), menu.map(|id| (id + 1).to_string())]
        })
        .flatten()
        .collect();
    for (pid, list) in &under {
        if of_code.contains(*pid) {
            continue;
        }
        let parent = if *pid == "0" {
            Some(form.root_element())
        } else {
            described(pid)
        };
        let Some(parent) = parent else {
            continue;
        };
        let range = parent.range();
        let own = &text[range.clone()];
        if parent.tag_name().name() == "contextMenuRef" {
            let attributes = own[1 + tag_of(own).len()..]
                .trim_end_matches("/>")
                .trim_end();
            inserts.push((
                range.start,
                range.end,
                context_menu(attributes, &texts(list)?),
            ));
            continue;
        }
        let close = format!("</{}>", tag_of(own));
        if own.ends_with(&close) {
            let at = range.end - close.len();
            inserts.push((at, at, texts(list)?));
        } else {
            inserts.push((
                range.end - 2,
                range.end,
                format!(">{}{close}", texts(list)?),
            ));
        }
    }
    inserts.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let mut out = text.to_string();
    for (from, to, what) in inserts {
        out.replace_range(from..to, &what);
    }
    xml_tree::parse(&out).map_err(|e| format!("the items with those of the code: {e}"))?;
    all_declared(text, &out)?;
    Ok(format!("{bom}{out}"))
}

fn item<'a, 'i>(form: &'a roxmltree::Document<'i>, name: &str) -> Option<Node<'a, 'i>> {
    form.descendants().find(|n| {
        n.attribute("name") == Some(name)
            && n.attribute("id").is_some()
            && n.parent()
                .is_none_or(|p| p.tag_name().name() != "predefined")
    })
}

pub(super) type Properties = std::collections::BTreeMap<u32, String>;

pub(super) fn note_properties(now: &mut Properties, text: &str) {
    const OPEN: &str = "<lf:elemcs type=\"3\" id=\"0\"";
    const CLOSE: &str = "</lf:elemcs>";
    let mut rest = text;
    while let Some(at) = rest.find(OPEN) {
        rest = &rest[at..];
        let Some(end) = rest.find(CLOSE).map(|k| k + CLOSE.len()) else {
            return;
        };
        let source = in_scope("p", &rest[..end]);
        rest = &rest[end..];
        let Ok(doc) = xml_tree::parse(&source) else {
            eprintln!(
                "yellowcode: a change of the properties of a form is not kept for synchException"
            );
            continue;
        };
        for prop in doc
            .descendants()
            .filter(|n| n.tag_name().name() == "prop")
            .filter(|n| {
                n.parent()
                    .is_some_and(|p| p.tag_name().name() == "addProps")
            })
        {
            if let Some(id) = id_of(prop) {
                now.insert(id, source[prop.range()].to_string());
            }
        }
    }
}

fn id_of(prop: Node) -> Option<u32> {
    child(prop, "id")?.text()?.trim().parse().ok()
}

pub(super) fn with_properties(elements: &str, now: &Properties) -> Result<String, String> {
    if now.is_empty() {
        return Ok(elements.to_string());
    }
    let text = elements.trim_start_matches('\u{feff}');
    let bom = &elements[..elements.len() - text.len()];
    let doc = xml_tree::parse(text).map_err(|e| format!("the items of the form: {e}"))?;
    let root = doc.root_element();
    let all = child(root, "addProps").ok_or("the form has no additional properties")?;
    let there: Vec<(u32, std::ops::Range<usize>)> = all
        .children()
        .filter_map(|p| Some((id_of(p)?, p.range())))
        .collect();
    let end = there
        .last()
        .map(|(_, r)| r.end)
        .ok_or("no additional property")?;
    let declared =
        |p: &str| matches!(p, "xs" | "xsi") || root.namespaces().any(|n| n.name() == Some(p));
    let mut out = text.to_string();
    for (id, prop) in now.iter().rev() {
        let range = match there.iter().find(|(i, _)| i >= id) {
            Some((i, r)) if i == id => r.clone(),
            Some((_, r)) => r.start..r.start,
            None => end..end,
        };
        out.replace_range(range, &declaring(prop, declared));
    }
    xml_tree::parse(&out).map_err(|e| format!("the items with the properties: {e}"))?;
    all_declared(text, &out)?;
    Ok(format!("{bom}{out}"))
}

pub(super) fn with_title(
    elements: &str,
    layout: &str,
    title: &str,
) -> Result<(String, String), String> {
    let own = |doc: &roxmltree::Document<'_>| {
        doc.root_element()
            .children()
            .find(|c| c.tag_name().name() == "title")
            .map(|t| (t.range(), t.text().unwrap_or_default().to_string()))
    };
    let text = elements.trim_start_matches('\u{feff}');
    let bom = &elements[..elements.len() - text.len()];
    let doc = xml_tree::parse(text).map_err(|e| format!("the items of the form: {e}"))?;
    let there = own(&doc);
    if title.is_empty() || there.as_ref().is_some_and(|(_, t)| t == title) {
        return Ok((elements.to_string(), layout.to_string()));
    }
    let mut told = String::new();
    super::xml::escape(title, &mut told);
    let range = match there {
        Some((range, _)) => range,
        None => {
            let at = doc
                .root_element()
                .children()
                .find(|c| c.tag_name().name() == "navigator")
                .ok_or("no place for the title of the form")?
                .range()
                .start;
            at..at
        }
    };
    let mut whole = text.to_string();
    whole.replace_range(range, &format!("<lf:title>{told}</lf:title>"));
    xml_tree::parse(&whole).map_err(|e| format!("the items with the title: {e}"))?;
    let node = format!(
        "<hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e><hlfl:title>{told}</hlfl:title></hlfl:e>\
</hlfl:elem></hlfl:item>"
    );
    let laid = with_layout(layout, "", &node, "")?;
    Ok((format!("{bom}{whole}"), laid))
}

pub(super) fn names_of(elements: &str) -> Result<std::collections::HashSet<String>, String> {
    let form = xml_tree::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the items of the form: {e}"))?;
    Ok(form
        .descendants()
        .filter(|n| {
            n.attribute("id").is_some()
                && n.parent()
                    .is_none_or(|p| p.tag_name().name() != "predefined")
        })
        .filter_map(|n| n.attribute("name"))
        .map(str::to_string)
        .collect())
}

pub(super) fn moved(
    elements: &str,
    name: &str,
    parent: Option<&str>,
    next: Option<&str>,
) -> Option<String> {
    let form = xml_tree::parse(elements).ok()?;
    let id = |name: &str| item(&form, name)?.attribute("id");
    let into = match parent {
        Some(p) => id(p)?,
        None => "0",
    };
    let before = match next {
        Some(n) => id(n)?,
        None => "0",
    };
    super::query::apply_static_move_to_elements(elements, id(name)?, into, before, None, None)
        .map(|(now, _)| now)
}

struct Laid {
    name: String,
    parent: Option<String>,
    text: String,
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

fn end_of(list: &[Laid], at: usize) -> usize {
    let mut names = vec![list[at].name.as_str()];
    let mut k = at + 1;
    while let Some(n) = list.get(k) {
        match n.parent.as_deref() {
            None => {}
            Some(p) if names.contains(&p) => names.push(&n.name),
            Some(_) => break,
        }
        k += 1;
    }
    k
}

fn changed(text: &str, node: Node, source: &str, change: Node) -> String {
    let own = &text[node.range()];
    let tag = tag_of(own);
    let mut attributes = String::new();
    let head_end = own.find('>').unwrap_or(own.len());
    let head = own[1 + tag.len()..head_end].trim_end_matches('/');
    let new_text = &source[change.range()];
    let new_head = {
        let t = tag_of(new_text);
        let end = new_text.find('>').unwrap_or(new_text.len());
        new_text[1 + t.len()..end].trim_end_matches('/')
    };
    let list = |h: &str| -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut rest = h;
        while let Some(eq) = rest.find("=\"") {
            let name = rest[..eq].trim().to_string();
            let Some(end) = rest[eq + 2..].find('"') else {
                break;
            };
            out.push((name, rest[eq + 2..eq + 2 + end].to_string()));
            rest = &rest[eq + 3 + end..];
        }
        out
    };
    let mut set = list(head);
    for (name, value) in list(new_head) {
        match set.iter_mut().find(|(n, _)| *n == name) {
            Some(old) => old.1 = value,
            None => set.push((name, value)),
        }
    }
    for (name, value) in set {
        attributes.push_str(&format!(" {name}=\"{value}\""));
    }
    let mut parts: Vec<(String, String)> = node
        .children()
        .filter(Node::is_element)
        .map(|c| (c.tag_name().name().to_string(), text[c.range()].to_string()))
        .collect();
    for c in change.children().filter(Node::is_element) {
        let name = c.tag_name().name();
        let new = match child(node, name) {
            Some(old) if name == "e" => changed(text, old, source, c),
            _ => source[c.range()].to_string(),
        };
        match parts.iter_mut().find(|(n, _)| n == name) {
            Some(p) => p.1 = new,
            None if matches!(name, "title" | "tooltip") => parts.insert(0, (name.into(), new)),
            None => parts.push((name.into(), new)),
        }
    }
    let inner: String = if parts.is_empty() {
        change.text().map_or_else(
            || {
                own.get(head_end + 1..own.len().saturating_sub(tag.len() + 3))
                    .unwrap_or("")
                    .to_string()
            },
            |_| {
                new_text
                    .get(new_text.find('>').map_or(0, |k| k + 1)..)
                    .and_then(|t| t.rfind("</").map(|k| t[..k].to_string()))
                    .unwrap_or_default()
            },
        )
    } else {
        parts.into_iter().map(|(_, t)| t).collect()
    };
    format!("<{tag}{attributes}>{inner}</{tag}>")
}

pub(super) fn with_layout(
    layout: &str,
    pre: &str,
    post: &str,
    manifests: &str,
) -> Result<String, String> {
    let from = layout.find("<hippo").ok_or("no layout")?;
    let open = from + layout[from..].find('>').ok_or("the layout is not closed")? + 1;
    let close = layout.rfind("</hippo>").ok_or("the layout is not closed")?;
    let here = |p: &str| matches!(p, "xs" | "xsi" | "hlfl");
    let nodes = |part: &str| -> Result<Vec<(Laid, bool, Option<usize>)>, String> {
        let source = in_scope("p", part);
        let doc = xml_tree::parse(&source).map_err(|e| format!("the layout: {e}"))?;
        doc.root_element()
            .children()
            .filter(Node::is_element)
            .map(|n| {
                Ok((
                    Laid {
                        name: n
                            .attribute("name")
                            .ok_or("a node of the layout without a name")?
                            .to_string(),
                        parent: child(n, "parent")
                            .map(|p| p.text().unwrap_or_default().to_string()),
                        text: source[n.range()].to_string(),
                    },
                    n.attribute("create") == Some("true"),
                    n.attribute("index").and_then(|i| i.parse().ok()),
                ))
            })
            .collect()
    };
    let mut list: Vec<Laid> = nodes(&layout[open..close])?
        .into_iter()
        .map(|(n, ..)| n)
        .collect();
    let mut last = None;
    for (node, create, index) in nodes(pre)?.into_iter().chain(nodes(post)?) {
        let there = list.iter().position(|n| n.name == node.name);
        if !create {
            let Some(at) = there else {
                continue;
            };
            let (a, b) = (in_scope("p", &list[at].text), in_scope("p", &node.text));
            let (da, db) = (
                xml_tree::parse(&a).map_err(|e| format!("the layout of {}: {e}", node.name))?,
                xml_tree::parse(&b).map_err(|e| format!("the layout of {}: {e}", node.name))?,
            );
            let elem = |d: &roxmltree::Document<'_>| -> Option<std::ops::Range<usize>> {
                let item = d.root_element().children().find(Node::is_element)?;
                child(item, "elem").map(|e| e.range())
            };
            let (Some(ra), Some(rb)) = (elem(&da), elem(&db)) else {
                continue;
            };
            let node_at = |d: &roxmltree::Document<'_>, r: &std::ops::Range<usize>| {
                d.descendants()
                    .find(|n| n.is_element() && n.range() == *r)
                    .map(|n| n.id())
            };
            let (Some(ia), Some(ib)) = (node_at(&da, &ra), node_at(&db, &rb)) else {
                continue;
            };
            let (Some(na), Some(nb)) = (da.get_node(ia), db.get_node(ib)) else {
                continue;
            };
            let new = changed(&a, na, &b, nb);
            let shift = in_scope("p", "").len() - "</p>".len();
            list[at]
                .text
                .replace_range(ra.start - shift..ra.end - shift, &new);
            list[at].text = declaring(&list[at].text, here);
            continue;
        }
        if there.is_some() {
            return Err(format!("the node {} is there already", node.name));
        }
        let at = match &node.parent {
            None => last.map_or(list.len(), |k: usize| k + 1),
            Some(p) => {
                let parent = list
                    .iter()
                    .position(|n| n.name == *p)
                    .ok_or_else(|| format!("the node {} without its parent {p}", node.name))?;
                let siblings: Vec<usize> = (0..list.len())
                    .filter(|k| list[*k].parent.as_deref() == Some(p))
                    .collect();
                match index.and_then(|i| siblings.get(i)) {
                    Some(before) => *before,
                    None => match siblings.last() {
                        Some(s) => end_of(&list, *s),
                        None => parent + 1,
                    },
                }
            }
        };
        let mut node = node;
        if let Some(i) = index {
            node.text = node.text.replacen(&format!(" index=\"{i}\""), "", 1);
        }
        node.text = declaring(&node.text, here);
        list.insert(at, node);
        last = Some(at);
    }
    let body: String = list.into_iter().map(|n| n.text).collect();
    let mut out = format!("{}{body}{}", &layout[..open], &layout[close..]);
    if !manifests.is_empty() {
        let source = in_scope("p", manifests);
        let doc = xml_tree::parse(&source).map_err(|e| format!("the pictures: {e}"))?;
        let manifests: String = doc
            .root_element()
            .children()
            .filter(Node::is_element)
            .map(|m| declaring(&source[m.range()], here))
            .collect();
        match out.find("</picmnf>") {
            Some(k) => out.insert_str(k, &manifests),
            None => out.insert_str(from, &format!("<picmnf>{manifests}</picmnf>")),
        }
    }
    xml_tree::parse(out.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the layout with the items of the code: {e}"))?;
    let given = |layout: &str| {
        format!(
            "<response xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{}</response>",
            super::call::synch_layout(layout)
        )
    };
    all_declared(&given(layout), &given(&out))?;
    Ok(out)
}
