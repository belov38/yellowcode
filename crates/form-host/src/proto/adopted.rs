use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock, Weak};

use bsl_prim::fold_name;
use md_model::Configuration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdoptedFormEvent {
    pub event_guid: brace::Guid,
    pub handler: String,
    pub call_type: u8,
}

#[derive(Clone, Debug)]
pub struct AdoptedFormLayer {
    pub ext_name: String,
    pub encoded_ext_name: String,
    pub security_info: String,
    pub ext_form_id: brace::Guid,
    pub form_xml: String,
    pub source: String,
    pub safe_mode: bool,
    pub events: Vec<AdoptedFormEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedCommand {
    pub id: i32,
    pub name: String,
    pub action: String,
}

#[derive(Clone)]
struct MergedForm {
    xml: Arc<str>,
    commands: Arc<[MergedCommand]>,
}

struct ConfigEntry {
    owner: Weak<dyn mdconf::CodecState>,
    by_form: HashMap<brace::Guid, Arc<[AdoptedFormLayer]>>,
    by_ext_form: HashMap<brace::Guid, Arc<str>>,
    merged: HashMap<brace::Guid, MergedForm>,
}

static REGISTRY: OnceLock<RwLock<HashMap<usize, ConfigEntry>>> = OnceLock::new();

fn registry() -> &'static RwLock<HashMap<usize, ConfigEntry>> {
    REGISTRY.get_or_init(|| RwLock::new(HashMap::new()))
}

fn owner_key(cfg: &Configuration) -> Option<(usize, Weak<dyn mdconf::CodecState>)> {
    let root_info = cfg.root_info.as_ref()?;
    let ptr = Arc::as_ptr(root_info) as *const () as usize;
    Some((ptr, Arc::downgrade(root_info)))
}

pub fn register(cfg: &Configuration, forms: HashMap<brace::Guid, Vec<AdoptedFormLayer>>) {
    let Some((key, weak)) = owner_key(cfg) else {
        return;
    };
    let mut by_form = HashMap::with_capacity(forms.len());
    let mut by_ext_form = HashMap::new();
    for (base_id, layers) in forms {
        if layers.is_empty() {
            continue;
        }
        let base = super::session::form_source(cfg, base_id).unwrap_or_default();
        for l in &layers {
            let text = appobj::intercepts::client_text(&base, &l.source);
            by_ext_form.insert(l.ext_form_id, Arc::from(text));
        }
        by_form.insert(base_id, Arc::from(layers));
    }
    let mut map = registry().write().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, v| v.owner.strong_count() > 0);
    if by_form.is_empty() {
        map.remove(&key);
    } else {
        map.insert(
            key,
            ConfigEntry {
                owner: weak,
                by_form,
                by_ext_form,
                merged: HashMap::new(),
            },
        );
    }
}

pub(crate) fn layers(cfg: &Configuration, form_id: brace::Guid) -> Option<Arc<[AdoptedFormLayer]>> {
    let (key, _) = owner_key(cfg)?;
    let map = registry().read().unwrap_or_else(|e| e.into_inner());
    let entry = map.get(&key)?;
    if entry.owner.strong_count() == 0 {
        return None;
    }
    entry.by_form.get(&form_id).cloned()
}

pub(crate) fn all_layers(cfg: &Configuration) -> Vec<(brace::Guid, Arc<[AdoptedFormLayer]>)> {
    let Some((key, _)) = owner_key(cfg) else {
        return Vec::new();
    };
    let map = registry().read().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<_> = map
        .get(&key)
        .filter(|entry| entry.owner.strong_count() > 0)
        .into_iter()
        .flat_map(|entry| &entry.by_form)
        .map(|(id, layers)| (*id, layers.clone()))
        .collect();
    out.sort_by_key(|(id, _)| *id);
    out
}

pub(crate) fn merge_xml(cfg: &Configuration, form_id: brace::Guid, base_xml: Arc<str>) -> Arc<str> {
    let Some((key, _)) = owner_key(cfg) else {
        return base_xml;
    };
    let layers = {
        let map = registry().read().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = map.get(&key) else {
            return base_xml;
        };
        if entry.owner.strong_count() == 0 {
            return base_xml;
        }
        if let Some(m) = entry.merged.get(&form_id) {
            return m.xml.clone();
        }
        match entry.by_form.get(&form_id) {
            Some(l) => l.clone(),
            None => return base_xml,
        }
    };
    let (xml_str, cmds) = merge_form_xml(&base_xml, &layers);
    let merged = MergedForm {
        xml: Arc::from(xml_str),
        commands: Arc::from(cmds),
    };
    let out = merged.xml.clone();
    let mut map = registry().write().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = map.get_mut(&key)
        && entry.owner.strong_count() > 0
    {
        entry.merged.insert(form_id, merged);
    }
    out
}

pub(crate) fn added_commands(cfg: &Configuration, form_id: brace::Guid) -> Arc<[MergedCommand]> {
    let Some((key, _)) = owner_key(cfg) else {
        return Arc::from([]);
    };
    {
        let map = registry().read().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.get(&key)
            && entry.owner.strong_count() > 0
        {
            if let Some(m) = entry.merged.get(&form_id) {
                return m.commands.clone();
            }
            if !entry.by_form.contains_key(&form_id) {
                return Arc::from([]);
            }
        } else {
            return Arc::from([]);
        }
    }
    let _ = super::descr::form_xml_arc(cfg, form_id);
    let map = registry().read().unwrap_or_else(|e| e.into_inner());
    map.get(&key)
        .filter(|e| e.owner.strong_count() > 0)
        .and_then(|e| e.merged.get(&form_id))
        .map(|m| m.commands.clone())
        .unwrap_or_else(|| Arc::from([]))
}

pub(crate) fn client_source(cfg: &Configuration, ext_form_id: brace::Guid) -> Option<Arc<str>> {
    let (key, _) = owner_key(cfg)?;
    let map = registry().read().unwrap_or_else(|e| e.into_inner());
    map.get(&key)
        .filter(|entry| entry.owner.strong_count() > 0)?
        .by_ext_form
        .get(&ext_form_id)
        .cloned()
}

pub(crate) fn module_src(cfg: &Configuration, id: &str) -> Option<Vec<u8>> {
    let rest = id.strip_prefix("urn:module:extnmd:")?;
    let (guid_str, attrs) = rest.split_once("@property='")?;
    let ext_form_id = brace::Guid::parse(guid_str)?;
    let (prop, tail) = attrs.split_once('\'')?;
    if prop != "32e087ab-1491-49b6-aba7-43571b41ac2b" {
        return None;
    }
    let ext = tail
        .split(';')
        .find_map(|part| part.strip_prefix("ext='")?.strip_suffix('\''))
        .filter(|&e| e == "3" || e == "4")?;
    let src = client_source(cfg, ext_form_id)?;
    let part = super::session::form_module_part(&src, ext);
    let mut out = Vec::with_capacity(3 + part.len());
    out.extend_from_slice(b"\xef\xbb\xbf");
    out.extend_from_slice(part.as_bytes());
    Some(out)
}

pub(crate) fn ext_form_module_id(
    ext_form_id: brace::Guid,
    source: &str,
    ext: &str,
    encoded_ext_name: &str,
) -> String {
    let ver = super::session::token(source.as_bytes());
    format!(
        "urn:module:extnmd:{ext_form_id}@property='32e087ab-1491-49b6-aba7-43571b41ac2b';ext='{ext}';version='{ver}';extension='{encoded_ext_name}'"
    )
}

pub(crate) fn call_type_str(call_type: u8) -> &'static str {
    match call_type {
        1 => "After",
        2 => "Override",
        _ => "Before",
    }
}

fn merged_command_id(taken: &HashSet<i32>, own: Option<i32>) -> i32 {
    match own {
        Some(id) if id >= 1_000_000 => taken.iter().copied().max().unwrap_or(0).max(id) + 1,
        _ => (1..)
            .find(|n| !taken.contains(n) && Some(*n) != own)
            .unwrap_or(i32::MAX),
    }
}

pub(crate) fn merge_form_xml(
    base_xml: &str,
    layers: &[AdoptedFormLayer],
) -> (String, Vec<MergedCommand>) {
    let mut current = base_xml.to_string();
    let mut added_commands = Vec::new();
    let Ok(base_doc) = xml_tree::parse(&current) else {
        return (current, added_commands);
    };

    let mut attr_names: HashSet<String> = HashSet::new();
    let mut attr_ids: HashSet<i32> = HashSet::new();
    let mut max_attr_id: i32 = 0;

    let mut cmd_names: HashSet<String> = HashSet::new();
    let mut cmd_ids: HashSet<i32> = HashSet::new();

    let mut item_names: HashSet<String> = HashSet::new();
    let mut item_ids: HashSet<i32> = HashSet::new();
    let mut max_item_id: i32 = 0;

    let root = base_doc.root_element();
    for ch in root.children().filter(|n| n.is_element()) {
        match ch.tag_name().name() {
            "Attributes" => {
                for a in ch
                    .children()
                    .filter(|n| n.is_element() && n.tag_name().name() == "Attribute")
                {
                    if let Some(name) = a.attribute("name") {
                        attr_names.insert(fold_name(name));
                    }
                    if let Some(id) = a.attribute("id").and_then(|s| s.parse::<i32>().ok()) {
                        attr_ids.insert(id);
                        max_attr_id = max_attr_id.max(id);
                    }
                }
            }
            "Commands" => {
                for c in ch
                    .children()
                    .filter(|n| n.is_element() && n.tag_name().name() == "Command")
                {
                    if let Some(name) = c.attribute("name") {
                        cmd_names.insert(fold_name(name));
                    }
                    if let Some(id) = c.attribute("id").and_then(|s| s.parse::<i32>().ok()) {
                        cmd_ids.insert(id);
                    }
                }
            }
            "AutoCommandBar" | "ChildItems" => {
                collect_items_meta(ch, &mut item_names, &mut item_ids, &mut max_item_id);
            }
            _ => {}
        }
    }

    for layer in layers {
        let Ok(ldoc) = xml_tree::parse(&layer.form_xml) else {
            continue;
        };
        let lroot = ldoc.root_element();
        let mut new_attrs = String::new();
        let mut new_cmds = String::new();
        let mut item_inserts: Vec<ItemInsert> = Vec::new();

        for ch in lroot.children().filter(|n| n.is_element()) {
            match ch.tag_name().name() {
                "Attributes" => {
                    for a in ch
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().name() == "Attribute")
                    {
                        let Some(name) = a.attribute("name") else {
                            continue;
                        };
                        let folded = fold_name(name);
                        if !attr_names.insert(folded) {
                            continue;
                        }
                        let raw = &layer.form_xml[a.range()];
                        let orig_id = a.attribute("id").and_then(|s| s.parse::<i32>().ok());
                        let rewritten = match orig_id {
                            Some(id) if !attr_ids.contains(&id) => {
                                attr_ids.insert(id);
                                max_attr_id = max_attr_id.max(id);
                                raw.to_string()
                            }
                            _ => {
                                max_attr_id += 1;
                                let id = max_attr_id;
                                attr_ids.insert(id);
                                replace_node_id(a, &layer.form_xml, id)
                            }
                        };
                        new_attrs.push_str(&rewritten);
                    }
                }
                "Commands" => {
                    let mut commands: Vec<_> = ch
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().name() == "Command")
                        .filter_map(|c| Some((c.attribute("name")?, c)))
                        .collect();
                    commands.sort_by_cached_key(|(name, _)| fold_name(name));
                    for (name, c) in commands {
                        let folded = fold_name(name);
                        if !cmd_names.insert(folded) {
                            continue;
                        }
                        let own = c.attribute("id").and_then(|s| s.parse::<i32>().ok());
                        let new_id = merged_command_id(&cmd_ids, own);
                        cmd_ids.insert(new_id);
                        let action = c
                            .children()
                            .find(|x| x.is_element() && x.tag_name().name() == "Action")
                            .and_then(|x| x.text())
                            .unwrap_or("")
                            .to_string();
                        let rewritten = replace_node_id(c, &layer.form_xml, new_id);
                        new_cmds.push_str(&rewritten);
                        added_commands.push(MergedCommand {
                            id: new_id,
                            name: name.to_string(),
                            action,
                        });
                    }
                }
                "AutoCommandBar" => {
                    let target = ParentTarget::AutoCommandBar;
                    if let Some(ci) = ch
                        .children()
                        .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
                    {
                        collect_new_items(
                            ci,
                            &layer.form_xml,
                            target,
                            &mut item_names,
                            &mut item_ids,
                            &mut max_item_id,
                            &mut item_inserts,
                        );
                    }
                }
                "ChildItems" => {
                    collect_new_items(
                        ch,
                        &layer.form_xml,
                        ParentTarget::RootChildItems,
                        &mut item_names,
                        &mut item_ids,
                        &mut max_item_id,
                        &mut item_inserts,
                    );
                }
                _ => {}
            }
        }

        if !new_attrs.is_empty() {
            current = append_to_top_section(&current, "Attributes", &new_attrs);
        }
        if !new_cmds.is_empty() {
            current = append_to_top_section(&current, "Commands", &new_cmds);
        }
        if !item_inserts.is_empty() {
            current = apply_item_inserts(&current, &item_inserts);
        }
    }

    (current, added_commands)
}

#[derive(Clone, Debug)]
enum ParentTarget {
    RootChildItems,
    AutoCommandBar,
    Named(String),
}

struct ItemInsert {
    parent: ParentTarget,
    after_sibling: Option<String>,
    before_sibling: Option<String>,
    xml: String,
}

fn collect_items_meta(
    node: roxmltree::Node<'_, '_>,
    names: &mut HashSet<String>,
    ids: &mut HashSet<i32>,
    max_id: &mut i32,
) {
    for d in node.descendants().filter(|n| n.is_element()) {
        if let Some(name) = d.attribute("name") {
            names.insert(fold_name(name));
        }
        if let Some(id) = d.attribute("id").and_then(|s| s.parse::<i32>().ok()) {
            ids.insert(id);
            *max_id = (*max_id).max(id);
        }
    }
}

fn collect_new_items(
    child_items_node: roxmltree::Node<'_, '_>,
    layer_xml: &str,
    parent: ParentTarget,
    item_names: &mut HashSet<String>,
    item_ids: &mut HashSet<i32>,
    max_item_id: &mut i32,
    out: &mut Vec<ItemInsert>,
) {
    let children: Vec<roxmltree::Node<'_, '_>> = child_items_node
        .children()
        .filter(|n| n.is_element() && n.attribute("name").is_some())
        .collect();
    let existing_here: HashSet<String> = children
        .iter()
        .filter_map(|c| c.attribute("name"))
        .map(fold_name)
        .filter(|f| item_names.contains(f))
        .collect();

    let mut idx = 0usize;
    while idx < children.len() {
        let child = children[idx];
        let Some(name) = child.attribute("name") else {
            idx += 1;
            continue;
        };
        let folded = fold_name(name);
        if existing_here.contains(&folded) {
            if let Some(ci) = child
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
            {
                collect_new_items(
                    ci,
                    layer_xml,
                    ParentTarget::Named(folded),
                    item_names,
                    item_ids,
                    max_item_id,
                    out,
                );
            }
            idx += 1;
            continue;
        }
        let after_sibling = children[..idx]
            .iter()
            .rev()
            .filter_map(|s| s.attribute("name"))
            .map(fold_name)
            .find(|f| existing_here.contains(f));
        let mut combined = String::new();
        while idx < children.len() {
            let c = children[idx];
            let Some(nm) = c.attribute("name") else {
                idx += 1;
                continue;
            };
            let f = fold_name(nm);
            if existing_here.contains(&f) {
                break;
            }
            if !item_names.contains(&f) {
                combined.push_str(&rewrite_subtree_ids(
                    c,
                    layer_xml,
                    item_names,
                    item_ids,
                    max_item_id,
                ));
            }
            idx += 1;
        }
        let before_sibling = children[idx..]
            .iter()
            .filter_map(|s| s.attribute("name"))
            .map(fold_name)
            .find(|f| existing_here.contains(f));
        if !combined.is_empty() {
            out.push(ItemInsert {
                parent: parent.clone(),
                after_sibling,
                before_sibling,
                xml: combined,
            });
        }
    }
}

fn rewrite_subtree_ids(
    node: roxmltree::Node<'_, '_>,
    layer_xml: &str,
    item_names: &mut HashSet<String>,
    item_ids: &mut HashSet<i32>,
    max_item_id: &mut i32,
) -> String {
    let base_start = node.range().start;
    let raw = &layer_xml[node.range()];
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    for d in node.descendants().filter(|n| n.is_element()) {
        if let Some(name) = d.attribute("name") {
            item_names.insert(fold_name(name));
        }
        if let Some(attr) = d.attributes().find(|a| a.name() == "id")
            && let Ok(orig) = attr.value().parse::<i32>()
        {
            if item_ids.contains(&orig) {
                *max_item_id += 1;
                let fresh = *max_item_id;
                item_ids.insert(fresh);
                let vr = attr.range_value();
                replacements.push((
                    vr.start - base_start,
                    vr.end - base_start,
                    fresh.to_string(),
                ));
            } else {
                item_ids.insert(orig);
                *max_item_id = (*max_item_id).max(orig);
            }
        }
    }
    if replacements.is_empty() {
        return raw.to_string();
    }
    replacements.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut out = raw.to_string();
    for (s, e, val) in replacements {
        if e <= out.len() && s <= e {
            out.replace_range(s..e, &val);
        }
    }
    out
}

fn replace_node_id(node: roxmltree::Node<'_, '_>, layer_xml: &str, new_id: i32) -> String {
    let base_start = node.range().start;
    let raw = &layer_xml[node.range()];
    if let Some(attr) = node.attributes().find(|a| a.name() == "id") {
        let vr = attr.range_value();
        let mut out = raw.to_string();
        out.replace_range(
            (vr.start - base_start)..(vr.end - base_start),
            &new_id.to_string(),
        );
        out
    } else if let Some(pos) = raw.find('>') {
        let insert_at = if raw[..pos].ends_with('/') {
            pos - 1
        } else {
            pos
        };
        let mut out = raw.to_string();
        out.insert_str(insert_at, &format!(" id=\"{new_id}\""));
        out
    } else {
        raw.to_string()
    }
}

fn append_to_top_section(xml: &str, section: &str, fragment: &str) -> String {
    let Ok(doc) = xml_tree::parse(xml) else {
        return xml.to_string();
    };
    let root = doc.root_element();
    if let Some(sec) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == section)
    {
        return splice_inside_end(xml, sec, fragment);
    }
    if let Some(close) = xml.rfind("</Form>") {
        let mut out = xml.to_string();
        out.insert_str(close, &format!("<{section}>{fragment}</{section}>"));
        out
    } else {
        xml.to_string()
    }
}

fn splice_inside_end(xml: &str, node: roxmltree::Node<'_, '_>, fragment: &str) -> String {
    let r = node.range();
    let slice = &xml[r.clone()];
    let tag = node.tag_name().name();
    let close_tag = format!("</{tag}>");
    if let Some(rel) = slice.rfind(&close_tag) {
        let pos = r.start + rel;
        let mut out = xml.to_string();
        out.insert_str(pos, fragment);
        out
    } else if slice.ends_with("/>") {
        let slash = r.end - 2;
        let mut out = xml.to_string();
        out.replace_range(slash..r.end, &format!(">{fragment}</{tag}>"));
        out
    } else {
        xml.to_string()
    }
}

fn apply_item_inserts(xml: &str, inserts: &[ItemInsert]) -> String {
    let mut current = xml.to_string();
    for ins in inserts {
        let Ok(doc) = xml_tree::parse(&current) else {
            break;
        };
        let root = doc.root_element();
        let target_parent = match &ins.parent {
            ParentTarget::RootChildItems => {
                if let Some(ci) = root
                    .children()
                    .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
                {
                    if ins.before_sibling.is_some()
                        && let Some(sib_name) = &ins.after_sibling
                        && let Some(sib) = ci.children().find(|n| {
                            n.is_element()
                                && n.attribute("name")
                                    .is_some_and(|nm| fold_name(nm) == *sib_name)
                        })
                    {
                        let pos = sib.range().end;
                        current.insert_str(pos, &ins.xml);
                        continue;
                    }
                    if let Some(sib_name) = &ins.before_sibling
                        && let Some(sib) = ci.children().find(|n| {
                            n.is_element()
                                && n.attribute("name")
                                    .is_some_and(|nm| fold_name(nm) == *sib_name)
                        })
                    {
                        let pos = sib.range().start;
                        current.insert_str(pos, &ins.xml);
                        continue;
                    }
                    current = splice_inside_end(&current, ci, &ins.xml);
                    continue;
                }
                if let Some(close) = current.rfind("</Form>") {
                    current.insert_str(close, &format!("<ChildItems>{}</ChildItems>", ins.xml));
                }
                continue;
            }
            ParentTarget::AutoCommandBar => root
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "AutoCommandBar"),
            ParentTarget::Named(folded) => root.descendants().find(|n| {
                n.is_element()
                    && n.attribute("name")
                        .is_some_and(|nm| fold_name(nm) == *folded)
            }),
        };
        let Some(parent_node) = target_parent else {
            continue;
        };
        if let Some(ci) = parent_node
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
        {
            if ins.before_sibling.is_some()
                && let Some(sib_name) = &ins.after_sibling
                && let Some(sib) = ci.children().find(|n| {
                    n.is_element()
                        && n.attribute("name")
                            .is_some_and(|nm| fold_name(nm) == *sib_name)
                })
            {
                let pos = sib.range().end;
                current.insert_str(pos, &ins.xml);
                continue;
            }
            if let Some(sib_name) = &ins.before_sibling
                && let Some(sib) = ci.children().find(|n| {
                    n.is_element()
                        && n.attribute("name")
                            .is_some_and(|nm| fold_name(nm) == *sib_name)
                })
            {
                let pos = sib.range().start;
                current.insert_str(pos, &ins.xml);
                continue;
            }
            current = splice_inside_end(&current, ci, &ins.xml);
        } else {
            let wrapped = format!("<ChildItems>{}</ChildItems>", ins.xml);
            current = splice_inside_end(&current, parent_node, &wrapped);
        }
    }
    current
}
