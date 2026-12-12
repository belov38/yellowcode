#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod cmi;
mod forms;
mod object;
mod parts;
mod predefined;
mod rules;
mod schedule;
mod values;
mod wforms;
mod write;
mod xml;

pub use write::{is_extension_dump, is_external_dump, write_project};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{}: {what}", path.display())]
    Xml { path: PathBuf, what: String },
    #[error("{}: not an EDT project (no DT-INF/PROJECT.PMF, or neither src/Configuration/Configuration.mdo nor external data processors and reports)", .0.display())]
    NotProject(PathBuf),
    #[error("{}: {what}", path.display())]
    Limit { path: PathBuf, what: String },
    #[error("translation table: {0}")]
    Rules(String),
    #[error("{path}: not translated: {what}")]
    Refused { path: String, what: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fail(String);

impl Fail {
    pub(crate) fn rule(what: impl Into<String>) -> Self {
        Fail(what.into())
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub base_project: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_file_bytes: 64 << 20,
            max_total_bytes: 4 << 30,
            base_project: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Translation {
    pub files: BTreeMap<String, Vec<u8>>,
    pub refused: Vec<(String, String)>,
}

pub fn translate(project: &Path, options: &Options) -> Result<Translation, Error> {
    let t = translate_lenient(project, options)?;
    if let Some((path, what)) = t.refused.first() {
        return Err(Error::Refused {
            path: path.clone(),
            what: what.clone(),
        });
    }
    Ok(t)
}

const HEADER: &str = "<MetaDataObject xmlns=\"http://v8.1c.ru/8.3/MDClasses\" xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:cmi=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" xmlns:xen=\"http://v8.1c.ru/8.3/xcf/enums\" xmlns:xpr=\"http://v8.1c.ru/8.3/xcf/predef\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">";

fn object_file(lines: values::Lines) -> Vec<u8> {
    let mut s = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n");
    s.push_str(HEADER);
    s.push_str("\r\n");
    for l in lines {
        let tabs = l.len() - l.trim_start_matches('\t').len() + 1;
        let l = l.replace(values::DEPTH, &(tabs + 1).to_string());
        s.push('\t');
        s.push_str(&l);
        s.push_str("\r\n");
    }
    s.push_str("</MetaDataObject>");
    s.into_bytes()
}

struct Reader<'o> {
    options: &'o Options,
    total: u64,
}

impl Reader<'_> {
    fn read(&mut self, path: &Path) -> Result<Vec<u8>, Error> {
        let meta = std::fs::symlink_metadata(path).map_err(|source| Error::Io {
            path: path.into(),
            source,
        })?;
        if !meta.is_file() {
            return Err(Error::Limit {
                path: path.into(),
                what: "not a regular file".into(),
            });
        }
        if meta.len() > self.options.max_file_bytes {
            return Err(Error::Limit {
                path: path.into(),
                what: "file byte limit".into(),
            });
        }
        self.total = self.total.saturating_add(meta.len());
        if self.total > self.options.max_total_bytes {
            return Err(Error::Limit {
                path: path.into(),
                what: "total byte limit".into(),
            });
        }
        std::fs::read(path).map_err(|source| Error::Io {
            path: path.into(),
            source,
        })
    }
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), Error> {
    let rd = std::fs::read_dir(dir).map_err(|source| Error::Io {
        path: dir.into(),
        source,
    })?;
    for e in rd {
        let e = e.map_err(|source| Error::Io {
            path: dir.into(),
            source,
        })?;
        let p = e.path();
        let ft = e.file_type().map_err(|source| Error::Io {
            path: p.clone(),
            source,
        })?;
        if ft.is_dir() {
            files(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

fn rel_parts(src: &Path, p: &Path) -> Vec<String> {
    p.strip_prefix(src)
        .unwrap_or(p)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().nfc().collect())
        .collect()
}

pub fn translate_lenient(project: &Path, options: &Options) -> Result<Translation, Error> {
    let src = project.join("src");
    let configuration = src
        .join("Configuration")
        .join("Configuration.mdo")
        .is_file();
    let external =
        !src.join("Configuration").exists() && EXTERNAL.iter().any(|d| src.join(d).is_dir());
    if !project.join("DT-INF").join("PROJECT.PMF").is_file() || !(configuration || external) {
        return Err(Error::NotProject(project.into()));
    }
    let rules = rules::rules()?;
    let schema_ns = if configuration {
        forms_declare_schema(
            &src.join("Configuration").join("Configuration.mdo"),
            options,
        )?
    } else {
        true
    };
    let mut all = Vec::new();
    files(&src, &mut all)?;
    all.sort();
    let mut reader = Reader { options, total: 0 };
    let mut t = Translation::default();
    let mut seen = std::collections::BTreeSet::new();
    let mut refused_forms = std::collections::BTreeSet::new();
    for p in all.iter().cloned() {
        let parts = rel_parts(&src, &p);
        let rel = parts.join("/");
        let top = parts.first().map(String::as_str).unwrap_or_default();
        if parts.len() > 1 && (EXTERNAL.contains(&top) != external) && top != "Configuration"
            || (external && top == "Configuration")
        {
            t.refused.push((
                rel,
                if external {
                    "a part of a configuration in a project of external objects".into()
                } else {
                    "external objects in a project of a configuration".into()
                },
            ));
            continue;
        }
        match target(&parts) {
            Target::Object(out) => {
                let bytes = reader.read(&p)?;
                let text = std::str::from_utf8(&bytes).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                let text = text.trim_start_matches('\u{feff}');
                depth_within(text, MAX_DEPTH).map_err(|what| Error::Xml {
                    path: p.clone(),
                    what,
                })?;
                let doc = roxmltree::Document::parse(text).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                let root = doc.root_element();
                let kind = xml::local(root);
                let parts_out = object::object(rules, kind, kind, root, &[]).and_then(|lines| {
                    let data = matches!(
                        kind,
                        "Catalog"
                            | "ChartOfCharacteristicTypes"
                            | "ChartOfAccounts"
                            | "ChartOfCalculationTypes"
                    );
                    let pre = match xml::kids(root).find(|c| data && xml::local(*c) == "predefined")
                    {
                        Some(p) => Some(predefined::file(kind, p, &rules.types)?),
                        None => None,
                    };
                    let pre = match pre {
                        Some(b) => Some(("Predefined.xml", b)),
                        None if kind == "ExchangePlan" => {
                            let items: Vec<_> = xml::kids(root)
                                .filter(|c| xml::local(*c) == "content")
                                .collect();
                            if items.is_empty() {
                                None
                            } else {
                                Some(("Content.xml", predefined::exchange_content(&items)?))
                            }
                        }
                        None => None,
                    };
                    let mut nested = Vec::new();
                    if let Some(o) = rules.owners.get(kind) {
                        for g in o.child_objects.iter().flatten().filter(|g| !g.inline) {
                            let key = format!("{kind}.{}", g.tag);
                            if !matches!(g.tag.as_str(), "Form" | "Template")
                                || !rules.owners.contains_key(&key)
                            {
                                continue;
                            }
                            for c in xml::kids(root)
                                .filter(|c| xml::local(*c).eq_ignore_ascii_case(&g.edt))
                            {
                                let name = xml::kid(c, "name").unwrap_or_default();
                                let lines = object::object(rules, &key, &g.tag, c, &[])?;
                                nested.push((format!("{}s/{name}.xml", g.tag), object_file(lines)));
                            }
                        }
                    }
                    Ok((object_file(lines), pre, nested))
                });
                match parts_out {
                    Ok((obj, pre, nested)) => {
                        let dir = out.trim_end_matches(".xml").to_string();
                        for (rel_out, bytes) in nested {
                            insert(&mut t, &mut seen, format!("{dir}/{rel_out}"), bytes)?;
                        }
                        if let Some((name, bytes)) = pre {
                            let dir = out.trim_end_matches(".xml").to_string();
                            insert(&mut t, &mut seen, format!("{dir}/Ext/{name}"), bytes)?;
                        }
                        insert(&mut t, &mut seen, out, obj)?;
                    }
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::Module(_)
                if parts.len() > 2
                    && !src
                        .join(&parts[0])
                        .join(&parts[1])
                        .join(format!("{}.mdo", parts[1]))
                        .is_file() =>
            {
                t.refused.push((rel, "a module without its object".into()));
            }
            Target::Module(out)
                if out.ends_with("/Ext/Form/Module.bsl")
                    && (!p.with_file_name("Form.form").is_file()
                        || p.parent().is_some_and(|d| refused_forms.contains(d))) =>
            {
                t.refused
                    .push((rel, "a form module without its translated form".into()));
            }
            Target::Form(out) => {
                let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
                let mut dcss = BTreeMap::new();
                let mut other = None;
                for q in all.iter().filter(|q| q.starts_with(&dir) && **q != p) {
                    let sub = rel_parts(&dir, q);
                    match sub
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .as_slice()
                    {
                        ["Module.bsl"] => {}
                        ["Help", ..] => {}
                        [f] if parts[0] == "CommonForms" && *f == format!("{}.mdo", parts[1]) => {}
                        ["Attributes", a, "ExtInfo", "ListSettings.dcss"] => {
                            dcss.insert(a.to_string(), reader.read(q)?);
                        }
                        _ => {
                            other.get_or_insert_with(|| sub.join("/"));
                        }
                    }
                }
                if let Some(o) = other {
                    t.refused
                        .push((rel, format!("a part of the form not translated yet: {o}")));
                    refused_forms.insert(dir);
                    continue;
                }
                let form_rules = forms::rules()?;
                let bytes = reader.read(&p)?;
                let text = std::str::from_utf8(&bytes).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                let text = text.trim_start_matches('\u{feff}');
                depth_within(text, MAX_DEPTH).map_err(|what| Error::Xml {
                    path: p.clone(),
                    what,
                })?;
                let doc = roxmltree::Document::parse(text).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                match forms::form_with(
                    form_rules,
                    doc.root_element(),
                    &rules.types,
                    &dcss,
                    schema_ns,
                ) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => {
                        t.refused.push((rel, what));
                        refused_forms.insert(dir);
                    }
                }
            }
            Target::HelpPage { .. }
            | Target::Copy(_)
            | Target::TextTemplate(_)
            | Target::XmlTemplate(_)
            | Target::HtmlDoc(_)
            | Target::TemplatePage(_)
                if !owner_exists(&src, &parts) =>
            {
                t.refused.push((rel, "a part without its object".into()));
            }
            Target::HelpPage { out, list } => {
                let bytes = reader.read(&p)?;
                match parts::page(&bytes) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => {
                        t.refused.push((rel, what));
                        continue;
                    }
                }
                if !seen.contains(&list.to_lowercase()) {
                    let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
                    let langs: Vec<String> = all
                        .iter()
                        .filter(|q| q.parent() == Some(dir.as_path()))
                        .filter_map(|q| {
                            let n: String = q.file_name()?.to_string_lossy().nfc().collect();
                            n.strip_suffix(".html").map(str::to_string)
                        })
                        .collect();
                    insert(&mut t, &mut seen, list, parts::pages_xml(&langs))?;
                }
            }
            Target::Copy(out) => {
                let bytes = reader.read(&p)?;
                insert(&mut t, &mut seen, out, bytes)?;
            }
            Target::TextTemplate(out) => {
                let bytes = reader.read(&p)?;
                match parts::text_template(&bytes) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::XmlTemplate(out) => {
                let bytes = reader.read(&p)?;
                match parts::xml_template(&bytes) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::HtmlDoc(out) => {
                let bytes = reader.read(&p)?;
                let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
                let mut pages: Vec<String> = all
                    .iter()
                    .filter(|q| q.parent() == Some(dir.as_path()))
                    .filter_map(|q| {
                        let n: String = q.file_name()?.to_string_lossy().nfc().collect();
                        n.strip_suffix(".html").map(str::to_string)
                    })
                    .collect();
                pages.sort();
                match parts::htmldoc_langs(&bytes) {
                    Ok(langs) if langs == pages => {
                        insert(&mut t, &mut seen, out, parts::pages_xml(&langs))?
                    }
                    Ok(_) => t.refused.push((
                        rel,
                        "pages of the HTML template differ from its files".into(),
                    )),
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::TemplatePage(out) => {
                if p.with_file_name("Template.htmldoc").is_file() {
                    let bytes = reader.read(&p)?;
                    match parts::page(&bytes) {
                        Ok(b) => insert(&mut t, &mut seen, out, b)?,
                        Err(Fail(what)) => t.refused.push((rel, what)),
                    }
                } else {
                    t.refused
                        .push((rel, "a page without an HTML template".into()));
                }
            }
            Target::Picture { out, xml } if parts[0] == "Configuration" => {
                let bytes = reader.read(&p)?;
                let name = out.rsplit('/').next().unwrap_or_default().to_string();
                insert(&mut t, &mut seen, out, bytes)?;
                insert(&mut t, &mut seen, xml, parts::picture_xml(&name, None))?;
            }
            Target::Picture { out, xml } => {
                let mdo = p.with_file_name(format!("{}.mdo", parts[1]));
                if !mdo.is_file() {
                    t.refused
                        .push((rel, "a picture without its description".into()));
                    continue;
                }
                let desc = reader.read(&mdo)?;
                match parts::transparent_pixel(&desc) {
                    Ok(pixel) => {
                        let bytes = reader.read(&p)?;
                        let name = out.rsplit('/').next().unwrap_or_default().to_string();
                        insert(&mut t, &mut seen, out, bytes)?;
                        insert(&mut t, &mut seen, xml, parts::picture_xml(&name, pixel))?;
                    }
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::FormPart => {
                let form = p
                    .ancestors()
                    .nth(4)
                    .map(|d| d.join("Form.form"))
                    .filter(|f| f.is_file());
                if form.is_none() {
                    t.refused
                        .push((rel, "list settings without their form".into()));
                }
            }
            Target::Rights(out) => {
                let bytes = reader.read(&p)?;
                match rights(&bytes) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::Schedule(out) => {
                let bytes = reader.read(&p)?;
                let text = std::str::from_utf8(&bytes).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                let text = text.trim_start_matches('\u{feff}');
                depth_within(text, MAX_DEPTH).map_err(|what| Error::Xml {
                    path: p.clone(),
                    what,
                })?;
                let doc = roxmltree::Document::parse(text).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                match schedule::schedule(doc.root_element()) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::CommandInterface(out) => {
                let bytes = reader.read(&p)?;
                let text = std::str::from_utf8(&bytes).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                let text = text.trim_start_matches('\u{feff}');
                depth_within(text, MAX_DEPTH).map_err(|what| Error::Xml {
                    path: p.clone(),
                    what,
                })?;
                let doc = roxmltree::Document::parse(text).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                match cmi::command_interface(
                    doc.root_element(),
                    out == "Ext/MainSectionCommandInterface.xml",
                ) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::HomePage(out) => {
                let bytes = reader.read(&p)?;
                let text = std::str::from_utf8(&bytes).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                let text = text.trim_start_matches('\u{feff}');
                depth_within(text, MAX_DEPTH).map_err(|what| Error::Xml {
                    path: p.clone(),
                    what,
                })?;
                let doc = roxmltree::Document::parse(text).map_err(|e| Error::Xml {
                    path: p.clone(),
                    what: e.to_string(),
                })?;
                match cmi::home_page(doc.root_element()) {
                    Ok(b) => insert(&mut t, &mut seen, out, b)?,
                    Err(Fail(what)) => t.refused.push((rel, what)),
                }
            }
            Target::Xdto(out) => {
                let bytes = reader.read(&p)?;
                let mut b = b"\xef\xbb\xbf".to_vec();
                b.extend_from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes));
                insert(&mut t, &mut seen, out, b)?;
            }
            Target::Module(out) => {
                let bytes = reader.read(&p)?;
                let mut b = Vec::with_capacity(bytes.len() + 3);
                if !bytes.starts_with(b"\xef\xbb\xbf") {
                    b.extend_from_slice(b"\xef\xbb\xbf");
                }
                b.extend_from_slice(&bytes);
                insert(&mut t, &mut seen, out, b)?;
            }
            Target::Project => {}
            Target::Later(what) => t.refused.push((rel, what.to_string())),
        }
    }
    if external {
        let mut files = BTreeMap::new();
        let mut names = std::collections::BTreeSet::new();
        for (rel, bytes) in std::mem::take(&mut t.files) {
            let rel = EXTERNAL
                .iter()
                .find_map(|d| rel.strip_prefix(&format!("{d}/")).map(str::to_string))
                .unwrap_or(rel);
            if !names.insert(rel.to_lowercase()) {
                return Err(Error::Refused {
                    path: rel,
                    what: "an external data processor and an external report of one name".into(),
                });
            }
            files.insert(rel, bytes);
        }
        t.files = files;
    }
    Ok(t)
}

const RIGHTS_EDT: &str = "<Rights xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns=\"http://v8.1c.ru/8.2/roles\" xsi:type=\"Rights\">";
const RIGHTS_DUMP: &str = "<Rights xmlns=\"http://v8.1c.ru/8.2/roles\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"Rights\" version=\"2.21\">";

fn rights(bytes: &[u8]) -> Result<Vec<u8>, Fail> {
    let text = std::str::from_utf8(bytes).map_err(|_| Fail::rule("rights: not UTF-8"))?;
    let text = text.trim_start_matches('\u{feff}');
    depth_within(text, MAX_DEPTH).map_err(Fail)?;
    roxmltree::Document::parse(text).map_err(|e| Fail(format!("rights: {e}")))?;
    let mut lines = text.split("\r\n");
    let decl = lines.next().unwrap_or_default();
    let root = lines.next().unwrap_or_default();
    if decl != "<?xml version=\"1.0\" encoding=\"UTF-8\"?>" || root != RIGHTS_EDT {
        return Err(Fail::rule("rights: root element of another shape"));
    }
    let rest: Vec<&str> = lines.collect();
    let mut body = String::new();
    for (i, l) in rest.iter().enumerate() {
        if i > 0 {
            let last = rest[i..]
                .iter()
                .all(|x| x.is_empty() || std::ptr::eq(*x, *l));
            let structural = (l.starts_with('\t') && l.trim_start_matches('\t').starts_with('<'))
                || (last && l.starts_with("</"));
            body.push_str(if structural { "\r\n" } else { "\n" });
        }
        body.push_str(l);
    }
    let body = body.trim_end_matches(['\r', '\n']);
    Ok(format!("\u{feff}{decl}\r\n{RIGHTS_DUMP}\r\n{body}").into_bytes())
}

pub(crate) const MAX_DEPTH: usize = 256;

fn forms_declare_schema(mdo: &Path, options: &Options) -> Result<bool, Error> {
    let mut reader = Reader { options, total: 0 };
    let bytes = reader.read(mdo)?;
    let bad = |what: &str| Error::Xml {
        path: mdo.into(),
        what: what.into(),
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| bad("not UTF-8"))?;
    let text = text.trim_start_matches('\u{feff}');
    depth_within(text, MAX_DEPTH).map_err(|w| bad(&w))?;
    let doc = roxmltree::Document::parse(text).map_err(|e| bad(&e.to_string()))?;
    let root = doc.root_element();
    let child = |tag: &str| {
        root.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
    };
    let mode = if child("configurationExtensionPurpose").is_some() {
        child("configurationExtensionCompatibilityMode")
    } else {
        child("compatibilityMode")
    };
    let Some(mode) = mode else { return Ok(true) };
    let mode = mode.text().unwrap_or_default().trim();
    let v: Vec<u32> = mode
        .split('.')
        .map(|p| p.parse::<u32>())
        .collect::<Result<_, _>>()
        .map_err(|_| bad("compatibility mode"))?;
    if v.len() < 3 {
        return Err(bad("compatibility mode"));
    }
    Ok(v.as_slice() >= [8, 3, 19].as_slice())
}

const EXTERNAL: [&str; 2] = ["ExternalDataProcessors", "ExternalReports"];

pub(crate) fn depth_within(text: &str, max: usize) -> Result<(), String> {
    let b = text.as_bytes();
    let (mut i, mut depth) = (0usize, 0usize);
    while let Some(off) = b[i..].iter().position(|&c| c == b'<') {
        i += off;
        let rest = &b[i..];
        let skip_to = |end: &[u8]| {
            rest.windows(end.len())
                .position(|w| w == end)
                .map(|p| p + end.len())
        };
        let len = if rest.starts_with(b"<!--") {
            skip_to(b"-->")
        } else if rest.starts_with(b"<![CDATA[") {
            skip_to(b"]]>")
        } else if rest.starts_with(b"<?") || rest.starts_with(b"<!") {
            skip_to(b">")
        } else {
            let mut quote = 0u8;
            let mut end = None;
            for (k, &c) in rest.iter().enumerate().skip(1) {
                match (quote, c) {
                    (0, b'"' | b'\'') => quote = c,
                    (0, b'>') => {
                        end = Some(k + 1);
                        break;
                    }
                    (q, c) if q != 0 && c == q => quote = 0,
                    _ => {}
                }
            }
            if let Some(e) = end {
                let tag = &rest[..e];
                if tag.starts_with(b"</") {
                    depth = depth.saturating_sub(1);
                } else if !tag.ends_with(b"/>") {
                    depth += 1;
                    if depth > max {
                        return Err(format!("nesting deeper than {max} levels"));
                    }
                }
            }
            end
        };
        match len {
            Some(l) => i += l,
            None => return Ok(()),
        }
    }
    Ok(())
}

fn insert(
    t: &mut Translation,
    seen: &mut std::collections::BTreeSet<String>,
    rel: String,
    bytes: Vec<u8>,
) -> Result<(), Error> {
    if !seen.insert(rel.to_lowercase()) {
        return Err(Error::Refused {
            path: rel,
            what: "two files of the project have this name (case or Unicode normalization differs)"
                .into(),
        });
    }
    t.files.insert(rel, bytes);
    Ok(())
}

pub(crate) const MODULES: [&str; 10] = [
    "ObjectModule.bsl",
    "CommandModule.bsl",
    "ManagerModule.bsl",
    "RecordSetModule.bsl",
    "ValueManagerModule.bsl",
    "Module.bsl",
    "ManagedApplicationModule.bsl",
    "SessionModule.bsl",
    "ExternalConnectionModule.bsl",
    "OrdinaryApplicationModule.bsl",
];

enum Target {
    Object(String),
    Module(String),
    Rights(String),
    Xdto(String),
    Schedule(String),
    CommandInterface(String),
    HomePage(String),
    Project,
    Form(String),
    FormPart,
    HelpPage { out: String, list: String },
    Copy(String),
    XmlTemplate(String),
    TextTemplate(String),
    HtmlDoc(String),
    TemplatePage(String),
    Picture { out: String, xml: String },
    Later(&'static str),
}

fn nested_subsystem(dir: &[String]) -> bool {
    dir.len() >= 2
        && dir.len().is_multiple_of(2)
        && dir.iter().step_by(2).all(|p| p == "Subsystems")
}

fn owner_exists(src: &Path, parts: &[String]) -> bool {
    if parts.first().map(String::as_str) == Some("Configuration") {
        return true;
    }
    if parts.len() < 3 {
        return false;
    }
    let obj = src.join(&parts[0]).join(&parts[1]);
    obj.join(format!("{}.mdo", parts[1])).is_file()
        && (parts.len() < 5
            || parts[2] != "Forms"
            || obj
                .join("Forms")
                .join(&parts[3])
                .join("Form.form")
                .is_file())
}

fn part_target(parts: &[String]) -> Option<Target> {
    let n = parts.len();
    let file = parts[n - 1].as_str();
    if n > 2 && parts[0] == "Configuration" && parts[1] == "Help" {
        let rest = parts[2..].join("/");
        return Some(if n == 3 && file.ends_with(".html") {
            Target::HelpPage {
                out: format!("Ext/Help/{rest}"),
                list: "Ext/Help.xml".into(),
            }
        } else {
            Target::Copy(format!("Ext/Help/{rest}"))
        });
    }
    if n == 2 && parts[0] == "Configuration" {
        if let Some((stem, ext)) = file.split_once('.')
            && matches!(stem, "MainSectionPicture" | "Splash")
            && !ext.contains('.')
        {
            return Some(Target::Picture {
                out: format!("Ext/{stem}/Picture.{ext}"),
                xml: format!("Ext/{stem}.xml"),
            });
        }
        return None;
    }
    for h in [2usize, 4] {
        if n > h + 1
            && parts[h] == "Help"
            && (h == 2 || parts[2] == "Forms")
            && parts[0] != "Configuration"
        {
            let owner = parts[..h].join("/");
            let rest = parts[h + 1..].join("/");
            return Some(if n == h + 2 && file.ends_with(".html") {
                Target::HelpPage {
                    out: format!("{owner}/Ext/Help/{rest}"),
                    list: format!("{owner}/Ext/Help.xml"),
                }
            } else {
                Target::Copy(format!("{owner}/Ext/Help/{rest}"))
            });
        }
    }
    if n == 3
        && parts[0] == "CommonPictures"
        && file.starts_with("Picture.")
        && !file[8..].contains('.')
    {
        let owner = parts[..2].join("/");
        return Some(Target::Picture {
            out: format!("{owner}/Ext/Picture/{file}"),
            xml: format!("{owner}/Ext/Picture.xml"),
        });
    }
    let owner = if n == 5 && parts[2] == "Templates" {
        parts[..4].join("/")
    } else if n == 3 && parts[0] == "CommonTemplates" && file != format!("{}.mdo", parts[1]) {
        parts[..2].join("/")
    } else {
        return None;
    };
    Some(match file {
        "Template.mxlx" | "Template.dcs" | "Template.dcsat" => {
            Target::XmlTemplate(format!("{owner}/Ext/Template.xml"))
        }
        "Template.txt" => Target::TextTemplate(format!("{owner}/Ext/Template.txt")),
        "Template.bin" | "Template.addin" => Target::Copy(format!("{owner}/Ext/Template.bin")),
        "Template.htmldoc" => Target::HtmlDoc(format!("{owner}/Ext/Template.xml")),
        f if f.ends_with(".html") => Target::TemplatePage(format!("{owner}/Ext/Template/{f}")),
        _ => Target::Later("a template of a later stage"),
    })
}

fn target(parts: &[String]) -> Target {
    if let Some(t) = parts
        .first()
        .filter(|_| parts.len() > 1)
        .and_then(|_| part_target(parts))
    {
        return t;
    }
    let n = parts.len();
    let file = parts[n - 1].as_str();
    let ext = file.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    match (parts.first().map(String::as_str), n, ext) {
        (Some("Configuration"), 2, "mdo") if file == "Configuration.mdo" => {
            Target::Object("Configuration.xml".into())
        }
        (Some("Configuration"), 2, "bsl") if MODULES.contains(&file) => {
            Target::Module(format!("Ext/{file}"))
        }
        (Some("Configuration"), 2, "hpwa") if file == "HomePageWorkArea.hpwa" => {
            Target::HomePage("Ext/HomePageWorkArea.xml".into())
        }
        (Some("Configuration"), 2, "cmi")
            if matches!(
                file,
                "CommandInterface.cmi" | "MainSectionCommandInterface.cmi"
            ) =>
        {
            Target::CommandInterface(format!("Ext/{}.xml", file.trim_end_matches(".cmi")))
        }
        (Some("Configuration"), _, _) => {
            Target::Later("a part of the configuration of a later stage")
        }
        (Some("Subsystems"), _, "mdo")
            if n > 3
                && nested_subsystem(&parts[..n - 1])
                && file == format!("{}.mdo", parts[n - 2]) =>
        {
            Target::Object(format!("{}/{}.xml", parts[..n - 2].join("/"), parts[n - 2]))
        }
        (Some(_), 3, "mdo") if file == format!("{}.mdo", parts[1]) => {
            Target::Object(format!("{}/{}.xml", parts[0], parts[1]))
        }
        (Some("CommonForms"), 3, "mdo") if file == format!("{}.mdo", parts[1]) => {
            Target::Object(format!("CommonForms/{}.xml", parts[1]))
        }
        (Some("CommonForms"), 3, "form") if file == "Form.form" => {
            Target::Form(format!("CommonForms/{}/Ext/Form.xml", parts[1]))
        }
        (Some("CommonForms"), 3, "bsl") if file == "Module.bsl" => {
            Target::Module(format!("CommonForms/{}/Ext/Form/Module.bsl", parts[1]))
        }
        (Some("CommonForms"), 6, "dcss")
            if parts[2] == "Attributes" && parts[4] == "ExtInfo" && file == "ListSettings.dcss" =>
        {
            Target::FormPart
        }
        (Some("CommonForms"), _, _) => Target::Later("a part of a form of a later stage"),
        (Some(_), 3, "bsl") if MODULES.contains(&file) => {
            Target::Module(format!("{}/{}/Ext/{file}", parts[0], parts[1]))
        }
        (Some(_), 5, "bsl") if parts[2] == "Recalculations" && file == "RecordSetModule.bsl" => {
            Target::Module(format!(
                "{}/{}/Recalculations/{}/Ext/RecordSetModule.bsl",
                parts[0], parts[1], parts[3]
            ))
        }
        (Some(_), 5, "bsl") if parts[2] == "Commands" && file == "CommandModule.bsl" => {
            Target::Module(format!(
                "{}/{}/Commands/{}/Ext/CommandModule.bsl",
                parts[0], parts[1], parts[3]
            ))
        }
        (Some(_), 5, "form") if parts[2] == "Forms" && file == "Form.form" => Target::Form(
            format!("{}/{}/Forms/{}/Ext/Form.xml", parts[0], parts[1], parts[3]),
        ),
        (Some(_), 5, "bsl") if parts[2] == "Forms" && file == "Module.bsl" => {
            Target::Module(format!(
                "{}/{}/Forms/{}/Ext/Form/Module.bsl",
                parts[0], parts[1], parts[3]
            ))
        }
        (Some(_), 8, "dcss")
            if parts[2] == "Forms"
                && parts[4] == "Attributes"
                && parts[6] == "ExtInfo"
                && file == "ListSettings.dcss" =>
        {
            Target::FormPart
        }
        (Some(_), _, _) if parts.iter().any(|p| p == "Forms") => {
            Target::Later("a part of a form of a later stage")
        }
        (Some(_), _, _) if parts.iter().any(|p| p == "Templates") => {
            Target::Later("templates (stage E4)")
        }
        (Some("Roles"), 3, "rights") if file == "Rights.rights" => {
            Target::Rights(format!("Roles/{}/Ext/Rights.xml", parts[1]))
        }
        (Some(_), _, "rights") => Target::Later("rights (stage E2)"),
        (Some("Subsystems"), _, "cmi")
            if file == "CommandInterface.cmi" && nested_subsystem(&parts[..n - 1]) =>
        {
            Target::CommandInterface(format!(
                "{}/Ext/CommandInterface.xml",
                parts[..n - 1].join("/")
            ))
        }
        (Some(_), _, "cmi") => Target::Later("command interface (stage E2)"),
        (Some("ScheduledJobs"), 3, "schedule") if file == "Schedule.schedule" => {
            Target::Schedule(format!("ScheduledJobs/{}/Ext/Schedule.xml", parts[1]))
        }
        (Some(_), _, "schedule") => Target::Later("schedule (stage E2)"),
        (Some(_), _, "aindex") => Target::Later("additional indexes (stage E2)"),
        (Some(_), _, _) if parts.iter().any(|p| p == "Help") => Target::Later("help (stage E4)"),
        (Some("CommonPictures"), _, _) => Target::Later("pictures (stage E4)"),
        (Some("XDTOPackages"), 3, "xdto") if file == "Package.xdto" => {
            Target::Xdto(format!("XDTOPackages/{}/Ext/Package.bin", parts[1]))
        }
        (Some("XDTOPackages"), _, "xdto") => Target::Later("XDTO package contents (stage E2)"),
        (
            Some(_),
            _,
            "dcss" | "dcs" | "mxlx" | "addin" | "htmldoc" | "html" | "geos" | "scheme",
        ) => Target::Later("templates (stage E4)"),
        (Some(_), _, _) => Target::Later("a part of a later stage"),
        (None, _, _) => Target::Project,
    }
}
