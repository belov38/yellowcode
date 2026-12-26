use std::collections::{HashMap, HashSet};

struct Block {
    root: String,
    parent: String,
    items: String,
}

fn head_of(item: &str) -> Option<(&str, Option<&str>)> {
    let name = item.split_once("<hlfl:item name=\"")?.1.split_once('"')?.0;
    let parent = item
        .split_once("><hlfl:parent>")
        .and_then(|(_, r)| r.split_once("</hlfl:parent>"))
        .map(|(p, _)| p);
    Some((name, parent))
}

fn place_of(list: &[String], name: &str) -> Option<usize> {
    list.iter()
        .position(|c| c == name || c.strip_prefix(name).is_some_and(|r| r.starts_with('#')))
}

struct Change<'a> {
    kind: &'a str,
    id: &'a str,
    pid: &'a str,
    aid: &'a str,
}

fn unplaced<'a>(
    changes: &[Change<'a>],
    form: &roxmltree::Document,
    submenus: &HashSet<String>,
) -> Option<&'a str> {
    let created: HashSet<&str> = changes
        .iter()
        .filter(|c| c.kind == "0")
        .map(|c| c.id)
        .collect();
    let parent = |id: &str| {
        let item = form
            .descendants()
            .find(|n| n.attribute("id") == Some(id) && n.attribute("name").is_some())?;
        item.ancestors()
            .skip(1)
            .find(|n| n.attribute("name").is_some())
            .and_then(|n| n.attribute("id"))
            .or(Some("0"))
    };
    let parents: HashMap<&str, &str> = changes
        .iter()
        .filter(|c| c.kind == "0")
        .map(|c| (c.id, c.pid))
        .collect();
    let in_submenu = |mut pid: &'a str| {
        for _ in 0..parents.len() {
            pid = parents.get(pid).copied().unwrap_or(pid);
        }
        form.descendants()
            .find(|n| n.attribute("id") == Some(pid) && n.attribute("name").is_some())
            .and_then(|n| n.attribute("name"))
            .is_some_and(|n| submenus.contains(n))
    };
    let mut disturbed: HashSet<&str> = HashSet::new();
    for c in changes.iter().filter(|c| !created.contains(c.id)) {
        if matches!(c.kind, "1" | "2") {
            disturbed.extend(parent(c.id));
        }
        if c.kind == "2" {
            disturbed.insert(c.pid);
        }
    }
    let mut filled: HashMap<&str, &str> = HashMap::new();
    for c in changes {
        let of_code = created.contains(c.id);
        if of_code
            && c.aid != "0"
            && !created.contains(c.pid)
            && !in_submenu(c.pid)
            && (c.kind == "2" || disturbed.contains(c.pid))
        {
            return Some(c.id);
        }
        if of_code && c.kind != "1" {
            filled.insert(c.pid, c.id);
        }
        if !of_code
            && c.kind == "2"
            && !in_submenu(c.pid)
            && (c.aid == "0" || created.contains(c.aid))
            && let Some(id) = filled.get(c.pid)
        {
            return Some(id);
        }
    }
    None
}

pub(crate) fn placed(
    created: &str,
    elchs: &str,
    elements: &str,
    layout: &str,
    was: &str,
    submenus: &HashSet<String>,
) -> Result<Option<String>, String> {
    let wrapped = format!(
        "<elchs xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{elchs}</elchs>"
    );
    let (Ok(doc), Ok(form), Ok(was)) = (
        xml_tree::parse(&wrapped),
        xml_tree::parse(elements.trim_start_matches('\u{feff}')),
        xml_tree::parse(was.trim_start_matches('\u{feff}')),
    ) else {
        return Ok(None);
    };
    let changes: Vec<Change> = doc
        .root_element()
        .children()
        .filter_map(|c| {
            Some(Change {
                kind: c.attribute("type")?,
                id: c.attribute("id")?,
                pid: c.attribute("pid").unwrap_or("0"),
                aid: c.attribute("aid").unwrap_or("0"),
            })
        })
        .collect();
    if let Some(id) = unplaced(&changes, &was, submenus) {
        let name = doc
            .root_element()
            .children()
            .find(|c| c.attribute("type") == Some("0") && c.attribute("id") == Some(id))
            .and_then(|c| c.attribute("name"))
            .unwrap_or(id);
        return Err(format!(
            "the place of the item {name} the code put into a list whose items it moved"
        ));
    }
    Ok(in_places(created, &doc, &form, layout))
}

fn in_places(
    created: &str,
    doc: &roxmltree::Document,
    form: &roxmltree::Document,
    layout: &str,
) -> Option<String> {
    let entries: Vec<_> = doc
        .root_element()
        .children()
        .filter(|c| c.is_element())
        .collect();
    let of_type = |t: &'static str| {
        entries
            .iter()
            .filter(move |c| c.attribute("type") == Some(t))
    };
    if !of_type("0").any(|c| c.attribute("aid").is_some_and(|a| a != "0")) {
        return None;
    }
    let mut names: HashMap<&str, String> = HashMap::new();
    let esc = |name: &str| {
        let mut out = String::new();
        super::xml::escape(name, &mut out);
        out
    };
    for n in form.descendants() {
        if let (Some(id), Some(name)) = (n.attribute("id"), n.attribute("name")) {
            names.entry(id).or_insert_with(|| esc(name));
        }
    }
    for c in of_type("0") {
        if let (Some(id), Some(name)) = (c.attribute("id"), c.attribute("name")) {
            names.insert(id, esc(name));
        }
    }
    let mut order: Vec<String> = Vec::new();
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    for item in super::hippo::laid_out_items(layout) {
        if let Some((name, Some(parent))) = head_of(item) {
            if !children.contains_key(parent) {
                order.push(parent.to_string());
            }
            children
                .entry(parent.to_string())
                .or_default()
                .push(name.to_string());
        }
    }
    let laid: HashSet<String> = children
        .iter()
        .flat_map(|(p, c)| c.iter().chain([p]))
        .cloned()
        .collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut block_of: HashMap<String, usize> = HashMap::new();
    for item in super::hippo::laid_out_items(created) {
        let (name, parent) = head_of(item)?;
        let at = match parent {
            None => blocks.len().checked_sub(1)?,
            Some(p) => match block_of.get(p) {
                Some(at) => *at,
                None => {
                    blocks.push(Block {
                        root: name.to_string(),
                        parent: p.to_string(),
                        items: String::new(),
                    });
                    blocks.len() - 1
                }
            },
        };
        block_of.insert(name.to_string(), at);
        blocks[at].items.push_str(item);
    }
    let block_named = |name: &str| {
        blocks
            .iter()
            .position(|b| place_of(std::slice::from_ref(&b.root), name).is_some())
    };
    for c in of_type("0") {
        let name = names.get(c.attribute("id")?)?;
        let Some(at) = block_named(name) else {
            continue;
        };
        if !laid.contains(&blocks[at].parent) {
            continue;
        }
        let list = children.entry(blocks[at].parent.clone()).or_default();
        let anchor = c.attribute("aid").filter(|a| *a != "0");
        let place = anchor.and_then(|a| {
            names.get(a).and_then(|n| place_of(list, n)).or_else(|| {
                form.descendants()
                    .find(|n| n.attribute("id") == Some(a) && n.attribute("name").is_some())?
                    .next_siblings()
                    .skip(1)
                    .filter_map(|n| n.attribute("name"))
                    .find_map(|n| place_of(list, &esc(n)))
            })
        });
        match place {
            Some(p) => list.insert(p, blocks[at].root.clone()),
            None => list.push(blocks[at].root.clone()),
        }
    }
    let under: HashSet<&String> = children.values().flatten().collect();
    let roots: Vec<String> = order
        .iter()
        .filter(|p| !under.contains(p))
        .cloned()
        .collect();
    let mut out = String::with_capacity(created.len());
    let mut done = vec![false; blocks.len()];
    let mut stack: Vec<String> = roots.into_iter().rev().collect();
    while let Some(name) = stack.pop() {
        if let Some(at) = blocks.iter().position(|b| b.root == name) {
            if !done[at] {
                done[at] = true;
                let list = &children[&blocks[at].parent];
                let index = list.iter().position(|c| *c == name)?;
                let head = format!("<hlfl:item name=\"{name}\" create=\"true\"");
                let before_own = list[index + 1..]
                    .iter()
                    .any(|c| !blocks.iter().any(|b| b.root == *c));
                if before_own && !blocks[at].items.starts_with(&format!("{head} index=")) {
                    out.push_str(&blocks[at].items.replacen(
                        &head,
                        &format!("{head} index=\"{index}\""),
                        1,
                    ));
                } else {
                    out.push_str(&blocks[at].items);
                }
            }
            continue;
        }
        if let Some(c) = children.get(&name) {
            stack.extend(c.iter().rev().cloned());
        }
    }
    for (at, b) in blocks.iter().enumerate() {
        if !done[at] {
            out.push_str(&b.items);
        }
    }
    Some(out)
}
