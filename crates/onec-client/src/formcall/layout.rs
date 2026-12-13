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
        l.apply_items(hippo);
        Some(l)
    }

    pub fn shows(&self, name: &str) -> bool {
        self.parents.keys().any(|n| form_item(n) == name)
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
                self.apply_items(part);
            }
            if hippo.attribute("full") == Some("true") {
                let mut l = FormLayout::default();
                l.apply_items(hippo);
                *self = l;
            }
        }
    }

    fn apply_items(&mut self, parent: Node<'_, '_>) {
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
            }
            if let Some(elem) = item.children().find(|n| {
                n.tag_name().namespace() == Some(NS_HIPPO) && n.tag_name().name() == "elem"
            }) {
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
                let Some(of) = e.attribute("formItem") else {
                    continue;
                };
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
        for g in &gone {
            self.quick_choice.remove(form_item(g));
            self.folder_choice.remove(form_item(g));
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
) -> String {
    let mut q = format!(
        "/e1cib/logForm?mw=0&sysver={sysver}&cmd=layouter&formId={form_id}\
&usver=00000000-0000-0000-0000-000000000000&confver={conf}&cw=0&rolesId={roles}"
    );
    if let Some(f) = fover {
        q.push_str(&format!("&fover={}", encode(f)));
    }
    q.push_str("&mh=0&ch=0&iweb=16");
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
