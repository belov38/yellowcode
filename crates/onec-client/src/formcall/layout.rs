use std::collections::{BTreeMap, BTreeSet};

use roxmltree::{Document, Node};

use super::FormRun;
use crate::session::{RandomSource, Session};

const NS_HIPPO: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormLayout {
    parents: BTreeMap<String, Option<String>>,
    pub titles: BTreeMap<String, String>,
    pub quick_choice: BTreeSet<String>,
    pub folder_choice: BTreeSet<String>,
    pub inv_titles: BTreeMap<String, String>,
    item_refs: BTreeMap<String, BTreeSet<String>>,
    typed_elems: bool,
    seq: BTreeMap<String, u64>,
    pub sizes: BTreeMap<String, ItemSize>,
    pub column_formats: BTreeMap<String, String>,
    pub group_back_color: BTreeSet<String>,
    pub picture_buttons: BTreeSet<String>,
    pub hyperlink_images: BTreeSet<String>,
    pub loaded_images: BTreeSet<String>,
    pub form_width: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemSize {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub min_width: Option<u32>,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub stretch: Option<String>,
    pub hor_stretch: Option<bool>,
    pub ver_stretch: Option<bool>,
    pub hor_spacing: Option<String>,
    pub ver_spacing: Option<String>,
    pub hor_stretch_priority: bool,
    pub content_stretchable_mode: bool,
    pub collapsible_group_title: bool,
    pub width_depended_height: bool,
    pub show_data: bool,
    pub title_plcm: Option<String>,
    pub height_in_table_rows: Option<u32>,
    pub buttons: u32,
    pub sized: bool,
}

fn form_item(name: &str) -> &str {
    name.split('#').next().unwrap_or(name)
}

impl FormLayout {
    pub fn read(body: &[u8]) -> Option<FormLayout> {
        let text =
            std::str::from_utf8(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)).ok()?;
        let doc = Document::parse(text).ok()?;
        let hippo = doc
            .root_element()
            .children()
            .find(|n| n.tag_name().name() == "hippo")?;
        let mut l = FormLayout::default();
        l.apply_items(hippo, true);
        Some(l)
    }

    pub fn shows(&self, name: &str) -> bool {
        self.parents.keys().any(|n| form_item(n) == name)
    }

    pub fn has_form_item(&self, name: &str) -> bool {
        self.shows(name) || self.item_refs.values().any(|s| s.contains(name))
    }

    pub fn has_typed_elems(&self) -> bool {
        self.typed_elems
    }

    pub fn is_quick_choice(&self, name: &str) -> bool {
        self.quick_choice.contains(name)
    }

    pub fn is_folder_choice(&self, name: &str) -> bool {
        self.folder_choice.contains(name)
    }

    pub fn items(&self) -> BTreeSet<&str> {
        self.parents
            .keys()
            .map(|n| form_item(n))
            .filter(|n| !n.is_empty() && !n.starts_with('$'))
            .collect()
    }

    pub fn tab_order(&self) -> Vec<&str> {
        let mut children: BTreeMap<&str, Vec<(u64, &str)>> = BTreeMap::new();
        for (n, p) in &self.parents {
            let at = self.seq.get(n).copied().unwrap_or(u64::MAX);
            children
                .entry(p.as_deref().unwrap_or(""))
                .or_default()
                .push((at, n.as_str()));
        }
        for c in children.values_mut() {
            c.sort();
        }
        let mut out: Vec<&str> = Vec::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut stack: Vec<&str> = children
            .get("")
            .map(|c| c.iter().rev().map(|(_, n)| *n).collect())
            .unwrap_or_default();
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        while let Some(n) = stack.pop() {
            if !visited.insert(n) {
                continue;
            }
            let item = form_item(n);
            if !item.is_empty() && !item.starts_with('$') && seen.insert(item) {
                out.push(item);
            }
            if let Some(c) = children.get(n) {
                stack.extend(c.iter().rev().map(|(_, n)| *n));
            }
        }
        out
    }

    pub fn apply_answer(&mut self, text: &str) {
        let Ok(doc) = Document::parse(text) else {
            return;
        };
        for hippo in doc
            .root_element()
            .children()
            .filter(|n| n.tag_name().name() == "hippo")
        {
            for part in hippo
                .children()
                .filter(|n| matches!(n.tag_name().name(), "pre" | "post"))
            {
                self.apply_items(part, false);
            }
            if hippo.attribute("full") == Some("true") {
                let mut l = FormLayout::default();
                l.apply_items(hippo, true);
                *self = l;
            }
        }
    }

    fn apply_items(&mut self, parent: Node<'_, '_>, full: bool) {
        for item in parent
            .children()
            .filter(|n| n.tag_name().namespace() == Some(NS_HIPPO))
            .filter(|n| n.tag_name().name() == "item")
        {
            let Some(name) = item.attribute("name") else {
                continue;
            };
            if item.attribute("remove") == Some("true") {
                self.remove(name);
                continue;
            }
            let given = item
                .children()
                .find(|n| n.tag_name().name() == "parent")
                .map(|p| p.text().unwrap_or("").to_string());
            if item.attribute("create") == Some("true") || self.parents.contains_key(name) {
                let known = self.parents.get(name).cloned().flatten();
                self.parents.insert(name.to_string(), given.or(known));
                if !self.seq.contains_key(name) {
                    let n = self.seq.len() as u64;
                    self.seq.insert(name.to_string(), n);
                }
            }
            if let Some(elem) = item.children().find(|n| {
                n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "elem"
            }) {
                let num = |n: Node, a: &str| n.attribute(a).and_then(|v| v.parse::<u32>().ok());
                let flag = |a: &str| elem.attribute(a).map(|v| v == "true");
                let fe = elem.children().find(|n| {
                    n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "fe"
                });
                let fg = elem.children().find(|n| {
                    n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "fg"
                });
                let size = self.sizes.entry(name.to_string()).or_default();
                if let Some(f) = fe {
                    size.sized = true;
                    size.width = num(f, "width");
                    size.height = num(f, "height");
                    size.min_width = num(f, "minWidth").or(size.min_width);
                    size.max_width = num(f, "maxWidth").or(size.max_width);
                    size.max_height = num(f, "maxHeight").or(size.max_height);
                    size.stretch = f.attribute("stretch").map(str::to_string);
                }
                if let Some(g) = fg {
                    size.hor_spacing = g
                        .attribute("horizontalSpacing")
                        .map(str::to_string)
                        .or(size.hor_spacing.take());
                    size.ver_spacing = g
                        .attribute("verticalSpacing")
                        .map(str::to_string)
                        .or(size.ver_spacing.take());
                }
                if let Some(n) = num(elem, "buttonsCount") {
                    size.buttons = n;
                }
                if let Some(p) = elem.attribute("titlePlcm") {
                    size.title_plcm = Some(p.to_string());
                }
                if let Some(h) = num(elem, "heightInTableRows") {
                    size.height_in_table_rows = Some(h);
                }
                if let Some(e_node) = elem.children().find(|n| {
                    n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "e"
                }) && let Some(cats) = e_node.children().find(|n| {
                    n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "cats"
                }) {
                    for cat in cats.children().filter(|c| c.tag_name().name() == "item") {
                        match cat.text().unwrap_or("") {
                            "HorStretchPriority" => size.hor_stretch_priority = true,
                            "ContentStretchableMode" => size.content_stretchable_mode = true,
                            "CollapsibleGroupTitle" => size.collapsible_group_title = true,
                            "WidthDependedHeight" => size.width_depended_height = true,
                            "ShowData" => size.show_data = true,
                            _ => {}
                        }
                    }
                }
                size.hor_stretch = flag("horStretch").or(size.hor_stretch);
                size.ver_stretch = flag("verStretch").or(size.ver_stretch);
                if name.is_empty()
                    && elem
                        .attributes()
                        .any(|a| a.name() == "type" && a.value().ends_with("Form"))
                {
                    self.form_width = num(elem, "width").filter(|&w| w > 0).or(self.form_width);
                }
                if full && !name.is_empty() && elem.attributes().any(|a| a.name() == "type") {
                    self.typed_elems = true;
                }
                if elem
                    .attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with("TableColumn"))
                    && let Some(f) = elem.attribute("format").filter(|f| !f.is_empty())
                {
                    self.column_formats
                        .insert(form_item(name).to_string(), f.to_string());
                }
                if elem
                    .attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with("LogGroup"))
                    && let Some(bk) = elem.children().find(|n| {
                        n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "bkClr"
                    })
                {
                    let nil = bk
                        .attributes()
                        .any(|a| a.name() == "nil" && a.value() == "true");
                    let non_auto = !nil
                        && bk.text().is_some_and(|t| {
                            let t = t.trim();
                            !t.is_empty() && !t.eq_ignore_ascii_case("auto")
                        });
                    if non_auto {
                        self.group_back_color.insert(form_item(name).to_string());
                    } else {
                        self.group_back_color.remove(form_item(name));
                    }
                }
                if elem
                    .attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with("Button"))
                {
                    match elem.attribute("representation") {
                        Some("Picture" | "Auto") => {
                            self.picture_buttons.insert(form_item(name).to_string());
                        }
                        Some("Text" | "PictureAndText") => {
                            self.picture_buttons.remove(form_item(name));
                        }
                        _ => {}
                    }
                }
                if elem
                    .attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with("Image"))
                {
                    let fi = form_item(name).to_string();
                    if elem.attribute("hyper") == Some("true") {
                        self.hyperlink_images.insert(fi.clone());
                    } else {
                        self.hyperlink_images.remove(&fi);
                    }
                    let has_pic = elem.children().any(|n| {
                        n.tag_name().namespace() == Some(NS_HIPPO)
                            && n.tag_name().name() == "pic"
                            && !n
                                .attributes()
                                .any(|a| a.name() == "nil" && a.value() == "true")
                            && (n.attribute("ref").is_some_and(|v| !v.is_empty())
                                || n.attribute("id").is_some_and(|v| !v.is_empty())
                                || n.attribute("url").is_some_and(|v| !v.is_empty())
                                || n.text().is_some_and(|t| !t.trim().is_empty()))
                    });
                    let auto_size = matches!(
                        elem.attribute("sizeMode")
                            .or_else(|| elem.attribute("picSize")),
                        Some("AutoSize")
                    );
                    if has_pic && !auto_size {
                        self.loaded_images.insert(fi);
                    } else {
                        self.loaded_images.remove(&fi);
                    }
                }
                if elem
                    .attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with("Picture"))
                    && let Some(e) = elem.children().find(|n| {
                        n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "e"
                    })
                {
                    let primary = e
                        .children()
                        .find(|n| n.tag_name().name() == "cats")
                        .is_some_and(|cats| {
                            cats.children().any(|c| {
                                c.tag_name().name() == "item" && c.text() == Some("Primary")
                            })
                        });
                    let has_title = e.children().any(|n| {
                        n.tag_name().name() == "title" && n.text().is_some_and(|t| !t.is_empty())
                    });
                    if primary && !has_title {
                        let of = e.attribute("formItem").unwrap_or_else(|| form_item(name));
                        if !of.is_empty() {
                            self.picture_buttons.insert(of.to_string());
                        }
                    }
                }
                let is_textbox = elem
                    .attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with("TextBox"));
                if is_textbox {
                    match elem.attribute("quickChoice") {
                        Some("true") => {
                            self.quick_choice.insert(form_item(name).to_string());
                        }
                        Some("false") => {
                            self.quick_choice.remove(form_item(name));
                        }
                        _ => {}
                    }
                    match elem.attribute("choice") {
                        Some("Folders") => {
                            self.folder_choice.insert(form_item(name).to_string());
                        }
                        Some(_) => {
                            self.folder_choice.remove(form_item(name));
                        }
                        None => {}
                    }
                }
            }
            for elem in item
                .descendants()
                .filter(|n| n.tag_name().namespace() == Some(NS_HIPPO))
                .filter(|n| n.tag_name().name() == "elem")
            {
                let Some(t) = elem
                    .children()
                    .find(|n| n.tag_name().name() == "invTitle")
                    .and_then(|n| n.text())
                else {
                    continue;
                };
                if let Some(of) = elem
                    .children()
                    .find(|n| n.tag_name().name() == "e")
                    .and_then(|e| e.attribute("formItem"))
                {
                    self.inv_titles.insert(of.to_string(), t.to_string());
                }
            }
            for e in item
                .descendants()
                .filter(|n| n.tag_name().namespace() == Some(NS_HIPPO))
                .filter(|n| n.tag_name().name() == "e")
            {
                let of = e.attribute("formItem").unwrap_or_else(|| form_item(name));
                if of.is_empty() {
                    continue;
                }
                if e.attribute("formItem").is_some() && self.parents.contains_key(name) {
                    self.item_refs
                        .entry(name.to_string())
                        .or_default()
                        .insert(of.to_string());
                }
                if let Some(t) = e.children().find(|n| n.tag_name().name() == "title") {
                    self.titles
                        .insert(of.to_string(), t.text().unwrap_or("").to_string());
                }
            }
        }
    }

    fn remove(&mut self, name: &str) {
        let mut gone: BTreeSet<String> = BTreeSet::from([name.to_string()]);
        loop {
            let more: Vec<String> = self
                .parents
                .iter()
                .filter(|(n, p)| !gone.contains(*n) && p.as_ref().is_some_and(|p| gone.contains(p)))
                .map(|(n, _)| n.clone())
                .collect();
            if more.is_empty() {
                break;
            }
            gone.extend(more);
        }
        self.parents.retain(|n, _| !gone.contains(n));
        self.sizes.retain(|n, _| !gone.contains(n));
        for g in &gone {
            self.quick_choice.remove(form_item(g));
            self.folder_choice.remove(form_item(g));
            self.group_back_color.remove(form_item(g));
            self.picture_buttons.remove(form_item(g));
            self.item_refs.remove(g);
        }
    }
}

impl<R: RandomSource> Session<R> {
    pub fn form_layout(&mut self, run: &mut FormRun) {
        if run.view.layout.is_some() || run.form.id.is_empty() {
            return;
        }
        let roles = self
            .login_info()
            .and_then(|i| i.roles_id.clone())
            .unwrap_or_else(|| "0".to_string());
        let path = layouter_query(
            &self.version.clone(),
            &crate::object::form_id_query(&run.form.id),
            &run.conf,
            &roles,
            run.form.fover.as_deref(),
            &run.form.fop,
            self.iweb(),
        );
        let h = self.headers("application/xml", false, false);
        let read = self
            .step("logForm/layouter", "GET", &path, &h, &[], &[200])
            .and_then(|resp| Self::decoded(&resp));
        match read.map(|body| FormLayout::read(&body)) {
            Ok(Some(mut l)) => {
                if let Some(t) = run.opening_layout.take() {
                    l.apply_answer(&t);
                }
                run.view.layout = Some(l);
            }
            Ok(None) => run
                .view
                .warnings
                .push("the layout of the form has no hippo".to_string()),
            Err(_) => {}
        }
    }
}

pub(crate) fn layouter_query(
    sysver: &str,
    form_id: &str,
    conf: &str,
    roles: &str,
    fover: Option<&str>,
    fop: &[(String, String)],
    iweb: u32,
) -> String {
    let mut q = format!(
        "/e1cib/logForm?mw=0&sysver={sysver}&cmd=layouter&formId={form_id}\
&usver=00000000-0000-0000-0000-000000000000&confver={conf}&cw=0&rolesId={roles}"
    );
    if let Some(f) = fover {
        q.push_str(&format!("&fover={}", encode(f)));
    }
    q.push_str(&format!("&mh=0&ch=0&iweb={iweb}"));
    for (name, value) in fop {
        q.push_str(&format!("&fop.{}={}", encode(name), encode(value)));
    }
    q.push_str("&clang=ru");
    q
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
