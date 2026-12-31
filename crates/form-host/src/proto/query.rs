use appobj::Application;
use appobj::model::ObjKind;
use bsl_vm::{Arg, Exception, Execution, Value};
use md_model::{Configuration, MdKind, MdObject, SubKind};
use platform_catalog::messages::Lang;

use super::descr::{
    DYNAMIC_LIST, Descr, DescrError, FieldKind, STANDARD_PERIOD, VALUE_LIST, descr_of,
    form_xml_text,
};
use super::session::{form_module_id, token, uuid_of};
use super::xml::{end, escape, leaf, open};
use crate::data::{FormColl, FormRow};
use crate::open::{FormSpec, OpenOutcome, OpenParams, ServerForm, open_on_server};

const COMMAND_CLASS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";

#[allow(dead_code, reason = "the calls of slice A5 read the opened forms")]
#[derive(Default, Clone, Debug)]
pub(crate) struct SetLines {
    pub(crate) path: String,
    pub(crate) first: Option<String>,
    pub(crate) last: Option<i64>,
    pub(crate) ids: Vec<i64>,
}

#[derive(Clone, Debug)]
pub(crate) struct SetRows {
    pub(crate) path: String,
    pub(crate) ids: Vec<i64>,
    pub(crate) last: i64,
    pub(crate) lines: i64,
}

impl SetRows {
    pub(crate) fn opened(path: &str, count: usize) -> SetRows {
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        SetRows {
            path: path.to_string(),
            ids: (0..count).collect(),
            last: count - 1,
            lines: 0,
        }
    }

    pub(crate) fn resized(&mut self, count: usize) -> (String, u64) {
        let was = self.ids.len();
        let mut ops = String::new();
        if count < was {
            for k in (count..was).rev() {
                ops.push_str(&format!("<uo:remove index=\"{count}\"/>"));
                self.lines -= i64::try_from(k + 1).unwrap_or(0);
            }
            self.ids.truncate(count);
            return (ops, (was - count) as u64);
        }
        let first = self.last + 1;
        for _ in was..count {
            self.last += 1;
            self.ids.push(self.last);
        }
        match count - was {
            0 => {}
            1 => ops = format!("<uo:add index=\"{was}\" id=\"{first}\"/>"),
            _ => {
                ops = format!(
                    "<uo:addRange index1=\"{was}\" index2=\"{}\" startId=\"{first}\"/>",
                    count - 1
                );
            }
        }
        (ops, (count - was) as u64)
    }

    pub(crate) fn rebuilt(path: &str, last: i64, count: usize) -> (SetRows, String, u64) {
        let mut set = SetRows {
            last,
            ..SetRows::opened(path, 0)
        };
        let (added, _) = set.resized(count);
        let n = 1 + u64::from(!added.is_empty());
        (set, format!("<uo:clear/>{added}"), n)
    }
}

#[derive(Default)]
pub(crate) struct SetsKept {
    pub(crate) lines: std::cell::RefCell<Vec<SetLines>>,
    pub(crate) rows: std::cell::RefCell<Vec<SetRows>>,
}

pub(crate) struct Opened {
    pub(crate) fid: String,
    pub(crate) form_id: String,
    pub(crate) form: ServerForm,
    pub(crate) descr: super::descr::LiveDescr,
    pub(crate) lists: Vec<super::rows::ListRef>,
    pub(crate) counters: super::call::Counters,
    pub(crate) writes: std::cell::Cell<u64>,
    pub(crate) added_lines: SetsKept,
    pub(crate) spec_items: Vec<form_model::Item>,
    pub(crate) created_base: Option<i32>,
    pub(crate) main: Option<String>,
    pub(crate) constants: bool,
    pub(crate) owner: Option<brace::Guid>,
    pub(crate) source: Vec<u8>,
    pub(crate) dd: std::cell::RefCell<String>,
    pub(crate) opening_ce: Option<i32>,
    pub(crate) methods: (Vec<String>, Vec<String>),
    pub(crate) properties: Vec<Property>,
    pub(crate) settings_key: Option<String>,
    pub(crate) rights: super::rights::FormRights,
}

#[derive(Clone)]
pub(crate) struct OpenListEntry {
    pub(crate) name: String,
    pub(crate) open_filter: Vec<(String, String, String)>,
    pub(crate) chars: Vec<super::dlist::CharColumn>,
    pub(crate) loaded: Option<super::dlist::LoadedVariant>,
    pub(crate) initial_order: Vec<(String, bool)>,
    pub(crate) from_pool: bool,
    pub(crate) wire: ListWire,
}

#[derive(Clone, Default)]
pub(crate) struct ListWire {
    pub(crate) version: u32,
    pub(crate) known: Vec<(String, u32)>,
    pub(crate) source: Option<String>,
    pub(crate) sources: u32,
    pub(crate) pending: Option<String>,
}

#[derive(Clone)]
pub(crate) struct OpenListContext {
    pub(crate) desc: form_model::FormDesc,
    pub(crate) form_text: String,
    pub(crate) form_guid: brace::Guid,
    pub(crate) generated: bool,
    pub(crate) lists: Vec<OpenListEntry>,
}

type OpenListKey = (String, usize);

static OPEN_LIST_CONTEXTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<OpenListKey, OpenListContext>>,
> = std::sync::OnceLock::new();

fn open_list_map()
-> &'static std::sync::Mutex<std::collections::HashMap<OpenListKey, OpenListContext>> {
    OPEN_LIST_CONTEXTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn open_list_key(fid: &str, form: &ServerForm) -> OpenListKey {
    (fid.to_string(), std::rc::Rc::as_ptr(&form.form) as usize)
}

pub(crate) fn open_list_context(o: &Opened) -> Option<OpenListContext> {
    open_list_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&open_list_key(&o.fid, &o.form))
        .cloned()
}

pub(crate) fn with_list_wire<R>(
    o: &Opened,
    name: &str,
    f: impl FnOnce(&mut ListWire) -> R,
) -> Option<R> {
    open_list_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(&open_list_key(&o.fid, &o.form))?
        .lists
        .iter_mut()
        .find(|e| e.name.eq_ignore_ascii_case(name))
        .map(|e| f(&mut e.wire))
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Some(map) = OPEN_LIST_CONTEXTS.get() {
            map.lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&open_list_key(&self.fid, &self.form));
        }
    }
}

impl Opened {
    pub(crate) fn described(&self, cfg: &Configuration) -> String {
        common_of_role(cfg, &self.form_id).unwrap_or_else(|| self.form_id.clone())
    }

    pub(crate) fn declares(&self, name: &str, with_context: bool) -> bool {
        let list = if with_context {
            &self.methods.0
        } else {
            &self.methods.1
        };
        let name = name.to_lowercase();
        list.iter().any(|m| m.to_lowercase() == name)
    }
}

#[derive(Debug)]
pub enum QueryError {
    Request(String),
    Unobserved(String),
    Code(String),
    Rows(String),
    Raised(String),
    Cancelled,
}

impl QueryError {
    pub(crate) fn told(&self) -> String {
        match self {
            Self::Request(t) | Self::Unobserved(t) | Self::Code(t) | Self::Rows(t) => t.clone(),
            Self::Cancelled => "Отказ".to_string(),
            Self::Raised(answer) => {
                let Ok(doc) = xml_tree::parse(answer.trim_start_matches('\u{feff}')) else {
                    return answer.clone();
                };
                let mut lines: Vec<&str> = Vec::new();
                for text in doc
                    .descendants()
                    .filter(|n| n.tag_name().name() == "descr")
                    .filter_map(|n| n.text())
                    .flat_map(str::lines)
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                {
                    if !lines.contains(&text) {
                        lines.push(text);
                    }
                }
                lines.join("\n")
            }
        }
    }
}

struct Request {
    key: String,
    params: Vec<(String, Param)>,
}

pub(super) enum Param {
    Text {
        ty: String,
        text: String,
    },
    Structure(Vec<(String, Param)>),
    Array(Vec<Param>),
    List(String),
    Picture(String),
    DcsSettings(String),
    DcsUserSettings(String),
    Xml {
        ty: String,
        xml: String,
    },
    RecordKey {
        register: String,
        fields: Vec<(String, Param)>,
        accumulation: bool,
        xsi: String,
        raw: String,
    },
}

impl Param {
    fn xml_type(&self) -> Option<&str> {
        match self {
            Param::Xml { ty, .. } => Some(ty),
            Param::Array(list) => list.iter().find_map(Param::xml_type),
            Param::Structure(props) => props.iter().find_map(|(_, p)| p.xml_type()),
            _ => None,
        }
    }
}

fn storage_params(params: &[(String, Param)]) -> Vec<super::sysform_storage::Param<'_>> {
    params
        .iter()
        .map(|(name, p)| match p {
            Param::Text { ty, text } => super::sysform_storage::Param {
                name,
                nil: ty.is_empty() && text.is_empty(),
                text: if ty == "xs:string" { text } else { "" },
            },
            _ => super::sysform_storage::Param {
                name,
                nil: false,
                text: "",
            },
        })
        .collect()
}

const PARAM_DEPTH: usize = 16;

fn xml_with_ns(v: roxmltree::Node) -> String {
    let src = v.document().input_text();
    let fragment = &src[v.range()];
    let Some(name_end) = fragment.find(|c: char| c.is_whitespace() || c == '>' || c == '/') else {
        return fragment.to_string();
    };
    let head_end = fragment.find('>').unwrap_or(0);
    let head = &fragment[..head_end];
    let mut decls = String::new();
    for ns in v.namespaces() {
        let attr = match ns.name() {
            Some(p) => format!(" xmlns:{p}=\"{}\"", ns.uri()),
            None => format!(" xmlns=\"{}\"", ns.uri()),
        };
        if !head.contains(attr.trim_start()) {
            decls.push_str(&attr);
        }
    }
    format!("{}{decls}{}", &fragment[..name_end], &fragment[name_end..])
}

fn read_by_text(ty: &str) -> bool {
    match ty.split_once(':') {
        None | Some(("xs" | "cfg", _)) => true,
        Some(("v8", local)) => {
            matches!(local, "Null" | "UUID" | "DataChangeType" | "ValueStorage")
        }
        Some(("ent", local)) => local == "FoldersAndItemsUse",
        Some(_) => false,
    }
}

fn refuse_unread_filter(params: &[(String, Param)], of: &str) -> Result<(), QueryError> {
    let refuse = |name: &str, ty: &str| {
        Err(QueryError::Unobserved(format!(
            "the parameter {name} of the type {ty} of a form with {of}"
        )))
    };
    match params.iter().find(|(n, _)| n == "Отбор" || n == "Filter") {
        Some((n, Param::Xml { ty, .. })) => refuse(n, ty),
        Some((n, Param::Structure(props))) => match props
            .iter()
            .find_map(|(k, p)| p.xml_type().map(|ty| (k, ty)))
        {
            Some((k, ty)) => refuse(&format!("{n}.{k}"), ty),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

fn read_param(v: roxmltree::Node, depth: usize) -> Result<Param, QueryError> {
    let ty = v
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .unwrap_or("")
        .to_string();
    if let Some((prefix, local)) = ty.split_once(':')
        && v.lookup_namespace_uri(Some(prefix))
            == Some("http://v8.1c.ru/8.1/data-composition-system/settings")
    {
        match local {
            "Settings" => return Ok(Param::DcsSettings(xml_with_ns(v))),
            "UserSettings" => return Ok(Param::DcsUserSettings(xml_with_ns(v))),
            _ => {}
        }
    }
    if matches!(ty.as_str(), "v8:ValueListType" | "v8:Map") {
        return Ok(Param::List(
            v.document().input_text()[v.range()].to_string(),
        ));
    }
    if let Some((prefix, "Picture")) = ty.split_once(':')
        && v.lookup_namespace_uri(Some(prefix)) == Some("http://v8.1c.ru/8.1/data/ui")
    {
        let name = v
            .attribute("ref")
            .and_then(|r| r.strip_prefix("{http://v8.1c.ru/8.1/data/ui}"))
            .filter(|_| v.attribute("t") == Some("false") && v.attributes().count() == 3)
            .filter(|n| !n.is_empty());
        return Ok(match name {
            Some(n) => Param::Picture(n.to_string()),
            None => Param::Xml {
                xml: xml_with_ns(v),
                ty,
            },
        });
    }
    let record_key = ty
        .strip_prefix("cfg:InformationRegisterRecordKey.")
        .map(|r| (r, false))
        .or_else(|| {
            ty.strip_prefix("cfg:AccumulationRegisterRecordKey.")
                .or_else(|| ty.strip_prefix("cfg:AccountingRegisterRecordKey."))
                .map(|r| (r, true))
        });
    if let Some((register, accumulation)) = record_key {
        let raw = match (v.first_element_child(), v.last_element_child()) {
            (Some(a), Some(b)) => {
                v.document().input_text()[a.range().start..b.range().end].to_string()
            }
            _ => String::new(),
        };
        return Ok(Param::RecordKey {
            register: register.to_string(),
            accumulation,
            xsi: ty.clone(),
            raw,
            fields: v
                .children()
                .filter(|n| n.is_element())
                .map(|n| {
                    (
                        n.tag_name().name().to_string(),
                        Param::Text {
                            ty: n
                                .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                                .unwrap_or("")
                                .to_string(),
                            text: n.text().unwrap_or("").to_string(),
                        },
                    )
                })
                .collect(),
        });
    }
    if ty == "v8:Array" {
        if depth >= PARAM_DEPTH {
            return Err(QueryError::Unobserved(format!(
                "an array parameter deeper than {PARAM_DEPTH}"
            )));
        }
        let mut items = Vec::new();
        for value in v.children().filter(|n| n.tag_name().name() == "Value") {
            items.push(read_param(value, depth + 1)?);
        }
        return Ok(Param::Array(items));
    }
    if ty != "v8:Structure" {
        if !read_by_text(&ty) {
            return Ok(Param::Xml {
                xml: xml_with_ns(v),
                ty,
            });
        }
        return Ok(Param::Text {
            ty,
            text: v.text().unwrap_or("").to_string(),
        });
    }
    if depth >= PARAM_DEPTH {
        return Err(QueryError::Unobserved(format!(
            "a structure parameter deeper than {PARAM_DEPTH}"
        )));
    }
    let mut props = Vec::new();
    for p in v.children().filter(|n| n.tag_name().name() == "Property") {
        let name = p.attribute("name").unwrap_or("").to_string();
        let Some(value) = p.children().find(|n| n.tag_name().name() == "Value") else {
            return Err(QueryError::Unobserved(format!(
                "the property {name} of a structure parameter without a value"
            )));
        };
        props.push((name, read_param(value, depth + 1)?));
    }
    Ok(Param::Structure(props))
}

fn read_request(cfg: &Configuration, body: &[u8]) -> Result<Request, QueryError> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let root = doc.root_element();
    let mut params = Vec::new();
    let key = match root
        .children()
        .find(|n| matches!(n.tag_name().name(), "key" | "id"))
        .and_then(|n| n.text())
    {
        Some(k) => k.to_string(),
        None => {
            let url = root
                .children()
                .find(|n| n.tag_name().name() == "url")
                .and_then(|n| n.text())
                .ok_or_else(|| QueryError::Request("no key".into()))?;
            let (key, key_param) = url_form(cfg, url)?;
            params.extend(key_param);
            key
        }
    };
    if let Some(prms) = root.children().find(|n| n.tag_name().name() == "prms") {
        for p in prms.children().filter(|n| n.tag_name().name() == "prm") {
            let name = p
                .children()
                .find(|n| n.tag_name().name() == "name")
                .and_then(|n| n.text())
                .unwrap_or("")
                .to_string();
            let Some(val) = p.children().find(|n| n.tag_name().name() == "val") else {
                params.push((
                    name,
                    Param::Text {
                        ty: String::new(),
                        text: String::new(),
                    },
                ));
                continue;
            };
            params.push((name, typed_record_key(cfg, read_param(val, 0)?)?));
        }
    }
    Ok(Request { key, params })
}

pub(crate) struct GroupLink {
    pub(crate) body: Vec<u8>,
    pub(crate) not_made: Option<String>,
}

pub(crate) fn link_of_group(
    cfg: &Configuration,
    ex: &mut Execution,
    body: &[u8],
) -> Option<GroupLink> {
    let text = std::str::from_utf8(body).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    if !text.contains("e1cib/data/") {
        return None;
    }
    let doc = xml_tree::parse(text).ok()?;
    let root = doc.root_element();
    let child = |name: &str| root.children().find(|n| n.tag_name().name() == name);
    if child("key")
        .or_else(|| child("id"))
        .is_some_and(|n| n.text().is_some())
    {
        return None;
    }
    let link = child("url")?;
    let (key, param) = url_form(cfg, link.text()?).ok()?;
    let (_, Param::Text { ty, text: uuid }) = param? else {
        return None;
    };
    let mut parts = key.split('.');
    let kind = ObjKind::from_word(parts.next()?)?;
    let name = parts.next()?;
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind.md_kind() && o.name == name)?;
    if !super::hierarchy::has_groups(o) {
        return None;
    }
    let group = ex.privileged(|ex| {
        let r = param_value(ex, &ty, &uuid).ok()?;
        ex.get_member(&r, "ЭтоГруппа").ok()
    });
    if !matches!(group, Some(Value::Bool(true))) {
        return None;
    }
    let own = ["DefaultFolderForm", "AuxiliaryFolderForm"]
        .iter()
        .any(|p| !matches!(form_ref(cfg, o, o.prop(p)), FormRef::Empty));
    let not_made = if own {
        None
    } else {
        super::generated::refusal(cfg, o, super::generated::GenKind::Folder)
    };
    let id = format!("<id>urn:form:md:{FOLDER_KIND}:{}</id>", o.id);
    let mut key = String::from(
        "<prm><name>Ключ</name><val xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"",
    );
    escape(&ty, &mut key);
    key.push_str(&format!("\">{uuid}</val></prm>"));
    let prms = child("prms");
    for p in prms
        .iter()
        .flat_map(|p| p.children())
        .filter(|p| p.is_element())
    {
        let name = p
            .children()
            .find(|n| n.tag_name().name() == "name")
            .and_then(|n| n.text());
        if !matches!(name, Some("Ключ" | "Key")) {
            key.push_str(&text[p.range()]);
        }
    }
    let key = format!("<prms>{key}</prms>");
    let mut places = match prms {
        Some(prms) => vec![(link.range(), id), (prms.range(), key)],
        None => vec![(link.range(), id + &key)],
    };
    places.sort_by_key(|(at, _)| at.start);
    let mut out = String::with_capacity(text.len() + 512);
    let mut from = 0;
    for (at, new) in places {
        out.push_str(&text[from..at.start]);
        out.push_str(&new);
        from = at.end;
    }
    out.push_str(&text[from..]);
    Some(GroupLink {
        body: out.into_bytes(),
        not_made,
    })
}

pub(crate) struct Asked {
    pub(crate) key: String,
    pub(crate) shown: String,
    pub(crate) by_id: bool,
    pub(crate) params: Vec<(String, Option<String>)>,
    values: Vec<Param>,
    named: String,
    head: String,
    rest: String,
    tail: String,
}

impl Asked {
    pub(crate) fn elements(&self) -> String {
        self.params
            .iter()
            .filter_map(|(_, raw)| raw.as_deref())
            .collect()
    }
}

pub(crate) fn asked(cfg: &Configuration, body: &[u8]) -> Result<Option<Asked>, QueryError> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let root = doc.root_element();
    let by = |name: &str| root.children().find(|n| n.tag_name().name() == name);
    let Some(node) = by("key").or_else(|| by("id")).or_else(|| by("url")) else {
        return Ok(None);
    };
    let shown = node.text().unwrap_or("").to_string();
    if shown.starts_with("sysForm:") || shown.is_empty() {
        return Ok(None);
    }
    let Ok(Request { key, params }) = read_request(cfg, body) else {
        return Ok(None);
    };
    let raw: Vec<String> = by("prms")
        .map(|p| {
            p.children()
                .filter(|n| n.tag_name().name() == "prm")
                .map(|n| text[n.range()].to_string())
                .collect()
        })
        .unwrap_or_default();
    let given = params.len().saturating_sub(raw.len());
    let (names, values): (Vec<String>, Vec<Param>) = params.into_iter().unzip();
    let params = names
        .into_iter()
        .enumerate()
        .map(|(i, n)| (n, i.checked_sub(given).and_then(|i| raw.get(i).cloned())))
        .collect();
    let elements: Vec<_> = root.children().filter(|n| n.is_element()).collect();
    let (Some(first), Some(last)) = (elements.first(), elements.last()) else {
        return Ok(None);
    };
    let rest = elements
        .iter()
        .filter(|n| !matches!(n.tag_name().name(), "key" | "id" | "url" | "prms"))
        .map(|n| &text[n.range()])
        .collect();
    Ok(Some(Asked {
        key,
        by_id: node.tag_name().name() == "id",
        params,
        values,
        named: text[node.range()].to_string(),
        head: text[root.range().start..first.range().start].to_string(),
        rest,
        tail: text[last.range().end..root.range().end].to_string(),
        shown,
    }))
}

pub(crate) fn asked_value(
    ex: &mut Execution,
    asked: &Asked,
    i: usize,
) -> Result<Value, QueryError> {
    asked
        .values
        .get(i)
        .map_or(Ok(Value::Undefined), |p| param(ex, p))
}

pub(crate) fn rewritten(asked: &Asked, form: Option<&str>, prms: &str) -> Vec<u8> {
    let named = match form {
        Some(f) => {
            let mut k = String::from("<key>");
            escape(f, &mut k);
            k.push_str("</key>");
            k
        }
        None => asked.named.clone(),
    };
    format!(
        "{}{named}<prms>{prms}</prms>{}{}",
        asked.head, asked.rest, asked.tail
    )
    .into_bytes()
}

pub(crate) fn opens(cfg: &Configuration, name: &str) -> bool {
    target(cfg, name).is_ok()
}

pub(crate) fn names_form(cfg: &Configuration, name: &str) -> bool {
    match target(cfg, name) {
        Ok(t) => t.generated.is_none() || super::form_choice::role_of(cfg, name).is_some(),
        Err(QueryError::Unobserved(_)) => true,
        Err(_) => false,
    }
}

pub(crate) fn unknown_form(shown: &str, by_id: bool) -> QueryError {
    ordinary_form_rejected(shown, by_id)
}

fn typed_record_key(cfg: &Configuration, p: Param) -> Result<Param, QueryError> {
    let Param::RecordKey {
        register,
        fields,
        accumulation,
        xsi,
        raw,
    } = p
    else {
        return Ok(p);
    };
    if accumulation {
        if !cfg.objects.iter().any(|o| {
            matches!(
                o.kind,
                MdKind::AccumulationRegister | MdKind::AccountingRegister
            ) && o.name == register
        }) {
            return Err(QueryError::Request(format!(
                "no accumulation or accounting register {register}"
            )));
        }
        let mut typed = Vec::new();
        for (name, p) in fields {
            let Param::Text { text, ty: own } = p else {
                continue;
            };
            match name.as_str() {
                "Recorder" if !own.is_empty() => {
                    typed.push(("Регистратор".to_string(), Param::Text { ty: own, text }));
                }
                "LineNumber" => typed.push((
                    "НомерСтроки".to_string(),
                    Param::Text {
                        ty: "xs:decimal".into(),
                        text,
                    },
                )),
                _ => {
                    return Err(QueryError::Unobserved(format!(
                        "the field {name} of a record key of the accumulation register {register}"
                    )));
                }
            }
        }
        return Ok(Param::RecordKey {
            register,
            fields: typed,
            accumulation,
            xsi,
            raw,
        });
    }
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::InformationRegister && o.name == register)
        .ok_or_else(|| QueryError::Request(format!("no information register {register}")))?;
    if matches!(o.prop("WriteMode"), Some(md_model::Value::Text(m)) if m != "Independent") {
        return Err(QueryError::Unobserved(format!(
            "a record key of the information register {register} written by a recorder"
        )));
    }
    let mut typed = Vec::new();
    for (name, p) in fields {
        let Param::Text { text, ty: own } = p else {
            continue;
        };
        if name == "Period" {
            typed.push((
                "Период".to_string(),
                Param::Text {
                    ty: "xs:dateTime".into(),
                    text,
                },
            ));
            continue;
        }
        let d = o
            .children
            .iter()
            .find(|c| c.tag == md_model::ChildTag::Dimension && c.name == name)
            .ok_or_else(|| {
                QueryError::Unobserved(format!(
                    "the field {name} of a record key of {register}, not a dimension"
                ))
            })?;
        let ty = match d.type_desc().map(|t| t.types.as_slice()) {
            Some([t]) if !t.set => t.name.to_string(),
            Some(_) if !own.is_empty() => own,
            _ => {
                return Err(QueryError::Unobserved(format!(
                    "the dimension {name} of a record key of {register} of several types without the type of its value"
                )));
            }
        };
        typed.push((name, Param::Text { ty, text }));
    }
    Ok(Param::RecordKey {
        register,
        fields: typed,
        accumulation,
        xsi,
        raw,
    })
}

pub(crate) fn record_key_param(
    ex: &mut Execution,
    cfg: &Configuration,
    n: roxmltree::Node,
) -> Result<Value, QueryError> {
    let p = typed_record_key(cfg, read_param(n, 0)?)?;
    param(ex, &p)
}

fn url_form(
    cfg: &Configuration,
    url: &str,
) -> Result<(String, Option<(String, Param)>), QueryError> {
    let refuse =
        || QueryError::Unobserved(format!("the navigation link {url} of logForm?cmd=query"));
    let object = |path: &str| -> Option<(ObjKind, &MdObject)> {
        let (word, name) = path.split_once('.')?;
        let kind = ObjKind::from_word(word)?;
        let o = cfg
            .objects
            .iter()
            .find(|o| o.kind == kind.md_kind() && o.name == name)?;
        Some((kind, o))
    };
    if let Some(path) = url.strip_prefix("e1cib/list/") {
        let (_, o) = object(path).ok_or_else(refuse)?;
        return Ok((format!("urn:form:md:{LIST_KIND}:{}", o.id), None));
    }
    if let Some(rest) = url.strip_prefix("e1cib/data/") {
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (kind, o) = object(path).ok_or_else(refuse)?;
        if o.kind == MdKind::InformationRegister {
            if !query.is_empty() {
                return Err(refuse());
            }
            return Ok((format!("urn:form:md:{RECORD_KIND}:{}", o.id), None));
        }
        let key = format!("{}.{}.ФормаОбъекта", kind.name(Lang::Ru), o.name);
        if query.is_empty() {
            return Ok((key, None));
        }
        let r = query
            .strip_prefix("ref=")
            .filter(|r| r.len() == 32 && r.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(refuse)?;
        let uuid = format!(
            "{}-{}-{}-{}-{}",
            &r[24..32],
            &r[20..24],
            &r[16..20],
            &r[0..4],
            &r[4..16]
        );
        let param = Param::Text {
            ty: format!("cfg:{}Ref.{}", kind.name(Lang::En), o.name),
            text: uuid,
        };
        return Ok((key, Some(("Ключ".to_string(), param))));
    }
    if let Some(path) = url.strip_prefix("e1cib/app/") {
        let parts: Vec<&str> = path.split('.').collect();
        return Ok(match parts.as_slice() {
            [w, _]
                if ObjKind::from_word(w).is_some_and(|k| {
                    matches!(
                        k.md_kind(),
                        MdKind::DataProcessor | MdKind::Report | MdKind::Constant
                    )
                }) =>
            {
                format!("{path}.Форма")
            }
            _ => path.to_string(),
        })
        .map(|k| (k, None));
    }
    Err(refuse())
}

struct Target<'a> {
    object: &'a MdObject,
    kind: Option<ObjKind>,
    form_id: brace::Guid,
    form_name: String,
    source: &'a [u8],
    summary: Option<&'a md_model::forms::Form>,
    default: Option<&'static str>,
    generated: Option<super::generated::GenKind>,
    owner: Option<Owner<'a>>,
}

#[derive(Clone, Copy)]
struct Owner<'a> {
    object: &'a MdObject,
    kind: ObjKind,
    role: &'static str,
    by_config: bool,
}

impl Owner<'_> {
    fn md(&self) -> u32 {
        match self.role {
            "ФормаНастроек" => 9,
            "ФормаВарианта" => 12,
            _ => 8,
        }
    }

    fn role_en(&self) -> &'static str {
        match self.role {
            "ФормаНастроек" => "SettingsForm",
            "ФормаВарианта" => "VariantForm",
            _ => "Form",
        }
    }
}

impl Target<'_> {
    fn common(&self) -> bool {
        self.kind.is_none() && self.object.kind != MdKind::FilterCriterion
    }

    fn storage(&self) -> bool {
        self.object.kind == MdKind::SettingsStorage
    }

    fn storage_role(&self) -> Option<(&'static str, &'static str)> {
        if !self.storage() {
            return None;
        }
        let is = |prop| {
            matches!(self.object.prop(prop), Some(md_model::Value::Ref(r))
                if r.id == Some(self.form_id) || r.name.ends_with(&format!(".{}", self.form_name)))
        };
        if is("DefaultSaveForm") {
            Some(("SaveForm", "ФормаСохранения"))
        } else if is("DefaultLoadForm") {
            Some(("LoadForm", "ФормаЗагрузки"))
        } else {
            None
        }
    }

    fn report_main(&self) -> bool {
        self.object.kind == MdKind::Report
            && self.default.is_none()
            && self.generated.is_none()
            && matches!(self.object.prop("DefaultForm"), Some(md_model::Value::Ref(r))
                if r.id == Some(self.form_id) || r.name.ends_with(&format!(".{}", self.form_name)))
    }
}

fn kind_words(kind: ObjKind) -> (&'static str, &'static str) {
    (kind.name(Lang::En), kind.name(Lang::Ru))
}

fn platform_key(cfg: &Configuration, key: &str) -> bool {
    super::sysform::is_spreadsheet_key(key)
        || super::sysform_period::is_period_key(key)
        || super::sysform_find::is_find_key(key)
        || super::sysform_storage::is_storage_key(cfg, key)
        || super::sysform_output::is_output_key(key)
        || super::sysform_lock::is_blocking_key(key)
        || super::sysform_lock::is_changed_key(key)
        || super::sysform_url::is_url_key(key)
        || super::sysform_scale::is_scale_key(key)
        || super::sysform_header::is_notifications_key(key)
        || super::sysform_header::is_history_key(key)
        || super::sysform_favorites::is_favorites_key(key)
        || super::sysform_favorites::is_add_list_key(key)
        || super::sysform_allfunc::is_all_functions_key(key)
        || super::sysform_history::is_history_key(key)
        || super::sysform_history_filter::is_filter_key(key)
        || super::sysform_history_filter::is_users_key(key)
}

fn home_choice(req: &Request) -> Result<Option<bool>, QueryError> {
    let mut choice = None;
    for (name, p) in &req.params {
        match (name.as_str(), p) {
            ("EnableChoice", Param::Text { ty, text }) if ty.ends_with("boolean") => {
                choice = Some(text == "true");
            }
            _ => {
                return Err(QueryError::Unobserved(format!(
                    "the parameter {name} of the form {}",
                    req.key
                )));
            }
        }
    }
    Ok(choice)
}

pub(crate) fn native_scope(cfg: &Configuration, body: &[u8]) -> Result<(), QueryError> {
    let mut req = read_request(cfg, body)?;
    if super::sysform_home::is_home_key(&req.key) {
        return home_choice(&req).and_then(|c| super::sysform_home::check(cfg, c).map(|_| ()));
    }
    if super::sysform_dcs_dialogs::is_dcs_dialog_key(&req.key) {
        return Ok(());
    }
    if super::sysform_spreadsheet85::is_spreadsheet85_key(&req.key) {
        if let Some((name, _)) = req
            .params
            .iter()
            .find(|(n, _)| !matches!(n.as_str(), "PurposeUseKey" | "КлючНазначенияИспользования"))
        {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {}",
                req.key
            )));
        }
        return Ok(());
    }
    if super::session::window_interface(cfg) != "Такси" && platform_key(cfg, &req.key) {
        return Err(QueryError::Unobserved(format!(
            "the platform form {} in the interface 8.5",
            req.key
        )));
    }
    if super::sysform::is_spreadsheet_key(&req.key) {
        if let Some((name, _)) = req
            .params
            .iter()
            .find(|(n, _)| !matches!(n.as_str(), "PurposeUseKey" | "КлючНазначенияИспользования"))
        {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {}",
                req.key
            )));
        }
        return Ok(());
    }
    if super::sysform_help::is_help_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_storage::is_storage_key(cfg, &req.key) {
        return super::sysform_storage::check(cfg, &req.key, &storage_params(&req.params));
    }
    if super::sysform_period::is_period_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_output::is_output_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_find::is_find_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_lock::is_blocking_key(&req.key) {
        if let Some((name, _)) = req.params.iter().find(|(n, _)| {
            !matches!(
                n.as_str(),
                "Title"
                    | "ErrorMessage"
                    | "FormPresentation"
                    | "FormURL"
                    | "UserMessage"
                    | "DetailInfo"
                    | "PurposeUseKey"
                    | "КлючНазначенияИспользования"
            )
        }) {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {}",
                req.key
            )));
        }
        return Ok(());
    }
    if super::sysform_url::is_url_key(&req.key) {
        return super::sysform_url::check(body);
    }
    if super::sysform_header::is_notifications_key(&req.key) {
        return super::sysform_header::check_notifications(body);
    }
    if super::sysform_header::is_history_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_favorites::is_favorites_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_favorites::is_add_list_key(&req.key) {
        return super::sysform_favorites::check_add_list(body);
    }
    if super::sysform_allfunc::is_all_functions_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_scale::is_scale_key(&req.key) {
        return if req.params.is_empty() {
            Ok(())
        } else {
            Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )))
        };
    }
    if super::sysform_history::is_history_key(&req.key) {
        history_object(cfg, &req.key)?;
        if let Some((name, _)) = req.params.iter().find(|(n, _)| n != "Данные") {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the history of the data"
            )));
        }
        return Ok(());
    }
    if super::sysform_history_filter::is_filter_key(&req.key) {
        if let Some((name, _)) = req.params.iter().find(|(n, _)| {
            !matches!(
                n.as_str(),
                "Data"
                    | "Данные"
                    | "Filter"
                    | "Отбор"
                    | "PurposeUseKey"
                    | "КлючНазначенияИспользования"
            )
        }) {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {}",
                req.key
            )));
        }
        return Ok(());
    }
    if super::sysform_history_filter::is_users_key(&req.key) {
        if let Some((name, _)) = req.params.iter().find(|(n, _)| {
            !matches!(
                n.as_str(),
                "Data"
                    | "Данные"
                    | "Users"
                    | "Пользователи"
                    | "PurposeUseKey"
                    | "КлючНазначенияИспользования"
            )
        }) {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {}",
                req.key
            )));
        }
        return Ok(());
    }
    if super::sysform_lock::is_changed_key(&req.key) {
        if let Some((name, _)) = req
            .params
            .iter()
            .find(|(n, _)| !matches!(n.as_str(), "PurposeUseKey" | "КлючНазначенияИспользования"))
        {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {}",
                req.key
            )));
        }
        return Ok(());
    }
    if super::sysform_storage::variants_form(cfg, &req.key).is_some() {
        if let Some((name, _)) = req.params.iter().find(|(n, _)| {
            !matches!(
                n.as_str(),
                "КлючОбъекта" | "КлючТекущихНастроек" | "СтандартныеНастройки"
            )
        }) {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {}",
                req.key
            )));
        }
        return Ok(());
    }
    req.key = by_name(cfg, &req.key)?;
    let parts: Vec<&str> = req.key.split('.').collect();
    if let [k, n, w @ ("ФормаНастроек" | "ФормаВарианта")] = parts.as_slice()
        && ObjKind::from_word(k).is_some_and(|k| k.md_kind() == MdKind::Report)
    {
        if target(cfg, &req.key)?.generated.is_none() {
            return super::sysform_report::opening_of(body, true).map(|_| ());
        }
        report_settings_form(cfg, n, w)?;
        return super::sysform_report::opening(body).map(|_| ());
    }
    let catalog = |word: &str, name: &str| {
        ObjKind::from_word(word).is_some_and(|k| {
            k.md_kind() == MdKind::Catalog
                && cfg
                    .objects
                    .iter()
                    .any(|o| o.kind == MdKind::Catalog && o.name == name)
        })
    };
    let seen = |n: &str| {
        matches!(
            n,
            "Ключ"
                | "Key"
                | "ЗначенияЗаполнения"
                | "FillingValues"
                | "ЗначениеКопирования"
                | "ЭтоГруппа"
                | "ДополнительныеПараметры"
                | "ПараметрыВыбора"
                | "ВыборГруппИЭлементов"
                | "ЗакрыватьПриЗакрытииВладельца"
                | "РазрешитьВыборКорня"
                | "РежимВыбора"
                | "ТекущаяСтрока"
                | "Отбор"
                | "Основание"
        )
    };
    let declared: Vec<String> = target(cfg, &req.key)
        .ok()
        .and_then(|t| t.summary)
        .map(|f| f.parameters.iter().map(|p| p.name.clone()).collect())
        .unwrap_or_default();
    let report = parts
        .first()
        .and_then(|w| ObjKind::from_word(w))
        .is_some_and(|k| k.md_kind() == MdKind::Report);
    let report_seen = |n: &str| {
        report
            && matches!(
                n,
                "КлючНазначенияИспользования"
                    | "PurposeUseKey"
                    | "СформироватьПриОткрытии"
                    | "GenerateOnOpen"
                    | "Вариант"
                    | "Variant"
                    | "КлючВарианта"
                    | "VariantKey"
                    | "ПредставлениеВарианта"
                    | "VariantPresentation"
                    | "ПользовательскиеНастройки"
                    | "UserSettings"
                    | "КлючПользовательскихНастроек"
                    | "UserSettingsKey"
                    | "ПредставлениеПользовательскихНастроек"
                    | "UserSettingsPresentation"
                    | "РежимОтображенияРезультата"
                    | "ResultViewMode"
            )
    };
    if let Some((name, _)) = req.params.iter().find(|(n, _)| {
        !seen(n)
            && !report_seen(n)
            && !declared.iter().any(|d| d == n)
            && STANDARD_UNSEEN.contains(&n.as_str())
    }) {
        return Err(QueryError::Unobserved(format!(
            "the parameter {name} of the form {}",
            req.key
        )));
    }
    match parts.as_slice() {
        [k, n, w]
            if catalog(k, n)
                && match default_prop(w) {
                    Some(("DefaultListForm" | "DefaultObjectForm", _, _)) => true,
                    Some(("DefaultFolderForm" | "DefaultFolderChoiceForm", _, _)) => cfg
                        .objects
                        .iter()
                        .any(|o| o.kind == MdKind::Catalog && o.name == *n && with_folders(o)),
                    _ => false,
                } =>
        {
            Ok(())
        }
        [k, n, w]
            if ObjKind::from_word(k)
                .is_some_and(|k| k.md_kind() == MdKind::ChartOfCharacteristicTypes)
                && cfg
                    .objects
                    .iter()
                    .any(|o| o.kind == MdKind::ChartOfCharacteristicTypes && o.name == *n)
                && matches!(
                    default_prop(w),
                    Some((
                        "DefaultChoiceForm"
                            | "DefaultListForm"
                            | "DefaultObjectForm"
                            | "DefaultFolderForm",
                        _,
                        _
                    ))
                ) =>
        {
            Ok(())
        }
        [k, n, w]
            if default_of(
                cfg,
                k,
                n,
                |p| matches!(default_prop(w), Some((d, _, _)) if d == p),
            ) =>
        {
            Ok(())
        }
        [k, n, "Форма" | "Form", f] if default_of(cfg, k, n, |p| own_default(cfg, k, n, p, f)) => {
            Ok(())
        }
        [w, n, "ФормаСписка" | "ListForm"]
            if (*w == CRITERION_WORD || *w == "FilterCriterion")
                && cfg
                    .objects
                    .iter()
                    .any(|o| o.kind == MdKind::FilterCriterion && o.name == *n) =>
        {
            Ok(())
        }
        [k, n, "Форма" | "Form"]
            if ObjKind::from_word(k).is_some_and(|k| k.md_kind() == MdKind::Constant)
                && cfg
                    .objects
                    .iter()
                    .any(|o| o.kind == MdKind::Constant && o.name == *n) =>
        {
            Ok(())
        }
        [k, n, "ФормаКонстант" | "ConstantsForm"]
            if ObjKind::from_word(k).is_some_and(|k| k.md_kind() == MdKind::Constant)
                && cfg
                    .objects
                    .iter()
                    .any(|o| o.kind == MdKind::Constant && o.name == *n) =>
        {
            Ok(())
        }
        ["ОбщаяФорма" | "CommonForm", n]
            if cfg
                .objects
                .iter()
                .any(|o| o.kind == MdKind::CommonForm && o.name == *n) =>
        {
            Ok(())
        }
        [k, n, "Форма" | "Form", f] if own_form(cfg, k, n, f) => Ok(()),
        ["ОбщаяФорма" | "CommonForm", n]
            if cfg
                .objects
                .iter()
                .any(|o| o.kind == MdKind::CommonForm && o.name == *n) =>
        {
            Ok(())
        }
        _ => Err(QueryError::Unobserved(format!(
            "the form {} (only the list and the object form of a catalog, the choice form of a chart of characteristic \
             types, the list, object and choice form of a document, the choice form of a catalog, an own form of a \
             catalog, a document, a report or a data processor, a common form)",
            req.key
        ))),
    }
}

fn report_settings_form(cfg: &Configuration, name: &str, role: &str) -> Result<(), QueryError> {
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Report && o.name == name)
        .ok_or_else(|| QueryError::Request(format!("no report {name}")))?;
    let g = super::generated::of_role(o, role).ok_or_else(|| {
        QueryError::Unobserved(format!("the own form {role} of the report {name}"))
    })?;
    if let Some(why) = super::generated::refusal(cfg, o, g.kind) {
        return Err(QueryError::Unobserved(why));
    }
    let prop = match g.kind {
        super::generated::GenKind::ReportSettings => "DefaultReportSettingsForm",
        _ => "DefaultReportVariantForm",
    };
    if matches!(cfg.props.iter().find(|p| p.name == prop).map(|p| &p.value),
        Some(md_model::Value::Ref(r)) if r.id.is_some() || !r.name.is_empty())
    {
        return Err(QueryError::Unobserved(format!(
            "the form {role} of a report by the property {prop} of the configuration"
        )));
    }
    Ok(())
}

const STANDARD_UNSEEN: &[&str] = &[
    "МножественныйВыбор",
    "MultipleChoice",
    "ЗакрыватьПриВыборе",
    "CloseOnChoice",
    "Основание",
    "Basis",
    "РежимОткрытияОкна",
    "WindowOpeningMode",
    "КлючНазначенияИспользования",
    "PurposeUseKey",
    "ФиксированныеНастройки",
    "FixedSettings",
    "ПользовательскиеНастройки",
    "UserSettings",
    "КлючПользовательскихНастроек",
    "UserSettingsKey",
    "КлючВарианта",
    "VariantKey",
    "Вариант",
    "Variant",
    "СформироватьПриОткрытии",
    "GenerateOnOpen",
    "ВидимостьКомандВариантовОтчетов",
    "ReportVariantsCommandsVisibility",
    "CopyingValue",
    "IsFolder",
    "AdditionalParameters",
    "ChoiceParameters",
    "ChoiceFoldersAndItems",
    "CloseOnOwnerClose",
    "AllowRootChoice",
    "ChoiceMode",
    "CurrentRow",
    "Filter",
];

fn own_form(cfg: &Configuration, k: &str, n: &str, f: &str) -> bool {
    let Some(kind) = ObjKind::from_word(k).map(|k| k.md_kind()) else {
        return false;
    };
    matches!(
        kind,
        MdKind::Catalog
            | MdKind::Document
            | MdKind::Report
            | MdKind::DataProcessor
            | MdKind::InformationRegister
            | MdKind::Task
            | MdKind::DocumentJournal
            | MdKind::BusinessProcess
            | MdKind::ChartOfCharacteristicTypes
    ) && cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == n)
        .is_some_and(|o| {
            o.forms
                .iter()
                .any(|x| x.kind == SubKind::Form && x.name == f)
        })
}

fn table_no_expand_tree(form_text: &str, table_name: &str) -> bool {
    let Ok(doc) = xml_tree::parse(form_text) else {
        return false;
    };
    let Some(t) = doc.descendants().find(|n| {
        n.is_element() && n.tag_name().name() == "Table" && n.attribute("name") == Some(table_name)
    }) else {
        return false;
    };
    let child = |tag: &str| {
        t.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
            .and_then(|c| c.text())
            .map(str::trim)
    };
    child("Representation") == Some("Tree")
        && child("InitialTreeView").is_none_or(|v| v == "NoExpand")
}

fn table_representation(form_text: &str, table_name: &str) -> Option<String> {
    let doc = xml_tree::parse(form_text).ok()?;
    let t = doc.descendants().find(|n| {
        n.is_element() && n.tag_name().name() == "Table" && n.attribute("name") == Some(table_name)
    })?;
    t.children()
        .find(|c| c.is_element() && c.tag_name().name() == "Representation")
        .and_then(|c| c.text())
        .map(|s| s.trim().to_string())
}

fn default_of(cfg: &Configuration, k: &str, n: &str, role: impl Fn(&str) -> bool) -> bool {
    let Some(kind) = ObjKind::from_word(k).map(|k| k.md_kind()) else {
        return false;
    };
    if !cfg.objects.iter().any(|o| o.kind == kind && o.name == n) {
        return false;
    }
    let props: &[&str] = match kind {
        MdKind::Document => &["DefaultListForm", "DefaultObjectForm", "DefaultChoiceForm"],
        MdKind::Catalog => &["DefaultChoiceForm"],
        MdKind::DataProcessor => &["DefaultForm"],
        MdKind::Report => &["DefaultForm"],
        MdKind::DocumentJournal => &["DefaultListForm", "DefaultForm"],
        MdKind::InformationRegister => &["DefaultListForm", "DefaultRecordForm"],
        MdKind::AccumulationRegister => &["DefaultListForm"],
        MdKind::AccountingRegister => &["DefaultListForm"],
        MdKind::ChartOfAccounts => &["DefaultListForm", "DefaultObjectForm", "DefaultChoiceForm"],
        MdKind::Task | MdKind::BusinessProcess => &["DefaultListForm", "DefaultChoiceForm"],
        _ => &[],
    };
    props.iter().any(|p| role(p))
}

fn own_default(cfg: &Configuration, k: &str, n: &str, prop: &str, f: &str) -> bool {
    let Some(kind) = ObjKind::from_word(k).map(|k| k.md_kind()) else {
        return false;
    };
    let prop = if kind == MdKind::DocumentJournal && prop == "DefaultListForm" {
        "DefaultForm"
    } else {
        prop
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == n)
        .is_some_and(|o| {
            matches!(o.prop(prop), Some(md_model::Value::Ref(r))
                if r.name == f || r.name.ends_with(&format!(".{f}")))
        })
}

fn only_role(cfg: &Configuration, k: &str, t: &Target<'_>) -> Option<(&'static str, &'static str)> {
    if t.common() || t.storage() || t.object.kind == MdKind::Report {
        return None;
    }
    let mut found = [
        "Форма",
        "ФормаОбъекта",
        "ФормаСписка",
        "ФормаВыбора",
        "ФормаЗаписи",
        "ФормаГруппы",
        "ФормаВыбораГруппы",
    ]
    .into_iter()
    .filter_map(|w| {
        let (prop, en, ru) = default_prop(w)?;
        own_default(cfg, k, &t.object.name, prop, &t.form_name).then_some((en, ru))
    });
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

fn default_prop(word: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match word {
        "Форма" | "Form" => ("DefaultForm", "Form", "Форма"),
        "ФормаОбъекта" | "ObjectForm" => {
            ("DefaultObjectForm", "ObjectForm", "ФормаОбъекта")
        }
        "ФормаСписка" | "ListForm" => ("DefaultListForm", "ListForm", "ФормаСписка"),
        "ФормаВыбора" | "ChoiceForm" => {
            ("DefaultChoiceForm", "ChoiceForm", "ФормаВыбора")
        }
        "ФормаЗаписи" | "RecordForm" => {
            ("DefaultRecordForm", "RecordForm", "ФормаЗаписи")
        }
        "ФормаГруппы" | "FolderForm" => {
            ("DefaultFolderForm", "FolderForm", "ФормаГруппы")
        }
        "ФормаВыбораГруппы" | "FolderChoiceForm" => (
            "DefaultFolderChoiceForm",
            "FolderChoiceForm",
            "ФормаВыбораГруппы",
        ),
        "ФормаОтчета" | "ReportForm" => ("DefaultReportForm", "Form", "ФормаОтчета"),
        "ФормаНастроек" | "SettingsForm" => {
            ("DefaultSettingsForm", "SettingsForm", "ФормаНастроек")
        }
        "ФормаВарианта" | "VariantForm" => {
            ("DefaultVariantForm", "VariantForm", "ФормаВарианта")
        }
        "ФормаКонстант" | "ConstantsForm" => {
            ("DefaultForm", "ConstantsForm", "ФормаКонстант")
        }
        _ => return None,
    })
}

fn owner_role(o: &MdObject, word: &'static str) -> Option<(&'static str, &'static str)> {
    match (o.kind, word) {
        (MdKind::Report, "Форма" | "ФормаНастроек" | "ФормаВарианта")
        | (MdKind::DataProcessor, "Форма") => role_props(word).map(|(aux, _, _)| (aux, word)),
        _ => None,
    }
}

pub(crate) fn is_ordinary_sub_form(f: &md_model::SubObject) -> bool {
    match f
        .props
        .iter()
        .find(|p| p.name == "FormType")
        .map(|p| &p.value)
    {
        Some(md_model::Value::Text(t)) => t == "Ordinary",
        None => f.form.is_none(),
        _ => false,
    }
}

pub(crate) fn is_ordinary_common_form(o: &MdObject) -> bool {
    match o.prop("FormType") {
        Some(md_model::Value::Text(t)) => t == "Ordinary",
        None => o.form.is_none(),
        _ => false,
    }
}

fn ordinary_form_rejected(key: &str, by_id: bool) -> QueryError {
    let core = "http://v8.1c.ru/8.1/data/core";
    let mut k = String::new();
    super::xml::escape_text(key, &mut k);
    let (reason, descr) = if by_id {
        ("-12", "Неизвестный идентификатор формы".to_string())
    } else {
        ("-13", format!("Неизвестное имя формы. Имя: \"{k}\""))
    };
    let shown = if by_id {
        "<lfexc:string0/>".to_string()
    } else {
        format!("<lfexc:string0>{k}</lfexc:string0>")
    };
    QueryError::Raised(format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"{reason}\"><descr xmlns=\"{core}\">{descr}</descr>\
{shown}<lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category xmlns=\"{core}\">00000000000000000000000000</category></exception>",
        super::xml::PROLOG
    ))
}

fn std_form_props(kind: MdKind, prop: &'static str) -> (&'static str, Option<&'static str>) {
    if matches!(kind, MdKind::DocumentJournal | MdKind::FilterCriterion)
        && prop == "DefaultListForm"
    {
        return ("DefaultForm", Some("AuxiliaryForm"));
    }
    if kind == MdKind::Constant {
        return ("DefaultForm", None);
    }
    let aux = match prop {
        "DefaultForm" => Some("AuxiliaryForm"),
        "DefaultObjectForm" => Some("AuxiliaryObjectForm"),
        "DefaultFolderForm" => Some("AuxiliaryFolderForm"),
        "DefaultRecordForm" => Some("AuxiliaryRecordForm"),
        "DefaultListForm" => Some("AuxiliaryListForm"),
        "DefaultChoiceForm" => Some("AuxiliaryChoiceForm"),
        "DefaultFolderChoiceForm" => Some("AuxiliaryFolderChoiceForm"),
        "DefaultSettingsForm" => Some("AuxiliarySettingsForm"),
        "DefaultVariantForm" => Some("AuxiliaryVariantForm"),
        _ => None,
    };
    (prop, aux)
}

fn no_default_form(name: &str) -> QueryError {
    let core = "http://v8.1c.ru/8.1/data/core";
    let mut n = String::new();
    super::xml::escape_text(name, &mut n);
    QueryError::Raised(format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-58\"><descr xmlns=\"{core}\">Для объекта не определена форма по \
умолчанию, соответствующая текущему режиму запуска. Объект: \"{n}\"</descr><lfexc:string0>{n}</lfexc:string0>\
<lfexc:string1/><lfexc:string2/><lfexc:string3/><category xmlns=\"{core}\">00000000000000000000000000</category></exception>",
        super::xml::PROLOG
    ))
}

fn role_props(word: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match word {
        "Форма" => ("AuxiliaryForm", "DefaultReportForm", "AuxiliaryReportForm"),
        "ФормаНастроек" => (
            "AuxiliarySettingsForm",
            "DefaultReportSettingsForm",
            "AuxiliaryReportSettingsForm",
        ),
        "ФормаВарианта" => (
            "AuxiliaryVariantForm",
            "DefaultReportVariantForm",
            "AuxiliaryReportVariantForm",
        ),
        _ => return None,
    })
}

enum FormRef<'a> {
    Empty,
    Common(&'a MdObject),
    Own(String),
}

fn form_ref<'a>(cfg: &'a Configuration, o: &MdObject, v: Option<&md_model::Value>) -> FormRef<'a> {
    let common = |id: Option<brace::Guid>, name: &str| {
        cfg.objects.iter().find(|x| {
            x.kind == MdKind::CommonForm
                && (Some(x.id) == id || (!name.is_empty() && x.name == name))
        })
    };
    let (id, name) = match v {
        Some(md_model::Value::Ref(r)) => (r.id, r.name.as_str()),
        Some(md_model::Value::Text(t)) => (None, t.as_str()),
        _ => return FormRef::Empty,
    };
    if id.is_none() && name.is_empty() {
        return FormRef::Empty;
    }
    if let Some(id) = id {
        if let Some(cf) = common(Some(id), "") {
            return FormRef::Common(cf);
        }
        if let Some(f) = o.forms.iter().find(|f| f.id == id) {
            return FormRef::Own(f.name.clone());
        }
    }
    if let Some(n) = name
        .strip_prefix("CommonForm.")
        .or_else(|| name.strip_prefix("ОбщаяФорма."))
    {
        return common(None, n).map_or(FormRef::Empty, FormRef::Common);
    }
    match name.rsplit('.').next() {
        Some(n) if !n.is_empty() => FormRef::Own(n.to_string()),
        _ => FormRef::Empty,
    }
}

fn common_for<'a>(o: &'a MdObject, owner: Owner<'a>) -> Target<'a> {
    Target {
        object: o,
        kind: None,
        form_id: o.id,
        form_name: o.name.clone(),
        source: module_source(
            o.modules
                .iter()
                .find(|m| m.kind == md_model::ModuleKind::FormModule),
        ),
        summary: o.form.as_ref(),
        default: None,
        generated: None,
        owner: Some(owner),
    }
}

fn owner_text(text: &str, o: Owner<'_>) -> Result<String, QueryError> {
    let generic = match o.object.kind {
        MdKind::Report => "cfg:ReportObject",
        _ => "cfg:DataProcessorObject",
    };
    let from = format!("<v8:Type>{generic}</v8:Type>");
    if !text.contains(&from) {
        return Err(QueryError::Unobserved(format!(
            "a common form for {} without a main attribute {generic}",
            o.object.name
        )));
    }
    Ok(text.replacen(
        &from,
        &format!("<v8:Type>{generic}.{}</v8:Type>", o.object.name),
        1,
    ))
}

pub(crate) fn common_of_role(cfg: &Configuration, urn: &str) -> Option<String> {
    let rest = urn.strip_prefix("urn:form:md:")?;
    let (kind, _) = rest.split_once(':')?;
    if !matches!(kind, "8" | "9" | "12") {
        return None;
    }
    let t = target(cfg, urn).ok()?;
    t.owner
        .filter(|o| o.by_config)
        .map(|_| format!("urn:form:md:0:{}", t.form_id))
}

fn module_source(m: Option<&md_model::Module>) -> &[u8] {
    m.map(|m| m.source.as_slice()).unwrap_or(&[])
}

fn by_name(cfg: &Configuration, key: &str) -> Result<String, QueryError> {
    if let Some((name, _)) = super::sysform_storage::variants_form(cfg, key) {
        return Ok(name);
    }
    if let Some(id) = key.strip_prefix("urn:form:md:0:")
        && let Some(name) = form_of_id(cfg, id)
    {
        return Ok(name);
    }
    if let Some(id) = key.strip_prefix("urn:form:md:8:")
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::DataProcessor && o.id.to_string() == id)
    {
        return Ok(format!("Обработка.{}.Форма", o.name));
    }
    if let Some(id) = key.strip_prefix("urn:form:md:8:")
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::Report && o.id.to_string() == id)
    {
        return Ok(format!("Отчет.{}.Форма", o.name));
    }
    if let Some(id) = key.strip_prefix("urn:form:md:7:")
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonForm && o.id.to_string() == id)
    {
        return Ok(format!("ОбщаяФорма.{}", o.name));
    }
    if let Some(id) = key.strip_prefix("urn:form:md:0:")
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonForm && o.id.to_string() == id)
    {
        return Ok(format!("ОбщаяФорма.{}", o.name));
    }
    let (id, role) = if let Some(id) = key.strip_prefix("urn:form:md:0:") {
        (id, "ФормаОбъекта")
    } else if let Some(id) = key.strip_prefix(&format!("urn:form:md:{CHOICE_KIND}:")) {
        (id, "ФормаВыбора")
    } else if let Some(id) = key.strip_prefix(&format!("urn:form:md:{FOLDER_KIND}:")) {
        (id, "ФормаГруппы")
    } else if let Some(id) = key.strip_prefix(&format!("urn:form:md:{FOLDER_CHOICE_KIND}:")) {
        (id, "ФормаВыбораГруппы")
    } else if let Some(id) = key.strip_prefix(&format!("urn:form:md:{RECORD_KIND}:")) {
        (id, "ФормаЗаписи")
    } else if let Some(id) = key.strip_prefix(&format!("urn:form:md:{SETTINGS_KIND}:")) {
        (id, "ФормаНастроек")
    } else if let Some(id) = key.strip_prefix(&format!("urn:form:md:{VARIANT_KIND}:")) {
        (id, "ФормаВарианта")
    } else if let Some(id) = key.strip_prefix(&format!("urn:form:md:{LIST_KIND}:")) {
        (id, "ФормаСписка")
    } else {
        return Ok(key.to_string());
    };
    cfg.objects
        .iter()
        .find(|o| o.id.to_string() == id)
        .and_then(|o| {
            if o.kind == MdKind::FilterCriterion && role == "ФормаСписка" {
                return Some(format!("{CRITERION_WORD}.{}.{role}", o.name));
            }
            let kind = ObjKind::of_md(o.kind)?;
            Some(format!("{}.{}.{role}", kind.name(Lang::Ru), o.name))
        })
        .ok_or_else(|| QueryError::Request(format!("no form {key}")))
}

fn with_folders(o: &md_model::MdObject) -> bool {
    o.kind == MdKind::Catalog
        && matches!(o.prop("Hierarchical"), Some(md_model::Value::Bool(true)))
        && !matches!(o.prop("HierarchyType"), Some(md_model::Value::Text(t)) if t == "HierarchyOfItems")
}

fn form_of_id(cfg: &Configuration, id: &str) -> Option<String> {
    cfg.objects.iter().find_map(|o| {
        let f = o
            .forms
            .iter()
            .find(|f| f.kind == SubKind::Form && f.id.to_string() == id)?;
        let kind = ObjKind::of_md(o.kind)?;
        Some(format!(
            "{}.{}.Форма.{}",
            kind.name(Lang::Ru),
            o.name,
            f.name
        ))
    })
}

const CHOICE_KIND: &str = "5";

const SETTINGS_KIND: &str = "9";

const VARIANT_KIND: &str = "12";

const FOLDER_KIND: &str = "1";

const FOLDER_CHOICE_KIND: &str = "6";

const LIST_KIND: &str = "4";

const RECORD_KIND: &str = "3";

const OBJECT_KIND: &str = "0";

pub(crate) fn form_of_type(
    cfg: &Configuration,
    type_id: &str,
    kind: &str,
) -> Result<String, QueryError> {
    if kind != CHOICE_KIND
        && kind != OBJECT_KIND
        && kind != LIST_KIND
        && kind != FOLDER_KIND
        && kind != FOLDER_CHOICE_KIND
        && kind != RECORD_KIND
        && kind != super::sysform_history::HISTORY_KIND
    {
        return Err(QueryError::Unobserved(format!(
            "logForm/id of the form of the kind {kind} of a type"
        )));
    }
    if (kind == FOLDER_KIND || kind == FOLDER_CHOICE_KIND)
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::Catalog && o.id.to_string().eq_ignore_ascii_case(type_id))
    {
        return folder_form_id(o, kind);
    }
    if kind == LIST_KIND
        && let Some(o) = cfg.objects.iter().find(|o| {
            matches!(o.kind, MdKind::Document | MdKind::DocumentJournal)
                && o.id.to_string().eq_ignore_ascii_case(type_id)
        })
    {
        return Ok(form_id_answer(LIST_KIND, o));
    }
    if kind == super::sysform_history::HISTORY_KIND {
        let o = cfg
            .objects
            .iter()
            .find(|o| {
                o.generated_types.iter().any(|g| {
                    matches!(g.category.as_str(), "Ref" | "RecordKey")
                        && g.type_id.to_string().eq_ignore_ascii_case(type_id)
                })
            })
            .ok_or_else(|| QueryError::Request(format!("logForm/id: no type {type_id}")))?;
        history_object(
            cfg,
            &format!("{}{}", super::sysform_history::HISTORY_PREFIX, o.id),
        )?;
        return Ok(form_id_answer(kind, o));
    }
    if kind == RECORD_KIND {
        let by_key = cfg
            .index
            .types
            .iter()
            .find(|(id, _)| id.to_string().eq_ignore_ascii_case(type_id))
            .and_then(|(_, n)| n.strip_prefix("InformationRegisterRecordKey."));
        let o = cfg
            .objects
            .iter()
            .find(|o| {
                o.kind == MdKind::InformationRegister
                    && (o.id.to_string().eq_ignore_ascii_case(type_id)
                        || by_key == Some(o.name.as_str()))
            })
            .ok_or_else(|| {
                QueryError::Unobserved(format!(
                    "logForm/id of the record form of {type_id}, not an information register"
                ))
            })?;
        if matches!(o.prop("WriteMode"), Some(md_model::Value::Text(m)) if m != "Independent") {
            return Err(QueryError::Unobserved(format!(
                "logForm/id of the record form of {}, written by a recorder",
                o.name
            )));
        }
        return Ok(form_id_answer(RECORD_KIND, o));
    }
    let Some(name) = cfg
        .index
        .types
        .iter()
        .find(|(id, _)| id.to_string().eq_ignore_ascii_case(type_id))
        .map(|(_, n)| n.as_str())
    else {
        return form_of_object(cfg, type_id, kind);
    };
    let (word, object) = name
        .split_once('.')
        .ok_or_else(|| QueryError::Unobserved(format!("logForm/id of the type {name}")))?;
    let md = match word {
        "CatalogRef" => MdKind::Catalog,
        "DocumentRef" => MdKind::Document,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
        "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
        "ExchangePlanRef" => MdKind::ExchangePlan,
        "BusinessProcessRef" => MdKind::BusinessProcess,
        "TaskRef" => MdKind::Task,
        _ => {
            return Err(QueryError::Unobserved(format!(
                "logForm/id of the type {name}"
            )));
        }
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == md && o.name == object)
        .ok_or_else(|| QueryError::Request(format!("logForm/id: no object of {name}")))?;
    if kind == FOLDER_KIND || kind == FOLDER_CHOICE_KIND {
        if !with_folders(o) {
            return Err(QueryError::Unobserved(format!(
                "logForm/id of the form of the kind {kind} of {} without folders",
                o.name
            )));
        }
        return Ok(form_id_answer(kind, o));
    }
    Ok(form_id_answer(kind, o))
}

fn form_of_object(cfg: &Configuration, uuid: &str, kind: &str) -> Result<String, QueryError> {
    let o = cfg
        .objects
        .iter()
        .find(|o| o.id.to_string().eq_ignore_ascii_case(uuid))
        .ok_or_else(|| QueryError::Request(format!("logForm/id: no type {uuid}")))?;
    let kinds: &[&str] = match o.kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes => {
            &["0", "1", "4", "5", "6", "23", "24", "25"]
        }
        MdKind::Document
        | MdKind::ChartOfAccounts
        | MdKind::ChartOfCalculationTypes
        | MdKind::BusinessProcess
        | MdKind::Task
        | MdKind::ExchangePlan => &["0", "4", "5", "23", "24", "25"],
        MdKind::InformationRegister => &["3", "4", "23", "24", "25"],
        MdKind::Enum => &["4", "5"],
        MdKind::DocumentJournal
        | MdKind::FilterCriterion
        | MdKind::AccountingRegister
        | MdKind::CalculationRegister
        | MdKind::AccumulationRegister => &["4"],
        _ => &[],
    };
    if !kinds.contains(&kind) {
        return Err(QueryError::Unobserved(format!(
            "logForm/id of the form of the kind {kind} of {}, a form its class has not (-37 of 1C)",
            o.name
        )));
    }
    if kind == FOLDER_KIND || kind == FOLDER_CHOICE_KIND {
        return folder_form_id(o, kind);
    }
    if kind == super::sysform_history::HISTORY_KIND {
        history_object(
            cfg,
            &format!("{}{}", super::sysform_history::HISTORY_PREFIX, o.id),
        )?;
    }
    Ok(form_id_answer(kind, o))
}

fn history_object<'a>(
    cfg: &'a Configuration,
    key: &str,
) -> Result<&'a md_model::MdObject, QueryError> {
    let id = &key[super::sysform_history::HISTORY_PREFIX.len()..];
    let o = cfg
        .objects
        .iter()
        .find(|o| o.id.to_string().eq_ignore_ascii_case(id))
        .ok_or_else(|| QueryError::Request(format!("no object of the form {key}")))?;
    let kept = matches!(o.prop("DataHistory"), Some(md_model::Value::Text(t)) if t == "Use");
    let kind = matches!(o.kind, MdKind::Catalog | MdKind::Document)
        || (o.kind == MdKind::InformationRegister
            && !matches!(o.prop("WriteMode"), Some(md_model::Value::Text(m)) if m != "Independent"));
    if !kept || !kind {
        return Err(QueryError::Unobserved(format!(
            "the history of the data of {}",
            o.name
        )));
    }
    Ok(o)
}

fn folder_form_id(o: &md_model::MdObject, kind: &str) -> Result<String, QueryError> {
    if !with_folders(o) {
        return Err(QueryError::Unobserved(format!(
            "logForm/id of the form of the kind {kind} of {} without folders",
            o.name
        )));
    }
    Ok(form_id_answer(kind, o))
}

pub(crate) fn sys_form_id(key: &str) -> Result<String, QueryError> {
    let form = super::pform::by_key(key)
        .filter(|f| f.key == key)
        .ok_or_else(|| QueryError::Unobserved(format!("logForm/id of the platform form {key}")))?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(ID_ANSWER_HEAD);
    out.push_str(&form.id());
    out.push_str("</response>");
    Ok(out)
}

const ID_ANSWER_HEAD: &str = "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">";

fn form_id_answer(kind: &str, o: &md_model::MdObject) -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(ID_ANSWER_HEAD);
    out.push_str(&format!("urn:form:md:{kind}:{}</response>", o.id));
    out
}

fn added_columns(
    ex: &mut Execution,
    cfg: &Configuration,
    c: &super::customize::Customization,
    descr: &Descr,
    spec: &FormSpec,
    form_id: brace::Guid,
    generated: bool,
) -> Vec<super::dlist::CharColumn> {
    let Some(root) = descr.structure("root") else {
        return Vec::new();
    };
    let form_text = form_xml_text(cfg, form_id).unwrap_or_default();
    let mut out = Vec::new();
    for f in &root.fields {
        if !matches!(&f.ty, FieldKind::Value(ty) if ty.ids == [DYNAMIC_LIST]) {
            continue;
        }
        let name = f.name.clone().unwrap_or_default();
        if !c.added.iter().any(|a| crate::names::same(&a.attr, &name)) {
            continue;
        }
        let attr = super::dlist::list_attr(&form_text, &name);
        if attr.manual_query {
            continue;
        }
        let (Some(main), Some(table)) = (
            attr.main_table.as_deref(),
            super::dlist::find_table(&spec.desc.items, &name),
        ) else {
            continue;
        };
        let Ok(mt) = super::dlist::main_table(cfg, main) else {
            continue;
        };
        let map = super::descr::stored_field_map(cfg, form_id, &name);
        let stored = matches!(map, Ok(Some(_)));
        let numbers = match map {
            Ok(Some(m)) => m,
            Ok(None) => match super::dlist::used_fields(
                &mt,
                &spec.desc.items,
                &name,
                &attr.use_always,
                !generated,
                None,
            ) {
                Ok(u) => u.iter().map(|f| (f.name_en().to_string(), f.id)).collect(),
                Err(_) => continue,
            },
            Err(_) => continue,
        };
        let list = super::characteristic::ListOf {
            attr: &name,
            attr_id: &f.id,
            table: table.id,
            table_name: &table.name,
            main: mt.object,
            standard: &mt.standard,
            numbers: &numbers,
            stored,
        };
        if let Ok(mut cols) = super::characteristic::columns(ex, cfg, c, &list) {
            for col in cols.iter_mut().filter(|col| col.via.is_some()) {
                col.after = super::characteristic::place_after(table, &c.order, &col.item)
                    .ok()
                    .flatten();
            }
            out.extend(cols);
        }
    }
    out
}

pub(crate) fn opened_added_columns(
    ex: &mut Execution,
    cfg: &Configuration,
    c: &super::customize::Customization,
    o: &Opened,
) -> Result<Vec<super::dlist::CharColumn>, QueryError> {
    let root = o.descr.structure("root");
    let mut out = Vec::new();
    for l in &o.lists {
        if !c.added.iter().any(|a| crate::names::same(&a.attr, &l.attr)) {
            continue;
        }
        if l.manual.is_some() || l.own_query.is_some() {
            return Err(QueryError::Unobserved(format!(
                "a field the user added to the list {} with a query of its own",
                l.attr
            )));
        }
        let attr_id = root
            .and_then(|r| {
                r.fields
                    .iter()
                    .find(|f| f.name.as_deref() == Some(l.attr.as_str()))
            })
            .map(|f| f.id.clone())
            .ok_or_else(|| {
                QueryError::Unobserved(format!("the attribute {} of the form", l.attr))
            })?;
        let table = super::dlist::find_table(&o.spec_items, &l.attr)
            .ok_or_else(|| QueryError::Unobserved(format!("the table of the list {}", l.attr)))?;
        let mt = super::dlist::main_table(cfg, &l.main)?;
        let (numbers, stored) = match super::descr::stored_field_map(cfg, l.form, &l.attr)? {
            Some(m) => (m, true),
            None => (
                l.used
                    .borrow()
                    .iter()
                    .map(|f| (f.name_en().to_string(), f.id))
                    .collect(),
                false,
            ),
        };
        let list = super::characteristic::ListOf {
            attr: &l.attr,
            attr_id: &attr_id,
            table: table.id,
            table_name: &table.name,
            main: mt.object,
            standard: &mt.standard,
            numbers: &numbers,
            stored,
        };
        let mut cols = super::characteristic::columns(ex, cfg, c, &list)?;
        for col in cols.iter_mut().filter(|col| col.via.is_some()) {
            col.after = super::characteristic::place_after(table, &c.order, &col.item)
                .map_err(QueryError::Unobserved)?;
        }
        out.extend(cols);
    }
    Ok(out)
}

fn settings_key(name: &str, form: &crate::ServerFormObject) -> String {
    match form.property(crate::form::PURPOSE_KEY) {
        Some(Value::String(p)) if !p.to_string_lossy().is_empty() => {
            format!("{name}/{}", p.to_string_lossy())
        }
        _ => name.to_string(),
    }
}

pub(crate) const CRITERION_WORD: &str = "КритерийОтбора";

fn target<'a>(cfg: &'a Configuration, key: &str) -> Result<Target<'a>, QueryError> {
    let by_id = key.starts_with("urn:form:md:");
    let named = by_name(cfg, key)?;
    let key = named.as_str();
    let parts: Vec<&str> = key.split('.').collect();
    if let [w, n, "ФормаСписка" | "ListForm"] = parts.as_slice()
        && (*w == CRITERION_WORD || *w == "FilterCriterion")
    {
        let o = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::FilterCriterion && o.name == *n)
            .ok_or_else(|| QueryError::Request(format!("no form {key}")))?;
        let g = super::generated::of_role(o, "ФормаСписка")
            .ok_or_else(|| QueryError::Unobserved(format!("the generated form of {key}")))?;
        if let Some(why) = super::generated::refusal(cfg, o, g.kind) {
            return Err(QueryError::Unobserved(why));
        }
        return Ok(Target {
            object: o,
            kind: None,
            form_id: g.pseudo,
            form_name: "ФормаСписка".to_string(),
            source: &[],
            summary: None,
            default: Some("ФормаСписка"),
            generated: Some(g.kind),
            owner: None,
        });
    }
    let find = |word: &str, name: &str| {
        let kind = ObjKind::from_word(word)?;
        let o = cfg
            .objects
            .iter()
            .find(|o| o.kind == kind.md_kind() && o.name == name)?;
        Some((kind, o))
    };
    let unknown = || QueryError::Request(format!("no form {key}"));
    let sub = |o: &'a MdObject, kind: ObjKind, f: &str, default| {
        let form = o
            .forms
            .iter()
            .find(|x| x.kind == SubKind::Form && x.name == f)
            .ok_or_else(unknown)?;
        if is_ordinary_sub_form(form) {
            return Err(ordinary_form_rejected(key, by_id));
        }
        Ok(Target {
            object: o,
            kind: Some(kind),
            form_id: form.id,
            form_name: form.name.clone(),
            source: module_source(form.module.as_ref()),
            summary: form.form.as_ref(),
            default,
            generated: None,
            owner: None,
        })
    };
    match parts.as_slice() {
        ["ОбщаяФорма" | "CommonForm", n] => {
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::CommonForm && o.name == *n)
                .ok_or_else(unknown)?;
            if is_ordinary_common_form(o) {
                return Err(ordinary_form_rejected(key, by_id));
            }
            Ok(Target {
                object: o,
                kind: None,
                form_id: o.id,
                form_name: o.name.clone(),
                source: module_source(
                    o.modules
                        .iter()
                        .find(|m| m.kind == md_model::ModuleKind::FormModule),
                ),
                summary: o.form.as_ref(),
                default: None,
                generated: None,
                owner: None,
            })
        }
        [
            "ХранилищеНастроек" | "SettingsStorage",
            n,
            "Форма" | "Form",
            f,
        ] => {
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::SettingsStorage && o.name == *n)
                .ok_or_else(unknown)?;
            let form = o
                .forms
                .iter()
                .find(|x| x.kind == SubKind::Form && x.name == *f)
                .ok_or_else(unknown)?;
            if is_ordinary_sub_form(form) {
                return Err(ordinary_form_rejected(key, by_id));
            }
            Ok(Target {
                object: o,
                kind: None,
                form_id: form.id,
                form_name: form.name.clone(),
                source: module_source(form.module.as_ref()),
                summary: form.form.as_ref(),
                default: None,
                generated: None,
                owner: None,
            })
        }
        [k, n, "Форма" | "Form", f] => {
            let (kind, o) = find(k, n).ok_or_else(unknown)?;
            sub(o, kind, f, None)
        }
        [k, n, w] => {
            let (kind, o) = find(k, n).ok_or_else(unknown)?;
            let (prop, _, ru) = default_prop(w).ok_or_else(unknown)?;
            let (primary, auxiliary) = std_form_props(o.kind, prop);
            let managed_ref = |p: &str| -> FormRef<'a> {
                match form_ref(cfg, o, o.prop(p)) {
                    FormRef::Common(cf) if !is_ordinary_common_form(cf) => FormRef::Common(cf),
                    FormRef::Own(name)
                        if o.forms.iter().any(|x| {
                            x.kind == SubKind::Form && x.name == name && !is_ordinary_sub_form(x)
                        }) =>
                    {
                        FormRef::Own(name)
                    }
                    _ => FormRef::Empty,
                }
            };
            let mut chosen = managed_ref(primary);
            if matches!(chosen, FormRef::Empty)
                && let Some(aux) = auxiliary
            {
                chosen = managed_ref(aux);
            }
            let role = owner_role(o, ru);
            if let Some((_, role)) = role {
                match chosen {
                    FormRef::Common(cf) => {
                        return Ok(common_for(
                            cf,
                            Owner {
                                object: o,
                                kind,
                                role,
                                by_config: false,
                            },
                        ));
                    }
                    FormRef::Own(name) => return sub(o, kind, &name, Some(ru)),
                    FormRef::Empty => {}
                }
                if o.kind == MdKind::Report
                    && let Some((_, conf, conf_aux)) = role_props(role)
                {
                    let prop_of =
                        |n: &str| cfg.props.iter().find(|p| p.name == n).map(|p| &p.value);
                    let mut c = form_ref(cfg, o, prop_of(conf));
                    if matches!(c, FormRef::Empty) {
                        c = form_ref(cfg, o, prop_of(conf_aux));
                    }
                    if let FormRef::Common(cf) = c {
                        if is_ordinary_common_form(cf) {
                            return Err(ordinary_form_rejected(key, by_id));
                        }
                        return Ok(common_for(
                            cf,
                            Owner {
                                object: o,
                                kind,
                                role,
                                by_config: true,
                            },
                        ));
                    }
                }
                if o.kind == MdKind::DataProcessor && role == "Форма" {
                    return Err(no_default_form(&o.name));
                }
            } else if let FormRef::Own(name) = chosen {
                return sub(o, kind, &name, Some(ru));
            }
            let g = super::generated::of_role(o, w)
                .ok_or_else(|| QueryError::Unobserved(format!("the generated form of {key}")))?;
            if let Some(why) = super::generated::refusal(cfg, o, g.kind) {
                return Err(QueryError::Unobserved(why));
            }
            Ok(Target {
                object: o,
                kind: Some(kind),
                form_id: g.pseudo,
                form_name: ru.to_string(),
                source: &[],
                summary: None,
                default: Some(ru),
                generated: Some(g.kind),
                owner: None,
            })
        }
        _ => Err(unknown()),
    }
}

#[allow(clippy::too_many_arguments)]
fn list_tables_part(
    ex: &mut Execution,
    cfg: &Configuration,
    spec: &FormSpec,
    form_id: &str,
    form_text: &str,
    full_ru: &str,
    current: &[(i32, String)],
) -> Result<String, QueryError> {
    let autoform = super::generated::of_urn(cfg, form_id).is_some();
    let mut out = String::new();
    for a in spec
        .desc
        .attributes
        .iter()
        .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
    {
        let attr = super::dlist::list_attr(form_text, &a.name);
        if super::dlist::keyless::is_keyless(&attr) {
            if let Some(table) = super::dlist::find_table(&spec.desc.items, &a.name) {
                let ssfid = format!("urn:form:md:20:{}", cfg.id);
                let lsfid = format!("urn:form:md:19:{}", cfg.id);
                let objk = format!("{full_ru}.{}", table.name);
                let excluded = excluded_commands(form_text, &table.name);
                let has = |c: &str| !excluded.iter().any(|e| e == c);
                let mut at: Vec<(&str, &str)> = Vec::new();
                if has("Find") {
                    at.push(("alFind", "true"));
                }
                if has("SaveDynamicListSettings") {
                    at.push(("ssfid", &ssfid));
                }
                if has("LoadDynamicListSettings") {
                    at.push(("lsfid", &lsfid));
                }
                at.push(("objk", &objk));
                out.push_str(&format!("<t id=\"{}\">", table.id));
                open(&mut out, "dlp", &at, !a.main);
                if a.main {
                    out.push_str("<acp/></dlp>");
                }
                out.push_str("</t>");
            }
            continue;
        }
        let Some(o) = attr
            .main_table
            .as_deref()
            .and_then(|m| super::dlist::table_object(cfg, m))
            .filter(|o| {
                matches!(
                    o.kind,
                    MdKind::Catalog
                        | MdKind::ChartOfCharacteristicTypes
                        | MdKind::ChartOfAccounts
                        | MdKind::Document
                        | MdKind::DocumentJournal
                        | MdKind::InformationRegister
                        | MdKind::AccumulationRegister
                        | MdKind::AccountingRegister
                        | MdKind::Task
                        | MdKind::BusinessProcess
                        | MdKind::FilterCriterion
                )
            })
        else {
            continue;
        };
        let Some(table) = super::dlist::find_table(&spec.desc.items, &a.name) else {
            continue;
        };
        if o.kind == MdKind::FilterCriterion {
            let root = list_presentation(o);
            let ssfid = format!("urn:form:md:20:{}", cfg.id);
            let lsfid = format!("urn:form:md:19:{}", cfg.id);
            let objk = format!("{full_ru}.{}", table.name);
            out.push_str(&format!("<t id=\"{}\">", table.id));
            open(
                &mut out,
                "dlp",
                &[
                    ("root", root.as_str()),
                    ("ssfid", &ssfid),
                    ("lsfid", &lsfid),
                    ("objk", &objk),
                ],
                false,
            );
            if a.main {
                out.push_str("<acp/>");
            }
            out.push_str("</dlp></t>");
            continue;
        }
        if matches!(o.kind, MdKind::Document | MdKind::BusinessProcess) {
            out.push_str(&document_list_part(
                ex, cfg, spec, form_text, full_ru, o, table, a.main, autoform,
            )?);
            continue;
        }
        if o.kind == MdKind::Task {
            let by_executive = attr.main_table.as_deref().is_some_and(|m| {
                m.ends_with(".TasksByExecutive") || m.ends_with(".ЗадачиПоИсполнителю")
            });
            out.push_str(&task_list_part(
                ex,
                cfg,
                spec,
                form_text,
                full_ru,
                o,
                table,
                a.main,
                autoform,
                by_executive,
            ));
            continue;
        }
        if o.kind == MdKind::DocumentJournal {
            out.push_str(&journal_list_part(
                cfg, spec, form_text, full_ru, o, table, a.main,
            )?);
            continue;
        }
        if matches!(
            o.kind,
            MdKind::InformationRegister | MdKind::AccumulationRegister | MdKind::AccountingRegister
        ) {
            let part = match o.kind {
                MdKind::InformationRegister => info_register_list_part(
                    cfg, spec, form_text, full_ru, o, table, a.main, autoform,
                ),
                MdKind::AccumulationRegister => {
                    accum_register_list_part(cfg, spec, form_text, full_ru, o, table, a.main)
                }
                MdKind::AccountingRegister => {
                    let virt = attr.main_table.as_deref().is_some_and(|m| {
                        m.ends_with(".RecordsWithExtDimensions")
                            || m.ends_with(".ДвиженияССубконто")
                    });
                    accnt_register_list_part(cfg, spec, form_text, full_ru, o, table, a.main, virt)
                }
                _ => String::new(),
            };
            let head = format!("<t id=\"{}\">", table.id);
            match current.iter().find(|(id, _)| *id == table.id) {
                Some((_, k)) if part.starts_with(&head) => {
                    let word = match o.kind {
                        MdKind::AccumulationRegister => "AccumulationRegisterRecordKey",
                        MdKind::AccountingRegister => "AccountingRegisterRecordKey",
                        _ => "InformationRegisterRecordKey",
                    };
                    let ty = format!("cfg:{word}.{}", o.name);
                    out.push_str(&head);
                    out.push_str(&format!(
                        "<cr xsi:type=\"{ty}\">{k}</cr><srs><v8:Value xsi:type=\"{ty}\">{k}</v8:Value></srs>"
                    ));
                    out.push_str(&part[head.len()..]);
                }
                _ => out.push_str(&part),
            }
            continue;
        }
        let folders = o.kind != MdKind::ChartOfAccounts
            && matches!(o.prop("Hierarchical"), Some(md_model::Value::Bool(true)))
            && !matches!(o.prop("HierarchyType"), Some(md_model::Value::Text(t)) if t == "HierarchyOfItems");
        let root = list_presentation(o);
        let mut dlp = String::new();
        let excluded = if form_of(&spec.name, o) && a.main {
            Vec::new()
        } else {
            excluded_commands(form_text, &table.name)
        };
        let fixed_rows = fixed_row_set(form_text, &table.name);
        let has = |c: &str| {
            !excluded.iter().any(|e| e == c) && !(fixed_rows && ROW_SET_COMMANDS.contains(&c))
        };
        if folders && !has("Create") {
            return Err(QueryError::Unobserved(
                "the command Create excluded by a table of a dynamic list of a catalog with groups on a form of \
                 another object"
                    .to_string(),
            ));
        }
        let mut attrs = vec![("root", root)];
        let choose_folders =
            super::elements::folders_choice_text(form_text).as_deref() == Some(table.name.as_str());
        let (can_create_item, can_create_folder, can_copy) =
            super::autoitems::autoform_create_caps(cfg, o, autoform, folders);
        if o.kind == MdKind::ChartOfAccounts {
            let obj_name = o.name.clone();
            let mut coa_right = |right: &str| -> bool {
                (|| -> Result<bool, bsl_vm::Exception> {
                    let md = ex.global_property("Метаданные")?;
                    let coas = ex.get_member(&md, "ПланыСчетов")?;
                    let target = ex.get_member(&coas, &obj_name)?;
                    let v = ex.call_global(
                        "ПравоДоступа",
                        &mut [Arg::Val(Value::from(right)), Arg::Val(target)],
                    )?;
                    Ok(matches!(v, Value::Bool(true)))
                })()
                .unwrap_or(false)
            };
            let can_insert = coa_right("InteractiveInsert");
            if has("Create") && !choose_folders && can_insert && can_create_item {
                attrs.push(("alAdd", "true".to_string()));
            }
            if has("Copy") && can_insert && can_copy {
                attrs.push(("alCopy", "true".to_string()));
            }
            if has("Delete") && coa_right("InteractiveDelete") {
                attrs.push(("alDel", "true".to_string()));
            }
            if has("SetDeletionMark") {
                let can_mark = coa_right("InteractiveSetDeletionMark");
                let can_unmark = coa_right("InteractiveClearDeletionMark");
                if super::session::compat_code(cfg) >= 80311 {
                    if can_mark || can_unmark {
                        attrs.push(("alMDel", "true".to_string()));
                        attrs.push(("alUDel", "true".to_string()));
                    }
                } else {
                    if can_mark {
                        attrs.push(("alMDel", "true".to_string()));
                    }
                    if can_unmark {
                        attrs.push(("alUDel", "true".to_string()));
                    }
                }
            }
            if has("Find") {
                attrs.push(("alFind", "true".to_string()));
            }
            if has("SaveDynamicListSettings") {
                attrs.push(("ssfid", format!("urn:form:md:20:{}", cfg.id)));
            }
            if has("LoadDynamicListSettings") {
                attrs.push(("lsfid", format!("urn:form:md:19:{}", cfg.id)));
            }
            attrs.push(("objk", format!("{full_ru}.{}", table.name)));
        } else {
            if has("Create") && !choose_folders && can_create_item {
                attrs.push(("alAdd", "true".to_string()));
            }
            if has("Copy") && can_copy {
                attrs.push(("alCopy", "true".to_string()));
            }
            if can_create_folder {
                attrs.push(("alAddG", "true".to_string()));
            }
            let deletable = o.kind != md_model::MdKind::Catalog
                || super::elements::interactive_delete(ex, &o.name) != Some(false);
            for (k, c) in [
                ("alDel", "Delete"),
                ("alMDel", "SetDeletionMark"),
                ("alUDel", "SetDeletionMark"),
                ("alFind", "Find"),
            ] {
                if has(c) && (k != "alDel" || deletable) {
                    attrs.push((k, "true".to_string()));
                }
            }
            attrs.push(("ssfid", format!("urn:form:md:20:{}", cfg.id)));
            attrs.push(("lsfid", format!("urn:form:md:19:{}", cfg.id)));
            attrs.push(("objk", format!("{full_ru}.{}", table.name)));
        }
        if matches!(o.prop("Owners"), Some(md_model::Value::RefList(l)) if !l.is_empty()) {
            let aliases = super::dlist::owner_field_aliases(cfg, &attr, o);
            let (ofni, ofnr) = if aliases.is_empty() {
                ("Owner".to_string(), "Владелец".to_string())
            } else {
                let prefix = aliases.join(";");
                (format!("{prefix};Owner"), format!("{prefix};Владелец"))
            };
            attrs.push(("ofni", ofni));
            attrs.push(("ofnr", ofnr));
        }
        if folders || o.kind == MdKind::ChartOfAccounts {
            attrs.push(("pfni", "Parent".to_string()));
            attrs.push(("pfnr", "Родитель".to_string()));
        }
        let a2: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        open(&mut dlp, "dlp", &a2, false);
        if o.kind == MdKind::Catalog {
            dlp.push_str("<rpm>");
            dlp.push_str(&super::rows::first_row_picture(folders));
            dlp.push_str("</rpm>");
        }
        if a.main {
            dlp.push_str("<acp/>");
        }
        dlp.push_str("</dlp>");
        let mut cr = String::new();
        if matches!(o.kind, MdKind::Catalog | MdKind::ChartOfAccounts)
            && let Some((_, k)) = current.iter().find(|(id, _)| *id == table.id)
        {
            let ty = super::dlist::ref_xml_type(o);
            let mut key = String::new();
            escape(k, &mut key);
            cr = format!(
                "<cr xsi:type=\"{ty}\">{key}</cr><srs><v8:Value xsi:type=\"{ty}\">{key}</v8:Value></srs>"
            );
        }
        out.push_str(&format!("<t id=\"{}\">{cr}{dlp}</t>", table.id));
    }
    Ok(out)
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the opening of one list"
)]
fn document_list_part(
    ex: &mut Execution,
    cfg: &Configuration,
    spec: &FormSpec,
    form_text: &str,
    full_ru: &str,
    o: &MdObject,
    table: &form_model::Item,
    main: bool,
    autoform: bool,
) -> Result<String, QueryError> {
    let unobserved =
        |what: &str| QueryError::Unobserved(format!("the list of a document {}: {what}", o.name));
    let excluded = if form_of(&spec.name, o) && main {
        Vec::new()
    } else {
        excluded_commands(form_text, &table.name)
    };
    let fixed_rows = fixed_row_set(form_text, &table.name);
    let kept = |c: &str| {
        !excluded.iter().any(|e| e == c) && !(fixed_rows && ROW_SET_COMMANDS.contains(&c))
    };
    let objects = if o.kind == MdKind::BusinessProcess {
        "БизнесПроцессы"
    } else {
        "Документы"
    };
    let name = o.name.clone();
    let mut has = |right: &str, configuration: bool| -> bool {
        (|| -> Result<bool, bsl_vm::Exception> {
            let md = ex.global_property("Метаданные")?;
            let target = if configuration {
                md
            } else {
                let docs = ex.get_member(&md, objects)?;
                ex.get_member(&docs, &name)?
            };
            let v = ex.call_global(
                "ПравоДоступа",
                &mut [Arg::Val(Value::from(right)), Arg::Val(target)],
            )?;
            Ok(matches!(v, Value::Bool(true)))
        })()
        .unwrap_or(false)
    };
    let mut allowed = |command: &str| -> bool {
        kept(command)
            && super::autoitems::LIST_COMMAND_RIGHTS
                .iter()
                .filter(|c| c.command == command)
                .all(|c| super::autoitems::command_allowed(c, o.kind, &mut has))
    };
    let (can_create_item, _, can_copy) =
        super::autoitems::autoform_create_caps(cfg, o, autoform, false);
    let mut attrs: Vec<(&str, String)> =
        vec![("root", list_presentation(o)), ("al", "true".into())];
    for (k, c, cap) in [
        ("alAdd", "Create", can_create_item),
        ("alCopy", "Copy", can_copy),
        ("alDel", "Delete", true),
    ] {
        if cap && allowed(c) {
            attrs.push((k, "true".into()));
        }
    }
    if allowed("SetDeletionMark") {
        attrs.push(("alMDel", "true".into()));
        attrs.push(("alUDel", "true".into()));
    }
    if kept("Find") {
        attrs.push(("alFind", "true".into()));
    }
    if kept("SaveDynamicListSettings") {
        attrs.push(("ssfid", format!("urn:form:md:20:{}", cfg.id)));
    }
    if kept("LoadDynamicListSettings") {
        attrs.push(("lsfid", format!("urn:form:md:19:{}", cfg.id)));
    }
    attrs.push(("objk", format!("{full_ru}.{}", table.name)));
    let flags: Vec<bool> = [
        "InteractiveInsert",
        "InteractivePosting",
        "InteractivePostingRegular",
        "InteractiveUndoPosting",
        "Update",
        "InteractiveChangeOfPosted",
    ]
    .iter()
    .map(|r| has(r, false))
    .collect();
    let ref_type =
        super::dlist::generated(o, "Ref").ok_or_else(|| unobserved("no reference type"))?;
    let mut out = String::new();
    out.push_str(&format!("<t id=\"{}\">", table.id));
    let a2: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(&mut out, "dlp", &a2, false);
    if o.kind == MdKind::BusinessProcess {
        if main {
            out.push_str("<acp/>");
        }
        out.push_str("</dlp></t>");
        return Ok(out);
    }
    open(&mut out, "di", &[("di", &ref_type)], false);
    let present = object_presentation(o);
    let real_time =
        !matches!(o.prop("RealTimePosting"), Some(md_model::Value::Text(t)) if t == "Deny");
    open(
        &mut out,
        "dri",
        &document_rights_attrs(&flags, &present, postable(o), real_time),
        true,
    );
    out.push_str("</di>");
    if main {
        out.push_str("<acp/>");
    }
    out.push_str("</dlp></t>");
    Ok(out)
}

fn journal_list_part(
    cfg: &Configuration,
    spec: &FormSpec,
    form_text: &str,
    full_ru: &str,
    o: &MdObject,
    table: &form_model::Item,
    main: bool,
) -> Result<String, QueryError> {
    if !form_of(&spec.name, o) || !excluded_commands(form_text, &table.name).is_empty() {
        return Ok(String::new());
    }
    let docs: Vec<(&MdObject, String)> = super::dlist::journal_documents(cfg, o)
        .into_iter()
        .rev()
        .filter_map(|d| super::dlist::generated(d, "Ref").map(|id| (d, id)))
        .collect();
    if docs.is_empty() {
        return Ok(String::new());
    }
    let root = list_presentation(o);
    let objk = format!("{full_ru}.{}", table.name);
    let ssfid = format!("urn:form:md:20:{}", cfg.id);
    let lsfid = format!("urn:form:md:19:{}", cfg.id);
    let mut out = String::new();
    out.push_str(&format!("<t id=\"{}\">", table.id));
    open(
        &mut out,
        "dlp",
        &[
            ("root", root.as_str()),
            ("al", "true"),
            ("alAdd", "true"),
            ("alCopy", "true"),
            ("alDel", "true"),
            ("alMDel", "true"),
            ("alUDel", "true"),
            ("alFind", "true"),
            ("ssfid", &ssfid),
            ("lsfid", &lsfid),
            ("objk", &objk),
            ("ofni", "Ссылка;Ref"),
            ("ofnr", "Ссылка;Ссылка"),
            ("ttfi", "Type"),
            ("ttfr", "Тип"),
        ],
        false,
    );
    for col in o
        .children
        .iter()
        .filter(|c| c.tag == md_model::ChildTag::Column)
        .rev()
    {
        let Some(md_model::Value::RefList(refs)) = col.prop("References") else {
            continue;
        };
        let mut pairs: Vec<(&str, &str)> = Vec::new();
        for (doc, clsid) in &docs {
            for r in refs {
                let parts: Vec<&str> = r.name.split('.').collect();
                if let [
                    "Document" | "Документ",
                    doc_name,
                    "Attribute" | "Реквизит",
                    attr_name,
                ] = parts.as_slice()
                    && *doc_name == doc.name
                {
                    pairs.push((clsid.as_str(), *attr_name));
                }
            }
        }
        if !pairs.is_empty() {
            open(&mut out, "gi", &[("gn", col.name.as_str())], false);
            for (di, dn) in pairs {
                open(&mut out, "gi", &[("di", di), ("dn", dn)], true);
            }
            out.push_str("</gi>");
        }
    }
    for (doc, clsid) in &docs {
        open(&mut out, "di", &[("di", clsid.as_str())], false);
        let present = object_presentation(doc);
        open(&mut out, "dri", &dri_attrs(&present, doc), true);
        out.push_str("</di>");
    }
    if main {
        out.push_str("<acp/>");
    }
    out.push_str("</dlp></t>");
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn info_register_list_part(
    cfg: &Configuration,
    spec: &FormSpec,
    form_text: &str,
    full_ru: &str,
    o: &MdObject,
    table: &form_model::Item,
    main: bool,
    autoform: bool,
) -> String {
    if !form_of(&spec.name, o) || !excluded_commands(form_text, &table.name).is_empty() {
        return String::new();
    }
    if matches!(o.prop("WriteMode"), Some(md_model::Value::Text(m)) if m != "Independent") {
        return String::new();
    }
    let dims: Vec<&str> = o
        .children
        .iter()
        .filter(|c| c.tag == md_model::ChildTag::Dimension)
        .map(|c| c.name.as_str())
        .collect();
    let periodic = matches!(
        o.prop("InformationRegisterPeriodicity"),
        Some(md_model::Value::Text(p)) if p != "Nonperiodical"
    );
    let root = list_presentation(o);
    let objk = format!("{full_ru}.{}", table.name);
    let ssfid = format!("urn:form:md:20:{}", cfg.id);
    let lsfid = format!("urn:form:md:19:{}", cfg.id);
    let ofn = dims.first().map(|d| format!("{d};{d}"));
    let mut attrs: Vec<(&str, &str)> = vec![("root", root.as_str()), ("tis", "true")];
    if periodic {
        attrs.push(("al", "true"));
    }
    let (can_create_item, _, can_copy) =
        super::autoitems::autoform_create_caps(cfg, o, autoform, false);
    if can_create_item {
        attrs.push(("alAdd", "true"));
    }
    if can_copy {
        attrs.push(("alCopy", "true"));
    }
    attrs.extend([
        ("alDel", "true"),
        ("alFind", "true"),
        ("ssfid", &ssfid),
        ("lsfid", &lsfid),
        ("objk", &objk),
    ]);
    if let Some(ref ofn) = ofn {
        attrs.push(("ofni", ofn.as_str()));
        attrs.push(("ofnr", ofn.as_str()));
    }
    let mut out = String::new();
    out.push_str(&format!("<t id=\"{}\">", table.id));
    open(&mut out, "dlp", &attrs, false);
    for d in dims {
        el(&mut out, "rd", d);
    }
    if main {
        out.push_str("<acp/>");
    }
    out.push_str("</dlp></t>");
    out
}

fn accum_register_list_part(
    cfg: &Configuration,
    spec: &FormSpec,
    form_text: &str,
    full_ru: &str,
    o: &MdObject,
    table: &form_model::Item,
    main: bool,
) -> String {
    if !form_of(&spec.name, o) || !excluded_commands(form_text, &table.name).is_empty() {
        return String::new();
    }
    let mut recs: Vec<(String, &str)> = cfg
        .objects
        .iter()
        .filter(|d| d.kind == MdKind::Document)
        .filter(|d| match d.prop("RegisterRecords") {
            Some(md_model::Value::RefList(l)) => l.iter().any(|r| {
                r.id == Some(o.id) || r.name == format!("AccumulationRegister.{}", o.name)
            }),
            _ => false,
        })
        .filter_map(|d| super::dlist::generated(d, "Ref").map(|id| (id, d.name.as_str())))
        .collect();
    recs.sort_by(|a, b| a.0.cmp(&b.0));
    let root = list_presentation(o);
    let objk = format!("{full_ru}.{}", table.name);
    let ssfid = format!("urn:form:md:20:{}", cfg.id);
    let lsfid = format!("urn:form:md:19:{}", cfg.id);
    let mut out = String::new();
    out.push_str(&format!("<t id=\"{}\">", table.id));
    open(
        &mut out,
        "dlp",
        &[
            ("root", root.as_str()),
            ("tis", "true"),
            ("al", "true"),
            ("alFind", "true"),
            ("ssfid", &ssfid),
            ("lsfid", &lsfid),
            ("objk", &objk),
            ("ofni", "Регистратор;Recorder"),
            ("ofnr", "Регистратор;Регистратор"),
        ],
        false,
    );
    if !recs.is_empty() {
        out.push_str("<rr>");
        for (_, name) in recs {
            el(&mut out, "v8:Type", &format!("cfg:DocumentRef.{name}"));
        }
        out.push_str("</rr>");
    }
    if main {
        out.push_str("<acp/>");
    }
    out.push_str("</dlp></t>");
    out
}

#[allow(clippy::too_many_arguments)]
fn accnt_register_list_part(
    cfg: &Configuration,
    spec: &FormSpec,
    form_text: &str,
    full_ru: &str,
    o: &MdObject,
    table: &form_model::Item,
    main: bool,
    records_with_ext_dims: bool,
) -> String {
    if !form_of(&spec.name, o) || !excluded_commands(form_text, &table.name).is_empty() {
        return String::new();
    }
    let mut recs: Vec<(String, &str)> = cfg
        .objects
        .iter()
        .filter(|d| d.kind == MdKind::Document)
        .filter(|d| match d.prop("RegisterRecords") {
            Some(md_model::Value::RefList(l)) => l
                .iter()
                .any(|r| r.id == Some(o.id) || r.name == format!("AccountingRegister.{}", o.name)),
            _ => false,
        })
        .filter_map(|d| super::dlist::generated(d, "Ref").map(|id| (id, d.name.as_str())))
        .collect();
    recs.sort_by(|a, b| a.0.cmp(&b.0));
    let root = list_presentation(o);
    let objk = format!("{full_ru}.{}", table.name);
    let ssfid = format!("urn:form:md:20:{}", cfg.id);
    let lsfid = format!("urn:form:md:19:{}", cfg.id);
    let mut attrs: Vec<(&str, &str)> = vec![
        ("root", root.as_str()),
        ("tis", "true"),
        ("al", "true"),
        ("alFind", "true"),
        ("ssfid", &ssfid),
        ("lsfid", &lsfid),
        ("objk", &objk),
    ];
    if !records_with_ext_dims {
        attrs.push(("ofni", "Регистратор;Recorder"));
        attrs.push(("ofnr", "Регистратор;Регистратор"));
    }
    let mut out = String::new();
    out.push_str(&format!("<t id=\"{}\">", table.id));
    open(&mut out, "dlp", &attrs, false);
    if !recs.is_empty() {
        out.push_str("<rr>");
        for (_, name) in recs {
            el(&mut out, "v8:Type", &format!("cfg:DocumentRef.{name}"));
        }
        out.push_str("</rr>");
    }
    if main {
        out.push_str("<acp/>");
    }
    out.push_str("</dlp></t>");
    out
}

#[allow(clippy::too_many_arguments)]
fn task_list_part(
    ex: &mut Execution,
    cfg: &Configuration,
    spec: &FormSpec,
    form_text: &str,
    full_ru: &str,
    o: &MdObject,
    table: &form_model::Item,
    main: bool,
    autoform: bool,
    by_executive: bool,
) -> String {
    let excluded = if form_of(&spec.name, o) && main {
        Vec::new()
    } else {
        excluded_commands(form_text, &table.name)
    };
    let fixed_rows = fixed_row_set(form_text, &table.name);
    let kept = |c: &str| {
        !excluded.iter().any(|e| e == c) && !(fixed_rows && ROW_SET_COMMANDS.contains(&c))
    };
    let name = o.name.clone();
    let mut has = |right: &str, configuration: bool| -> bool {
        (|| -> Result<bool, bsl_vm::Exception> {
            let md = ex.global_property("Метаданные")?;
            let target = if configuration {
                md
            } else {
                let tasks = ex.get_member(&md, "Задачи")?;
                ex.get_member(&tasks, &name)?
            };
            let v = ex.call_global(
                "ПравоДоступа",
                &mut [Arg::Val(Value::from(right)), Arg::Val(target)],
            )?;
            Ok(matches!(v, Value::Bool(true)))
        })()
        .unwrap_or(false)
    };
    let mut allowed = |command: &str| -> bool {
        kept(command)
            && super::autoitems::LIST_COMMAND_RIGHTS
                .iter()
                .filter(|c| c.command == command)
                .all(|c| super::autoitems::command_allowed(c, MdKind::Task, &mut has))
    };
    let (can_create_item, _, can_copy) =
        super::autoitems::autoform_create_caps(cfg, o, autoform, false);
    let mut attrs: Vec<(&str, String)> =
        vec![("root", list_presentation(o)), ("al", "true".into())];
    for (k, c, cap) in [
        ("alAdd", "Create", can_create_item),
        ("alCopy", "Copy", can_copy),
        ("alDel", "Delete", true),
    ] {
        if cap && !by_executive && allowed(c) {
            attrs.push((k, "true".into()));
        }
    }
    if !by_executive && allowed("SetDeletionMark") {
        attrs.push(("alMDel", "true".into()));
        attrs.push(("alUDel", "true".into()));
    }
    if kept("Find") {
        attrs.push(("alFind", "true".into()));
    }
    if kept("SaveDynamicListSettings") {
        attrs.push(("ssfid", format!("urn:form:md:20:{}", cfg.id)));
    }
    if kept("LoadDynamicListSettings") {
        attrs.push(("lsfid", format!("urn:form:md:19:{}", cfg.id)));
    }
    attrs.push(("objk", format!("{full_ru}.{}", table.name)));
    let mut out = String::new();
    out.push_str(&format!("<t id=\"{}\">", table.id));
    let a2: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(&mut out, "dlp", &a2, false);
    if main {
        out.push_str("<acp/>");
    }
    out.push_str("</dlp></t>");
    out
}

const ROW_SET_COMMANDS: [&str; 4] = ["Create", "Copy", "Delete", "SetDeletionMark"];

fn fixed_row_set(form_text: &str, name: &str) -> bool {
    xml_tree::parse(form_text.trim_start_matches('\u{feff}')).is_ok_and(|d| {
        d.descendants()
            .filter(|n| n.tag_name().name() == "Table" && n.attribute("name") == Some(name))
            .any(|n| {
                n.children()
                    .any(|c| c.tag_name().name() == "ChangeRowSet" && c.text() == Some("false"))
            })
    })
}

fn form_of(form: &str, o: &MdObject) -> bool {
    let mut parts = form.split('.');
    let (Some(word), Some(name)) = (parts.next(), parts.next()) else {
        return false;
    };
    let kind = match o.kind {
        MdKind::Catalog => ["Справочник", "Catalog"],
        MdKind::ChartOfCharacteristicTypes => {
            ["ПланВидовХарактеристик", "ChartOfCharacteristicTypes"]
        }
        MdKind::ChartOfAccounts => ["ПланСчетов", "ChartOfAccounts"],
        MdKind::Document => ["Документ", "Document"],
        MdKind::DocumentJournal => ["ЖурналДокументов", "DocumentJournal"],
        MdKind::InformationRegister => ["РегистрСведений", "InformationRegister"],
        MdKind::AccumulationRegister => ["РегистрНакопления", "AccumulationRegister"],
        MdKind::AccountingRegister => ["РегистрБухгалтерии", "AccountingRegister"],
        MdKind::Task => ["Задача", "Task"],
        MdKind::BusinessProcess => ["БизнесПроцесс", "BusinessProcess"],
        _ => return false,
    };
    kind.iter()
        .any(|k| bsl_prim::fold_name(k) == bsl_prim::fold_name(word))
        && bsl_prim::fold_name(name) == bsl_prim::fold_name(&o.name)
}

fn excluded_commands(text: &str, table: &str) -> Vec<String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.descendants()
        .find(|n| n.has_tag_name("Table") && n.attribute("name") == Some(table))
        .and_then(|t| {
            t.children()
                .find(|c| c.is_element() && c.tag_name().name() == "CommandSet")
        })
        .map(|cs| {
            cs.children()
                .filter(|c| c.has_tag_name("ExcludedCommand"))
                .filter_map(|c| c.text().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn el(out: &mut String, name: &str, text: &str) {
    leaf(out, name, &[], text);
}

const COLUMN_ENUMERATIONS: &[(&str, bool)] = &[
    ("AccountType", true),
    ("AccountingRecordType", true),
    ("AccumulationRecordType", true),
    ("AnalysisDataType", true),
    ("AssociationRulesDataSourceType", true),
    ("AssociationRulesPruneType", true),
    ("AutoTimeMode", false),
    ("CalculationRegisterPeriodType", false),
    ("ChartBoundaryDetectionMethod", false),
    ("ChartColorPalette", false),
    ("ChartGridLinesShowMode", false),
    ("ChartLabelLocation", false),
    ("ChartLabelsOrientation", false),
    ("ChartLegendPlacement", false),
    ("ChartMarkerType", false),
    ("ChartPlotAreaPlacement", false),
    ("ChartReferenceBandBorderPosition", false),
    ("ChartReferenceLinePosition", false),
    ("ChartScaleLabelLocation", false),
    ("ChartScaleLocation", false),
    ("ChartScaleMarkLocation", false),
    ("ChartScaleTitlePlacement", false),
    ("ChartScaleTitleTextSource", false),
    ("ChartSeriesGraphicalRepresentationType", false),
    ("ChartSeriesStackType", false),
    ("ChartTitleAreaPlacement", false),
    ("ChartTrendlineApproximationType", false),
    ("ChartTrendlineFactor", false),
    ("ChartType", false),
    ("ChartValueEditState", false),
    ("ChartValuesEditMode", false),
    ("ClientConnectionSpeed", false),
    ("ClusterizationMethod", true),
    ("ComparisonType", false),
    ("DataAnalysisAssociationRulesOrderType", true),
    ("DataAnalysisColumnTypeAssociationRules", true),
    ("DataAnalysisColumnTypeClusterization", true),
    ("DataAnalysisColumnTypeDecisionTree", true),
    ("DataAnalysisColumnTypeSequentialPatterns", true),
    ("DataAnalysisColumnTypeSummaryStatistics", true),
    ("DataAnalysisDistanceMetricType", true),
    ("DataAnalysisNumericValueUseType", true),
    ("DataAnalysisResultTableFillType", true),
    ("DataAnalysisSequentialPatternsOrderType", true),
    ("DataAnalysisStandardizationType", true),
    ("DataAnalysisTimeIntervalUnitType", true),
    ("DataCompositionAttributesPlacement", false),
    ("DataCompositionChartLegendPlacement", false),
    ("DataCompositionComparisonType", false),
    ("DataCompositionFieldPlacement", false),
    ("DataCompositionFieldsTitleType", false),
    ("DataCompositionFilterApplicationType", false),
    ("DataCompositionFilterItemsGroupType", false),
    ("DataCompositionGroupFieldsPlacement", false),
    ("DataCompositionGroupPlacement", false),
    ("DataCompositionGroupTemplateType", false),
    ("DataCompositionGroupType", false),
    ("DataCompositionGroupUseVariant", false),
    ("DataCompositionPeriodAdditionType", false),
    ("DataCompositionResourcesAutoPosition", false),
    ("DataCompositionResourcesPlacement", false),
    ("DataCompositionResourcesPlacementInChart", false),
    ("DataCompositionSettingsItemState", false),
    ("DataCompositionSettingsItemViewMode", false),
    ("DataCompositionSettingsViewMode", false),
    ("DataCompositionSortDirection", false),
    ("DataCompositionTextOutputType", false),
    ("DataCompositionTextPlacementType", false),
    ("DataCompositionTotalPlacement", false),
    ("DecisionTreeSimplificationType", true),
    ("DocumentPostingMode", false),
    ("DocumentWriteMode", false),
    ("FillChecking", false),
    ("GanttChartIntervalTextRepresentation", false),
    ("GanttChartTextPlacementType", false),
    ("HorizontalAlign", true),
    ("MessageStatus", false),
    ("PivotChartType", false),
    ("PredictionModelColumnType", true),
    ("ShowChartScaleTitle", false),
    ("ShowInChart", false),
    ("ShowInChartLegend", false),
    ("ShowInGanttChart", false),
    ("SizeChangeMode", true),
    ("SliceUse", false),
    ("StandardBeginningDateVariant", false),
    ("StandardPeriodVariant", false),
    ("StockChartUsedPointValue", false),
    ("UsedChartValuesAxis", false),
    ("VerticalAlign", true),
];

const WIRE_NAMES: &[(&str, &str, &str)] = &[
    ("ChartLabelLocation", "TopLeft", "LeftTop"),
    ("ChartLabelLocation", "BottomLeft", "LeftBottom"),
    ("ChartLabelLocation", "TopRight", "RightTop"),
    ("ChartLabelLocation", "BottomRight", "RightBottom"),
    (
        "ChartLabelLocation",
        "TopAndLeftSpecified",
        "LeftAndTopSpecified",
    ),
    ("ChartValueEditState", "Finished", "Completed"),
    ("ChartValueEditState", "NotFinished", "InProgress"),
];

pub(crate) fn column_enumeration(t: bsl_vm::TypeId) -> Option<(&'static str, bool)> {
    static BY_TYPE: std::sync::OnceLock<
        std::collections::HashMap<bsl_vm::TypeId, (&'static str, bool)>,
    > = std::sync::OnceLock::new();
    BY_TYPE
        .get_or_init(|| {
            COLUMN_ENUMERATIONS
                .iter()
                .filter_map(|e| {
                    let t = platform_catalog::catalog().find_type(e.0)?;
                    Some((bsl_vm::TypeId::of_catalog(t), *e))
                })
                .collect()
        })
        .get(&t)
        .copied()
}

fn enumeration_name(v: &Value) -> Option<&'static str> {
    let e = bsl_stdlib::enums::as_enum_value(v)?;
    let (ty, _) = column_enumeration(bsl_vm::TypeId::of_catalog(e.type_idx()))?;
    let name = e.name_en();
    WIRE_NAMES
        .iter()
        .find(|(t, n, _)| *t == ty && *n == name)
        .map_or(Some(name), |(_, _, wire)| Some(*wire))
}

pub(crate) fn value_text(ex: &mut Execution, v: &Value) -> Result<Option<String>, QueryError> {
    Ok(Some(match v {
        Value::Undefined | Value::Null => return Ok(None),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.to_string_lossy(),
        Value::Object(_) if dcs_objects::field_path(v).is_some() => {
            dcs_objects::field_path(v).unwrap_or_default()
        }
        Value::Object(_) if dcs_objects::enum_lexical(v).is_some() => {
            dcs_objects::enum_lexical(v).unwrap_or_default().to_string()
        }
        Value::Object(_) if enumeration_name(v).is_some() => {
            enumeration_name(v).unwrap_or_default().to_string()
        }
        Value::Date(_) | Value::Object(_) | Value::Type(_) => {
            let s = match ex.call_global("XMLСтрока", &mut [Arg::Val(v.clone())]) {
                Ok(s) => s,
                Err(e) => {
                    let ty = match crate::opaque::type_name(v) {
                        Some(t) => t.to_string(),
                        None => ex
                            .call_global("ТипЗнч", &mut [Arg::Val(v.clone())])
                            .and_then(|t| ex.present(&t))
                            .map(|t| t.to_string_lossy())
                            .unwrap_or_default(),
                    };
                    return Err(QueryError::Unobserved(format!(
                        "a value of the form data ({ty}): {}",
                        crate::proto::exc_text(&e)
                    )));
                }
            };
            match s {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            }
        }
    }))
}

pub(crate) fn is_of(v: &Value, name: &str) -> bool {
    platform_catalog::catalog()
        .find_type(name)
        .is_some_and(|t| v.type_id() == bsl_vm::TypeId::of_catalog(t))
}

pub(crate) fn formatted_markup(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    let refuse = |what: &str| {
        QueryError::Unobserved(format!(
            "a value of the form data (Форматированная строка): {what}"
        ))
    };
    let text = ex
        .call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])
        .map_err(|e| refuse(&crate::proto::exc_text(&e)))?;
    let text = match text {
        Value::String(s) => s.to_string_lossy(),
        _ => return Err(refuse("no internal text")),
    };
    let start = text.find(",1,\"").ok_or_else(|| refuse(&text))? + 4;
    let mut out = String::new();
    let mut chars = text[start..].chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if chars.peek() == Some(&'"') {
                chars.next();
                out.push('"');
                continue;
            }
            return Ok(out);
        }
        out.push(c);
    }
    Err(refuse(&text))
}

const FD: &str = "http://v8.1c.ru/8.2/data/formatted-document-internal";

fn sheet_key(ex: &mut Execution, fid: Option<&str>) -> Result<(String, [u8; 16]), QueryError> {
    let mut uuid = || {
        ex.construct_by_name("УникальныйИдентификатор", &mut [])
            .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))
    };
    let id = match fid {
        Some(f) => f.to_owned(),
        None => bsl_stdlib::values::uuid_bytes(&uuid()?)
            .map(|b| guid_text(&b))
            .unwrap_or_default(),
    };
    let bytes = bsl_stdlib::values::uuid_bytes(&uuid()?).unwrap_or_default();
    Ok((id, bytes))
}

#[derive(Clone, Copy)]
pub(crate) enum SheetPlace<'a> {
    Query(&'a str),
    CallData(&'a str),
    Synch(&'a str),
    CallSnapshot(&'a str),
    CallChanged(&'a str),
    Composed(&'a str),
    Standard,
    Variant,
    CallUnchanged,
    Other,
}

pub(crate) fn write_sheet_at(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    place: SheetPlace<'_>,
) -> Result<bool, QueryError> {
    if let Some(doc) = crate::opaque::sheet(v) {
        let height = ex.get_member(&doc, "ВысотаТаблицы").map_err(|e| {
            QueryError::Unobserved(format!("ВысотаТаблицы: {}", crate::proto::exc_text(&e)))
        })?;
        if !matches!(&height, Value::Number(n) if n.is_zero()) {
            return write_sheet_at(out, ex, &doc, place);
        }
    }
    if sheet_doc::is_document(v) {
        let map_err = |e| {
            QueryError::Unobserved(format!(
                "a value of the form data (Табличный документ): {}",
                crate::proto::exc_text(&e)
            ))
        };
        match place {
            SheetPlace::Query(fid) => {
                let (id, bytes) = sheet_key(ex, Some(fid))?;
                let xml = sheet_doc::to_form_xml_with(
                    ex,
                    v,
                    &id,
                    &bytes,
                    3,
                    &mut crate::chart::write_drawing_object,
                )
                .map_err(map_err)?
                .unwrap_or_default();
                out.push_str(&xml);
            }
            SheetPlace::CallData(fid) => {
                let (id, bytes) = sheet_key(ex, Some(fid))?;
                let xml = sheet_doc::to_call_data_xml(
                    ex,
                    v,
                    &id,
                    &bytes,
                    3,
                    &mut crate::chart::write_drawing_object,
                )
                .map_err(map_err)?
                .unwrap_or_default();
                out.push_str(&xml);
            }
            SheetPlace::Synch(fid) => {
                let (id, bytes) = sheet_key(ex, Some(fid))?;
                let xml = sheet_doc::to_synch_xml(
                    ex,
                    v,
                    &id,
                    &bytes,
                    3,
                    &mut crate::chart::write_drawing_object,
                )
                .map_err(map_err)?
                .unwrap_or_default();
                out.push_str(&xml);
            }
            SheetPlace::CallSnapshot(fid) => {
                let xml = sheet_doc::to_form_xml(ex, v, fid, &[0; 16], 3)
                    .map_err(map_err)?
                    .unwrap_or_default();
                out.push_str(&xml);
            }
            SheetPlace::CallChanged(fid) | SheetPlace::Composed(fid) => {
                let (id, bytes) = sheet_key(ex, Some(fid))?;
                let xml = sheet_doc::to_call_changes_xml_with(
                    ex,
                    v,
                    &id,
                    &bytes,
                    6,
                    &mut crate::chart::write_drawing_object,
                )
                .map_err(map_err)?
                .unwrap_or_default();
                out.push_str(&xml);
            }
            SheetPlace::CallUnchanged | SheetPlace::Standard | SheetPlace::Variant => {
                out.push_str(sheet_doc::EMPTY_CALL_CHANGES);
            }
            SheetPlace::Other => {
                return Err(QueryError::Unobserved(
                    "a value of the form data (Табличный документ): a filled document outside the answer of query".into(),
                ));
            }
        }
        return Ok(true);
    }
    if crate::opaque::type_name(v) == Some("mxl:SpreadsheetDocument") {
        match place {
            SheetPlace::CallSnapshot(_) => out.push_str("<empty-sheet/>"),
            SheetPlace::CallUnchanged | SheetPlace::Standard | SheetPlace::Variant => {
                out.push_str(sheet_doc::EMPTY_CALL_CHANGES)
            }
            SheetPlace::Query(fid)
            | SheetPlace::Synch(fid)
            | SheetPlace::CallChanged(fid)
            | SheetPlace::Composed(fid) => {
                write_empty_sheet(out, ex, Some(fid))?;
            }
            SheetPlace::CallData(fid) => {
                let mut empty = String::new();
                write_empty_sheet(&mut empty, ex, Some(fid))?;
                out.push_str(&empty.replacen(
                    "><sd:distributedKey>",
                    " xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\"><sd:distributedKey>",
                    1,
                ));
            }
            SheetPlace::Other => write_empty_sheet(out, ex, None)?,
        }
        return Ok(true);
    }
    Ok(false)
}

fn write_sheet(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    fid: Option<&str>,
) -> Result<bool, QueryError> {
    write_sheet_at(out, ex, v, fid.map_or(SheetPlace::Other, SheetPlace::Query))
}

pub(crate) fn write_empty_sheet(
    out: &mut String,
    ex: &mut Execution,
    fid: Option<&str>,
) -> Result<(), QueryError> {
    let (id, bytes) = sheet_key(ex, fid)?;
    let key = sheet_doc::form_xml::distributed_key(&id, &bytes);
    out.push_str(
        "<uo:v xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:sd=\"http://v8.1c.ru/8.2/data/spreadsheet\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\"><sd:distributedKey>",
    );
    out.push_str(&key);
    out.push_str(
        "</sd:distributedKey><sd:columns><sd:size>0</sd:size></sd:columns><sd:rowsItem><sd:index>0</sd:index><sd:row>\
<sd:empty>true</sd:empty></sd:row></sd:rowsItem><sd:defaultFormatIndex>1</sd:defaultFormatIndex><sd:vgRows>0</sd:vgRows>\
<sd:format><sd:width>72</sd:width></sd:format></uo:v>",
    );
    Ok(())
}

fn guid_text(b: &[u8; 16]) -> String {
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

fn write_document(out: &mut String, id: &str, paras: &[bsl_stdlib::FdParagraph]) {
    const STYLE: &str = "<styl><lineHeight xsi:type=\"xs:decimal\">1.15</lineHeight><txtAlign>Left</txtAlign></styl>";
    out.push_str(&format!("<uo:v><id xmlns=\"{FD}\">"));
    escape(id, out);
    out.push_str(&format!("</id><document xmlns=\"{FD}\">"));
    if paras.is_empty() {
        out.push_str("<body/>");
    } else {
        out.push_str("<body>");
        for p in paras {
            out.push_str("<childNodes xsi:type=\"FDOMParagraph\">");
            out.push_str(STYLE);
            match p {
                bsl_stdlib::FdParagraph::Text(text) => {
                    out.push_str("<childNodes xsi:type=\"FDOMText\"><textContent>");
                    for c in text.chars() {
                        match c {
                            '&' => out.push_str("&amp;"),
                            '<' => out.push_str("&lt;"),
                            '>' => out.push_str("&gt;"),
                            c => out.push(c),
                        }
                    }
                    out.push_str("</textContent></childNodes>");
                }
                bsl_stdlib::FdParagraph::Break => {
                    out.push_str("<childNodes xsi:type=\"FDOMBreak\"/>")
                }
            }
            out.push_str("</childNodes>");
        }
        out.push_str("</body>");
    }
    out.push_str(
        "<clsLst xsi:type=\"FDOMFontClass\" name=\"AbsoluteFont\"><styl>\
<fontFamily>'Almarai', Arial, sans-serif</fontFamily><fontSize>10pt</fontSize><fontStyle>Normal</fontStyle>\
<fontWeight>Normal</fontWeight><textDecorations xsi:type=\"xs:string\">None</textDecorations></styl><font faceName=\"\" \
height=\"0\" bold=\"false\" italic=\"false\" underline=\"false\" strikeout=\"false\" kind=\"Absolute\" scale=\"100\"/>\
</clsLst><fpid>0</fpid></document></uo:v>",
    );
}

fn write_html_document(
    out: &mut String,
    id: &str,
    paras: &[bsl_stdlib::formatted_html::Paragraph],
) {
    fn text(out: &mut String, t: &str) {
        out.push_str("<childNodes xsi:type=\"FDOMText\"><textContent>");
        for c in t.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                c => out.push(c),
            }
        }
        out.push_str("</textContent></childNodes>");
    }
    out.push_str(&format!("<uo:v><id xmlns=\"{FD}\">"));
    escape(id, out);
    out.push_str(&format!("</id><document xmlns=\"{FD}\">"));
    if paras.is_empty() {
        out.push_str("<body/>");
    } else {
        out.push_str("<body>");
        for p in paras {
            if p.is_empty() {
                out.push_str("<childNodes xsi:type=\"FDOMParagraph\"/>");
                continue;
            }
            out.push_str("<childNodes xsi:type=\"FDOMParagraph\">");
            for r in p {
                if r.is_break() {
                    out.push_str("<childNodes xsi:type=\"FDOMBreak\"/>");
                } else if r.bold {
                    out.push_str(
                        "<childNodes xsi:type=\"FDOMFormattedBlock\"><styl><fontWeight>Bold</fontWeight></styl>",
                    );
                    text(out, &r.text);
                    out.push_str("</childNodes>");
                } else {
                    text(out, &r.text);
                }
            }
            out.push_str("</childNodes>");
        }
        out.push_str("</body>");
    }
    out.push_str(
        "<clsLst xsi:type=\"FDOMFontClass\" name=\"AbsoluteFont\"><styl>\
<fontFamily>'Almarai', Arial, sans-serif</fontFamily><fontSize>10pt</fontSize><fontStyle>Normal</fontStyle>\
<fontWeight>Normal</fontWeight><textDecorations xsi:type=\"xs:string\">None</textDecorations></styl><font faceName=\"\" \
height=\"0\" bold=\"false\" italic=\"false\" underline=\"false\" strikeout=\"false\" kind=\"Absolute\" scale=\"100\"/>\
</clsLst><fpid>0</fpid></document></uo:v>",
    );
}

pub(crate) fn first_added_id(root: &[super::descr::Field]) -> i64 {
    root.iter()
        .filter_map(|f| f.id.parse::<i64>().ok())
        .max()
        .map_or(0, |m| m + 1)
}

pub(crate) fn opening_changes(form: &crate::ServerFormObject) -> u64 {
    form.attribute_changes().uo_first.unwrap_or(0)
}

pub(crate) fn opening_counters(form: &crate::ServerFormObject) -> super::call::Counters {
    let seq = opening_changes(form);
    super::call::Counters {
        sin: u64::from(seq > 0),
        seq,
        desc: 0,
        desc_seq: 0,
        anew: false,
    }
}

pub(crate) fn add_changed_columns(
    descr: &mut super::descr::Descr,
    cfg: &md_model::Configuration,
    ex: &mut Execution,
    form: &crate::ServerForm,
) -> Result<CodeColumns, QueryError> {
    let (added, columns) = {
        let c = form.form.attribute_changes();
        (c.added.clone(), c.columns.clone())
    };
    add_columns(descr, cfg, ex, &added, &columns)
}

pub(crate) fn add_columns(
    descr: &mut super::descr::Descr,
    cfg: &md_model::Configuration,
    ex: &mut Execution,
    added: &[crate::AddedAttribute],
    columns: &[crate::form::AddedColumn],
) -> Result<CodeColumns, QueryError> {
    let mut tables = Vec::new();
    for a in added.iter().filter(|a| a.table) {
        let name = format!("root.{}", a.name);
        let item = format!("{name}.item");
        descr.structures.push(super::descr::Structure {
            name: item.clone(),
            fields: Vec::new(),
        });
        descr.collections.push(super::descr::Collection {
            name,
            item,
            line_no: None,
        });
        tables.push(a.name.clone());
    }
    let mut out: Vec<ChangedRows> = Vec::new();
    let mut firsts: Vec<(String, i64)> = Vec::new();
    for c in columns {
        let name = format!("root.{}.item", c.path);
        let Some(s) = descr
            .structures
            .iter_mut()
            .find(|s| crate::names::same(&s.name, &name))
        else {
            return Err(QueryError::Unobserved(format!(
                "a column added to {}, not a table of the description",
                c.path
            )));
        };
        let name = s.name.clone();
        let source = s
            .fields
            .iter()
            .position(|f| f.id == super::descr::SOURCE_LINE_ID);
        let suffix = source.map_or(String::new(), |_| {
            format!(":{}", super::descr::ADDED_COLUMN)
        });
        let first = match firsts.iter().find(|(n, _)| crate::names::same(n, &name)) {
            Some((_, first)) => *first,
            None => {
                let first = (s.fields.iter())
                    .filter_map(|f| f.id.strip_suffix(suffix.as_str())?.parse::<i64>().ok())
                    .max()
                    .map_or(1, |m| m + 1);
                firsts.push((name.clone(), first));
                first
            }
        };
        let next = first + c.number;
        let read_only = !s.fields.is_empty() && s.fields.iter().all(|f| f.read_only);
        let ty = super::descr::added_type(cfg, ex, &c.types).map_err(|e| match e {
            DescrError::UnknownForm => QueryError::Unobserved("the type of an added column".into()),
            DescrError::Unobserved(w) => QueryError::Unobserved(w),
        })?;
        let field = super::descr::Field {
            id: format!("{next}{suffix}"),
            name: Some(c.name.clone()),
            name_ru: None,
            read_only,
            ty: super::descr::FieldKind::Value(ty),
        };
        let copy = field.clone();
        s.fields.insert(source.unwrap_or(s.fields.len()), field);
        if tables.iter().any(|t| crate::names::same(t, &c.path)) {
            continue;
        }
        match out.iter_mut().find(|r| r.name == name) {
            Some(r) => r.added.push(copy),
            None => out.push(ChangedRows {
                name,
                added: vec![copy],
                source_line: source.is_some(),
            }),
        }
    }
    Ok(CodeColumns {
        changed: out,
        tables,
    })
}

pub(crate) fn opening_description_seq(tables_added: bool) -> u64 {
    1 + u64::from(tables_added)
}

pub(crate) struct ChangedRows {
    pub(crate) name: String,
    pub(crate) added: Vec<super::descr::Field>,
    pub(crate) source_line: bool,
}

pub(crate) struct CodeColumns {
    pub(crate) changed: Vec<ChangedRows>,
    pub(crate) tables: Vec<String>,
}

pub(crate) fn write_attribute_changes(
    out: &mut String,
    ex: &mut Execution,
    cfg: &md_model::Configuration,
    form: &crate::ServerForm,
    descr: &super::descr::Descr,
    code: &CodeColumns,
) -> Result<Vec<(String, super::descr::FieldKind)>, QueryError> {
    let root = &descr
        .structure("root")
        .ok_or_else(|| QueryError::Unobserved("the root of the description".into()))?
        .fields;
    let columns = &code.changed;
    let changes = form.form.attribute_changes();
    let (added, removed) = (changes.added.clone(), changes.removed.clone());
    let called = changes.uo_first.is_some();
    drop(changes);
    let mut types = Vec::new();
    let uo = opening_changes(&form.form);
    if added.is_empty() && removed.is_empty() && columns.is_empty() {
        if called {
            let (sin, seq) = (u64::from(uo > 0).to_string(), uo.to_string());
            let a = [("sin", "0"), ("seq", "0"), ("sinUo", &sin), ("seqUo", &seq)];
            leaf(out, "pdchs", &a, "");
        }
        return Ok(types);
    }
    let first = first_added_id(root);
    out.push_str("<pdchs sin=\"1\" seq=\"");
    out.push_str(&opening_description_seq(!code.tables.is_empty()).to_string());
    out.push_str("\" sinUo=\"");
    out.push_str(if uo > 0 { "1" } else { "0" });
    out.push_str("\" seqUo=\"");
    out.push_str(&uo.to_string());
    out.push_str("\">");
    if !code.tables.is_empty() {
        out.push_str("<uo:added>");
        for t in &code.tables {
            let item = format!("root.{t}.item");
            let fields = descr
                .structure(&item)
                .map(|s| s.fields.as_slice())
                .unwrap_or(&[]);
            if fields.is_empty() {
                leaf(out, "uo:structure", &[("name", &item)], "");
            } else {
                open(out, "uo:structure", &[("name", &item)], false);
                for f in fields {
                    let super::descr::FieldKind::Value(ty) = &f.ty else {
                        continue;
                    };
                    let name = f.name.clone().unwrap_or_default();
                    open(out, "uo:field", &[("id", &f.id), ("name", &name)], false);
                    super::descr::type_element(out, ty);
                    end(out, "uo:field");
                }
                end(out, "uo:structure");
            }
            let name = format!("root.{t}");
            leaf(
                out,
                "uo:collection",
                &[("name", &name), ("maxCount", "-1"), ("itemType", &item)],
                "",
            );
        }
        out.push_str("</uo:added>");
    }
    for rows in columns {
        open(out, "uo:changed", &[("name", &rows.name)], false);
        for f in &rows.added {
            let super::descr::FieldKind::Value(t) = &f.ty else {
                continue;
            };
            let name = f.name.clone().unwrap_or_default();
            let mut a: Vec<(&str, &str)> = vec![("id", &f.id), ("name", &name)];
            if f.read_only {
                a.push(("imode", "r"));
            }
            open(out, "uo:added", &a, false);
            super::descr::type_element(out, t);
            end(out, "uo:added");
        }
        if rows.source_line {
            let id = super::descr::SOURCE_LINE_ID;
            let a = [
                ("id", id),
                ("name", "SourceLineNumber"),
                ("nameRu", "ИсходныйНомерСтроки"),
                ("mode", "r"),
                ("imode", "r"),
            ];
            open(out, "uo:added", &a, false);
            super::descr::type_element(out, &super::descr::FieldType::number(0, 0, false));
            end(out, "uo:added");
            leaf(out, "uo:removed", &[], id);
        }
        end(out, "uo:changed");
    }
    if added.is_empty() && removed.is_empty() {
        out.push_str("</pdchs>");
        return Ok(types);
    }
    out.push_str("<uo:changed name=\"root\">");
    for a in &added {
        let next = first + a.number;
        let name = &a.name;
        if code.tables.contains(name) {
            let id = next.to_string();
            let path = format!("root.{name}");
            open(out, "uo:added", &[("id", &id), ("name", name)], false);
            leaf(out, "uo:type", &[("object", "true"), ("name", &path)], "");
            end(out, "uo:added");
            types.push((name.clone(), super::descr::FieldKind::Object(path)));
            continue;
        }
        if bsl_stdlib::type_description_of(&a.types).is_some_and(|td| {
            (td.types().iter())
                .any(|t| column_enumeration(*t).is_some_and(|(_, attribute)| !attribute))
        }) {
            return Err(QueryError::Unobserved(
                "the type of an added attribute".into(),
            ));
        }
        let field = super::descr::added_type(cfg, ex, &a.types).map_err(|e| match e {
            DescrError::UnknownForm => {
                QueryError::Unobserved("the type of an added attribute".into())
            }
            DescrError::Unobserved(w) => QueryError::Unobserved(w),
        })?;
        let id = next.to_string();
        open(out, "uo:added", &[("id", &id), ("name", name)], false);
        super::descr::type_element(out, &field);
        end(out, "uo:added");
        types.push((name.clone(), super::descr::FieldKind::Value(field)));
    }
    for name in &removed {
        if let Some(f) = root
            .iter()
            .find(|f| f.name.as_deref() == Some(name.as_str()))
        {
            leaf(out, "uo:removed", &[], &f.id);
        }
    }
    out.push_str("</uo:changed></pdchs>");
    Ok(types)
}

fn write_record_key(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    typed: bool,
) -> Result<bool, QueryError> {
    let Some(fields) = crate::data::record_key_fields(ex, v) else {
        return Ok(false);
    };
    let refused = |e: Exception| {
        QueryError::Unobserved(format!(
            "a record key of the form data: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let fields = fields.map_err(refused)?;
    if typed {
        let name = (ex.runtime().types().app_type(v.type_id()))
            .map(|i| i.name_en.clone())
            .ok_or_else(|| QueryError::Unobserved("the type of a record key".into()))?;
        if appobj::is_empty_record_key(v) {
            out.push_str(&format!("<uo:v xsi:type=\"cfg:{name}\"/>"));
            return Ok(true);
        }
        out.push_str(&format!("<uo:v xsi:type=\"cfg:{name}\">"));
    } else {
        out.push_str("<uo:v>");
    }
    for (en, _, value, xsi) in fields {
        if matches!(value, Value::Undefined) {
            out.push_str(&format!("<cfg:{en} xsi:nil=\"true\"/>"));
            continue;
        }
        let text = value_text(ex, &value)?.unwrap_or_default();
        let ty = xsi
            .map(|t| format!(" xsi:type=\"{t}\""))
            .unwrap_or_default();
        if text.is_empty() {
            out.push_str(&format!("<cfg:{en}{ty}/>"));
        } else {
            out.push_str(&format!("<cfg:{en}{ty}>"));
            escape(&text, out);
            out.push_str(&format!("</cfg:{en}>"));
        }
    }
    out.push_str("</uo:v>");
    Ok(true)
}

pub(crate) fn write_value(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
) -> Result<(), QueryError> {
    if let Value::Number(_) | Value::String(_) | Value::Bool(_) = v {
        match value_text(ex, v)?.unwrap_or_default() {
            t if t.is_empty() => out.push_str("<uo:v/>"),
            t => {
                out.push_str("<uo:v>");
                escape(&t, out);
                out.push_str("</uo:v>");
            }
        }
        return Ok(());
    }
    if is_collection(v) {
        return write_xdto_typed(out, ex, v);
    }
    if let Some(id) = crate::opaque::document_id(v) {
        match crate::opaque::document_paragraphs(v) {
            Some(paras)
                if paras.iter().flatten().any(|r| {
                    r.text.chars().any(|c| {
                        c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{7f}'..='\u{9f}')
                    })
                }) =>
            {
                return Err(QueryError::Unobserved(
                    "a value of the form data (Форматированный документ): a control character"
                        .into(),
                ));
            }
            Some(paras) => write_html_document(out, id, &paras),
            None => write_document(out, id, &[]),
        }
        return Ok(());
    }
    if write_period(out, ex, v, false)? {
        return Ok(());
    }
    if is_of(v, "ВидСчета")
        && let Some(e) = bsl_stdlib::enums::as_enum_value(v)
        && let Some(value) = platform_catalog::catalog()
            .type_info(e.type_idx())
            .values
            .get(e.index())
    {
        el(out, "uo:v", &value.name_en);
        return Ok(());
    }
    if is_of(v, "РасписаниеРегламентногоЗадания") {
        let (p, decl) = own_prefix("ent", "http://v8.1c.ru/8.1/data/enterprise");
        out.push_str(&format!("<uo:v{decl} xsi:type=\"{p}:JobSchedule\""));
        write_job_schedule(out, ex, v, "uo:v", &p)?;
        return Ok(());
    }
    if bsl_stdlib::formatted_document_made_by_code(v) {
        return Err(QueryError::Unobserved(
            "a value of the form data (Форматированный документ): a document made by the code"
                .into(),
        ));
    }
    if is_of(v, "ФорматированныйДокумент") {
        let (id, paras) = bsl_stdlib::stored_formatted_document(v).ok_or_else(|| {
            QueryError::Unobserved(
                "a value of the form data (Форматированный документ): another shape".into(),
            )
        })?;
        if paras
            .iter()
            .any(|p| matches!(p, bsl_stdlib::FdParagraph::Text(t) if t.is_empty()))
        {
            return Err(QueryError::Unobserved(
                "a value of the form data (Форматированный документ): an empty run".into(),
            ));
        }
        write_document(out, &id, &paras);
        return Ok(());
    }
    if is_of(v, "ФорматированнаяСтрока") {
        let markup = formatted_markup(ex, v)?;
        if markup.is_empty() {
            out.push_str("<uo:v/>");
        } else {
            out.push_str("<uo:v>");
            escape(&markup, out);
            out.push_str("</uo:v>");
        }
        return Ok(());
    }
    if write_sheet(out, ex, v, None)? {
        return Ok(());
    }
    if is_of(v, "DataCompositionFilterItem") || is_of(v, "DataCompositionSettingsParameterValue") {
        return write_dcs_item(out, ex, v);
    }
    if let Some(text) = dcs_objects::id_text(v) {
        out.push_str(
            "<uo:v xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xsi:type=\"dcscor:ID\">",
        );
        escape(&text, out);
        out.push_str("</uo:v>");
        return Ok(());
    }
    if write_record_key(out, ex, v, false)? {
        return Ok(());
    }
    if crate::chart::is_chart(v) {
        match crate::chart::write_xdto(ex, v, value_depth()) {
            Some(xml) => out.push_str(&xml),
            None => out.push_str("<uo:v/>"),
        }
        return Ok(());
    }
    if let Some(e) = bsl_stdlib::enums::as_enum_value(v)
        && platform_catalog::catalog()
            .types()
            .get(usize::from(e.type_idx().0))
            .is_some_and(|t| t.name_en == "AccumulationRecordType")
    {
        out.push_str("<uo:v>");
        escape(e.name_en(), out);
        out.push_str("</uo:v>");
        return Ok(());
    }
    if let Value::Object(_) = v {
        if let Some(name) = super::created::style_color_name(ex, v) {
            let depth = value_depth();
            out.push_str(&format!(
                "<uo:v xmlns:d{depth}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{depth}p1:"
            ));
            escape(&name, out);
            out.push_str("</uo:v>");
            return Ok(());
        }
        if let Some(f) = super::created::font_part(ex, "uo:v", v) {
            out.push_str(&f);
            return Ok(());
        }
        if crate::proto::query::is_of(v, "Picture")
            && let Some(r) = super::created::library_pic_ref(ex, v)
        {
            let (p, decl) = own_prefix("v8ui", NS_V8UI);
            let r = r.replacen("ref=\"v8ui:", &format!("ref=\"{p}:"), 1);
            out.push_str(&format!("<uo:v{decl} {r}/>"));
            return Ok(());
        }
    }
    if let Some(empty) = empty_part(ex, v) {
        out.push_str(empty);
        return Ok(());
    }
    if let Some(text) = text_document(ex, v) {
        out.push_str(&format!("<uo:v><content xmlns=\"{TEXT_DOCUMENT_NS}\">"));
        escape(&text, out);
        out.push_str("</content></uo:v>");
        return Ok(());
    }
    if is_of(v, "ОписаниеТипов")
        || matches!(v, Value::Object(_)) && super::descr::settings_part(v.type_id()).is_some()
    {
        return write_xdto_value(out, ex, v, false);
    }
    match value_text(ex, v)? {
        Some(t) if t.is_empty() => out.push_str("<uo:v/>"),
        Some(t) => {
            out.push_str("<uo:v>");
            escape(&t, out);
            out.push_str("</uo:v>");
        }
        None => out.push_str("<uo:v xsi:nil=\"true\"/>"),
    }
    Ok(())
}

pub(crate) const TEXT_DOCUMENT_NS: &str = "http://v8.1c.ru/8.1/data/txtedt";

pub(crate) fn text_document(ex: &mut Execution, v: &Value) -> Option<String> {
    if !is_of(v, "TextDocument") {
        return None;
    }
    match ex.call_method(v, "ПолучитьТекст", &mut [], true).ok()? {
        Value::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

fn empty_part(ex: &mut Execution, v: &Value) -> Option<&'static str> {
    const EMPTY: [(&str, &str, &str); 3] = [
        ("Picture", "Картинка", "<uo:v t=\"false\"/>"),
        ("TypeDescription", "ОписаниеТипов", "<uo:v/>"),
        ("TextDocument", "ТекстовыйДокумент", "<uo:v/>"),
    ];
    let (_, name, xml) = EMPTY.into_iter().find(|(en, ..)| is_of(v, en))?;
    if name == "ТекстовыйДокумент" {
        return text_document(ex, v)?.is_empty().then_some(xml);
    }
    let mut args = [Arg::Val(Value::from(""))];
    let args = if name == "ОписаниеТипов" {
        &mut args[..]
    } else {
        &mut []
    };
    let empty = ex.construct_by_name(name, args).ok()?;
    let mut internal = |v: &Value| {
        ex.call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])
            .ok()
    };
    let same = match (internal(v)?, internal(&empty)?) {
        (Value::String(a), Value::String(b)) => a == b,
        _ => false,
    };
    same.then_some(xml)
}

const JOB_SCHEDULE_ATTRS: [(&str, &str, char); 12] = [
    ("BeginDate", "ДатаНачала", 'd'),
    ("EndDate", "ДатаКонца", 'd'),
    ("BeginTime", "ВремяНачала", 't'),
    ("EndTime", "ВремяКонца", 't'),
    ("CompletionTime", "ВремяЗавершения", 't'),
    ("CompletionInterval", "ИнтервалЗавершения", 'n'),
    ("RepeatPeriodInDay", "ПериодПовтораВТечениеДня", 'n'),
    ("RepeatPause", "ПаузаПовтора", 'n'),
    ("WeekDayInMonth", "ДеньНеделиВМесяце", 'n'),
    ("DayInMonth", "ДеньВМесяце", 'n'),
    ("WeeksPeriod", "ПериодНедель", 'n'),
    ("DaysRepeatPeriod", "ПериодПовтораДней", 'n'),
];

fn write_job_schedule(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    tag: &str,
    prefix: &str,
) -> Result<(), QueryError> {
    let refuse = |what: String| {
        QueryError::Unobserved(format!(
            "a value of the form data (Расписание регламентного задания): {what}"
        ))
    };
    for (name, property, kind) in JOB_SCHEDULE_ATTRS {
        let text = match (kind, field_of(ex, v, property)?) {
            ('d', Value::Date(d)) => {
                let p = d.parts();
                format!("{:04}-{:02}-{:02}", p.year, p.month, p.day)
            }
            ('t', Value::Date(d)) => {
                let p = d.parts();
                format!("{:02}:{:02}:{:02}", p.hour, p.minute, p.second)
            }
            ('n', Value::Number(n)) => n.to_string(),
            (_, other) => {
                return Err(refuse(format!(
                    "{property} of another type ({})",
                    type_name_of(ex, &other)
                )));
            }
        };
        out.push_str(&format!(" {name}=\"{text}\""));
    }
    out.push('>');
    for (element, property) in [("WeekDays", "ДниНедели"), ("Months", "Месяцы")] {
        let list = field_of(ex, v, property)?;
        let items = bsl_stdlib::array_items(&list)
            .ok_or_else(|| refuse(format!("{property} not an array")))?;
        let mut numbers = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Value::Number(n) => numbers.push(n.to_string()),
                other => {
                    return Err(refuse(format!(
                        "an item of {property} not a number ({})",
                        type_name_of(ex, &other)
                    )));
                }
            }
        }
        if numbers.is_empty() {
            out.push_str(&format!("<{prefix}:{element}/>"));
        } else {
            out.push_str(&format!(
                "<{prefix}:{element}>{}</{prefix}:{element}>",
                numbers.join(" ")
            ));
        }
    }
    let detailed = field_of(ex, v, "ДетальныеРасписанияДня")?;
    let detailed = bsl_stdlib::array_items(&detailed)
        .ok_or_else(|| refuse("ДетальныеРасписанияДня not an array".into()))?;
    for d in detailed {
        if !is_of(&d, "РасписаниеРегламентногоЗадания") {
            return Err(refuse(format!(
                "a detailed schedule of the day of another type ({})",
                type_name_of(ex, &d)
            )));
        }
        let tag = format!("{prefix}:DetailedDailySchedules");
        out.push_str(&format!("<{tag}"));
        write_job_schedule(out, ex, &d, &tag, prefix)?;
    }
    out.push_str(&format!("</{tag}>"));
    Ok(())
}

pub(crate) fn read_job_schedule(
    ex: &mut Execution,
    n: roxmltree::Node,
) -> Result<Value, QueryError> {
    let refuse = |what: &str| {
        QueryError::Unobserved(format!("a schedule of a scheduled job in a call: {what}"))
    };
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "a schedule of a scheduled job in a call: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let v = ex
        .construct_by_name("РасписаниеРегламентногоЗадания", &mut [])
        .map_err(failed)?;
    for a in n.attributes().filter(|a| a.namespace().is_none()) {
        let (_, property, kind) = JOB_SCHEDULE_ATTRS
            .iter()
            .find(|(name, ..)| *name == a.name())
            .ok_or_else(|| refuse(a.name()))?;
        let (local, text) = match kind {
            'd' => ("dateTime", format!("{}T00:00:00", a.value())),
            't' => ("dateTime", format!("0001-01-01T{}", a.value())),
            _ => ("decimal", a.value().to_string()),
        };
        let value = param_value(ex, &format!("xs:{local}"), &text)?;
        ex.set_member(&v, property, value).map_err(failed)?;
    }
    let mut detailed = Vec::new();
    for c in n.children().filter(roxmltree::Node::is_element) {
        let property = match c.tag_name().name() {
            "WeekDays" => "ДниНедели",
            "Months" => "Месяцы",
            "DetailedDailySchedules" => {
                detailed.push(read_job_schedule(ex, c)?);
                continue;
            }
            other => return Err(refuse(other)),
        };
        let mut numbers = Vec::new();
        for t in c.text().unwrap_or("").split_whitespace() {
            numbers.push(param_value(ex, "xs:decimal", t)?);
        }
        ex.set_member(&v, property, bsl_stdlib::new_array(numbers))
            .map_err(failed)?;
    }
    if !detailed.is_empty() {
        ex.set_member(
            &v,
            "ДетальныеРасписанияДня",
            bsl_stdlib::new_array(detailed),
        )
        .map_err(failed)?;
    }
    Ok(v)
}

type PeriodDate = (&'static str, &'static str, Option<bool>);

fn write_period(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    typed: bool,
) -> Result<bool, QueryError> {
    let opaque = crate::opaque::type_name(v);
    let (ty, variant_ty, dates): (&str, &str, &[PeriodDate]) =
        if is_of(v, "СтандартныйПериод") || opaque == Some("v8:StandardPeriod") {
            (
                "v8:StandardPeriod",
                "v8:StandardPeriodVariant",
                &[
                    ("v8:startDate", "ДатаНачала", Some(true)),
                    ("v8:endDate", "ДатаОкончания", Some(false)),
                ],
            )
        } else if is_of(v, "СтандартнаяДатаНачала") || opaque == Some("v8:StandardBeginningDate")
        {
            (
                "v8:StandardBeginningDate",
                "v8:StandardBeginningDateVariant",
                &[("v8:date", "Дата", None)],
            )
        } else {
            return Ok(false);
        };
    let name = if opaque.is_some() {
        "Custom".to_string()
    } else {
        let variant = field_of(ex, v, "Вариант")?;
        bsl_stdlib::enums::as_enum_value(&variant)
            .map(|e| e.name_en().to_string())
            .ok_or_else(|| {
                QueryError::Unobserved(format!(
                    "a value of the form data ({ty}): a variant not of its enumeration"
                ))
            })?
    };
    if typed {
        out.push_str(&format!("<uo:v xsi:type=\"{ty}\">"));
    } else {
        out.push_str("<uo:v>");
    }
    out.push_str(&format!("<v8:variant xsi:type=\"{variant_ty}\">"));
    escape(&name, out);
    out.push_str("</v8:variant>");
    if name == "Custom" {
        for (element, property, bound) in dates {
            let d = if opaque.is_some() {
                bsl_prim::BslDate::EMPTY
            } else {
                match field_of(ex, v, property)? {
                    Value::Date(d) => d,
                    _ => {
                        return Err(QueryError::Unobserved(format!(
                            "a value of the form data ({ty}): {property} not a date"
                        )));
                    }
                }
            };
            let d = match bound {
                Some(start) if d != bsl_prim::BslDate::EMPTY => {
                    let p = d.parts();
                    let (h, m, s) = if *start { (0, 0, 0) } else { (23, 59, 59) };
                    bsl_prim::BslDate::from_parts(p.year, p.month, p.day, h, m, s).unwrap_or(d)
                }
                _ => d,
            };
            out.push_str(&format!("<{element}>{}</{element}>", d.to_xml_string()));
        }
    }
    out.push_str("</uo:v>");
    Ok(true)
}

fn has_member(s: &Value, name: &str) -> bool {
    matches!(s, Value::Object(o) if o.find_member(name).is_some())
}

pub(crate) fn field_of(ex: &mut Execution, s: &Value, name: &str) -> Result<Value, QueryError> {
    ex.get_member(s, name).map_err(|e| {
        QueryError::Unobserved(format!(
            "the field {name} of the form data: {}",
            crate::proto::exc_text(&e)
        ))
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_structure(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    s: &Value,
    version: Option<&str>,
    filter: SetFilter,
    rights: &super::rights::FormRights,
    root: yellowcode_core::remote::planner::Prefixes,
) -> Result<(), QueryError> {
    let st = d
        .structure(path)
        .ok_or_else(|| QueryError::Unobserved(format!("structure {path}")))?;
    if st.fields.is_empty() {
        out.push_str("<uo:v/>");
        return Ok(());
    }
    let mut inner = String::new();
    let mut shown: Vec<String> = Vec::with_capacity(st.fields.len());
    let mut skipped = false;
    let mut reference: Option<bool> = None;
    for (idx, f) in st.fields.iter().enumerate() {
        if rights.field_imode_of(path, f.name.as_deref(), f.name_ru.as_deref())
            == Some(super::rights::FieldIMode::None)
        {
            skipped = true;
            continue;
        }
        shown.push(idx.to_string());
        let name = match (f.name_ru.as_deref(), f.name.as_deref()) {
            (Some(ru), Some(en)) if !has_member(s, ru) && has_member(s, en) => Some(en),
            (ru, en) => ru.or(en),
        };
        let Some(name) = name else {
            if f.id == super::descr::ACCOUNT_UUID_FIELD {
                let r = field_of(ex, s, "Ссылка")?;
                write_value(&mut inner, ex, &r)?;
                continue;
            }
            inner.push_str("<uo:v>00000000-0000-0000-0000-000000000000</uo:v>");
            continue;
        };
        match &f.ty {
            FieldKind::Object(sub) if d.collection(sub).is_some() && d.structure(sub).is_some() => {
                let v = field_of(ex, s, name)?;
                write_record_set(&mut inner, ex, d, sub, &v, filter, SetAnswer::Query, None)?;
            }
            FieldKind::Object(sub) if d.collection(sub).is_some() => {
                let v = field_of(ex, s, name)?;
                let whole = *reference.get_or_insert_with(|| reference_object(ex, s));
                write_collection_of(&mut inner, ex, d, sub, &v, whole)?;
            }
            FieldKind::Object(sub) => {
                let v = field_of(ex, s, name)?;
                write_structure(&mut inner, ex, d, sub, &v, None, filter, rights, root)?;
            }
            FieldKind::Value(ty)
                if super::descr::settings_composer_type_id().is_some_and(|c| ty.ids == [c]) =>
            {
                let v = field_of(ex, s, name)?;
                write_composer(&mut inner, ex, &v, root, Some(6))?;
            }
            FieldKind::Value(ty) if ty.ids == [super::descr::TYPE_DESCRIPTION] => {
                let v = field_of(ex, s, name)?;
                write_xdto(&mut inner, ex, &v)?;
            }
            FieldKind::Value(ty) if ty.ids == [VALUE_LIST] => {
                let v = field_of(ex, s, name)?;
                write_xdto(&mut inner, ex, &v)?;
            }
            FieldKind::Value(ty) => {
                let v = if name == "ВерсияДанных" {
                    Value::from(version.unwrap_or(""))
                } else {
                    field_of(ex, s, name)?
                };
                write_field_value(&mut inner, ex, ty, &v)?;
            }
        }
    }
    if skipped {
        out.push_str(&format!("<uo:v fields=\"{}\">", shown.join(" ")));
    } else {
        out.push_str("<uo:v>");
    }
    out.push_str(&inner);
    out.push_str("</uo:v>");
    Ok(())
}

fn typed_ref(ex: &mut Execution, v: &Value, empty: bool) -> Result<String, QueryError> {
    let name = ex
        .runtime()
        .types()
        .app_type(v.type_id())
        .map(|i| i.name_en.clone())
        .ok_or_else(|| QueryError::Unobserved("the recorder of a record set".into()))?;
    let text = if empty {
        "00000000-0000-0000-0000-000000000000".to_string()
    } else {
        value_text(ex, v)?.unwrap_or_default()
    };
    let mut out = format!("<uo:v xsi:type=\"cfg:{name}\">");
    escape(&text, &mut out);
    out.push_str("</uo:v>");
    Ok(out)
}

const NULL_UUID: &str = "af40a278-63bc-478e-91a8-19e0d16b10b5";
const TYPE_UUID: &str = "d47d59f8-73f0-481c-8b5e-f6384c0a4804";
const BINARY_DATA_UUID: &str = "87126200-3e98-44e0-b931-ccb1d7edc497";
const VALUE_STORAGE_UUID: &str = "e199ca70-93cf-46ce-a54b-6edc88c3a296";

fn zero_bytes_base64(len: usize) -> String {
    let mut out = String::with_capacity(len.div_ceil(3) * 4);
    for _ in 0..(len / 3) {
        out.push_str("AAAA");
    }
    match len % 3 {
        1 => out.push_str("AA=="),
        2 => out.push_str("AAA="),
        _ => {}
    }
    out
}

fn write_single_type_default(
    out: &mut String,
    id: &str,
    ty: &super::descr::FieldType,
    cfg: Option<&Configuration>,
    xsi_type: Option<&str>,
    binary_override: Option<(u32, bool)>,
) -> Result<bool, QueryError> {
    let open_v = |out: &mut String, xsi: Option<&str>| {
        if let Some(t) = xsi {
            out.push_str(&format!("<uo:v xsi:type=\"{t}\">"));
        } else {
            out.push_str("<uo:v>");
        }
    };
    let empty_v = |out: &mut String, xsi: Option<&str>| {
        if let Some(t) = xsi {
            out.push_str(&format!("<uo:v xsi:type=\"{t}\"/>"));
        } else {
            out.push_str("<uo:v/>");
        }
    };
    match id {
        super::descr::STRING => {
            if ty.fixed_length && ty.length.is_some_and(|l| l > 0) {
                let n = ty.length.unwrap_or(0) as usize;
                open_v(out, xsi_type);
                for _ in 0..n {
                    out.push(' ');
                }
                out.push_str("</uo:v>");
            } else {
                empty_v(out, xsi_type);
            }
            return Ok(true);
        }
        super::descr::NUMBER => {
            open_v(out, xsi_type);
            out.push_str("0</uo:v>");
            return Ok(true);
        }
        super::descr::BOOLEAN => {
            open_v(out, xsi_type);
            out.push_str("false</uo:v>");
            return Ok(true);
        }
        super::descr::DATE => {
            open_v(out, xsi_type);
            out.push_str("0001-01-01T00:00:00</uo:v>");
            return Ok(true);
        }
        super::descr::UUID => {
            open_v(out, xsi_type);
            out.push_str("00000000-0000-0000-0000-000000000000</uo:v>");
            return Ok(true);
        }
        BINARY_DATA_UUID => {
            if let Some((len, true)) = binary_override.or(ty.binary)
                && len > 0
            {
                open_v(out, xsi_type);
                out.push_str(&zero_bytes_base64(len as usize));
                out.push_str("</uo:v>");
            } else {
                empty_v(out, xsi_type);
            }
            return Ok(true);
        }
        NULL_UUID | VALUE_STORAGE_UUID => {
            empty_v(out, xsi_type);
            return Ok(true);
        }
        TYPE_UUID => {
            open_v(out, xsi_type);
            out.push_str("v8:Undefined</uo:v>");
            return Ok(true);
        }
        _ => {}
    }
    if let Some(cfg) = cfg {
        let ref_prefix = |kind: MdKind| -> Option<&'static str> {
            Some(match kind {
                MdKind::Catalog => "CatalogRef",
                MdKind::Document => "DocumentRef",
                MdKind::Enum => "EnumRef",
                MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
                MdKind::ChartOfAccounts => "ChartOfAccountsRef",
                MdKind::ChartOfCalculationTypes => "ChartOfCalculationTypesRef",
                MdKind::ExchangePlan => "ExchangePlanRef",
                MdKind::BusinessProcess => "BusinessProcessRef",
                MdKind::Task => "TaskRef",
                _ => return None,
            })
        };
        for o in &cfg.objects {
            if let Some(g) = o
                .generated_types
                .iter()
                .find(|g| g.category == "Ref" && g.type_id.to_string().eq_ignore_ascii_case(id))
            {
                let _ = g;
                let ref_xsi = xsi_type
                    .and_then(|_| ref_prefix(o.kind))
                    .map(|p| format!("cfg:{p}.{}", o.name));
                open_v(out, ref_xsi.as_deref());
                out.push_str("00000000-0000-0000-0000-000000000000</uo:v>");
                return Ok(true);
            }
            if o.kind == MdKind::BusinessProcess
                && o.generated_types.iter().any(|g| {
                    g.category == "RoutePointRef" && g.type_id.to_string().eq_ignore_ascii_case(id)
                })
            {
                let ref_xsi =
                    xsi_type.map(|_| format!("cfg:BusinessProcessRoutePointRef.{}", o.name));
                open_v(out, ref_xsi.as_deref());
                out.push_str("00000000-0000-0000-0000-000000000000</uo:v>");
                return Ok(true);
            }
        }
        for o in &cfg.objects {
            if matches!(
                o.kind,
                MdKind::DefinedType | MdKind::ChartOfCharacteristicTypes
            ) {
                let is_ts = o.generated_types.iter().any(|g| {
                    matches!(g.category.as_str(), "DefinedType" | "Characteristic")
                        && g.type_id.to_string().eq_ignore_ascii_case(id)
                });
                if is_ts {
                    let inner = match o.prop("Type") {
                        Some(md_model::Value::Type(td)) => Some(td),
                        _ => None,
                    };
                    let Some(td) = inner else {
                        out.push_str("<uo:v xsi:nil=\"true\"/>");
                        return Ok(true);
                    };
                    if td.types.len() != 1 {
                        out.push_str("<uo:v xsi:nil=\"true\"/>");
                        return Ok(true);
                    }
                    let only = &td.types[0];
                    let qname = only.name.to_string();
                    let (sole_id, sole_xsi): (String, &str) = match qname.as_str() {
                        "xs:string" => (super::descr::STRING.to_string(), "xs:string"),
                        "xs:decimal" => (super::descr::NUMBER.to_string(), "xs:decimal"),
                        "xs:boolean" => (super::descr::BOOLEAN.to_string(), "xs:boolean"),
                        "xs:dateTime" => (super::descr::DATE.to_string(), "xs:dateTime"),
                        "v8:UUID" => (super::descr::UUID.to_string(), "v8:UUID"),
                        "xs:base64Binary" => (BINARY_DATA_UUID.to_string(), "xs:base64Binary"),
                        "v8:Null" => (NULL_UUID.to_string(), "v8:Null"),
                        "v8:ValueStorage" => (VALUE_STORAGE_UUID.to_string(), "v8:ValueStorage"),
                        "v8:Type" => (TYPE_UUID.to_string(), "v8:Type"),
                        other => {
                            let resolved = other
                                .strip_prefix("cfg:")
                                .and_then(|rest| rest.split_once('.'))
                                .and_then(|(cat, nm)| {
                                    let (kind, gen_cat) = match cat {
                                        "CatalogRef" => (MdKind::Catalog, "Ref"),
                                        "DocumentRef" => (MdKind::Document, "Ref"),
                                        "EnumRef" => (MdKind::Enum, "Ref"),
                                        "ChartOfCharacteristicTypesRef" => {
                                            (MdKind::ChartOfCharacteristicTypes, "Ref")
                                        }
                                        "ChartOfAccountsRef" => (MdKind::ChartOfAccounts, "Ref"),
                                        "ChartOfCalculationTypesRef" => {
                                            (MdKind::ChartOfCalculationTypes, "Ref")
                                        }
                                        "ExchangePlanRef" => (MdKind::ExchangePlan, "Ref"),
                                        "BusinessProcessRef" => (MdKind::BusinessProcess, "Ref"),
                                        "BusinessProcessRoutePointRef" => {
                                            (MdKind::BusinessProcess, "RoutePointRef")
                                        }
                                        "TaskRef" => (MdKind::Task, "Ref"),
                                        _ => return None,
                                    };
                                    cfg.objects
                                        .iter()
                                        .find(|x| x.kind == kind && crate::names::same(&x.name, nm))
                                        .and_then(|x| {
                                            x.generated_types
                                                .iter()
                                                .find(|g| g.category == gen_cat)
                                                .map(|g| g.type_id.to_string().to_lowercase())
                                        })
                                });
                            let Some(u) = resolved else {
                                out.push_str("<uo:v xsi:nil=\"true\"/>");
                                return Ok(true);
                            };
                            (u, "")
                        }
                    };
                    let mut expanded = super::descr::FieldType::default();
                    expanded.ids.push(sole_id.clone());
                    if let Some(sq) = &td.string {
                        expanded.length = Some(sq.length);
                        expanded.fixed_length = sq.fixed;
                    }
                    if let Some(bq) = &td.binary {
                        expanded.binary = Some((bq.length, bq.fixed));
                    }
                    return write_single_type_default(
                        out,
                        &sole_id,
                        &expanded,
                        Some(cfg),
                        Some(sole_xsi),
                        None,
                    );
                }
            }
        }
    } else if brace::Guid::parse(id).is_some()
        && !matches!(
            id,
            super::descr::DYNAMIC_LIST
                | super::descr::VALUE_LIST
                | super::descr::STANDARD_PERIOD
                | super::descr::FORMATTED_STRING
                | super::descr::PICTURE
                | super::descr::TYPE_DESCRIPTION
                | super::descr::DCS_AVAILABLE_FIELDS
                | super::descr::DCS_FIELD
                | super::descr::DCS_GROUP_ITEM_FIELD
                | super::descr::DCS_COND_APPEARANCE_ITEM
        )
    {
        open_v(out, xsi_type);
        out.push_str("00000000-0000-0000-0000-000000000000</uo:v>");
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn write_field_value(
    out: &mut String,
    ex: &mut Execution,
    ty: &super::descr::FieldType,
    v: &Value,
) -> Result<(), QueryError> {
    write_field_value_with_cfg(out, ex, None, ty, v)
}

fn write_field_value_with_cfg(
    out: &mut String,
    ex: &mut Execution,
    cfg: Option<&Configuration>,
    ty: &super::descr::FieldType,
    v: &Value,
) -> Result<(), QueryError> {
    if let Some(dt_name) =
        crate::opaque::type_name(v).and_then(|t| t.strip_prefix("cfg:DefinedType."))
    {
        if ty.ids.len() != 1 {
            out.push_str("<uo:v xsi:nil=\"true\"/>");
            return Ok(());
        }
        let binary_override = if ty.ids[0] == BINARY_DATA_UUID
            && !matches!(ty.binary, Some((l, true)) if l > 0)
        {
            cfg.and_then(|c| {
                c.objects
                    .iter()
                    .find(|o| o.kind == MdKind::DefinedType && crate::names::same(&o.name, dt_name))
                    .and_then(|o| o.prop("Type"))
                    .and_then(|p| match p {
                        md_model::Value::Type(td) => {
                            td.binary.as_ref().map(|b| (b.length, b.fixed))
                        }
                        _ => None,
                    })
            })
        } else {
            None
        };
        if write_single_type_default(out, &ty.ids[0], ty, cfg, None, binary_override)? {
            return Ok(());
        }
    }
    if matches!(v, Value::Null) {
        if ty.ids.len() == 1 && ty.ids[0] == NULL_UUID {
            out.push_str("<uo:v/>");
            return Ok(());
        }
        if ty.ids.len() != 1 {
            out.push_str("<uo:v xsi:type=\"v8:Null\"/>");
            return Ok(());
        }
    }
    if ty.ids.len() != 1 {
        match v {
            Value::String(s) => {
                let s = s.to_string_lossy();
                if s.is_empty() {
                    out.push_str("<uo:v xsi:type=\"xs:string\"/>");
                } else {
                    out.push_str("<uo:v xsi:type=\"xs:string\">");
                    escape(&s, out);
                    out.push_str("</uo:v>");
                }
                return Ok(());
            }
            Value::Bool(b) => {
                out.push_str(&format!("<uo:v xsi:type=\"xs:boolean\">{b}</uo:v>"));
                return Ok(());
            }
            Value::Number(n) => {
                out.push_str(&format!("<uo:v xsi:type=\"xs:decimal\">{n}</uo:v>"));
                return Ok(());
            }
            Value::Date(_) => {
                if let Some(t) = value_text(ex, v)? {
                    out.push_str("<uo:v xsi:type=\"xs:dateTime\">");
                    escape(&t, out);
                    out.push_str("</uo:v>");
                    return Ok(());
                }
            }
            Value::Object(_) if is_of(v, "УникальныйИдентификатор") => {
                if let Some(t) = value_text(ex, v)? {
                    out.push_str("<uo:v xsi:type=\"v8:UUID\">");
                    escape(&t, out);
                    out.push_str("</uo:v>");
                    return Ok(());
                }
            }
            _ => {}
        }
    }
    if ty.ids.len() != 1 && config_ref_text(ex, v)?.is_some() {
        out.push_str(&typed_ref(ex, v, false)?);
        return Ok(());
    }
    if ty.ids.len() != 1 && write_record_key(out, ex, v, true)? {
        return Ok(());
    }
    if ty.ids.len() != 1 && write_period(out, ex, v, true)? {
        return Ok(());
    }
    if ty.ids.len() != 1 && is_of(v, "СписокЗначений") {
        return write_xdto_typed(out, ex, v);
    }
    if ty.ids.len() == 1 && ty.ids[0] == super::descr::VALUE_LIST && is_of(v, "СписокЗначений")
    {
        return write_xdto_value(out, ex, v, false);
    }
    if ty.ids.len() != 1 && write_typed_platform_value(out, ex, v)? {
        return Ok(());
    }
    if let [id] = ty.ids.as_slice()
        && super::descr::interface_xml_type(id).is_some()
    {
        let mut xml = String::new();
        if write_value(&mut xml, ex, v).is_err() {
            xml.clear();
            write_xdto_value(&mut xml, ex, v, false)?;
        }
        out.push_str(&xml);
        return Ok(());
    }
    write_value(out, ex, v)
}

const TYPED_VALUES: [&str; 7] = [
    "Font",
    "Color",
    "Picture",
    "Border",
    "FormattedString",
    "ValueStorage",
    "TypeDescription",
];

fn write_typed_platform_value(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
) -> Result<bool, QueryError> {
    if let Some(path) = dcs_objects::field_path(v) {
        out.push_str(
            "<uo:v xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xsi:type=\"dcscor:Field\">",
        );
        escape(&path, out);
        out.push_str("</uo:v>");
        return Ok(true);
    }
    if bsl_vm::error_info_of(v).is_some() {
        super::call::write_typed_data(out, ex, v, value_depth())?;
        return Ok(true);
    }
    if !matches!(v, Value::Type(_))
        && bsl_stdlib::enums::as_enum_value(v).is_none()
        && !TYPED_VALUES.iter().any(|t| is_of(v, t))
    {
        return Ok(false);
    }
    let mut xml = String::new();
    let written = write_xdto_typed(&mut xml, ex, v).is_ok();
    if written {
        out.push_str(&xml);
    }
    Ok(written)
}

fn config_ref_text(ex: &mut Execution, v: &Value) -> Result<Option<String>, QueryError> {
    let is_ref = ex
        .runtime()
        .types()
        .app_type(v.type_id())
        .and_then(|i| i.name_en.split_once('.'))
        .is_some_and(|(kind, _)| kind.ends_with("Ref"));
    if !is_ref {
        return Ok(None);
    }
    value_text(ex, v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SetFilter {
    Platform(u64),
    Code,
    Other,
}

impl SetFilter {
    pub(crate) fn of(
        form: &crate::form::ServerFormObject,
        main: Option<&str>,
        name: &str,
        writes: u64,
    ) -> SetFilter {
        if form.filled_by_code(name) {
            SetFilter::Code
        } else if main == Some(name) {
            SetFilter::Platform(writes)
        } else {
            SetFilter::Other
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SetAnswer {
    Query,
    Write,
    Snapshot,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_record_set(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    rs: &Value,
    filter: SetFilter,
    answer: SetAnswer,
    after: Option<(&str, &SetRows)>,
) -> Result<(), QueryError> {
    let unobserved = |what: &str| {
        Err(QueryError::Unobserved(format!(
            "the record set {path}: {what}"
        )))
    };
    let (id, bounds) = match (filter, answer) {
        (SetFilter::Platform(k), _) => (k, false),
        (SetFilter::Code, SetAnswer::Write) => {
            return unobserved(
                "an attribute filled by ЗначениеВРеквизитФормы in the answer of a write",
            );
        }
        (SetFilter::Code, _) => (1, true),
        (SetFilter::Other, SetAnswer::Snapshot) => (1, true),
        (SetFilter::Other, _) => {
            return unobserved(
                "an attribute neither the main one nor filled by ЗначениеВРеквизитФормы",
            );
        }
    };
    let write = answer == SetAnswer::Write;
    let coll = d
        .collection(path)
        .ok_or_else(|| QueryError::Unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| QueryError::Unobserved(format!("structure {}", coll.item)))?;
    let filter = field_of(ex, rs, "Отбор")?;
    let recorder = field_of(ex, &filter, "Регистратор")?;
    let value = field_of(ex, &recorder, "Значение")?;
    let typed = typed_ref(ex, &value, false)?;
    let (plain, item_bound) = if bounds {
        (
            "<uo:v>00000000-0000-0000-0000-000000000000</uo:v>".to_string(),
            typed_ref(ex, &value, true)?,
        )
    } else {
        let nil = "<uo:v xsi:nil=\"true\"/>".to_string();
        (nil.clone(), nil)
    };
    out.push_str("<uo:v><uo:structure><uo:v><uo:structure><uo:v>");
    out.push_str(&typed);
    out.push_str(&format!(
        "<uo:v>true</uo:v>{plain}{plain}<uo:v>Equal</uo:v></uo:v></uo:structure>"
    ));
    if write {
        out.push_str(&format!(
            "<uo:collection count=\"1\" lastId=\"{id}\" fullChanged=\"false\" firstAddedLine=\"-1\">\
             <uo:operations><uo:clear/><uo:add index=\"0\" id=\"{id}\"/></uo:operations><uo:items>\
             <uo:item index=\"0\" id=\"{id}\"><uo:structure>"
        ));
    } else {
        out.push_str(&format!(
            "<uo:collection count=\"1\" lastId=\"{id}\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"{id}\">\
             <uo:item index=\"0\" id=\"{id}\">"
        ));
    }
    out.push_str("<uo:v>true</uo:v><uo:v>Регистратор</uo:v><uo:v>Equal</uo:v>");
    out.push_str(&typed);
    out.push_str(&item_bound);
    out.push_str(&item_bound);
    out.push_str("<uo:v>-3</uo:v>");
    if write {
        out.push_str("</uo:structure></uo:item></uo:items>");
    } else {
        out.push_str("</uo:item>");
    }
    out.push_str("</uo:collection></uo:v></uo:structure>");
    let rows = record_rows(ex, rs)?;
    if write {
        let Some((ops, kept)) = after else {
            return unobserved("the answer of a write without the rows before it");
        };
        out.push_str(&format!(
            "<uo:collection count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"-1\">",
            rows.len(),
            kept.last,
        ));
        if !ops.is_empty() {
            out.push_str(&format!("<uo:operations>{ops}</uo:operations>"));
        }
        let mut items = "<uo:items>".to_string();
        record_rows_xml(&mut items, ex, d, item, &rows, true, &kept.ids, kept.lines)?;
        out.push_str(
            items
                .strip_prefix("<uo:items></uo:items>")
                .unwrap_or(&items),
        );
        out.push_str("</uo:collection></uo:v>");
        return Ok(());
    }
    if rows.is_empty() {
        out.push_str(
            "<uo:collection count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/></uo:v>",
        );
        return Ok(());
    }
    let ids: Vec<String> = (0..rows.len()).map(|i| i.to_string()).collect();
    out.push_str(&format!(
        "<uo:collection count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"{}\">",
        rows.len(),
        rows.len() - 1,
        ids.join(" ")
    ));
    record_rows_xml(out, ex, d, item, &rows, false, &[], 0)?;
    out.push_str("</uo:collection></uo:v>");
    Ok(())
}

pub(crate) fn record_items(
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    rows: &[Value],
) -> Result<String, QueryError> {
    record_items_ids(ex, d, path, rows, &[])
}

pub(crate) fn record_items_ids(
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    rows: &[Value],
    ids: &[i64],
) -> Result<String, QueryError> {
    let coll = d
        .collection(path)
        .ok_or_else(|| QueryError::Unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| QueryError::Unobserved(format!("structure {}", coll.item)))?;
    let mut out = String::new();
    record_rows_xml(&mut out, ex, d, item, rows, true, ids, 0)?;
    Ok(out)
}

pub(crate) fn record_totals(
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    rows: &[Value],
) -> Result<String, QueryError> {
    let items = record_items(ex, d, path, rows)?;
    Ok(items.rfind("</uo:items>").map_or(String::new(), |at| {
        items[at + "</uo:items>".len()..].to_string()
    }))
}

#[allow(clippy::too_many_arguments)]
fn record_rows_xml(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    item: &super::descr::Structure,
    rows: &[Value],
    write: bool,
    ids: &[i64],
    lines: i64,
) -> Result<(), QueryError> {
    let cell =
        |ex: &mut Execution, row: &Value, k: usize, name: &str| -> Result<Value, QueryError> {
            match name {
                "НомерСтроки" | "ИсходныйНомерСтроки" => {
                    Ok(Value::from(k as i64 + 1))
                }
                _ => field_of(ex, row, name),
            }
        };
    let mut totals = vec![bsl_prim::Number::from_i64(0); item.fields.len()];
    if let Some(j) = item
        .fields
        .iter()
        .position(|f| f.name_ru.as_deref() == Some("НомерСтроки"))
    {
        totals[j] = bsl_prim::Number::from_i64(lines);
    }
    let (seen, fields) = (d.seen(item), seen_fields(d, item));
    for (k, row) in rows.iter().enumerate() {
        let id = ids.get(k).copied().unwrap_or(k as i64);
        if write {
            out.push_str(&format!(
                "<uo:item index=\"{k}\" id=\"{id}\"><uo:structure{fields}>"
            ));
        } else {
            out.push_str(&format!("<uo:item index=\"{k}\" id=\"{id}\"{fields}>"));
        }
        let _row = ChangesScope::deeper(4);
        for (j, f) in item.fields.iter().enumerate() {
            let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
            let v = cell(ex, row, k, name)?;
            if let Value::Number(n) = &v
                && name != "НомерСтроки"
            {
                totals[j] = totals[j].add(n);
            }
            if seen.as_ref().is_some_and(|s| !s.contains(&j)) {
                continue;
            }
            match &f.ty {
                FieldKind::Value(ty) => write_field_value(out, ex, ty, &v)?,
                FieldKind::Object(_) => write_value(out, ex, &v)?,
            }
        }
        if write {
            out.push_str("</uo:structure>");
        }
        out.push_str("</uo:item>");
    }
    if write {
        out.push_str("</uo:items>");
    }
    for (j, f) in item.fields.iter().enumerate() {
        let FieldKind::Value(t) = &f.ty else { continue };
        if t.ids.len() != 1 || t.number.is_none() {
            continue;
        }
        out.push_str(&format!(
            "<uo:column id=\"{}\" total=\"{}\"/>",
            f.id, totals[j]
        ));
    }
    Ok(())
}

pub(crate) fn record_rows(ex: &mut Execution, rs: &Value) -> Result<Vec<Value>, QueryError> {
    let count = match ex
        .call_method(rs, "Количество", &mut [], true)
        .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?
    {
        Value::Number(n) => n.to_i64().unwrap_or(0),
        _ => 0,
    };
    let mut rows = Vec::new();
    for i in 0..count {
        rows.push(
            ex.index_get(rs, &Value::from(i))
                .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?,
        );
    }
    Ok(rows)
}

pub(crate) fn cell_of(
    row: &FormRow,
    name: &str,
    index: usize,
    path: &str,
) -> Result<Value, QueryError> {
    match row.value(name) {
        Some(v) => Ok(v),
        None if name == "НомерСтроки" => Ok(Value::from(index as i64 + 1)),
        None if name == "ИсходныйНомерСтроки" => {
            Ok(Value::from(row.source_line()))
        }
        None => Err(QueryError::Unobserved(format!(
            "the column {name} of the rows of {path}"
        ))),
    }
}

pub(crate) fn write_cells(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    item: &super::descr::Structure,
    row: &FormRow,
    index: usize,
    path: &str,
) -> Result<(), QueryError> {
    let seen = d.seen(item);
    for (at, f) in item.fields.iter().enumerate() {
        if seen.as_ref().is_some_and(|s| !s.contains(&at)) {
            continue;
        }
        let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
        let v = cell_of(row, name, index, path)?;
        match &f.ty {
            FieldKind::Value(ty) => write_field_value(out, ex, ty, &v)?,
            FieldKind::Object(sub) if d.collection(sub).is_some() => {
                write_collection_of(out, ex, d, sub, &v, false)?;
            }
            FieldKind::Object(_) => write_value(out, ex, &v)?,
        }
    }
    Ok(())
}

pub(crate) fn seen_fields(d: &Descr, item: &super::descr::Structure) -> String {
    d.seen(item).map_or_else(String::new, |seen| {
        let seen: Vec<String> = seen.iter().map(usize::to_string).collect();
        format!(" fields=\"{}\"", seen.join(" "))
    })
}

fn write_tree_items(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    item: &super::descr::Structure,
    fc: &FormColl,
    path: &str,
) -> Result<(), QueryError> {
    let fields = seen_fields(d, item);
    for (k, r) in fc.rows().iter().enumerate() {
        out.push_str(&format!(
            "<uo:item id=\"{}\"><uo:structure{fields}>",
            r.id()
        ));
        write_cells(out, ex, d, item, r, k, path)?;
        out.push_str("</uo:structure></uo:item>");
        if let Some(ch) = r.children() {
            write_tree_items(out, ex, d, item, &ch, path)?;
        }
    }
    Ok(())
}

pub(crate) fn write_tree_log(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &Value,
) -> Result<Option<u64>, QueryError> {
    use crate::data::TreeOp;
    let fc = coll_of(c, path)?;
    let Some(log) = fc.tree_ops() else {
        return Ok(None);
    };
    if log.first() != Some(&TreeOp::Clear { parent: -1 }) || log.contains(&TreeOp::Other) {
        return Ok(None);
    }
    let coll = d
        .collection(path)
        .ok_or_else(|| QueryError::Unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| QueryError::Unobserved(format!("structure {}", coll.item)))?;
    out.push_str("<uo:v><uo:operations>");
    let mut k = 0;
    while let Some(op) = log.get(k) {
        k += 1;
        let (parent, index, id) = match op {
            TreeOp::Clear { parent } => {
                out.push_str(&format!("<uo:clear parentId=\"{parent}\"/>"));
                continue;
            }
            TreeOp::Add { parent, index, id } => (*parent, *index, *id),
            TreeOp::Other => return Ok(None),
        };
        let mut n = 1;
        while log.get(k)
            == Some(&TreeOp::Add {
                parent,
                index: index + n,
                id: id + n as i64,
            })
        {
            n += 1;
            k += 1;
        }
        if n == 1 {
            out.push_str(&format!(
                "<uo:add parentId=\"{parent}\" index=\"{index}\" id=\"{id}\"/>"
            ));
        } else {
            out.push_str(&format!(
                "<uo:addRange parentId=\"{parent}\" index1=\"{index}\" index2=\"{}\" startId=\"{id}\"/>",
                index + n - 1
            ));
        }
    }
    out.push_str("</uo:operations>");
    if fc.len() > 0 {
        out.push_str("<uo:items>");
        write_tree_items(out, ex, d, item, fc, path)?;
        out.push_str("</uo:items>");
    }
    out.push_str("</uo:v>");
    Ok(Some(log.len() as u64))
}

pub(crate) fn write_tree_rebuild(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &Value,
) -> Result<u64, QueryError> {
    fn ops(out: &mut String, parent: i64, fc: &FormColl, path: &str) -> Result<u64, QueryError> {
        out.push_str(&format!("<uo:clear parentId=\"{parent}\"/>"));
        let mut seq = 1u64;
        let rows = fc.rows();
        let branch = |r: &FormRow| r.children().is_some_and(|c| c.len() > 0);
        let branches = rows.iter().filter(|r| branch(r)).count();
        if branches == rows.len() {
            for (k, r) in rows.iter().enumerate() {
                out.push_str(&format!(
                    "<uo:add parentId=\"{parent}\" index=\"{k}\" id=\"{}\"/>",
                    r.id()
                ));
                seq += 1;
                if let Some(ch) = r.children() {
                    seq += ops(out, r.id(), &ch, path)?;
                }
            }
            return Ok(seq);
        }
        if branches > 0 {
            return Err(QueryError::Unobserved(format!(
                "a node of the tree {path} with leaves and branches in the answer of a call"
            )));
        }
        match rows.as_slice() {
            [] => {}
            [one] => {
                out.push_str(&format!(
                    "<uo:add parentId=\"{parent}\" index=\"0\" id=\"{}\"/>",
                    one.id()
                ));
                seq += 1;
            }
            [first, ..] => {
                let start = first.id();
                if rows
                    .iter()
                    .enumerate()
                    .any(|(k, r)| r.id() != start + k as i64)
                {
                    return Err(QueryError::Unobserved(format!(
                        "the nodes of the tree {path} with ids that do not follow in the answer of a call"
                    )));
                }
                out.push_str(&format!(
                    "<uo:addRange parentId=\"{parent}\" index1=\"0\" index2=\"{}\" startId=\"{start}\"/>",
                    rows.len() - 1
                ));
                seq += rows.len() as u64;
            }
        }
        Ok(seq)
    }
    let coll = d
        .collection(path)
        .ok_or_else(|| QueryError::Unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| QueryError::Unobserved(format!("structure {}", coll.item)))?;
    let fc = coll_of(c, path)?;
    out.push_str("<uo:v><uo:operations>");
    let seq = ops(out, -1, fc, path)?;
    out.push_str("</uo:operations>");
    if !fc.rows().is_empty() {
        out.push_str("<uo:items>");
        write_tree_items(out, ex, d, item, fc, path)?;
        out.push_str("</uo:items>");
    }
    out.push_str("</uo:v>");
    Ok(seq)
}

pub(crate) fn coll_of<'a>(c: &'a Value, path: &str) -> Result<&'a FormColl, QueryError> {
    c.as_object()
        .and_then(|o| o.as_any().downcast_ref::<FormColl>())
        .ok_or_else(|| {
            QueryError::Unobserved(format!(
                "the value of {path} is not a collection of form data"
            ))
        })
}

pub(crate) fn write_collection(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &Value,
) -> Result<(), QueryError> {
    write_collection_of(out, ex, d, path, c, false)
}

pub(crate) fn write_collection_of(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &Value,
    whole: bool,
) -> Result<(), QueryError> {
    let coll = d
        .collection(path)
        .ok_or_else(|| QueryError::Unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| QueryError::Unobserved(format!("structure {}", coll.item)))?;
    let fc = coll_of(c, path)?;
    if d.is_tree(path) {
        fn rows(
            out: &mut String,
            ex: &mut Execution,
            d: &Descr,
            item: &super::descr::Structure,
            fc: &FormColl,
            path: &str,
        ) -> Result<(), QueryError> {
            let fields = seen_fields(d, item);
            for (k, r) in fc.rows().iter().enumerate() {
                out.push_str(&format!("<uo:item id=\"{}\"{fields}>", r.id()));
                write_cells(out, ex, d, item, r, k, path)?;
                if let Some(ch) = r.children() {
                    rows(out, ex, d, item, &ch, path)?;
                }
                out.push_str("</uo:item>");
            }
            Ok(())
        }
        if fc.len() == 0 {
            out.push_str("<uo:v/>");
            return Ok(());
        }
        out.push_str("<uo:v>");
        rows(out, ex, d, item, fc, path)?;
        out.push_str("</uo:v>");
        return Ok(());
    }
    let rows = fc.rows();
    if rows.is_empty() {
        out.push_str(
            "<uo:v count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/>",
        );
        return Ok(());
    }
    let ids: Vec<String> = rows.iter().map(|r| r.id().to_string()).collect();
    let kinds = coll.line_no == Some(super::descr::EXT_DIMENSIONS_LINE);
    out.push_str(&format!(
        "<uo:v count=\"{}\" lastId=\"{}\" fullChanged=\"{whole}\" firstAddedLine=\"{}\" ids=\"{}\">",
        rows.len(),
        fc.last_id(),
        if whole || kinds { -1 } else { 0 },
        ids.join(" ")
    ));
    let fields = seen_fields(d, item);
    for (k, r) in rows.iter().enumerate() {
        out.push_str(&format!(
            "<uo:item index=\"{k}\" id=\"{}\"{fields}>",
            r.id()
        ));
        let start = out.len();
        write_cells(out, ex, d, item, r, k, path)?;
        if out.len() == start {
            out.pop();
            out.push_str("/>");
        } else {
            out.push_str("</uo:item>");
        }
    }
    for f in &item.fields {
        let FieldKind::Value(t) = &f.ty else { continue };
        if t.ids.len() != 1 || t.number.is_none() {
            continue;
        }
        let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
        let service = name == "НомерСтроки";
        let mut total = bsl_prim::Number::from_i64(0);
        if !service {
            for (k, r) in rows.iter().enumerate() {
                if let Value::Number(n) = cell_of(r, name, k, path)? {
                    total = total.add(&n);
                }
            }
        }
        out.push_str(&format!("<uo:column id=\"{}\" total=\"{}\"/>", f.id, total));
    }
    out.push_str("</uo:v>");
    Ok(())
}

pub(crate) fn is_collection(v: &Value) -> bool {
    let Value::Object(o) = v else {
        return false;
    };
    if o.as_any().is::<crate::opaque::Opaque>() {
        return false;
    }
    let c = platform_catalog::catalog();
    [
        "Структура",
        "ФиксированнаяСтруктура",
        "Массив",
        "ФиксированныйМассив",
        "Соответствие",
        "ФиксированноеСоответствие",
        "ТаблицаЗначений",
    ]
    .iter()
    .filter_map(|n| c.find_type(n))
    .any(|t| v.type_id() == bsl_vm::TypeId::of_catalog(t))
}

fn type_name_of(ex: &mut Execution, v: &Value) -> String {
    ex.runtime()
        .types()
        .presentation(v.type_id(), bsl_vm::Lang::Ru)
        .to_string()
}

const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_XS: &str = "http://www.w3.org/2001/XMLSchema";
const NS_V8: &str = "http://v8.1c.ru/8.1/data/core";
const NS_V8UI: &str = "http://v8.1c.ru/8.1/data/ui";
const NS_UI_FONTS_SYS: &str = "http://v8.1c.ru/8.1/data/ui/fonts/system";
const NS_UI_STYLE: &str = "http://v8.1c.ru/8.1/data/ui/style";

fn xdto_preferred_prefix(uri: &str) -> Option<&'static str> {
    match uri {
        "http://v8.1c.ru/8.1/data-composition-system/core" => Some("dcscor"),
        "http://v8.1c.ru/8.1/data-composition-system/settings" => Some("dcsset"),
        "http://v8.1c.ru/8.1/data-composition-system/details" => Some("dcsdet"),
        "http://v8.1c.ru/8.2/data/spreadsheet" => Some("mxl"),
        "http://v8.1c.ru/8.1/data/enterprise" => Some("ent"),
        "http://v8.1c.ru/8.2/managed-application/core" => Some("app"),
        "http://v8.1c.ru/8.2/managed-application/cmi" => Some("cmi"),
        "http://v8.1c.ru/8.2/managed-application/logform/layouter" => Some("lfl"),
        "http://v8.1c.ru/8.2/managed-application/logform" => Some("lf"),
        "http://v8.1c.ru/8.2/managed-application/modules" => Some("m"),
        "http://v8.1c.ru/8.2/managed-application/user-settings" => Some("us"),
        "http://v8.1c.ru/8.3/managed-application/logform/hippo" => Some("hlfl"),
        "http://v8.1c.ru/8.2/managed-application/dynamic-list" => Some("dl"),
        "http://v8.1c.ru/8.2/managed-application/dynamic-list-data" => Some("dld"),
        "http://v8.1c.ru/8.2/mngsrv/ws" => Some("mng"),
        _ => None,
    }
}

fn resolve_node_qname<'a>(n: roxmltree::Node<'a, '_>, raw: &'a str) -> Option<(&'a str, &'a str)> {
    let trimmed = raw.trim();
    if let Some((uri, local)) = trimmed.strip_prefix('{').and_then(|r| r.split_once('}')) {
        if !uri.is_empty() && !local.is_empty() && !local.chars().any(char::is_whitespace) {
            return Some((uri, local));
        }
        return None;
    }
    if let Some((p, local)) = trimmed.split_once(':')
        && !p.is_empty()
        && !local.is_empty()
        && !p.chars().any(char::is_whitespace)
        && !local.chars().any(char::is_whitespace)
        && let Some(uri) = n.lookup_namespace_uri(Some(p))
    {
        return Some((uri, local));
    }
    None
}

fn resolve_xsi_type<'a>(n: roxmltree::Node<'a, '_>) -> Option<(&'a str, &'a str)> {
    let raw = n.attribute((NS_XSI, "type"))?;
    match raw.split_once(':') {
        Some((p, l)) => Some((n.lookup_namespace_uri(Some(p))?, l)),
        None => Some((n.lookup_namespace_uri(None).unwrap_or(""), raw)),
    }
}

fn is_qname_text_elem(n: roxmltree::Node) -> bool {
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    if ns == NS_V8 && matches!(local, "Type" | "TypeSet") {
        return true;
    }
    if local.ends_with("Color") || local == "color" {
        return true;
    }
    if let Some((t_ns, t_local)) = resolve_xsi_type(n)
        && matches!(
            (t_ns, t_local),
            (NS_V8, "Type") | (NS_XS, "QName") | (NS_V8UI, "Color")
        )
    {
        return true;
    }
    false
}

thread_local! {
    static CHANGES: std::cell::Cell<Option<(Prefixes, usize)>> = const { std::cell::Cell::new(None) };
}

pub(crate) type Prefixes = &'static [(&'static str, &'static str)];

pub(crate) struct ChangesScope(Option<(Prefixes, usize)>);

impl ChangesScope {
    pub(crate) fn enter(prefixes: Prefixes) -> Self {
        let outer = CHANGES.with(std::cell::Cell::get);
        CHANGES.with(|c| c.set(outer.or(Some((prefixes, 4)))));
        Self(outer)
    }

    fn at(prefixes: Prefixes, depth: usize) -> Self {
        let outer = CHANGES.with(std::cell::Cell::get);
        CHANGES.with(|c| c.set(Some((prefixes, depth))));
        Self(outer)
    }

    pub(crate) fn deeper(by: usize) -> Self {
        let outer = CHANGES.with(std::cell::Cell::get);
        CHANGES.with(|c| c.set(outer.map(|(p, d)| (p, d + by))));
        Self(outer)
    }
}

impl Drop for ChangesScope {
    fn drop(&mut self) {
        CHANGES.with(|c| c.set(self.0));
    }
}

fn value_depth() -> usize {
    CHANGES
        .with(std::cell::Cell::get)
        .map_or(3, |(_, depth)| depth)
}

fn own_prefix(root: &str, uri: &str) -> (String, String) {
    match CHANGES.with(std::cell::Cell::get) {
        Some((prefixes, depth)) if !prefixes.iter().any(|(_, u)| *u == uri) => (
            format!("d{depth}p1"),
            format!(" xmlns:d{depth}p1=\"{uri}\""),
        ),
        _ => (root.to_string(), String::new()),
    }
}

struct XdtoXmlWriter<'a> {
    out: &'a mut String,
    scopes: Vec<std::collections::BTreeMap<String, String>>,
}

impl<'a> XdtoXmlWriter<'a> {
    fn for_query_prop(out: &'a mut String) -> Self {
        let mut root = std::collections::BTreeMap::new();
        root.insert(String::new(), "http://v8.1c.ru/8.2/mngsrv/ws".to_string());
        let changes = CHANGES.with(std::cell::Cell::get);
        for &(p, u) in changes.map_or(yellowcode_core::remote::planner::ANSWER_PREFIXES, |c| c.0) {
            root.insert(p.to_string(), u.to_string());
        }
        let mut scopes = vec![root];
        scopes.resize_with(value_depth(), Default::default);
        Self { out, scopes }
    }

    fn find_uri(&self, prefix: &str) -> Option<&str> {
        for frame in self.scopes.iter().rev() {
            if let Some(u) = frame.get(prefix) {
                return Some(u.as_str());
            }
        }
        None
    }

    fn find_prefix(&self, uri: &str) -> Option<&str> {
        for frame in self.scopes.iter().rev() {
            for (p, u) in frame {
                if u == uri && self.find_uri(p) == Some(uri) {
                    return Some(p.as_str());
                }
            }
        }
        None
    }

    fn is_prefix_bound(&self, prefix: &str) -> bool {
        self.scopes.iter().any(|f| f.contains_key(prefix))
    }

    fn ensure_prefix(&mut self, uri: &str, allow_default: bool) -> String {
        if uri.is_empty() {
            return String::new();
        }
        if uri == "http://www.w3.org/XML/1998/namespace" {
            return "xml".to_string();
        }
        if let Some(p) = self.find_prefix(uri)
            && (allow_default || !p.is_empty())
        {
            return p.to_string();
        }
        if let Some(pref) = xdto_preferred_prefix(uri)
            && !(pref == "ent" && CHANGES.with(std::cell::Cell::get).is_some())
            && self.find_uri(pref).is_none_or(|u| u == uri)
        {
            if let Some(top) = self.scopes.last_mut() {
                top.insert(pref.to_string(), uri.to_string());
            }
            return pref.to_string();
        }
        let depth = self.scopes.len();
        let mut n = 1u64;
        loop {
            let cand = format!("d{depth}p{n}");
            if !self.is_prefix_bound(&cand) {
                if let Some(top) = self.scopes.last_mut() {
                    top.insert(cand.clone(), uri.to_string());
                }
                return cand;
            }
            n += 1;
        }
    }

    fn format_qname(prefix: &str, local: &str) -> String {
        if prefix.is_empty() {
            local.to_string()
        } else {
            format!("{prefix}:{local}")
        }
    }

    fn flush_current_decls(&mut self) {
        if let Some(top) = self.scopes.last() {
            for (p, u) in top {
                if p.is_empty() {
                    self.out.push_str(" xmlns=\"");
                } else {
                    self.out.push_str(" xmlns:");
                    self.out.push_str(p);
                    self.out.push_str("=\"");
                }
                escape(u, self.out);
                self.out.push('"');
            }
        }
    }

    fn attributes(&mut self, n: roxmltree::Node, typed: bool) -> Vec<(String, String)> {
        let local = n.tag_name().name();
        let is_font = matches!(local, "Font" | "fnt" | "font")
            || resolve_xsi_type(n) == Some((NS_V8UI, "Font"));
        if is_font
            && let Some(ref_val) = n.attribute("ref")
            && let Some((ref_uri, _)) = resolve_node_qname(n, ref_val)
        {
            let reg = match ref_uri {
                NS_UI_FONTS_SYS => Some("sys"),
                NS_UI_STYLE => Some("style"),
                _ => None,
            };
            if let Some(pref) = reg
                && self.find_prefix(ref_uri).is_none()
                && self.find_uri(pref).is_none()
                && let Some(top) = self.scopes.last_mut()
            {
                top.insert(pref.to_string(), ref_uri.to_string());
            }
        }

        let mut attrs: Vec<(String, String)> = Vec::new();
        for a in n.attributes() {
            if !typed && a.namespace() == Some(NS_XSI) && a.name() == "type" {
                continue;
            }
            let val = if a.namespace() == Some(NS_XSI) && a.name() == "type" {
                match resolve_xsi_type(n) {
                    Some((uri, loc)) => {
                        let p = self.ensure_prefix(uri, true);
                        Self::format_qname(&p, loc)
                    }
                    None => a.value().to_string(),
                }
            } else if a.namespace().is_none()
                && a.name() == "ref"
                && let Some((uri, loc)) = resolve_node_qname(n, a.value()).or_else(|| {
                    let uri = n.lookup_namespace_uri(None).filter(|u| !u.is_empty())?;
                    (!a.value().is_empty() && !a.value().contains([':', '{', ' ']))
                        .then_some((uri, a.value()))
                })
            {
                let p = self.ensure_prefix(uri, true);
                Self::format_qname(&p, loc)
            } else {
                a.value().to_string()
            };
            let qn = match a.namespace() {
                Some(ans) => {
                    let p = self.ensure_prefix(ans, false);
                    Self::format_qname(&p, a.name())
                }
                None => a.name().to_string(),
            };
            attrs.push((qn, val));
        }
        attrs
    }

    fn write_node(&mut self, n: roxmltree::Node) {
        if !n.is_element() {
            return;
        }
        self.scopes.push(std::collections::BTreeMap::new());

        let elem_ns = n.tag_name().namespace().unwrap_or("");
        let local = n.tag_name().name();
        let tag = if elem_ns.is_empty() {
            if self.find_uri("").is_some_and(|u| !u.is_empty())
                && let Some(top) = self.scopes.last_mut()
            {
                top.insert(String::new(), String::new());
            }
            local.to_string()
        } else if let Some(p) = self.find_prefix(elem_ns) {
            Self::format_qname(p, local)
        } else {
            if let Some(top) = self.scopes.last_mut() {
                top.insert(String::new(), elem_ns.to_string());
            }
            local.to_string()
        };

        let attrs = self.attributes(n, true);

        let elem_kids: Vec<_> = n.children().filter(|c| c.is_element()).collect();
        let leaf_text = if elem_kids.is_empty() {
            let mut raw = String::new();
            for c in n.children() {
                if let Some(t) = c.text() {
                    raw.push_str(t);
                }
            }
            if !raw.is_empty()
                && is_qname_text_elem(n)
                && let Some((uri, loc)) = resolve_node_qname(n, &raw)
            {
                let p = self.ensure_prefix(uri, true);
                Self::format_qname(&p, loc)
            } else {
                raw
            }
        } else {
            String::new()
        };

        self.out.push('<');
        self.out.push_str(&tag);
        self.flush_current_decls();
        for (qn, val) in &attrs {
            self.out.push(' ');
            self.out.push_str(qn);
            self.out.push_str("=\"");
            escape(val, self.out);
            self.out.push('"');
        }
        if elem_kids.is_empty() && leaf_text.is_empty() {
            self.out.push_str("/>");
            self.scopes.pop();
            return;
        }
        self.out.push('>');
        if elem_kids.is_empty() {
            escape(&leaf_text, self.out);
        } else {
            for c in elem_kids {
                self.write_node(c);
            }
        }
        self.out.push_str("</");
        self.out.push_str(&tag);
        self.out.push('>');
        self.scopes.pop();
    }
}

fn x_from_dcs_node(n: roxmltree::Node) -> yellowcode_core::remote::planner::X {
    use yellowcode_core::remote::planner::{X, XText};
    let mut x = X::new(n.tag_name().namespace().unwrap_or(""), n.tag_name().name());
    for a in n.attributes() {
        let ns = a.namespace().unwrap_or("");
        let v = if ns == NS_XSI && a.name() == "type" {
            match resolve_xsi_type(n) {
                Some((uri, loc)) => XText::QName(uri.to_string(), loc.to_string()),
                None => XText::Plain(a.value().to_string()),
            }
        } else if ns.is_empty()
            && a.name() == "ref"
            && let Some((uri, loc)) = resolve_node_qname(n, a.value())
        {
            XText::QName(uri.to_string(), loc.to_string())
        } else {
            XText::Plain(a.value().to_string())
        };
        x.attrs.push((ns.to_string(), a.name().to_string(), v));
    }
    let mut text = String::new();
    for c in n.children() {
        if c.is_element() {
            x.kids.push(x_from_dcs_node(c));
        } else if let Some(t) = c.text() {
            text.push_str(t);
        }
    }
    if !x.kids.is_empty() && text.trim().is_empty() {
        text.clear();
    }
    x.text = if x.kids.is_empty()
        && !text.is_empty()
        && is_qname_text_elem(n)
        && let Some((uri, loc)) = resolve_node_qname(n, &text)
    {
        XText::QName(uri.to_string(), loc.to_string())
    } else {
        XText::Plain(text)
    };
    x
}

fn write_xdto_typed(out: &mut String, ex: &mut Execution, v: &Value) -> Result<(), QueryError> {
    let mut xml = String::new();
    match write_xdto_value(&mut xml, ex, v, true) {
        Ok(()) => out.push_str(&xml),
        Err(refused) => {
            let collection = bsl_stdlib::array_items(v).is_some()
                || bsl_stdlib::structure_fields(v).is_some()
                || bsl_stdlib::map_pairs(v).is_some();
            xml.clear();
            if !collection || super::call::write_typed_data(&mut xml, ex, v, value_depth()).is_err()
            {
                let inside = if collection {
                    refused_inside(ex, v, 0)
                } else {
                    None
                };
                return Err(match (inside, refused) {
                    (Some(at), QueryError::Unobserved(text)) => {
                        QueryError::Unobserved(format!("{text} [{at}]"))
                    }
                    (_, refused) => refused,
                });
            }
            out.push_str(&xml);
        }
    }
    Ok(())
}

fn refused_inside(ex: &mut Execution, v: &Value, depth: usize) -> Option<String> {
    let inner: Vec<(String, Value)> = if let Some(items) = bsl_stdlib::array_items(v) {
        let at = |(i, x): (usize, Value)| (i.to_string(), x);
        items.into_iter().enumerate().map(at).collect()
    } else if let Some(fields) = bsl_stdlib::structure_fields(v) {
        fields
    } else if let Some(pairs) = bsl_stdlib::map_pairs(v) {
        let mut out = Vec::new();
        for (k, x) in pairs {
            out.push(("key".to_string(), k));
            out.push(("value".to_string(), x));
        }
        out
    } else {
        return write_xdto_value(&mut String::new(), ex, v, true)
            .is_err()
            .then(|| type_name_of(ex, v));
    };
    if depth > 8 {
        return None;
    }
    inner.into_iter().find_map(|(name, x)| {
        x.as_object()?;
        let found = refused_inside(ex, &x, depth + 1)?;
        Some(format!("{name}.{found}"))
    })
}

pub(crate) fn write_platform_value(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    prefixes: Prefixes,
    depth: usize,
) -> Result<(), QueryError> {
    let _scope = ChangesScope::at(prefixes, depth);
    if is_of(v, "РасписаниеРегламентногоЗадания") {
        return write_value(out, ex, v);
    }
    write_xdto_typed(out, ex, v)
}

pub(crate) fn write_xdto_value(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    typed: bool,
) -> Result<(), QueryError> {
    let mut what = type_name_of(ex, v);
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        let inner: Vec<String> = fields
            .iter()
            .map(|(k, f)| format!("{k}: {}", type_name_of(ex, f)))
            .collect();
        what = format!("{what} ({})", inner.join(", "));
    }
    if let Some(items) = bsl_stdlib::array_items(v) {
        let mut inner: Vec<String> = items.iter().map(|i| type_name_of(ex, i)).collect();
        inner.dedup();
        what = format!("{what} ({})", inner.join(", "));
    }
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "an XDTO value of the form data {what}: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let w = ex.construct_by_name("ЗаписьXML", &mut []).map_err(failed)?;
    ex.call_method(&w, "УстановитьСтроку", &mut [], false)
        .map_err(failed)?;
    let ser = ex.global_property("СериализаторXDTO").map_err(failed)?;
    let explicit = bsl_stdlib::api::system_enum_value("НазначениеТипаXML", "Явное")
        .ok_or_else(|| QueryError::Unobserved("НазначениеТипаXML.Явное".into()))?;
    ex.call_method(
        &ser,
        "ЗаписатьXML",
        &mut [Arg::Val(w.clone()), Arg::Val(v.clone()), Arg::Val(explicit)],
        false,
    )
    .map_err(failed)?;
    let text = match ex
        .call_method(&w, "Закрыть", &mut [], true)
        .map_err(failed)?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let doc = xml_tree::parse(&text)
        .map_err(|e| QueryError::Unobserved(format!("an XDTO value of the form data: {e}")))?;
    let root = doc.root_element();
    let (ty_ns, ty_local) = resolve_xsi_type(root)
        .ok_or_else(|| QueryError::Unobserved(format!("the type of an XDTO value: {text}")))?;
    let mut writer = XdtoXmlWriter::for_query_prop(out);
    let ty = if typed {
        let ty_prefix = writer.ensure_prefix(ty_ns, true);
        XdtoXmlWriter::format_qname(&ty_prefix, ty_local)
    } else {
        String::new()
    };
    let attrs = writer.attributes(root, false);
    let elem_kids: Vec<_> = root.children().filter(|c| c.is_element()).collect();
    let leaf_text = if elem_kids.is_empty() {
        let mut raw = String::new();
        for c in root.children() {
            if let Some(t) = c.text() {
                raw.push_str(t);
            }
        }
        if !raw.is_empty()
            && is_qname_text_elem(root)
            && let Some((uri, loc)) = resolve_node_qname(root, &raw)
        {
            let p = writer.ensure_prefix(uri, true);
            XdtoXmlWriter::format_qname(&p, loc)
        } else {
            raw
        }
    } else {
        String::new()
    };
    writer.out.push_str("<uo:v");
    writer.flush_current_decls();
    if typed {
        writer.out.push_str(" xsi:type=\"");
        escape(&ty, writer.out);
        writer.out.push('"');
    }
    for (name, value) in &attrs {
        writer.out.push(' ');
        writer.out.push_str(name);
        writer.out.push_str("=\"");
        escape(value, writer.out);
        writer.out.push('"');
    }
    if elem_kids.is_empty() && leaf_text.is_empty() {
        writer.out.push_str("/>");
    } else {
        writer.out.push('>');
        if elem_kids.is_empty() {
            escape(&leaf_text, writer.out);
        } else {
            for c in elem_kids {
                writer.write_node(c);
            }
        }
        writer.out.push_str("</uo:v>");
    }
    Ok(())
}

const NS_DCS_CORE: &str = "http://v8.1c.ru/8.1/data-composition-system/core";

fn write_dcs_item(out: &mut String, ex: &mut Execution, v: &Value) -> Result<(), QueryError> {
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "a value of the form data (an element of settings): {}",
            crate::proto::exc_text(&e)
        ))
    };
    let w = ex.construct_by_name("ЗаписьXML", &mut []).map_err(failed)?;
    ex.call_method(&w, "УстановитьСтроку", &mut [], false)
        .map_err(failed)?;
    let ser = ex.global_property("СериализаторXDTO").map_err(failed)?;
    let explicit = bsl_stdlib::api::system_enum_value("НазначениеТипаXML", "Явное")
        .ok_or_else(|| QueryError::Unobserved("НазначениеТипаXML.Явное".into()))?;
    ex.call_method(
        &ser,
        "ЗаписатьXML",
        &mut [Arg::Val(w.clone()), Arg::Val(v.clone()), Arg::Val(explicit)],
        false,
    )
    .map_err(failed)?;
    let text = match ex
        .call_method(&w, "Закрыть", &mut [], true)
        .map_err(failed)?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let doc = xml_tree::parse(&text)
        .map_err(|e| QueryError::Unobserved(format!("an element of settings: {e}")))?;
    let root = doc.root_element();
    let local = root
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .and_then(|t| t.rsplit(':').next())
        .ok_or_else(|| {
            QueryError::Unobserved(format!("the type of an element of settings: {text}"))
        })?;
    out.push_str(&format!(
        "<uo:v xmlns:dcsset=\"{NS_DCS_SETTINGS}\" xsi:type=\"dcsset:{local}\">"
    ));
    for c in root.children() {
        dcs_node(c, false, out)?;
    }
    out.push_str("</uo:v>");
    Ok(())
}

fn dcs_node(n: roxmltree::Node, core: bool, out: &mut String) -> Result<(), QueryError> {
    if n.is_text() {
        escape(n.text().unwrap_or(""), out);
        return Ok(());
    }
    if !n.is_element() {
        return Ok(());
    }
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    let mut decls = String::new();
    let (name, inner_core) = match ns {
        NS_DCS_SETTINGS => (format!("dcsset:{local}"), core),
        NS_DCS_CORE if core => (local.to_string(), true),
        NS_DCS_CORE => {
            decls.push_str(&format!(" xmlns=\"{NS_DCS_CORE}\""));
            (local.to_string(), true)
        }
        other => match super::dlist::prefix_of(other) {
            Some(p) => (format!("{p}:{local}"), core),
            None => {
                return Err(QueryError::Unobserved(format!(
                    "an element of settings: the namespace {other}"
                )));
            }
        },
    };
    out.push('<');
    out.push_str(&name);
    out.push_str(&decls);
    for a in n.attributes() {
        let value = if a.namespace() == Some("http://www.w3.org/2001/XMLSchema-instance")
            && a.name() == "type"
        {
            let (p, l) = a.value().split_once(':').unwrap_or(("", a.value()));
            let uri = n
                .lookup_namespace_uri((!p.is_empty()).then_some(p))
                .unwrap_or("");
            match uri {
                NS_DCS_CORE => {
                    out.push_str(&format!(" xmlns:dcscor=\"{NS_DCS_CORE}\""));
                    format!("dcscor:{l}")
                }
                u => match super::dlist::prefix_of(u) {
                    Some(px) => format!("{px}:{l}"),
                    None => {
                        return Err(QueryError::Unobserved(format!(
                            "an element of settings: the type of the namespace {u}"
                        )));
                    }
                },
            }
        } else if a.namespace().is_none() {
            a.value().to_string()
        } else {
            continue;
        };
        let qn = match a.namespace() {
            Some("http://www.w3.org/2001/XMLSchema-instance") => format!("xsi:{}", a.name()),
            _ => a.name().to_string(),
        };
        out.push_str(&format!(" {qn}=\""));
        escape(&value, out);
        out.push('"');
    }
    let kids: Vec<_> = n.children().collect();
    if kids.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    for c in kids {
        dcs_node(c, inner_core, out)?;
    }
    out.push_str(&format!("</{name}>"));
    Ok(())
}

pub(crate) fn write_xdto(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
) -> Result<(), QueryError> {
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "an XDTO value of the form data: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let w = ex.construct_by_name("ЗаписьXML", &mut []).map_err(failed)?;
    ex.call_method(&w, "УстановитьСтроку", &mut [], false)
        .map_err(failed)?;
    let ser = ex.global_property("СериализаторXDTO").map_err(failed)?;
    ex.call_method(
        &ser,
        "ЗаписатьXML",
        &mut [Arg::Val(w.clone()), Arg::Val(v.clone())],
        false,
    )
    .map_err(failed)?;
    let text = match ex
        .call_method(&w, "Закрыть", &mut [], true)
        .map_err(failed)?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let doc = xml_tree::parse(&text)
        .map_err(|e| QueryError::Unobserved(format!("an XDTO value of the form data: {e}")))?;
    let mut writer = XdtoXmlWriter::for_query_prop(out);
    writer.out.push_str("<uo:v>");
    for c in doc.root_element().children().filter(|c| c.is_element()) {
        writer.write_node(c);
    }
    writer.out.push_str("</uo:v>");
    Ok(())
}

const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";

const SETTINGS_NS: &[(&str, &str)] = &[
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
];

const CALL_SETTINGS_NS: &[(&str, &str)] = &[
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
];

pub(crate) fn settings_x(
    ex: &mut Execution,
    v: &Value,
    member: &str,
) -> Result<yellowcode_core::remote::planner::X, QueryError> {
    let text = settings_file(ex, v, member)?;
    let doc = xml_tree::parse(&text)
        .map_err(|e| QueryError::Unobserved(format!("the settings of a composer: {e}")))?;
    let mut x = x_from_dcs_node(doc.root_element());
    without_indent(&mut x);
    Ok(x)
}

pub(crate) fn settings_file(
    ex: &mut Execution,
    v: &Value,
    member: &str,
) -> Result<String, QueryError> {
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "the settings of a composer: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let value = ex.get_member(v, member).map_err(failed)?;
    let w = ex.construct_by_name("ЗаписьXML", &mut []).map_err(failed)?;
    ex.call_method(&w, "УстановитьСтроку", &mut [], false)
        .map_err(failed)?;
    let ser = ex.global_property("СериализаторXDTO").map_err(failed)?;
    ex.call_method(
        &ser,
        "ЗаписатьXML",
        &mut [Arg::Val(w.clone()), Arg::Val(value)],
        false,
    )
    .map_err(failed)?;
    match ex
        .call_method(&w, "Закрыть", &mut [], true)
        .map_err(failed)?
    {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Ok(String::new()),
    }
}

pub(crate) fn write_call_composer(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::xml::Writer;
    let fixed = settings_x(ex, v, "ФиксированныеНастройки")?;
    if !fixed.kids.is_empty() {
        return Err(QueryError::Unobserved(
            "the fixed settings of a composer in the changes of a call".into(),
        ));
    }
    let mut prefixes: Vec<(&str, &str)> =
        yellowcode_core::remote::planner::REQUEST_PREFIXES.to_vec();
    prefixes.extend_from_slice(CALL_SETTINGS_NS);
    let decls: String = CALL_SETTINGS_NS
        .iter()
        .map(|(p, ns)| format!(" xmlns:{p}=\"{ns}\""))
        .collect();
    out.push_str(&format!(
        "<uo:v><SettingsComposer xmlns=\"{NS_DCS_SETTINGS}\">"
    ));
    for (member, tag) in [
        ("Настройки", "settings"),
        ("ПользовательскиеНастройки", "userSettings"),
    ] {
        let mut x = settings_x(ex, v, member)?;
        if tag == "settings" {
            with_item_ids(&mut x);
        } else {
            for k in &mut x.kids {
                with_item_ids(k);
            }
        }
        out.push_str(&format!("<{tag}{decls}"));
        if x.kids.is_empty() {
            out.push_str("/>");
            continue;
        }
        out.push('>');
        let mut w = Writer::at_depth(out, &prefixes, 8);
        for k in &x.kids {
            w.element(k, NS_DCS_SETTINGS);
        }
        out.push_str(&format!("</{tag}>"));
    }
    out.push_str("</SettingsComposer></uo:v>");
    Ok(())
}

pub(crate) fn write_composer_changes(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::xml::Writer;
    let Some(changes) = dcs_objects::composer_changes(v) else {
        return write_composer(
            out,
            ex,
            v,
            yellowcode_core::remote::planner::REQUEST_PREFIXES,
            None,
        );
    };
    let mut prefixes: Vec<(&str, &str)> =
        yellowcode_core::remote::planner::REQUEST_PREFIXES.to_vec();
    prefixes.extend_from_slice(CALL_SETTINGS_NS);
    let decls: String = CALL_SETTINGS_NS
        .iter()
        .map(|(p, ns)| format!(" xmlns:{p}=\"{ns}\""))
        .collect();
    let mut part = |out: &mut String, member: &str, tag: &str| -> Result<(), QueryError> {
        let mut x = settings_x(ex, v, member)?;
        if tag == "userSettings" {
            for k in &mut x.kids {
                with_item_ids(k);
            }
        } else {
            with_item_ids(&mut x);
        }
        out.push_str(&format!("<{tag}{decls}"));
        if x.kids.is_empty() {
            out.push_str("/>");
            return Ok(());
        }
        out.push('>');
        let mut w = Writer::at_depth(out, &prefixes, 8);
        for k in &x.kids {
            w.element(k, NS_DCS_SETTINGS);
        }
        out.push_str(&format!("</{tag}>"));
        Ok(())
    };
    let mut body = String::new();
    if changes.settings {
        part(&mut body, "Настройки", "settings")?;
    }
    if let Some(address) = &changes.source {
        let Some(address) = address else {
            return Err(QueryError::Unobserved(
                "the source of a composer made of a schema object in the changes of a call".into(),
            ));
        };
        body.push_str("<source behaviour=\"0\"><sourceID xsi:type=\"xs:string\">");
        escape(address, &mut body);
        body.push_str("</sourceID></source>");
    }
    let user_written = changes.user_settings && !changes.user_settings_empty;
    if user_written {
        part(&mut body, "ПользовательскиеНастройки", "userSettings")?;
    }
    if changes.fixed_settings {
        part(&mut body, "ФиксированныеНастройки", "fixedSettings")?;
    }
    if changes.user_settings && changes.user_settings_empty {
        body.push_str("<emptyUserSettings>true</emptyUserSettings>");
    }
    if body.is_empty() {
        out.push_str(&format!(
            "<uo:v><SettingsComposer xmlns=\"{NS_DCS_SETTINGS}\"/></uo:v>"
        ));
    } else {
        out.push_str(&format!(
            "<uo:v><SettingsComposer xmlns=\"{NS_DCS_SETTINGS}\">{body}</SettingsComposer></uo:v>"
        ));
    }
    Ok(())
}

fn with_open_filter(
    x: &mut yellowcode_core::remote::planner::X,
    open_filter: &[(String, String, String)],
) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::X;
    if open_filter.is_empty() {
        return Ok(());
    }
    let mut given = format!(
        "<filter {} xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">",
        super::call::REQUEST_NS.replacen("http://v8.1c.ru/8.2/mngsrv/ws", NS_DCS_SETTINGS, 1)
    );
    for (field, ty, value) in open_filter {
        given.push_str("<item xsi:type=\"FilterItemComparison\"><left xsi:type=\"dcscor:Field\">");
        escape(field, &mut given);
        given.push_str("</left><comparisonType>Equal</comparisonType><right xsi:type=\"");
        escape(ty, &mut given);
        given.push_str("\">");
        escape(value, &mut given);
        given.push_str("</right></item>");
    }
    given.push_str("</filter>");
    let doc = xml_tree::parse(&given)
        .map_err(|e| QueryError::Unobserved(format!("the filter of the opening: {e}")))?;
    let given: X = x_from_dcs_node(doc.root_element());
    match x.kids.iter_mut().find(|k| k.name == "filter") {
        Some(f) => {
            f.kids.splice(0..0, given.kids);
        }
        None => x.kids.insert(0, given),
    }
    Ok(())
}

#[derive(Debug, Default)]
pub(crate) struct CodeFilter {
    pub(crate) fixed: Option<String>,
    pub(crate) changed: Option<ChangedFilter>,
    pub(crate) fixed_nodes: Vec<super::rows::FilterNode>,
    pub(crate) base: super::rows::SettingsFilter,
    pub(crate) user_filter: Option<super::rows::UserFilter>,
}

#[derive(Debug, Default)]
pub(crate) struct ChangedFilter {
    pub(crate) settings: String,
    pub(crate) own: String,
    pub(crate) whole: Option<String>,
}

pub(crate) fn settings_item_text(x: &yellowcode_core::remote::planner::X) -> String {
    let mut prefixes: Vec<(&str, &str)> =
        yellowcode_core::remote::planner::REQUEST_PREFIXES.to_vec();
    prefixes.extend_from_slice(CALL_SETTINGS_NS);
    prefixes.push(("dcsset", NS_DCS_SETTINGS));
    let mut out = String::new();
    yellowcode_core::remote::planner::xml::Writer::at_depth(&mut out, &prefixes, 8).element(x, "");
    out
}

pub(crate) fn list_code_filter(
    ex: &mut Execution,
    list: &Value,
    open_filter: &[(String, String, String)],
) -> Result<CodeFilter, QueryError> {
    use yellowcode_core::remote::planner::X;
    let failed = |e: Exception| QueryError::Code(crate::proto::exc_text(&e));
    let Some(composer) = crate::items::list_composer(list) else {
        return Ok(CodeFilter::default());
    };
    let count = |ex: &mut Execution, path: &[&str]| -> Result<bool, QueryError> {
        let mut v = composer.clone();
        for m in path {
            v = ex.get_member(&v, m).map_err(failed)?;
        }
        let n = ex
            .call_method(&v, "Количество", &mut [], true)
            .map_err(failed)?;
        Ok(!matches!(n, Value::Number(n) if n.to_string() == "0"))
    };
    let in_fixed = count(ex, &["ФиксированныеНастройки", "Отбор", "Элементы"])?;
    let mut out = CodeFilter::default();
    let write = settings_item_text;
    if in_fixed || !open_filter.is_empty() {
        let mut x = if in_fixed {
            settings_x(ex, &composer, "ФиксированныеНастройки")?
        } else {
            X::new(NS_DCS_SETTINGS, "settings")
        };
        x.kids.retain(|k| k.name == "filter");
        if let Some(f) = x.kids.first() {
            out.fixed_nodes = super::rows::filter_nodes_of(&write(f))?;
        }
        with_open_filter(&mut x, open_filter)?;
        with_item_ids(&mut x);
        out.fixed = x.kids.iter().find(|k| k.name == "filter").map(&write);
    }
    let mut x = settings_x(ex, &composer, "Настройки")?;
    x.kids.retain(|k| k.name == "filter");
    with_item_ids(&mut x);
    if let Some(filter) = x.kids.first() {
        out.base = super::rows::SettingsFilter::of_answer(&write(filter))?;
    }
    if !crate::items::list_settings_changed(list) {
        return Ok(out);
    }
    let items = |x: &X| -> String {
        (x.kids.iter())
            .filter(|k| k.name == "item")
            .map(&write)
            .collect()
    };
    let mut changed = ChangedFilter {
        settings: x.kids.first().map(&items).unwrap_or_default(),
        ..ChangedFilter::default()
    };
    let mut user = settings_x(ex, &composer, "ПользовательскиеНастройки")?;
    let kind = |k: &X| {
        (k.attrs.iter())
            .find(|(_, n, _)| n == "type")
            .and_then(|(_, _, v)| v.plain().rsplit(':').next().map(str::to_string))
            .unwrap_or_default()
    };
    for k in user.kids.iter_mut().filter(|k| k.name == "item") {
        match kind(k).as_str() {
            "FilterItemComparison" | "FilterItemGroup" => changed.own.push_str(&write(k)),
            "Filter" => {
                with_item_ids(k);
                changed.whole = Some(items(k));
            }
            _ => {}
        }
    }
    let whole = x.kids.first().and_then(|f| {
        (f.kids.iter())
            .find(|k| k.name == "userSettingID")
            .map(|k| k.text.plain().to_string())
    });
    let whole = match (&changed.whole, whole) {
        (Some(items), Some(id)) => format!(
            "<dcsset:item xsi:type=\"dcsset:Filter\">{items}<dcsset:userSettingID>{id}</dcsset:userSettingID></dcsset:item>"
        ),
        _ => String::new(),
    };
    out.user_filter = Some(super::rows::UserFilter::of_answer(&format!(
        "<dcsset:userSettings>{}{whole}</dcsset:userSettings>",
        changed.own
    ))?);
    out.changed = Some(changed);
    Ok(out)
}

pub(crate) fn call_settings_part(full: &str, part: &str) -> Result<String, QueryError> {
    use yellowcode_core::remote::planner::xml::Writer;
    let refused = |e: &str| QueryError::Unobserved(format!("the settings of a dynamic list: {e}"));
    let text = format!(
        "<r {} xmlns:dcsset=\"{NS_DCS_SETTINGS}\" xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\">{full}</r>",
        super::call::REQUEST_NS
            .replace(
                "xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\"",
                ""
            )
            .replace(
                "xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\"",
                ""
            )
            .replace("xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\"", "")
            .replace(
                "xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\"",
                ""
            )
    );
    let doc = xml_tree::parse(&text).map_err(|e| refused(&e.to_string()))?;
    let node = doc
        .descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == part
                && n.tag_name().namespace() == Some(NS_DCS_SETTINGS)
        })
        .ok_or_else(|| refused(&format!("no {part}")))?;
    let x = x_from_dcs_node(node);
    let mut prefixes: Vec<(&str, &str)> =
        yellowcode_core::remote::planner::REQUEST_PREFIXES.to_vec();
    prefixes.extend_from_slice(CALL_SETTINGS_NS);
    let mut out = format!("<{part} xmlns=\"{NS_DCS_SETTINGS}\"");
    for (p, ns) in CALL_SETTINGS_NS {
        out.push_str(&format!(" xmlns:{p}=\"{ns}\""));
    }
    if x.kids.is_empty() {
        out.push_str("/>");
        return Ok(out);
    }
    out.push('>');
    let mut w = Writer::at_depth(&mut out, &prefixes, 8);
    for k in &x.kids {
        w.element(k, NS_DCS_SETTINGS);
    }
    out.push_str(&format!("</{part}>"));
    Ok(out)
}

pub(crate) fn settings_beyond_filter(
    ex: &mut Execution,
    v: &Value,
) -> Result<(Vec<(String, String)>, bool), QueryError> {
    use yellowcode_core::remote::planner::{REQUEST_PREFIXES, xml::Writer};
    let (mut others, mut appearance) = (Vec::new(), false);
    for member in ["Настройки", "ФиксированныеНастройки"] {
        let fixed = member != "Настройки";
        for k in &settings_x(ex, v, member)?.kids {
            let held = k.name == "item" || k.kids.iter().any(|i| i.name == "item");
            let part = match k.name.as_str() {
                _ if !held => continue,
                "filter" | "additionalProperties" => continue,
                "dataParameters" if fixed => continue,
                "conditionalAppearance" => {
                    appearance = true;
                    continue;
                }
                "item" => "grouping",
                name => name,
            };
            let mut text = String::new();
            Writer::new(&mut text, REQUEST_PREFIXES).element(k, NS_DCS_SETTINGS);
            others.push((part.to_string(), text));
        }
    }
    Ok((others, appearance))
}

pub(crate) fn write_list_fixed_settings(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    open_filter: &[(String, String, String)],
    appearance: bool,
) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::xml::Writer;
    let mut x = settings_x(ex, v, "ФиксированныеНастройки")?;
    for part in x.kids.iter_mut().filter(|k| k.name == "dataParameters") {
        part.kids.retain(|i| {
            i.kids.iter().any(|c| c.name == "value")
                || !i
                    .kids
                    .iter()
                    .any(|c| c.name == "use" && c.text.plain() == "false")
        });
    }
    x.kids.retain(|k| match k.name.as_str() {
        "filter" | "dataParameters" => !k.kids.is_empty(),
        "conditionalAppearance" => appearance && k.kids.iter().any(|i| i.name == "item"),
        _ => false,
    });
    with_open_filter(&mut x, open_filter)?;
    with_item_ids(&mut x);
    let mut prefixes: Vec<(&str, &str)> =
        yellowcode_core::remote::planner::REQUEST_PREFIXES.to_vec();
    prefixes.extend_from_slice(CALL_SETTINGS_NS);
    out.push_str(&format!("<fixedSettings xmlns=\"{NS_DCS_SETTINGS}\""));
    for (p, ns) in CALL_SETTINGS_NS {
        out.push_str(&format!(" xmlns:{p}=\"{ns}\""));
    }
    if x.kids.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    let mut w = Writer::at_depth(out, &prefixes, 8);
    for k in &x.kids {
        w.element(k, NS_DCS_SETTINGS);
    }
    out.push_str("</fixedSettings>");
    Ok(())
}

pub(crate) fn write_user_settings_only(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::xml::Writer;
    let mut user = settings_x(ex, v, "ПользовательскиеНастройки")?;
    for k in &mut user.kids {
        with_item_ids(k);
    }
    let mut prefixes: Vec<(&str, &str)> =
        yellowcode_core::remote::planner::REQUEST_PREFIXES.to_vec();
    prefixes.extend_from_slice(CALL_SETTINGS_NS);
    let decls: String = CALL_SETTINGS_NS
        .iter()
        .map(|(p, ns)| format!(" xmlns:{p}=\"{ns}\""))
        .collect();
    out.push_str(&format!(
        "<uo:v><SettingsComposer xmlns=\"{NS_DCS_SETTINGS}\"><userSettings{decls}"
    ));
    if user.kids.is_empty() {
        out.push_str("/>");
    } else {
        out.push('>');
        let mut w = Writer::new(out, &prefixes);
        for k in &user.kids {
            w.element(k, NS_DCS_SETTINGS);
        }
        out.push_str("</userSettings>");
    }
    out.push_str("</SettingsComposer></uo:v>");
    Ok(())
}

pub(crate) fn with_item_ids(x: &mut yellowcode_core::remote::planner::X) {
    use yellowcode_core::remote::planner::XText;
    let no_item_ids = x.name == "userFields"
        || x.attrs
            .iter()
            .any(|(_, n, v)| n == "type" && v.plain().ends_with("SettingStructure"));
    let mut n = 0;
    let (mut columns, mut rows) = (0, 0);
    for k in &mut x.kids {
        if k.ns == NS_DCS_SETTINGS {
            let id = match k.name.as_str() {
                "item" if no_item_ids => None,
                "item" => {
                    n += 1;
                    Some(n)
                }
                "point" | "series" => Some(1),
                "column" => {
                    columns += 1;
                    Some(columns)
                }
                "row" => {
                    rows += 1;
                    Some(rows)
                }
                _ => None,
            };
            if let Some(id) = id {
                k.attrs
                    .push((String::new(), "iID".into(), XText::Plain(id.to_string())));
            }
        }
        with_item_ids(k);
    }
}

fn without_indent(x: &mut yellowcode_core::remote::planner::X) {
    use yellowcode_core::remote::planner::XText;
    if !x.kids.is_empty() && x.text.plain().trim().is_empty() {
        x.text = XText::Plain(String::new());
    }
    for k in &mut x.kids {
        without_indent(k);
    }
}

pub(crate) fn write_composer(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    root: yellowcode_core::remote::planner::Prefixes,
    depth: Option<usize>,
) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::xml::Writer;
    let mut x = settings_x(ex, v, "Настройки")?;
    with_item_ids(&mut x);
    let mut user = settings_x(ex, v, "ПользовательскиеНастройки")?;
    for k in &mut user.kids {
        with_item_ids(k);
    }
    let own = match root.iter().any(|(p, _)| *p == "v8ui") {
        true => SETTINGS_NS,
        false => CALL_SETTINGS_NS,
    };
    let mut prefixes: Vec<(&str, &str)> = root.to_vec();
    prefixes.extend_from_slice(own);
    let decls: String = own
        .iter()
        .map(|(p, ns)| format!(" xmlns:{p}=\"{ns}\""))
        .collect();
    out.push_str("<uo:v>");
    out.push_str(&format!("<settings xmlns=\"{NS_DCS_SETTINGS}\"{decls}"));
    if x.kids.is_empty() {
        out.push_str("/>");
    } else {
        out.push('>');
        let mut w = match depth {
            Some(d) => Writer::at_depth(out, &prefixes, d),
            None => Writer::new(out, &prefixes),
        };
        for k in &x.kids {
            w.element(k, NS_DCS_SETTINGS);
        }
        out.push_str("</settings>");
    }
    out.push_str(&format!("<userSettings xmlns=\"{NS_DCS_SETTINGS}\"{decls}"));
    if user.kids.is_empty() {
        out.push_str("/>");
    } else {
        out.push('>');
        let mut w = match depth {
            Some(d) => Writer::at_depth(out, &prefixes, d),
            None => Writer::new(out, &prefixes),
        };
        for k in &user.kids {
            w.element(k, NS_DCS_SETTINGS);
        }
        out.push_str("</userSettings>");
    }
    let mut fixed = settings_x(ex, v, "ФиксированныеНастройки")?;
    if !fixed.kids.is_empty() {
        with_item_ids(&mut fixed);
        out.push_str(&format!(
            "<fixedSettings xmlns=\"{NS_DCS_SETTINGS}\"{decls}>"
        ));
        let mut w = match depth {
            Some(d) => Writer::at_depth(out, &prefixes, d),
            None => Writer::new(out, &prefixes),
        };
        for k in &fixed.kids {
            w.element(k, NS_DCS_SETTINGS);
        }
        out.push_str("</fixedSettings>");
    }
    out.push_str("</uo:v>");
    dcs_objects::reset_composer_changes(v);
    Ok(())
}

pub(crate) fn write_planner(
    out: &mut String,
    ex: &mut Execution,
    v: &Value,
    root: yellowcode_core::remote::planner::Prefixes,
    depth: Option<usize>,
) -> Result<(), QueryError> {
    let written = match depth {
        Some(d) => yellowcode_core::remote::planner::write_at(ex, v, root, d),
        None => yellowcode_core::remote::planner::write(ex, v, root),
    };
    let xml = written.map_err(|e| {
        QueryError::Unobserved(format!(
            "a planner of the form data: {}",
            crate::proto::exc_text(&e)
        ))
    })?;
    match xml {
        Some(x) => {
            out.push_str("<uo:v>");
            out.push_str(&x);
            out.push_str("</uo:v>");
            Ok(())
        }
        None => write_value(out, ex, v),
    }
}

pub(crate) fn typed_value(
    cfg: &Configuration,
    ex: &mut Execution,
    v: roxmltree::Node,
) -> Result<Value, QueryError> {
    let p = typed_record_key(cfg, read_param(v, 0)?)?;
    param(ex, &p)
}

pub(super) fn param(ex: &mut Execution, p: &Param) -> Result<Value, QueryError> {
    match p {
        Param::Text { ty, text } => param_value(ex, ty, text),
        Param::Xml { xml, .. } => super::call::param_of_xml(ex, xml),
        Param::List(xml) => list_param(ex, xml),
        Param::Picture(name) => {
            let failed = |e: Exception| {
                QueryError::Unobserved(format!(
                    "a parameter of the type Picture {name}: {}",
                    crate::proto::exc_text(&e)
                ))
            };
            let library = ex.global_property("БиблиотекаКартинок").map_err(failed)?;
            ex.get_member(&library, name).map_err(failed)
        }
        Param::DcsSettings(xml) => {
            dcs_objects::settings_from_xml(ex, xml.as_bytes()).map_err(|e| {
                QueryError::Unobserved(format!(
                    "a parameter of the type dcsset:Settings: {}",
                    crate::proto::exc_text(&ex.call_error(e))
                ))
            })
        }
        Param::DcsUserSettings(xml) => dcs_objects::user_settings_from_xml(ex, xml.as_bytes())
            .map_err(|e| {
                QueryError::Unobserved(format!(
                    "a parameter of the type dcsset:UserSettings: {}",
                    crate::proto::exc_text(&ex.call_error(e))
                ))
            }),
        Param::RecordKey { fields, .. } if fields.is_empty() => Ok(Value::Undefined),
        Param::RecordKey {
            register,
            fields,
            accumulation,
            ..
        } => {
            let failed = |e: Exception| {
                QueryError::Unobserved(format!(
                    "a record key of {register}: {}",
                    crate::proto::exc_text(&e)
                ))
            };
            let s = ex.construct_by_name("Структура", &mut []).map_err(failed)?;
            for (name, p) in fields {
                let v = param(ex, p)?;
                ex.call_method(
                    &s,
                    "Вставить",
                    &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v)],
                    false,
                )
                .map_err(failed)?;
            }
            let regs = ex
                .global_property(if *accumulation {
                    "РегистрыНакопления"
                } else {
                    "РегистрыСведений"
                })
                .map_err(failed)?;
            let m = ex.get_member(&regs, register).map_err(failed)?;
            ex.call_method(&m, "СоздатьКлючЗаписи", &mut [Arg::Val(s)], true)
                .map_err(failed)
        }
        Param::Structure(props) => {
            let failed = |e: Exception| {
                QueryError::Unobserved(format!(
                    "a structure parameter: {}",
                    crate::proto::exc_text(&e)
                ))
            };
            let s = ex.construct_by_name("Структура", &mut []).map_err(failed)?;
            for (name, v) in props {
                let v = param(ex, v)?;
                ex.call_method(
                    &s,
                    "Вставить",
                    &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v)],
                    false,
                )
                .map_err(failed)?;
            }
            Ok(s)
        }
        Param::Array(items) => {
            let failed = |e: Exception| {
                QueryError::Unobserved(format!(
                    "an array parameter: {}",
                    crate::proto::exc_text(&e)
                ))
            };
            let a = ex.construct_by_name("Массив", &mut []).map_err(failed)?;
            for v in items {
                let v = param(ex, v)?;
                ex.call_method(&a, "Добавить", &mut [Arg::Val(v)], false)
                    .map_err(failed)?;
            }
            Ok(a)
        }
    }
}

fn list_param(ex: &mut Execution, xml: &str) -> Result<Value, QueryError> {
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "a parameter of a value list or a map: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let text = format!(
        "<w xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{xml}</w>"
    );
    let r = ex.construct_by_name("ЧтениеXML", &mut []).map_err(failed)?;
    ex.call_method(
        &r,
        "УстановитьСтроку",
        &mut [Arg::Val(Value::from(text.as_str()))],
        false,
    )
    .map_err(failed)?;
    for _ in 0..2 {
        ex.call_method(&r, "Прочитать", &mut [], true)
            .map_err(failed)?;
    }
    let ser = ex.global_property("СериализаторXDTO").map_err(failed)?;
    ex.call_method(&ser, "ПрочитатьXML", &mut [Arg::Val(r)], true)
        .map_err(failed)
}

pub(crate) fn param_value(ex: &mut Execution, ty: &str, text: &str) -> Result<Value, QueryError> {
    let Some((prefix, local)) = ty.split_once(':') else {
        return Ok(Value::Undefined);
    };
    let uri = match prefix {
        "xs" => "http://www.w3.org/2001/XMLSchema",
        "cfg" => "",
        "v8" if local == "DataChangeType" => {
            let name = match text {
                "Create" => "Добавление",
                "Update" => "Изменение",
                "Delete" => "Удаление",
                _ => {
                    return Err(QueryError::Unobserved(format!("a parameter {ty} {text}")));
                }
            };
            return bsl_stdlib::api::system_enum_value("ВидИзмененияДанных", name)
                .ok_or_else(|| QueryError::Unobserved(format!("a parameter of the type {ty}")));
        }
        "v8" if local == "UUID" => {
            return ex
                .construct_by_name(
                    "УникальныйИдентификатор",
                    &mut [Arg::Val(Value::from(text))],
                )
                .map_err(|e| {
                    QueryError::Unobserved(format!(
                        "a parameter of the type {ty}: {}",
                        crate::proto::exc_text(&e)
                    ))
                });
        }
        "v8" => "http://v8.1c.ru/8.1/data/core",
        "ent" if local == "FoldersAndItemsUse" => {
            let name = match text {
                "Items" => "Элементы",
                "Folders" => "Группы",
                "FoldersAndItems" => "ГруппыИЭлементы",
                _ => {
                    return Err(QueryError::Unobserved(format!("a parameter {ty} {text}")));
                }
            };
            return bsl_stdlib::api::system_enum_value("ИспользованиеГруппИЭлементов", name)
                .ok_or_else(|| QueryError::Unobserved(format!("a parameter of the type {ty}")));
        }
        _ => {
            return Err(QueryError::Unobserved(format!(
                "a parameter of the type {ty}"
            )));
        }
    };
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "a parameter of the type {ty}: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let t = ex
        .call_global(
            "ИзXMLТипа",
            &mut [Arg::Val(Value::from(local)), Arg::Val(Value::from(uri))],
        )
        .map_err(failed)?;
    if matches!(t, Value::Undefined) {
        return Err(QueryError::Unobserved(format!(
            "a parameter of the type {ty}"
        )));
    }
    ex.call_global(
        "XMLЗначение",
        &mut [Arg::Val(t), Arg::Val(Value::from(text))],
    )
    .map_err(failed)
}

fn form_title(
    t: &Target<'_>,
    spec: &FormSpec,
    list_table: Option<&MdObject>,
    objform: bool,
) -> Option<Option<String>> {
    let main = spec.desc.attributes.iter().find(|a| a.main);
    let list_form = main.is_some_and(|a| a.ty.kind() == form_model::TypeKind::DynamicList);
    let form_auto = || {
        form_prop_ru(t.object, t.form_id, "ExtendedPresentation")
            .or_else(|| form_synonym(t.object, t.form_id))
            .unwrap_or_else(|| t.form_name.clone())
    };
    Some(if t.common() {
        Some(
            (!t.storage() && list_form)
                .then(|| list_table.map(extended_list_presentation))
                .flatten()
                .unwrap_or_else(form_auto),
        )
    } else if list_form {
        list_table.map(extended_list_presentation)
    } else if !objform {
        let controller = main.is_some_and(|a| {
            a.ty.types.iter().any(|ty| {
                let ty = ty.rsplit(':').next().unwrap_or(ty);
                ty.starts_with("DataProcessorObject.") || ty.starts_with("ReportObject.")
            })
        });
        Some(if controller || t.generated.is_some() {
            extended_object_presentation(t.object)
        } else {
            form_auto()
        })
    } else {
        return None;
    })
}

fn report_role(t: &Target) -> Option<&'static str> {
    if let Some(o) = &t.owner {
        return (o.object.kind == MdKind::Report).then_some(o.role);
    }
    t.default.filter(|_| t.object.kind == MdKind::Report)
}

fn report_main_of<'a>(t: &Target<'a>, report_settings: bool) -> Option<&'a MdObject> {
    if report_settings {
        return None;
    }
    if t.object.kind == MdKind::Report {
        return Some(t.object);
    }
    t.owner
        .filter(|o| t.common() && o.object.kind == MdKind::Report && o.role == "Форма")
        .map(|o| o.object)
}

fn report_main_title(
    app: &Application,
    report: &MdObject,
    state: Option<&crate::form::ReportExtension>,
) -> Result<String, QueryError> {
    report_variant_title(app, report, extended_object_presentation(report), state)
}

fn report_variant_title(
    app: &Application,
    report: &MdObject,
    base: String,
    state: Option<&crate::form::ReportExtension>,
) -> Result<String, QueryError> {
    let variants = super::report_cd::variants(app, &report.name)?.unwrap_or_default();
    let Some(state) = state else {
        return Ok(match variants.first() {
            Some((_, p)) if p != "Основной" => format!("{base} ({p})"),
            _ => base,
        });
    };
    let show = match variants.as_slice() {
        [] => false,
        [(name, _)] => {
            let key = match &state.variant_key {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            };
            bsl_prim::fold_name(name) != bsl_prim::fold_name(&key)
        }
        _ => true,
    };
    Ok(if show && !state.variant_presentation.is_empty() {
        format!("{base} ({})", state.variant_presentation)
    } else {
        base
    })
}

fn form_prop_ru(o: &MdObject, id: brace::Guid, name: &str) -> Option<String> {
    let props = if o.kind == MdKind::CommonForm {
        &o.props
    } else {
        &o.forms.iter().find(|f| f.id == id)?.props
    };
    props
        .iter()
        .find(|p| p.name == name)
        .and_then(|p| match &p.value {
            md_model::Value::LStr(l) => {
                l.0.iter()
                    .find(|(lang, s)| lang == "ru" && !s.is_empty())
                    .map(|(_, s)| s.clone())
            }
            _ => None,
        })
}

pub(crate) fn shown_code_title(
    cfg: &Configuration,
    spec: &FormSpec,
    key: &str,
    now: &str,
) -> Option<String> {
    let t = target(cfg, key).ok()?;
    let form_text = form_xml_text(cfg, t.form_id).unwrap_or_default();
    let objform = object_form(spec, t.kind);
    let list_table = spec
        .desc
        .attributes
        .iter()
        .find(|a| a.main)
        .filter(|a| a.ty.kind() == form_model::TypeKind::DynamicList)
        .and_then(|a| super::dlist::list_attr(&form_text, &a.name).main_table)
        .and_then(|m| super::dlist::table_object(cfg, &m));
    let own = form_title(&t, spec, list_table, objform).flatten()?;
    if now.is_empty() || now == own {
        return Some(now.to_string());
    }
    Some(code_title(
        now,
        Some(&own),
        !form_text.contains("<AutoTitle>false</AutoTitle>"),
    ))
}

pub(crate) fn code_title(now: &str, own: Option<&str>, auto: bool) -> String {
    match own {
        Some(d) if auto && !d.is_empty() => format!("{now}: {d}"),
        _ => now.to_string(),
    }
}

fn object_form(spec: &FormSpec, kind: Option<ObjKind>) -> bool {
    let Some(kind) = kind else { return false };
    if !kind.is_reference() {
        return false;
    }
    spec.desc.attributes.iter().any(|a| {
        a.main
            && matches!(a.ty.kind(), form_model::TypeKind::Other(t) if t.starts_with("cfg:") && t.contains("Object."))
    })
}

pub(crate) type Property = (String, String, bool, bool, Vec<Vec<String>>);

fn described_properties(
    attributes: &[form_model::Attribute],
    saved: &[String],
    saving: &std::collections::HashMap<String, Vec<Vec<String>>>,
    objform: bool,
) -> Vec<Property> {
    attributes
        .iter()
        .map(|a| {
            let stored =
                saved.iter().any(|n| crate::names::same(n, &a.name)) || (a.main && objform);
            let paths = saving
                .iter()
                .find(|(n, _)| crate::names::same(n, &a.name))
                .map(|(_, p)| p.clone())
                .unwrap_or_default();
            (a.name.clone(), a.id.to_string(), a.main, stored, paths)
        })
        .collect()
}

fn saving_paths(
    text: &str,
    descr: &super::descr::Descr,
) -> Result<std::collections::HashMap<String, Vec<Vec<String>>>, QueryError> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = xml_tree::parse(text) else {
        return Ok(out);
    };
    let refuse = |name: &str, field: &str, why: &str| {
        Err(QueryError::Unobserved(format!(
            "the saved data {field} of the attribute {name}: {why}"
        )))
    };
    for a in doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "Attributes")
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "Attribute")
    {
        let Some(name) = a.attribute("name") else {
            continue;
        };
        let dynamic = a.descendants().any(|n| {
            n.tag_name().name() == "Type"
                && n.descendants().any(|t| t.text() == Some("cfg:DynamicList"))
        });
        let fields: Vec<String> = a
            .children()
            .filter(|n| n.tag_name().name() == "Save")
            .flat_map(|n| n.children())
            .filter(|n| n.tag_name().name() == "Field")
            .filter_map(|n| n.text().map(|t| t.trim().to_string()))
            .collect();
        if dynamic || fields.is_empty() {
            continue;
        }
        let types: Vec<&str> = a
            .children()
            .filter(|n| n.tag_name().name() == "Type")
            .flat_map(|t| t.children().filter(|n| n.tag_name().name() == "Type"))
            .filter_map(|t| t.text().map(str::trim))
            .collect();
        let mut paths: Vec<Vec<String>> = Vec::new();
        for field in &fields {
            if let Some(step) = value_field_step(&types, name, field) {
                paths.push(vec![step.to_string()]);
                continue;
            }
            if let Some(step) = crate::data_settings::unresolved_step(field) {
                paths.push(vec![step.to_string()]);
                continue;
            }
            let steps = super::elements::steps_fields(descr, field).filter(|_| {
                !field
                    .split('.')
                    .any(|s| super::elements::step_and_item(s).1.is_some())
            });
            let Some(steps) = steps else {
                return refuse(name, field, "a step not described");
            };
            let Some((head, rest)) = steps.split_first() else {
                return refuse(name, field, "an empty path");
            };
            if !head
                .name
                .as_deref()
                .is_some_and(|n| crate::names::same(n, name))
            {
                return refuse(name, field, "not a field of its attribute");
            }
            if rest.len() > 1 {
                return refuse(name, field, "more than one step");
            }
            if rest.iter().any(|f| !f.id.starts_with("0:")) {
                return refuse(name, field, "a step not of an attribute of the object");
            }
            paths.push(rest.iter().map(|f| f.id.clone()).collect());
        }
        paths.sort_by(|x, y| saving_path_order(x, y));
        paths.dedup();
        out.insert(name.to_string(), paths);
    }
    Ok(out)
}

fn value_field_step(types: &[&str], name: &str, field: &str) -> Option<&'static str> {
    let (head, rest) = field.split_once('.')?;
    if !crate::names::same(head, name) {
        return None;
    }
    let props: &[(&str, &str, &str)] = match types {
        ["v8:StandardPeriod"] => &[
            ("Variant", "Вариант", "0"),
            ("StartDate", "ДатаНачала", "1"),
            ("EndDate", "ДатаОкончания", "2"),
        ],
        ["v8:StandardBeginningDate"] => &[("Variant", "Вариант", "0"), ("Date", "Дата", "1")],
        _ => return None,
    };
    props
        .iter()
        .find(|(en, ru, _)| crate::names::same(rest, en) || crate::names::same(rest, ru))
        .map(|(_, _, id)| *id)
}

fn saving_path_order(x: &[String], y: &[String]) -> std::cmp::Ordering {
    let step = |s: &str| -> (i64, Option<String>) {
        match s.split_once(':') {
            Some((k, u)) => (k.parse().unwrap_or(0), Some(u.to_ascii_lowercase())),
            None => (s.parse().unwrap_or(0), None),
        }
    };
    x.len().cmp(&y.len()).then_with(|| {
        x.iter()
            .zip(y)
            .map(|(a, b)| step(a).cmp(&step(b)))
            .find(|o| o.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

pub(crate) fn write_properties(out: &mut String, described: &[Property], removed: &[String]) {
    for (name, id, main, stored, saving) in described {
        if removed.iter().any(|r| crate::names::same(r, name)) {
            continue;
        }
        let mut attrs = vec![("id", id.as_str())];
        if *main {
            attrs.push(("main", "true"));
        }
        if *stored {
            attrs.push(("storedData", "true"));
        }
        if saving.is_empty() {
            leaf(out, "property", &attrs, "");
            continue;
        }
        let mut inner = String::new();
        for path in saving {
            if path.is_empty() {
                inner.push_str("<lf:savingContent/>");
                continue;
            }
            inner.push_str("<lf:savingContent>");
            for step in path {
                leaf(&mut inner, "lf:id", &[], step);
            }
            inner.push_str("</lf:savingContent>");
        }
        open(out, "property", &attrs, false);
        out.push_str(&inner);
        end(out, "property");
    }
}

pub(crate) fn write_added_properties(
    out: &mut String,
    first: i64,
    added: &[crate::AddedAttribute],
) {
    for a in added {
        let id = (first + a.number).to_string();
        let mut attrs = vec![("id", id.as_str())];
        if a.stored {
            attrs.push(("storedData", "true"));
        }
        leaf(out, "property", &attrs, "");
    }
}

pub(crate) fn saved_data(text: &str) -> Vec<String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Attribute")
        .filter(|n| {
            n.children().any(|c| {
                c.tag_name().name() == "SavedData" && c.text().map(str::trim) == Some("true")
            })
        })
        .filter_map(|n| n.attribute("name").map(str::to_string))
        .collect()
}

fn is_platform_space(c: char) -> bool {
    matches!(
        u32::from(c),
        0x09..=0x0D
            | 0x1C..=0x20
            | 0x85
            | 0xA0
            | 0x1680
            | 0x180E
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
    )
}

fn trim_title(s: &str) -> &str {
    s.trim_matches(is_platform_space)
}

pub(crate) fn presentation_or_error(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    appobj::present::forget_value(ex, v);
    kept_presentation(ex, v)
}

fn kept_presentation(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    match ex.call_global("Строка", &mut [Arg::Val(v.clone())]) {
        Ok(Value::String(s)) => Ok(s.to_string_lossy()),
        Err(e) if appobj::present::stops(&e) => Err(QueryError::Code(super::exc_text(&e))),
        _ => Ok(String::new()),
    }
}

pub(crate) fn row_presentation(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    match appobj::present::hidden_in_a_list(ex, v) {
        Some(text) => Ok(text.to_string_lossy()),
        None => kept_presentation(ex, v),
    }
}

pub(crate) fn presentation(ex: &mut Execution, v: &Value) -> String {
    appobj::present::forget_value(ex, v);
    match ex.call_global("Строка", &mut [Arg::Val(v.clone())]) {
        Ok(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

pub(crate) fn object_presentation(o: &MdObject) -> String {
    let ru = |v: Option<&md_model::Value>| match v {
        Some(md_model::Value::LStr(l)) => {
            l.0.iter()
                .find(|(lang, _)| lang == "ru")
                .map(|(_, s)| s.clone())
        }
        _ => None,
    };
    ru(o.prop("ObjectPresentation"))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            o.synonym
                .0
                .iter()
                .find(|(l, _)| l == "ru")
                .map(|(_, s)| s.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| o.name.clone())
}

fn ru_prop(o: &MdObject, name: &str) -> Option<String> {
    match o.prop(name) {
        Some(md_model::Value::LStr(l)) => {
            l.0.iter()
                .find(|(lang, s)| lang == "ru" && !s.is_empty())
                .map(|(_, s)| s.clone())
        }
        _ => None,
    }
}

pub(crate) fn record_presentation_of(o: &MdObject) -> String {
    record_presentation(o)
}

fn record_presentation(o: &MdObject) -> String {
    ru_prop(o, "ExtendedRecordPresentation")
        .or_else(|| ru_prop(o, "RecordPresentation"))
        .unwrap_or_else(|| object_presentation(o))
}

pub(crate) fn extended_object_presentation(o: &MdObject) -> String {
    let own = match o.kind {
        MdKind::Report | MdKind::DataProcessor => ru_prop(o, "ExtendedPresentation"),
        _ => None,
    };
    own.or_else(|| ru_prop(o, "ExtendedObjectPresentation"))
        .unwrap_or_else(|| object_presentation(o))
}

pub(crate) fn folder_presentation(o: &MdObject) -> String {
    ru_prop(o, "ListPresentation")
        .or_else(|| {
            o.synonym
                .0
                .iter()
                .find(|(lang, s)| lang == "ru" && !s.is_empty())
                .map(|(_, s)| s.clone())
        })
        .unwrap_or_else(|| o.name.clone())
}

pub(crate) fn is_folder(ex: &mut Execution, data: &Value) -> bool {
    matches!(ex.get_member(data, "ЭтоГруппа"), Ok(Value::Bool(true)))
}

pub(super) fn extended_list_presentation(o: &MdObject) -> String {
    ru_prop(o, "ExtendedListPresentation").unwrap_or_else(|| list_presentation(o))
}

fn form_synonym(o: &MdObject, id: brace::Guid) -> Option<String> {
    let ru = |l: &md_model::LocalString| {
        l.0.iter()
            .find(|(lang, s)| lang == "ru" && !s.is_empty())
            .map(|(_, s)| s.clone())
    };
    if o.kind == MdKind::CommonForm {
        return ru(&o.synonym);
    }
    let f = o.forms.iter().find(|f| f.id == id)?;
    f.props
        .iter()
        .find(|p| p.name == "Synonym")
        .and_then(|p| match &p.value {
            md_model::Value::LStr(l) => ru(l),
            _ => None,
        })
}

static LISTS_WITHOUT_ROWS: std::sync::Mutex<Vec<(String, String, String)>> =
    std::sync::Mutex::new(Vec::new());

pub(crate) fn note_list_without_rows(form: &str, table: &str, why: &str) {
    if let Ok(mut l) = LISTS_WITHOUT_ROWS.lock() {
        l.retain(|(f, t, _)| !(f == form && t == table));
        l.push((form.to_string(), table.to_string(), why.to_string()));
    }
}

fn list_not_supported(form: &str, table: &str, why: &str) {
    eprintln!(
        "yellowcode: {form}: the dynamic list {table} is opened without its rows or groups, not supported: {why}"
    );
    note_list_without_rows(form, table, why);
}

fn first_portion<T>(
    portion: Result<T, QueryError>,
    part: &mut String,
    table: i32,
    form: &str,
    name: &str,
) -> Result<Option<T>, QueryError> {
    match portion {
        Ok(v) => Ok(Some(v)),
        Err(QueryError::Rows(why)) => {
            eprintln!(
                "yellowcode: {form}: the first portion of the dynamic list {name} is empty, its query failed: {why}"
            );
            note_list_without_rows(form, name, &why);
            part.clear();
            super::dlist::write_dsfd_not_shown(part, table);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

pub(crate) struct ListFields {
    pub(crate) used: Vec<super::dlist::ListField>,
    pub(crate) hidden: Vec<u32>,
    pub(crate) cond: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn list_fields(
    cfg: &Configuration,
    mt: &super::dlist::MainTable,
    attr: &super::dlist::ListAttr,
    items: &[form_model::Item],
    form_text: &str,
    form_id: brace::Guid,
    name: &str,
    own: bool,
    rights: &super::rights::FormRights,
    known: Option<&[(String, u32)]>,
) -> Result<ListFields, QueryError> {
    let stored = match known {
        Some(k) => Some(k.to_vec()),
        None => super::descr::stored_field_map(cfg, form_id, name)?,
    };
    let used = super::dlist::used_fields_with_rights(
        mt,
        items,
        name,
        &attr.use_always,
        own,
        stored.as_deref(),
        rights,
    )?;
    let shown = super::dlist::row_fields_with_rights(
        mt,
        items,
        name,
        &attr.use_always,
        own,
        stored.as_deref(),
        rights,
    )
    .unwrap_or_else(|_| used.clone());
    let closed = rights.closed_in(name);
    let open = |f: &super::dlist::ListField| !mt.closes(&closed, f.en, &f.ru);
    let used: Vec<_> = used.into_iter().filter(open).collect();
    let shown: Vec<_> = shown.into_iter().filter(open).collect();
    let cond = if attr.table_own {
        let mut compared = super::dlist::form_appearance_fields(form_text, name);
        compared.retain(|c| !mt.closes(&closed, Some(c.as_str()), c));
        compared
    } else {
        Vec::new()
    };
    let compared =
        |f: &super::dlist::ListField| cond.iter().any(|c| *c == f.ru || f.en == Some(c.as_str()));
    let used: Vec<super::dlist::ListField> = used
        .into_iter()
        .map(|f| {
            if compared(&f) && !shown.iter().any(|s| s.id == f.id) {
                super::dlist::ListField { always: true, ..f }
            } else {
                f
            }
        })
        .collect();
    let hidden: Vec<u32> = used
        .iter()
        .filter(|f| !shown.iter().any(|s| s.id == f.id))
        .filter(|f| !(f.always && compared(f)))
        .map(|f| f.id)
        .collect();
    Ok(ListFields { used, hidden, cond })
}

pub fn list_without_rows(form: &str, table: &str) -> Option<String> {
    LISTS_WITHOUT_ROWS
        .lock()
        .ok()?
        .iter()
        .find(|(f, t, _)| f == form && t == table)
        .map(|(_, _, w)| w.clone())
}

fn item_name(items: &[form_model::Item], id: i32) -> Option<String> {
    for it in items {
        if it.id == id {
            return Some(it.name.clone());
        }
        if let Some(n) = item_name(&it.children, id) {
            return Some(n);
        }
    }
    None
}

const QUERY_ROOT: &str = "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">";

pub(crate) fn query_forms_request(body: &[u8]) -> Result<Vec<Vec<u8>>, QueryError> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let root = doc.root_element();
    let ids: Vec<&str> = root
        .children()
        .filter(|n| n.tag_name().name() == "id")
        .map(|n| n.text().unwrap_or(""))
        .collect();
    let prms: Vec<roxmltree::Node> = root
        .children()
        .filter(|n| n.tag_name().name() == "prms")
        .collect();
    if ids.is_empty() || ids.len() != prms.len() {
        return Err(QueryError::Request(format!(
            "queryForms with {} forms and {} parameter lists",
            ids.len(),
            prms.len()
        )));
    }
    let start = root
        .first_child()
        .map_or(root.range().end, |c| c.range().start);
    let head = text.get(root.range().start..start).unwrap_or_default();
    if !head.ends_with('>') || head.ends_with("/>") {
        return Err(QueryError::Request("queryForms without forms".into()));
    }
    Ok(ids
        .iter()
        .zip(&prms)
        .map(|(id, prms)| {
            let mut b = String::from(head);
            b.push_str("<id>");
            escape(id, &mut b);
            b.push_str("</id>");
            b.push_str(&text[prms.range()]);
            b.push_str("</request>");
            b.into_bytes()
        })
        .collect())
}

pub(crate) fn query_forms_answer(answers: &[String]) -> Result<String, QueryError> {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for a in answers {
        let inner = a
            .strip_prefix(super::xml::PROLOG)
            .and_then(|a| a.strip_prefix(QUERY_ROOT))
            .and_then(|a| a.strip_suffix("</response>"))
            .ok_or_else(|| QueryError::Unobserved("an answer of query of another shape".into()))?;
        out.push_str(
            "<param xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">",
        );
        out.push_str(&deeper_prefixes(inner));
        out.push_str("</param>");
    }
    out.push_str("</response>");
    Ok(out)
}

fn deeper_prefixes(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    let mut declared: Vec<String> = Vec::new();
    while let Some(lt) = rest.find('<') {
        let (body, tail) = rest.split_at(lt);
        out.push_str(&shift_text(body, &declared));
        let gt = tail.find('>').map_or(tail.len(), |g| g + 1);
        let (tag, after) = tail.split_at(gt);
        declared = if tag.starts_with("</") || tag.starts_with("<?") || tag.starts_with("<!") {
            Vec::new()
        } else {
            declarations(tag)
        };
        out.push_str(&shift_markup(tag));
        rest = after;
    }
    out.push_str(&shift_text(rest, &declared));
    out
}

fn declarations(tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = tag;
    while let Some(i) = rest.find("xmlns:") {
        let name = &rest[i + 6..];
        let end = name.find('=').unwrap_or(name.len());
        if depth_prefix(&name[..end]).is_some() {
            out.push(name[..end].to_string());
        }
        rest = &name[end..];
    }
    out
}

fn depth_prefix(p: &str) -> Option<(u32, &str)> {
    let r = p.strip_prefix('d')?;
    let (n, k) = r.split_once('p')?;
    if n.is_empty()
        || k.is_empty()
        || !n.bytes().all(|c| c.is_ascii_digit())
        || !k.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some((n.parse().ok()?, k))
}

fn shift_markup(tag: &str) -> String {
    let b = tag.as_bytes();
    let mut out = String::with_capacity(tag.len() + 4);
    let mut last = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'd' && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
            let end = tag[i..]
                .find(|c: char| !(c.is_ascii_alphanumeric()))
                .map_or(tag.len(), |e| i + e);
            if end < b.len()
                && (b[end] == b':' || b[end] == b'=')
                && let Some((n, k)) = depth_prefix(&tag[i..end])
            {
                out.push_str(&tag[last..i]);
                out.push_str(&format!("d{}p{k}", n + 1));
                last = end;
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&tag[last..]);
    out
}

fn shift_text(text: &str, declared: &[String]) -> String {
    match text.split_once(':') {
        Some((p, local)) if declared.iter().any(|d| d == p) && !local.contains(['<', ' ']) => {
            match depth_prefix(p) {
                Some((n, k)) => format!("d{}p{k}:{local}", n + 1),
                None => text.to_string(),
            }
        }
        _ => text.to_string(),
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the session an opening reads"
)]
pub(crate) fn query(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &super::host::Tokens,
    element_settings: &[super::host::ElementSetting],
    stored: &mut dyn FnMut(&str, &str) -> Option<super::customize::Customization>,
    pictures: &std::collections::BTreeMap<String, String>,
    pooled: &mut dyn FnMut(brace::Guid, &str) -> bool,
    choice: Option<&super::form_choice::Choice>,
) -> Result<(String, Opened), QueryError> {
    let role = choice.and_then(|c| c.role.as_ref());
    let ext_active = super::extmd::active_ext();
    let cfg: &Configuration = ext_active
        .as_deref()
        .map(|e| e.overlay_cfg.as_ref())
        .unwrap_or(&app.model().config);
    let req = read_request(cfg, body)?;
    let mut pooled_lists: std::collections::HashMap<String, bool> =
        std::collections::HashMap::new();
    if super::sysform_home::is_home_key(&req.key) {
        return super::sysform_home::open(app, ex, home_choice(&req)?, seq, tokens);
    }
    if super::sysform_dcs_dialogs::is_dcs_dialog_key(&req.key) {
        return super::sysform_dcs_dialogs::open(app, ex, &req.key, body, seq, tokens);
    }
    if super::sysform_spreadsheet85::is_spreadsheet85_key(&req.key) {
        return super::sysform_spreadsheet85::open_spreadsheet85(app, ex, seq, tokens);
    }
    if super::session::window_interface(cfg) != "Такси" && platform_key(cfg, &req.key) {
        return Err(QueryError::Unobserved(format!(
            "the platform form {} in the interface 8.5",
            req.key
        )));
    }
    if super::sysform::is_spreadsheet_key(&req.key) {
        return super::sysform::open_spreadsheet(app, ex, seq, tokens);
    }
    if super::sysform_help::is_help_key(&req.key) {
        if !req.params.is_empty() {
            return Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )));
        }
        return super::sysform_help::open(app, ex, seq, tokens);
    }
    if super::sysform_period::is_period_key(&req.key) {
        if !req.params.is_empty() {
            return Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )));
        }
        return super::sysform_period::open(app, ex, seq, tokens, &req.key);
    }
    if super::sysform_find::is_find_key(&req.key) {
        if !req.params.is_empty() {
            return Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )));
        }
        return super::sysform_find::open(app, ex, seq, tokens);
    }
    if super::sysform_storage::is_storage_key(cfg, &req.key) {
        let params = storage_params(&req.params);
        super::sysform_storage::check(cfg, &req.key, &params)?;
        let object = params
            .iter()
            .find(|p| matches!(p.name, "КлючОбъекта" | "ObjectKey"))
            .map(|p| p.text.to_string())
            .unwrap_or_default();
        let current = params
            .iter()
            .find(|p| matches!(p.name, "КлючТекущихНастроек" | "CurrentSettingsKey") && !p.nil)
            .map(|p| p.text);
        return super::sysform_storage::open(app, ex, &req.key, &object, current, seq, tokens);
    }
    if super::sysform_output::is_output_key(&req.key) {
        if !req.params.is_empty() {
            return Err(QueryError::Unobserved(format!(
                "the parameters of the form {}",
                req.key
            )));
        }
        return super::sysform_output::open(app, ex, seq, tokens);
    }
    if super::sysform_lock::is_blocking_key(&req.key) {
        return super::sysform_lock::open_blocking(cfg, app, ex, body, seq, tokens);
    }
    if super::sysform_lock::is_changed_key(&req.key) {
        return super::sysform_lock::open_changed(cfg, app, ex, seq, tokens);
    }
    if super::sysform_url::is_url_key(&req.key) {
        return super::sysform_url::open(app, ex, body, seq, tokens);
    }
    if super::sysform_scale::is_scale_key(&req.key) {
        return super::sysform_scale::open(app, ex, seq, tokens);
    }
    if super::sysform_header::is_notifications_key(&req.key) {
        return super::sysform_header::open_notifications(app, ex, body, seq, tokens);
    }
    if super::sysform_header::is_history_key(&req.key) {
        return super::sysform_header::open_history(app, ex, seq, tokens);
    }
    if super::sysform_favorites::is_favorites_key(&req.key) {
        return super::sysform_favorites::open_favorites(app, ex, seq, tokens);
    }
    if super::sysform_favorites::is_add_list_key(&req.key) {
        return super::sysform_favorites::open_add_list(app, ex, body, seq, tokens);
    }
    if super::sysform_allfunc::is_all_functions_key(&req.key) {
        return super::sysform_allfunc::open(app, ex, seq, tokens);
    }
    if super::sysform_history::is_history_key(&req.key) {
        history_object(cfg, &req.key)?;
        let data = req
            .params
            .iter()
            .find(|(n, _)| n == "Данные")
            .map(|(_, p)| param(ex, p))
            .transpose()?
            .ok_or_else(|| {
                QueryError::Unobserved("the history of the data without Данные".into())
            })?;
        return super::sysform_history::open(app, ex, body, &req.key, &data, seq, tokens);
    }
    if super::sysform_history_filter::is_filter_key(&req.key) {
        return super::sysform_history_filter::open_filter(cfg, app, ex, body, seq, tokens);
    }
    if super::sysform_history_filter::is_users_key(&req.key) {
        return super::sysform_history_filter::open_users(cfg, app, ex, body, seq, tokens);
    }
    let t = target(cfg, &req.key)?;
    if t.common() && !t.storage() && !has_md_right(app, ex, t.object, "View") {
        return Err(QueryError::Raised(no_view_right()));
    }
    let (en, ru) = match t.kind {
        Some(k) => kind_words(k),
        None if t.object.kind == MdKind::FilterCriterion => ("FilterCriterion", CRITERION_WORD),
        None if t.storage() => ("SettingsStorage", "ХранилищеНастроек"),
        None => ("CommonForm", "ОбщаяФорма"),
    };
    let form_uuid = t.form_id.to_string();
    let form_id = match t.generated {
        Some(g) => format!("urn:form:md:{}:{}", g.md(), t.object.id),
        None if let Some(o) = t.owner.filter(|o| o.by_config) => {
            format!("urn:form:md:{}:{}", o.md(), o.object.id)
        }
        None if t.common() && !t.storage() && req.key.starts_with("urn:form:md:7:") => {
            format!("urn:form:md:7:{form_uuid}")
        }
        None => format!("urn:form:md:0:{form_uuid}"),
    };
    let owner_names = t.owner.map(|o| {
        let (en_o, ru_o) = kind_words(o.kind);
        (
            format!("{en_o}.{}.{}", o.object.name, o.role_en()),
            format!("{ru_o}.{}.{}", o.object.name, o.role),
            format!("{en_o}.{}", o.object.name),
            format!("{ru_o}.{}", o.object.name),
        )
    });
    let (full_en, full_ru) = if let (Some(o), Some((en_r, ru_r, _, _))) = (t.owner, &owner_names)
        && o.by_config
    {
        (en_r.clone(), ru_r.clone())
    } else if let Some(g) = t.generated {
        let (en_w, ru_w) = g.words();
        (
            format!("{en}.{}.{en_w}", t.object.name),
            format!("{ru}.{}.{ru_w}", t.object.name),
        )
    } else if t.common() && !t.storage() {
        (
            format!("CommonForm.{}", t.form_name),
            format!("ОбщаяФорма.{}", t.form_name),
        )
    } else {
        (
            format!("{en}.{}.Form.{}", t.object.name, t.form_name),
            format!("{ru}.{}.Форма.{}", t.object.name, t.form_name),
        )
    };
    let mut spec = match (t.generated, t.owner) {
        (Some(_), _) => {
            let text = form_xml_text(cfg, t.form_id).ok_or_else(|| {
                QueryError::Unobserved(format!("the generated form of {}", req.key))
            })?;
            FormSpec::from_text(app, &full_ru, &text)
        }
        (None, Some(o)) => {
            let text = form_xml_text(cfg, t.form_id).ok_or_else(|| {
                QueryError::Unobserved(format!("the description of the form of {}", req.key))
            })?;
            FormSpec::for_owner(app, &full_ru, t.object, &owner_text(&text, o)?)
        }
        (None, None) => FormSpec::of(app, &full_ru),
    }
    .map_err(|e| QueryError::Unobserved(e.to_string()))?;
    let mut params = OpenParams::default();
    let report_settings = matches!(
        t.generated,
        Some(super::generated::GenKind::ReportSettings | super::generated::GenKind::ReportVariant)
    );
    let role_form = !report_settings && report_role(&t).is_some_and(|w| w != "Форма");
    let report_opening = if report_settings || role_form {
        Some(super::sysform_report::opening_of(body, role_form)?)
    } else {
        None
    };
    for (name, p) in &req.params {
        if report_settings && super::sysform_report::PARAMS.contains(&name.as_str())
            || role_form && name == "ИсточникДоступныхНастроек"
        {
            continue;
        }
        let v = param(ex, p)?;
        if name == "Ключ" {
            params.key = Some(v);
        } else {
            params.params.push((name.clone(), v));
        }
    }
    for (name, v) in choice.map(|c| c.values.as_slice()).unwrap_or_default() {
        params.params.push((name.clone(), v.clone()));
    }
    let objform = object_form(&spec, t.kind);
    if objform
        && params
            .key
            .as_ref()
            .and_then(appobj::values::refs::as_ref)
            .is_some_and(|r| r.id.is_nil())
    {
        params.key = None;
    }
    if objform
        && let Some(r) = params.key.as_ref().and_then(appobj::values::refs::as_ref)
        && let of = app.model().obj(r.obj)
        && (Some(of.kind) != t.kind || of.name != t.object.name)
    {
        if !matches!(
            t.kind,
            Some(ObjKind::Catalog | ObjKind::Document | ObjKind::ChartOfCharacteristicTypes)
        ) {
            return Err(QueryError::Unobserved(format!(
                "the key of a form of {}",
                req.key
            )));
        }
        params.key = None;
    }
    let record_form = spec.desc.attributes.iter().any(|a| {
        a.main
            && matches!(a.ty.kind(), form_model::TypeKind::Other(t) if t.starts_with("cfg:InformationRegisterRecordManager."))
    });
    if !objform
        && !record_form
        && let Some(v) = params.key.take()
    {
        let of_processor = |a: &&form_model::Attribute| matches!(a.ty.types.as_slice(), [t] if t.starts_with("cfg:DataProcessorObject."));
        if !(spec.desc.attributes.iter())
            .filter(|a| a.main)
            .all(|a| of_processor(&a))
        {
            return Err(QueryError::Unobserved(format!(
                "the key of a form of {}",
                req.key
            )));
        }
        params.params.push(("Ключ".to_string(), v));
    }
    let key = params.key.clone();
    let fid = uuid_of(format!("fid:{form_id}:{seq}").as_bytes());
    let purpose: Option<String> = req.params.iter().find_map(|(n, p)| match p {
        Param::Text { text, .. }
            if (n == "КлючНазначенияИспользования" || n == "PurposeUseKey") && !text.is_empty() =>
        {
            Some(text.clone())
        }
        _ => None,
    });
    let generate_on_open = req.params.iter().any(|(n, p)| {
        (n == "СформироватьПриОткрытии" || n == "GenerateOnOpen")
            && matches!(p, Param::Text { text, .. } if text == "true")
    });
    let mut fixed_filter = false;
    params.uuid = Some(fid.clone());
    let main_text = super::descr::form_xml_text(cfg, t.form_id).unwrap_or_default();
    let viewed = match main_attribute_object(cfg, &spec.desc.attributes, &main_text) {
        Some(o) => Some(o),
        None if t.generated.is_some() => Some(t.object),
        None => None,
    };
    if let Some(o) = viewed {
        let processor = matches!(o.kind, MdKind::DataProcessor | MdKind::Report);
        if !has_md_right(app, ex, o, "View") || processor && !has_md_right(app, ex, o, "Use") {
            return Err(QueryError::Raised(no_view_right()));
        }
        let is_new_key = match &key {
            None | Some(Value::Undefined) => true,
            Some(k) => appobj::values::refs::as_ref(k).is_some_and(|r| r.is_empty()),
        };
        if is_new_key && objform && !has_md_right(app, ex, o, "InteractiveInsert") {
            return Err(QueryError::Raised(no_new_right()));
        }
        if is_new_key && record_form && !has_md_right(app, ex, o, "Edit") {
            return Err(QueryError::Raised(no_view_right()));
        }
        let existing = !is_new_key && (objform || record_form);
        params.read_only = existing && !has_md_right(app, ex, o, "Edit");
        params.posted_read_only = existing
            && o.kind == MdKind::Document
            && !has_md_right(app, ex, o, "InteractiveChangeOfPosted");
    }
    let described_id = common_of_role(cfg, &form_id).unwrap_or_else(|| form_id.clone());
    let mut rights = super::rights::compute(app, ex, &described_id);
    super::descr::drop_denied_command_buttons(&mut spec.desc, &rights.denied_cmd_buttons);
    if role_form {
        let refused = |why: String| {
            QueryError::Unobserved(format!(
                "the {} of a report as described: {why}",
                report_role(&t).unwrap_or_default()
            ))
        };
        let (elements, _) =
            opening_layout_in(cfg, ex, &described_id, pictures, &rights).map_err(|e| match e {
                QueryError::Unobserved(why) => refused(why),
                e => e,
            })?;
        if let Some(table) = super::hippo::composer_table_without_columns(&elements) {
            return Err(refused(format!("the columns of the table {table}")));
        }
        if let Some(table) = super::elements::filled_user_settings(cfg, &described_id).first() {
            return Err(refused(format!("the actions of the table {table}")));
        }
    }
    if let Ok(elements) = super::elements::elements_with(cfg, &described_id, &Vec::new(), &rights) {
        super::auto_graft::graft(&mut spec.desc, &elements);
        for name in super::auto_graft::with_menu(&spec.desc) {
            spec.item_extras.entry(name).or_default().menu_filled = true;
        }
    }
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(super::call::raised_in(&form_id, t.source, &e)),
    };
    if let Some(form_xml) = form_xml_text(cfg, t.form_id) {
        super::list_told::opened(
            app,
            ex,
            cfg,
            &spec.desc.items,
            &form,
            (&spec.name, &form_id, t.form_id),
            (&form_xml, t.generated.is_some()),
        )?;
    }
    let key_of = |name: &str| -> Result<String, QueryError> {
        match form.form.property(name) {
            Some(Value::String(s)) => Ok(s.to_string_lossy()),
            None => Ok(String::new()),
            Some(_) => Err(QueryError::Unobserved(format!(
                "{name} of the form set by the code to a value other than a string"
            ))),
        }
    };
    let code_purpose = key_of(crate::form::PURPOSE_KEY)?;
    let window_key = key_of(crate::form::WINDOW_KEY)?;
    let purpose_changed = code_purpose != purpose.clone().unwrap_or_default();
    if purpose_changed
        && element_settings
            .iter()
            .any(|s| s.form_id.eq_ignore_ascii_case(&form_id))
    {
        return Err(QueryError::Unobserved(
            "the saved settings of a form whose purpose key the code changed".into(),
        ));
    }
    let fop = super::fo::fop_of(cfg, ex, &form.form.fo_params());
    let mut descr = descr_of(cfg, &described_id).map_err(|e| match e {
        DescrError::UnknownForm => QueryError::Request(format!("no form {}", req.key)),
        DescrError::Unobserved(w) => QueryError::Unobserved(w),
    })?;
    super::rights::close_by_ids(app, ex, &descr, &mut rights);
    descr.modes = rights.field_imode.clone();
    let code_columns = add_changed_columns(&mut descr, cfg, ex, &form)?;
    let version = match &key {
        Some(k) if objform && !matches!(k, Value::Undefined) => ex
            .call_method(k, "ПолучитьОбъект", &mut [], true)
            .and_then(|o| ex.get_member(&o, "ВерсияДанных"))
            .ok()
            .and_then(|v| match v {
                Value::String(t) => Some(t.to_string_lossy()),
                _ => None,
            }),
        _ => None,
    };
    let custom = stored(&form_id, &settings_key(&spec.name, &form.form));
    let chars = match &custom {
        Some(c) if !c.added.is_empty() => {
            added_columns(ex, cfg, c, &descr, &spec, t.form_id, t.generated.is_some())
        }
        _ => Vec::new(),
    };
    let list_chars = |name: &str| -> Vec<super::dlist::CharColumn> {
        chars.iter().filter(|c| c.attr == name).cloned().collect()
    };
    let conf = tokens.confver.as_str();
    let formver = token(t.source);
    let mut out = String::new();
    out.push_str(super::xml::PROLOG);
    out.push_str(QUERY_ROOT);
    el(&mut out, "id", &form_id);
    let variants = super::sysform_storage::variants_form(cfg, &req.key);
    if variants.is_some() {
        el(&mut out, "altId", &req.key);
    }
    if let Some(o) = t.owner.filter(|o| !o.by_config) {
        el(
            &mut out,
            "altId",
            &format!("urn:form:md:{}:{}", o.md(), o.object.id),
        );
    }
    if t.default.is_some() && t.generated.is_none() {
        let k = if t.default == Some("ФормаВыбора") {
            5
        } else if t.default == Some("ФормаСписка") {
            4
        } else {
            t.default
                .and_then(super::form_choice::role_number)
                .unwrap_or(8)
        };
        el(
            &mut out,
            "altId",
            &format!("urn:form:md:{k}:{}", t.object.id),
        );
    }
    let role = role.filter(|_| t.default.is_none() || t.generated.is_some());
    if let Some(r) = role {
        el(&mut out, "altId", &r.id);
    }
    el(&mut out, "fid", &fid);
    super::fo::write_fop(&mut out, &fop);
    if !code_purpose.is_empty() {
        el(&mut out, "puKey", &code_purpose);
    }
    el(&mut out, "fover", &tokens.fover);
    el(&mut out, "assemblyVersion", conf);
    if t.generated.is_none() {
        el(&mut out, "formver", &formver);
    }
    el(&mut out, "name", &full_en);
    el(&mut out, "name", &full_ru);
    let repeat_alt_names = super::session::compat_code(cfg) > 80311;
    if let Some(word) = t.default.filter(|_| t.generated.is_none()) {
        let (_, en_w, _) = default_prop(word).unwrap_or(("", "Form", "Форма"));
        let times = if repeat_alt_names { 2 } else { 1 };
        let of_items = word == "ФормаГруппы"
            && t.object
                .forms
                .iter()
                .find(|f| f.id == t.form_id)
                .is_some_and(|f| {
                    own_default(cfg, ru, &t.object.name, "DefaultObjectForm", &f.name)
                });
        for k in 0..times {
            let (en_w, word) = if of_items && k == 0 {
                ("ObjectForm", "ФормаОбъекта")
            } else {
                (en_w, word)
            };
            el(&mut out, "name", &format!("{en}.{}.{en_w}", t.object.name));
            el(&mut out, "name", &format!("{ru}.{}.{word}", t.object.name));
        }
    } else if t.generated.is_none()
        && t.object.kind == MdKind::DocumentJournal
        && t.object
            .forms
            .iter()
            .find(|f| f.id == t.form_id)
            .is_some_and(|f| own_default(cfg, ru, &t.object.name, "DefaultForm", &f.name))
    {
        el(
            &mut out,
            "name",
            &format!("{en}.{}.ListForm", t.object.name),
        );
        el(
            &mut out,
            "name",
            &format!("{ru}.{}.ФормаСписка", t.object.name),
        );
    } else if t.generated.is_none()
        && t.default.is_none()
        && t.owner.is_none()
        && let Some((en_w, ru_w)) = only_role(cfg, ru, &t)
    {
        el(&mut out, "name", &format!("{en}.{}.{en_w}", t.object.name));
        el(&mut out, "name", &format!("{ru}.{}.{ru_w}", t.object.name));
    }
    if let Some(r) = role
        && repeat_alt_names
    {
        for n in &r.names {
            el(&mut out, "name", n);
        }
    }
    if let Some((en_w, ru_w)) = t.storage_role() {
        el(&mut out, "name", &format!("{en}.{}.{en_w}", t.object.name));
        el(&mut out, "name", &format!("{ru}.{}.{ru_w}", t.object.name));
    }
    if repeat_alt_names && let Some((_, Some([en_n, ru_n]))) = variants {
        el(&mut out, "name", en_n);
        el(&mut out, "name", ru_n);
    }
    if t.report_main() {
        el(&mut out, "name", &format!("{en}.{}.Form", t.object.name));
        el(&mut out, "name", &format!("{ru}.{}.Форма", t.object.name));
    }
    if let (Some(o), Some((en_r, ru_r, en_n, ru_n))) = (t.owner, &owner_names) {
        if !o.by_config && repeat_alt_names {
            el(&mut out, "name", en_r);
            el(&mut out, "name", ru_r);
        }
        el(&mut out, "objname", en_n);
        el(&mut out, "objname", ru_n);
    } else if t.common() && !t.storage() {
        out.push_str("<objname/><objname/>");
    } else {
        el(&mut out, "objname", &format!("{en}.{}", t.object.name));
        el(&mut out, "objname", &format!("{ru}.{}", t.object.name));
    }
    if t.generated == Some(super::generated::GenKind::ReportVariant) {
        out.push_str("<moduleIds>");
        el(
            &mut out,
            "contextModuleId",
            &super::sysform_report::variant_module_id(3),
        );
        el(
            &mut out,
            "woContextModuleId",
            &super::sysform_report::variant_module_id(4),
        );
        out.push_str(
            "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"ПриСозданииНаСервере\" params=\"2\"/></srvMtd></methods></moduleIds>",
        );
    }
    if t.generated.is_none() {
        out.push_str("<moduleIds>");
        el(&mut out, "moduleName", &format!("{full_ru}.Форма"));
        el(
            &mut out,
            "contextModuleId",
            &form_module_id(&form_uuid, t.source, "3"),
        );
        el(
            &mut out,
            "woContextModuleId",
            &form_module_id(&form_uuid, t.source, "4"),
        );
        el(&mut out, "securityInfo", SECURITY_INFO);
        el(&mut out, "assemblyVersion", conf);
        let (ctx, woc) = server_methods(&spec);
        write_methods(&mut out, &ctx, &woc);
        out.push_str("</moduleIds>");
        if let Some(layers) = super::adopted::layers(cfg, t.form_id) {
            for (layer, compiled) in layers.iter().zip(spec.ext_modules().iter()) {
                let given = super::adopted::client_source(cfg, layer.ext_form_id);
                let given = given.as_deref().unwrap_or(&layer.source);
                out.push_str("<moduleIds>");
                el(
                    &mut out,
                    "moduleName",
                    &format!("{} {full_ru}.Форма", layer.ext_name),
                );
                el(
                    &mut out,
                    "contextModuleId",
                    &super::adopted::ext_form_module_id(
                        layer.ext_form_id,
                        given,
                        "3",
                        &layer.encoded_ext_name,
                    ),
                );
                el(
                    &mut out,
                    "woContextModuleId",
                    &super::adopted::ext_form_module_id(
                        layer.ext_form_id,
                        given,
                        "4",
                        &layer.encoded_ext_name,
                    ),
                );
                el(&mut out, "securityInfo", &layer.security_info);
                el(&mut out, "assemblyVersion", conf);
                let (ectx, ewoc) = module_server_methods(compiled);
                write_methods(&mut out, &ectx, &ewoc);
                out.push_str("</moduleIds>");
            }
        }
        let hidden = super::fo::hidden(cfg, ex, &described_id, &form.form.fo_params());
        out.push_str(&super::characteristic::with_tri(
            &super::fo::form_tri(
                cfg,
                ex,
                &rights,
                &described_id,
                &hidden,
                &std::collections::BTreeMap::new(),
            ),
            &chars,
        ));
    } else {
        out.push_str(&super::characteristic::with_tri("", &chars));
    }
    let (mut elchs, form_read_only) = super::call::read_only_change(&form.form, spec.read_only);
    let mut user_generated: Option<super::dcs::Generated> = None;
    for (s, representation) in element_settings
        .iter()
        .filter(|s| s.form_id.eq_ignore_ascii_case(&form_id))
        .filter_map(|s| s.representation.as_deref().map(|r| (s, r)))
    {
        if let Some(it) = spec.desc.find(&s.element) {
            let id = it.id.to_string();
            let default_repres = it
                .props
                .representation
                .as_deref()
                .unwrap_or("HierarchicalList");
            if representation == "Tree" {
                elchs.push_str(&format!(
                    "<lf:elemcs type=\"3\" id=\"{id}\"><lf:table initTreeView=\"NoExpand\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{id}\"><lf:table repres=\"Tree\"/></lf:elemcs>"
                ));
            } else if representation != default_repres {
                elchs.push_str(&format!(
                    "<lf:elemcs type=\"3\" id=\"{id}\"><lf:table repres=\""
                ));
                escape(representation, &mut elchs);
                elchs.push_str("\"/></lf:elemcs>");
            }
        }
    }
    let main_list = (spec.desc.attributes.iter())
        .find(|a| a.main)
        .map(|a| a.name.clone())
        .and_then(|n| Some((form.form.attribute(&n)?, n)))
        .filter(|(v, _)| crate::items::is_list(v));
    let mut of_criterion = false;
    if let Some((v, n)) = main_list {
        let text = form_xml_text(cfg, t.form_id).unwrap_or_default();
        of_criterion = (super::dlist::list_attr(&text, &n).main_table)
            .is_some_and(|m| m.starts_with("FilterCriterion."));
        if !of_criterion {
            super::open_filter::apply(ex, &v, &req.params)?;
        }
    }
    if let Some(given) = req.params.iter().find_map(|(n, p)| match p {
        Param::Text { text, .. } if n == "РазрешитьВыборКорня" || n == "AllowRootChoice" => {
            Some(text.as_str())
        }
        _ => None,
    }) && let Some(table) = form_model::stdcmd::main_table(&spec.desc)
    {
        let text = form_xml_text(cfg, t.form_id).unwrap_or_default();
        let own = table_child_text(&text, &table.name, "AllowRootChoice").unwrap_or("false".into());
        if given != own {
            elchs.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"{}\"><lf:table><lf:addProps><lf:prop><lf:id>12</lf:id>\
<lf:val xsi:type=\"xs:boolean\">{given}</lf:val></lf:prop></lf:addProps></lf:table></lf:elemcs>",
                table.id
            ));
        }
    }
    let changed_lists = super::call::opening_choice_lists(ex, cfg, &form, &spec.desc.items)?;
    elchs.push_str(&changed_lists.elchs);
    let all_items: Vec<form_model::Item> = spec
        .desc
        .auto_command_bar
        .iter()
        .chain(spec.desc.items.iter())
        .cloned()
        .collect();
    let collapsed = super::call::collapse_changes(&form, &all_items);
    elchs.push_str(&collapsed);
    elchs.push_str(&super::call::row_filter_changes(
        ex,
        &form,
        &all_items,
        yellowcode_core::remote::planner::ANSWER_PREFIXES,
    )?);
    for (attr, key, set) in [
        ("purposeUseKey", &code_purpose, purpose_changed),
        ("windowOptionsKey", &window_key, !window_key.is_empty()),
    ] {
        if set {
            elchs.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"0\"><lf:main {attr}=\""
            ));
            escape(key, &mut elchs);
            elchs.push_str("\"/></lf:elemcs>");
        }
    }
    for ((name, _, _, attr), described) in
        crate::data_settings::PROPERTIES.iter().zip(spec.saving())
    {
        let now = crate::data_settings::now(&form.form, name);
        if now != described {
            elchs.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"0\"><lf:main {attr}=\"{now}\"/></lf:elemcs>"
            ));
        }
    }
    let (item_changes, title_pre) = super::call::opening_item_changes(ex, &form, &all_items)?;
    elchs.push_str(&item_changes);
    let (member_changes, member_pre) =
        super::call::opening_member_changes(&form, &all_items, &spec.desc.commands)?;
    elchs.push_str(&member_changes);
    let hyperlinks = super::call::opening_hyperlinks(&form, &all_items);
    if let Some((name, ..)) = hyperlinks.iter().find(|(_, in_table, _)| *in_table) {
        return Err(QueryError::Unobserved(format!(
            "the hyperlink of the column {name} of a table the code set"
        )));
    }
    let (picture_elchs, picture_pre) = super::call::picture_changes_laid(ex, &form, &all_items)?;
    elchs.push_str(&picture_elchs);
    let added_attributes = form.form.attribute_changes().added.clone();
    let created_base = (super::created::created_count(&form) > 0)
        .then(|| super::elements::last_id(cfg, ex, &form_id))
        .flatten();
    super::created::describe_list_columns(ex, &form, cfg, &described_id, t.form_id);
    elchs.push_str(&super::created::opening_created(
        ex,
        &form,
        &all_items,
        &descr,
        &added_attributes,
        created_base,
    )?);
    elchs.push_str(&super::call::opening_actions(&form, &all_items)?);
    if objform && t.object.kind == MdKind::ChartOfCharacteristicTypes {
        elchs.push_str(&value_type_fields(ex, &t.object.name, &spec.desc)?);
    }
    if objform {
        let choice = params
            .params
            .iter()
            .find(|(n, _)| n == "ПараметрыВыбора")
            .and_then(|(_, v)| bsl_stdlib::structure_fields(v))
            .unwrap_or_default();
        elchs.push_str(
            "<lf:elemcs type=\"3\" id=\"0\"><lf:main><lf:addProps><lf:prop><lf:id>25</lf:id>",
        );
        if choice.is_empty() {
            elchs.push_str("<lf:val xsi:type=\"v8:FixedStructure\"/>");
        } else {
            elchs.push_str("<lf:val xsi:type=\"v8:FixedStructure\">");
            for (k, v) in &choice {
                open(&mut elchs, "v8:Property", &[("name", k)], false);
                super::call::write_typed(&mut elchs, ex, cfg, "v8:Value", v, 8)?;
                elchs.push_str("</v8:Property>");
            }
            elchs.push_str("</lf:val>");
        }
        elchs.push_str("</lf:prop></lf:addProps></lf:main></lf:elemcs>");
    }
    if let Some(a) = spec.desc.attributes.iter().find(|a| a.main)
        && let Some(report) =
            a.ty.types
                .iter()
                .find_map(|t| t.strip_prefix("cfg:ReportObject."))
    {
        let value = form.form.attribute(&a.name).unwrap_or(Value::Undefined);
        if let Some(o) = &report_opening {
            super::sysform_report::apply(ex, &value, o)?;
            if t.generated == Some(super::generated::GenKind::ReportSettings) && o.user.is_some() {
                user_generated = report_user_items(cfg, app, report, &form_id, o)?;
            }
        }
        refuse_unread_filter(&req.params, "a report")?;
        if let Some((_, Param::Structure(props))) = req
            .params
            .iter()
            .find(|(n, _)| n == "Отбор" || n == "Filter")
        {
            let mut items = Vec::new();
            for (name, p) in props {
                let v = match p {
                    Param::Array(list) => match list.as_slice() {
                        [one] => param(ex, one)?,
                        _ => {
                            return Err(QueryError::Unobserved(format!(
                                "the filter {name} of a report form by an array of {} values",
                                list.len()
                            )));
                        }
                    },
                    other => param(ex, other)?,
                };
                items.push((name.clone(), v));
            }
            super::report_form::fix_filter(ex, &value, &items)?;
            fixed_filter = !items.is_empty();
        }
        let text = form_xml_text(cfg, t.form_id).unwrap_or_default();
        let last = form_prop_text(&text, "CustomSettingsFolder")
            .filter(|f| !f.is_empty() && !report_settings)
            .and_then(|_| super::elements::last_id(cfg, ex, &form_id))
            .map(|last| last + super::created::created_ids(&form));
        let from_parameter = req.params.iter().any(|(n, p)| {
            (n == "КлючПользовательскихНастроек" || n == "UserSettingsKey")
                && !matches!(p, Param::Text { ty, .. } if ty.is_empty())
        });
        let user = form
            .form
            .report_state()
            .as_ref()
            .and_then(|r| match &r.user_settings_key {
                Value::String(k) => Some(super::report_form::OpeningUserSettings {
                    key: k.to_string_lossy(),
                    presentation: r.user_settings_presentation.clone(),
                    from_parameter,
                }),
                _ => None,
            });
        let (report_elchs, quick_state) = super::report_form::opening_elchs(
            ex,
            app,
            cfg,
            &spec.desc,
            &text,
            (a, &value),
            report,
            last,
            purpose.as_deref(),
            form.form
                .report_state()
                .as_ref()
                .and_then(|r| match &r.variant_key {
                    Value::String(k) => Some((k.to_string_lossy(), r.variant_presentation.clone())),
                    _ => None,
                }),
            user.as_ref(),
            &described_id,
        )?;
        elchs.push_str(&report_elchs);
        if let Some(r) = form.form.report_state().as_mut() {
            r.quick_items = quick_state;
        }
    }
    let mut quick_items = Vec::new();
    if t.generated.is_none()
        && let Some(form_xml) = form_xml_text(cfg, t.form_id)
    {
        let (xml, made) =
            super::dlist::user_settings_elchs(cfg, &spec.desc, &form_xml, None, || {
                super::elements::last_id(cfg, ex, &form_id)
            });
        elchs.push_str(&xml);
        quick_items = made;
        elchs.push_str(&opening_variant_quick_items(
            app,
            ex,
            cfg,
            &spec,
            &form,
            &form_id,
            t.form_id,
            &form_xml,
            &quick_items,
        )?);
    }
    let mut choice_pre = String::new();
    let choice_off = if user_generated.is_none() {
        super::choice_rebuild::switched_off(&form, &all_items)
    } else {
        std::collections::BTreeSet::new()
    };
    if !choice_off.is_empty() {
        let unobserved = |e: DescrError| {
            QueryError::Unobserved(format!(
                "the elements of the choice mode switched off: {e:?}"
            ))
        };
        let old_elements = super::elements::elements_with(cfg, &described_id, &Vec::new(), &rights)
            .map_err(unobserved)?;
        let off_rights = super::rights::FormRights {
            choice_off: choice_off.clone(),
            ..rights.clone()
        };
        let new_elements =
            super::elements::elements_with(cfg, &described_id, &Vec::new(), &off_rights)
                .map_err(unobserved)?;
        let ids = |t: &str| -> i32 {
            t.split(" id=\"")
                .skip(1)
                .filter_map(|r| r.split('"').next()?.parse::<i32>().ok())
                .max()
                .unwrap_or(0)
        };
        let max_id = ids(&old_elements).max(ids(&elchs));
        let params = super::fo::params_of_query(cfg, ex, &[]);
        let mut hidden = super::fo::hidden(cfg, ex, &described_id, &params);
        hidden.extend(super::elements::user_hidden_with(
            cfg,
            &described_id,
            &rights,
        ));
        hidden.extend(super::elements::bar_hidden(cfg, &described_id));
        hidden.extend(super::fo::hidden_commands(
            cfg,
            ex,
            &old_elements,
            &params,
            &hidden,
        ));
        let lay_why = |elements: &str| -> Result<String, String> {
            let titles = super::elements::field_titles(cfg, &described_id);
            let f = super::hippo::Form {
                titles: &titles,
                hidden: &hidden,
                cfg,
                id: &described_id,
                pictures,
            };
            super::hippo::layouter(elements, &f)
        };
        let lay = |elements: &str| lay_why(elements).ok();
        let old_layout = lay_why(&old_elements).map_err(QueryError::Unobserved)?;
        let (e, p) = super::choice_rebuild::changes(
            &old_elements,
            &new_elements,
            &old_layout,
            &lay,
            &choice_off,
            max_id,
        )
        .ok_or_else(|| {
            QueryError::Unobserved(
                "the auto items of a table whose choice mode the code switched off".into(),
            )
        })?;
        elchs.push_str(&e);
        choice_pre = p;
    }
    let described = spec.desc.title.as_ref().and_then(|l| l.any()).unwrap_or("");
    let now = form.form.title_now();
    let code_set_title = (!now.is_empty() && now != described).then(|| now.clone());
    if !now.is_empty() && now != described {
        elchs.push_str("<lf:elemcs type=\"3\" id=\"0\"><lf:main><lf:title>");
        escape(&now, &mut elchs);
        elchs.push_str("</lf:title></lf:main></lf:elemcs>");
    }
    if let Some(g) = &user_generated {
        const LAST_PROP: &str =
            "<lf:elemcs type=\"3\" id=\"0\"><lf:main><lf:addProps><lf:prop><lf:id>31</lf:id>";
        let at = elchs.find(LAST_PROP).ok_or_else(|| {
            QueryError::Unobserved("the settings form of a report without its property 31".into())
        })?;
        elchs.insert_str(at, &g.elemcs[..g.created_a]);
        elchs.push_str(&g.elemcs[g.created_a..]);
    }
    if !elchs.is_empty() {
        out.push_str("<elchs>");
        out.push_str(&elchs);
        out.push_str("</elchs>");
    }
    let saved = saved_data(&form_xml_text(cfg, t.form_id).unwrap_or_default());
    let changes = form.form.attribute_changes();
    let (added_props, removed_props) = (changes.added.clone(), changes.removed.clone());
    drop(changes);
    let saving = saving_paths(&form_xml_text(cfg, t.form_id).unwrap_or_default(), &descr)?;
    let described_props = described_properties(&spec.desc.attributes, &saved, &saving, objform);
    write_properties(&mut out, &described_props, &removed_props);
    let first = descr
        .structure("root")
        .map_or(0, |r| first_added_id(&r.fields));
    write_added_properties(&mut out, first, &added_props);
    let own_text = form_xml_text(cfg, t.form_id).unwrap_or_default();
    let paths = journal_list_paths(
        app,
        ex,
        cfg,
        t.form_id,
        &form_id,
        &spec.desc.items,
        &own_text,
        &descr,
    );
    let lists = |name: &str| {
        paths
            .iter()
            .find(|(n, ..)| n == name)
            .map(|(_, p, tp, i)| (p.clone(), tp.clone(), i.clone()))
    };
    match form.form.property(crate::form::APPEARANCE) {
        Some(made) => {
            let offset = session_offset(ex);
            let part = match super::appearance::code_part(ex, &made, &descr, offset, &lists) {
                Ok(p) => p,
                Err(bsl_vm::CallError::Exc(e)) => {
                    return Err(QueryError::Unobserved(super::exc_text(&e)));
                }
                Err(bsl_vm::CallError::Host(h)) => {
                    let e = ex.error(h);
                    return Err(QueryError::Unobserved(super::exc_text(&e)));
                }
            };
            out.push_str(&part);
        }
        None => {
            let offset = session_offset(ex);
            out.push_str(&super::appearance::opening_part(
                &own_text, &descr, offset, &lists,
            ));
        }
    }
    out.push_str(&commands_part(
        cfg,
        t.form_id,
        t.summary,
        &spec.desc.items,
        &spec.desc.commands,
        &own_text,
        &form,
    )?);
    el(&mut out, "remotekey", &fid.to_uppercase());
    let root = descr
        .structure("root")
        .ok_or_else(|| QueryError::Unobserved("the root of the description".into()))?;
    let added = write_attribute_changes(&mut out, ex, cfg, &form, &descr, &code_columns)?;
    if let Some(c) = &custom {
        rights.user_shown_items.extend(c.shown.iter().cloned());
        rights
            .user_hidden_items
            .extend(c.hidden.iter().filter(|n| !c.shown.contains(n)).cloned());
    }
    let mut props_inner = String::new();
    let mut shown_pos: Vec<String> = Vec::with_capacity(root.fields.len() + added.len());
    let mut skipped_by_rights = false;
    let mut pos = 0usize;
    let form_text = form_xml_text(cfg, t.form_id).unwrap_or_default();
    let removed = form.form.attribute_changes().removed.clone();
    let open_filter: Vec<(String, String, String)> = req
        .params
        .iter()
        .find(|(n, _)| of_criterion && n == "Отбор")
        .and_then(|(_, p)| match p {
            Param::Structure(props) => Some(props),
            Param::Text { .. }
            | Param::List(_)
            | Param::RecordKey { .. }
            | Param::Array(_)
            | Param::Picture(_)
            | Param::DcsSettings(_)
            | Param::DcsUserSettings(_)
            | Param::Xml { .. } => None,
        })
        .map(|props| {
            props
                .iter()
                .filter_map(|(k, v)| match v {
                    Param::Text { ty, text } if !ty.is_empty() => {
                        Some((k.clone(), ty.clone(), text.clone()))
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let main_list_name = spec
        .desc
        .attributes
        .iter()
        .find(|a| a.main)
        .map(|a| a.name.as_str());
    let fo_hidden = super::fo::hidden(cfg, ex, &described_id, &form.form.fo_params());
    let user_hidden = super::elements::user_hidden_with(cfg, &described_id, &rights);
    let mut open_list_entries: Vec<OpenListEntry> = Vec::new();
    for f in &root.fields {
        let name = f.name.clone().unwrap_or_default();
        if removed.contains(&name) {
            continue;
        }
        let cur_pos = pos;
        pos += 1;
        if rights.field_imode_of("root", f.name.as_deref(), f.name_ru.as_deref())
            == Some(super::rights::FieldIMode::None)
        {
            skipped_by_rights = true;
            continue;
        }
        shown_pos.push(cur_pos.to_string());
        if matches!(&f.ty, FieldKind::Value(ty) if ty.ids == [DYNAMIC_LIST]) {
            let list = form.form.attribute(&name);
            let flt = if main_list_name == Some(name.as_str()) {
                open_filter.as_slice()
            } else {
                &[]
            };
            let refused = list
                .as_ref()
                .is_some_and(crate::items::list_settings_refused);
            let loaded = super::dlist::loaded_user_settings(
                app,
                ex,
                cfg,
                &spec.name,
                &form.form.purpose(),
                t.form_id,
                &spec.desc.items,
                &form_text,
                &name,
            )
            .filter(|_| !refused);
            let from_pool = *pooled_lists
                .entry(name.clone())
                .or_insert_with(|| pooled(t.form_id, &name));
            let connected = super::dlist::table_connected(
                &spec.desc.items,
                Some(form.form.items()),
                &fo_hidden,
                &user_hidden,
                &rights,
                &name,
            );
            let list_ch = list_chars(&name);
            let written_from = props_inner.len();
            let desc = super::created::desc_with_added_columns(&form, &spec.desc);
            super::dlist::write(
                &mut props_inner,
                ex,
                cfg,
                &desc,
                &form_text,
                &name,
                &fid,
                t.form_id,
                list.as_ref(),
                flt,
                t.generated.is_some(),
                &rights,
                &list_ch,
                loaded.as_ref(),
                from_pool,
                connected,
                &form.form.fo_params(),
                None,
            )?;
            let (version, known) = super::list_call::written_state(&props_inner[written_from..]);
            open_list_entries.push(OpenListEntry {
                name: name.clone(),
                open_filter: flt.to_vec(),
                chars: list_ch,
                loaded,
                initial_order: Vec::new(),
                from_pool,
                wire: ListWire {
                    version,
                    known,
                    ..Default::default()
                },
            });
            continue;
        }
        let v = form
            .form
            .attribute(&name)
            .ok_or_else(|| QueryError::Unobserved(format!("the attribute {name}")))?;
        match &f.ty {
            FieldKind::Object(path)
                if descr.collection(path).is_some() && crate::record_set::data_of(&v).is_some() =>
            {
                super::record_set::write_opening(&mut props_inner, ex, &descr, path, &v)?
            }
            FieldKind::Object(path) if descr.collection(path).is_some() => write_collection_of(
                &mut props_inner,
                ex,
                &descr,
                path,
                &v,
                form.form.filled_by_code(&name),
            )?,
            FieldKind::Value(ty) if ty.ids == [STANDARD_PERIOD] => {
                if !write_period(&mut props_inner, ex, &v, false)? {
                    write_xdto(&mut props_inner, ex, &v)?
                }
            }
            FieldKind::Value(ty) if ty.ids == [VALUE_LIST] => write_xdto(&mut props_inner, ex, &v)?,
            FieldKind::Value(ty) if super::descr::is_planner(ty) => write_planner(
                &mut props_inner,
                ex,
                &v,
                yellowcode_core::remote::planner::ANSWER_PREFIXES,
                Some(4),
            )?,
            FieldKind::Object(path) => {
                let main = spec
                    .desc
                    .attributes
                    .iter()
                    .any(|a| a.main && a.name == name);
                let version = if main { version.as_deref() } else { None };
                let main_name = spec
                    .desc
                    .attributes
                    .iter()
                    .find(|a| a.main)
                    .map(|a| a.name.as_str());
                let filter = SetFilter::of(&form.form, main_name, &name, 0);
                write_structure(
                    &mut props_inner,
                    ex,
                    &descr,
                    path,
                    &v,
                    version,
                    filter,
                    &rights,
                    yellowcode_core::remote::planner::ANSWER_PREFIXES,
                )?
            }
            FieldKind::Value(_) if write_sheet(&mut props_inner, ex, &v, Some(&fid))? => {}
            FieldKind::Value(ty) => {
                write_field_value_with_cfg(&mut props_inner, ex, Some(cfg), ty, &v)?;
            }
        }
    }
    for (name, kind) in &added {
        shown_pos.push(pos.to_string());
        pos += 1;
        let v = form
            .form
            .attribute(name)
            .ok_or_else(|| QueryError::Unobserved(format!("the attribute {name}")))?;
        let ty = match kind {
            FieldKind::Object(path) => {
                write_collection_of(
                    &mut props_inner,
                    ex,
                    &descr,
                    path,
                    &v,
                    form.form.filled_by_code(name),
                )?;
                continue;
            }
            FieldKind::Value(ty) => ty,
        };
        let period = ty.ids == [STANDARD_PERIOD] && write_period(&mut props_inner, ex, &v, false)?;
        if period {
        } else if ty.ids == [VALUE_LIST] || ty.ids == [STANDARD_PERIOD] {
            write_xdto(&mut props_inner, ex, &v)?;
        } else if !write_sheet(&mut props_inner, ex, &v, Some(&fid))? {
            write_field_value_with_cfg(&mut props_inner, ex, Some(cfg), ty, &v)?;
        }
    }
    if skipped_by_rights {
        out.push_str(&format!("<props fields=\"{}\">", shown_pos.join(" ")));
        out.push_str(&props_inner);
        out.push_str("</props>");
    } else if props_inner.is_empty() {
        out.push_str("<props/>");
    } else {
        out.push_str("<props>");
        out.push_str(&props_inner);
        out.push_str("</props>");
    }
    let main_attr = spec.desc.attributes.iter().find(|a| a.main);
    let list_form = main_attr.is_some_and(|a| a.ty.kind() == form_model::TypeKind::DynamicList);
    let choice = req.params.iter().any(|(n, p)| {
        (n == "РежимВыбора" || n == "ChoiceMode")
            && matches!(p, Param::Text { text, .. } if text == "true")
    });
    let no_current_row = req.params.iter().all(|(n, p)| {
        !(n == "ТекущаяСтрока" || n == "CurrentRow")
            || matches!(p, Param::Text { text, .. } if text.is_empty() || text == "00000000-0000-0000-0000-000000000000")
    });
    let empty_row_given = req.params.iter().any(|(n, p)| {
        (n == "ТекущаяСтрока" || n == "CurrentRow")
            && matches!(p, Param::Text { text, .. } if text == "00000000-0000-0000-0000-000000000000")
    });
    let given_row: Option<(&str, &str)> = if !no_current_row {
        req.params.iter().find_map(|(n, p)| match p {
            Param::Text { ty, text } if n == "ТекущаяСтрока" || n == "CurrentRow" => {
                Some((ty.as_str(), text.as_str()))
            }
            Param::RecordKey { xsi, raw, .. } if n == "ТекущаяСтрока" || n == "CurrentRow" => {
                Some((xsi.as_str(), raw.as_str()))
            }
            _ => None,
        })
    } else {
        None
    };
    let keyed = key_parameters(ex, cfg, t.form_id, &spec, &form)?;
    let record_register = main_attr
        .and_then(|a| a.ty.types.first().filter(|_| a.ty.types.len() == 1))
        .and_then(|q| super::descr::record_manager_of(cfg, q));
    let record_key = match record_register {
        Some(r) => Some(
            r.generated_types
                .iter()
                .find(|g| g.category == "RecordKey")
                .map(|g| g.type_id.to_string())
                .ok_or_else(|| {
                    QueryError::Unobserved("the record key type of the register".into())
                })?,
        ),
        None => None,
    };
    let report = matches!(
        main_attr.map(|a| a.ty.kind()),
        Some(form_model::TypeKind::Other(q)) if q.starts_with("cfg:ReportObject.")
    );
    let prms = Prms {
        objform,
        list_form,
        main: main_attr.is_some(),
        report,
        choice,
        keyed: &keyed,
        declared: spec.parameter_names().len(),
        record_key: record_key.as_deref(),
        purpose: purpose.as_deref(),
        constants: t.generated == Some(super::generated::GenKind::Constants),
    };
    write_prms(&mut out, ex, &t, &prms, key.as_ref())?;
    let mut cd = String::new();
    let main_kind = main_attr.map(|a| a.ty.kind());
    let ccn = match &main_kind {
        None => None,
        Some(form_model::TypeKind::String(_)) => None,
        _ if objform && t.object.kind == MdKind::Document => Some("docObject"),
        _ if objform && t.object.kind == MdKind::ChartOfCharacteristicTypes => Some("charObject"),
        _ if objform && t.object.kind == MdKind::ChartOfAccounts => Some("object"),
        _ if objform => Some("refObject"),
        Some(form_model::TypeKind::DynamicList) => Some("list"),
        Some(form_model::TypeKind::Other(q)) if q == "cfg:ConstantsSet" => Some("constObject"),
        _ if record_register.is_some() => Some("infoRecordManager"),
        Some(form_model::TypeKind::Other(q)) if q.starts_with("cfg:DataProcessorObject.") => {
            Some("processing")
        }
        Some(form_model::TypeKind::Other(q)) if q.starts_with("cfg:ReportObject.") => {
            Some("report")
        }
        Some(k) => {
            return Err(QueryError::Unobserved(format!(
                "the class of a form with the main attribute {k:?}"
            )));
        }
    };
    if let Some(ccn) = ccn {
        let denied = ccn == "docObject"
            && matches!(t.object.prop("Posting"), Some(md_model::Value::Text(p)) if p == "Deny");
        cd.push_str(if denied { "<m cp=\"false\">" } else { "<m>" });
        el(&mut cd, "ccn", ccn);
        if objform {
            let main = main_attr.map_or(1, |a| a.id);
            cd.push_str("<kpn>Ref</kpn>");
            let numbered = !matches!(
                t.object.prop("Autonumbering"),
                Some(md_model::Value::Bool(false))
            );
            let length = if ccn == "docObject" {
                "NumberLength"
            } else {
                "CodeLength"
            };
            let sized = !matches!(
                t.object.prop(length),
                Some(md_model::Value::Text(l)) if l.trim() == "0"
            );
            let ruled = matches!(
                t.object.kind,
                MdKind::Catalog | MdKind::Document | MdKind::ChartOfCharacteristicTypes
            );
            let field = (ccn != "object" && (!ruled || numbered && sized))
                .then_some(if ccn == "charObject" { -8 } else { -2 });
            if let Some(field) = field {
                cd.push_str(&format!(
                    "<aff><lf:id>{main}</lf:id><lf:id>{field}</lf:id></aff>"
                ));
            }
        }
        if record_register.is_some() {
            cd.push_str("<kpn>SourceRecordKey</kpn>");
        }
        if ccn == "report"
            && let Some(form_model::TypeKind::Other(q)) = &main_kind
        {
            let report = q.strip_prefix("cfg:ReportObject.").unwrap_or_default();
            let variant_form = t.generated == Some(super::generated::GenKind::ReportVariant)
                || role_form && report_role(&t) == Some("ФормаВарианта");
            let user_fields = main_attr
                .and_then(|a| form.form.attribute(&a.name))
                .and_then(|obj| ex.get_member(&obj, "КомпоновщикНастроек").ok())
                .and_then(|comp| ex.get_member(&comp, "Настройки").ok())
                .map(|settings| dcs_objects::settings_user_field_expressions(&settings))
                .unwrap_or_default();
            cd.push_str(&super::report_cd::ccd_with(
                app,
                report,
                variant_form,
                &user_fields,
            )?);
        }
        if list_form || ccn == "report" {
            cd.push_str("<rwrm xsi:type=\"lf:FormWindowViewMode\">InMainWindow</rwrm>");
        }
        cd.push_str("</m>");
    }
    let tables = table_classes(&req.key, &spec.desc, &descr)?;
    for (id, class) in &tables {
        cd.push_str(&format!("<t id=\"{id}\">{class}</t>"));
    }
    if t.generated == Some(super::generated::GenKind::ReportVariant) {
        cd.push_str(&super::composer_items::variant::controls());
    }
    if let Some(g) = &user_generated {
        cd.push_str(&g.cd);
    }
    if !cd.is_empty() {
        out.push_str("<cd>");
        out.push_str(&cd);
        out.push_str("</cd>");
    }
    let list_table = if list_form {
        let name = main_attr.map(|a| a.name.as_str()).unwrap_or("");
        super::dlist::list_attr(&form_text, name)
            .main_table
            .and_then(|m| super::dlist::table_object(cfg, &m))
    } else {
        None
    };
    let title = if let Some(o) = &report_opening {
        let report = extended_object_presentation(t.owner.map_or(t.object, |o| o.object));
        let settings = t.generated == Some(super::generated::GenKind::ReportSettings)
            || role_form && report_role(&t) == Some("ФормаНастроек");
        Some(match settings {
            true => {
                format!("Настройки отчета \"{report}\"")
            }
            _ if o.presentation.is_empty() => format!("Вариант отчета \"{report}\""),
            _ => format!("Вариант \"{}\" отчета \"{report}\"", o.presentation),
        })
    } else if let Some(r) = record_register {
        if key.as_ref().is_some_and(|k| !matches!(k, Value::Undefined)) {
            Some(record_presentation(r))
        } else {
            Some(format!("{} (создание)", record_presentation(r)))
        }
    } else if t.common()
        && req.key.starts_with("urn:form:md:7:")
        && let Some(synonym) = form_synonym(t.object, t.form_id)
    {
        Some(synonym)
    } else if t.storage()
        && let Some(synonym) = form_synonym(t.object, t.form_id)
    {
        Some(synonym)
    } else if t.object.kind == MdKind::Report
        && t.default.is_none()
        && t.generated.is_none()
        && !t.report_main()
        && let Some(synonym) = form_synonym(t.object, t.form_id)
    {
        Some(synonym)
    } else if let Some(own) = form_title(&t, &spec, list_table, objform) {
        own
    } else if objform {
        let ref_ = match &key {
            Some(k) if !matches!(k, Value::Undefined) => Some(k.clone()),
            _ => None,
        };
        let folder = main_attr
            .and_then(|a| form.form.attribute(&a.name))
            .is_some_and(|d| is_folder(ex, &d));
        if folder {
            let kind = folder_presentation(t.object);
            Some(match ref_ {
                Some(r) => format!("{} ({kind})", trim_title(&presentation_or_error(ex, &r)?)),
                None => format!("{kind} (создание группы)"),
            })
        } else {
            Some(match ref_ {
                Some(r) if t.object.kind == MdKind::Document => {
                    trim_title(&presentation_or_error(ex, &r)?).to_owned()
                }
                Some(r) => format!(
                    "{} ({})",
                    trim_title(&presentation_or_error(ex, &r)?),
                    extended_object_presentation(t.object)
                ),
                None => format!("{} (создание)", extended_object_presentation(t.object)),
            })
        }
    } else {
        Some(object_presentation(t.object))
    };
    let main_report = report_main_of(&t, report_opening.is_some());
    let title = match (title, main_report) {
        (_, Some(report)) if t.common() => Some(report_main_title(
            app,
            report,
            form.form.report_state().as_ref(),
        )?),
        (Some(base), Some(report))
            if spec
                .desc
                .title
                .as_ref()
                .and_then(|l| l.any())
                .is_none_or(str::is_empty) =>
        {
            Some(report_variant_title(
                app,
                report,
                base,
                form.form.report_state().as_ref(),
            )?)
        }
        (other, _) => other,
    };
    let all = form.form.items().as_object().cloned();
    let set = all
        .as_ref()
        .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>());
    let autonumbered = match t.object.prop("Autonumbering") {
        Some(md_model::Value::Bool(b)) => *b,
        Some(md_model::Value::Text(v)) => v == "true",
        _ => false,
    };
    let v85 = matches!(
        cfg.props
            .iter()
            .find(|p| p.name == "InterfaceCompatibilityMode")
            .and_then(|p| match &p.value {
                md_model::Value::Text(s) => Some(s.as_str()),
                _ => None,
            }),
        Some("Version8_5" | "Version8_5EnableTaxi")
    );
    let (ce, fsff) = if t.generated == Some(super::generated::GenKind::ReportVariant) {
        (Some(1), true)
    } else if let Some(g) = &user_generated {
        (i32::try_from(g.focus).ok(), false)
    } else {
        let live = set.and_then(|s| {
            live_items(&spec.desc.items, s, |name| {
                super::created::created_id_of(&form, &all_items, 0, name, created_base)
            })
        });
        finalize_current_element(
            live.as_deref().unwrap_or(&spec.desc.items),
            &form_text,
            &form,
            set,
            &fo_hidden,
            &user_hidden,
            &rights.unviewable_items,
            autonumbered && objform,
            v85,
            &|name| {
                let bar = spec.desc.auto_command_bar.as_ref()?;
                let it = set?.by_name(name)?;
                let is = |p: &str| !matches!(it.property(p), Some(Value::Bool(false)));
                let mut up = it.parent_name();
                while let Some(p) = up.clone().filter(|p| !crate::names::same(p, &bar.name)) {
                    let group = set?.by_name(&p)?;
                    if !matches!(group.current_kind(), form_model::ItemKind::ButtonGroup) {
                        return None;
                    }
                    up = group.parent_name();
                }
                if up.is_none()
                    || !it.is_type("КнопкаФормы")
                    || !is("Видимость")
                    || !is("Доступность")
                    || !it.ancestors_visible()
                    || fo_hidden.contains(it.name())
                    || user_hidden.contains(it.name())
                    || rights.unviewable_items.contains(it.name())
                {
                    return None;
                }
                super::created::created_id_of(&form, &all_items, 0, name, created_base)
                    .or_else(|| super::created::find_described_item(&all_items, name).map(|i| i.id))
            },
        )
    };
    let mut m_attrs = String::new();
    if let Some(cba) = opening_cba(cfg, &req.params) {
        m_attrs.push_str(&format!(" cba=\"{cba}\""));
    }
    let given_true = |names: &[&str]| {
        req.params.iter().any(|(n, p)| {
            names.contains(&n.as_str()) && matches!(p, Param::Text { text, .. } if text == "true")
        })
    };
    if given_true(&["РежимВыбора", "ChoiceMode"])
        && given_true(&["ЗакрыватьПриЗакрытииВладельца", "CloseOnOwnerClose"])
    {
        m_attrs.push_str(" coc=\"true\"");
    }
    if let Some(c) = ce {
        m_attrs.push_str(&format!(" ce=\"{c}\""));
    }
    if fsff && ce.is_some() {
        m_attrs.push_str(" fsff=\"true\"");
    }
    if !collapsed.is_empty() {
        m_attrs.push_str(super::call::COLLAPSE_CHANGED);
    }
    let report_form = main_attr.is_some_and(|a| {
        matches!(a.ty.kind(), form_model::TypeKind::Other(q) if q.starts_with("cfg:ReportObject."))
    });
    let result_attr = report_form
        .then(|| form_prop_text(&form_text, "ReportResult"))
        .flatten()
        .filter(|r| !r.is_empty());
    let result_field = result_attr
        .as_deref()
        .and_then(|r| item_by_path(&spec.desc.items, r));
    if report_form {
        let described = role_form
            .then(|| form_prop_text(&form_text, "ReportResultViewMode"))
            .flatten();
        let mode = match described {
            Some(mode) => mode,
            None => super::report_form::opening_rrvm(
                ex,
                cfg,
                &form_text,
                &t.object.name,
                result_attr.is_some(),
                &params.params,
            ),
        };
        m_attrs.push_str(&format!(" rrvm=\"{mode}\""));
    }
    if form.form.data_locked() {
        m_attrs.insert_str(0, " dl=\"true\"");
    }
    if form.form.opened_modified() {
        let set = match &main_kind {
            None | Some(form_model::TypeKind::DynamicList) => true,
            Some(form_model::TypeKind::Other(q)) => {
                let category = q.strip_prefix("cfg:").unwrap_or(q);
                match category.split('.').next().unwrap_or(category) {
                    "ReportObject"
                    | "DataProcessorObject"
                    | "ConstantsSet"
                    | "InformationRegisterRecordManager"
                    | "InformationRegisterRecordSet" => true,
                    "CatalogObject" | "DocumentObject" if key.is_none() => false,
                    _ => {
                        return Err(QueryError::Unobserved(format!(
                            "ФормаКлиентскогоПриложения.Модифицированность (на сервере) of a form of {q}"
                        )));
                    }
                }
            }
            Some(_) => {
                return Err(QueryError::Unobserved(
                    "ФормаКлиентскогоПриложения.Модифицированность (на сервере) of a form of a value".into(),
                ));
            }
        };
        if set {
            m_attrs.insert_str(0, " mdf=\"true\"");
        }
    }
    let report_form_main = report_form;
    let mut code_states: Vec<(i32, Option<String>)> = Vec::new();
    if let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>())
    {
        let mut flat = Vec::new();
        super::call::flat_items(&spec.desc.items, &mut flat);
        for (id, name, kind) in flat {
            if kind != form_model::ItemKind::SpreadSheetDocumentField {
                continue;
            }
            let Some(st) = all.by_name(&name).and_then(|it| it.state()) else {
                continue;
            };
            let Some(st) = st.as_object().and_then(|o| {
                o.as_any()
                    .downcast_ref::<crate::state_presentation::StateObject>()
            }) else {
                continue;
            };
            if st.touched() {
                let shs = st.write(ex).map_err(QueryError::Unobserved)?;
                code_states.push((id, (!shs.is_empty()).then_some(shs)));
            }
        }
    }
    let code_state = |id: i32| code_states.iter().find(|(i, _)| *i == id).map(|(_, s)| s);
    let result_state = match &result_field {
        Some((id, _)) if generate_on_open => format!(
            "<f id=\"{id}\"><shs txt=\"Отчет формируется...\" vis=\"true\" adsm=\"Irrelevance\">\
<pic url=\"v8res://mngcore/_loading_1.zip\"/></shs></f>"
        ),
        Some((id, _))
            if form_prop_text(&form_text, "AutoShowState").is_none_or(|s| s == "Auto")
                && code_state(*id).is_some() =>
        {
            match code_state(*id).cloned().flatten() {
                Some(shs) => format!("<f id=\"{id}\">{shs}</f>"),
                None => {
                    return Err(QueryError::Unobserved(
                        "the state of the result of a report form emptied by the code of the opening".into(),
                    ));
                }
            }
        }
        Some((id, _))
            if form_prop_text(&form_text, "AutoShowState").is_none_or(|s| s == "Auto") =>
        {
            format!(
                "<f id=\"{id}\"><shs txt=\"Отчет не сформирован. Нажмите &quot;Сформировать&quot; для получения отчета.\" \
vis=\"true\" adsm=\"Irrelevance\"/></f>"
            )
        }
        Some((id, _)) => code_state(*id)
            .cloned()
            .flatten()
            .map(|shs| format!("<f id=\"{id}\">{shs}</f>"))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let result_id = result_field.as_ref().map(|(id, _)| *id);
    let result_state = result_state
        + &code_states
            .iter()
            .filter(|(id, _)| Some(*id) != result_id)
            .filter_map(|(id, shs)| shs.as_ref().map(|s| format!("<f id=\"{id}\">{s}</f>")))
            .collect::<String>();
    let owner: Option<(String, String)> = if let Some(r) = record_register {
        Some((
            format!("InformationRegister.{}", r.name),
            format!("РегистрСведений.{}", r.name),
        ))
    } else if let Some(o) = t.owner.filter(|_| role_form) {
        Some((
            format!("Report.{}", o.object.name),
            format!("Отчет.{}", o.object.name),
        ))
    } else if let Some(report) = main_report.filter(|_| t.common()) {
        Some((
            format!("Report.{}", report.name),
            format!("Отчет.{}", report.name),
        ))
    } else if t.common()
        || main_attr.is_none()
        || t.generated == Some(super::generated::GenKind::Constants)
    {
        None
    } else if list_form {
        list_table.and_then(|o| {
            if o.kind == MdKind::FilterCriterion {
                return Some((
                    format!("FilterCriterion.{}", o.name),
                    format!("{CRITERION_WORD}.{}", o.name),
                ));
            }
            let k = ObjKind::of_md(o.kind)?;
            let (en, ru) = kind_words(k);
            Some((format!("{en}.{}", o.name), format!("{ru}.{}", o.name)))
        })
    } else {
        Some((
            format!("{en}.{}", t.object.name),
            format!("{ru}.{}", t.object.name),
        ))
    };
    let mut lists: Vec<super::rows::ListRef> = Vec::new();
    let mut dsfd = String::new();
    let mut first_row: Option<(i32, String)> = None;
    let mut root_row: Option<i32> = None;
    for f in &root.fields {
        if !matches!(&f.ty, FieldKind::Value(ty) if ty.ids == [DYNAMIC_LIST]) {
            continue;
        }
        let name = f.name.clone().unwrap_or_default();
        let mut attr = super::dlist::list_attr(&form_text, &name);
        let with_added = super::created::with_added_columns(&form, &spec.desc.items);
        if super::dlist::keyless::is_keyless(&attr) {
            attr.use_always
                .extend(super::created::added_list_fields(&form, &name));
        }
        if attr.manual_query {
            let Some(table) = super::dlist::table_id(&spec.desc.items, &name) else {
                continue;
            };
            let Some(value) = form.form.attribute(&name) else {
                continue;
            };
            if super::dlist::keyless::is_keyless(&attr) {
                let shown =
                    super::dlist::table_visible_for_dsfd(
                        &spec.desc.items,
                        Some(form.form.items()),
                        &fo_hidden,
                        &user_hidden,
                        &rights,
                        &name,
                    ) && !super::dlist::on_hidden_page(&spec.desc.items, form.form.items(), &name);
                if shown
                    && !super::dlist::keyless::parameter_not_set(ex, &attr, &value)?
                    && !super::dlist::keyless::nothing_open(ex, &attr)?
                {
                    let stored = super::descr::stored_field_map(cfg, t.form_id, &name)?;
                    let source = super::dlist::keyless::source(
                        ex,
                        &spec.desc.items,
                        &form_text,
                        &name,
                        stored,
                        &value,
                    )?;
                    let mut part = String::new();
                    let written = super::rows::keyless::write_dsfd(
                        &mut part, app, ex, &source, &value, table,
                    );
                    first_portion(written, &mut part, table, &full_ru, &name)?;
                    dsfd.push_str(&part);
                } else {
                    super::dlist::write_dsfd_not_shown(&mut dsfd, table);
                }
                lists.push(super::rows::ListRef::of_query(
                    t.form_id,
                    &name,
                    table,
                    crate::items::list_restricted(&value),
                    attr.no_auto_fill,
                ));
                continue;
            }
            let mut l =
                super::dlist::manual_list(ex, cfg, &with_added, &form_text, &name, Some(&value))?;
            l.set_map(
                super::descr::stored_field_map(cfg, t.form_id, &name)?,
                || {
                    Ok(super::dlist::manual_list(
                        ex,
                        cfg,
                        &spec.desc.items,
                        &form_text,
                        &name,
                        None,
                    )?
                    .ids())
                },
            )?;
            let connected = super::dlist::table_connected(
                &spec.desc.items,
                Some(form.form.items()),
                &fo_hidden,
                &user_hidden,
                &rights,
                &name,
            );
            let visible = super::dlist::table_visible_for_dsfd(
                &spec.desc.items,
                Some(form.form.items()),
                &fo_hidden,
                &user_hidden,
                &rights,
                &name,
            );
            l.connected = connected;
            let mut part = String::new();
            let list_dirty = l.bsl_changes > 0;
            if !connected
                || !visible
                || !l.unset.is_empty()
                || super::dlist::on_hidden_page(&spec.desc.items, form.form.items(), &name)
            {
                if connected || list_dirty || super::dlist::closed_main(ex, l.table.object) {
                    super::dlist::write_dsfd_not_shown(&mut part, table);
                }
            } else {
                let main_list = main_attr.is_some_and(|a| a.name == name);
                let given = given_row
                    .filter(|_| main_list)
                    .filter(|(ty, _)| *ty == super::dlist::ref_xml_type(l.table.object))
                    .map(|(_, k)| k);
                let on_get = match &l.on_get {
                    Some((item, handler)) => {
                        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
                        let composer =
                            ex.get_member(&value, "КомпоновщикНастроек").map_err(code)?;
                        let settings = ex.get_member(&composer, "Настройки").map_err(code)?;
                        Some(std::rc::Rc::new(super::rows::OnGet {
                            form: form.form.clone(),
                            instance: form.instance(),
                            handler: handler.clone(),
                            item: item.clone(),
                            settings,
                            columns: l
                                .columns
                                .iter()
                                .filter(|(c, _)| l.shown.contains(c) || l.always.contains(c))
                                .cloned()
                                .collect(),
                            key: "Ссылка".to_string(),
                        }))
                    }
                    None => None,
                };
                let written =
                    super::rows::write_dsfd_manual(&mut part, app, ex, &l, table, given, on_get);
                let k = first_portion(written, &mut part, table, &full_ru, &name)?.flatten();
                if let Some(k) = k.filter(|_| given.is_some() || (main_list && empty_row_given)) {
                    first_row = Some((table, k));
                }
            }
            dsfd.push_str(&part);
            lists.push(super::rows::ListRef {
                cond: Vec::new(),
                probe_values: Vec::new(),
                no_auto_fill: std::cell::Cell::new(attr.no_auto_fill),
                own_query: None,
                table,
                main: l.table.object.name.clone(),
                used: Default::default(),
                hidden: Default::default(),
                closed: rights.closed_in(&name),
                picture: l.picture,
                manual: Some(super::rows::ManualRef {
                    form: t.form_id,
                    attr: name.clone(),
                    order: l.order.clone(),
                }),
                appearance: Vec::new(),
                open_filter: Vec::new(),
                group_field: None,
                form: t.form_id,
                attr: name.clone(),
                dlp: String::new(),
                quick: std::cell::RefCell::new(None),
                restricted: crate::items::list_restricted(&value),
                user_order: std::cell::RefCell::new(Vec::new()),
                user_parts: std::cell::RefCell::new(None),
                form_order: Default::default(),
                user_filter: std::cell::RefCell::new(Vec::new()),
                settings_filter: Default::default(),
                user_given: Default::default(),
                composer_user: std::cell::RefCell::new(Ok(None)),
                user_settings_xml: std::cell::RefCell::new(None),
                variant_xml: std::cell::RefCell::new(None),
                sent_settings: Default::default(),
                not_applied: Default::default(),
                refused_at: Default::default(),
                written: Default::default(),
                sent_version: std::cell::Cell::new(None),
                from_pool: false,
                chars: Vec::new(),
                code_query: std::cell::RefCell::new(None),
                compared: Default::default(),
                compared_unknown: Default::default(),
                described: Vec::new(),
                opened_flat: false,
                opened_tree: false,
            });
            continue;
        }
        let Some(main) = attr.main_table.as_deref() else {
            continue;
        };
        let Some(table) = super::dlist::table_id(&spec.desc.items, &name) else {
            continue;
        };
        let table_name = item_name(&spec.desc.items, table).unwrap_or_default();
        let value = form.form.attribute(&name);
        if let Some(v) = value.as_ref()
            && super::dlist::appearance_not_applied(ex, &attr, v)
        {
            eprintln!(
                "yellowcode: the form {full_ru}: the conditional appearance its code set to the list {name} is not applied"
            );
        }
        let own = super::dlist::with_runtime_text(ex, &attr, value.as_ref());
        let probe_values = own.code_values.clone();
        let own_auto_off = own.no_auto_fill;
        let mt = match super::dlist::main_table(cfg, main)
            .and_then(|mut mt| super::dlist::with_own_query(ex, &mut mt, &own).map(|()| mt))
        {
            Ok(mt) => mt,
            Err(e) => {
                list_not_supported(&full_ru, &table_name, &format!("{e:?}"));
                continue;
            }
        };
        let own = super::generated::of_pseudo(cfg, t.form_id).is_none();
        let fields = list_fields(
            cfg,
            &mt,
            &attr,
            &with_added,
            &form_text,
            t.form_id,
            &name,
            own,
            &rights,
            None,
        );
        let ListFields { used, hidden, cond } = match fields {
            Ok(f) => f,
            Err(e) => {
                list_not_supported(&full_ru, &table_name, &format!("{e:?}"));
                continue;
            }
        };
        let picture = super::rows::has_row_picture(&form_text, &name);
        let main_list = main_attr.is_some_and(|a| a.name == name);
        let form_repres = table_representation(&form_text, &table_name);
        if main_list
            && empty_row_given
            && mt.hierarchical
            && form_repres.as_deref() != Some("List")
            && super::elements::table_root_row(&form_text, &table_name)
        {
            root_row = Some(table);
        }
        let group_field = match super::dlist::single_group_field(&attr) {
            Ok(Some(g)) if super::closed_columns::closes(ex, &mt, &g)? => None,
            Ok(g) => g,
            Err(e) => {
                list_not_supported(&full_ru, &table_name, &format!("{e:?}"));
                None
            }
        };
        let refused = value
            .as_ref()
            .is_some_and(crate::items::list_settings_refused);
        let loaded = super::dlist::loaded_user_settings(
            app,
            ex,
            cfg,
            &spec.name,
            &form.form.purpose(),
            t.form_id,
            &spec.desc.items,
            &form_text,
            &name,
        )
        .filter(|_| !refused);
        let loaded_some = loaded.is_some();
        let from_pool = *pooled_lists
            .entry(name.clone())
            .or_insert_with(|| pooled(t.form_id, &name))
            && super::dlist::pool_cache_of(cfg, &form_text, &name, loaded.as_ref()).is_some();
        let loaded = loaded.unwrap_or_default();
        let loaded_order: Vec<(String, bool)> = if loaded.order.len() == mt.order_fields.len()
            && loaded
                .order
                .iter()
                .zip(mt.order_fields.iter())
                .all(|((f, k), a)| f == a && k == "Asc")
        {
            Vec::new()
        } else {
            loaded
                .order
                .iter()
                .map(|(f, k)| (f.clone(), k == "Desc"))
                .collect()
        };
        let saved_repres = element_settings
            .iter()
            .find(|s| s.form_id.eq_ignore_ascii_case(&form_id) && s.element == table_name)
            .and_then(|s| s.representation.as_deref());
        let opened_flat = saved_repres == Some("List")
            || (saved_repres.is_none() && form_repres.as_deref() == Some("List"));
        let opened_tree = saved_repres == Some("Tree")
            || (saved_repres.is_none()
                && mt.hierarchical
                && table_no_expand_tree(&form_text, &table_name)
                && super::elements::table_root_row(&form_text, &table_name));
        let mut appearance = attr.appearance.clone();
        for a in &mut appearance {
            if super::closed_columns::closes(ex, &mt, &a.left)? {
                a.right = super::dlist::AppearanceRight::Any;
            }
        }
        let l = super::rows::ListRef {
            table,
            main: main.to_string(),
            own_query: mt.own_query.clone(),
            cond: cond.clone(),
            probe_values,
            no_auto_fill: std::cell::Cell::new(own_auto_off),
            used: std::cell::RefCell::new(used),
            hidden: std::cell::RefCell::new(hidden),
            closed: rights.closed_in(&name),
            picture,
            manual: None,
            appearance,
            open_filter: if main_list {
                open_filter.clone()
            } else {
                Vec::new()
            },
            group_field,
            form: t.form_id,
            attr: name.clone(),
            dlp: String::new(),
            quick: std::cell::RefCell::new(
                quick_items.iter().find(|q| q.data_path == name).cloned(),
            ),
            restricted: form
                .form
                .attribute(&name)
                .is_some_and(|v| crate::items::list_restricted(&v)),
            user_order: std::cell::RefCell::new(loaded_order),
            user_parts: std::cell::RefCell::new(None),
            form_order: Default::default(),
            user_filter: std::cell::RefCell::new(Vec::new()),
            settings_filter: Default::default(),
            user_given: Default::default(),
            composer_user: std::cell::RefCell::new(Ok(None)),
            user_settings_xml: std::cell::RefCell::new(loaded.wire),
            variant_xml: std::cell::RefCell::new(loaded_some.then_some(loaded.all)),
            sent_settings: Default::default(),
            not_applied: Default::default(),
            refused_at: Default::default(),
            written: Default::default(),
            sent_version: std::cell::Cell::new(None),
            from_pool,
            chars: list_chars(&name),
            code_query: std::cell::RefCell::new(None),
            compared: Default::default(),
            compared_unknown: Default::default(),
            described: super::dlist::described_compared(&attr),
            opened_flat,
            opened_tree,
        };
        if let Some(v) = form.form.attribute(&name) {
            if super::dlist::design_filter_items(&attr) > 0 {
                ex.get_member(&v, "КомпоновщикНастроек")
                    .map_err(|e| QueryError::Code(crate::proto::exc_text(&e)))?;
            }
            let given = loaded_some.then_some(&loaded.user);
            super::rows::take_code_filter(&l, list_code_filter(ex, &v, &[])?, given);
            let left = super::dlist_order::changed(ex, &attr, &v)?;
            *l.form_order.borrow_mut() = match left {
                Some(o) => o.rows,
                None => super::dlist_order::of_description(&attr, &crate::items::list_gone(&v)),
            };
            l.take_compared(ex, &v);
        }
        let mut part = String::new();
        let given = given_row
            .filter(|_| main_list)
            .filter(|(ty, _)| {
                *ty == super::dlist::ref_xml_type(mt.object)
                    || *ty == format!("cfg:AccumulationRegisterRecordKey.{}", mt.object.name)
                    || *ty == format!("cfg:AccountingRegisterRecordKey.{}", mt.object.name)
                    || *ty == format!("cfg:InformationRegisterRecordKey.{}", mt.object.name)
            })
            .map(|(_, k)| k);
        let connected = super::dlist::table_connected(
            &spec.desc.items,
            Some(form.form.items()),
            &fo_hidden,
            &user_hidden,
            &rights,
            &name,
        );
        let visible = super::dlist::table_visible_for_dsfd(
            &spec.desc.items,
            Some(form.form.items()),
            &fo_hidden,
            &user_hidden,
            &rights,
            &name,
        );
        let list_dirty = loaded_some
            || value
                .as_ref()
                .is_some_and(|v| crate::items::list_changes_delta(v) > 0);
        let no_expand_tree = given.is_none()
            && saved_repres.is_none()
            && mt.hierarchical
            && table_no_expand_tree(&form_text, &table_name)
            && super::elements::table_root_row(&form_text, &table_name);
        let on_page = super::dlist::tables_on_pages(&spec.desc.items, form.form.items(), &name)
            .iter()
            .any(|(_, hidden)| !hidden);
        if !connected || !visible || !on_page {
            if connected || list_dirty || super::dlist::closed_main(ex, mt.object) {
                super::dlist::write_dsfd_not_shown(&mut part, table);
                dsfd.push_str(&part);
            }
        } else if (saved_repres == Some("Tree") || no_expand_tree)
            && !l.flat_without_owner(cfg, &mt)?
        {
            super::rows::write_dsfd_tree_empty(&mut part, table);
            dsfd.push_str(&part);
        } else {
            let flat = saved_repres == Some("List")
                || (saved_repres.is_none() && form_repres.as_deref() == Some("List"));
            match super::rows::write_dsfd(&mut part, app, ex, &l, given, flat) {
                Ok(k) => {
                    dsfd.push_str(&part);
                    if let Some(k) = k.filter(|_| main_list && (no_current_row || given.is_some()))
                    {
                        first_row = Some((table, k));
                    }
                }
                Err(QueryError::Unobserved(why)) => {
                    list_not_supported(&full_ru, &table_name, &why);
                    if loaded_some && !l.user_filter.borrow().is_empty() {
                        let kept = l.user_filter.take();
                        part.clear();
                        let without = super::rows::write_dsfd(&mut part, app, ex, &l, given, flat);
                        *l.user_filter.borrow_mut() = kept;
                        part.clear();
                        match without {
                            Ok(_) => {
                                super::dlist::tell_not_read(ex, cfg, (&spec.name, Some(main)))?
                            }
                            Err(e) if super::list_told::ends_opening(&e) => return Err(e),
                            Err(e) => eprintln!(
                                "yellowcode: {full_ru}: the list {table_name} is not read without the kept filter either: {}",
                                e.told()
                            ),
                        }
                    }
                }
                Err(QueryError::Code(e)) => {
                    let unset = match value.as_ref().filter(|_| attr.table_own) {
                        Some(v) => super::dlist::keyless::parameter_not_set(ex, &attr, v)?,
                        None => false,
                    };
                    if !unset {
                        if e.starts_with("fatal: ") || l.user_filter.borrow().is_empty() {
                            return Err(QueryError::Code(e));
                        }
                        let kept = l.user_filter.take();
                        part.clear();
                        let without = super::rows::write_dsfd(&mut part, app, ex, &l, given, flat);
                        *l.user_filter.borrow_mut() = kept;
                        match without {
                            Ok(_) | Err(QueryError::Unobserved(_)) => {}
                            Err(_) => return Err(QueryError::Code(e)),
                        }
                        eprintln!(
                            "yellowcode: the list {table_name} of {full_ru} opened without rows, its filter failed (kept by the \
user or set by the code): {}",
                            e.replace('\n', " ")
                        );
                        note_list_without_rows(&full_ru, &table_name, &e);
                    }
                    part.clear();
                    super::dlist::write_dsfd_not_shown(&mut part, table);
                    dsfd.push_str(&part);
                }
                Err(e) => {
                    first_portion::<()>(Err(e), &mut part, table, &full_ru, &table_name)?;
                    dsfd.push_str(&part);
                }
            }
        }
        lists.push(l);
    }
    let mut others = Vec::new();
    for l in &lists {
        if !dsfd.contains(&format!("<dsfd id=\"{}\"", l.table)) {
            continue;
        }
        for (table, hidden) in
            super::dlist::tables_on_pages(&spec.desc.items, form.form.items(), &l.attr)
        {
            if hidden && table != l.table {
                super::dlist::write_dsfd_not_shown(&mut dsfd, table);
                if l.manual.is_some() {
                    others.push(super::rows::ListRef { table, ..l.clone() });
                }
            }
        }
    }
    lists.extend(others);
    let dsfd = super::dlist::by_table(&dsfd);
    let current: Vec<(i32, String)> = if let Some(t) = root_row {
        vec![(t, "00000000-0000-0000-0000-000000000000".to_string())]
    } else if empty_row_given || given_row.is_some() {
        first_row.into_iter().collect()
    } else {
        Vec::new()
    };
    let choice_marks: String =
        super::created::created_with_choice(ex, &form, &all_items, created_base)?
            .iter()
            .map(|id| format!("<f id=\"{id}\" cpc=\"true\"/>"))
            .collect();
    let pages = current_pages(&spec.desc.items, &form)
        + &current_rows(&spec.desc.items, &form)
        + &selected_dates(ex, &spec.desc.items, &form)?
        + &result_state
        + &super::created::created_pages(&form, &all_items, created_base)
        + &super::created::choice_marks(&form, &all_items)
        + &choice_marks
        + user_generated.as_ref().map_or("", |g| g.dd.as_str());
    let title = match title {
        Some(t) if fixed_filter => Some(format!("{t} (Установлен дополнительный отбор)")),
        other => other,
    };
    if title.is_none() && owner.is_none() {
        let parts = super::dd_order::in_order(&pages);
        out.push_str(&format!("<dd><m{m_attrs}/>{parts}</dd>"));
    } else {
        out.push_str(&format!("<dd><m{m_attrs}>"));
        if let Some(title) = &title {
            out.push_str("<attl>");
            super::xml::escape_text(title, &mut out);
            out.push_str("</attl>");
        }
        if let Some((po, pt)) = &owner {
            el(&mut out, "fupo", po);
            el(&mut out, "fupt", pt);
        }
        if generate_on_open && report_form_main {
            el(&mut out, "jobs", "reportGeneration");
        }
        out.push_str("</m>");
        let tables = list_tables_part(ex, cfg, &spec, &form_id, &form_text, &full_ru, &current)?;
        for l in &mut lists {
            let open_t = format!("<t id=\"{}\">", l.table);
            if let Some(a) = tables.find(&open_t)
                && let Some(d) = tables[a..].find("<dlp ").map(|d| a + d)
                && let Some(e) = tables[d..].find("</dlp>").map(|e| d + e + "</dlp>".len())
            {
                l.dlp = tables[d..e].to_string();
            }
        }
        out.push_str(&super::dd_order::in_order(&(pages + &tables)));
        out.push_str("</dd>");
    }
    let saved: Vec<&super::host::ElementSetting> = element_settings
        .iter()
        .filter(|s| {
            s.form_id.eq_ignore_ascii_case(&form_id) && spec.desc.find(&s.element).is_some()
        })
        .collect();
    if !saved.is_empty() {
        out.push_str("<es>");
        for s in saved {
            out.push_str("<v8:Property name=\"");
            escape(&s.element, &mut out);
            out.push('_');
            escape(&s.kind, &mut out);
            out.push_str(
                "\"><v8:Value xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" xsi:type=\"dl:TableExtensionSettings\"",
            );
            for (k, v) in &s.attributes {
                out.push(' ');
                out.push_str(k);
                out.push_str("=\"");
                escape(v, &mut out);
                out.push('"');
            }
            if s.children.is_empty() {
                out.push_str("/>");
            } else {
                out.push('>');
                out.push_str(&s.children);
                out.push_str("</v8:Value>");
            }
            out.push_str("</v8:Property>");
        }
        out.push_str("</es>");
    }
    out.push_str(&dsfd);
    el(
        &mut out,
        "cacheformid",
        "00000000-0000-0000-0000-000000000000",
    );
    let window_name = if window_key.is_empty() {
        full_ru.clone()
    } else {
        format!("{full_ru}/{window_key}")
    };
    el(&mut out, "wokey", &super::session::wokey(cfg, &window_name));
    if chars.is_empty() {
        el(&mut out, "ucDsc", "");
    } else {
        let max = super::characteristic::max_item_id(&out)
            .max(super::elements::last_id(cfg, ex, &form_id).map_or(0, i64::from));
        out.push_str(&super::characteristic::uc_dsc(&chars, max));
    }
    if let Some(g) = &user_generated
        && !g.picmnf.is_empty()
    {
        out.push_str("<picmnf>");
        out.push_str(&g.picmnf);
        out.push_str("</picmnf>");
    }
    let picmnf_at = out.len();
    let mut bar_picmnf = String::new();
    let fields = super::call::opening_fields(&form, &all_items);
    let laid_with = |name: &str, state: &str| {
        fields
            .iter()
            .any(|f| f.name == name && (f.other_kind || state == "readOnly"))
    };
    let mut off = super::call::opening_switched_off(&form, &all_items);
    let mut on = super::call::opening_switched_on(&form, &all_items);
    let mut read_only = super::call::opening_read_only(&form, &all_items);
    let states: Vec<(String, &'static str, bool)> = off
        .iter()
        .map(|(n, w)| (n.clone(), *w, *w == "readOnly"))
        .chain(on.iter().map(|(n, w)| (n.clone(), *w, true)))
        .chain(read_only.iter().map(|(n, v)| (n.clone(), "readOnly", *v)))
        .filter(|(n, w, _)| laid_with(n, w))
        .collect();
    let options = form.form.fo_params();
    let created_any = user_generated.is_none() && elchs.contains("<lf:elemcs type=\"0\"");
    let moved_any = user_generated.is_none() && elchs.contains("<lf:elemcs type=\"2\"");
    let opened = (!off.is_empty()
        || !on.is_empty()
        || !read_only.is_empty()
        || !fields.is_empty()
        || created_any
        || moved_any)
        .then(|| opening_layout_with(cfg, ex, &described_id, pictures, &rights, &options).ok())
        .flatten();
    let (mut fields_pre, mut fields_post) = (String::new(), String::new());
    if !fields.is_empty()
        && let Some((elements, layout)) = &opened
    {
        let others: Vec<(String, bool)> = read_only
            .iter()
            .filter(|(n, _)| !laid_with(n, "readOnly"))
            .cloned()
            .collect();
        let (left, together);
        (fields_pre, fields_post, left, together) = fields_layout(
            cfg,
            &described_id,
            (&fields, &states, &others),
            elements,
            layout,
            pictures,
            &hidden_with(cfg, ex, &described_id, elements, &rights, &options),
            &rights,
        )?;
        let here = |n: &str, w: &str| laid_with(n, w) && !left.iter().any(|l| l == n);
        off.retain(|(n, w)| !here(n, w));
        on.retain(|(n, w)| !here(n, w));
        read_only.retain(|(n, _)| {
            !here(n, "readOnly") && !(together && others.iter().any(|(o, _)| o == n))
        });
    }
    let mut pre = match &opened {
        Some((_, layout)) if !off.is_empty() || !on.is_empty() => {
            super::hippo::opening_pre_states(layout, &off, &on)
        }
        _ => String::new(),
    };
    let mut read_only_post = String::new();
    for made in [true, false] {
        let of: Vec<_> = read_only
            .iter()
            .filter(|(_, now)| *now == made)
            .cloned()
            .collect();
        if of.is_empty() {
            continue;
        }
        if let Some((elements, layout)) = &opened {
            let (before, after) = match read_only_layout(
                cfg,
                &described_id,
                &of,
                elements,
                layout,
                pictures,
                &hidden_with(cfg, ex, &described_id, elements, &rights, &options),
                &rights,
            ) {
                Err(QueryError::Unobserved(why)) => {
                    eprintln!(
                        "yellowcode: the items the opening of the form made read only are not laid out: {why}"
                    );
                    continue;
                }
                laid => laid?,
            };
            if made {
                let boxes: String = before
                    .split_inclusive("</hlfl:item>")
                    .filter(|n| n.contains("<hlfl:elem xsi:type=\"hlfl:TextBox\" "))
                    .filter(|n| {
                        !n.split_once("<hlfl:elem ")
                            .is_some_and(|(head, _)| pre.contains(head))
                    })
                    .collect();
                merge_nodes(&mut pre, &boxes, true);
            }
            merge_nodes(&mut pre, &before, !made);
            if !made {
                read_only_post = after;
            }
        }
    }
    merge_nodes(&mut pre, &fields_pre, true);
    let mut static_move_pre = String::new();
    let mut static_moved_names: Vec<String> = Vec::new();
    let mut active_elements_layout: Option<(String, String)> = None;
    if moved_any
        && let Some((elements, layout)) = &opened
        && let Some(res) = match static_moves_layout(
            cfg,
            &described_id,
            &elchs,
            elements,
            layout,
            pictures,
            &hidden_with(cfg, ex, &described_id, elements, &rights, &options),
            &rights,
        ) {
            Err(QueryError::Unobserved(why)) => {
                eprintln!(
                    "yellowcode: the items the opening of the form moved are not laid out: {why}"
                );
                None
            }
            moved => moved?,
        }
    {
        static_move_pre = res.diff_pre;
        static_moved_names = res.moved_names;
        active_elements_layout = Some((res.elements, res.layout));
    }
    pre = if static_moved_names.is_empty() {
        super::hippo::with_titles(&pre, &title_pre)
    } else {
        super::hippo::with_titles(&pre, &filter_hippo_items(&title_pre, &static_moved_names))
    };
    pre.push_str(&changed_lists.pre);
    let radio = radio_nodes(
        cfg,
        ex,
        &form,
        &spec.desc.items,
        &described_id,
        &changed_lists,
        &Default::default(),
        pictures,
        &rights,
    )?;
    pre = radio.others(&pre) + &radio.pre;
    pre.push_str(&member_pre);
    pre.push_str(&choice_pre);
    if !picture_pre.is_empty() {
        let layout = match &opened {
            Some((_, l)) => l.clone(),
            None => opening_layout_with(cfg, ex, &described_id, pictures, &rights, &options)?.1,
        };
        let laid: String = picture_pre
            .split_inclusive("</hlfl:item>")
            .filter(|item| {
                item.strip_prefix("<hlfl:item name=\"")
                    .and_then(|r| r.split('"').next())
                    .is_some_and(|name| layout.contains(&format!("<hlfl:item name=\"{name}\"")))
            })
            .collect();
        pre.push_str(&laid);
    }
    member_picture_manifests(
        &picture_elchs.replace("<lf:pic ", "<hlfl:pic "),
        pictures,
        &mut bar_picmnf,
    );
    let mut hyper_post = String::new();
    for (name, _, link) in &hyperlinks {
        let mut n = String::new();
        escape(name, &mut n);
        pre.push_str(&format!(
            "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"{link}\"/></hlfl:item>"
        ));
        hyper_post.push_str(&format!(
            "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e skip=\"{link}\"/></hlfl:elem></hlfl:item>"
        ));
    }
    let mut post = match &opened {
        Some((_, layout)) => {
            let marked: Vec<_> = off
                .iter()
                .filter(|(n, w)| *w != "readOnly" || !rights.readonly_items.contains(n))
                .cloned()
                .collect();
            super::hippo::read_only_post(layout, &marked)
        }
        None => String::new(),
    };
    post.push_str(&read_only_post);
    post = radio.others(&post) + &radio.post;
    merge_nodes(&mut post, &fields_post, true);
    post.push_str(&hyper_post);
    if let Some(v) = form.form.retitled_commands()
        && let Some(commands) = v
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
    {
        let base = match &opened {
            Some(o) => Some(o.clone()),
            None => opening_layout_with(cfg, ex, &described_id, pictures, &rights, &options).ok(),
        };
        if let Some((elements, layout)) = base {
            super::command_layout::retitled(
                commands,
                &[&all_items],
                &elements,
                &layout,
                &mut pre,
                &mut post,
            );
        }
    }
    let eff_opened = active_elements_layout.as_ref().or(opened.as_ref());
    if created_any && let Some((elements, layout)) = eff_opened {
        let (settings, settings_post) = platform_settings_layout(&elchs, elements, layout);
        let (p, q) = created_field_layouts(
            cfg,
            &described_id,
            &elchs,
            elements,
            layout,
            &super::created::created_field_titles(&form),
            &Default::default(),
        );
        let before_created = pre.len();
        pre.push_str(&settings);
        pre.push_str(&p);
        post.push_str(&settings_post);
        post.push_str(&q);
        let unseen = hidden_with(cfg, ex, &described_id, elements, &rights, &options);
        let (p, q, body_pics) = created_body_layout(
            ex,
            &form,
            cfg,
            &described_id,
            &elchs,
            elements,
            layout,
            &pre,
            pictures,
            true,
            &unseen,
            &[],
            true,
            &Default::default(),
        )?;
        let (p, table_post) = super::hippo::split_table_post(&p);
        pre.push_str(&p);
        if let Some(with) = settings_in_group(&settings, &pre[before_created..], elements) {
            pre.replace_range(
                before_created..,
                with.strip_prefix(settings.as_str()).unwrap_or(&with),
            );
        }
        let was = opened.as_ref().map_or(elements, |(e, _)| e);
        let submenus = super::created::submenu_names(&all_items);
        match super::created_place::placed(
            &pre[before_created..],
            &elchs,
            elements,
            layout,
            was,
            &submenus,
        ) {
            Ok(Some(placed)) => pre.replace_range(before_created.., &placed),
            Ok(None) => {}
            Err(what) => eprintln!("yellowcode: a form is laid out inexactly: {what}"),
        }
        post.push_str(&q);
        post.push_str(&table_post);
        bar_picmnf.push_str(&body_pics);
    }
    if created_any {
        let layout = eff_opened.map_or("", |(_, l)| l.as_str());
        let (p, q, pics) = super::created::created_bar_layout(
            ex,
            &form,
            &all_items,
            spec.desc.auto_command_bar.as_ref().map(|b| b.name.as_str()),
            layout,
            &pre,
            0,
            true,
            pictures,
        )?;
        super::created::push_into_bars(&mut pre, &p, &all_items);
        post.push_str(&q);
        bar_picmnf.push_str(&pics);
    }
    if !static_move_pre.is_empty() {
        pre.push_str(&static_move_pre);
    }
    if !bar_picmnf.is_empty() {
        if user_generated
            .as_ref()
            .is_some_and(|g| !g.picmnf.is_empty())
        {
            return Err(QueryError::Unobserved(
                "the manifests of the pictures of the buttons the code added with those of the user settings".into(),
            ));
        }
        out.insert_str(picmnf_at, &format!("<picmnf>{bar_picmnf}</picmnf>"));
    }
    for s in element_settings
        .iter()
        .filter(|s| {
            s.form_id.eq_ignore_ascii_case(&form_id) && s.representation.as_deref() == Some("Tree")
        })
        .filter(|s| spec.desc.find(&s.element).is_some())
    {
        let mut name = String::new();
        escape(&s.element, &mut name);
        pre.push_str(&format!(
            "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"hlfl:Table\" repres=\"Tree\"/></hlfl:item>"
        ));
        post.push_str(&format!(
            "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"hlfl:Table\" initTreeView=\"NoExpand\"/></hlfl:item>"
        ));
    }
    if code_set_title.is_none() {
        post.push_str(&form_read_only);
    }
    if let Some(title) = &code_set_title {
        post.push_str("<hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e");
        if !form_read_only.is_empty() {
            post.push_str(&format!(" readOnly=\"{}\"", form.form.read_only()));
        }
        post.push_str("><hlfl:title>");
        escape(title, &mut post);
        post.push_str("</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>");
    }
    if let Some(g) = &user_generated {
        if !pre.is_empty() || !post.is_empty() {
            return Err(QueryError::Unobserved(
                "the settings form of a report with its layout changed by its opening".into(),
            ));
        }
        out.push_str("<hippo>");
        out.push_str(&g.hippo());
        out.push_str("</hippo>");
    } else if !pre.is_empty() || !post.is_empty() {
        out.push_str("<hippo>");
        if !pre.is_empty() {
            out.push_str("<key>");
            out.push_str(&super::dcs::patch_key(&pre, &post));
            out.push_str("</key><pre>");
            out.push_str(&pre);
            out.push_str("</pre>");
        }
        if !post.is_empty() {
            out.push_str("<post>");
            out.push_str(&post);
            out.push_str("</post>");
        }
        out.push_str("</hippo>");
        form.note_layout(&pre);
    }
    if t.generated != Some(super::generated::GenKind::ReportVariant) {
        el(&mut out, "securityInfo", SECURITY_INFO);
    }
    out.push_str("</response>");
    for l in &lists {
        if let Some(v) = form.form.attribute(&l.attr) {
            crate::items::settle_list(ex, &v)
                .map_err(|e| QueryError::Code(crate::proto::exc_text(&ex.call_error(e))))?;
        }
    }
    let counters = opening_counters(&form.form);
    if !open_list_entries.is_empty() {
        for entry in &mut open_list_entries {
            if let Some(l) = lists
                .iter()
                .find(|l| l.attr.eq_ignore_ascii_case(&entry.name))
            {
                entry.initial_order = l.user_order.borrow().clone();
            }
        }
        open_list_map()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                open_list_key(&fid, &form),
                OpenListContext {
                    desc: spec.desc.clone(),
                    form_text: form_text.clone(),
                    form_guid: t.form_id,
                    generated: t.generated.is_some(),
                    lists: open_list_entries,
                },
            );
    }
    Ok((
        out,
        Opened {
            opening_ce: ce,
            settings_key: Some(settings_key(&spec.name, &form.form)),
            rights,
            fid,
            form_id,
            form,
            descr: descr.into(),
            lists,
            counters,
            properties: described_props,
            writes: std::cell::Cell::new(0),
            added_lines: Default::default(),
            spec_items: spec
                .desc
                .auto_command_bar
                .iter()
                .chain(spec.desc.items.iter())
                .cloned()
                .collect(),
            created_base,
            main: spec
                .desc
                .attributes
                .iter()
                .find(|a| a.main)
                .map(|a| a.name.clone()),
            constants: main_kind
                == Some(form_model::TypeKind::Other("cfg:ConstantsSet".to_string())),
            owner: (!t.common()).then_some(t.object.id),
            source: t.source.to_vec(),
            dd: std::cell::RefCell::new(String::new()),
            methods: {
                let (mut ctx, mut woc) = server_methods(&spec);
                for em in spec.ext_modules() {
                    let (ectx, ewoc) = module_server_methods(em);
                    ctx.extend(ectx);
                    woc.extend(ewoc);
                }
                let names = |l: Vec<Method>| l.into_iter().map(|m| m.name).collect();
                (names(ctx), names(woc))
            },
        },
    ))
}

struct KeyParameter {
    name: String,
    value: Value,
    described: String,
    ty: super::descr::FieldType,
    place: usize,
}

pub(crate) fn opening_layout(
    cfg: &Configuration,
    form_id: &str,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Option<(String, String)> {
    opening_layout_or_why(cfg, form_id, pictures).ok()
}

fn opening_layout_or_why(
    cfg: &Configuration,
    form_id: &str,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<(String, String), QueryError> {
    let role_form = common_of_role(cfg, form_id);
    let form_id = role_form.as_deref().unwrap_or(form_id);
    let elements = super::elements::elements(cfg, form_id).map_err(|e| match e {
        DescrError::Unobserved(w) => QueryError::Unobserved(w),
        DescrError::UnknownForm => QueryError::Unobserved("the elements of an unknown form".into()),
    })?;
    let mut hidden = super::elements::user_hidden(cfg, form_id);
    hidden.extend(super::elements::bar_hidden(cfg, form_id));
    let titles = super::elements::field_titles(cfg, form_id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden: &hidden,
        cfg,
        id: form_id,
        pictures,
    };
    let layout = super::hippo::layouter(&elements, &form).map_err(QueryError::Unobserved)?;
    Ok((elements, layout))
}

pub(crate) fn opening_layout_in(
    cfg: &Configuration,
    ex: &mut Execution,
    form_id: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    rights: &super::rights::FormRights,
) -> Result<(String, String), QueryError> {
    let params = super::fo::params_of_query(cfg, ex, &[]);
    opening_layout_with(cfg, ex, form_id, pictures, rights, &params)
}

fn opening_layout_with(
    cfg: &Configuration,
    ex: &mut Execution,
    form_id: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    rights: &super::rights::FormRights,
    params: &Value,
) -> Result<(String, String), QueryError> {
    let role_form = common_of_role(cfg, form_id);
    let form_id = role_form.as_deref().unwrap_or(form_id);
    let elements =
        super::elements::elements_with(cfg, form_id, &Vec::new(), rights).map_err(|e| match e {
            DescrError::Unobserved(w) => QueryError::Unobserved(w),
            DescrError::UnknownForm => {
                QueryError::Unobserved("the elements of an unknown form".into())
            }
        })?;
    let hidden = hidden_with(cfg, ex, form_id, &elements, rights, params);
    let titles = super::elements::field_titles(cfg, form_id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden: &hidden,
        cfg,
        id: form_id,
        pictures,
    };
    let layout = super::hippo::layouter_with_rights(&elements, &form, rights)
        .map_err(QueryError::Unobserved)?;
    Ok((elements, layout))
}

pub(super) fn layout_with_lists(
    cfg: &Configuration,
    ex: &mut Execution,
    o: &Opened,
    elements: &str,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Option<String> {
    let elements = elements.trim_start_matches('\u{feff}');
    let mut now = elements.to_string();
    super::call::put_radio_lists(ex, &o.form, &o.spec_items, &mut now).ok()?;
    if now == elements {
        return None;
    }
    let form_id = o.described(cfg);
    let hidden = unseen_in(cfg, ex, &form_id, elements, &o.rights);
    live_layout_with(cfg, &form_id, &now, &[], &hidden, pictures, &o.rights)
        .map(|(_, layout)| layout)
        .ok()
}

pub(super) fn unseen_in(
    cfg: &Configuration,
    ex: &mut Execution,
    form_id: &str,
    elements: &str,
    rights: &super::rights::FormRights,
) -> std::collections::BTreeSet<String> {
    let role_form = common_of_role(cfg, form_id);
    let form_id = role_form.as_deref().unwrap_or(form_id);
    let params = super::fo::params_of_query(cfg, ex, &[]);
    hidden_with(cfg, ex, form_id, elements, rights, &params)
}

pub(super) fn hidden_with(
    cfg: &Configuration,
    ex: &mut Execution,
    form_id: &str,
    elements: &str,
    rights: &super::rights::FormRights,
    params: &Value,
) -> std::collections::BTreeSet<String> {
    let mut hidden = super::fo::hidden(cfg, ex, form_id, params);
    hidden.extend(super::elements::user_hidden_with(cfg, form_id, rights));
    hidden.extend(super::elements::bar_hidden(cfg, form_id));
    hidden.extend(super::fo::hidden_commands(
        cfg, ex, elements, params, &hidden,
    ));
    hidden
}

fn report_user_items(
    cfg: &Configuration,
    app: &Application,
    report: &str,
    form_id: &str,
    o: &super::sysform_report::Opening,
) -> Result<Option<super::dcs::Generated>, QueryError> {
    let schema = super::report_cd::schema_xml(app, report)?.ok_or_else(|| {
        QueryError::Unobserved("the settings form of a report without a main schema".into())
    })?;
    if !super::report_fields::fields_read(cfg, &schema) {
        return Ok(None);
    }
    let items = super::sysform_report::user_items(cfg, o, &schema)?;
    let elements = super::elements::elements(cfg, form_id).map_err(|e| {
        QueryError::Unobserved(format!("the items of the settings form of a report: {e:?}"))
    })?;
    super::dcs::generate(
        cfg,
        &super::dcs::Composer {
            form_id,
            data_ids: &super::dcs::REPORT_COMPOSER,
            data_name: "ОТЧЕТ.SETTINGSCOMPOSER",
        },
        &items,
        &elements,
    )
    .map(Some)
}

#[allow(clippy::too_many_arguments)]
fn opening_variant_quick_items(
    app: &Application,
    ex: &mut Execution,
    cfg: &Configuration,
    spec: &FormSpec,
    form: &ServerForm,
    form_id: &str,
    md_form: brace::Guid,
    form_text: &str,
    quick_items: &[super::dlist::QuickItems],
) -> Result<String, QueryError> {
    let mut out = String::new();
    for a in spec
        .desc
        .attributes
        .iter()
        .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
    {
        let Some(table) = super::dlist::table_id(&spec.desc.items, &a.name) else {
            continue;
        };
        if (form.form.attribute(&a.name)).is_some_and(|l| crate::items::list_settings_refused(&l)) {
            continue;
        }
        let Some(loaded) = super::dlist::loaded_user_settings(
            app,
            ex,
            cfg,
            &spec.name,
            &form.form.purpose(),
            md_form,
            &spec.desc.items,
            form_text,
            &a.name,
        ) else {
            continue;
        };
        let attr = super::dlist::list_attr(form_text, &a.name);
        let Some(main) = attr.main_table.as_deref() else {
            continue;
        };
        super::list_quick::note_variant(&form.form, table, &loaded.all);
        let list = super::list_quick::ListOf {
            table,
            form: md_form,
            attr: &a.name,
            main,
            quick_shown: quick_items.iter().any(|q| q.data_path == a.name),
        };
        let Some(made) =
            super::list_quick::rebuild(cfg, ex, &form.form, form_id, None, &list, false)?
        else {
            continue;
        };
        if !made.elchs.is_empty() && super::created::created_count(form) > 0 {
            return Err(QueryError::Unobserved(
                "the quick user settings of a variant of a list on a form whose code created items"
                    .into(),
            ));
        }
        out.push_str(&made.elchs);
    }
    Ok(out)
}

fn replay_elchs_parents<'a>(
    changes: &[roxmltree::Node<'a, 'a>],
) -> (
    std::collections::HashMap<&'a str, &'a str>,
    std::collections::HashMap<&'a str, Vec<&'a str>>,
) {
    let mut parent_of: std::collections::HashMap<&'a str, &'a str> =
        std::collections::HashMap::new();
    let mut children_of: std::collections::HashMap<&'a str, Vec<&'a str>> =
        std::collections::HashMap::new();
    for c in changes {
        match c.attribute("type") {
            Some("0") => {
                let (Some(id), Some(pid)) = (c.attribute("id"), c.attribute("pid")) else {
                    continue;
                };
                let aid = c.attribute("aid").unwrap_or("0");
                parent_of.insert(id, pid);
                let kids = children_of.entry(pid).or_default();
                if aid != "0"
                    && let Some(pos) = kids.iter().position(|x| *x == aid)
                {
                    kids.insert(pos, id);
                } else {
                    kids.push(id);
                }
            }
            Some("2") => {
                let (Some(id), Some(pid)) = (c.attribute("id"), c.attribute("pid")) else {
                    continue;
                };
                let aid = c.attribute("aid").unwrap_or("0");
                if let Some(old_pid) = parent_of.insert(id, pid)
                    && let Some(old_kids) = children_of.get_mut(old_pid)
                    && let Some(pos) = old_kids.iter().position(|x| *x == id)
                {
                    old_kids.remove(pos);
                }
                let kids = children_of.entry(pid).or_default();
                if aid != "0"
                    && let Some(pos) = kids.iter().position(|x| *x == aid)
                {
                    kids.insert(pos, id);
                } else if aid != "0" {
                    kids.insert(0, id);
                } else {
                    kids.push(id);
                }
            }
            _ => {}
        }
    }
    (parent_of, children_of)
}

fn platform_settings_layout(elchs: &str, elements: &str, layout: &str) -> (String, String) {
    if elchs.contains("<lf:elemcs type=\"2\"") {
        return Default::default();
    }
    super::hippo::created_user_settings_layout(elchs, elements, layout).unwrap_or_default()
}

fn settings_in_group(settings: &str, body: &str, elements: &str) -> Option<String> {
    let start = "<hlfl:item name=\"";
    let name = settings.strip_prefix(start)?.split_once("#richGroup\"")?.0;
    let doc = xml_tree::parse(elements.trim_start_matches('\u{feff}')).ok()?;
    let esc = |n: &str| {
        let mut out = String::new();
        super::xml::escape(n, &mut out);
        out
    };
    let outer = esc(doc
        .descendants()
        .find(|n| {
            n.tag_name().name() == "group" && n.attribute("name").is_some_and(|n| esc(n) == name)
        })?
        .parent()?
        .attribute("name")?);
    let at = body.find(&format!("{start}{outer}\" create=\"true\""))?;
    let at = item_end(body, at);
    let (_, rest) = settings.split_once("<hlfl:elem ")?;
    let head = format!(
        "{start}{name}#richGroup\" create=\"true\"><hlfl:parent>{outer}</hlfl:parent><hlfl:elem "
    );
    Some(format!("{}{head}{rest}{}", &body[..at], &body[at..]))
}

fn created_field_layouts(
    cfg: &Configuration,
    form_id: &str,
    elchs: &str,
    elements: &str,
    layout: &str,
    titles: &[(String, String)],
    given: &std::collections::HashSet<String>,
) -> (String, String) {
    let wrapped = format!(
        "<elchs xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{elchs}</elchs>"
    );
    let Ok(doc) = xml_tree::parse(&wrapped) else {
        return Default::default();
    };
    let Ok(els) = xml_tree::parse(elements.trim_start_matches('\u{feff}')) else {
        return Default::default();
    };
    let (mut pre, mut post) = (String::new(), String::new());
    let changes: Vec<_> = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .collect();
    let (final_parent, _) = replay_elchs_parents(&changes);
    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        let (Some(id), Some(name), Some(orig_pid)) =
            (c.attribute("id"), c.attribute("name"), c.attribute("pid"))
        else {
            continue;
        };
        let pid = final_parent.get(id).copied().unwrap_or(orig_pid);
        if changes
            .iter()
            .any(|x| x.attribute("type") == Some("0") && x.attribute("id") == Some(pid))
        {
            continue;
        }
        let Some(field) = changes
            .iter()
            .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
            .filter_map(|x| x.children().find(|f| f.tag_name().name() == "field"))
            .find(|f| f.attribute("kind").is_some())
        else {
            continue;
        };
        let holder = els.descendants().find(|n| {
            n.attribute("id") == Some(pid)
                && n.attribute("name").is_some()
                && !n.ancestors().any(|a| a.tag_name().name() == "predefined")
        });
        let group = if pid == "0" {
            Some("$scrl")
        } else {
            holder.and_then(|n| n.attribute("name"))
        };
        let table = holder
            .filter(|_| pid != "0")
            .and_then(super::hippo::TableData::of);
        let Some(group) = group else {
            continue;
        };
        let content = format!("{group}#content");
        let laid = |n: &str| given.contains(n) || layout.contains(&format!("name=\"{n}\""));
        let parent = if laid(&content) {
            content
        } else if laid(group) {
            group.to_string()
        } else {
            continue;
        };
        let text = &wrapped[field.range()];
        let text = text.replacen(
            "<lf:field ",
            &format!("<lf:field id=\"{id}\" name=\"{name}\" "),
            1,
        );
        let representation = changes
            .iter()
            .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
            .flat_map(|x| x.descendants())
            .filter(|d| d.tag_name().name() == "inputData")
            .find_map(|d| d.attribute("choiceBtnRepresentation"));
        let text = match representation {
            Some(r) => text.replacen(
                "<lf:inputData",
                &format!("<lf:inputData choiceBtnRepresentation=\"{r}\""),
                1,
            ),
            None => text,
        };
        let data = [
            "<lf:inputData",
            "<lf:textData",
            "<lf:checkData",
            "<lf:imageData",
            "<lf:radioData",
        ]
        .into_iter()
        .find(|d| text.contains(d))
        .unwrap_or("<lf:inputData");
        let menu = format!(
            "<lf:predefined><lf:contextMenuRef id=\"0\" name=\"{name}КонтекстноеМеню\"/></lf:predefined>{data}"
        );
        let text = text.replacen(data, &menu, 1);
        if let Some((p, q)) =
            super::hippo::created_field(&text, &parent, cfg, form_id, titles, table)
        {
            pre.push_str(&p);
            post.push_str(&q);
        }
    }
    (pre, post)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn added_items_layout(
    ex: &mut Execution,
    form: &crate::ServerForm,
    cfg: &Configuration,
    form_id: &str,
    elchs: &str,
    titles: &[(String, String)],
    (elements, layout): (&str, &str),
    pictures: &std::collections::BTreeMap<String, String>,
    hidden: &std::collections::BTreeSet<String>,
    given: &std::collections::HashSet<String>,
) -> Result<(String, String, String), QueryError> {
    let (mut pre, mut post) =
        created_field_layouts(cfg, form_id, elchs, elements, layout, titles, given);
    let (p, q, manifests) = created_body_layout(
        ex, form, cfg, form_id, elchs, elements, layout, &pre, pictures, true, hidden, titles,
        false, given,
    )?;
    let (p, table_post) = super::hippo::split_table_post(&p);
    pre.push_str(&p);
    post.push_str(&q);
    post.push_str(&table_post);
    Ok((pre, post, manifests))
}

fn move_described_columns<'n>(
    out: &mut String,
    made: &[(&str, &str, &str, roxmltree::Node, Option<&str>)],
    final_children: &std::collections::HashMap<&str, Vec<&str>>,
    described: &dyn Fn(&str) -> Option<roxmltree::Node<'n, 'n>>,
    laid: &dyn Fn(&str) -> bool,
) {
    for (id, _, name, _, _) in made
        .iter()
        .filter(|(_, _, _, _, kind)| *kind == Some("ColumnGroup"))
    {
        let mut n = String::new();
        super::xml::escape(name, &mut n);
        let Some(at) = out.find(&format!("<hlfl:item name=\"{n}\" create=\"true\">")) else {
            continue;
        };
        let mut after = item_end(out, at);
        for child in final_children.get(id).into_iter().flatten() {
            if let Some((_, _, own, _, _)) = made.iter().find(|m| m.0 == *child) {
                let mut own_n = String::new();
                super::xml::escape(own, &mut own_n);
                for item in [own_n.clone(), format!("{own_n}КонтекстноеМеню")] {
                    if let Some(p) =
                        out.find(&format!("<hlfl:item name=\"{item}\" create=\"true\">"))
                    {
                        after = after.max(item_end(out, p));
                    }
                }
                continue;
            }
            let Some(column) = described(child)
                .and_then(|c| c.attribute("name"))
                .filter(|c| laid(c))
            else {
                continue;
            };
            let mut c = String::new();
            super::xml::escape(column, &mut c);
            let item =
                format!("<hlfl:item name=\"{c}\"><hlfl:parent>{n}</hlfl:parent></hlfl:item>");
            out.insert_str(after, &item);
            after += item.len();
        }
    }
}

fn item_end(text: &str, at: usize) -> usize {
    text[at..]
        .find("</hlfl:item><hlfl:item name=")
        .map_or(text.len(), |e| at + e + "</hlfl:item>".len())
}

fn tooltip_after(changes: &[roxmltree::Node], id: &str, text: &str) -> Option<String> {
    let mut attrs: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    let mut data: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    let mut parts: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    let mut events: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    let mut any = false;
    for w in changes
        .iter()
        .filter(|c| c.attribute("type") == Some("3") && c.attribute("id") == Some(id))
        .filter_map(|c| c.children().find(|f| f.is_element()))
    {
        any = true;
        attrs.extend(w.attributes().map(|a| (a.name(), a.value())));
        for c in w.children().filter(|c| c.is_element()) {
            if c.tag_name().name() == "textData" {
                data.extend(c.attributes().map(|a| (a.name(), a.value())));
                for e in c.children().filter(|e| e.is_element()) {
                    events.insert(
                        e.attribute("id").unwrap_or(e.tag_name().name()),
                        &text[e.range()],
                    );
                }
            } else {
                parts.insert(c.tag_name().name(), &text[c.range()]);
            }
        }
    }
    if !any {
        return None;
    }
    let mut out = String::new();
    for (k, v) in attrs.iter().filter(|(k, _)| !matches!(**k, "org" | "kind")) {
        out.push_str(&format!(" {k}=\"{v}\""));
    }
    out.push('>');
    for tag in ["txtClr", "fnt", "title", "tooltip"] {
        out.push_str(parts.get(tag).unwrap_or(&""));
    }
    out.push_str("<lf:textData");
    for (k, v) in &data {
        out.push_str(&format!(" {k}=\"{v}\""));
    }
    out.push('>');
    out.extend(events.values().copied());
    out.push_str("</lf:textData></lf:extTooltip>");
    Some(out)
}

fn with_changed_looks<'e>(
    elements: &'e str,
    changes: roxmltree::Node<'_, '_>,
) -> std::borrow::Cow<'e, str> {
    let lf = |n: roxmltree::Node<'_, '_>, name: &str| n.tag_name().name() == name;
    let given: std::collections::BTreeMap<&str, &str> = changes
        .children()
        .filter(|c| c.attribute("type") == Some("3"))
        .filter_map(|c| {
            let data = c
                .children()
                .find(|g| lf(*g, "group"))?
                .children()
                .find(|d| lf(*d, "usualData"))?;
            Some((c.attribute("id")?, data.attribute("repres")?))
        })
        .collect();
    if given.is_empty() {
        return elements.into();
    }
    let text = elements.trim_start_matches('\u{feff}');
    let Ok(els) = xml_tree::parse(text) else {
        return elements.into();
    };
    let mut places: Vec<(std::ops::Range<usize>, &str, bool)> = els
        .descendants()
        .filter(|g| lf(*g, "group"))
        .filter_map(|g| {
            let repres = given.get(g.attribute("id")?)?;
            let data = g.children().find(|d| lf(*d, "usualData"))?;
            Some((data.range(), *repres, data.attribute("repres").is_some()))
        })
        .collect();
    places.sort_by_key(|(range, ..)| std::cmp::Reverse(range.start));
    let mut out = text.to_string();
    for (range, repres, there) in places {
        let tag = &out[range.clone()];
        let changed = if there {
            tag.split_once(" repres=\"").and_then(|(head, rest)| {
                let (_, tail) = rest.split_once('"')?;
                Some(format!("{head} repres=\"{repres}\"{tail}"))
            })
        } else {
            Some(tag.replacen(
                "<lf:usualData",
                &format!("<lf:usualData repres=\"{repres}\""),
                1,
            ))
        };
        if let Some(changed) = changed {
            out.replace_range(range, &changed);
        }
    }
    out.into()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn created_body_layout(
    ex: &mut Execution,
    form: &crate::ServerForm,
    cfg: &Configuration,
    form_id: &str,
    elchs: &str,
    elements: &str,
    layout: &str,
    pre_so_far: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    fields_of_empty_groups: bool,
    hidden: &std::collections::BTreeSet<String>,
    titles: &[(String, String)],
    opening: bool,
    given: &std::collections::HashSet<String>,
) -> Result<(String, String, String), QueryError> {
    let wrapped = format!(
        "<elchs xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{elchs}</elchs>"
    );
    let Ok(doc) = xml_tree::parse(&wrapped) else {
        return Ok(Default::default());
    };
    let elements = &with_changed_looks(elements, doc.root_element());
    let Ok(els) = xml_tree::parse(elements.trim_start_matches('\u{feff}')) else {
        return Ok(Default::default());
    };
    let changes: Vec<_> = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .collect();
    let (final_parent, final_children) = replay_elchs_parents(&changes);
    let in_form = |name: &str| given.contains(name) || layout.contains(&format!("name=\"{name}\""));
    let laid = |name: &str| {
        in_form(name) || pre_so_far.contains(&format!("name=\"{name}\" create=\"true\""))
    };
    let described = |id: &str| {
        els.descendants().find(|n| {
            n.attribute("id") == Some(id)
                && n.attribute("name").is_some()
                && !n.ancestors().any(|a| a.tag_name().name() == "predefined")
        })
    };

    let final_kind = |id: &str| -> Option<&str> {
        changes
            .iter()
            .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
            .filter_map(|x| x.children().find(|f| f.is_element()))
            .filter_map(|e| e.attribute("kind"))
            .next_back()
    };

    let created_group_ids: std::collections::HashSet<&str> = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("0"))
        .filter_map(|c| c.attribute("id"))
        .filter(|&id| {
            changes
                .iter()
                .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
                .find_map(|x| x.children().find(|f| f.is_element()))
                .is_some_and(|w| {
                    let k = final_kind(id).or_else(|| w.attribute("kind"));
                    w.attribute("org") != Some("AutoGenerated")
                        && (w.tag_name().name() == "group"
                            && matches!(k, Some("UsualGroup" | "Pages" | "Page" | "ColumnGroup"))
                            || w.tag_name().name() == "table")
                })
        })
        .collect();

    let mut ctx_menus: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut ctx_menu_order: Vec<String> = Vec::new();
    for n in els.descendants() {
        if matches!(n.tag_name().name(), "contextMenu" | "contextMenuRef")
            && let (Some(id), Some(name)) = (n.attribute("id"), n.attribute("name"))
            && ctx_menus.insert(id.to_string(), name.to_string()).is_none()
        {
            ctx_menu_order.push(id.to_string());
        }
    }
    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        let (Some(id), Some(name)) = (c.attribute("id"), c.attribute("name")) else {
            continue;
        };
        let Some(whole) = changes
            .iter()
            .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
            .find_map(|x| x.children().find(|f| f.is_element()))
        else {
            continue;
        };
        if whole.attribute("org") == Some("AutoGenerated") {
            continue;
        }
        if matches!(
            whole.tag_name().name(),
            "field" | "decoration" | "table" | "addition"
        ) && let Ok(num) = id.parse::<i32>()
        {
            let cm_id = (num + 1).to_string();
            if ctx_menus
                .insert(cm_id.clone(), format!("{name}КонтекстноеМеню"))
                .is_none()
            {
                ctx_menu_order.push(cm_id);
            }
        }
    }
    let in_ctx_menu = |start_pid: &str| -> bool {
        let mut cur = start_pid;
        for _ in 0..32 {
            if ctx_menus.contains_key(cur) {
                return true;
            }
            let Some(&up) = final_parent.get(cur) else {
                return false;
            };
            cur = up;
        }
        false
    };

    let mut created_titles = titles.to_vec();
    created_titles.extend(super::created::created_field_titles(form));
    created_titles.extend(super::elements::field_titles(cfg, form_id));
    let mut made: Vec<(&str, &str, &str, roxmltree::Node, Option<&str>)> = Vec::new();
    let mut body_buttons: Vec<(&str, &str, &str)> = Vec::new();
    let mut ctx_menu_nodes: std::collections::HashMap<&str, (&str, &str, Option<&str>)> =
        std::collections::HashMap::new();
    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        let (Some(id), Some(name), Some(orig_pid)) =
            (c.attribute("id"), c.attribute("name"), c.attribute("pid"))
        else {
            continue;
        };
        let pid = final_parent.get(id).copied().unwrap_or(orig_pid);
        let Some(whole) = changes
            .iter()
            .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
            .find_map(|x| x.children().find(|f| f.is_element()))
        else {
            continue;
        };
        if whole.attribute("org") == Some("AutoGenerated") {
            continue;
        }
        let kind = final_kind(id).or_else(|| whole.attribute("kind"));
        if in_ctx_menu(pid) {
            let tag = whole.tag_name().name();
            if tag == "button" || (tag == "group" && matches!(kind, Some("Popup" | "ButtonGroup")))
            {
                ctx_menu_nodes.insert(id, (tag, name, kind));
            }
            continue;
        }
        match whole.tag_name().name() {
            "group" if matches!(kind, Some("UsualGroup" | "Pages" | "Page" | "ColumnGroup")) => {
                made.push((id, pid, name, whole, kind));
            }
            "decoration" | "table" => {
                made.push((id, pid, name, whole, kind));
            }
            "field"
                if created_group_ids.contains(pid)
                    || (fields_of_empty_groups
                        && (if pid == "0" {
                            Some("$scrl")
                        } else {
                            described(pid).and_then(|g| g.attribute("name"))
                        })
                        .is_some_and(|g| !in_form(g) && !in_form(&format!("{g}#content")))) =>
            {
                made.push((id, pid, name, whole, kind));
            }
            "button"
                if matches!(
                    kind,
                    Some("UsualButton" | "Hyperlink" | "CommandBarButton" | "CommandBarHyperlink")
                ) && !super::call::made_button(form, name)
                    .is_some_and(|(in_bar, ..)| in_bar) =>
            {
                body_buttons.push((id, pid, name));
            }
            _ => {}
        }
    }
    let mut marks = body_buttons.clone();
    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        let (Some(id), Some(name)) = (c.attribute("id"), c.attribute("name")) else {
            continue;
        };
        if !super::call::made_button(form, name)
            .is_some_and(|(in_bar, _, command)| in_bar && command.is_some())
        {
            continue;
        }
        let bar = std::iter::successors(final_parent.get(id).copied(), |up| {
            final_parent.get(*up).copied().or_else(|| {
                described(up)?
                    .ancestors()
                    .skip(1)
                    .find_map(|a| a.attribute("id"))
            })
        })
        .take(32)
        .find(|up| {
            described(up).is_some_and(|g| {
                g.tag_name().name() == "group" && g.attribute("kind") == Some("CommandBar")
            })
        });
        if let Some(bar) = bar
            && !marks.iter().any(|(_, pid, _)| *pid == bar)
        {
            marks.push((id, bar, name));
        }
    }
    if made.is_empty() && marks.is_empty() && ctx_menu_nodes.is_empty() {
        return Ok(Default::default());
    }
    let ordered_children = |pid: &str| -> Vec<usize> {
        let mut out = Vec::new();
        if let Some(order) = final_children.get(pid) {
            for cid in order {
                if let Some(k) = made
                    .iter()
                    .position(|(id, p, _, _, _)| id == cid && *p == pid)
                {
                    out.push(k);
                }
            }
        }
        for (k, (_, p, _, _, _)) in made.iter().enumerate() {
            if *p == pid && !out.contains(&k) {
                out.push(k);
            }
        }
        out
    };
    fn button_mark(buttons: &[(&str, &str, &str)], group: &str) -> Option<String> {
        buttons
            .iter()
            .any(|(_, pid, _)| *pid == group)
            .then(|| "<lf:codeButton/>".to_string())
    }
    fn subtree(
        wrapped: &str,
        made: &[(&str, &str, &str, roxmltree::Node, Option<&str>)],
        final_children: &std::collections::HashMap<&str, Vec<&str>>,
        tooltips: &std::collections::HashMap<String, String>,
        buttons: &[(&str, &str, &str)],
        at: usize,
    ) -> String {
        let (id, _, name, whole, kind) = made[at];
        let text = &wrapped[whole.range()];
        let tag = whole.tag_name().name();
        let mut n = String::new();
        super::xml::escape(name, &mut n);
        let mut out = text.replacen(
            &format!("<lf:{tag} "),
            &format!("<lf:{tag} id=\"{id}\" name=\"{n}\" "),
            1,
        );
        if let Some(k) = kind
            && whole.attribute("kind") != Some(k)
        {
            out = set_xml_attr_on_root(&out, "kind", k);
        }
        if tag == "group" && kind == Some("UsualGroup") && !out.contains("<lf:usualData") {
            let close = format!("</lf:{tag}>");
            if let Some(pos) = out.rfind(&close) {
                out.insert_str(pos, "<lf:usualData/>");
            } else if out.ends_with("/>") {
                let end = out.len() - 2;
                out.replace_range(end.., "><lf:usualData/></lf:group>");
            }
        }
        if tag == "table" {
            let at = id.parse::<i64>().unwrap_or(0);
            let mut menu = format!(
                "<lf:predefined><lf:contextMenu id=\"{}\" name=\"{n}КонтекстноеМеню\" kind=\"ContextMenu\"/></lf:predefined>",
                at + 1
            );
            if !out.contains("<v8:Type>v8:ValueListType</v8:Type>") {
                menu.push_str(&format!(
                    "<lf:predefined><lf:viewStatusRepresentationRef id=\"{}\" name=\"{n}СостояниеПросмотра\"/></lf:predefined>",
                    at + 7
                ));
            }
            match out.rfind("</lf:table>") {
                Some(at) => out.insert_str(at, &menu),
                None => {
                    let end = out.len() - 2;
                    out.replace_range(end.., &format!(">{menu}</lf:table>"));
                }
            }
        }
        if tag == "decoration" {
            let named = format!("name=\"{n}РасширеннаяПодсказка\"");
            let tip = match tooltips.get(id) {
                Some(t) => format!("<lf:extTooltip id=\"0\" {named} kind=\"Label\"{t}"),
                None => format!("<lf:extTooltipRef id=\"0\" {named}/>"),
            };
            for data_tag in ["<lf:textData", "<lf:pictureData"] {
                if out.contains(data_tag) {
                    let menu = format!(
                        "<lf:predefined><lf:contextMenuRef id=\"0\" name=\"{n}КонтекстноеМеню\"/></lf:predefined>\
<lf:predefined>{tip}</lf:predefined>{data_tag}"
                    );
                    out = out.replacen(data_tag, &menu, 1);
                    break;
                }
            }
        } else if tag == "field" {
            let tdp_pad = if out.contains("<lf:tdp") {
                ""
            } else {
                "<lf:tdp/>"
            };
            let column = made
                .iter()
                .any(|m| m.0 == made[at].1 && m.4 == Some("ColumnGroup"));
            let title_pad = if !column
                && whole.attribute("titleLocation") == Some("None")
                && !out.contains("<lf:title")
            {
                "<lf:title> </lf:title>"
            } else {
                ""
            };
            for data_tag in [
                "<lf:inputData",
                "<lf:textData",
                "<lf:checkData",
                "<lf:imageData",
                "<lf:radioData",
            ] {
                if out.contains(data_tag) {
                    let menu = format!(
                        "{tdp_pad}{title_pad}<lf:predefined><lf:contextMenuRef id=\"0\" name=\"{n}КонтекстноеМеню\"/></lf:predefined>{data_tag}"
                    );
                    out = out.replacen(data_tag, &menu, 1);
                    break;
                }
            }
        }
        let mut child_idxs = Vec::new();
        if let Some(order) = final_children.get(id) {
            for cid in order {
                if let Some(k) = made
                    .iter()
                    .position(|(mid, p, _, _, _)| mid == cid && *p == id)
                {
                    child_idxs.push(k);
                }
            }
        }
        for (k, (_, p, _, _, _)) in made.iter().enumerate() {
            if *p == id && !child_idxs.contains(&k) {
                child_idxs.push(k);
            }
        }
        let children: String = child_idxs
            .into_iter()
            .map(|k| subtree(wrapped, made, final_children, tooltips, buttons, k))
            .chain(button_mark(buttons, id))
            .collect();
        if !children.is_empty() {
            let close = format!("</lf:{tag}>");
            match out.rfind(&close) {
                Some(at) => out.insert_str(at, &children),
                None => {
                    let end = out.len() - 2;
                    out.replace_range(end.., &format!(">{children}{close}"));
                }
            }
        }
        out
    }
    let ids: Vec<&str> = made.iter().map(|m| m.0).collect();
    let tooltips: std::collections::HashMap<String, String> = made
        .iter()
        .filter(|m| m.3.tag_name().name() == "decoration")
        .filter_map(|m| {
            let tip = (m.0.parse::<i32>().ok()? + 2).to_string();
            Some((m.0.to_string(), tooltip_after(&changes, &tip, &wrapped)?))
        })
        .collect();
    let direct = |k: usize| made[k].3.tag_name().name() == "field" && !ids.contains(&made[k].1);
    let created_under = |pid: &str, fields: bool| -> String {
        ordered_children(pid)
            .into_iter()
            .filter(|k| fields || !direct(*k))
            .map(|k| subtree(&wrapped, &made, &final_children, &tooltips, &marks, k))
            .chain(button_mark(&marks, pid))
            .collect()
    };
    let mut out = String::new();
    let mut placed: Vec<String> = Vec::new();
    let mut materialized: Vec<String> = Vec::new();
    let mut with_parents: Vec<(&&str, &&str)> = made
        .iter()
        .map(|(_, pid, name, _, _)| (pid, name))
        .chain(marks.iter().map(|(_, pid, name)| (pid, name)))
        .collect();
    with_parents
        .sort_by_cached_key(|(pid, _)| described(pid).map_or(0, |parent| parent.range().start));
    for (pid, name) in with_parents {
        if ids.contains(pid) || *pid == "0" {
            continue;
        }
        let parent = described(pid).ok_or_else(|| {
            QueryError::Unobserved(format!(
                "the layout of the item {name} the code added: its parent {pid}"
            ))
        })?;
        let pname = parent.attribute("name").unwrap_or_default();
        if laid(pname) || laid(&format!("{pname}#content")) {
            continue;
        }
        if parent.attribute("visible") == Some("false")
            && !super::created::live_visible(form, pname)
            && !super::created::alive_now(form, name)
        {
            continue;
        }
        if parent
            .ancestors()
            .filter_map(|a| a.attribute("name"))
            .any(|n| hidden.contains(n))
        {
            continue;
        }
        let mut outer = parent;
        while let Some(up) = outer.parent().filter(|u| u.attribute("name").is_some()) {
            let n = up.attribute("name").unwrap_or_default();
            if laid(n) || laid(&format!("{n}#content")) {
                break;
            }
            outer = up;
        }
        let oname = outer.attribute("name").unwrap_or_default().to_string();
        if materialized.contains(&oname) {
            continue;
        }
        materialized.push(oname.clone());
        let host = outer
            .parent()
            .and_then(|u| u.attribute("name"))
            .map(str::to_string)
            .unwrap_or_else(|| {
                if laid("$scrl") {
                    "$scrl".to_string()
                } else {
                    String::new()
                }
            });
        let host_layout = if !host.is_empty() && laid(&format!("{host}#content")) {
            format!("{host}#content")
        } else {
            host.clone()
        };
        let index = outer
            .parent()
            .map(|u| {
                u.children()
                    .filter(|c| c.is_element() && c.attribute("name").is_some())
                    .take_while(|c| *c != outer)
                    .filter(|c| !matches!(c.tag_name().name(), "autoCommandBar" | "navigator"))
                    .filter(|c| {
                        let n = c.attribute("name").unwrap_or_default();
                        laid(&format!("{n}#richGroup")) || laid(n) || placed.iter().any(|p| p == n)
                    })
                    .count()
            })
            .unwrap_or(0);
        let mut h = String::new();
        super::xml::escape(&host, &mut h);
        let titled = format!("name=\"{h}#title\" create=\"true\"");
        let index = index
            + usize::from([layout, pre_so_far, out.as_str()].iter().any(|t| {
                t.split_once(titled.as_str()).is_some_and(|(_, rest)| {
                    rest.split_once("<hlfl:parent>")
                        .is_some_and(|(_, p)| p.starts_with(&format!("{h}</hlfl:parent>")))
                })
            }));
        let last = outer.parent().is_none_or(|u| {
            u.children()
                .skip_while(|c| *c != outer)
                .skip(1)
                .filter_map(|c| c.attribute("name"))
                .all(|n| !laid(&format!("{n}#richGroup")) && !laid(n))
        });
        let text_of = |fields: bool| -> String {
            let base = &elements.trim_start_matches('\u{feff}')[outer.range()];
            let start = outer.range().start;
            let mut inserts: Vec<(usize, String)> = Vec::new();
            for d in outer.descendants().filter(|d| d.attribute("id").is_some()) {
                let Some(id) = d.attribute("id") else {
                    continue;
                };
                if d.attribute("name").is_some_and(laid) {
                    continue;
                }
                let kids = created_under(id, fields);
                if kids.is_empty() {
                    continue;
                }
                let text = &elements.trim_start_matches('\u{feff}')[d.range()];
                let close = format!(
                    "</{}>",
                    text[1..].split([' ', '>', '/']).next().unwrap_or("")
                );
                let at = match text.rfind(&close) {
                    Some(at) => d.range().start + at - start,
                    None => continue,
                };
                inserts.push((at, kids));
            }
            let mut tree = base.to_string();
            inserts.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
            for (at, kids) in inserts {
                tree.insert_str(at, &kids);
            }
            if outer.attribute("visible") == Some("false")
                && super::created::live_visible(form, &oname)
            {
                tree = tree.replacen(" visible=\"false\"", "", 1);
            }
            tree
        };
        let lay = |fields: bool| {
            super::hippo::created_items(
                &text_of(fields),
                &host_layout,
                cfg,
                form_id,
                &created_titles,
                hidden,
            )
        };
        let asked_without = made.iter().enumerate().any(|(k, (_, pid, ..))| {
            !direct(k)
                && described(pid).is_some_and(|p| {
                    p.ancestors().any(|a| a == outer)
                        && (p.attribute("visible") != Some("false")
                            || p.attribute("name")
                                .is_some_and(|n| super::created::live_visible(form, n)))
                })
        });
        let laid_out = match lay(true) {
            Ok(laid_out) => laid_out,
            Err(why) if !opening => return Err(QueryError::Unobserved(why)),
            Err(why) => {
                let without = if asked_without {
                    lay(false).map_err(QueryError::Unobserved)?
                } else {
                    String::new()
                };
                eprintln!(
                    "yellowcode: form {form_id}: the group {oname} is laid out without some of the items its code added: {why}"
                );
                without
            }
        };
        let top = if matches!(outer.attribute("kind"), Some("Page" | "CommandBar")) {
            oname.clone()
        } else {
            format!("{oname}#richGroup")
        };
        let head = format!("<hlfl:item name=\"{top}\" create=\"true\">");
        let laid_out = if last {
            laid_out
        } else {
            laid_out.replacen(
                &head,
                &format!("<hlfl:item name=\"{top}\" create=\"true\" index=\"{index}\">"),
                1,
            )
        };
        placed.push(oname);
        out.push_str(&laid_out);
    }
    for (k, (_, pid, name, _, _)) in made.iter().enumerate() {
        if ids.contains(pid) {
            continue;
        }
        if *pid == "0" {
            let parent = if laid("$scrl") { "$scrl" } else { "" };
            let tree = subtree(&wrapped, &made, &final_children, &tooltips, &marks, k);
            match super::hippo::created_items(&tree, parent, cfg, form_id, &created_titles, hidden)
            {
                Err(why) if opening && direct(k) => eprintln!(
                    "yellowcode: form {form_id}: the item {name} the code added is not laid out: {why}"
                ),
                laid_out => out.push_str(&laid_out.map_err(QueryError::Unobserved)?),
            }
            continue;
        }
        let group = described(pid)
            .and_then(|n| n.attribute("name"))
            .ok_or_else(|| {
                QueryError::Unobserved(format!(
                    "the layout of the item {name} the code added: its parent {pid}"
                ))
            })?;
        let content = format!("{group}#content");
        let parent = if laid(&content) {
            content
        } else if laid(group) {
            group.to_string()
        } else {
            continue;
        };
        let tree = subtree(&wrapped, &made, &final_children, &tooltips, &marks, k);
        let mut laid_out = match super::hippo::created_items(
            &tree,
            &parent,
            cfg,
            form_id,
            &created_titles,
            hidden,
        ) {
            Err(why) if opening && direct(k) => {
                eprintln!(
                    "yellowcode: form {form_id}: the item {name} the code added is not laid out: {why}"
                );
                continue;
            }
            laid_out => laid_out.map_err(QueryError::Unobserved)?,
        };
        move_described_columns(&mut laid_out, &made, &final_children, &described, &laid);
        out.push_str(&laid_out);
    }
    let mut post = String::new();
    let mut picmnf = String::new();
    for (_, pid, bname) in &body_buttons {
        let parent_name = if *pid == "0" {
            if laid("$scrl") { "$scrl" } else { "" }
        } else if let Some((_, _, pname, _, _)) = made.iter().find(|(id, _, _, _, _)| id == pid) {
            *pname
        } else if let Some(pn) = described(pid).and_then(|n| n.attribute("name")) {
            pn
        } else {
            continue;
        };
        if !parent_name.is_empty()
            && !out.contains(&format!("name=\"{parent_name}\""))
            && !laid(parent_name)
        {
            continue;
        }
        let content = format!("{parent_name}#content");
        let parent_name = if laid(&content) || out.contains(&format!("name=\"{content}\"")) {
            content.as_str()
        } else {
            parent_name
        };
        super::created::emit_body_button(
            ex,
            form,
            bname,
            parent_name,
            pictures,
            &mut out,
            &mut post,
            &mut picmnf,
        )?;
    }
    if !ctx_menu_nodes.is_empty() {
        let is_v85 = laid("ФормаВерхняяКоманднаяПанель");
        for cm_id in &ctx_menu_order {
            let Some(cm_name) = ctx_menus.get(cm_id) else {
                continue;
            };
            let needle = format!("name=\"{cm_name}\"");
            if !out.contains(&needle) && !pre_so_far.contains(&needle) && !laid(cm_name) {
                continue;
            }
            emit_ctx_menu_children(
                ex,
                form,
                cm_id,
                cm_name,
                false,
                is_v85,
                &final_children,
                &ctx_menu_nodes,
                pictures,
                &mut out,
                &mut post,
                &mut picmnf,
            )?;
        }
    }
    let style_color = |n: roxmltree::Node, tag: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
            .filter(|c| c.text().is_some_and(|t| t.contains(':')))
            .map(|c| super::hippo::color_as(c, "txtClr", 6))
            .unwrap_or_default()
    };
    for (_, _, name, whole, _) in &made {
        let mut n = String::new();
        super::xml::escape(name, &mut n);
        let head = format!("<hlfl:item name=\"{n}\" create=\"true\">");
        let Some(at) = out.find(&head) else {
            continue;
        };
        match whole.tag_name().name() {
            "decoration" => {
                let end = out[at..]
                    .find("</hlfl:elem></hlfl:item>")
                    .map_or(out.len(), |e| at + e);
                let (item, after) = created_decoration_parts(&out[at..end], *whole, &wrapped, &n)
                    .map_err(QueryError::Unobserved)?;
                out.replace_range(at..end, &item);
                for (part, tooltip) in [
                    ("#extTooltipBtn", ""),
                    (
                        "#extTooltipPnlCloseBtn",
                        "<hlfl:tooltip>Закрыть</hlfl:tooltip>",
                    ),
                ] {
                    let head = format!("<hlfl:item name=\"{n}{part}\" create=\"true\">");
                    let Some(at) = out.find(&head) else {
                        continue;
                    };
                    let end = out[at..].find("</hlfl:item>").map_or(out.len(), |e| at + e);
                    let own = out[at..end]
                        .replacen(" hyper=\"true\"", "", 1)
                        .replacen(tooltip, "", 1)
                        .replacen(" skip=\"true\"", "", 1);
                    out.replace_range(at..end, &own);
                    post.push_str(&format!(
                        "<hlfl:item name=\"{n}{part}\"><hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\">{tooltip}\
<hlfl:e skip=\"true\"/></hlfl:elem></hlfl:item>"
                    ));
                }
                post.push_str(&after);
            }
            "group" => {
                let color = style_color(*whole, "titleTxtClr");
                if !color.is_empty()
                    && out.contains(&format!("<hlfl:item name=\"{n}#title\" create=\"true\">"))
                {
                    post.push_str(&format!(
                        "<hlfl:item name=\"{n}#title\"><hlfl:elem xsi:type=\"hlfl:Label\">{color}</hlfl:elem></hlfl:item>"
                    ));
                }
            }
            _ => {}
        }
    }
    member_picture_manifests(&out, pictures, &mut picmnf);
    Ok((out, post, picmnf))
}

fn created_decoration_parts(
    item: &str,
    whole: roxmltree::Node,
    text: &str,
    n: &str,
) -> Result<(String, String), String> {
    const PICTURE_POST: [&str; 6] = [
        "hyper",
        "zoom",
        "imageScale",
        "startDrag",
        "drag",
        "fileDragMode",
    ];
    if whole.attribute("skipOnInput") == Some("false") {
        return Err(format!(
            "the layout of the decoration {n} the code added with ПропускатьПриВводе off"
        ));
    }
    let picture = whole.attribute("kind") == Some("Picture");
    let mut item = item.to_string();
    let mut attrs = String::new();
    if picture {
        let at = item.find("<hlfl:elem ").unwrap_or(0);
        let end = item[at..].find('>').map_or(item.len(), |e| at + e);
        let mut head = item[at..end].to_string();
        for a in PICTURE_POST {
            let key = format!(" {a}=\"");
            if let Some(i) = head.find(&key)
                && let Some(j) = head[i + key.len()..]
                    .find('"')
                    .map(|j| i + key.len() + j + 1)
            {
                attrs.push_str(&head[i..j]);
                head.replace_range(i..j, "");
            }
        }
        item.replace_range(at..end, &head);
        item = item
            .replacen(
                "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"",
                "<hlfl:pic",
                1,
            )
            .replacen(" ref=\"d5p1:", " ref=\"v8ui:", 1)
            .replace("d5p1", "d6p1");
    }
    for tag in ["tooltip", "shortCut", "txtClr", "brdClr"] {
        let close = format!("</hlfl:{tag}>");
        if let Some(a) = item.find(&format!("<hlfl:{tag}"))
            && let Some(b) = item[a..].find(&close).map(|b| a + b + close.len())
        {
            item.replace_range(a..b, "");
        }
    }
    item = item.replacen(" skip=\"true\"", "", 1);
    let child = |of: roxmltree::Node, tag: &str| -> Option<String> {
        of.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
            .map(|c| text[c.range()].to_string())
    };
    let data = whole
        .children()
        .find(|c| matches!(c.tag_name().name(), "textData" | "pictureData"));
    let mut parts = String::new();
    for (tag, own, part) in [
        (
            "tooltip",
            "tooltip",
            child(whole, "tooltip")
                .filter(|_| super::hippo::plain_tooltip(whole.attribute("tooltipRepres"))),
        ),
        ("stcut", "shortCut", child(whole, "stcut")),
        ("txtClr", "txtClr", child(whole, "txtClr")),
        ("brdClr", "brdClr", data.and_then(|d| child(d, "brdClr"))),
    ] {
        if let Some(p) = part {
            parts.push_str(
                &p.replacen(&format!("<lf:{tag}"), &format!("<hlfl:{own}"), 1)
                    .replacen(&format!("</lf:{tag}>"), &format!("</hlfl:{own}>"), 1)
                    .replace("d5p1", "d6p1"),
            );
        }
    }
    let post = format!(
        "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:{}\"{attrs}>{parts}<hlfl:e skip=\"true\"/></hlfl:elem></hlfl:item>",
        if picture { "Image" } else { "Label" }
    );
    Ok((item, post))
}

fn member_picture_manifests(
    pre: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    picmnf: &mut String,
) {
    for part in pre.split("<hlfl:pic ").skip(1) {
        let Some(attrs) = part.split("/>").next() else {
            continue;
        };
        if attrs == "t=\"false\"" {
            if !picmnf.contains(super::call::EMPTY_PICTURE_MANIFEST) {
                picmnf.push_str(super::call::EMPTY_PICTURE_MANIFEST);
            }
            continue;
        }
        let Some(name) = attrs
            .split("ref=\"v8ui:")
            .nth(1)
            .and_then(|r| r.split('"').next())
        else {
            continue;
        };
        let head = format!("<manifest><pic {attrs}/>");
        if picmnf.contains(&head) {
            continue;
        }
        if let Some(variants) = pictures.get(name) {
            picmnf.push_str(&format!(
                "{head}<extended>false</extended>{variants}</manifest>"
            ));
        } else if let Some(manifest) = super::hippo::picture_manifest(&format!("std:{name}"))
            && let Some((_, rest)) = manifest.split_once("<extended>")
        {
            picmnf.push_str(&head);
            picmnf.push_str("<extended>");
            picmnf.push_str(rest);
        }
    }
}

fn ctx_menu_pic_tag(
    ex: &mut Execution,
    v: &Value,
    pictures: &std::collections::BTreeMap<String, String>,
    picmnf: &mut String,
) -> Option<String> {
    if !bsl_stdlib::picture_bytes(v).is_none_or(|(data, _)| data.is_some()) {
        return None;
    }
    let raw_attrs = super::created::library_pic_ref(ex, v)?;
    let wrapped = format!("<p {raw_attrs}/>");
    let parsed = xml_tree::parse(&wrapped).ok()?;
    let pname = parsed
        .root_element()
        .attribute("ref")?
        .strip_prefix("v8ui:")?;
    let mut esc_name = String::new();
    escape(pname, &mut esc_name);
    if let Some(variants) = pictures.get(pname) {
        let attrs = format!("t=\"false\" ref=\"v8ui:{esc_name}\"");
        let head = format!("<manifest><pic {attrs}/>");
        if !picmnf.contains(&head) {
            picmnf.push_str(&format!(
                "{head}<extended>false</extended>{variants}</manifest>"
            ));
        }
        return Some(format!("<hlfl:pic {attrs}/>"));
    }
    if let Some(manifest) = super::hippo::picture_manifest(&format!("std:{pname}"))
        && let Some((_, rest)) = manifest.split_once("<extended>")
    {
        let attrs = format!("ref=\"v8ui:{esc_name}\"");
        let head = format!("<manifest><pic {attrs}/>");
        if !picmnf.contains(&head) {
            picmnf.push_str(&head);
            picmnf.push_str("<extended>");
            picmnf.push_str(rest);
        }
        return Some(format!("<hlfl:pic {attrs}/>"));
    }
    None
}

fn ctx_menu_has_surviving(
    container_id: &str,
    all: &crate::items::ItemsObject,
    final_children: &std::collections::HashMap<&str, Vec<&str>>,
    ctx_menu_nodes: &std::collections::HashMap<&str, (&str, &str, Option<&str>)>,
) -> bool {
    let Some(kids) = final_children.get(container_id) else {
        return false;
    };
    kids.iter().any(|cid| {
        let Some(&(tag, name, _)) = ctx_menu_nodes.get(cid) else {
            return false;
        };
        if tag == "button" {
            return all.by_name(name).is_some_and(|b| {
                matches!(
                    b.property("ИмяКоманды"),
                    Some(Value::String(s)) if !s.to_string_lossy().is_empty()
                )
            });
        }
        tag == "group" && ctx_menu_has_surviving(cid, all, final_children, ctx_menu_nodes)
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_ctx_menu_children(
    ex: &mut Execution,
    form: &crate::ServerForm,
    container_id: &str,
    target_parent: &str,
    in_popup: bool,
    is_v85: bool,
    final_children: &std::collections::HashMap<&str, Vec<&str>>,
    ctx_menu_nodes: &std::collections::HashMap<&str, (&str, &str, Option<&str>)>,
    pictures: &std::collections::BTreeMap<String, String>,
    pre: &mut String,
    post: &mut String,
    picmnf: &mut String,
) -> Result<(), QueryError> {
    let Some(kids) = final_children.get(container_id) else {
        return Ok(());
    };
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>())
    else {
        return Ok(());
    };
    let commands_val = form.form.property("Команды");
    let commands = commands_val
        .as_ref()
        .and_then(|v| v.as_object())
        .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>());
    let mut parent_esc = String::new();
    escape(target_parent, &mut parent_esc);
    let enum_name = |v: &Value, ty: &str| {
        bsl_stdlib::api::system_enum_names(v).and_then(|(t, n)| (t == ty).then_some(n))
    };

    for cid in kids {
        let Some(&(tag, name, kind)) = ctx_menu_nodes.get(cid) else {
            continue;
        };
        let Some(item) = all.by_name(name) else {
            continue;
        };
        if tag == "group" {
            if !ctx_menu_has_surviving(cid, all, final_children, ctx_menu_nodes) {
                continue;
            }
            let mut gn = String::new();
            escape(name, &mut gn);
            if kind == Some("ButtonGroup") {
                pre.push_str(&format!(
                    "<hlfl:item name=\"{gn}#beginSep\" create=\"true\"><hlfl:parent>{parent_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{gn}\"/></hlfl:elem></hlfl:item>"
                ));
                emit_ctx_menu_children(
                    ex,
                    form,
                    cid,
                    target_parent,
                    in_popup,
                    is_v85,
                    final_children,
                    ctx_menu_nodes,
                    pictures,
                    pre,
                    post,
                    picmnf,
                )?;
                pre.push_str(&format!(
                    "<hlfl:item name=\"{gn}#endSep\" create=\"true\"><hlfl:parent>{parent_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{gn}\"/></hlfl:elem></hlfl:item>"
                ));
                continue;
            }
            let title = match item.property("Заголовок") {
                Some(Value::String(s)) if !s.to_string_lossy().is_empty() => s.to_string_lossy(),
                _ => name.to_string(),
            };
            let title = title.replace("\r\n", " ").replace(['\n', '\r'], " ");
            let pic = item
                .property("Картинка")
                .and_then(|v| ctx_menu_pic_tag(ex, &v, pictures, picmnf))
                .unwrap_or_default();
            let repres_attr = match item
                .property("Отображение")
                .and_then(|v| enum_name(&v, "ButtonRepresentation"))
            {
                Some("Picture") if !pic.is_empty() => " repres=\"Picture\"",
                Some("PictureAndText") if !pic.is_empty() => " repres=\"TextPicture\"",
                _ => "",
            };
            let mut e_attrs = String::new();
            if matches!(item.property("Видимость"), Some(Value::Bool(false))) {
                e_attrs.push_str(" visible=\"false\"");
            }
            if matches!(item.property("Доступность"), Some(Value::Bool(false))) {
                e_attrs.push_str(" enabled=\"false\"");
            }
            pre.push_str(&format!(
                "<hlfl:item name=\"{gn}\" create=\"true\"><hlfl:parent>{parent_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Submenu\"{repres_attr}>{pic}<hlfl:e formItem=\"{gn}\"{e_attrs}><hlfl:title>"
            ));
            escape(&title, pre);
            pre.push_str("</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
            emit_ctx_menu_children(
                ex,
                form,
                cid,
                name,
                true,
                is_v85,
                final_children,
                ctx_menu_nodes,
                pictures,
                pre,
                post,
                picmnf,
            )?;
            continue;
        }
        if tag == "button" {
            let command = match item.property("ИмяКоманды") {
                Some(Value::String(s)) if !s.to_string_lossy().is_empty() => s.to_string_lossy(),
                _ => continue,
            };
            let Some(cmd) = commands.and_then(|cs| cs.command(&command)) else {
                return Err(QueryError::Unobserved(format!(
                    "the layout of the context-menu button {name} the code added (its command)"
                )));
            };
            let btn_title = match item.property("Заголовок") {
                Some(Value::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            };
            let cmd_title = match cmd.prop("Заголовок") {
                Some(Value::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            };
            let raw_title = if !btn_title.is_empty() {
                btn_title
            } else if !cmd_title.is_empty() {
                cmd_title
            } else {
                command.clone()
            };
            let title = raw_title.replace("\r\n", " ").replace(['\n', '\r'], " ");
            let pic = item
                .property("Картинка")
                .and_then(|v| ctx_menu_pic_tag(ex, &v, pictures, picmnf))
                .or_else(|| {
                    cmd.prop("Картинка")
                        .and_then(|v| ctx_menu_pic_tag(ex, &v, pictures, picmnf))
                })
                .unwrap_or_default();
            let has_pic = !pic.is_empty();
            let btn_repres = item
                .property("Отображение")
                .and_then(|v| enum_name(&v, "ButtonRepresentation"));
            let cmd_repres = cmd
                .prop("Отображение")
                .and_then(|v| enum_name(&v, "ButtonRepresentation"));
            let eff_repres = match btn_repres {
                Some(r) if r != "Auto" => Some(r),
                _ => cmd_repres.filter(|r| *r != "Auto"),
            };
            let repres_attr = match eff_repres {
                Some("Text") => " repres=\"Text\"",
                Some("Picture") => {
                    if has_pic {
                        " repres=\"Picture\""
                    } else {
                        " repres=\"Text\""
                    }
                }
                Some("PictureAndText") => "",
                _ => "",
            };
            let location = item
                .property("ПоложениеВКоманднойПанели")
                .and_then(|v| enum_name(&v, "ButtonLocationInCommandBar"))
                .unwrap_or("Auto");
            let loc_attrs = match location {
                "InAdditionalSubmenu" => {
                    " important=\"false\" locationInCommandBar=\"InAdditionalSubmenu\"".to_string()
                }
                "Auto" => {
                    if !is_v85 {
                        " locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"".to_string()
                    } else if !in_popup {
                        " locationInCommandBar=\"InCommandBar\"".to_string()
                    } else {
                        String::new()
                    }
                }
                "InCommandBarAndInAdditionalSubmenu" => {
                    if is_v85 {
                        " locationInCommandBar=\"InCommandBar\"".to_string()
                    } else {
                        " locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"".to_string()
                    }
                }
                l => format!(" locationInCommandBar=\"{l}\""),
            };
            let hyper_attr = if matches!(
                item.property("Вид")
                    .and_then(|v| enum_name(&v, "FormButtonType")),
                Some("Hyperlink" | "CommandBarHyperlink")
            ) {
                " hyper=\"true\""
            } else {
                ""
            };
            let mut e_attrs = String::new();
            if matches!(item.property("Видимость"), Some(Value::Bool(false))) {
                e_attrs.push_str(" visible=\"false\"");
            }
            if matches!(item.property("Доступность"), Some(Value::Bool(false))) {
                e_attrs.push_str(" enabled=\"false\"");
            }
            let mut bn = String::new();
            escape(name, &mut bn);
            pre.push_str(&format!(
                "<hlfl:item name=\"{bn}\" create=\"true\"><hlfl:parent>{parent_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\"{repres_attr}{loc_attrs}{hyper_attr}>{pic}\
<hlfl:e formItem=\"{bn}\"{e_attrs}><hlfl:title>"
            ));
            escape(&title, pre);
            pre.push_str("</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");

            let tip_repres = item
                .property("ОтображениеПодсказки")
                .and_then(|v| enum_name(&v, "TooltipRepresentation"));
            if matches!(tip_repres, None | Some("Auto" | "Balloon")) {
                let btn_tip = match item.property("Подсказка") {
                    Some(Value::String(s)) => s.to_string_lossy(),
                    _ => String::new(),
                };
                let cmd_tip = match cmd.prop("Подсказка") {
                    Some(Value::String(s)) => s.to_string_lossy(),
                    _ => String::new(),
                };
                let tip = if !btn_tip.is_empty() {
                    btn_tip
                } else {
                    cmd_tip
                };
                if !tip.is_empty() {
                    post.push_str(&format!(
                        "<hlfl:item name=\"{bn}\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:tooltip>"
                    ));
                    escape(&tip, post);
                    post.push_str("</hlfl:tooltip></hlfl:elem></hlfl:item>");
                }
            }
        }
    }
    Ok(())
}

fn filter_hippo_items(xml: &str, skip: &[String]) -> String {
    if xml.is_empty() || skip.is_empty() {
        return xml.to_string();
    }
    let wrapped = format!(
        "<p xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{xml}</p>"
    );
    let Ok(doc) = xml_tree::parse(&wrapped) else {
        return xml.to_string();
    };
    let mut out = String::with_capacity(xml.len());
    for n in doc.root_element().children().filter(|n| n.is_element()) {
        if n.attribute("name")
            .is_some_and(|nm| skip.iter().any(|s| s == nm))
        {
            continue;
        }
        out.push_str(&wrapped[n.range()]);
    }
    out
}

struct StaticMovesResult {
    elements: String,
    layout: String,
    diff_pre: String,
    moved_names: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
fn static_moves_layout(
    cfg: &Configuration,
    form_id: &str,
    elchs: &str,
    elements: &str,
    old_layout: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    hidden: &std::collections::BTreeSet<String>,
    rights: &super::rights::FormRights,
) -> Result<Option<StaticMovesResult>, QueryError> {
    let wrapped = format!(
        "<elchs xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{elchs}</elchs>"
    );
    let Ok(doc) = xml_tree::parse(&wrapped) else {
        return Ok(None);
    };
    let changes: Vec<_> = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .collect();
    let created_ids: std::collections::HashSet<&str> = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("0"))
        .filter_map(|c| c.attribute("id"))
        .collect();

    let static_moves: Vec<(&str, &str, &str)> = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("2"))
        .filter_map(|c| Some((c.attribute("id")?, c.attribute("pid")?, c.attribute("aid")?)))
        .filter(|(id, pid, _)| {
            !created_ids.contains(id) && (*pid == "0" || !created_ids.contains(pid))
        })
        .collect();
    if static_moves.is_empty() {
        return Ok(None);
    }

    let mut kind_updates: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    let mut title_updates: std::collections::HashMap<&str, String> =
        std::collections::HashMap::new();
    for c in changes.iter().filter(|c| c.attribute("type") == Some("3")) {
        let Some(id) = c.attribute("id") else {
            continue;
        };
        if !static_moves.iter().any(|(mid, _, _)| *mid == id) {
            continue;
        }
        if let Some(body) = c.children().find(|n| n.is_element()) {
            if let Some(k) = body.attribute("kind") {
                kind_updates.insert(id, k);
            }
            if let Some(t) = body
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "title")
                .and_then(|n| n.text())
            {
                title_updates.insert(id, t.to_string());
            }
        }
    }

    let mut cur_elements = elements.trim_start_matches('\u{feff}').to_string();
    let mut moved_names: Vec<String> = Vec::new();
    for &(id, pid, aid) in &static_moves {
        if let Some((next_xml, name)) = apply_static_move_to_elements(
            &cur_elements,
            id,
            pid,
            aid,
            kind_updates.get(id).copied(),
            title_updates.get(id).map(String::as_str),
        ) {
            cur_elements = next_xml;
            if !moved_names.contains(&name) {
                moved_names.push(name);
            }
        }
    }
    if moved_names.is_empty() {
        return Ok(None);
    }

    let role_form = common_of_role(cfg, form_id);
    let eff_id = role_form.as_deref().unwrap_or(form_id);
    let titles = super::elements::field_titles(cfg, eff_id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden,
        cfg,
        id: eff_id,
        pictures,
    };
    let new_layout = super::hippo::layouter_with_rights(&cur_elements, &form, rights)
        .map_err(QueryError::Unobserved)?;
    let diff_pre = hippo_diff(old_layout, &new_layout);
    Ok(Some(StaticMovesResult {
        elements: cur_elements,
        layout: new_layout,
        diff_pre,
        moved_names,
    }))
}

fn changed_field(
    now: &mut String,
    f: &super::call::OpenedField,
    states: &[(String, &'static str, bool)],
) {
    let found = xml_tree::parse(now).ok().and_then(|doc| {
        let field = doc.descendants().find(|n| {
            n.attribute("name") == Some(f.name.as_str()) && n.tag_name().name() == "field"
        })?;
        let data = field
            .children()
            .find(|c| c.is_element() && c.tag_name().name().ends_with("Data"))
            .map(|d| d.range());
        Some((field.range(), data))
    });
    let Some((field, data)) = found else {
        return;
    };
    let types = now[field.clone()].to_string();
    let document = !types.contains(">xs:string<")
        && [
            "FormattedDocumentField",
            "TextDocumentField",
            "SpreadsheetDocumentField",
        ]
        .iter()
        .any(|k| types.contains(&format!(" kind=\"{k}\"")));
    let kind = match f.kind.filter(|_| f.other_kind && !document) {
        Some("CheckBoxField") if types.contains(">xs:string<") => Some("InputField"),
        kind => kind,
    };
    let made = kind
        .and_then(super::call::field_data)
        .map(|tag| format!("<{tag}/>"));
    let tag = super::call::field_data(f.now).unwrap_or("lf:inputData");
    let mut part = match (&data, made) {
        (_, Some(made)) => made,
        (Some(d), None) => now[d.clone()].to_string(),
        (None, None) => format!("<{tag}/>"),
    };
    for (attr, value) in f
        .data
        .iter()
        .flatten()
        .filter(|(a, _)| *a != "choiceListBtn")
    {
        part = if *value == "auto" {
            without_xml_attr_on_root(&part, attr)
        } else {
            set_xml_attr_on_root(&part, attr, value)
        };
    }
    let last = now[field.clone()]
        .rfind("</")
        .map(|at| field.start + at..field.start + at);
    if let Some(d) = data.or(last) {
        now.replace_range(d.clone(), &part);
        let end = field.end + part.len() - d.len();
        let mut item = now[field.start..end].to_string();
        if let Some(kind) = kind {
            item = set_xml_attr_on_root(&item, "kind", kind);
        }
        for (_, attr, value) in states.iter().filter(|(n, _, _)| *n == f.name) {
            let value = if *value { "true" } else { "false" };
            item = set_xml_attr_on_root(&item, attr, value);
        }
        if document && f.other_kind && f.kind == Some("LabelField") {
            item = set_xml_attr_on_root(&item, "skipOnInput", "true");
        }
        now.replace_range(field.start..end, &item);
    }
}

type OpenedStates<'a> = (
    &'a [super::call::OpenedField],
    &'a [(String, &'static str, bool)],
    &'a [(String, bool)],
);

type EditedStates<'a> = (
    &'a [(String, bool)],
    &'a [(String, bool)],
    &'a std::collections::BTreeSet<String>,
);

#[allow(clippy::too_many_arguments)]
fn fields_layout(
    cfg: &Configuration,
    form_id: &str,
    (fields, states, others): OpenedStates<'_>,
    elements: &str,
    layout: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    hidden: &std::collections::BTreeSet<String>,
    rights: &super::rights::FormRights,
) -> Result<(String, String, Vec<String>, bool), QueryError> {
    let mut now = elements.trim_start_matches('\u{feff}').to_string();
    let role_form = common_of_role(cfg, form_id);
    let id = role_form.as_deref().unwrap_or(form_id);
    let titles = super::elements::field_titles(cfg, id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden,
        cfg,
        id,
        pictures,
    };
    let laid = |now: &str| {
        super::hippo::layouter_with_rights(now, &form, rights)
            .map_err(QueryError::Unobserved)
            .and_then(|new| super::relayout::of_layouts(layout, &new))
            .map(|(pre, mut post)| {
                for f in fields.iter().filter(|f| f.other_kind) {
                    if states
                        .iter()
                        .any(|(n, w, _)| *n == f.name && *w == "readOnly")
                    {
                        continue;
                    }
                    let mut name = String::new();
                    escape(&f.name, &mut name);
                    let head = format!(
                        "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"hlfl:TableColumn\""
                    );
                    if let Some(at) = post.find(&head) {
                        let end = post[at..]
                            .find("</hlfl:item>")
                            .map_or(post.len(), |e| at + e);
                        let node = post[at..end]
                            .replace("<hlfl:e readOnly=\"true\"/>", "")
                            .replace("<hlfl:e readOnly=\"false\"/>", "");
                        post.replace_range(at..end, &node);
                    }
                }
                (pre, post)
            })
    };
    let mut with_others = now.clone();
    set_read_only(&mut with_others, others);
    let together = !others.is_empty() && laid(&with_others).is_ok();
    if together {
        now = with_others;
    }
    let plain = now.clone();
    for f in fields {
        changed_field(&mut now, f, states);
    }
    let whole = laid(&now);
    if !matches!(whole, Err(QueryError::Unobserved(_))) {
        return whole.map(|(pre, post)| (pre, post, Vec::new(), together));
    }
    let mut out = if together {
        laid(&plain)?
    } else {
        Default::default()
    };
    let mut kept = plain;
    let mut left = Vec::new();
    for f in fields {
        let mut next = kept.clone();
        changed_field(&mut next, f, states);
        match laid(&next) {
            Ok(changed) => {
                kept = next;
                out = changed;
            }
            Err(QueryError::Unobserved(why)) => {
                eprintln!(
                    "yellowcode: the field {} the opening of the form changed is not laid out: {why}",
                    f.name
                );
                let mut bare = f.clone();
                bare.other_kind = false;
                bare.data.clear();
                let mut next = kept.clone();
                changed_field(&mut next, &bare, states);
                match laid(&next) {
                    Ok(changed) => {
                        kept = next;
                        out = changed;
                    }
                    Err(_) => left.push(f.name.clone()),
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok((out.0, out.1, left, together))
}

#[allow(clippy::too_many_arguments)]
fn read_only_layout(
    cfg: &Configuration,
    form_id: &str,
    names: &[(String, bool)],
    elements: &str,
    layout: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    hidden: &std::collections::BTreeSet<String>,
    rights: &super::rights::FormRights,
) -> Result<(String, String), QueryError> {
    let mut now = elements.trim_start_matches('\u{feff}').to_string();
    set_read_only(&mut now, names);
    let role_form = common_of_role(cfg, form_id);
    let id = role_form.as_deref().unwrap_or(form_id);
    let titles = super::elements::field_titles(cfg, id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden,
        cfg,
        id,
        pictures,
    };
    let new =
        super::hippo::layouter_with_rights(&now, &form, rights).map_err(QueryError::Unobserved)?;
    Ok(changed_attributes(layout, &new))
}

fn set_read_only(now: &mut String, names: &[(String, bool)]) {
    for (name, value) in names {
        let range = xml_tree::parse(now).ok().and_then(|doc| {
            doc.descendants()
                .find(|n| {
                    n.attribute("name") == Some(name.as_str())
                        && matches!(n.tag_name().name(), "field" | "table" | "group")
                })
                .map(|n| n.range())
        });
        if let Some(range) = range {
            let value = if *value { "true" } else { "false" };
            let item = set_xml_attr_on_root(&now[range.clone()], "readOnly", value);
            now.replace_range(range, &item);
        }
    }
}

fn set_flag(now: &mut String, name: &str, attr: &str, on: bool) {
    let range = xml_tree::parse(now).ok().and_then(|doc| {
        doc.descendants()
            .find(|n| {
                n.attribute("name") == Some(name)
                    && matches!(
                        n.tag_name().name(),
                        "field" | "table" | "group" | "decoration" | "button"
                    )
            })
            .map(|n| n.range())
    });
    if let Some(range) = range {
        let value = if on { "true" } else { "false" };
        let item = set_xml_attr_on_root(&now[range.clone()], attr, value);
        let item = item.replacen(&format!(" {attr}=\"true\""), "", usize::from(on));
        now.replace_range(range, &item);
    }
}

fn live_elements(
    cfg: &Configuration,
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[form_model::Item],
    form_id: &str,
    rights: &super::rights::FormRights,
) -> Result<(String, std::collections::BTreeSet<String>), QueryError> {
    let id = common_of_role(cfg, form_id);
    let id = id.as_deref().unwrap_or(form_id);
    let elements =
        super::elements::elements_with(cfg, id, &Vec::new(), rights).map_err(|e| match e {
            DescrError::Unobserved(w) => QueryError::Unobserved(w),
            DescrError::UnknownForm => {
                QueryError::Unobserved("the elements of an unknown form".into())
            }
        })?;
    let params = form.form.fo_params();
    let hidden = hidden_with(cfg, ex, id, &elements, rights, &params);
    let mut live = elements.trim_start_matches('\u{feff}').to_string();
    for f in super::call::opening_fields(form, items) {
        changed_field(&mut live, &f, &[]);
    }
    super::call::put_radio_lists(ex, form, items, &mut live)?;
    Ok((live, hidden))
}

#[derive(Default)]
pub(super) struct RadioNodes {
    pre: String,
    post: String,
    layout: String,
    empty: Vec<String>,
}

impl RadioNodes {
    fn others(&self, nodes: &str) -> String {
        super::hippo::nodes_of(nodes)
            .into_iter()
            .filter(|node| {
                let Some(name) = node
                    .strip_prefix("<hlfl:item name=\"")
                    .and_then(|n| n.split('"').next())
                else {
                    return true;
                };
                let head = node.split('>').next().unwrap_or(node);
                if head.contains(" create=\"true\"") || head.contains(" remove=\"true\"") {
                    return true;
                }
                let of = name
                    .strip_suffix("#richGroup")
                    .or_else(|| name.strip_suffix("#title"))
                    .unwrap_or(name);
                !self.empty.iter().any(|e| e == of)
                    && !self
                        .pre
                        .contains(&format!("<hlfl:item name=\"{name}\" create=\"true\""))
            })
            .collect()
    }

    pub(super) fn with(&self, pre: &str, post: &str) -> (String, String) {
        let mut pre = self.others(pre);
        if !self.pre.is_empty() {
            pre = super::hippo::in_layout_order(&(pre + &self.pre), &self.layout);
        }
        (pre, self.others(post) + &self.post)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn radio_nodes(
    cfg: &Configuration,
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[form_model::Item],
    form_id: &str,
    changed: &super::choice_list::Changes,
    hidden_before: &std::collections::BTreeSet<String>,
    pictures: &std::collections::BTreeMap<String, String>,
    rights: &super::rights::FormRights,
) -> Result<RadioNodes, QueryError> {
    let empty = super::call::empty_radio_buttons(form, items)
        .into_iter()
        .map(|name| {
            let mut escaped = String::new();
            escape(&name, &mut escaped);
            escaped
        })
        .collect();
    if changed.shown.is_empty() && changed.emptied.is_empty() {
        return Ok(RadioNodes {
            empty,
            ..Default::default()
        });
    }
    let (mut now, mut hidden) = live_elements(cfg, ex, form, items, form_id, rights)?;
    hidden.extend(hidden_before.iter().cloned());
    for (name, attr, on) in super::call::opening_shown(form, items) {
        set_flag(&mut now, &name, attr, on);
    }
    let states = super::call::opening_read_only(form, items);
    let mut was = now.clone();
    super::choice_list::put_radio_values(&mut was, &changed.shown, false);
    super::choice_list::put_radio_values(&mut was, &changed.emptied, true);
    let laid = |elements: &str| {
        live_layout_with(cfg, form_id, elements, &states, &hidden, pictures, rights)
            .map(|(_, layout)| layout)
    };
    let layout = laid(&now)?;
    let (pre, post) = super::hippo::nodes_between(&laid(&was)?, &layout);
    Ok(RadioNodes {
        pre,
        post,
        layout,
        empty,
    })
}

fn live_layout_with(
    cfg: &Configuration,
    form_id: &str,
    elements: &str,
    states: &[(String, bool)],
    hidden: &std::collections::BTreeSet<String>,
    pictures: &std::collections::BTreeMap<String, String>,
    rights: &super::rights::FormRights,
) -> Result<(String, String), QueryError> {
    let role_form = common_of_role(cfg, form_id);
    let id = role_form.as_deref().unwrap_or(form_id);
    let titles = super::elements::field_titles(cfg, id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden,
        cfg,
        id,
        pictures,
    };
    let mut elements = elements.to_string();
    set_read_only(&mut elements, states);
    let layout = super::hippo::layouter_with_rights(&elements, &form, rights)
        .map_err(QueryError::Unobserved)?;
    Ok((elements, layout))
}

pub(super) fn live_layout(
    cfg: &Configuration,
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[form_model::Item],
    form_id: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    rights: &super::rights::FormRights,
) -> Result<(String, String), QueryError> {
    let (mut elements, hidden) = live_elements(cfg, ex, form, items, form_id, rights)?;
    for (name, attr, on) in super::call::opening_shown(form, items) {
        set_flag(&mut elements, &name, attr, on);
    }
    let states = super::call::opening_read_only(form, items);
    live_layout_with(cfg, form_id, &elements, &states, &hidden, pictures, rights)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn call_read_only(
    cfg: &Configuration,
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[form_model::Item],
    form_id: &str,
    (was, now, absent): EditedStates<'_>,
    pictures: &std::collections::BTreeMap<String, String>,
    rights: &super::rights::FormRights,
) -> Result<(String, String), QueryError> {
    let (elements, mut hidden) = live_elements(cfg, ex, form, items, form_id, rights)?;
    hidden.extend(absent.iter().cloned());
    let layout = |states: &[(String, bool)]| {
        live_layout_with(cfg, form_id, &elements, states, &hidden, pictures, rights)
            .map(|(_, layout)| layout)
    };
    Ok(changed_attributes(&layout(was)?, &layout(now)?))
}

fn change_node(text: &str) -> Option<(&str, &str, &str, usize)> {
    const KIND: &str = "<hlfl:elem xsi:type=\"";
    let kind = text.find(KIND)? + KIND.len();
    let attrs = kind + text[kind..].find('"')? + 1;
    let open = attrs + text[attrs..].find('>')?;
    if text[..open].ends_with('/') {
        let end = open + 1 + "</hlfl:item>".len();
        return Some((
            &text[..attrs],
            &text[attrs..open - 1],
            "",
            end.min(text.len()),
        ));
    }
    let close = open + text[open..].find("</hlfl:elem>")?;
    let end = close + "</hlfl:elem></hlfl:item>".len();
    Some((
        &text[..attrs],
        &text[attrs..open],
        &text[open + 1..close],
        end.min(text.len()),
    ))
}

fn joined_attributes(there: &str, new: &str) -> String {
    let mut out = there.to_string();
    for a in new.split_inclusive("\" ") {
        let a = a.trim();
        let name = a.split('=').next().unwrap_or_default();
        if !name.is_empty() && !out.contains(&format!(" {name}=\"")) {
            out.push_str(&format!(" {a}"));
        }
    }
    out
}

pub(super) fn merge_nodes(out: &mut String, nodes: &str, add: bool) {
    const START: &str = "<hlfl:item name=\"";
    let mut rest = nodes;
    while let Some(at) = rest.find(START) {
        let from = &rest[at..];
        let end = from[START.len()..]
            .find(START)
            .map_or(from.len(), |e| e + START.len());
        let node = &from[..end];
        rest = &from[end..];
        let place = node
            .split_once("<hlfl:elem ")
            .and_then(|(head, _)| out.find(&format!("{head}<hlfl:elem ")));
        let (Some(at), Some((_, new, inside, _))) = (place, change_node(node)) else {
            if add {
                out.push_str(node);
            }
            continue;
        };
        let Some((head, there, within, len)) = change_node(&out[at..]) else {
            continue;
        };
        let mark = |t: &str| -> Option<(String, String)> {
            let t = t.strip_prefix("<hlfl:e")?;
            if !t.starts_with([' ', '/', '>']) {
                return None;
            }
            let (e, after) = t.split_once('>')?;
            Some(match e.strip_suffix('/') {
                Some(e) => (e.to_string(), format!("/>{after}")),
                None => (e.to_string(), format!(">{after}")),
            })
        };
        let within = match (mark(inside), mark(within)) {
            (None, _) if inside.is_empty() => within.to_string(),
            _ if within.is_empty() => inside.to_string(),
            (Some((new, after)), Some((e, rest))) if after == "/>" => {
                format!("<hlfl:e{}{rest}", joined_attributes(&e, &new))
            }
            (Some((new, after)), Some((e, rest))) if rest == "/>" => {
                format!("<hlfl:e{}{after}", joined_attributes(&e, &new))
            }
            _ => {
                if add {
                    out.push_str(node);
                }
                continue;
            }
        };
        let attrs = joined_attributes(there, new);
        let merged = if within.is_empty() {
            format!("{head}{attrs}/></hlfl:item>")
        } else {
            format!("{head}{attrs}>{within}</hlfl:elem></hlfl:item>")
        };
        out.replace_range(at..at + len, &merged);
    }
}

fn changed_attributes(old: &str, new: &str) -> (String, String) {
    const HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    type Attributes = Vec<(String, String)>;
    fn items(doc: &roxmltree::Document) -> Vec<(String, String, Attributes, Attributes)> {
        let attributes = |n: roxmltree::Node| -> Attributes {
            n.attributes()
                .filter(|a| a.namespace().is_none())
                .map(|a| (a.name().to_string(), a.value().to_string()))
                .collect()
        };
        doc.descendants()
            .filter(|n| {
                n.has_tag_name((HL, "item"))
                    && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
            })
            .filter_map(|n| {
                let elem = n.children().find(|c| c.has_tag_name((HL, "elem")))?;
                let e = elem.children().find(|c| c.has_tag_name((HL, "e")));
                let kind = elem
                    .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .unwrap_or_default();
                Some((
                    n.attribute("name")?.to_string(),
                    kind.to_string(),
                    attributes(elem),
                    e.map(attributes).unwrap_or_default(),
                ))
            })
            .collect()
    }
    fn changes(kind: &str, part: &str, old: &Attributes, new: &Attributes) -> Attributes {
        let value = |of: &Attributes, name: &str| {
            of.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
        };
        let mut order: Vec<&str> = new.iter().map(|(n, _)| n.as_str()).collect();
        for (i, (name, _)) in old.iter().enumerate() {
            if value(new, name).is_none() {
                let at = old[..i]
                    .last()
                    .and_then(|(p, _)| order.iter().position(|o| o == p))
                    .map_or(0, |at| at + 1);
                order.insert(at, name);
            }
        }
        let mut out = Attributes::new();
        for name in order {
            let was = value(old, name);
            let now = value(new, name).or_else(|| {
                let known = super::relayout::default_of(kind, &format!("{part}@{name}"));
                known.or_else(|| match was.as_deref()? {
                    "true" | "false" => Some("false"),
                    w if w.parse::<u32>().is_ok() => Some("0"),
                    w => {
                        eprintln!(
                            "yellowcode: the layout of a changed {kind} has no {part}@{name} any more (was {w}), its default is not known"
                        );
                        None
                    }
                })
                .map(str::to_string)
            });
            let Some(now) = now else { continue };
            if was.as_ref() != Some(&now) {
                out.push((name.to_string(), now));
            }
        }
        out
    }
    let parse = |xml: &str| {
        let xml = xml.trim_start_matches('\u{feff}');
        xml_tree::parse(xml)
            .map(|doc| items(&doc))
            .unwrap_or_default()
    };
    let text = |of: &[(String, String)]| -> String {
        let mut out = String::new();
        for (name, value) in of {
            out.push_str(&format!(" {name}=\""));
            super::xml::escape(value, &mut out);
            out.push('"');
        }
        out
    };
    let was = parse(old);
    let (mut before, mut after) = (String::new(), String::new());
    for (name, kind, elem, e) in parse(new) {
        let Some((_, _, old_elem, old_e)) = was.iter().find(|(n, k, ..)| *n == name && *k == kind)
        else {
            continue;
        };
        let elem = changes(&kind, "", old_elem, &elem);
        let (own, group): (Attributes, Attributes) = changes(&kind, "e", old_e, &e)
            .into_iter()
            .partition(|(n, _)| n == "readOnly");
        let mut head = String::from("<hlfl:item name=\"");
        super::xml::escape(&name, &mut head);
        head.push_str(&format!("\"><hlfl:elem xsi:type=\"{kind}\""));
        if !elem.is_empty() || !group.is_empty() {
            before.push_str(&format!("{head}{}", text(&elem)));
            before.push_str(&if group.is_empty() {
                "/></hlfl:item>".to_string()
            } else {
                format!("><hlfl:e{}/></hlfl:elem></hlfl:item>", text(&group))
            });
        }
        if !own.is_empty() {
            after.push_str(&format!(
                "{head}><hlfl:e{}/></hlfl:elem></hlfl:item>",
                text(&own)
            ));
        }
    }
    (before, after)
}

pub(super) fn apply_static_move_to_elements(
    xml: &str,
    id: &str,
    pid: &str,
    aid: &str,
    new_kind: Option<&str>,
    new_title: Option<&str>,
) -> Option<(String, String)> {
    let doc = xml_tree::parse(xml).ok()?;
    let find_item = |target_id: &str| {
        doc.descendants().find(|n| {
            n.is_element()
                && n.attribute("id") == Some(target_id)
                && n.attribute("name").is_some()
                && !matches!(
                    n.tag_name().name(),
                    "contextMenu" | "contextMenuRef" | "extendedTooltip" | "predefined"
                )
        })
    };
    let node = find_item(id)?;
    let name = node.attribute("name")?.to_string();
    let parent = if pid == "0" {
        doc.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "form")
            .unwrap_or_else(|| doc.root_element())
    } else {
        find_item(pid)?
    };
    if parent == node || parent.ancestors().any(|a| a == node) {
        return None;
    }

    let mut snippet = xml[node.range()].to_string();
    if let Some(k) = new_kind {
        snippet = set_xml_attr_on_root(&snippet, "kind", k);
    }
    if let Some(t) = new_title {
        snippet = set_lf_title(&snippet, t);
    }

    let node_range = node.range();
    let insert_spec: (usize, usize, String) = if aid != "0" {
        let before_child = parent
            .children()
            .find(|c| c.is_element() && c.attribute("id") == Some(aid))
            .or_else(|| {
                parent.children().find(|c| {
                    c.is_element()
                        && c.attribute("name").is_some()
                        && c.tag_name().name() != "predefined"
                        && !matches!(c.tag_name().name(), "autoCommandBar" | "navigator")
                })
            });
        if let Some(bc) = before_child {
            (bc.range().start, bc.range().start, snippet)
        } else {
            insert_at_parent_end(xml, parent, &snippet)?
        }
    } else {
        insert_at_parent_end(xml, parent, &snippet)?
    };

    let (ins_start, ins_end, ins_text) = insert_spec;
    let mut out = xml.to_string();
    if ins_start >= node_range.end {
        out.replace_range(ins_start..ins_end, &ins_text);
        out.replace_range(node_range, "");
    } else if ins_end <= node_range.start {
        out.replace_range(node_range, "");
        out.replace_range(ins_start..ins_end, &ins_text);
    } else {
        return None;
    }
    Some((out, name))
}

fn insert_at_parent_end(
    xml: &str,
    parent: roxmltree::Node<'_, '_>,
    snippet: &str,
) -> Option<(usize, usize, String)> {
    let pr = parent.range();
    let ptext = &xml[pr.clone()];
    if ptext.ends_with("/>") {
        let tag_raw = ptext[1..].split([' ', '>', '/']).next()?;
        let at = pr.end - 2;
        Some((at, pr.end, format!(">{snippet}</{tag_raw}>")))
    } else {
        let close_start = ptext.rfind("</")?;
        let at = pr.start + close_start;
        Some((at, at, snippet.to_string()))
    }
}

fn without_xml_attr_on_root(snippet: &str, attr: &str) -> String {
    let mut out = snippet.to_string();
    let head = snippet.find('>').unwrap_or(snippet.len());
    let pat = format!(" {attr}=\"");
    if let Some(a) = snippet[..head].find(&pat)
        && let Some(end) = snippet[a + pat.len()..head].find('"')
    {
        out.replace_range(a..a + pat.len() + end + 1, "");
    }
    out
}

fn set_xml_attr_on_root(snippet: &str, attr: &str, value: &str) -> String {
    let Some(gt) = snippet.find('>') else {
        return snippet.to_string();
    };
    let head = &snippet[..gt];
    let pat = format!(" {attr}=\"");
    if let Some(a) = head.find(&pat)
        && let Some(end_rel) = head[a + pat.len()..].find('"')
    {
        let mut out = snippet.to_string();
        out.replace_range(a + pat.len()..a + pat.len() + end_rel, value);
        return out;
    }
    let insert_at = if head.ends_with('/') { gt - 1 } else { gt };
    let mut out = snippet.to_string();
    out.insert_str(insert_at, &format!(" {attr}=\"{value}\""));
    out
}

fn set_lf_title(snippet: &str, title: &str) -> String {
    let mut esc = String::new();
    super::xml::escape(title, &mut esc);
    if let Some(a) = snippet.find("<lf:title>")
        && let Some(b) = snippet[a..].find("</lf:title>")
    {
        let mut out = snippet.to_string();
        out.replace_range(a + "<lf:title>".len()..a + b, &esc);
        return out;
    }
    if let Some(a) = snippet.find("<title>")
        && let Some(b) = snippet[a..].find("</title>")
    {
        let mut out = snippet.to_string();
        out.replace_range(a + "<title>".len()..a + b, &esc);
        return out;
    }
    snippet.to_string()
}

struct HippoNode {
    name: String,
    parent: Option<String>,
    xsi_type: String,
    elem_xml: String,
}

fn parse_hippo_pre_nodes(layout_xml: &str) -> Vec<HippoNode> {
    let trimmed = layout_xml.trim_start_matches('\u{feff}');
    let Ok(doc) = xml_tree::parse(trimmed) else {
        return Vec::new();
    };
    let Some(container) = doc
        .descendants()
        .find(|n| n.is_element() && matches!(n.tag_name().name(), "pre" | "hippo"))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in container
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let Some(name) = item.attribute("name") else {
            continue;
        };
        let parent = item
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "parent")
            .map(|p| p.text().unwrap_or_default().to_string());
        let elem = item
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "elem");
        let xsi_type = elem
            .and_then(|e| {
                e.attributes()
                    .find(|a| a.name() == "type")
                    .map(|a| a.value().to_string())
            })
            .unwrap_or_default();
        let elem_xml = elem
            .map(|e| trimmed[e.range()].to_string())
            .unwrap_or_default();
        out.push(HippoNode {
            name: name.to_string(),
            parent,
            xsi_type,
            elem_xml,
        });
    }
    out
}

pub(crate) fn hippo_diff(old_layout: &str, new_layout: &str) -> String {
    let old_nodes = parse_hippo_pre_nodes(old_layout);
    let new_nodes = parse_hippo_pre_nodes(new_layout);
    if old_nodes.is_empty() || new_nodes.is_empty() {
        return String::new();
    }

    let build_index = |nodes: &[HippoNode]| -> Vec<Option<usize>> {
        let mut counts: std::collections::HashMap<Option<String>, usize> =
            std::collections::HashMap::new();
        let mut out = Vec::with_capacity(nodes.len());
        for n in nodes {
            if n.parent.is_some() {
                let c = counts.entry(n.parent.clone()).or_insert(0);
                out.push(Some(*c));
                *c += 1;
            } else {
                out.push(None);
            }
        }
        out
    };
    let old_child_idx = build_index(&old_nodes);
    let new_child_idx = build_index(&new_nodes);

    #[derive(Default)]
    struct Entry {
        name: String,
        old_node: Option<usize>,
        new_node: Option<usize>,
        old_index: Option<usize>,
        new_index: Option<usize>,
        create: bool,
        remove: bool,
        removed_with_parent: bool,
        parent_changed: bool,
        new_parent_name: Option<String>,
        has_index: bool,
        elem_changed: bool,
    }

    let mut entries: Vec<Entry> = Vec::new();
    let mut by_name: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

    for (idx, n) in new_nodes.iter().enumerate() {
        let e_idx = entries.len();
        by_name.insert(n.name.clone(), e_idx);
        entries.push(Entry {
            name: n.name.clone(),
            new_node: Some(idx),
            new_index: new_child_idx[idx],
            create: true,
            ..Entry::default()
        });
    }

    for (idx, n) in old_nodes.iter().enumerate() {
        if let Some(&e_idx) = by_name.get(&n.name) {
            let e = &mut entries[e_idx];
            e.old_node = Some(idx);
            e.old_index = old_child_idx[idx];
            let new_type = e
                .new_node
                .map(|ni| new_nodes[ni].xsi_type.as_str())
                .unwrap_or_default();
            if new_type != n.xsi_type {
                e.remove = true;
            } else {
                e.create = false;
            }
        } else {
            let e_idx = entries.len();
            by_name.insert(n.name.clone(), e_idx);
            entries.push(Entry {
                name: n.name.clone(),
                old_node: Some(idx),
                old_index: old_child_idx[idx],
                remove: true,
                ..Entry::default()
            });
        }
    }

    let len = entries.len();
    for i in 0..len {
        let old_p_name = entries[i]
            .old_node
            .and_then(|oi| old_nodes[oi].parent.clone());
        let old_p_idx = old_p_name.as_deref().and_then(|p| by_name.get(p).copied());
        if entries[i].remove {
            let parent_removed = old_p_idx.is_some_and(|pi| entries[pi].remove);
            entries[i].removed_with_parent = parent_removed;
            if !entries[i].create {
                if entries[i].old_index.is_none() {
                    entries[i].removed_with_parent = true;
                }
                continue;
            }
        }
        if let (Some(oi), Some(ni)) = (entries[i].old_node, entries[i].new_node)
            && !entries[i].create
            && old_nodes[oi].elem_xml != new_nodes[ni].elem_xml
        {
            entries[i].elem_changed = true;
        }
        let new_p_name = entries[i]
            .new_node
            .and_then(|ni| new_nodes[ni].parent.clone());
        let new_p_idx = new_p_name.as_deref().and_then(|p| by_name.get(p).copied());
        let parent_rebuilt = new_p_idx.is_some_and(|pi| entries[pi].remove || entries[pi].create);
        if old_p_name != new_p_name || parent_rebuilt {
            entries[i].parent_changed = true;
            entries[i].new_parent_name = new_p_name;
        }
    }

    let mut parent_kids: std::collections::HashMap<String, Vec<usize>> =
        std::collections::HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        if let Some(ni) = e.new_node
            && let Some(p) = &new_nodes[ni].parent
        {
            parent_kids.entry(p.clone()).or_default().push(i);
        }
    }
    for kids in parent_kids.values() {
        let mut staying: Vec<usize> = kids
            .iter()
            .copied()
            .filter(|&i| !entries[i].parent_changed)
            .collect();
        staying.sort_by_key(|&i| entries[i].old_index.unwrap_or(usize::MAX));
        let incoming: Vec<usize> = kids
            .iter()
            .copied()
            .filter(|&i| entries[i].parent_changed)
            .collect();
        let mut sim = staying;
        sim.extend(incoming);
        for target_pos in 0..sim.len() {
            if entries[sim[target_pos]].new_index != Some(target_pos)
                && let Some(k) = sim
                    .iter()
                    .position(|&idx| entries[idx].new_index == Some(target_pos))
            {
                let x = sim.remove(k);
                sim.insert(target_pos, x);
                entries[x].has_index = true;
            }
        }
    }

    let mut out = String::new();
    for e in &entries {
        let emit = e.create
            || (e.remove && !e.removed_with_parent)
            || e.parent_changed
            || e.has_index
            || e.elem_changed;
        if !emit {
            continue;
        }
        let mut n = String::new();
        super::xml::escape(&e.name, &mut n);
        if e.remove && !e.create {
            out.push_str(&format!("<hlfl:item name=\"{n}\" remove=\"true\"/>"));
            continue;
        }
        out.push_str(&format!("<hlfl:item name=\"{n}\""));
        if e.create {
            out.push_str(" create=\"true\"");
        }
        if e.remove {
            out.push_str(" remove=\"true\"");
        }
        if e.has_index
            && let Some(idx) = e.new_index
        {
            out.push_str(&format!(" index=\"{idx}\""));
        }
        let has_parent = e.parent_changed;
        let elem_str = if e.create {
            e.new_node
                .map(|ni| new_nodes[ni].elem_xml.clone())
                .unwrap_or_default()
        } else if e.elem_changed
            && let (Some(oi), Some(ni)) = (e.old_node, e.new_node)
        {
            minimal_hippo_elem_diff(&old_nodes[oi], &new_nodes[ni])
        } else {
            String::new()
        };
        if !has_parent && elem_str.is_empty() {
            out.push_str("/>");
            continue;
        }
        out.push('>');
        if has_parent {
            match e.new_parent_name.as_deref() {
                None => out.push_str("<hlfl:parent xsi:nil=\"true\"/>"),
                Some("") => out.push_str("<hlfl:parent/>"),
                Some(p) => {
                    out.push_str("<hlfl:parent>");
                    super::xml::escape(p, &mut out);
                    out.push_str("</hlfl:parent>");
                }
            }
        }
        out.push_str(&elem_str);
        out.push_str("</hlfl:item>");
    }
    out
}

fn minimal_hippo_elem_diff(old: &HippoNode, new: &HippoNode) -> String {
    fn extract_title(xml: &str) -> Option<(usize, usize, &str)> {
        let a = xml.find("<hlfl:title>")?;
        let b = xml[a..].find("</hlfl:title>")?;
        Some((
            a,
            a + b + "</hlfl:title>".len(),
            &xml[a + "<hlfl:title>".len()..a + b],
        ))
    }
    if let (Some((oa, ob, _)), Some((na, nb, new_t))) =
        (extract_title(&old.elem_xml), extract_title(&new.elem_xml))
        && old.elem_xml[..oa] == new.elem_xml[..na]
        && old.elem_xml[ob..] == new.elem_xml[nb..]
    {
        return format!(
            "<hlfl:elem xsi:type=\"{}\"><hlfl:e><hlfl:title>{new_t}</hlfl:title></hlfl:e></hlfl:elem>",
            new.xsi_type
        );
    }
    new.elem_xml.clone()
}

fn key_parameters(
    ex: &mut Execution,
    cfg: &Configuration,
    form_id: brace::Guid,
    spec: &FormSpec,
    form: &ServerForm,
) -> Result<Vec<KeyParameter>, QueryError> {
    let declared = spec.key_parameters();
    if declared.is_empty() {
        return Ok(Vec::new());
    }
    let text = form_xml_text(cfg, form_id).unwrap_or_default();
    let this = Value::Object(form.form.clone());
    let params = ex
        .get_member(&this, "Параметры")
        .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?;
    let mut out = Vec::with_capacity(declared.len());
    for (name, ty) in declared {
        let value = ex
            .get_member(&params, name)
            .and_then(|v| {
                let own = crate::opaque::type_name(&v);
                match FIXED.iter().find(|(t, ..)| own == Some(*t)) {
                    Some((_, fixed, of)) => {
                        let empty = ex.construct_by_name(of, &mut [])?;
                        ex.construct_by_name(fixed, &mut [Arg::Val(empty)])
                    }
                    None => spec.parameter_value(ex, name, &v),
                }
            })
            .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?;
        let taken = match written_type(ex, name, &value)? {
            Some(q) => super::descr::parameter_accepts(cfg, ty, &q),
            None => !super::descr::is_single_type(cfg, ty),
        };
        if !taken {
            return Err(QueryError::Unobserved(format!(
                "the key parameter {name} of the form: a value of another type than declared ({})",
                type_name_of(ex, &value)
            )));
        }
        let (described, ty) = super::descr::parameter_type(cfg, &text, name, ty).map_err(|e| {
            QueryError::Unobserved(format!("the key parameter {name} of the form: {e:?}"))
        })?;
        out.push(KeyParameter {
            name: name.to_string(),
            value,
            described,
            ty,
            place: spec
                .parameter_names()
                .iter()
                .position(|p| p == name)
                .unwrap_or(out.len()),
        });
    }
    Ok(out)
}

fn written_type(
    ex: &mut Execution,
    name: &str,
    value: &Value,
) -> Result<Option<String>, QueryError> {
    let refused = |ex: &mut Execution, why: &str| {
        let ty = type_name_of(ex, value);
        QueryError::Unobserved(format!("the key parameter {name} of the form: {ty}: {why}"))
    };
    let mut xml = String::new();
    if let Err(e) = write_field_value(&mut xml, ex, &super::descr::FieldType::default(), value) {
        return Err(refused(ex, &e.told()));
    }
    let tag = xml.split('>').next().unwrap_or_default();
    if tag.contains(" xsi:nil=\"true\"") {
        return Ok(None);
    }
    let ty = (tag.split_once(" xsi:type=\"")).and_then(|(_, t)| t.split_once('"'));
    match ty {
        Some((ty, _)) => Ok(Some(ty.to_string())),
        None => Err(refused(ex, "a value written without its type")),
    }
}

struct Prms<'a> {
    objform: bool,
    list_form: bool,
    main: bool,
    report: bool,
    choice: bool,
    keyed: &'a [KeyParameter],
    declared: usize,
    record_key: Option<&'a str>,
    purpose: Option<&'a str>,
    constants: bool,
}

fn write_keyed_fields(out: &mut String, keyed: &[KeyParameter]) {
    for k in keyed {
        out.push_str(&format!("<uo:field id=\"{}\" name=\"", k.place));
        escape(&k.name, out);
        out.push_str("\">");
        out.push_str(&k.described);
        out.push_str("</uo:field>");
    }
}

const FIXED: [(&str, &str, &str); 3] = [
    ("v8:FixedStructure", "ФиксированнаяСтруктура", "Структура"),
    ("v8:FixedMap", "ФиксированноеСоответствие", "Соответствие"),
    ("v8:FixedArray", "ФиксированныйМассив", "Массив"),
];

fn write_keyed_values(
    out: &mut String,
    ex: &mut Execution,
    keyed: &[KeyParameter],
) -> Result<(), QueryError> {
    for k in keyed {
        match (&k.value, k.ty.fixed_length, k.ty.length) {
            (Value::String(s), true, Some(length)) => {
                let mut s = s.to_string_lossy();
                let missing = (length as usize).saturating_sub(s.chars().count());
                s.extend(std::iter::repeat_n(' ', missing));
                write_field_value(out, ex, &k.ty, &Value::from(s.as_str()))?;
            }
            (v, ..) if k.ty.ids.len() == 1 && FIXED.iter().any(|(_, t, _)| is_of(v, t)) => {
                write_xdto_value(out, ex, v, false)?;
            }
            _ => write_field_value(out, ex, &k.ty, &k.value)?,
        }
    }
    Ok(())
}

fn command_row_use(text: &str) -> Vec<(String, (String, Option<String>))> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for commands in doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "Commands")
    {
        for c in commands
            .children()
            .filter(|n| n.tag_name().name() == "Command")
        {
            let child = |name: &str| {
                c.children()
                    .find(|n| n.tag_name().name() == name)
                    .and_then(|n| n.text())
                    .map(str::to_string)
            };
            if let (Some(name), Some(u)) = (c.attribute("name"), child("CurrentRowUse")) {
                out.push((name.to_string(), (u, child("AssociatedTableElementId"))));
            }
        }
    }
    out
}

fn form_prop_text(text: &str, name: &str) -> Option<String> {
    let doc = xml_tree::parse(text).ok()?;
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name() == name)
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
}

fn item_by_path(items: &[form_model::Item], path: &str) -> Option<(i32, form_model::ItemKind)> {
    items.iter().find_map(|i| {
        if i.props.data_path.as_deref() == Some(path) {
            Some((i.id, i.kind.clone()))
        } else {
            item_by_path(&i.children, path)
        }
    })
}

fn item_id(items: &[form_model::Item], name: &str) -> Option<i32> {
    items.iter().find_map(|it| {
        if it.name == name {
            Some(it.id)
        } else {
            item_id(&it.children, name)
        }
    })
}

fn write_prms(
    out: &mut String,
    ex: &mut Execution,
    t: &Target,
    p: &Prms<'_>,
    key: Option<&Value>,
) -> Result<(), QueryError> {
    let Prms {
        objform,
        list_form,
        main,
        report,
        choice,
        keyed,
        declared: n,
        record_key,
        purpose: purpose_key,
        constants,
    } = *p;
    const HEAD: &str = "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\">";
    const PURPOSE: &str = "name=\"PurposeUseKey\" nameRu=\"КлючНазначенияИспользования\">\
<uo:type length=\"0\">9b6abf8b-0173-48e5-b0a0-83b21fcf63c5</uo:type></uo:field>";
    if list_form {
        out.push_str(HEAD);
        write_keyed_fields(out, keyed);
        out.push_str(&format!(
            "<uo:field id=\"{n}\" name=\"ChoiceMode\" nameRu=\"РежимВыбора\"><uo:type>5d4125ad-f6e7-4313-be32-f71d0ab60915</uo:type></uo:field>\
<uo:field id=\"{}\" ",
            11 + n
        ));
        out.push_str(PURPOSE);
        out.push_str("</uo:structure></descriptions><type>parameters</type><data>");
        write_keyed_values(out, ex, keyed)?;
        out.push_str(&format!("<uo:v>{choice}</uo:v><uo:v/></data></prms>"));
        return Ok(());
    }
    if constants {
        if !keyed.is_empty() {
            return Err(QueryError::Unobserved(
                "the key parameters of the form of a constant".into(),
            ));
        }
        out.push_str(HEAD);
        out.push_str(
            "<uo:field id=\"0\" name=\"Key\" nameRu=\"Ключ\"><uo:type/></uo:field>\
<uo:field id=\"1\" name=\"VersionNumberSwitchToDataHistoryVersion\" nameRu=\"НомерВерсииПереходаНаВерсиюИсторииДанных\"><uo:type/></uo:field>\
<uo:field id=\"2\" ",
        );
        out.push_str(PURPOSE);
        out.push_str(
            "</uo:structure></descriptions><type>parameters</type><data><uo:v xsi:nil=\"true\"/>\
<uo:v xsi:nil=\"true\"/><uo:v/></data></prms>",
        );
        return Ok(());
    }
    if let Some(key_type) = record_key {
        out.push_str(HEAD);
        write_keyed_fields(out, keyed);
        out.push_str(&format!(
            "<uo:field id=\"{n}\" name=\"Key\" nameRu=\"Ключ\"><uo:type>{key_type}</uo:type></uo:field>\
<uo:field id=\"{}\" name=\"VersionNumberSwitchToDataHistoryVersion\" nameRu=\"НомерВерсииПереходаНаВерсиюИсторииДанных\"><uo:type/></uo:field>\
<uo:field id=\"{}\" ",
            n + 3,
            n + 4
        ));
        out.push_str(PURPOSE);
        out.push_str("</uo:structure></descriptions><type>parameters</type><data>");
        write_keyed_values(out, ex, keyed)?;
        match key.filter(|k| !matches!(k, Value::Undefined)) {
            Some(k) => write_value(out, ex, k)?,
            None => out.push_str("<uo:v/>"),
        }
        out.push_str("<uo:v xsi:nil=\"true\"/><uo:v/></data></prms>");
        return Ok(());
    }
    if !objform && !main {
        if keyed.is_empty() {
            out.push_str(
                "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" \
seqUo=\"0\"><uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
            );
            return Ok(());
        }
        out.push_str(HEAD);
        write_keyed_fields(out, keyed);
        out.push_str("</uo:structure></descriptions><type>parameters</type><data>");
        write_keyed_values(out, ex, keyed)?;
        out.push_str("</data></prms>");
        return Ok(());
    }
    if !objform {
        let purpose = if report { 12 + n } else { n };
        out.push_str(HEAD);
        write_keyed_fields(out, keyed);
        out.push_str(&format!("<uo:field id=\"{purpose}\" "));
        out.push_str(PURPOSE);
        out.push_str("</uo:structure></descriptions><type>parameters</type><data>");
        write_keyed_values(out, ex, keyed)?;
        match purpose_key {
            Some(k) => {
                out.push_str("<uo:v>");
                super::xml::escape(k, out);
                out.push_str("</uo:v></data></prms>");
            }
            None => out.push_str("<uo:v/></data></prms>"),
        }
        return Ok(());
    }
    let ref_type = t
        .object
        .generated_types
        .iter()
        .find(|g| g.category == "Ref")
        .map(|g| g.type_id.to_string())
        .ok_or_else(|| QueryError::Unobserved("the reference type of the object".into()))?;
    let chart = t.object.kind == MdKind::ChartOfCharacteristicTypes;
    let groups = t.object.kind == MdKind::Catalog
        && matches!(
            t.object.prop("Hierarchical"),
            Some(md_model::Value::Bool(true))
        )
        && !matches!(
            t.object.prop("HierarchyType"),
            Some(md_model::Value::Text(h)) if h == "HierarchyOfItems"
        );
    out.push_str(HEAD);
    write_keyed_fields(out, keyed);
    out.push_str(&format!(
        "<uo:field id=\"{n}\" name=\"Key\" nameRu=\"Ключ\"><uo:type>{ref_type}</uo:type></uo:field>\
<uo:field id=\"{}\" name=\"VersionNumberSwitchToDataHistoryVersion\" nameRu=\"НомерВерсииПереходаНаВерсиюИсторииДанных\"><uo:type/></uo:field>\
<uo:field id=\"{}\" ",
        8 + n,
        if chart {
            11
        } else if groups {
            10
        } else {
            9
        } + n
    ));
    out.push_str(PURPOSE);
    out.push_str("</uo:structure></descriptions><type>parameters</type><data>");
    write_keyed_values(out, ex, keyed)?;
    let k = match key {
        Some(k) if !matches!(k, Value::Undefined) => value_text(ex, k)?.unwrap_or_default(),
        _ => "00000000-0000-0000-0000-000000000000".to_string(),
    };
    out.push_str(&format!(
        "<uo:v>{k}</uo:v><uo:v xsi:nil=\"true\"/><uo:v/></data></prms>"
    ));
    Ok(())
}

fn table_classes(
    form: &str,
    desc: &form_model::FormDesc,
    descr: &Descr,
) -> Result<Vec<(i32, String)>, QueryError> {
    fn walk(items: &[form_model::Item], out: &mut Vec<(i32, String, String)>) {
        for it in items {
            if it.kind == form_model::ItemKind::Table {
                let path = it.props.data_path.clone().unwrap_or_default();
                out.push((it.id, path, it.name.clone()));
            }
            walk(&it.children, out);
        }
    }
    fn names(items: &[form_model::Item], out: &mut Vec<(String, String)>) {
        for it in items {
            if it.kind == form_model::ItemKind::Table {
                out.push((
                    it.name.clone(),
                    it.props.data_path.clone().unwrap_or_default(),
                ));
            }
            names(&it.children, out);
        }
    }
    let mut tables = Vec::new();
    walk(&desc.items, &mut tables);
    let mut paths_by_name = Vec::new();
    names(&desc.items, &mut paths_by_name);
    tables.sort_by_key(|(id, _, _)| *id);
    let mut out = Vec::new();
    for (id, path, name) in tables {
        if path.is_empty() {
            continue;
        }
        let attr = desc.attributes.iter().find(|a| a.name == path);
        let class = match attr.map(|a| a.ty.kind()) {
            Some(form_model::TypeKind::DynamicList) => "<ccn>universalList</ccn>".to_string(),
            Some(form_model::TypeKind::ValueList) => "<ccn>valueList</ccn>".to_string(),
            Some(form_model::TypeKind::ValueTree) => "<ccn>universalTree</ccn>".to_string(),
            Some(form_model::TypeKind::ValueTable) => "<ccn>universalCollection</ccn>".to_string(),
            _ => {
                let rooted = format!("root.{path}");
                let list_field = path.rsplit_once('.').is_some_and(|(head, field)| {
                    descr
                        .structure(&format!("root.{head}"))
                        .and_then(|st| st.fields.iter().find(|f| f.name.as_deref() == Some(field)))
                        .is_some_and(
                            |f| matches!(&f.ty, FieldKind::Value(ty) if ty.ids == [VALUE_LIST]),
                        )
                });
                if list_field {
                    out.push((id, "<ccn>valueList</ccn>".to_string()));
                    continue;
                }
                let is_composer = |composer_path: &str| {
                    let composer_id = super::descr::settings_composer_type_id();
                    let attr_is_composer = desc.attributes.iter().any(|a| {
                        bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(composer_path)
                            && a.ty.types.iter().any(|t| t == "dcsset:SettingsComposer")
                    });
                    let field_is_composer =
                        composer_path.rsplit_once('.').is_some_and(|(head, field)| {
                            descr.structure(&format!("root.{head}")).is_some_and(|st| {
                                st.fields.iter().any(|f| {
                                    (f.name.as_deref().is_some_and(|n| {
                                        bsl_prim::fold_name(n) == bsl_prim::fold_name(field)
                                    }) || f.name_ru.as_deref().is_some_and(|n| {
                                        bsl_prim::fold_name(n) == bsl_prim::fold_name(field)
                                    })) && matches!(
                                        &f.ty,
                                        FieldKind::Value(ty)
                                            if composer_id
                                                .as_ref()
                                                .is_some_and(|cid| ty.ids.contains(cid))
                                    )
                                })
                            })
                        });
                    attr_is_composer || field_is_composer
                };
                let user_settings_table = path
                    .rsplit_once('.')
                    .filter(|(_, tail)| {
                        tail.eq_ignore_ascii_case("UserSettings")
                            || bsl_prim::fold_name(tail) == "пользовательскиенастройки"
                    })
                    .is_some_and(|(composer_path, _)| is_composer(composer_path));
                if let Some((_, part)) = settings_parts(&path).find(|(c, _)| is_composer(c))
                    && let Some(class) = settings_table_class(part)
                {
                    out.push((id, format!("<ccn>{class}</ccn>")));
                    continue;
                }
                if let Some(class) = item_part(&path)
                    .filter(|(table, _)| {
                        paths_by_name.iter().any(|(name, path)| {
                            bsl_prim::fold_name(name) == bsl_prim::fold_name(table)
                                && settings_parts(path)
                                    .any(|(c, part)| part.is_empty() && is_composer(c))
                        })
                    })
                    .and_then(|(_, part)| settings_table_class(part).filter(|_| !part.is_empty()))
                {
                    out.push((id, format!("<ccn>{class}</ccn>")));
                    continue;
                }
                if user_settings_table {
                    out.push((id, "<ccn>dataCompositionSelectedSettings</ccn>".to_string()));
                    continue;
                }
                match descr.collection(&rooted) {
                    Some(c) if c.line_no == Some(super::descr::RECORD_SET_LINE) => format!(
                        "<ccn>universalCollection</ccn><rif>{}</rif><activeFieldId>-5</activeFieldId>\
                         <ornf>{}</ornf>",
                        super::descr::RECORD_SET_LINE,
                        super::descr::SOURCE_LINE_ID
                    ),
                    Some(c) if c.line_no == Some(super::descr::EXT_DIMENSIONS_LINE) => {
                        let mut class = format!(
                            "<ccn>universalCollection</ccn><rif>-2</rif><ornf>{}</ornf>\
<predefinedFieldId>{}</predefinedFieldId>",
                            super::descr::SOURCE_LINE_ID,
                            super::descr::EXT_DIMENSION_PREDEFINED
                        );
                        let fixed = descr.structure(&c.item).into_iter().flat_map(|s| &s.fields);
                        for f in fixed.filter(|f| {
                            f.id == super::descr::EXT_DIMENSION_TYPE
                                || f.id.starts_with("0:") && f.id != super::descr::SOURCE_LINE_ID
                        }) {
                            class.push_str(&format!(
                                "<predefinedDependentFieldId>{}</predefinedDependentFieldId>",
                                f.id
                            ));
                        }
                        class
                    }
                    Some(c) if c.line_no.is_some() => format!(
                        "<ccn>universalCollection</ccn><rif>-2</rif><ornf>{}</ornf>",
                        super::descr::SOURCE_LINE_ID
                    ),
                    Some(_) => "<ccn>universalCollection</ccn>".to_string(),
                    None if path
                        .match_indices('.')
                        .any(|(i, _)| path.get(..i).is_some_and(&is_composer)) =>
                    {
                        eprintln!(
                            "yellowcode: {form}: the class of the table {name} ({id}) of {path} is not known, the table goes without it"
                        );
                        continue;
                    }
                    None => {
                        return Err(QueryError::Unobserved(format!(
                            "the class of a table of {path}"
                        )));
                    }
                }
            }
        };
        out.push((id, class));
    }
    Ok(out)
}

fn settings_parts(path: &str) -> impl Iterator<Item = (&str, &str)> {
    let steps = path.split('.').scan(0, |at, segment| {
        let from = *at;
        *at += segment.len() + 1;
        Some((from, segment))
    });
    steps.filter_map(move |(at, segment)| {
        let named =
            segment.eq_ignore_ascii_case("Settings") || bsl_prim::fold_name(segment) == "настройки";
        let composer = path.get(..at.checked_sub(1)?)?;
        named.then(|| (composer, path.get(at + segment.len() + 1..).unwrap_or("")))
    })
}

fn item_part(path: &str) -> Option<(&str, &str)> {
    let (table, part) = path.strip_prefix("Items.")?.split_once(".CurrentData.")?;
    Some((table, part.strip_prefix("Item")?))
}

fn settings_table_class(part: &str) -> Option<&'static str> {
    let is = |names: &[&str]| {
        names
            .iter()
            .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(part))
    };
    Some(if is(&[""]) {
        "dataCompositionSettingsStructure"
    } else if is(&["DataParameters", "OutputParameters"]) {
        "dataCompositionParameterValues"
    } else if is(&["UserFields"]) {
        "dataCompositionUserFields"
    } else if is(&["GroupFields"]) {
        "dataCompositionGroupFields"
    } else if is(&["Filter", "Отбор"]) {
        "dataCompositionFilter"
    } else if is(&["Selection", "Выбор"]) {
        "dataCompositionSelectedFields"
    } else if is(&["Order", "Порядок"]) {
        "dataCompositionOrder"
    } else if is(&["ConditionalAppearance", "УсловноеОформление"]) {
        "dataCompositionConditionalAppearance"
    } else if is(&[
        "GroupFields.GroupFieldsAvailableFields",
        "Selection.SelectionAvailableFields",
        "Filter.FilterAvailableFields",
        "Order.OrderAvailableFields",
        "Выбор.ДоступныеПоляВыбора",
        "Отбор.ДоступныеПоляОтбора",
        "Порядок.ДоступныеПоляПорядка",
    ]) {
        "dataCompositionAvailableFields"
    } else {
        return None;
    })
}

fn opening_cba(cfg: &Configuration, params: &[(String, Param)]) -> Option<&'static str> {
    let find = |target: &str| {
        params
            .iter()
            .find(|(n, _)| crate::names::same(n, target))
            .map(|(_, p)| p)
    };
    if let Some(Param::Text { ty, text }) =
        find("ChoiceByAdding").or_else(|| find("ВыборДобавлением"))
        && ty == "xs:boolean"
    {
        if text == "true" {
            return Some("true");
        }
        if text == "false" {
            return Some("false");
        }
    }
    if super::session::compat_code(cfg) < 80323 {
        Some("false")
    } else {
        None
    }
}

#[derive(Default)]
struct FocusXml {
    default_item: bool,
    default_button: bool,
    button_importance: Option<String>,
    read_only: bool,
    enabled_false: bool,
    visible_false: bool,
    skip_on_input: Option<String>,
    warn_on_edit: Option<String>,
    behavior: Option<String>,
    collapsed: bool,
    hyperlink: bool,
}

fn focus_xml_map(text: &str) -> std::collections::HashMap<i32, FocusXml> {
    let mut map = std::collections::HashMap::new();
    let Ok(doc) = xml_tree::parse(text) else {
        return map;
    };
    let Some(child_items) = doc
        .root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
    else {
        return map;
    };
    for n in child_items.descendants().filter(|n| n.is_element()) {
        let Some(id) = n.attribute("id").and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        let mut meta = FocusXml::default();
        for c in n.children().filter(|c| c.is_element()) {
            let val = c.text().map(str::trim).unwrap_or("");
            match c.tag_name().name() {
                "DefaultItem" => meta.default_item = val == "true",
                "DefaultButton" => meta.default_button = val == "true",
                "ButtonImportance" => meta.button_importance = Some(val.to_string()),
                "ReadOnly" => meta.read_only = val == "true",
                "Enabled" => meta.enabled_false = val == "false",
                "Visible" => meta.visible_false = val == "false",
                "SkipOnInput" => meta.skip_on_input = Some(val.to_string()),
                "WarningOnEditRepresentation" => meta.warn_on_edit = Some(val.to_string()),
                "Behavior" => meta.behavior = Some(val.to_string()),
                "Collapsed" => meta.collapsed = val == "true",
                "Hyperlink" => meta.hyperlink = val == "true",
                _ => {}
            }
        }
        map.insert(id, meta);
    }
    map
}

fn live_items(
    items: &[form_model::Item],
    set: &crate::items::ItemsObject,
    created_id: impl Fn(&str) -> Option<i32>,
) -> Option<Vec<form_model::Item>> {
    use crate::items::ItemObject;

    let created = set.created();
    if created.is_empty() && !set.has_moves() {
        return None;
    }
    fn described<'a>(items: &'a [form_model::Item], name: &str) -> Option<&'a form_model::Item> {
        items.iter().find_map(|it| {
            if crate::names::same(&it.name, name) {
                Some(it)
            } else {
                described(&it.children, name)
            }
        })
    }
    fn build(
        obj: &ItemObject,
        items: &[form_model::Item],
        created_id: &dyn Fn(&str) -> Option<i32>,
    ) -> Option<form_model::Item> {
        let live: Vec<form_model::Item> = obj
            .live_children()
            .iter()
            .filter_map(|c| build(c, items, created_id))
            .collect();
        if let Some(d) = described(items, obj.name()) {
            let mut it = d.clone();
            if !live.is_empty() || it.children.is_empty() {
                it.children = live;
            }
            return Some(it);
        }
        obj.created_at()?;
        let mut props = form_model::Props::default();
        if let Some(Value::String(p)) = obj.property("ПутьКДанным") {
            props.data_path = Some(p.to_string_lossy());
        }
        Some(form_model::Item {
            id: created_id(obj.name())?,
            name: obj.name().to_string(),
            kind: obj.current_kind(),
            props,
            children: live,
            parts: Vec::new(),
        })
    }

    let mut top: Vec<form_model::Item> = Vec::new();
    for it in items {
        match set.by_name(&it.name) {
            Some(obj) if obj.parent_name().is_some() => {}
            Some(obj) => top.extend(build(&obj, items, &created_id)),
            None => top.push(it.clone()),
        }
    }
    for (obj, at) in &created {
        if obj.parent_name().is_some() {
            continue;
        }
        let Some(it) = build(obj, items, &created_id) else {
            continue;
        };
        match at
            .before
            .as_deref()
            .and_then(|b| top.iter().position(|x| crate::names::same(&x.name, b)))
        {
            Some(k) => top.insert(k, it),
            None => top.push(it),
        }
    }
    Some(top)
}

#[allow(clippy::too_many_arguments)]
fn finalize_current_element(
    items: &[form_model::Item],
    form_text: &str,
    form: &ServerForm,
    set: Option<&crate::items::ItemsObject>,
    fo_hidden: &std::collections::BTreeSet<String>,
    user_hidden: &std::collections::BTreeSet<String>,
    unviewable_items: &std::collections::HashSet<String>,
    autonumbered_obj: bool,
    v85: bool,
    bar_button: &dyn Fn(&str) -> Option<i32>,
) -> (Option<i32>, bool) {
    use form_model::ItemKind as K;

    let xml = focus_xml_map(form_text);
    let pages: std::collections::HashMap<i32, String> =
        page_states(items, form).into_iter().collect();

    let is_visible = |it: &form_model::Item| -> bool {
        if fo_hidden.contains(&it.name)
            || user_hidden.contains(&it.name)
            || unviewable_items.contains(&it.name)
            || super::elements::field_without_data_path(it)
        {
            return false;
        }
        if let Some(Value::Bool(v)) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("Видимость"))
        {
            return v;
        }
        !xml.get(&it.id).is_some_and(|m| m.visible_false)
    };
    let is_enabled = |it: &form_model::Item| -> bool {
        if let Some(Value::Bool(v)) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("Доступность"))
        {
            return v;
        }
        !xml.get(&it.id).is_some_and(|m| m.enabled_false)
    };
    let is_read_only = |it: &form_model::Item| -> bool {
        if let Some(Value::Bool(v)) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("ТолькоПросмотр"))
        {
            return v;
        }
        xml.get(&it.id).is_some_and(|m| m.read_only)
    };
    let is_collapsed = |it: &form_model::Item| -> bool {
        if let Some(Value::Bool(v)) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("Свернута"))
        {
            return v;
        }
        xml.get(&it.id).is_some_and(|m| m.collapsed)
    };
    let is_default_button = |it: &form_model::Item| -> bool {
        if let Some(Value::Bool(v)) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("КнопкаПоУмолчанию"))
        {
            return v;
        }
        xml.get(&it.id).is_some_and(|m| m.default_button)
    };
    let is_default_item = |it: &form_model::Item| -> bool {
        if let Some(Value::Bool(v)) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("АктивизироватьПоУмолчанию"))
        {
            return v;
        }
        xml.get(&it.id).is_some_and(|m| m.default_item)
    };
    let button_importance_main = |it: &form_model::Item| -> bool {
        if let Some(v) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("Важность"))
            && let Some((ty, name)) = bsl_stdlib::api::system_enum_names(&v)
            && ty == "ButtonImportance"
        {
            return name == "Main";
        }
        xml.get(&it.id).and_then(|m| m.button_importance.as_deref()) == Some("Main")
    };
    let button_skipped = |it: &form_model::Item| -> bool {
        if let Some(Value::Bool(v)) = set
            .and_then(|a| a.by_name(&it.name))
            .and_then(|i| i.property("ПропускатьПриВводе"))
        {
            return v;
        }
        match xml.get(&it.id).and_then(|m| m.skip_on_input.as_deref()) {
            Some("true") => true,
            Some("false") => false,
            _ => {
                if v85 {
                    !button_importance_main(it)
                } else {
                    !is_default_button(it)
                }
            }
        }
    };

    let is_activatable = |it: &form_model::Item, allow_decor: bool| -> bool {
        if !is_visible(it) {
            return false;
        }
        match &it.kind {
            K::InputField
            | K::CheckBoxField
            | K::RadioButtonField
            | K::SpreadSheetDocumentField
            | K::Stub(_) => !is_read_only(it) && is_enabled(it),
            K::Table | K::Button => is_enabled(it),
            K::LabelDecoration | K::PictureDecoration if allow_decor => {
                is_enabled(it) && xml.get(&it.id).is_some_and(|m| m.hyperlink)
            }
            _ => false,
        }
    };

    let active_page_name = |pages_item: &form_model::Item| -> Option<String> {
        if let Some(cp) = pages.get(&pages_item.id) {
            return Some(cp.clone());
        }
        pages_item
            .children
            .iter()
            .find(|c| matches!(c.kind, K::Page) && is_visible(c))
            .map(|c| c.name.clone())
    };

    let group_open = |g: &form_model::Item| -> bool {
        if !is_visible(g) || !is_enabled(g) {
            return false;
        }
        if matches!(g.kind, K::UsualGroup) {
            match xml.get(&g.id).and_then(|m| m.behavior.as_deref()) {
                Some("Collapsible") if is_collapsed(g) => return false,
                Some("PopUp") => return false,
                _ => {}
            }
        }
        true
    };

    if let Some(Value::Object(obj)) = form.form.assigned_current_item()
        && let Some(target_name) = obj
            .as_any()
            .downcast_ref::<crate::items::ItemObject>()
            .map(|i| i.name().to_string())
    {
        #[allow(clippy::too_many_arguments)]
        fn find_explicit(
            items: &[form_model::Item],
            target: &str,
            is_visible: &dyn Fn(&form_model::Item) -> bool,
            is_activatable: &dyn Fn(&form_model::Item, bool) -> bool,
            group_open: &dyn Fn(&form_model::Item) -> bool,
            active_page_name: &dyn Fn(&form_model::Item) -> Option<String>,
        ) -> Option<i32> {
            for it in items {
                if crate::names::same(&it.name, target) {
                    return is_activatable(it, true).then_some(it.id);
                }
                if !is_visible(it) {
                    continue;
                }
                match &it.kind {
                    K::UsualGroup => {
                        if !group_open(it) {
                            continue;
                        }
                    }
                    K::Pages => {
                        let Some(active) = active_page_name(it) else {
                            continue;
                        };
                        for p in &it.children {
                            if matches!(p.kind, K::Page)
                                && crate::names::same(&p.name, &active)
                                && let Some(id) = find_explicit(
                                    &p.children,
                                    target,
                                    is_visible,
                                    is_activatable,
                                    group_open,
                                    active_page_name,
                                )
                            {
                                return Some(id);
                            }
                        }
                        continue;
                    }
                    K::Table | K::Popup | K::ContextMenu | K::ColumnGroup => continue,
                    _ => {}
                }
                if let Some(id) = find_explicit(
                    &it.children,
                    target,
                    is_visible,
                    is_activatable,
                    group_open,
                    active_page_name,
                ) {
                    return Some(id);
                }
            }
            None
        }
        if let Some(id) = find_explicit(
            items,
            &target_name,
            &is_visible,
            &is_activatable,
            &group_open,
            &active_page_name,
        ) {
            return (Some(id), true);
        }
        if let Some(id) = bar_button(&target_name) {
            return (Some(id), true);
        }
    }

    let field_skipped = |it: &form_model::Item| -> bool {
        let meta = xml.get(&it.id);
        match meta.and_then(|m| m.skip_on_input.as_deref()) {
            Some("true") => true,
            Some("false") => false,
            _ => match meta.and_then(|m| m.warn_on_edit.as_deref()) {
                Some("Show") => true,
                Some("DontShow") => false,
                _ => {
                    autonumbered_obj
                        && matches!(
                            it.props.data_path.as_deref(),
                            Some("Объект.Code" | "Объект.Number" | "Объект.Код" | "Объект.Номер")
                        )
                }
            },
        }
    };
    let explicit_skip = |it: &form_model::Item| -> bool {
        xml.get(&it.id).and_then(|m| m.skip_on_input.as_deref()) == Some("true")
    };

    #[allow(clippy::too_many_arguments)]
    fn walk_focus(
        items: &[form_model::Item],
        pass: u8,
        is_visible: &dyn Fn(&form_model::Item) -> bool,
        is_activatable: &dyn Fn(&form_model::Item, bool) -> bool,
        group_open: &dyn Fn(&form_model::Item) -> bool,
        active_page_name: &dyn Fn(&form_model::Item) -> Option<String>,
        is_default_item: &dyn Fn(&form_model::Item) -> bool,
        field_skipped: &dyn Fn(&form_model::Item) -> bool,
        explicit_skip: &dyn Fn(&form_model::Item) -> bool,
        button_skipped: &dyn Fn(&form_model::Item) -> bool,
    ) -> Option<i32> {
        for it in items {
            if !is_visible(it) {
                continue;
            }
            match &it.kind {
                K::InputField
                | K::CheckBoxField
                | K::RadioButtonField
                | K::SpreadSheetDocumentField
                | K::Stub(_) => {
                    if is_activatable(it, false) {
                        if pass == 0 {
                            if is_default_item(it) {
                                return Some(it.id);
                            }
                        } else if !field_skipped(it) {
                            return Some(it.id);
                        }
                    }
                    continue;
                }
                K::Table => {
                    if is_activatable(it, false) {
                        if pass == 0 {
                            if is_default_item(it) {
                                return Some(it.id);
                            }
                        } else if !explicit_skip(it) {
                            return Some(it.id);
                        }
                    }
                    continue;
                }
                K::Button => {
                    if is_activatable(it, false)
                        && !button_skipped(it)
                        && (pass == 1 || is_default_item(it))
                    {
                        return Some(it.id);
                    }
                    continue;
                }
                K::UsualGroup => {
                    if !group_open(it) {
                        continue;
                    }
                    if let Some(id) = walk_focus(
                        &it.children,
                        pass,
                        is_visible,
                        is_activatable,
                        group_open,
                        active_page_name,
                        is_default_item,
                        field_skipped,
                        explicit_skip,
                        button_skipped,
                    ) {
                        return Some(id);
                    }
                }
                K::Pages => {
                    if !group_open(it) {
                        continue;
                    }
                    let Some(active) = active_page_name(it) else {
                        continue;
                    };
                    for p in &it.children {
                        if matches!(p.kind, K::Page)
                            && crate::names::same(&p.name, &active)
                            && group_open(p)
                            && let Some(id) = walk_focus(
                                &p.children,
                                pass,
                                is_visible,
                                is_activatable,
                                group_open,
                                active_page_name,
                                is_default_item,
                                field_skipped,
                                explicit_skip,
                                button_skipped,
                            )
                        {
                            return Some(id);
                        }
                    }
                }
                K::Page => {
                    if !group_open(it) {
                        continue;
                    }
                    if let Some(id) = walk_focus(
                        &it.children,
                        pass,
                        is_visible,
                        is_activatable,
                        group_open,
                        active_page_name,
                        is_default_item,
                        field_skipped,
                        explicit_skip,
                        button_skipped,
                    ) {
                        return Some(id);
                    }
                }
                _ => continue,
            }
        }
        None
    }

    if let Some(id) = walk_focus(
        items,
        0,
        &is_visible,
        &is_activatable,
        &group_open,
        &active_page_name,
        &is_default_item,
        &field_skipped,
        &explicit_skip,
        &button_skipped,
    ) {
        return (Some(id), true);
    }

    let id = walk_focus(
        items,
        1,
        &is_visible,
        &is_activatable,
        &group_open,
        &active_page_name,
        &is_default_item,
        &field_skipped,
        &explicit_skip,
        &button_skipped,
    );
    (id, false)
}

fn current_pages(items: &[form_model::Item], form: &ServerForm) -> String {
    let mut out = String::new();
    for (id, cp) in page_states(items, form) {
        out.push_str(&format!("<g id=\"{id}\" cp=\""));
        escape(&cp, &mut out);
        out.push_str("\"/>");
    }
    out
}

pub(crate) fn page_states(items: &[form_model::Item], form: &ServerForm) -> Vec<(i32, String)> {
    let all = form.form.items().as_object().cloned();
    let mut out = Vec::new();
    fn walk(
        items: &[form_model::Item],
        all: Option<&bsl_vm::ObjRef>,
        out: &mut Vec<(i32, String)>,
    ) {
        for it in items {
            if matches!(it.kind, form_model::ItemKind::Pages) {
                let set = all
                    .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>())
                    .and_then(|a| a.by_name(&it.name))
                    .and_then(|g| g.property("ТекущаяСтраница"))
                    .and_then(|v| match v {
                        Value::Object(o) => o
                            .as_any()
                            .downcast_ref::<crate::items::ItemObject>()
                            .map(|p| p.name().to_string()),
                        _ => None,
                    });
                if let Some(cp) = set {
                    out.push((it.id, cp));
                }
            }
            walk(&it.children, all, out);
        }
    }
    walk(items, all.as_ref(), &mut out);
    out
}

fn current_rows(items: &[form_model::Item], form: &ServerForm) -> String {
    let all = form.form.items().as_object().cloned();
    let mut out = String::new();
    fn walk(items: &[form_model::Item], all: Option<&bsl_vm::ObjRef>, out: &mut String) {
        for it in items {
            if matches!(it.kind, form_model::ItemKind::Table) {
                let row = all
                    .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>())
                    .and_then(|a| a.by_name(&it.name))
                    .and_then(|t| t.property("ТекущаяСтрока"));
                if let Some(Value::Number(n)) = row {
                    let n = n.to_string();
                    out.push_str(&format!(
                        "<t id=\"{}\"><cr xsi:type=\"xs:decimal\">{n}</cr><srs><v8:Value xsi:type=\"xs:decimal\">{n}</v8:Value></srs></t>",
                        it.id
                    ));
                }
            }
            walk(&it.children, all, out);
        }
    }
    walk(items, all.as_ref(), &mut out);
    out
}

fn selected_dates(
    ex: &mut Execution,
    items: &[form_model::Item],
    form: &ServerForm,
) -> Result<String, QueryError> {
    fn walk<'a>(items: &'a [form_model::Item], out: &mut Vec<&'a form_model::Item>) {
        for it in items {
            if matches!(&it.kind, form_model::ItemKind::Stub(s) if s == "CalendarField") {
                out.push(it);
            }
            walk(&it.children, out);
        }
    }
    let mut fields = Vec::new();
    walk(items, &mut fields);
    let all = form.form.items().as_object().cloned();
    let mut out = String::new();
    for it in fields {
        let dates = all
            .as_ref()
            .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>())
            .and_then(|a| a.by_name(&it.name))
            .and_then(|f| f.property("ВыделенныеДаты"));
        let Some(dates) = dates.as_ref().and_then(bsl_stdlib::array_items) else {
            continue;
        };
        if dates.is_empty() {
            continue;
        }
        out.push_str(&format!("<f id=\"{}\"><sds>", it.id));
        for d in &dates {
            if !matches!(d, Value::Date(_)) {
                return Err(QueryError::Unobserved(format!(
                    "a selected date of {} that is not a date",
                    it.name
                )));
            }
            let text = bsl_stdlib::to_xml_string(ex, d)
                .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?;
            out.push_str("<v8:Value xsi:type=\"xs:dateTime\">");
            escape(&text, &mut out);
            out.push_str("</v8:Value>");
        }
        out.push_str("</sds></f>");
    }
    Ok(out)
}

fn list_presentation(o: &MdObject) -> String {
    folder_presentation(o)
}

struct Method {
    func: bool,
    name: String,
    export: bool,
    params: Vec<(bool, bool)>,
}

fn write_methods(out: &mut String, ctx: &[Method], woc: &[Method]) {
    let methods_empty = ctx.is_empty() && woc.is_empty();
    out.push_str(if methods_empty {
        "<methods/>"
    } else {
        "<methods>"
    });
    for (tag, list) in [("srvMtd", ctx), ("srvWOCMtd", woc)] {
        if list.is_empty() {
            continue;
        }
        open(out, tag, &[], false);
        for Method {
            func,
            name,
            export,
            params,
        } in list
        {
            let p = params.len().to_string();
            let mut a = vec![
                ("xmlns", "http://v8.1c.ru/8.2/managed-application/modules"),
                ("name", name.as_str()),
            ];
            if *export {
                a.push(("exp", "true"));
            }
            if !params.is_empty() {
                a.push(("params", p.as_str()));
            }
            let marked: String = params
                .iter()
                .enumerate()
                .filter(|(_, (def, by_val))| *def || *by_val)
                .map(|(i, (def, by_val))| {
                    format!(
                        "<param pos=\"{i}\"{}{}/>",
                        if *def { " def=\"true\"" } else { "" },
                        if *by_val { " dir=\"In\"" } else { "" }
                    )
                })
                .collect();
            let tag = if *func { "func" } else { "proc" };
            if marked.is_empty() {
                leaf(out, tag, &a, "");
            } else {
                open(out, tag, &a, false);
                out.push_str(&marked);
                end(out, tag);
            }
        }
        end(out, tag);
    }
    if !methods_empty {
        out.push_str("</methods>");
    }
}

fn module_server_methods(m: &bsl_compiler::CompiledModule) -> (Vec<Method>, Vec<Method>) {
    let mut ctx = Vec::new();
    let mut woc = Vec::new();
    for c in &m.methods {
        let d = c.directive.map(|d| format!("{d:?}")).unwrap_or_default();
        let entry = Method {
            func: format!("{:?}", c.kind) == "Function",
            name: c.name.name.to_string(),
            export: c.export,
            params: c
                .params
                .iter()
                .map(|p| (p.default.is_some(), p.by_val))
                .collect(),
        };
        match d.as_str() {
            "AtServer" | "" => ctx.push(entry),
            "AtServerNoContext" => woc.push(entry),
            _ => {}
        }
    }
    (ctx, woc)
}

fn server_methods(spec: &FormSpec) -> (Vec<Method>, Vec<Method>) {
    let Some(m) = spec.module() else {
        return (Vec::new(), Vec::new());
    };
    module_server_methods(m)
}

fn dri_attrs<'a>(present: &'a str, o: &MdObject) -> Vec<(&'static str, &'a str)> {
    let postable = postable(o);
    let mut a = vec![
        ("ir", "true"),
        ("pr", "true"),
        ("nopr", "true"),
        ("upr", "true"),
        ("er", "true"),
        ("epr", "true"),
        ("present", present),
    ];
    if postable {
        a.push(("pe", "true"));
    }
    if !matches!(o.prop("RealTimePosting"), Some(md_model::Value::Text(p)) if p == "Deny") {
        a.push(("op", "true"));
    }
    a
}

fn document_rights_attrs<'a>(
    flags: &[bool],
    present: &'a str,
    postable: bool,
    real_time: bool,
) -> Vec<(&'static str, &'a str)> {
    let mut a: Vec<(&'static str, &'a str)> = ["ir", "pr", "nopr", "upr", "er", "epr"]
        .iter()
        .zip(flags)
        .filter(|(_, f)| **f)
        .map(|(k, _)| (*k, "true"))
        .collect();
    a.push(("present", present));
    if postable {
        a.push(("pe", "true"));
    }
    if real_time {
        a.push(("op", "true"));
    }
    a
}

fn postable(o: &MdObject) -> bool {
    !matches!(o.prop("Posting"), Some(md_model::Value::Text(p)) if p == "Deny")
}

pub(super) fn described_appearance(cfg: &Configuration, o: &Opened) -> String {
    let form_id = o.described(cfg);
    (form_id.rsplit(':').next().and_then(brace::Guid::parse))
        .and_then(|form| form_xml_text(cfg, form))
        .map(|text| super::appearance::described_part_of_call(&text, &o.descr, &|_| None))
        .unwrap_or_default()
}

pub(super) fn appearance_of_call(
    app: &Application,
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
) -> Result<(String, String), QueryError> {
    let form_id = o.described(cfg);
    let Some(form) = form_id.rsplit(':').next().and_then(brace::Guid::parse) else {
        return Ok(Default::default());
    };
    let own_text = form_xml_text(cfg, form).unwrap_or_default();
    let made = o.form.form.property(crate::form::APPEARANCE);
    if made.is_none() && !super::appearance::has_described(&own_text) {
        return Ok(Default::default());
    }
    let descr = super::call::changed_descr(ex, cfg, o)?;
    let paths = journal_list_paths(
        app,
        ex,
        cfg,
        form,
        &o.form_id,
        &o.spec_items,
        &own_text,
        &descr,
    );
    let lists = |name: &str| {
        paths
            .iter()
            .find(|(n, ..)| n == name)
            .map(|(_, p, tp, i)| (p.clone(), tp.clone(), i.clone()))
    };
    let part = match made {
        Some(made) => match super::appearance::code_part_of_call(ex, &made, &descr, 0, &lists) {
            Ok(p) => p,
            Err(bsl_vm::CallError::Exc(e)) => {
                return Err(QueryError::Unobserved(super::exc_text(&e)));
            }
            Err(bsl_vm::CallError::Host(h)) => {
                let e = ex.error(h);
                return Err(QueryError::Unobserved(super::exc_text(&e)));
            }
        },
        None => super::appearance::described_part_of_call(&own_text, &descr, &lists),
    };
    if part.is_empty() {
        return Ok(Default::default());
    }
    if part.contains(" nameInt=\"\"") {
        eprintln!(
            "yellowcode: the form {}: the conditional appearance names a field the form does not have",
            o.form_id
        );
    }
    let offset = session_offset(ex);
    let tzo = if offset == 0 {
        String::new()
    } else {
        format!("<tzo>{}</tzo>", offset * 10_000)
    };
    Ok((part, tzo))
}

#[allow(clippy::too_many_arguments)]
fn journal_list_paths(
    app: &Application,
    ex: &mut Execution,
    cfg: &Configuration,
    form: brace::Guid,
    form_id: &str,
    items: &[form_model::Item],
    form_text: &str,
    descr: &super::descr::Descr,
) -> Vec<(String, Vec<String>, Vec<String>, String)> {
    let mut out = Vec::new();
    let Some(root) = descr.structure("root") else {
        return out;
    };
    let rights = super::rights::compute(app, ex, form_id);
    for f in &root.fields {
        let Some(name) = f.name.as_deref() else {
            continue;
        };
        let attr = super::dlist::list_attr(form_text, name);
        if !attr.table_own {
            continue;
        }
        let Some(main) = attr.main_table.as_deref() else {
            continue;
        };
        let Ok(mut t) = super::dlist::main_table(cfg, main) else {
            continue;
        };
        if super::dlist::with_own_query(ex, &mut t, &attr).is_err() {
            continue;
        }
        let stored = super::descr::stored_field_map(cfg, form, name)
            .ok()
            .flatten();
        let Ok(used) = super::dlist::used_fields_with_rights(
            &t,
            items,
            name,
            &attr.use_always,
            true,
            stored.as_deref(),
            &rights,
        ) else {
            continue;
        };
        let attr_id = f.id.clone();
        let mut push = |ru: &str, en: Option<&str>, id: u32| {
            out.push((
                format!("{name}.{ru}"),
                vec![attr_id.clone(), id.to_string()],
                vec![attr_id.clone()],
                format!("{name}.{}", en.unwrap_or(ru)),
            ));
        };
        for u in &used {
            push(&u.ru, u.en, u.id);
        }
        let mut next = used
            .iter()
            .map(|u| u.id)
            .filter(|id| *id != super::dlist::REF_FIELD)
            .max()
            .unwrap_or(0);
        for (en, ru) in [("DeletionMark", "ПометкаУдаления"), ("Posted", "Проведен")]
        {
            if !used.iter().any(|u| u.en == Some(en)) {
                next += 1;
                push(ru, Some(en), next);
            }
        }
    }
    out
}

pub(crate) fn session_offset(ex: &mut Execution) -> i64 {
    let at = |ex: &mut Execution, name: &str| match ex.call_global(name, &mut []) {
        Ok(Value::Date(d)) => Some(d.whole_seconds()),
        _ => None,
    };
    match (
        at(ex, "ТекущаяДатаСеанса"),
        at(ex, "ТекущаяУниверсальнаяДата"),
    ) {
        (Some(local), Some(utc)) => ((local - utc) as f64 / 60.0).round() as i64 * 60,
        _ => 0,
    }
}

fn reference_object(ex: &mut Execution, s: &Value) -> bool {
    let Ok(Some(obj)) = crate::data::object_of(ex, s) else {
        return false;
    };
    let full = ex
        .call_method(&obj, "Метаданные", &mut [], true)
        .and_then(|m| ex.call_method(&m, "ПолноеИмя", &mut [], true));
    matches!(full, Ok(Value::String(t)) if {
        let t = t.to_string_lossy();
        t.starts_with("Документ.") || t.starts_with("Справочник.")
    })
}

fn table_child_text(text: &str, table: &str, tag: &str) -> Option<String> {
    let doc = xml_tree::parse(text).ok()?;
    let t = doc
        .descendants()
        .find(|n| n.has_tag_name("Table") && n.attribute("name") == Some(table))?;
    t.children()
        .find(|c| c.is_element() && c.tag_name().name() == tag)
        .and_then(|c| c.text())
        .map(str::to_string)
}

fn value_type_fields(
    ex: &mut Execution,
    chart: &str,
    desc: &form_model::FormDesc,
) -> Result<String, QueryError> {
    let Some(main) = desc.attributes.iter().find(|a| a.main) else {
        return Ok(String::new());
    };
    fn walk<'a>(items: &'a [form_model::Item], out: &mut Vec<&'a form_model::Item>) {
        for it in items {
            out.push(it);
            walk(&it.children, out);
        }
    }
    let mut all = Vec::new();
    walk(&desc.items, &mut all);
    let paths = [
        format!("{}.ТипЗначения", main.name),
        format!("{}.ValueType", main.name),
    ];
    let fields: Vec<i32> = all
        .iter()
        .filter(|it| {
            it.props
                .data_path
                .as_deref()
                .is_some_and(|p| paths.iter().any(|q| q.eq_ignore_ascii_case(p)))
        })
        .map(|it| it.id)
        .collect();
    if fields.is_empty() {
        return Ok(String::new());
    }
    let failed = |e: Exception| {
        QueryError::Unobserved(format!(
            "the types of the chart {chart}: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let md = ex.global_property("Метаданные").map_err(failed)?;
    let charts = ex
        .get_member(&md, "ПланыВидовХарактеристик")
        .map_err(failed)?;
    let o = ex.get_member(&charts, chart).map_err(failed)?;
    let ty = ex.get_member(&o, "Тип").map_err(failed)?;
    let mut types = String::new();
    write_xdto(&mut types, ex, &ty)?;
    let types = types
        .strip_prefix("<uo:v>")
        .and_then(|t| t.strip_suffix("</uo:v>"))
        .unwrap_or_default();
    let mut out = String::new();
    for id in fields {
        out.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{id}\"><lf:field><lf:inputData><lf:avlTypes>{types}</lf:avlTypes>\
</lf:inputData></lf:field></lf:elemcs>"
        ));
    }
    Ok(out)
}

fn main_attribute_object<'a>(
    cfg: &'a Configuration,
    attributes: &[form_model::Attribute],
    form_text: &str,
) -> Option<&'a MdObject> {
    let main = attributes.iter().find(|a| a.main)?;
    let ty = main.ty.types.first()?;
    if ty == "cfg:DynamicList" {
        let table = super::dlist::list_attr(form_text, &main.name).main_table?;
        let (kind, name) = table.split_once('.')?;
        let name = name.split('.').next().unwrap_or(name);
        let kind = match kind {
            "Catalog" => MdKind::Catalog,
            "Document" => MdKind::Document,
            "DocumentJournal" => MdKind::DocumentJournal,
            "ChartOfCharacteristicTypes" => MdKind::ChartOfCharacteristicTypes,
            "ChartOfAccounts" => MdKind::ChartOfAccounts,
            "ChartOfCalculationTypes" => MdKind::ChartOfCalculationTypes,
            "ExchangePlan" => MdKind::ExchangePlan,
            "BusinessProcess" => MdKind::BusinessProcess,
            "Task" => MdKind::Task,
            "InformationRegister" => MdKind::InformationRegister,
            "AccumulationRegister" => MdKind::AccumulationRegister,
            "AccountingRegister" => MdKind::AccountingRegister,
            "CalculationRegister" => MdKind::CalculationRegister,
            "FilterCriterion" => MdKind::FilterCriterion,
            _ => return None,
        };
        return cfg
            .objects
            .iter()
            .find(|o| o.kind == kind && o.name == name);
    }
    let (kind, name) = ty.strip_prefix("cfg:")?.split_once('.')?;
    let kind = match kind {
        "CatalogObject" => MdKind::Catalog,
        "DocumentObject" => MdKind::Document,
        "ChartOfCharacteristicTypesObject" => MdKind::ChartOfCharacteristicTypes,
        "ChartOfAccountsObject" => MdKind::ChartOfAccounts,
        "ExchangePlanObject" => MdKind::ExchangePlan,
        "BusinessProcessObject" => MdKind::BusinessProcess,
        "TaskObject" => MdKind::Task,
        "ChartOfCalculationTypesObject" => MdKind::ChartOfCalculationTypes,
        "ReportObject" => MdKind::Report,
        "DataProcessorObject" => MdKind::DataProcessor,
        "InformationRegisterRecordManager" | "InformationRegisterRecordSet" => {
            MdKind::InformationRegister
        }
        "AccumulationRegisterRecordSet" => MdKind::AccumulationRegister,
        "AccountingRegisterRecordSet" => MdKind::AccountingRegister,
        "CalculationRegisterRecordSet" => MdKind::CalculationRegister,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn has_md_right(app: &Application, ex: &mut Execution, o: &MdObject, name: &str) -> bool {
    let Some(r) = md_model::parts::Right::from_name(name) else {
        return true;
    };
    if !r.is_applicable(o.kind) {
        return true;
    }
    app.session_md_right(ex, appobj::RightTarget::Object(o.id), appobj::Right(r))
}

fn view_right(app: &Application, ex: &mut Execution, o: &MdObject) -> bool {
    has_md_right(app, ex, o, "View")
}

fn access_denied_exception(reason: i32, descr: &str) -> String {
    let mut body = String::from(super::xml::PROLOG);
    body.push_str(&format!(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"{reason}\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">\
{descr}</descr><lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">00000000000000000000000001</category>\
<uiHelperUUID xmlns=\"http://v8.1c.ru/8.1/data/core\">f0a73adb-f073-43ba-9bc9-b00ecc8938bd</uiHelperUUID></exception>"
    ));
    body
}

fn no_view_right() -> String {
    access_denied_exception(-25, "Недостаточно прав для просмотра")
}

fn no_new_right() -> String {
    access_denied_exception(-26, "Недостаточно прав для создания")
}

fn key_object<'a>(cfg: &'a Configuration, body: &[u8]) -> Option<&'a MdObject> {
    let req = read_request(cfg, body).ok()?;
    if let Some(rest) = req.key.strip_prefix("urn:form:md:")
        && let Some((kind, uuid)) = rest.split_once(':')
        && kind != "0"
        && kind != "7"
    {
        return cfg.objects.iter().find(|o| o.id.to_string() == uuid);
    }
    let key = req.key.rsplit('/').next().unwrap_or(&req.key);
    let mut parts = key.split('.');
    let word = parts.next()?;
    let kind = match word {
        "ОбщаяФорма" | "CommonForm" => MdKind::CommonForm,
        _ => ObjKind::from_word(word)?.md_kind(),
    };
    let name = parts.next()?;
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

pub(crate) fn view_denied(app: &Application, ex: &mut Execution, body: &[u8]) -> Option<String> {
    let cfg = &app.model().config;
    let described = read_request(cfg, body)
        .ok()
        .and_then(|req| target(cfg, &req.key).ok())
        .filter(|t| t.generated.is_none() && !t.common() && !t.storage());
    let o = match described {
        Some(t) => {
            let text = form_xml_text(cfg, t.form_id)?;
            let desc = form_model::parse_form_xml(&text).ok()?;
            main_attribute_object(cfg, &desc.attributes, &text)?
        }
        None => key_object(cfg, body)?,
    };
    (!view_right(app, ex, o)).then(no_view_right)
}

fn read_not_admitted(reason: i32, clsid: &str, descr: &str) -> String {
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    const ACCESS: &str = "<category>00000000000000000000000001</category>\
<uiHelperUUID>ab1674df-d2d4-4e38-b24d-fc5ac6cc7c9e</uiHelperUUID>";
    format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"{reason}\"><descr {CORE}/>\
<inner {CORE} xsi:type=\"Exception\" clsid=\"{clsid}\"><descr>{descr}</descr>{ACCESS}</inner>\
<lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category {CORE}>00000000000000000000000000</category></exception>",
        super::xml::PROLOG
    )
}

pub(crate) fn movements_admitted(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<(), QueryError> {
    if !appobj::reads_under_rights(ex) {
        return Ok(());
    }
    let cfg = &app.model().config;
    let Ok(req) = read_request(cfg, body) else {
        return Ok(());
    };
    let Some((_, key)) = req.params.iter().find(|(n, _)| n == "Ключ" || n == "Key") else {
        return Ok(());
    };
    let Some(t) = target(cfg, &req.key).ok().filter(|t| t.generated.is_none()) else {
        return Ok(());
    };
    let (Some(text), Some(desc)) = (
        super::descr::form_xml_arc(cfg, t.form_id),
        super::descr::form_desc(cfg, t.form_id),
    ) else {
        return Ok(());
    };
    let Some(main) = desc.attributes.iter().find(|a| {
        a.main && matches!(a.ty.types.as_slice(), [t] if t.starts_with("cfg:DocumentObject."))
    }) else {
        return Ok(());
    };
    let key = param(ex, key)?;
    if appobj::values::refs::as_ref(&key).is_none_or(|r| r.id.is_nil()) {
        return Ok(());
    }
    let all = format!("{}.RegisterRecords", main.name);
    let out: Vec<String> = super::descr::fields_out_of_data(&text, &main.name);
    if out.contains(&all) {
        return Ok(());
    }
    let out: Vec<String> = out
        .iter()
        .filter_map(|f| f.strip_prefix(&all)?.strip_prefix('.'))
        .map(bsl_prim::fold_name)
        .collect();
    let refused = |e: &Exception| {
        QueryError::Unobserved(format!(
            "the rights on the movements: {}",
            super::exc_text(e)
        ))
    };
    let registers = appobj::movements_read(ex, app, &key, |register| {
        !out.contains(&bsl_prim::fold_name(register))
    })
    .map_err(|e| refused(&ex.error(e)))?;
    for register in registers {
        let table = match register {
            appobj::MovementsRead::NoRight => {
                return Err(QueryError::Raised(read_not_admitted(
                    -52,
                    "0d2200af-1696-4395-91e5-2872675e6d3d",
                    "Нарушение прав доступа!",
                )));
            }
            appobj::MovementsRead::Conditions(table) => table,
        };
        match records_of(ex, &table, &key) {
            Ok(()) => {}
            Err(Exception::Catchable(e)) if appobj::hides_records(&e) => {
                return Err(QueryError::Raised(read_not_admitted(
                    -51,
                    "dc31263e-ecbf-41bd-9b3a-7b55897d5fd6",
                    "У пользователя недостаточно прав на исполнение операции над базой данных.",
                )));
            }
            Err(e) => return Err(refused(&e)),
        }
    }
    Ok(())
}

fn records_of(ex: &mut Execution, table: &str, doc: &Value) -> Result<(), Exception> {
    let text = format!("ВЫБРАТЬ Т.Регистратор ИЗ {table} КАК Т ГДЕ Т.Регистратор = &Документ");
    let query = ex.construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_str()))])?;
    ex.call_method(
        &query,
        "УстановитьПараметр",
        &mut [Arg::Val(Value::from("Документ")), Arg::Val(doc.clone())],
        false,
    )?;
    let result = ex.call_method(&query, "Выполнить", &mut [], true)?;
    ex.call_method(&result, "Выгрузить", &mut [], true)?;
    Ok(())
}

pub(crate) fn commands_after_call(
    cfg: &Configuration,
    form_urn: &str,
    items: &[form_model::Item],
    form: &ServerForm,
) -> Result<String, QueryError> {
    let t = target(cfg, form_urn)?;
    if t.generated.is_some() {
        return Err(QueryError::Unobserved(
            "the commands added by a call to a form the platform makes".into(),
        ));
    }
    let own_text = form_xml_text(cfg, t.form_id).unwrap_or_default();
    let desc = form_model::parse_form_xml(&own_text)
        .map_err(|e| QueryError::Unobserved(format!("the description of the form: {e}")))?;
    commands_part(
        cfg,
        t.form_id,
        t.summary,
        items,
        &desc.commands,
        &own_text,
        form,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn commands_part(
    cfg: &Configuration,
    form_id: brace::Guid,
    summary: Option<&md_model::forms::Form>,
    desc_items: &[form_model::Item],
    desc_commands: &[form_model::Command],
    own_text: &str,
    form: &ServerForm,
) -> Result<String, QueryError> {
    let mut out = String::new();
    let row_use = command_row_use(own_text);
    let of_form = form.form.property("Команды");
    let action = |name: &str, described: &str| -> String {
        let now = of_form
            .as_ref()
            .and_then(|v| v.as_object())
            .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
            .and_then(|all| all.command(name))
            .and_then(|c| c.prop("Действие"));
        match now {
            Some(Value::String(s)) => s.to_string_lossy(),
            Some(Value::Undefined) => String::new(),
            _ => described.to_string(),
        }
    };
    for c in summary.map(|s| s.commands.as_slice()).unwrap_or(&[]) {
        let id = format!("{}:{COMMAND_CLASS}", c.id);
        let modifies = desc_commands
            .iter()
            .any(|x| x.name == c.name && x.modifies_saved_data);
        let mut attrs = vec![("id", id.as_str()), ("name", c.name.as_str())];
        if modifies {
            attrs.push(("modifiesData", "true"));
        }
        let table_id;
        if let Some((u, table)) = row_use.iter().find(|(n, _)| *n == c.name).map(|(_, x)| x) {
            match (u.as_str(), table) {
                ("DontUse", _) => attrs.push(("currentRowUse", "DontUse")),
                ("Use", Some(table)) => {
                    table_id = item_id(desc_items, table)
                        .ok_or_else(|| {
                            QueryError::Unobserved(format!(
                                "the table {table} of the command {}",
                                c.name
                            ))
                        })?
                        .to_string();
                    attrs.push(("currentRowUse", "Use"));
                    attrs.push(("associatedTableElementId", table_id.as_str()));
                }
                (other, _) => {
                    return Err(QueryError::Unobserved(format!(
                        "CurrentRowUse {other} of the command {}",
                        c.name
                    )));
                }
            }
        }
        open(&mut out, "command", &attrs, false);
        out.push_str("<lf:handlers>");
        leaf(
            &mut out,
            "lf:handler",
            &[
                ("handlerName", &action(&c.name, &c.action)),
                ("callType", "Before"),
            ],
            "",
        );
        out.push_str("</lf:handlers>");
        end(&mut out, "command");
    }
    for c in super::adopted::added_commands(cfg, form_id).iter() {
        let id = format!("{}:{COMMAND_CLASS}", c.id);
        let modifies = desc_commands
            .iter()
            .any(|x| x.name == c.name && x.modifies_saved_data);
        let mut attrs = vec![("id", id.as_str()), ("name", c.name.as_str())];
        if modifies {
            attrs.push(("modifiesData", "true"));
        }
        open(&mut out, "command", &attrs, false);
        out.push_str("<lf:handlers>");
        leaf(
            &mut out,
            "lf:handler",
            &[
                ("handlerName", &action(&c.name, &c.action)),
                ("callType", "Before"),
            ],
            "",
        );
        out.push_str("</lf:handlers>");
        end(&mut out, "command");
    }
    out.push_str(&super::created::added_commands(form, desc_items)?);
    Ok(out)
}
