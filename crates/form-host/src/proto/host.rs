use appobj::Application;
use bsl_vm::Execution;
use md_model::Configuration;
use onec_client::transport::Response;

use super::descr::{DescrError, unknown_form_body};
use super::query::{Opened, QueryError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub confver: String,
    pub fover: String,
}

impl Tokens {
    pub fn of(cfg: &Configuration) -> Tokens {
        Tokens {
            confver: super::session::config_token(cfg),
            fover: super::session::fo_version(cfg),
        }
    }
}

pub trait ExecSource {
    fn execution(&mut self, app: &Application) -> Result<&mut Execution, String>;
}

pub struct Ready<'a>(pub &'a mut Execution);

impl ExecSource for Ready<'_> {
    fn execution(&mut self, _app: &Application) -> Result<&mut Execution, String> {
        Ok(self.0)
    }
}

const BASE: &str = "http://127.0.0.1/";

#[derive(Clone, Debug)]
pub struct ElementSetting {
    pub form_id: String,
    pub element: String,
    pub kind: String,
    pub representation: Option<String>,
    pub attributes: Vec<(String, String)>,
    pub children: String,
}

pub struct FormSession {
    tokens: Tokens,
    forms: Vec<Opened>,
    messages: Vec<super::call::KeptMessage>,
    told: std::collections::HashSet<String>,
    element_settings: Vec<ElementSetting>,
    next: Option<u64>,
    native: bool,
    common_pictures: std::sync::Arc<std::collections::BTreeMap<String, String>>,
    searches: std::collections::HashMap<String, String>,
    settings_forms: Vec<super::dcs::SettingsForm>,
    settings_pool: std::collections::HashMap<(brace::Guid, String), u32>,
    layout_options: std::collections::HashMap<String, Vec<(String, String)>>,
    call_fop: std::collections::HashMap<String, Vec<(String, String)>>,
    added_layout: std::collections::HashMap<String, super::relayout::Added>,
    refused_data: std::collections::HashMap<String, String>,
    properties: std::collections::HashMap<String, super::synch_items::Properties>,
    customizations: Vec<super::customize::Customization>,
    customization_changes: u64,
    form_changes: std::collections::HashMap<String, u32>,
    stored_read: std::collections::HashSet<String>,
    settings_user: String,
    ext_md: std::sync::Arc<std::sync::RwLock<super::extmd::ExtMdRegistry>>,
    opened_ext:
        std::collections::HashMap<String, (std::sync::Arc<super::extmd::LoadedExtMd>, String)>,
}

fn xml(status: u16, body: String) -> Response {
    Response {
        status,
        headers: vec![(
            "content-type".into(),
            "application/xml; charset=utf-8".into(),
        )],
        body: body.into_bytes(),
    }
}

fn text(status: u16, body: Vec<u8>) -> Response {
    Response {
        status,
        headers: vec![("content-type".into(), "text/plain; charset=utf-8".into())],
        body,
    }
}

fn query<'a>(path: &'a str, name: &str) -> Option<&'a str> {
    let q = path.split_once('?')?.1;
    q.split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn code_failed(text: &str) -> Response {
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    let mut told = String::new();
    super::xml::escape(text, &mut told);
    let mut body = String::from(super::xml::PROLOG);
    body.push_str(&format!(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" xmlns:d1p1=\"http://v8.1c.ru/8.2/bsl\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"d1p1:RuntimeException\" clsid=\"8d366056-4d5a-4d88-a207-0ae535b7d28e\" reason=\"36\">\
<descr {CORE}>{told}</descr><d1p1:source/><d1p1:message>{told}</d1p1:message>\
<category {CORE}>00000000000000000010100000</category>\
<uiHelperUUID {CORE}>0e0832cd-62d9-46f9-8635-3173f9cf7bba</uiHelperUUID><d1p1:code/><d1p1:additionalInfo/></exception>"
    ));
    xml(400, body)
}

fn standard_method(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body);
    text.split_once("<prm")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(tag, _)| tag.split_once(" name=\""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .is_some_and(|(name, _)| name.contains("::"))
}

fn of_standard_method(mut r: Response) -> Response {
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    const VRS: &str = "xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\"";
    const EMPTY: &str = "00000000000000000000000000";
    let body = String::from_utf8_lossy(&r.body).into_owned();
    let Some((prolog, rest)) = body.split_once("<exception ") else {
        return r;
    };
    let Some((attributes, inside)) = rest.split_once('>') else {
        return r;
    };
    let Some((inside, _)) = inside.rsplit_once("</exception>") else {
        return r;
    };
    if r.status != 400 || !attributes.contains(":RuntimeException\"") {
        return r;
    }
    let inner = attributes.replacen(VRS, CORE, 1);
    r.body = format!(
        "{prolog}<exception {VRS} \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-52\"><descr {CORE}/><inner {inner}>{inside}</inner>\
<lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/><category {CORE}>{EMPTY}</category>\
<creationStack {CORE}/></exception>"
    )
    .into_bytes();
    r
}

fn closing_refused(lost: &crate::form::Lost, typed: bool) -> String {
    let field = match lost {
        crate::form::Lost::Document(field) => field,
        crate::form::Lost::Part { field, .. } => {
            return format!(
                "Форма не закрыта: изменения поля «{field}» приняты не полностью. Выпишите введённое и закройте форму ещё раз; если \
будет вопрос, ответьте «Нет». Изменения НЕ будут записаны при любом ответе."
            );
        }
    };
    let typed = if typed {
        " Набранный текст — в окне сообщений, скопируйте его."
    } else {
        ""
    };
    format!(
        "Форма не закрыта: сервер не принял изменения поля «{field}» (документ на форме). Закройте форму ещё раз; если будет \
вопрос, ответьте «Нет». Изменения НЕ будут записаны при любом ответе.{typed}"
    )
}

fn closing_writes(o: &super::query::Opened) -> bool {
    o.form.form.handler("BeforeClose").is_some_and(|h| {
        let server: Vec<String> = o.methods.0.iter().chain(&o.methods.1).cloned().collect();
        super::closing::writes(&o.source, &[h], &server)
    })
}

fn of_closing(o: &super::query::Opened, method: &str, events: &[&str]) -> bool {
    let (closing, others): (Vec<_>, Vec<_>) = o
        .form
        .form
        .events_now()
        .into_iter()
        .partition(|(event, _)| events.contains(&event.as_str()));
    let names = |e: Vec<(String, String)>| e.into_iter().map(|(_, h)| h).collect::<Vec<_>>();
    let whoever = events.contains(&"BeforeClose");
    super::closing::of_closing_alone(&o.source, &names(closing), &names(others), method, whoever)
}

fn list_failed(text: &str) -> Response {
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    let mut told = String::new();
    super::xml::escape(text, &mut told);
    let mut body = String::from(super::xml::PROLOG);
    body.push_str(&format!(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:d3p1=\"http://v8.1c.ru/8.2/bsl\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"lfexc:UniversalListException\" clsid=\"eece8795-ccc9-4865-8779-0482cfe4a31e\" reason=\"1\">\
<descr {CORE}>Ошибка при выполнении запроса. {told}</descr>\
<inner {CORE} xsi:type=\"d3p1:RuntimeException\" clsid=\"8d366056-4d5a-4d88-a207-0ae535b7d28e\" reason=\"36\">\
<descr>{told}</descr><d3p1:source/><d3p1:message>{told}</d3p1:message>\
<category>00000000000000000010100000</category>\
<uiHelperUUID>0e0832cd-62d9-46f9-8635-3173f9cf7bba</uiHelperUUID><d3p1:code/><d3p1:additionalInfo/></inner></exception>"
    ));
    xml(400, body)
}

fn settings_table(cfg: &Configuration, l: &super::rows::ListRef) -> Result<String, QueryError> {
    if l.manual.is_none() {
        return Ok(l.main.clone());
    }
    super::descr::form_xml_text(cfg, l.form)
        .and_then(|text| super::dlist::list_attr(&text, &l.attr).main_table)
        .ok_or_else(|| {
            QueryError::Unobserved(
                "the settings of a list with a query of its own without a main table".into(),
            )
        })
}

fn list_silent() -> Response {
    let body = format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:d1p1=\"http://v8.1c.ru/8.1/data/core\" \
xsi:type=\"d1p1:Exception\" clsid=\"374efc33-18bc-4ea8-9286-be8158faf95d\"><d1p1:descr></d1p1:descr>\
<d1p1:data>77u/ezM3NGVmYzMzLTE4YmMtNGVhOC05Mjg2LWJlODE1OGZhZjk1ZCwiIiwKezAwMDAwMDAwLTAwMDAtMDAwMC0wMDAwLTAwMDAwMDAwMDAwMH0s\
IiIsIjAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwIiwwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMDB9</d1p1:data>\
<d1p1:category>00000000000000000000000000</d1p1:category><d1p1:creationStack/></exception>",
        super::xml::PROLOG
    );
    xml(400, body)
}

fn added_refused(what: &str) -> Response {
    layout_refused(&format!(
        "Добавление полей в «Настройке формы» не поддерживается сервером Yellowcode: {what}"
    ))
}

fn layout_refused(text: &str) -> Response {
    of_standard_method(code_failed(text))
}

fn form_unavailable() -> Response {
    let mut body = String::from(super::xml::PROLOG);
    body.push_str(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-16\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">\
Форма недоступна для использования</descr><lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000000</category></exception>",
    );
    xml(400, body)
}

fn list_column_titles(
    cfg: &Configuration,
    form_id: &str,
    titles: &[(String, String)],
) -> Vec<(String, String)> {
    let id = match super::generated::of_urn(cfg, form_id) {
        Some(g) => g.pseudo,
        None => {
            let Some(uuid) = form_id.strip_prefix("urn:form:md:0:") else {
                return Vec::new();
            };
            let found = cfg.objects.iter().find_map(|o| {
                if o.kind == md_model::MdKind::CommonForm && o.id.to_string() == uuid {
                    return Some(o.id);
                }
                o.forms
                    .iter()
                    .find(|f| f.id.to_string() == uuid)
                    .map(|f| f.id)
            });
            let Some(id) = found else {
                return Vec::new();
            };
            id
        }
    };
    let Some(desc) = super::descr::form_desc(cfg, id) else {
        return Vec::new();
    };
    let lists: Vec<&str> = desc
        .attributes
        .iter()
        .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
        .map(|a| a.name.as_str())
        .collect();
    fn walk(items: &[form_model::Item], lists: &[&str], out: &mut Vec<(String, String, String)>) {
        for it in items {
            if let Some((attr, field)) = it
                .props
                .data_path
                .as_deref()
                .and_then(|p| p.split_once('.'))
                && lists.contains(&attr)
            {
                out.push((it.name.clone(), attr.to_string(), field.to_string()));
            }
            walk(&it.children, lists, out);
        }
    }
    let mut columns = Vec::new();
    walk(&desc.items, &lists, &mut columns);
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    titles
        .iter()
        .filter_map(|(name, title)| {
            let (_, attr, field) = columns.iter().find(|(n, _, _)| n == name)?;
            let synonym = super::dlist::list_attr(&text, attr)
                .main_table
                .and_then(|t| catalog_standard_synonym(cfg, &t, field));
            Some((name.clone(), synonym.unwrap_or_else(|| title.clone())))
        })
        .collect()
}

fn catalog_standard_synonym(cfg: &Configuration, table: &str, field: &str) -> Option<String> {
    let (kind, name) = table.split_once('.')?;
    if !matches!(kind, "Catalog" | "Справочник") {
        return None;
    }
    let field = match field {
        "Код" => "Code",
        "Наименование" => "Description",
        "Родитель" => "Parent",
        f => f,
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::Catalog && o.name == name)?;
    fn ru_of_xml(x: &md_model::XmlElem) -> Option<String> {
        x.children
            .iter()
            .filter(|i| i.name.ends_with("item"))
            .find(|i| {
                i.children
                    .iter()
                    .any(|c| c.name.ends_with("lang") && c.text.as_deref() == Some("ru"))
            })
            .and_then(|i| i.children.iter().find(|c| c.name.ends_with("content")))
            .and_then(|c| c.text.clone())
            .filter(|t| !t.is_empty())
    }
    match o.prop("StandardAttributes")? {
        md_model::Value::StandardAttributes(l) => {
            let a = l.iter().find(|a| a.name == field)?;
            a.props
                .iter()
                .find(|p| p.name == "Synonym" || p.name.ends_with(":Synonym"))
                .and_then(|p| match &p.value {
                    md_model::Value::LStr(l) => {
                        l.0.iter()
                            .find(|(lang, t)| lang == "ru" && !t.is_empty())
                            .map(|(_, t)| t.clone())
                    }
                    md_model::Value::Xml(x) => ru_of_xml(x),
                    _ => None,
                })
        }
        md_model::Value::Xml(x) => {
            let a = x.children.iter().find(|c| {
                c.name.ends_with("StandardAttribute")
                    && c.attrs.iter().any(|(k, v)| k == "name" && v == field)
            })?;
            ru_of_xml(a.children.iter().find(|c| c.name.ends_with("Synonym"))?)
        }
        _ => None,
    }
}

struct FormRecord {
    version: String,
    text: String,
    parts: Vec<Vec<u8>>,
}

fn form_record(app: &Application, object: &str, user: &str) -> Result<Option<FormRecord>, String> {
    let Some(record) = appobj::system_settings_record(app, object, "", user)? else {
        return Ok(None);
    };
    let Some(files) = appobj::system_settings_files(app, object, "", user)? else {
        return Ok(None);
    };
    let (mut text, mut parts) = (None, Vec::new());
    for (name, bytes) in files {
        if name == "$Stream$" {
            let t = String::from_utf8(bytes).map_err(|_| "a value that is not a text")?;
            text = Some(t.replace("\r\n", "\n"));
        } else {
            if name != format!("f{:010}", parts.len() + 1) {
                return Err(format!("the file {name} of the value"));
            }
            parts.push(bytes);
        }
    }
    Ok(Some(FormRecord {
        version: record.version,
        text: text.ok_or("a value without its text")?,
        parts,
    }))
}

fn stored_settings(
    app: &Application,
    customizations: &mut Vec<super::customize::Customization>,
    read: &mut std::collections::HashSet<String>,
    user: &str,
    id: &str,
    name: &str,
) -> Option<super::customize::Customization> {
    let kept = |c: &[super::customize::Customization]| {
        c.iter()
            .find(|c| c.form_id.eq_ignore_ascii_case(id))
            .cloned()
    };
    if !read.insert(id.to_lowercase()) {
        return kept(customizations);
    }
    if let Some(c) = kept(customizations) {
        return Some(c);
    }
    let object = format!("{name}/НастройкиФормы");
    let users: &[&str] = if user.is_empty() { &[""] } else { &[user, ""] };
    for u in users {
        let Ok(record) = form_record(app, &object, u) else {
            return None;
        };
        let Some(record) = record else {
            continue;
        };
        let c = super::customize::stored(id, &record.version, &record.text).ok()?;
        if !c.changes_the_form() {
            return None;
        }
        customizations.push(c.clone());
        return Some(c);
    }
    None
}

fn with_window_versions(body: &str, mut version_of: impl FnMut(&str) -> Option<String>) -> String {
    const OPEN: &str = "<wokey>";
    let mut out = String::with_capacity(body.len() + 64);
    let mut rest = body;
    while let Some(at) = rest.find(OPEN) {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let key_end = tail[OPEN.len()..].find("</wokey>");
        let already = out.ends_with("</wover>");
        if let (Some(e), false) = (key_end, already) {
            let key = unescape_text(&tail[OPEN.len()..OPEN.len() + e]);
            if let Some(v) = version_of(&key) {
                out.push_str("<wover>");
                out.push_str(&v);
                out.push_str("</wover>");
            }
        }
        out.push_str(OPEN);
        rest = &tail[OPEN.len()..];
    }
    out.push_str(rest);
    out
}

fn unescape_text(t: &str) -> String {
    t.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn not_implemented(what: &str) -> Response {
    text(
        501,
        format!("not implemented in the replica: {what}").into_bytes(),
    )
}

fn failed(e: QueryError, what: &str, cancelled: &str) -> Response {
    match e {
        QueryError::Code(t) | QueryError::Rows(t) => code_failed(&t),
        QueryError::Raised(b) => xml(400, b),
        QueryError::Cancelled => code_failed(cancelled),
        QueryError::Request(t) | QueryError::Unobserved(t) => {
            not_implemented(&format!("{what}: {t}"))
        }
    }
}

fn read_element_setting(body: &[u8]) -> Result<ElementSetting, String> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let child = |name: &str| root.children().find(|c| c.tag_name().name() == name);
    let form_id = child("id")
        .and_then(|n| n.text())
        .ok_or("no id")?
        .trim()
        .to_string();
    let element = child("en")
        .and_then(|n| n.text())
        .ok_or("no en")?
        .trim()
        .to_string();
    let kind = child("sn")
        .and_then(|n| n.text())
        .unwrap_or_default()
        .trim()
        .to_string();
    let place = format!("the item {element} of the form {form_id}");
    let sv = child("sv").ok_or("no sv")?;
    let ty = sv
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .unwrap_or("");
    if !ty.ends_with(":TableExtensionSettings") {
        return Err(format!("{place}: a setting {ty} (not observed)"));
    }
    let children: Vec<_> = sv.children().filter(|c| c.is_element()).collect();
    if sv.attribute("applyOnStartUp") == Some("true")
        && children.iter().any(|c| c.tag_name().name() == "period")
    {
        return Err(format!(
            "{place}: a period of a list to apply at the opening (not applied)"
        ));
    }
    let representation = if sv.attribute("restoreRepresentation") == Some("true") {
        let r = children
            .iter()
            .find(|c| c.tag_name().name() == "representation")
            .and_then(|c| c.text())
            .unwrap_or("List")
            .trim()
            .to_string();
        if !matches!(r.as_str(), "Tree" | "HierarchicalList" | "List") {
            return Err(format!("{place}: the representation {r} (not observed)"));
        }
        Some(r)
    } else {
        None
    };
    let attributes = sv
        .attributes()
        .filter(|a| a.namespace().is_none())
        .map(|a| (a.name().to_string(), a.value().to_string()))
        .collect();
    let children = match (children.first(), children.last()) {
        (Some(a), Some(b)) => text[a.range().start..b.range().end].to_string(),
        _ => String::new(),
    };
    Ok(ElementSetting {
        form_id,
        element,
        kind,
        representation,
        attributes,
        children,
    })
}

const FORM_OF_TYPE: &str = "/e1cib/logForm/id/";

impl FormSession {
    pub fn new(tokens: Tokens) -> FormSession {
        appobj::temp_storage::on_forms_thread();
        FormSession {
            tokens,
            forms: Vec::new(),
            messages: Vec::new(),
            told: Default::default(),
            element_settings: Vec::new(),
            next: None,
            native: false,
            common_pictures: Default::default(),
            searches: std::collections::HashMap::new(),
            settings_forms: Vec::new(),
            settings_pool: std::collections::HashMap::new(),
            layout_options: std::collections::HashMap::new(),
            call_fop: std::collections::HashMap::new(),
            added_layout: std::collections::HashMap::new(),
            refused_data: std::collections::HashMap::new(),
            properties: std::collections::HashMap::new(),
            customizations: Vec::new(),
            customization_changes: 0,
            form_changes: std::collections::HashMap::new(),
            stored_read: std::collections::HashSet::new(),
            settings_user: String::new(),
            ext_md: std::sync::Arc::new(std::sync::RwLock::new(super::extmd::ExtMdRegistry::new())),
            opened_ext: std::collections::HashMap::new(),
        }
    }

    pub fn numbered_from(tokens: Tokens, first: u64) -> FormSession {
        FormSession {
            next: Some(first),
            native: true,
            ..FormSession::new(tokens)
        }
    }

    pub fn set_fover(&mut self, fover: String) {
        self.tokens.fover = fover;
    }

    fn changed_lists(
        &mut self,
        cfg: &Configuration,
        req: &super::customize::Request,
        hidden: &[String],
        what: &str,
    ) -> Result<String, Response> {
        let n = self.form_changes.entry(req.id.to_lowercase()).or_insert(0);
        *n += 1;
        let version = 34 + 8 * *n;
        let Some(o) = self
            .forms
            .iter()
            .find(|o| o.fid.eq_ignore_ascii_case(&req.fid))
        else {
            return Err(not_implemented(&format!("{what} of a form not opened")));
        };
        let [list] = o.lists.as_slice() else {
            return Err(not_implemented(&format!(
                "{what} of a form with {} dynamic lists",
                o.lists.len()
            )));
        };
        super::dlist::customized_value(cfg, list, &o.spec_items, hidden, version)
            .map_err(|e| failed(e, what, "Отказ"))
    }

    pub fn set_settings_user(&mut self, name: &str) {
        self.settings_user = name.to_string();
    }

    pub fn set_ext_md(
        &mut self,
        reg: std::sync::Arc<std::sync::RwLock<super::extmd::ExtMdRegistry>>,
    ) {
        self.ext_md = reg;
    }

    pub fn ext_md(&self) -> &std::sync::Arc<std::sync::RwLock<super::extmd::ExtMdRegistry>> {
        &self.ext_md
    }

    fn resolve_ext_form(
        &self,
        raw_id: &str,
    ) -> Option<(std::sync::Arc<super::extmd::LoadedExtMd>, String)> {
        let decoded = percent_decode(raw_id);
        if !decoded.starts_with("urn:form:ext:") {
            return None;
        }
        self.ext_md.read().ok()?.lookup_form_urn(&decoded)
    }

    fn read_stored(&mut self, app: &Application, id: &str, name: &str) -> Result<(), Response> {
        stored_settings(
            app,
            &mut self.customizations,
            &mut self.stored_read,
            &self.settings_user,
            id,
            name,
        );
        Ok(())
    }

    fn customization(&self, id: &str) -> Option<&super::customize::Customization> {
        self.customizations
            .iter()
            .find(|c| c.form_id.eq_ignore_ascii_case(id))
    }

    pub fn set_common_pictures(
        &mut self,
        pictures: std::sync::Arc<std::collections::BTreeMap<String, String>>,
    ) {
        self.common_pictures = pictures;
    }

    pub fn search(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        body: &[u8],
        functions_menu: &str,
    ) -> Response {
        let ex = match exs.execution(app) {
            Ok(ex) => ex,
            Err(e) => return not_implemented(&format!("misc?cmd=gsQuery: {e}")),
        };
        match super::gsearch::query_with(app, ex, body, functions_menu, 2) {
            Ok((id, found)) => {
                self.searches.insert(id, found);
                xml(200, super::gsearch::query_answer())
            }
            Err(e) => failed(e, "misc?cmd=gsQuery", "Отказ"),
        }
    }

    pub fn fetch(&mut self, body: &[u8]) -> Response {
        match super::gsearch::fetch_id(body) {
            Ok(id) => match self.searches.remove(&id) {
                Some(found) => xml(200, found),
                None => not_implemented(&format!("misc?cmd=gsFetch: no search {id}")),
            },
            Err(e) => failed(e, "misc?cmd=gsFetch", "Отказ"),
        }
    }

    pub fn carries_data(body: &[u8]) -> bool {
        super::call::form_of_props(body).is_some()
    }

    pub fn serves(method: &str, path: &str) -> bool {
        let route = path.split('?').next().unwrap_or("");
        matches!(
            (method, route),
            ("GET" | "POST", "/e1cib/logForm")
                | ("GET", "/e1cib/formpict")
                | (
                    "POST",
                    "/e1cib/dlist" | "/e1cib/messages" | "/e1cib/dcs" | "/e1cib/moxel"
                )
        ) || (method == "GET" && route.starts_with(FORM_OF_TYPE))
            || (method == "POST"
                && route == "/e1cib/misc"
                && query(path, "cmd") == Some("outputUL"))
            || (method == "POST" && matches!(route, "/e1cib/uobjects" | "/e1cib/funcoption"))
    }

    fn unopened(&self, id: &str, cmd: &str) -> Option<Response> {
        let opened = self
            .forms
            .iter()
            .any(|f| f.form_id.eq_ignore_ascii_case(id))
            || (id == super::dcs::SETTINGS_FORM_ID && !self.settings_forms.is_empty());
        (self.native && !opened).then(|| {
            not_implemented(&format!(
                "logForm?cmd={cmd} of {id}: a form the session did not open"
            ))
        })
    }

    fn next_seq(&mut self, pending: usize) -> u64 {
        match self.next.as_mut() {
            Some(n) => {
                let seq = *n;
                *n = n.wrapping_add(1);
                seq
            }
            None => (self.forms.len() + pending) as u64 + 1,
        }
    }

    fn open(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        body: &[u8],
        seq: u64,
        settings: bool,
        choice: Option<&super::form_choice::Choice>,
    ) -> Result<(String, Opened), Result<QueryError, Response>> {
        if let Some(fid) = super::sysform_report::window_opener(body)
            && let Some(form) = self.forms.iter().find(|o| o.fid.eq_ignore_ascii_case(&fid))
            && !super::elements::filled_user_settings(
                &app.model().config,
                &form.described(&app.model().config),
            )
            .is_empty()
        {
            return Err(Ok(QueryError::Unobserved(
                "a window of the settings or of the variant of a report whose form has the table of the user settings"
                    .into(),
            )));
        }
        let ex = match exs.execution(app) {
            Ok(ex) => ex,
            Err(e) => return Err(Err(text(500, e.into_bytes()))),
        };
        let (customizations, read, user) = (
            &mut self.customizations,
            &mut self.stored_read,
            &self.settings_user,
        );
        let mut stored = |id: &str, key: &str| {
            if settings {
                stored_settings(app, customizations, read, user, id, key)
            } else {
                None
            }
        };
        let pool = &mut self.settings_pool;
        let mut pooled =
            |form: brace::Guid, list: &str| match pool.get_mut(&(form, list.to_string())) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    true
                }
                _ => false,
            };
        let r = super::query::query(
            app,
            ex,
            body,
            seq,
            &self.tokens,
            &self.element_settings,
            &mut stored,
            &self.common_pictures,
            &mut pooled,
            choice,
        );
        self.keep_messages(app, exs);
        r.map_err(Ok)
    }

    fn choose_form(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        body: &[u8],
        batch: bool,
    ) -> Result<super::form_choice::Choice, Result<QueryError, Response>> {
        let ex = match exs.execution(app) {
            Ok(ex) => ex,
            Err(e) => return Err(Err(text(500, e.into_bytes()))),
        };
        let r = super::form_choice::chosen(app, ex, body, batch);
        if r.is_err() {
            self.keep_messages(app, exs);
        }
        r.map_err(Ok)
    }

    fn keep_messages(&mut self, app: &Application, exs: &mut dyn ExecSource) {
        if let Ok(ex) = exs.execution(app) {
            self.keep(ex);
        }
    }

    pub fn attach_messages(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        answer: &mut Response,
    ) {
        self.keep_messages(app, exs);
        if matches!(answer.status, 200 | 400) && !self.messages.is_empty() {
            answer.headers.push(("vrs-messages".into(), "1".into()));
        }
    }

    fn keep_write_messages(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        fid: &str,
        main: Option<&str>,
    ) {
        let Ok(ex) = exs.execution(app) else {
            return;
        };
        for m in appobj::take_messages(ex) {
            let no_data_path = m.data_path.is_empty();
            let bound = (!m.field.is_empty()).then(|| {
                let attr = if !m.data_path.is_empty() {
                    Some(m.data_path)
                } else {
                    main.map(str::to_string)
                };
                (m.field, attr)
            });
            let (data_path, form_attribute, form_id) = match bound {
                Some((field, Some(attr))) => (Some(field), Some(attr), Some(fid.to_string())),
                _ => (None, None, None),
            };
            let key = m
                .data_key
                .as_ref()
                .and_then(|v| super::call::message_record_key(ex, v));
            let form_attribute = match (&key, form_attribute, main) {
                (Some((_, _, register)), Some(_), Some(main)) if no_data_path => {
                    Some(format!("{main}.Движения.{register}"))
                }
                (_, fa, _) => fa,
            };
            let reference = match &key {
                Some(_) => None,
                None => m
                    .about
                    .as_ref()
                    .and_then(|v| super::call::message_reference(ex, v)),
            };
            self.messages.push(super::call::KeptMessage {
                text: m.text,
                data_path,
                form_attribute,
                form_id,
                reference,
                record_key: key.map(|(t, content, _)| (t, content)),
            });
        }
    }

    pub fn keep(&mut self, ex: &mut Execution) {
        let mut told: Vec<(String, usize)> = Vec::new();
        for m in appobj::take_messages(ex) {
            if let Some(form) = super::dlist::told_once(&m.text) {
                if self.told.contains(&form) {
                    continue;
                }
                if let Some((_, at)) = told.iter().find(|(f, _)| *f == form) {
                    let text = &mut self.messages[*at].text;
                    if !text.contains(&m.text) {
                        text.push(' ');
                        text.push_str(&m.text);
                    }
                    continue;
                }
                told.push((form, self.messages.len()));
            }
            self.messages.push(super::call::KeptMessage {
                record_key: None,
                text: m.text,
                data_path: None,
                form_attribute: None,
                form_id: None,
                reference: None,
            });
        }
        self.told.extend(told.into_iter().map(|(form, _)| form));
        super::dlist::forget_told_once();
    }

    pub fn answer(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> Response {
        let mut r = self.answer_raw(app, exs, method, path, body);
        if r.status == 200
            && path.starts_with("/e1cib/logForm?")
            && let Ok(text) = std::str::from_utf8(&r.body)
            && text.contains("<wokey>")
        {
            let user = self.settings_user.clone();
            let versions = with_window_versions(text, |key| {
                appobj::system_settings_record(app, key, "", &user)
                    .ok()
                    .flatten()
                    .map(|rec| rec.version)
            });
            r.body = versions.into_bytes();
        }
        if r.status == 200
            && path.starts_with("/e1cib/logForm?")
            && let Ok(text) = std::str::from_utf8(&r.body)
            && let Some(keyed) = super::dcs::with_layout_keys(text)
        {
            r.body = keyed.into_bytes();
        }
        debug_assert!(
            r.status != 200
                || !path.starts_with("/e1cib/logForm?")
                || std::str::from_utf8(&r.body).is_ok_and(super::dd_order::is_in_order),
            "the parts of `dd` out of the order of the schema: {path}"
        );
        if method == "POST"
            && matches!(r.status, 200 | 400)
            && (path.starts_with("/e1cib/logForm?") || path.starts_with("/e1cib/dlist?"))
            && !self.messages.is_empty()
            && !r.headers.iter().any(|(name, _)| name == "vrs-messages")
        {
            r.headers.push(("vrs-messages".into(), "1".into()));
        }
        r
    }

    fn answer_raw(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> Response {
        let cfg: &Configuration = &app.model().config;
        let route = path.split('?').next().unwrap_or("");
        if let Some(rest) = route.strip_prefix(FORM_OF_TYPE).filter(|_| method == "GET") {
            let rest = percent_decode(rest);
            if rest.starts_with(super::pform::SYS_FORM_PREFIX) {
                return match super::query::sys_form_id(&rest) {
                    Ok(body) => xml(200, body),
                    Err(e) => failed(e, "logForm/id", "Отказ при открытии формы"),
                };
            }
            let (ty, kind) = rest.split_once('/').unwrap_or((&rest, ""));
            return match super::query::form_of_type(cfg, ty, kind) {
                Ok(body) => xml(200, body),
                Err(e) => failed(e, "logForm/id", "Отказ при открытии формы"),
            };
        }
        let bare;
        let body = match self.take_props(app, exs, method, route, query(path, "cmd"), body) {
            Ok(None) => body,
            Ok(Some(b)) => {
                bare = b;
                &bare
            }
            Err(mut r) => {
                self.attach_messages(app, exs, &mut r);
                return r;
            }
        };
        match (method, route, query(path, "cmd")) {
            ("GET", "/e1cib/formpict", _) => match super::sysform_history::rows_picture(path)
                .or_else(|| super::sysform_scale::picture(path))
                .or_else(|| super::sysform_favorites::picture(path))
            {
                Some(png) => Response {
                    status: 200,
                    headers: vec![
                        ("content-type".into(), "image/png".into()),
                        (
                            "content-disposition".into(),
                            "attachment; filename*=\"utf-8'en'picture.png\"".into(),
                        ),
                        ("etag".into(), "\"8.5.1.1529\"".into()),
                        ("cache-control".into(), "private, max-age=864000".into()),
                    ],
                    body: png.to_vec(),
                },
                None => not_implemented(&format!("formpict {path}")),
            },
            ("POST", "/e1cib/funcoption", Some("getFunctionalOption")) => {
                match self.functional_option(app, exs, body) {
                    Ok(body) => xml(200, body),
                    Err(e) => failed(e, "funcoption?cmd=getFunctionalOption", "Отказ"),
                }
            }
            ("POST", "/e1cib/logForm", Some("query")) if super::dcs::is_settings_query(body) => {
                let seq = self.next_seq(0);
                match self.open_list_settings(cfg, body, seq) {
                    Ok(body) => xml(200, body),
                    Err(e) => failed(e, "logForm?cmd=query", "Отказ при открытии формы"),
                }
            }
            ("POST", "/e1cib/moxel", Some("getRowContents")) => {
                match super::moxel::row_contents(&self.forms, body) {
                    Ok(body) => xml(200, body),
                    Err(e) => failed(e, "moxel?cmd=getRowContents", "Отказ"),
                }
            }
            (
                "POST",
                "/e1cib/dcs",
                Some(
                    cmd @ ("getInitialInfo"
                    | "getChildFields"
                    | "getFieldInfo"
                    | "getAppearanceRestriction"),
                ),
            ) => match self.composer_request(app, exs, cmd, body) {
                Ok(body) => xml(200, body),
                Err(e) => failed(e, &format!("dcs?cmd={cmd}"), "Отказ"),
            },
            ("POST", "/e1cib/dcs", Some("startDetailsProcessingExecute")) => {
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => {
                        return not_implemented(&format!(
                            "dcs?cmd=startDetailsProcessingExecute: {e}"
                        ));
                    }
                };
                let forms = &self.forms;
                let fallback = |fop: &str| {
                    forms
                        .iter()
                        .find(|f| f.fid.eq_ignore_ascii_case(fop))
                        .and_then(|o| super::compose::details_address(cfg, o))
                        .or_else(|| {
                            let mut with = forms
                                .iter()
                                .filter_map(|o| super::compose::details_address(cfg, o));
                            match (with.next(), with.next()) {
                                (Some(a), None) => Some(a),
                                _ => None,
                            }
                        })
                };
                match super::details::start(ex, body, &fallback) {
                    Ok(body) => xml(200, body),
                    Err(e) => failed(e, "dcs?cmd=startDetailsProcessingExecute", "Отказ"),
                }
            }
            ("POST", "/e1cib/logForm", Some("query")) => {
                let seq = self.next_seq(0);
                let of_group = exs
                    .execution(app)
                    .ok()
                    .and_then(|ex| super::query::link_of_group(cfg, ex, body));
                let link = body;
                let body = of_group.as_ref().map_or(body, |g| g.body.as_slice());
                let ext_open = extract_query_key(body).and_then(|key| {
                    self.ext_md
                        .read()
                        .ok()
                        .and_then(|reg| reg.lookup_by_form_key(&key))
                        .map(|(ext, internal_key)| (key, ext, internal_key))
                });
                if let Some((orig_key, ext, internal_key)) = ext_open {
                    let rewritten_body = replace_query_key(body, &orig_key, &internal_key);
                    let _guard =
                        super::extmd::ActiveExtGuard::enter(Some(std::sync::Arc::clone(&ext)));
                    return match self.open(app, exs, &rewritten_body, seq, true, None) {
                        Ok((body, opened)) => {
                            let custom_form = opened
                                .form_id
                                .strip_prefix("urn:form:md:0:")
                                .and_then(|u| ext.forms.iter().find(|f| f.id.to_string() == u));
                            let (ext_form_id, alt_form_id) = match custom_form {
                                Some(f) => (ext.custom_form_urn(f), Some(ext.wrapper_urn())),
                                None => (ext.wrapper_urn(), None),
                            };
                            let rewritten = super::extmd::rewrite_query_answer(
                                &ext,
                                &ext_form_id,
                                alt_form_id.as_deref(),
                                &self.tokens.confver,
                                &cfg.id.to_string(),
                                custom_form,
                                &body,
                            );
                            self.opened_ext.insert(
                                opened.fid.to_lowercase(),
                                (std::sync::Arc::clone(&ext), ext_form_id),
                            );
                            self.note_added(&opened.fid, &body);
                            self.forms.push(opened);
                            xml(200, rewritten)
                        }
                        Err(Ok(QueryError::Cancelled)) => form_unavailable(),
                        Err(Ok(e)) => failed(e, "logForm?cmd=query", "Отказ при открытии формы"),
                        Err(Err(r)) => r,
                    };
                }
                let mut choice = match self.choose_form(app, exs, body, false) {
                    Ok(c) => c,
                    Err(Ok(e)) => {
                        return failed(e, "logForm?cmd=query", "Отказ при открытии формы");
                    }
                    Err(Err(r)) => return r,
                };
                let mut body = body;
                if let Some(why) = of_group.as_ref().and_then(|g| g.not_made.as_ref())
                    && choice.role.is_none()
                {
                    eprintln!("yellowcode: a group is opened by the form of the items: {why}");
                    body = link;
                    choice = match self.choose_form(app, exs, body, false) {
                        Ok(c) => c,
                        Err(Ok(e)) => {
                            return failed(e, "logForm?cmd=query", "Отказ при открытии формы");
                        }
                        Err(Err(r)) => return r,
                    };
                }
                let body = choice.body.as_deref().unwrap_or(body);
                if let Ok(ex) = exs.execution(app)
                    && let Some(denied) = super::query::view_denied(app, ex, body)
                {
                    return xml(400, denied);
                }
                if let Ok(ex) = exs.execution(app)
                    && let Err(e) = super::query::movements_admitted(app, ex, body)
                {
                    return failed(e, "logForm?cmd=query", "Отказ при открытии формы");
                }
                if self.native
                    && let Err(e) = super::query::native_scope(cfg, body)
                {
                    return failed(e, "logForm?cmd=query", "Отказ при открытии формы");
                }
                match self.open(app, exs, body, seq, true, Some(&choice)) {
                    Ok((body, opened)) => {
                        let key = opened.settings_key.clone();
                        self.note_added(&opened.fid, &body);
                        self.forms.push(opened);
                        if let (Some(id), Some(key)) =
                            (super::customize::answer_form_id(&body), key)
                            && let Err(r) = self.read_stored(app, id, &key)
                        {
                            return r;
                        }
                        let body = match super::customize::answer_form_id(&body)
                            .and_then(|id| self.customization(id))
                        {
                            Some(c) => super::customize::with_usver(&body, &c.usver),
                            None => body,
                        };
                        xml(200, body)
                    }
                    Err(Ok(QueryError::Cancelled)) => form_unavailable(),
                    Err(Ok(e)) => failed(e, "logForm?cmd=query", "Отказ при открытии формы"),
                    Err(Err(r)) => r,
                }
            }
            ("POST", "/e1cib/logForm", Some("queryForms")) => {
                let what = "logForm?cmd=queryForms";
                let bodies = match super::query::query_forms_request(body) {
                    Ok(b) => b,
                    Err(e) => return failed(e, what, "Отказ при открытии формы"),
                };
                let mut answers = Vec::with_capacity(bodies.len());
                let mut opened = Vec::with_capacity(bodies.len());
                for b in &bodies {
                    let choice = match self.choose_form(app, exs, b, true) {
                        Ok(c) => c,
                        Err(Ok(e)) => return failed(e, what, "Отказ при открытии формы"),
                        Err(Err(r)) => return r,
                    };
                    let b = choice.body.as_deref().unwrap_or(b);
                    if self.native
                        && let Err(e) = super::query::native_scope(cfg, b)
                    {
                        return failed(e, what, "Отказ при открытии формы");
                    }
                    if let Ok(ex) = exs.execution(app)
                        && let Err(e) = super::query::movements_admitted(app, ex, b)
                    {
                        return failed(e, what, "Отказ при открытии формы");
                    }
                    let seq = self.next_seq(opened.len());
                    match self.open(app, exs, b, seq, false, Some(&choice)) {
                        Ok((a, o)) => {
                            answers.push(a);
                            opened.push(o);
                        }
                        Err(Ok(QueryError::Cancelled)) => {
                            return not_implemented(&format!(
                                "{what}: Отказ of the opening of a form of the home page"
                            ));
                        }
                        Err(Ok(e)) => return failed(e, what, "Отказ при открытии формы"),
                        Err(Err(r)) => return r,
                    }
                }
                match super::query::query_forms_answer(&answers) {
                    Ok(body) => {
                        for (a, o) in answers.iter().zip(&opened) {
                            self.note_added(&o.fid, a);
                        }
                        self.forms.extend(opened);
                        xml(200, body)
                    }
                    Err(e) => failed(e, what, "Отказ при открытии формы"),
                }
            }
            ("POST", "/e1cib/logForm", Some(cmd @ ("call" | "callWOContext"))) => {
                let fid = match super::call::call_fid(body) {
                    Ok(f) => f,
                    Err(e) => return text(400, format!("{e:?}").into_bytes()),
                };
                if let Some(k) = self
                    .settings_forms
                    .iter()
                    .position(|f| f.fid.eq_ignore_ascii_case(&fid))
                {
                    if cmd == "call" {
                        let list_fid = self.settings_forms[k].list_fid.clone();
                        let t = self
                            .settings_list(&list_fid)
                            .ok()
                            .and_then(|l| super::dlist::main_table(cfg, &l.main).ok());
                        let tokens = self.tokens.clone();
                        let sf = &mut self.settings_forms[k];
                        return match super::dcs::call_list_settings(
                            cfg,
                            t.as_ref(),
                            sf,
                            body,
                            &tokens,
                        ) {
                            Ok(body) => xml(200, body),
                            Err(e) => {
                                failed(e, "logForm?cmd=call", "Ошибка при выполнении метода формы")
                            }
                        };
                    }
                    return not_implemented(&format!(
                        "logForm?cmd={cmd} of the settings form of a list"
                    ));
                }
                let Some(k) = self
                    .forms
                    .iter()
                    .position(|f| f.fid.eq_ignore_ascii_case(&fid))
                else {
                    return xml(400, unknown_form_body(BASE));
                };
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                let ext_entry = self.opened_ext.get(&fid.to_lowercase()).cloned();
                let _ext_guard = super::extmd::ActiveExtGuard::enter(
                    ext_entry.as_ref().map(|(e, _)| std::sync::Arc::clone(e)),
                );
                let Some(o) = self.forms.get_mut(k) else {
                    return xml(400, unknown_form_body(BASE));
                };
                let write_ctx = (cmd == "call" && super::call::is_write_call(body))
                    .then(|| (o.fid.clone(), o.main.clone()));
                let call_fid_lc = (cmd == "call").then(|| o.fid.to_lowercase());
                let mut counters = o.counters;
                o.form.form.begin_attributes_of_call();
                let attributes = super::call::CodeAttributes::of(&o.form.form);
                let r = if cmd == "call" {
                    super::call::call(app, ex, o, &mut counters, body, &self.common_pictures)
                } else {
                    super::call::call_without_context(app, ex, o, body)
                };
                let r = r.map(|body| match &ext_entry {
                    Some((ext, ext_form_id)) => {
                        super::extmd::rewrite_call_answer(ext, ext_form_id, &body)
                    }
                    None => body,
                });
                let changed = r.is_err()
                    && cmd == "call"
                    && o.form.form.attribute_changes().uo_first.is_some();
                if changed {
                    super::call::describe_after_failure(app, ex, o, &attributes);
                }
                o.counters = if r.is_err() && cmd == "call" {
                    super::call::counters_after_failure(body, o.counters, changed)
                } else {
                    counters
                };
                if let Some(fid_lc) = call_fid_lc {
                    if let Ok(answer) = &r {
                        self.note_properties(&fid_lc, &String::from_utf8_lossy(body));
                        self.note_added(&fid_lc, answer);
                    }
                    let req_fop = super::call::request_fop(body);
                    if !req_fop.is_empty() {
                        self.call_fop.insert(fid_lc, req_fop);
                    }
                }
                if let Some((ref wfid, ref main)) = write_ctx {
                    self.keep_write_messages(app, exs, wfid, main.as_deref());
                } else {
                    self.keep_messages(app, exs);
                }
                if let (Err(_), Some(o)) = (&r, self.forms.get(k))
                    && write_ctx.is_some()
                    && o.form.form.changes_lost().is_some()
                    && closing_writes(o)
                {
                    o.form.form.refuse_closing();
                }
                let closing = match (&r, self.forms.get(k)) {
                    (Err(_), Some(o)) if cmd == "call" => o
                        .form
                        .form
                        .changes_lost()
                        .filter(|_| {
                            super::call::asked(body).is_some_and(|a| {
                                of_closing(o, &a.method, &["BeforeClose", "OnClose"])
                                    && !of_closing(o, &a.method, &["OnClose"])
                            })
                        })
                        .filter(|_| !o.form.form.refuse_closing()),
                    _ => None,
                };
                let mut answer = match r {
                    Ok(body) => xml(200, body),
                    Err(_) if closing.is_some() => code_failed(
                        &closing.map_or_else(String::new, |l| closing_refused(&l, true)),
                    ),
                    Err(e) => {
                        let r = failed(e, &format!("logForm?cmd={cmd}"), "Отказ");
                        if standard_method(body) {
                            of_standard_method(r)
                        } else {
                            r
                        }
                    }
                };
                if matches!(answer.status, 200 | 400) && !self.messages.is_empty() {
                    answer.headers.push(("vrs-messages".into(), "1".into()));
                }
                answer
            }
            ("POST", "/e1cib/uobjects", Some("sort")) => {
                let Some(key) = super::call::synch_key(body) else {
                    return text(400, b"uobjects?cmd=sort: no key".to_vec());
                };
                let Some(k) = self
                    .forms
                    .iter()
                    .position(|f| f.fid.eq_ignore_ascii_case(&key))
                else {
                    return xml(400, unknown_form_body(BASE));
                };
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                let Some(o) = self.forms.get_mut(k) else {
                    return xml(400, unknown_form_body(BASE));
                };
                let mut counters = o.counters;
                let r = super::call::sort(ex, o, &mut counters, body);
                o.counters = counters;
                match r {
                    Ok(body) => xml(200, body),
                    Err(e) => failed(e, "uobjects?cmd=sort", "Отказ"),
                }
            }
            ("POST", "/e1cib/logForm", Some("synchException")) => {
                let Some(key) = super::call::synch_key(body) else {
                    return text(400, b"synchException: no key".to_vec());
                };
                let Some(idx) = self
                    .forms
                    .iter()
                    .position(|f| f.fid.eq_ignore_ascii_case(&key))
                else {
                    return xml(400, unknown_form_body(BASE));
                };
                let form_id = self.forms[idx].described(cfg);
                let custom = self.customization(&self.forms[idx].form_id).cloned();
                let fop = {
                    let ex = match exs.execution(app) {
                        Ok(ex) => ex,
                        Err(e) => return text(500, e.into_bytes()),
                    };
                    self.opened_fop(cfg, ex, &self.forms[idx])
                };
                let built = self
                    .elements_and_layout_for(
                        app,
                        exs,
                        &form_id,
                        &fop,
                        custom.as_ref(),
                        Some(&self.forms[idx]),
                        &[],
                    )
                    .map_err(|r| {
                        let why = String::from_utf8_lossy(&r.body);
                        eprintln!(
                            "yellowcode: synchException: the form {form_id} is given without its layout ({}): {why}",
                            r.status
                        );
                    })
                    .ok();
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                let o = &self.forms[idx];
                let built = built.map(|(elements, layout)| {
                    super::call::with_items_of_code(
                        ex,
                        cfg,
                        o,
                        &elements,
                        &layout,
                        &self.common_pictures,
                    )
                    .unwrap_or_else(|e| {
                        eprintln!(
                            "yellowcode: synchException: the form {form_id} is given without the items its code added: {}",
                            e.told()
                        );
                        (elements, layout)
                    })
                });
                let none = super::synch_items::Properties::new();
                let properties = self.properties.get(&key).unwrap_or(&none);
                let built = built.map(|(e, l)| super::call::with_title_now(o, properties, e, l));
                match super::call::synch(
                    app,
                    ex,
                    o,
                    built.as_ref().map(|(e, _)| e.as_str()),
                    built.as_ref().map(|(_, l)| l.as_str()),
                ) {
                    Ok(body) => {
                        self.refused_data.remove(&key.to_lowercase());
                        xml(200, body)
                    }
                    Err(e) => failed(e, "logForm?cmd=synchException", "Отказ"),
                }
            }
            ("POST", "/e1cib/logForm", Some("queryValuesList")) => {
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                match super::quick::values_list(ex, app, body) {
                    Ok(b) => xml(200, b),
                    Err(e) => failed(e, "logForm?cmd=queryValuesList", "Отказ"),
                }
            }
            (
                "POST",
                "/e1cib/logForm",
                Some(cmd @ ("queryEnumValuesList" | "queryEnumSearchResult")),
            ) => {
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                match super::choice::enum_list(ex, app, body, cmd) {
                    Ok(b) => xml(200, b),
                    Err(e) => failed(e, &format!("logForm?cmd={cmd}"), "Отказ"),
                }
            }
            ("POST", "/e1cib/logForm", Some("queryTypeRestriction")) => {
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                match super::type_restriction::type_restriction(ex, body) {
                    Ok(b) => xml(200, b),
                    Err(e) => failed(e, "logForm?cmd=queryTypeRestriction", "Отказ"),
                }
            }
            ("POST", "/e1cib/logForm", Some("queryLayouter")) => {
                let what = "logForm?cmd=queryLayouter";
                let read = super::customize::read(&String::from_utf8_lossy(body), "");
                if let Ok((req, None)) = &read {
                    return self.relayout(app, exs, &req.fid, &String::from_utf8_lossy(body), what);
                }
                self.customization_changes += 1;
                let (req, custom) = match read {
                    Ok((r, Some(c))) => (r, c),
                    Ok((_, None)) => return not_implemented(&format!("{what} without the items")),
                    Err(e) => return not_implemented(&format!("{what}: {e}")),
                };
                let added = match super::customize::user_fields(&String::from_utf8_lossy(body)) {
                    Ok(a) => a,
                    Err(e) => return added_refused(&e),
                };
                let usver = super::customize::version(&req.id, self.customization_changes);
                let mut custom = super::customize::Customization {
                    usver: usver.clone(),
                    added,
                    ..custom
                };
                let prev = self.customization(&req.id).cloned();
                let new_cols = match self.apply_added(app, exs, &req, &mut custom, prev.as_ref()) {
                    Ok(c) => c,
                    Err(r) => return r,
                };
                let fop = self.fop_for_fid(app, exs, cfg, &req.id, Some(&req.fid));
                let elements =
                    match self.elements_and_layout(app, exs, &req.id, &fop, prev.as_ref()) {
                        Ok((e, _)) => e,
                        Err(r) => return r,
                    };
                let (std_elements, layout) =
                    match self.elements_and_layout(app, exs, &req.id, &fop, Some(&custom)) {
                        Ok((_, l)) => match self.elements_and_layout(app, exs, &req.id, &fop, None)
                        {
                            Ok((e, _)) => (e, l),
                            Err(r) => return r,
                        },
                        Err(r) => return r,
                    };
                let (pre, post) =
                    match super::customize::delta(&elements, prev.as_ref(), &custom, &layout) {
                        Ok(p) => p,
                        Err(e) => return not_implemented(&format!("{what}: {e}")),
                    };
                let is_config_form = super::customize_store::is_persisted_form(cfg, &req.id);
                let settings_key = self
                    .forms
                    .iter()
                    .find(|o| o.fid.eq_ignore_ascii_case(&req.fid))
                    .and_then(|o| o.settings_key.clone());
                let mut kept_source = None;
                let object = settings_key
                    .as_deref()
                    .map(|k| format!("{k}/НастройкиФормы"));
                let (standard, usver) = if is_config_form {
                    let (mut elements, mut kept_parts) = (None, Vec::new());
                    if let Some(obj) = &object {
                        let read = form_record(app, obj, &self.settings_user).and_then(|r| {
                            let Some(r) = r else { return Ok(None) };
                            Ok(
                                super::customize::stored_whole(&req.id, &r.version, &r.text)?
                                    .map(|(_, e)| (e, r.parts)),
                            )
                        });
                        match read {
                            Ok(Some((e, parts))) => (elements, kept_parts) = (e, parts),
                            Ok(None) => {}
                            Err(why) => {
                                eprintln!(
                                    "yellowcode: {what}: {obj} is not read, not replaced: {why}"
                                );
                                return layout_refused(
                                    "Настройка формы не сохранена: прежние настройки этой формы не прочитаны, сохранение \
удалило бы их. Команда «Установить стандартные настройки» удаляет их и позволяет настроить форму заново.",
                                );
                            }
                        }
                    }
                    let prev_source = prev.as_ref().and_then(|p| p.source.clone());
                    let encoded = match super::customize_store::encode_config_form_settings(
                        cfg,
                        &req.id,
                        &custom,
                        prev_source.as_deref(),
                        elements.as_ref(),
                    ) {
                        Ok(v) => v,
                        Err(e) => return not_implemented(&format!("{what}: {e}")),
                    };
                    let writable = app.options().read_only_scope.is_none()
                        && app
                            .store()
                            .storage()
                            .table_by_name("SystemSettings")
                            .is_some();
                    kept_source = prev_source.and(encoded.clone());
                    match encoded {
                        Some(payload) => {
                            let ver = if let Some(obj) = object.filter(|_| writable) {
                                let ex = match exs.execution(app) {
                                    Ok(ex) => ex,
                                    Err(e) => return text(500, e.into_bytes()),
                                };
                                match appobj::save_system_settings_parts(
                                    app,
                                    ex,
                                    &obj,
                                    "",
                                    &self.settings_user,
                                    &payload,
                                    &kept_parts,
                                ) {
                                    Ok(v) => v,
                                    Err(e) => return not_implemented(&format!("{what}: {e}")),
                                }
                            } else {
                                usver
                            };
                            (false, ver)
                        }
                        None => {
                            if let Some(obj) = object.filter(|_| writable) {
                                let ex = match exs.execution(app) {
                                    Ok(ex) => ex,
                                    Err(e) => return text(500, e.into_bytes()),
                                };
                                if let Err(e) = appobj::delete_system_settings_record(
                                    app,
                                    ex,
                                    &obj,
                                    "",
                                    &self.settings_user,
                                ) {
                                    return not_implemented(&format!("{what}: {e}"));
                                }
                            }
                            (custom.added.is_empty(), usver)
                        }
                    }
                } else {
                    let std_same = custom.hidden.is_empty()
                        && custom.added.is_empty()
                        && super::customize::apply(&std_elements, &custom)
                            .ok()
                            .as_deref()
                            == Some(std_elements.trim_start_matches('\u{feff}'));
                    (std_same, usver)
                };
                let custom = super::customize::Customization {
                    usver: usver.clone(),
                    source: kept_source,
                    ..custom
                };
                let props = match self.changed_lists(cfg, &req, &custom.hidden, what) {
                    Ok(p) => p,
                    Err(r) => return r,
                };
                let parts = match self.added_parts(app, exs, &req, body, &new_cols) {
                    Ok(p) => p,
                    Err(r) => return r,
                };
                let key = super::customize::delta_key(&usver, self.customization_changes);
                self.customizations
                    .retain(|c| !c.form_id.eq_ignore_ascii_case(&req.id));
                let usver = (!standard).then_some(usver);
                if !standard {
                    self.customizations.push(custom);
                }
                xml(
                    200,
                    super::customize::query_layouter_answer(
                        &req,
                        usver.as_deref(),
                        &props,
                        &key,
                        &pre,
                        &post,
                        &parts,
                    ),
                )
            }
            ("POST", "/e1cib/logForm", Some("clearUserSettings")) => {
                let what = "logForm?cmd=clearUserSettings";
                let req = match super::customize::read(&String::from_utf8_lossy(body), "") {
                    Ok((r, _)) => r,
                    Err(e) => return not_implemented(&format!("{what}: {e}")),
                };
                let fop = self.fop_for_fid(app, exs, cfg, &req.id, Some(&req.fid));
                let layout = match self.elements_and_layout(app, exs, &req.id, &fop, None) {
                    Ok((_, l)) => l,
                    Err(r) => return r,
                };
                let props = match self.changed_lists(cfg, &req, &[], what) {
                    Ok(p) => p,
                    Err(r) => return r,
                };
                let settings_key = self
                    .forms
                    .iter()
                    .find(|o| o.fid.eq_ignore_ascii_case(&req.fid))
                    .and_then(|o| o.settings_key.clone());
                match super::customize::clear_answer(&req, &props, &layout) {
                    Ok(b) => {
                        if let Some(sk) = settings_key
                            && app.options().read_only_scope.is_none()
                            && app
                                .store()
                                .storage()
                                .table_by_name("SystemSettings")
                                .is_some()
                        {
                            let ex = match exs.execution(app) {
                                Ok(ex) => ex,
                                Err(e) => return text(500, e.into_bytes()),
                            };
                            if let Err(e) = appobj::delete_system_settings_record(
                                app,
                                ex,
                                &format!("{sk}/НастройкиФормы"),
                                "",
                                &self.settings_user,
                            ) {
                                return not_implemented(&format!("{what}: {e}"));
                            }
                        }
                        self.customizations
                            .retain(|c| !c.form_id.eq_ignore_ascii_case(&req.id));
                        xml(200, b)
                    }
                    Err(e) => not_implemented(&format!("{what}: {e}")),
                }
            }
            ("POST", "/e1cib/logForm", Some("queryTRProperties")) => {
                let refused = |what: &str| {
                    code_failed(&format!(
                        "Добавление полей в «Настройке формы» не поддерживается сервером Yellowcode: {what}"
                    ))
                };
                let (id, fid) = match super::trprops::request_form(body) {
                    Ok(f) => f,
                    Err(e) => return refused(&format!("{e:?}")),
                };
                let Some(at) = self.forms.iter().rposition(|o| {
                    o.fid.eq_ignore_ascii_case(&fid) || o.form_id.eq_ignore_ascii_case(&id)
                }) else {
                    return refused("форма не открыта");
                };
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return refused(&e.to_string()),
                };
                match super::trprops::answer(ex, cfg, &self.forms[at], body) {
                    Ok(b) => xml(200, b),
                    Err(e) => refused(&format!("{e:?}")),
                }
            }
            ("POST", "/e1cib/logForm", Some("queryElementsPresentation")) => {
                let Some(id) = super::presentation::form_id(&String::from_utf8_lossy(body)) else {
                    return not_implemented(
                        "logForm?cmd=queryElementsPresentation without the form",
                    );
                };
                let fop = self
                    .layout_options
                    .get(&id.to_lowercase())
                    .cloned()
                    .unwrap_or_default();
                let custom = self.customization(&id).cloned();
                match self.elements_and_layout(app, exs, &id, &fop, custom.as_ref()) {
                    Ok((elements, layout)) => match super::presentation::answer(&elements, &layout)
                    {
                        Ok(b) => xml(200, b),
                        Err(what) => not_implemented(&format!(
                            "logForm?cmd=queryElementsPresentation: {what}"
                        )),
                    },
                    Err(r) => r,
                }
            }
            ("POST", "/e1cib/logForm", Some("saveElementSettings")) => {
                match read_element_setting(body) {
                    Ok(s) => {
                        self.element_settings.retain(|k| {
                            !(k.form_id.eq_ignore_ascii_case(&s.form_id)
                                && k.element == s.element
                                && k.kind == s.kind)
                        });
                        self.element_settings.push(s);
                        Response {
                            status: 200,
                            headers: Vec::new(),
                            body: Vec::new(),
                        }
                    }
                    Err(what) => {
                        not_implemented(&format!("logForm?cmd=saveElementSettings: {what}"))
                    }
                }
            }
            ("POST", "/e1cib/messages", _) => {
                let kept = std::mem::take(&mut self.messages);
                match super::call::form_messages_body(&kept) {
                    Some(body) => xml(200, body),
                    None => text(204, Vec::new()),
                }
            }
            ("POST", "/e1cib/logForm", Some("processFormsClose")) => {
                let fids = super::call::close_fids(body);
                let closing: Vec<String> = self
                    .forms
                    .iter()
                    .filter(|f| fids.iter().any(|x| f.fid.eq_ignore_ascii_case(x)))
                    .map(|f| f.fid.clone())
                    .collect();
                if !closing.is_empty()
                    && let Ok(ex) = exs.execution(app)
                    && let Ok(bsl_vm::Value::Number(n)) =
                        ex.call_global("НомерСеансаИнформационнойБазы", &mut [])
                    && let Ok(session) = n.to_string().parse::<u32>()
                {
                    for fid in &closing {
                        if let Ok(uuid) = ex.construct_by_name(
                            "УникальныйИдентификатор",
                            &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(fid.as_str()))],
                        ) && let Some(bytes) = bsl_stdlib::values::uuid_bytes(&uuid)
                        {
                            app.release_form_locks(session, bytes);
                            appobj::temp_storage::release_owner(ex, &bytes);
                        }
                    }
                }
                for fid in &closing {
                    let lc = fid.to_lowercase();
                    self.call_fop.remove(&lc);
                    self.added_layout.remove(&lc);
                    self.properties.remove(&lc);
                    self.opened_ext.remove(&lc);
                }
                for f in self
                    .forms
                    .iter()
                    .filter(|f| fids.iter().any(|x| f.fid.eq_ignore_ascii_case(x)))
                {
                    for l in &f.lists {
                        *self
                            .settings_pool
                            .entry((l.form, l.attr.clone()))
                            .or_default() += 1;
                    }
                }
                self.forms
                    .retain(|f| !fids.iter().any(|x| f.fid.eq_ignore_ascii_case(x)));
                self.settings_forms
                    .retain(|f| !fids.iter().any(|x| f.fid.eq_ignore_ascii_case(x)));
                self.refused_data
                    .retain(|f, _| !fids.iter().any(|x| f.eq_ignore_ascii_case(x)));
                text(200, Vec::new())
            }
            ("POST", "/e1cib/misc", Some("outputUL")) => {
                let ask = match super::sysform_output::read_output(body) {
                    Ok(a) => a,
                    Err(e) => return failed(e, "misc?cmd=outputUL", "Отказ"),
                };
                let Some(l) = self
                    .forms
                    .iter()
                    .find(|f| f.fid.eq_ignore_ascii_case(&ask.fid))
                    .and_then(|f| f.lists.iter().find(|l| l.table == ask.table))
                else {
                    return not_implemented("misc?cmd=outputUL: a list of no opened form");
                };
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                let paths = super::sysform_output::output_paths(&ask);
                match super::rows::output_rows(app, ex, l, &paths, ask.source) {
                    Ok(rows) => xml(
                        200,
                        super::sysform_output::output_answer(&ask, &rows, !l.appearance.is_empty()),
                    ),
                    Err(e) => failed(e, "misc?cmd=outputUL", "Отказ"),
                }
            }
            ("POST", "/e1cib/dlist", Some("query")) => {
                let ask = match super::rows::read_ask(body) {
                    Ok(a) => a,
                    Err(e) => return text(400, format!("{e:?}").into_bytes()),
                };
                let Some((o, l)) = self
                    .forms
                    .iter()
                    .find(|f| f.fid.eq_ignore_ascii_case(&ask.fid))
                    .and_then(|f| Some((f, f.lists.iter().find(|l| l.table == ask.table)?)))
                else {
                    return not_implemented("dlist?cmd=query: a list of no opened form");
                };
                super::list_quick::note_sent(&o.form.form, l.table, body);
                let ex = match exs.execution(app) {
                    Ok(ex) => ex,
                    Err(e) => return text(500, e.into_bytes()),
                };
                match super::rows::dlist_answer(app, ex, l, &ask, &o.form, &o.spec_items) {
                    Ok(body) => xml(200, body),
                    Err(_) if super::rows::refreshed_by_itself(&app.model().config, l, &ask) => {
                        list_silent()
                    }
                    Err(QueryError::Code(t) | QueryError::Rows(t)) => list_failed(&t),
                    Err(e) => failed(e, "dlist?cmd=query", "Отказ"),
                }
            }
            ("GET", "/e1cib/logForm", Some("elements")) => {
                let Some(raw_id) = query(path, "formId") else {
                    return xml(400, unknown_form_body(BASE));
                };
                let ext_hit = self.resolve_ext_form(raw_id);
                let _ext_guard = super::extmd::ActiveExtGuard::enter(
                    ext_hit.as_ref().map(|(e, _)| std::sync::Arc::clone(e)),
                );
                let cfg: &Configuration = ext_hit
                    .as_ref()
                    .map(|(e, _)| e.overlay_cfg.as_ref())
                    .unwrap_or(cfg);
                let id = ext_hit
                    .as_ref()
                    .map(|(_, internal)| internal.as_str())
                    .unwrap_or(raw_id);
                if let Some(r) = self.unopened(id, "elements") {
                    return r;
                }
                let role_form = super::query::common_of_role(cfg, id);
                let id = role_form.as_deref().unwrap_or(id);
                if super::sysform::is_spreadsheet_id(id) {
                    return xml(200, super::sysform::elements_spreadsheet(cfg));
                }
                if super::sysform_spreadsheet85::is_spreadsheet85_id(id) {
                    return xml(
                        200,
                        super::sysform_spreadsheet85::elements_spreadsheet85(cfg),
                    );
                }
                let (manual, rights) = match exs.execution(app) {
                    Ok(ex) => {
                        if let Some((c, o)) = super::fo::common_on(cfg, ex, id) {
                            return not_implemented(&format!(
                                "elements of {c} in the command bar of the form with the functional option {o} on"
                            ));
                        }
                        (
                            super::elements::manual_columns(cfg, ex, id),
                            super::rights::compute(app, ex, id),
                        )
                    }
                    Err(e) => return text(500, e.into_bytes()),
                };
                match super::elements::elements_with(cfg, id, &manual, &rights) {
                    Ok(body) => {
                        let body = match &ext_hit {
                            Some((ext, _)) => super::extmd::rewrite_elements_answer(ext, &body),
                            None => body,
                        };
                        match exs.execution(app) {
                            Ok(ex) => xml(200, super::elements::fill_predefined(ex, body)),
                            Err(e) => text(500, e.into_bytes()),
                        }
                    }
                    Err(DescrError::UnknownForm) => xml(400, unknown_form_body(BASE)),
                    Err(DescrError::Unobserved(what)) => {
                        not_implemented(&format!("elements of {what}"))
                    }
                }
            }
            ("GET", "/e1cib/logForm", Some("layouter")) => {
                let Some(raw_id) = query(path, "formId") else {
                    return xml(400, unknown_form_body(BASE));
                };
                let ext_hit = self.resolve_ext_form(raw_id);
                let _ext_guard = super::extmd::ActiveExtGuard::enter(
                    ext_hit.as_ref().map(|(e, _)| std::sync::Arc::clone(e)),
                );
                let cfg: &Configuration = ext_hit
                    .as_ref()
                    .map(|(e, _)| e.overlay_cfg.as_ref())
                    .unwrap_or(cfg);
                let id = ext_hit
                    .as_ref()
                    .map(|(_, internal)| internal.as_str())
                    .unwrap_or(raw_id);
                if let Some(r) = self.unopened(id, "layouter") {
                    return r;
                }
                let asked = id;
                let role_form = super::query::common_of_role(cfg, id);
                let id = role_form.as_deref().unwrap_or(id);
                if super::sysform::is_spreadsheet_id(id) {
                    return xml(200, super::sysform::layouter_spreadsheet());
                }
                if super::sysform_spreadsheet85::is_spreadsheet85_id(id) {
                    return xml(
                        200,
                        super::sysform_spreadsheet85::layouter_spreadsheet85(cfg),
                    );
                }
                let fop: Vec<(String, String)> = path
                    .split_once('?')
                    .map(|(_, q)| q)
                    .unwrap_or("")
                    .split('&')
                    .filter_map(|kv| kv.split_once('='))
                    .filter_map(|(k, v)| {
                        k.strip_prefix("fop.")
                            .map(|n| (percent_decode(n), percent_decode(v)))
                    })
                    .collect();
                let custom = self
                    .customization(asked)
                    .filter(|c| query(path, "usver") == Some(c.usver.as_str()))
                    .cloned();
                let r = self.layout_answer(app, exs, id, &fop, custom.as_ref());
                self.layout_options.insert(asked.to_lowercase(), fop);
                r
            }
            ("GET", "/e1cib/logForm", Some("dataDescrWMethods")) => {
                let Some(raw_id) = query(path, "formId") else {
                    return xml(400, unknown_form_body(BASE));
                };
                let ext_hit = self.resolve_ext_form(raw_id);
                let _ext_guard = super::extmd::ActiveExtGuard::enter(
                    ext_hit.as_ref().map(|(e, _)| std::sync::Arc::clone(e)),
                );
                let cfg: &Configuration = ext_hit
                    .as_ref()
                    .map(|(e, _)| e.overlay_cfg.as_ref())
                    .unwrap_or(cfg);
                let id = ext_hit
                    .as_ref()
                    .map(|(_, internal)| internal.as_str())
                    .unwrap_or(raw_id);
                if let Some(r) = self.unopened(id, "dataDescrWMethods") {
                    return r;
                }
                let role_form = super::query::common_of_role(cfg, id);
                let id = role_form.as_deref().unwrap_or(id);
                if super::sysform::is_spreadsheet_id(id)
                    || super::sysform_spreadsheet85::is_spreadsheet85_id(id)
                {
                    return xml(200, super::sysform::describe_spreadsheet());
                }
                let rights = match exs.execution(app) {
                    Ok(ex) => super::rights::compute(app, ex, id),
                    Err(e) => return text(500, e.into_bytes()),
                };
                match super::descr::describe_with_rights(cfg, id, true, &rights) {
                    Ok(body) => xml(200, body),
                    Err(DescrError::UnknownForm) => xml(400, unknown_form_body(BASE)),
                    Err(DescrError::Unobserved(what)) => {
                        not_implemented(&format!("dataDescrWMethods of {what}"))
                    }
                }
            }
            (m, _, cmd) => not_implemented(&format!(
                "{m} {route}{}",
                cmd.map(|c| format!("?cmd={c}")).unwrap_or_default()
            )),
        }
    }

    fn opened_fop(
        &self,
        cfg: &Configuration,
        ex: &mut bsl_vm::Execution,
        o: &super::query::Opened,
    ) -> Vec<(String, String)> {
        let fo_params = o.form.form.fo_params();
        if matches!(fo_params, bsl_vm::Value::Object(_)) {
            super::fo::fop_of(cfg, ex, &fo_params)
        } else if let Some(fop) = self.call_fop.get(&o.fid.to_lowercase()) {
            fop.clone()
        } else {
            self.layout_options
                .get(&o.form_id.to_lowercase())
                .cloned()
                .unwrap_or_default()
        }
    }

    fn functional_option(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        body: &[u8],
    ) -> Result<String, QueryError> {
        const INTERFACE: &str = "bede768a-f13c-42a7-a844-50a54a3a727f";
        let text = String::from_utf8_lossy(body);
        let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
            .map_err(|e| QueryError::Request(e.to_string()))?;
        let child = |name: &str| {
            doc.root_element()
                .children()
                .find(|c| c.tag_name().name() == name)
                .and_then(|n| n.text())
                .ok_or_else(|| QueryError::Request(format!("no {name}")))
        };
        let (uuid, name) = (child("uuid")?.trim(), child("name")?);
        let mut args = vec![bsl_vm::Arg::Val(bsl_vm::Value::from(name))];
        if !uuid.eq_ignore_ascii_case(INTERFACE) {
            let form = self
                .forms
                .iter()
                .find(|f| f.fid.eq_ignore_ascii_case(uuid))
                .ok_or_else(|| QueryError::Unobserved(format!("no opened form {uuid}")))?;
            let params = form.form.form.fo_params();
            if !matches!(params, bsl_vm::Value::Undefined) {
                args.push(bsl_vm::Arg::Val(params));
            }
        }
        let ex = exs.execution(app).map_err(QueryError::Code)?;
        let value = ex
            .call_global("ПолучитьФункциональнуюОпцию", &mut args)
            .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
        let (ty, value) = match &value {
            bsl_vm::Value::Bool(b) => ("boolean", b.to_string()),
            bsl_vm::Value::Number(n) => ("decimal", n.to_string()),
            bsl_vm::Value::String(s) => {
                let mut text = String::new();
                super::xml::escape(&s.to_string_lossy(), &mut text);
                ("string", text)
            }
            _ => {
                return Err(QueryError::Unobserved(format!(
                    "the value of the option {name}"
                )));
            }
        };
        Ok(format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"xs:{ty}\">{value}</response>"
        ))
    }

    fn fop_for_fid(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        cfg: &Configuration,
        id: &str,
        fid: Option<&str>,
    ) -> Vec<(String, String)> {
        if let Some(fid) = fid
            && let Some(o) = self.forms.iter().find(|f| f.fid.eq_ignore_ascii_case(fid))
            && let Ok(ex) = exs.execution(app)
        {
            return self.opened_fop(cfg, ex, o);
        }
        self.layout_options
            .get(&id.to_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    fn layout_answer(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        id: &str,
        fop: &[(String, String)],
        custom: Option<&super::customize::Customization>,
    ) -> Response {
        match self.elements_and_layout(app, exs, id, fop, custom) {
            Ok((_, layout)) => xml(200, layout),
            Err(r) => r,
        }
    }

    fn elements_and_layout(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        id: &str,
        fop: &[(String, String)],
        custom: Option<&super::customize::Customization>,
    ) -> Result<(String, String), Response> {
        self.elements_and_layout_for(app, exs, id, fop, custom, None, &[])
    }

    fn note_properties(&mut self, fid: &str, text: &str) {
        let now = self.properties.entry(fid.to_lowercase()).or_default();
        super::synch_items::note_properties(now, text);
    }

    fn note_added(&mut self, fid: &str, body: &str) {
        self.note_properties(fid, body);
        let fid = fid.to_lowercase();
        if body.contains("<hippo>") {
            super::relayout::note_added(self.added_layout.entry(fid).or_default(), body);
        }
    }

    fn take_props(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        method: &str,
        route: &str,
        cmd: Option<&str>,
        body: &[u8],
    ) -> Result<Option<Vec<u8>>, Response> {
        if method != "POST" {
            return Ok(None);
        }
        for f in &self.forms {
            f.form.form.take_skipped();
        }
        if (route, cmd) == ("/e1cib/logForm", Some("call")) {
            return self.after_refused_data(app, exs, body);
        }
        if matches!(
            (route, cmd),
            (
                "/e1cib/logForm",
                Some("callWOContext" | "query" | "queryForms")
            )
        ) {
            return Ok(None);
        }
        let what = format!(
            "{}?cmd={}",
            route.trim_start_matches("/e1cib/"),
            cmd.unwrap_or_default()
        );
        let refused = |e: QueryError| match e {
            QueryError::Request(t) | QueryError::Unobserved(t)
                if cmd == Some("queryTRProperties") =>
            {
                code_failed(&format!("{what}: {t}"))
            }
            e => failed(e, &what, "Отказ"),
        };
        let names = match super::call::form_of_props(body) {
            Some(names) => names,
            None => return Ok(None),
        };
        self.after_refused_data(app, exs, body)?;
        let opened = || {
            self.forms
                .iter()
                .map(|f| f.fid.as_str())
                .chain(self.settings_forms.iter().map(|f| f.fid.as_str()))
        };
        let mut found: Vec<String> = opened()
            .filter(|fid| names.is_empty() || names.iter().any(|n| n.eq_ignore_ascii_case(fid)))
            .map(str::to_lowercase)
            .collect();
        let several = found.len() > 1;
        if names.is_empty() || several {
            for fid in found.drain(..) {
                self.refused_data
                    .insert(fid, "не удалось определить форму".to_string());
            }
        }
        let Some(fid) = found.pop() else {
            eprintln!("yellowcode: {what}: the data of a form this session has not opened");
            return Err(if names.is_empty() || several {
                code_failed(
                    "Введённые в форму данные не приняты сервером: не удалось определить форму. \
Закройте форму, откройте её снова и введите значения заново.",
                )
            } else {
                xml(400, unknown_form_body(BASE))
            });
        };
        if self
            .settings_forms
            .iter()
            .any(|f| f.fid.eq_ignore_ascii_case(&fid))
        {
            let e = QueryError::Unobserved("the data of the settings form of a list".into());
            self.refused_data.insert(fid, e.told());
            return Err(refused(e));
        }
        let ext_entry = self.opened_ext.get(&fid.to_lowercase()).cloned();
        let _ext_guard = super::extmd::ActiveExtGuard::enter(
            ext_entry.as_ref().map(|(e, _)| std::sync::Arc::clone(e)),
        );
        let Some(o) = self
            .forms
            .iter_mut()
            .find(|f| f.fid.eq_ignore_ascii_case(&fid))
        else {
            return Err(xml(400, unknown_form_body(BASE)));
        };
        let ex = exs.execution(app).map_err(|e| text(500, e.into_bytes()))?;
        let mut counters = o.counters;
        let taken = super::call::take_props(app, ex, o, &mut counters, body);
        o.counters = counters;
        taken.map(|()| None).map_err(|e| {
            self.refused_data.insert(fid, e.told());
            refused(e)
        })
    }

    fn after_refused_data(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        body: &[u8],
    ) -> Result<Option<Vec<u8>>, Response> {
        if self.refused_data.is_empty()
            && !self
                .forms
                .iter()
                .any(|f| f.form.form.changes_lost().is_some())
        {
            return Ok(None);
        }
        let Some(asked) = super::call::asked(body) else {
            return Ok(None);
        };
        let Some(why) = asked
            .names
            .iter()
            .find_map(|n| self.refused_data.get(&n.to_lowercase()))
            .cloned()
        else {
            return self.after_lost_changes(app, exs, body, &asked);
        };
        let named = |fid: &str| asked.names.iter().any(|n| n.eq_ignore_ascii_case(fid));
        for f in self.forms.iter().filter(|f| named(&f.fid)) {
            self.refused_data
                .entry(f.fid.to_lowercase())
                .or_insert_with(|| why.clone());
        }
        if let Some(o) = self.forms.iter_mut().find(|f| named(&f.fid)) {
            o.counters.sin = o.counters.sin.max(asked.sin);
            o.counters.seq = o.counters.seq.max(asked.seq);
            if let Ok(ex) = exs.execution(app) {
                super::call::tell_typed_of(ex, o, body);
            }
        }
        if asked.saves_settings {
            eprintln!(
                "yellowcode: logForm?cmd=call: the settings of the form are saved without the data refused before: {why}"
            );
            return Ok(Some(super::call::without_changes(body)));
        }
        Err(code_failed(&format!(
            "Введённые ранее данные не приняты сервером: {why}. Действие не выполнено. Проверьте данные формы: введённое \
после этого тоже нужно ввести заново. Если сообщение появится снова, закройте форму и откройте её заново."
        )))
    }

    fn after_lost_changes(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        body: &[u8],
        asked: &super::call::Asked,
    ) -> Result<Option<Vec<u8>>, Response> {
        let named = |fid: &str| asked.names.iter().any(|n| n.eq_ignore_ascii_case(fid));
        let Some((o, lost)) = self
            .forms
            .iter_mut()
            .filter(|f| named(&f.fid))
            .find_map(|f| f.form.form.changes_lost().map(|lost| (f, lost)))
        else {
            return Ok(None);
        };
        let method = asked.method.as_str();
        let writes = super::call::is_write(method);
        if !writes && !o.declares(method, true) {
            return Ok(None);
        }
        let closes = if writes {
            closing_writes(o)
        } else {
            of_closing(o, method, &["BeforeClose", "OnClose"])
        };
        if closes && !writes && of_closing(o, method, &["OnClose"]) {
            return Ok(None);
        }
        o.counters.sin = o.counters.sin.max(asked.sin);
        o.counters.seq = o.counters.seq.max(asked.seq);
        let ex = exs.execution(app).ok();
        let skipped = closes && o.form.form.refuse_closing();
        if let Some(ex) = ex {
            super::call::tell_typed_of(ex, o, body);
            if skipped {
                let told = match &lost {
                    crate::form::Lost::Document(field) => format!(
                        "Изменения не записаны: сервер не принял изменения поля «{field}» (документ на форме)."
                    ),
                    crate::form::Lost::Part { field, .. } => format!(
                        "Изменения не записаны: изменения поля «{field}» приняты не полностью."
                    ),
                };
                let _ = ex.call_global(
                    "Сообщить",
                    &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(told.as_str()))],
                );
            }
        }
        if skipped {
            o.form.form.skip_method();
            return Ok(Some(super::call::without_changes(body)));
        }
        if closes && !writes {
            return Err(code_failed(&closing_refused(&lost, false)));
        }
        let r = code_failed(&match &lost {
            crate::form::Lost::Document(field) => format!(
                "Действие не выполнено: сервер не принял изменения поля «{field}» (документ на форме). Изменения не записаны, \
остальные поля формы тоже. Закройте форму без сохранения и откройте заново: другие поля можно изменить снова, а сам документ \
измените в 1С."
            ),
            crate::form::Lost::Part { field, reread } => {
                let what = if *reread {
                    "нажмите «Перечитать» или закройте форму без сохранения и откройте заново"
                } else {
                    "закройте форму без сохранения и откройте заново"
                };
                format!(
                    "Действие не выполнено, ничего не записано: изменения поля «{field}» приняты не полностью, на экране могут быть не \
те значения, которые вы ввели. Выпишите введённое, затем {what}."
                )
            }
        });
        Err(if writes { of_standard_method(r) } else { r })
    }

    fn relayout(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        fid: &str,
        body: &str,
        what: &str,
    ) -> Response {
        let Some(o) = self.forms.iter().find(|f| f.fid.eq_ignore_ascii_case(fid)) else {
            return xml(400, unknown_form_body(BASE));
        };
        let ext_hit = self.resolve_ext_form(&o.form_id);
        let _ext_guard = super::extmd::ActiveExtGuard::enter(
            ext_hit.as_ref().map(|(e, _)| std::sync::Arc::clone(e)),
        );
        let cfg: &Configuration = ext_hit
            .as_ref()
            .map(|(e, _)| e.overlay_cfg.as_ref())
            .unwrap_or(&app.model().config);
        let id = ext_hit
            .as_ref()
            .map_or(o.form_id.as_str(), |(_, internal)| internal.as_str());
        let role_form = super::query::common_of_role(cfg, id);
        let id = role_form.as_deref().unwrap_or(id);
        let fop = match exs.execution(app) {
            Ok(ex) => self.opened_fop(cfg, ex, o),
            Err(e) => return text(500, e.into_bytes()),
        };
        let custom = self.customization(&o.form_id);
        let none = super::relayout::Added::default();
        let added = self.added_layout.get(&fid.to_lowercase()).unwrap_or(&none);
        let laid = |exs: &mut dyn ExecSource, live: &[super::relayout::LiveItem]| match self
            .elements_and_layout_for(app, exs, id, &fop, custom, None, live)
        {
            Ok((elements, layout)) => Some(super::relayout::Laid::of(
                &elements,
                layout,
                added,
                super::relayout::global_groups(super::elements::description(cfg, id).as_deref()),
            )),
            Err(r) => {
                eprintln!(
                    "yellowcode: {what}: the layout of {id} is not made, the titles only: {}",
                    String::from_utf8_lossy(&r.body)
                );
                None
            }
        };
        let titles = super::relayout::live_items(o);
        let first = laid(&mut *exs, &titles);
        let before = match exs.execution(app) {
            Ok(ex) => match super::relayout::begin(ex, o, body, first.as_ref(), added) {
                Ok(b) => b,
                Err(e) => return failed(e, what, "Отказ"),
            },
            Err(e) => return text(500, e.into_bytes()),
        };
        let now = super::relayout::live_items(o);
        let layout = if now == titles {
            first
        } else {
            laid(&mut *exs, &now)
        };
        let ex = match exs.execution(app) {
            Ok(ex) => ex,
            Err(e) => return text(500, e.into_bytes()),
        };
        match super::relayout::finish(ex, o, body, &before, layout.as_ref(), added) {
            Ok(b) => xml(200, b),
            Err(e) => failed(e, what, "Отказ"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn elements_and_layout_for(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        id: &str,
        fop: &[(String, String)],
        custom: Option<&super::customize::Customization>,
        opened: Option<&super::query::Opened>,
        live: &[super::relayout::LiveItem],
    ) -> Result<(String, String), Response> {
        let ext_active = super::extmd::active_ext();
        let cfg: &Configuration = ext_active
            .as_deref()
            .map(|e| e.overlay_cfg.as_ref())
            .unwrap_or(&app.model().config);
        let (manual, mut rights) = match exs.execution(app) {
            Ok(ex) => {
                if let Some((c, o)) = super::fo::common_on(cfg, ex, id) {
                    return Err(not_implemented(&format!(
                        "elements of {c} in the command bar of the form with the functional option {o} on"
                    )));
                }
                (
                    super::elements::manual_columns(cfg, ex, id),
                    super::rights::compute(app, ex, id),
                )
            }
            Err(e) => return Err(text(500, e.into_bytes())),
        };
        if let Some(c) = custom {
            rights.user_shown_items.extend(c.shown.iter().cloned());
        }
        let elements = match super::elements::elements_with(cfg, id, &manual, &rights) {
            Ok(body) => match custom {
                Some(c) => match self
                    .with_added_elements(id, c, &body)
                    .and_then(|b| super::customize::apply(&b, c))
                {
                    Ok(b) => b,
                    Err(what) => {
                        return Err(not_implemented(&format!(
                            "the settings of the form: {what}"
                        )));
                    }
                },
                None => body,
            },
            Err(DescrError::UnknownForm) => return Err(xml(400, unknown_form_body(BASE))),
            Err(DescrError::Unobserved(what)) => {
                return Err(not_implemented(&format!("layouter of {what}")));
            }
        };
        let mut elements = match opened {
            Some(o) => super::call::apply_live_item_props(&elements, o),
            None => super::relayout::with_live_items(elements, live),
        };
        let moved = opened.and_then(|o| super::call::described_as_now(&elements, o));
        let as_described = moved.map(|now| std::mem::replace(&mut elements, now));
        let ex = match exs.execution(app) {
            Ok(ex) => ex,
            Err(e) => return Err(text(500, e.into_bytes())),
        };
        let params = super::fo::params_of_query(cfg, ex, fop);
        let mut hidden = super::fo::hidden(cfg, ex, id, &params);
        hidden.extend(super::elements::user_hidden_with(cfg, id, &rights));
        hidden.extend(super::elements::bar_hidden(cfg, id));
        hidden.extend(super::fo::hidden_commands(
            cfg, ex, &elements, &params, &hidden,
        ));
        if let Some(c) = custom {
            hidden.extend(c.hidden.iter().cloned());
            hidden.retain(|n| !c.shown.contains(n));
        }
        let mut titles = super::elements::field_titles(cfg, id);
        super::relayout::emptied_titles(cfg, id, live, &mut titles);
        let form = super::hippo::Form {
            titles: &titles,
            hidden: &hidden,
            cfg,
            id,
            pictures: &self.common_pictures,
        };
        let mut laid = super::hippo::layouter_with_rights(&elements, &form, &rights);
        if let (Err(why), Some(described)) = (&laid, as_described) {
            eprintln!(
                "yellowcode: synchException: the form {id} is given without the moves of its code: {why}"
            );
            laid = super::hippo::layouter_with_rights(&described, &form, &rights);
            elements = described;
        }
        match laid {
            Ok(body) => {
                let body = self.with_added_columns(id, custom, &elements, &hidden, body);
                let body = match opened {
                    Some(o) => super::call::apply_live_layout_state(&body, o),
                    None => body,
                };
                Ok((elements, body))
            }
            Err(what) if self.native => Err(not_implemented(&format!("layouter: {what}"))),
            Err(_) => {
                let mut shown = super::elements::auto_titles(cfg, id);
                shown.extend(list_column_titles(cfg, id, &titles));
                let layout = super::fo::layouter(&elements, &hidden, &shown);
                let layout = match opened {
                    Some(o) => super::call::apply_live_layout_state(&layout, o),
                    None => layout,
                };
                Ok((elements, layout))
            }
        }
    }

    fn apply_added(
        &mut self,
        app: &Application,
        exs: &mut dyn ExecSource,
        req: &super::customize::Request,
        custom: &mut super::customize::Customization,
        prev: Option<&super::customize::Customization>,
    ) -> Result<Vec<(super::dlist::CharColumn, Option<i64>)>, Response> {
        let had = prev.map_or(&[][..], |p| p.added.as_slice());
        if custom.added.is_empty() && had.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(gone) = had
            .iter()
            .find(|h| !custom.added.iter().any(|a| a.name == h.name))
        {
            return Err(added_refused(&format!(
                "удаление добавленного поля {}",
                gone.name
            )));
        }
        let Some(at) = self
            .forms
            .iter()
            .rposition(|o| o.fid.eq_ignore_ascii_case(&req.fid))
        else {
            return Err(added_refused("форма не открыта"));
        };
        let cfg: &Configuration = &app.model().config;
        let ex = match exs.execution(app) {
            Ok(ex) => ex,
            Err(e) => return Err(text(500, e.into_bytes())),
        };
        let cols = super::query::opened_added_columns(ex, cfg, custom, &self.forms[at])
            .map_err(|e| added_refused(&format!("{e:?}")))?;
        for a in &mut custom.added {
            let Some(c) = cols.iter().find(|c| c.item == a.name) else {
                return Err(added_refused(&format!("поле {} ({})", a.name, a.path)));
            };
            a.stored = super::characteristic::stored_field(cfg, c);
            let own: Option<Vec<u32>> = c
                .attr_id
                .parse::<u32>()
                .ok()
                .map(|attr| vec![attr, c.ref_id, c.id]);
            if !a.prop.is_empty() && own.as_deref() != Some(a.prop.as_slice()) {
                return Err(added_refused(&format!(
                    "номера пути поля {}: {:?}, сервер {:?}",
                    a.name, a.prop, own
                )));
            }
        }
        for l in &mut self.forms[at].lists {
            if custom
                .added
                .iter()
                .any(|a| crate::names::same(&a.attr, &l.attr))
            {
                l.chars = cols.iter().filter(|c| c.attr == l.attr).cloned().collect();
            }
        }
        Ok(cols
            .into_iter()
            .filter(|c| !had.iter().any(|h| h.name == c.item))
            .map(|c| {
                let id = custom
                    .added
                    .iter()
                    .find(|a| a.name == c.item)
                    .and_then(|a| a.id);
                (c, id)
            })
            .collect())
    }

    fn added_parts(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        req: &super::customize::Request,
        body: &[u8],
        new: &[(super::dlist::CharColumn, Option<i64>)],
    ) -> Result<super::customize::AddedParts, Response> {
        let Some(o) = self
            .forms
            .iter()
            .rev()
            .find(|o| o.fid.eq_ignore_ascii_case(&req.fid))
        else {
            return Ok(Default::default());
        };
        let all: Vec<super::dlist::CharColumn> = o
            .lists
            .iter()
            .flat_map(|l| l.chars.iter().cloned())
            .collect();
        let mut parts = super::customize::AddedParts {
            tri: super::characteristic::with_tri("", &all),
            ..Default::default()
        };
        if new.is_empty() {
            return Ok(parts);
        }
        let mut ids = Vec::with_capacity(new.len());
        for (c, id) in new {
            match id {
                Some(id) => ids.push(*id),
                None => return Err(added_refused(&format!("поле {} без номера", c.item))),
            }
        }
        let cols: Vec<&super::dlist::CharColumn> = new.iter().map(|(c, _)| c).collect();
        parts.uc =
            super::characteristic::unprefixed(&super::characteristic::uc_items_with(&cols, &ids));
        let ex = match exs.execution(app) {
            Ok(ex) => ex,
            Err(e) => return Err(text(500, e.into_bytes())),
        };
        let request = String::from_utf8_lossy(body);
        let mut tables: Vec<i32> = cols.iter().map(|c| c.table).collect();
        tables.dedup();
        for table in tables {
            let Some(l) = o.lists.iter().find(|l| l.table == table) else {
                continue;
            };
            let current = super::call::current_row(&request, table);
            match super::rows::standard_settings_dsfd(
                app,
                ex,
                l,
                &req.fid,
                current.as_ref().map(|(t, k)| (t.as_str(), k.as_str())),
                &o.form,
                &o.spec_items,
            ) {
                Ok(d) => parts.dsfd.push_str(&d),
                Err(e) => return Err(added_refused(&format!("{e:?}"))),
            }
        }
        Ok(parts)
    }

    fn with_added_elements(
        &self,
        id: &str,
        custom: &super::customize::Customization,
        body: &str,
    ) -> Result<String, String> {
        if custom.added.is_empty() {
            return Ok(body.to_string());
        }
        let Some(o) = self
            .forms
            .iter()
            .rev()
            .find(|o| o.form_id.eq_ignore_ascii_case(id))
        else {
            return Ok(body.to_string());
        };
        let cols: Vec<&super::dlist::CharColumn> = o
            .lists
            .iter()
            .flat_map(|l| l.chars.iter())
            .filter(|c| c.via.is_some() && custom.added.iter().any(|a| a.name == c.item))
            .collect();
        if cols.is_empty() {
            return Ok(body.to_string());
        }
        let text = body.trim_start_matches('\u{feff}');
        let lead = body.len() - text.len();
        let doc = xml_tree::parse(text).map_err(|e| format!("the items of the form: {e}"))?;
        let mut next = doc
            .descendants()
            .filter_map(|n| n.attribute("id").and_then(|i| i.parse::<i64>().ok()))
            .max()
            .unwrap_or(0)
            + 1;
        let mut inserts: Vec<(usize, String)> = Vec::new();
        for c in cols {
            let table = doc
                .descendants()
                .find(|n| {
                    n.tag_name().name() == "table"
                        && n.attribute("name") == Some(c.table_name.as_str())
                })
                .ok_or_else(|| format!("the table {} of the field {}", c.table_name, c.item))?;
            let at = table
                .children()
                .rfind(|k| matches!(k.tag_name().name(), "field" | "group"))
                .map_or_else(
                    || {
                        let start = table.range().start;
                        text[start..].find('>').map_or(start, |e| start + e + 1)
                    },
                    |k| k.range().end,
                );
            inserts.push((at, super::characteristic::element(c, next)));
            next += 3;
        }
        let mut out = text.to_string();
        inserts.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        for (at, x) in inserts {
            out.insert_str(at, &x);
        }
        Ok(format!("{}{out}", &body[..lead]))
    }

    fn with_added_columns(
        &self,
        id: &str,
        custom: Option<&super::customize::Customization>,
        elements: &str,
        hidden: &std::collections::BTreeSet<String>,
        layout: String,
    ) -> String {
        let Some(c) = custom.filter(|c| !c.added.is_empty()) else {
            return layout;
        };
        let Some(o) = self
            .forms
            .iter()
            .rev()
            .find(|o| o.form_id.eq_ignore_ascii_case(id))
        else {
            return layout;
        };
        let cols: Vec<super::dlist::CharColumn> = o
            .lists
            .iter()
            .flat_map(|l| l.chars.iter())
            .filter(|ch| c.added.iter().any(|a| a.name == ch.item))
            .cloned()
            .collect();
        if cols.is_empty() {
            return layout;
        }
        let widths: Vec<(String, String)> =
            match xml_tree::parse(elements.trim_start_matches('\u{feff}')) {
                Ok(doc) => {
                    let mut tables: Vec<&str> =
                        cols.iter().map(|c| c.table_name.as_str()).collect();
                    tables.sort_unstable();
                    tables.dedup();
                    tables
                        .into_iter()
                        .filter_map(|name| {
                            let t = doc.descendants().find(|n| {
                                n.tag_name().name() == "table" && n.attribute("name") == Some(name)
                            })?;
                            let extra = cols
                                .iter()
                                .filter(|c| c.table_name == name && c.via.is_none())
                                .count();
                            Some((name.to_string(), super::hippo::list_width(t, hidden, extra)))
                        })
                        .collect()
                }
                Err(_) => Vec::new(),
            };
        super::characteristic::with_columns(&layout, &cols, &c.order, &widths).unwrap_or(layout)
    }

    fn settings_form_and_list(
        &self,
        list_fid: &str,
    ) -> Result<(&super::query::Opened, &super::rows::ListRef), QueryError> {
        let form = self
            .forms
            .iter()
            .find(|f| f.fid.eq_ignore_ascii_case(list_fid))
            .ok_or_else(|| {
                QueryError::Unobserved("the settings of a list of no opened form".into())
            })?;
        match form.lists.as_slice() {
            [l] => Ok((form, l)),
            _ => Err(QueryError::Unobserved(format!(
                "the settings of a list of the form {} with {} lists",
                form.form_id,
                form.lists.len()
            ))),
        }
    }

    fn settings_list(&self, list_fid: &str) -> Result<&super::rows::ListRef, QueryError> {
        self.settings_form_and_list(list_fid).map(|(_, l)| l)
    }

    fn open_list_settings(
        &mut self,
        cfg: &Configuration,
        body: &[u8],
        seq: u64,
    ) -> Result<String, QueryError> {
        let list_fid = super::dcs::source_form(body)?;
        let l = self.settings_list(&list_fid)?;
        if l.restricted {
            return Err(QueryError::Unobserved(RESTRICTED.into()));
        }
        let main = settings_table(cfg, l)?;
        let t = super::dlist::main_table(cfg, &main)?;
        let (answer, opened) = super::dcs::open_settings(cfg, &t, body, seq, &self.tokens)?;
        self.settings_forms.push(opened);
        Ok(answer)
    }

    fn composer_request(
        &self,
        app: &Application,
        exs: &mut dyn ExecSource,
        cmd: &str,
        body: &[u8],
    ) -> Result<String, QueryError> {
        let cfg: &Configuration = &app.model().config;
        let v85 = super::session::window_interface(cfg) == "Версия8_5";
        if let Some(ext) = extract_xml_tag_text(body, "reportObjectType").and_then(|uuid| {
            self.ext_md
                .read()
                .ok()
                .and_then(|reg| reg.lookup_by_report_uuid(&uuid))
        }) {
            if cmd == "getAppearanceRestriction" {
                return Ok(super::dcs::appearance_restriction(false, v85));
            }
            if cmd != "getChildFields" && cmd != "getFieldInfo" {
                return Err(QueryError::Unobserved(format!("dcs?cmd={cmd} of a report")));
            }
            let schema = ext.main_dcs_xml.as_deref().ok_or_else(|| {
                QueryError::Unobserved(format!(
                    "dcs?cmd={cmd} of the external report {} without a main schema",
                    ext.name
                ))
            })?;
            if cmd == "getFieldInfo" {
                return super::report_fields::field_info(body, schema);
            }
            return super::report_fields::child_fields(&ext.overlay_cfg, body, schema);
        }
        if let Some(report) = super::report_fields::report_of(cfg, body) {
            if cmd == "getAppearanceRestriction" {
                return Ok(super::dcs::appearance_restriction(false, v85));
            }
            if cmd != "getChildFields" && cmd != "getFieldInfo" {
                return Err(QueryError::Unobserved(format!("dcs?cmd={cmd} of a report")));
            }
            let schema = super::report_cd::schema_xml(app, &report.name)?.ok_or_else(|| {
                QueryError::Unobserved(format!(
                    "dcs?cmd={cmd} of the report {} without a main schema",
                    report.name
                ))
            })?;
            if cmd == "getFieldInfo" {
                return super::report_fields::field_info(body, &schema);
            }
            return super::report_fields::child_fields(cfg, body, &schema);
        }
        if cmd == "getAppearanceRestriction" {
            let is_dyn_list = super::dcs::ul_form(body).is_ok();
            return Ok(super::dcs::appearance_restriction(is_dyn_list, v85));
        }
        if cmd == "getFieldInfo" {
            return Err(QueryError::Unobserved(
                "dcs?cmd=getFieldInfo of a list".into(),
            ));
        }
        let list_fid = super::dcs::ul_form(body)?;
        if !matches!(cmd, "getChildFields" | "getInitialInfo")
            && !self
                .settings_forms
                .iter()
                .any(|f| f.list_fid.eq_ignore_ascii_case(&list_fid))
        {
            return Err(QueryError::Unobserved(format!(
                "dcs?cmd={cmd} of a list without its settings form"
            )));
        }
        if cmd == "getInitialInfo"
            && let Some(text) = self.tableless_list_query(cfg, &list_fid, body)
        {
            return super::dcs::initial_info_for_list(cfg, app, exs, text.as_deref(), body);
        }
        let named = (cmd == "getInitialInfo")
            .then(|| {
                let form = self
                    .forms
                    .iter()
                    .find(|f| f.fid.eq_ignore_ascii_case(&list_fid))?;
                let data = extract_xml_tag_text(body, "data")?;
                let attr = super::list_call::list_of_source(form, &data)?;
                let l = form.lists.iter().find(|l| l.attr == attr)?;
                Some((form, l))
            })
            .flatten();
        let (opened, l) = match named {
            Some(n) => n,
            None => self.settings_form_and_list(&list_fid)?,
        };
        if cmd == "getInitialInfo" {
            let query_text = self.list_query_text(cfg, app, exs, opened, l);
            return super::dcs::initial_info_for_list(cfg, app, exs, query_text.as_deref(), body);
        }
        if l.restricted {
            return Err(QueryError::Unobserved(RESTRICTED.into()));
        }
        let main = settings_table(cfg, l)?;
        let mut t = super::dlist::main_table(cfg, &main)?;
        let fields = super::dcs::child_fields(cfg, body, &t)?;
        let ex = exs
            .execution(app)
            .map_err(|e| QueryError::Unobserved(format!("dcs?cmd={cmd}: {e}")))?;
        t.closed = super::closed_columns::of_object(ex, t.object);
        super::dcs::with_access(ex, body, &t, fields)
    }

    fn tableless_list_query(
        &self,
        cfg: &Configuration,
        list_fid: &str,
        body: &[u8],
    ) -> Option<Option<String>> {
        let form = self
            .forms
            .iter()
            .find(|f| f.fid.eq_ignore_ascii_case(list_fid))?;
        if !form.lists.is_empty() {
            return None;
        }
        let data: String = extract_xml_tag_text(body, "data")?
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let id = brace::Guid::parse(form.form_id.rsplit(':').next()?)?;
        let xml = super::descr::form_xml_text(cfg, id)?;
        let doc = xml_tree::parse(xml.trim_start_matches('\u{feff}')).ok()?;
        let name = doc
            .descendants()
            .filter(|n| n.tag_name().name() == "Attribute")
            .filter(|n| {
                n.children().any(|t| {
                    t.tag_name().name() == "Type"
                        && t.children()
                            .any(|x| x.text().is_some_and(|x| x.trim() == "cfg:DynamicList"))
                })
            })
            .filter_map(|n| n.attribute("name"))
            .find(|name| {
                let opening =
                    super::session::uuid_of(format!("dl-source:{}:{name}", form.fid).as_bytes());
                let ours: String = super::dlist::source_data(&form.fid, &opening)
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                ours == data
            })?;
        Some(super::dlist::list_attr(&xml, name).query_text)
    }

    fn list_query_text(
        &self,
        cfg: &Configuration,
        app: &Application,
        exs: &mut dyn ExecSource,
        opened: &super::query::Opened,
        l: &super::rows::ListRef,
    ) -> Option<String> {
        let mut text = if let Some(m) = &l.manual {
            super::descr::form_xml_text(cfg, m.form)
                .and_then(|xml| super::dlist::list_attr(&xml, &m.attr).query_text)
        } else {
            l.own_query.clone()
        };
        if let Some(list_val) = opened.form.form.property(&l.attr)
            && let Ok(ex) = exs.execution(app)
        {
            let is_manual = matches!(
                ex.get_member(&list_val, "ПроизвольныйЗапрос"),
                Ok(bsl_vm::Value::Bool(true))
            );
            if (is_manual || l.manual.is_some() || l.own_query.is_some())
                && let Ok(bsl_vm::Value::String(s)) = ex.get_member(&list_val, "ТекстЗапроса")
            {
                let runtime = s.to_string_lossy();
                if !runtime.trim().is_empty() {
                    text = Some(runtime);
                }
            }
        }
        text
    }

    pub fn clear(&mut self) {
        self.forms.clear();
        self.opened_ext.clear();
        self.settings_forms.clear();
        self.messages.clear();
        self.layout_options.clear();
        self.call_fop.clear();
        self.added_layout.clear();
        self.refused_data.clear();
        self.properties.clear();
    }
}

fn extract_query_key(body: &[u8]) -> Option<String> {
    extract_xml_tag_text(body, "key")
}

fn extract_xml_tag_text(body: &[u8], tag: &str) -> Option<String> {
    let text = std::str::from_utf8(body).ok()?;
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}')).ok()?;
    doc.descendants()
        .find(|n| n.tag_name().name() == tag)
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn replace_query_key(body: &[u8], orig: &str, replacement: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(body);
    let mut esc_orig = String::new();
    super::xml::escape(orig, &mut esc_orig);
    let mut esc_repl = String::new();
    super::xml::escape(replacement, &mut esc_repl);
    text.replacen(
        &format!("<key>{esc_orig}</key>"),
        &format!("<key>{esc_repl}</key>"),
        1,
    )
    .into_bytes()
}

pub(crate) const RESTRICTED: &str = "the available fields of a list with restrictions of the use of its fields (УстановитьОграниченияИспользованияВ…)";
