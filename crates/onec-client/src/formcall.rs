use roxmltree::Node;

use std::collections::HashMap;

use crate::answer::{NS_MODULES, NS_VRS, NS_WS, attr, boolean};
use crate::body;
use crate::dcs;
use crate::formdescr::{
    FormData, FormField, FormTable, NS_UO, Slot, collection_columns, tree_columns,
};
use crate::info::MemberKind;
use crate::metadata::MdType;
use crate::modules::{
    self, FormMethod, FormModuleIds, ModuleDef, ModuleId, ModulesError, parse_all_form_module_ids,
    parse_form_module_ids,
};
use crate::object::{Cell, ObjectError, ObjectTable, cell, form_key, implied_type, uo_children};
use crate::report::{self, FormAttribute, OpenedForm};
use crate::session::{RandomSource, Session, SessionError};
use crate::tabular::ValueList;
use crate::value::{NS_CORE, Ref, TypeName, Value};
use crate::write::{
    Assign, Input, ObjectChange, UserMessage, field_value, named, same_name, settable, table_xml,
    value_xml,
};
use crate::xml::{self, escape_attr};

mod calls;
mod code;
mod coll;
mod event;
mod event_names;
mod handlers;
mod items;
mod layout;
mod list_settings;
mod report_prms;
mod state;
mod user_settings;
pub use coll::{Coll, FragmentAsk};
pub use event::EventPlan;
pub use handlers::{
    EventHandler, EventHandlerSlot, FormEventChain, HandlerCallType, HandlerPlace, ReportHint,
};
pub use items::{
    ChoiceParamLink, ClickedPages, Current, CurrentView, FormItem, ItemEvent, ItemProp, ListRow,
    PropValue, RowCell, TableCurrent, TableView, bar_shows_button, command_bar_alone,
    current_item_valid, first_input, initial_current, view_mode_command,
};
pub use layout::{FormLayout, ItemSize};
pub use list_settings::{
    AddedItem, AvailableField, DrawnRows, LIST_SETTINGS_COMPOSER, LIST_SETTINGS_FORM, ListComposer,
    ListSettingsEdit, ListSource, child_fields_of, composer_of, ordered_user_settings,
    settings_element, user_settings_of,
};
use state::{FormState, Kind, Place};
pub use user_settings::user_setting_value;

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";

#[derive(Debug, Clone, PartialEq)]
pub enum FormTarget {
    Form(String),
    Object { reference: Ref, key: Option<String> },
    External { key: String, processor: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormAction {
    Command(String),
    Call {
        name: String,
        params: Vec<Value>,
    },
    Event {
        target: String,
        page: Option<String>,
        text: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormStep {
    pub change: ObjectChange,
    pub action: FormAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormRequest {
    pub target: FormTarget,
    pub steps: Vec<FormStep>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodPlace {
    Server,
    ServerWithoutContext,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerMethod {
    pub name: String,
    pub function: bool,
    pub params: u32,
    pub required: u32,
    pub place: MethodPlace,
    pub export: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandRun {
    Server(String),
    ClientCallsServer {
        handler: String,
        method: String,
    },
    Client {
        handler: Option<String>,
        calls: Vec<String>,
        reason: String,
    },
}

impl CommandRun {
    pub fn runs(&self) -> bool {
        !matches!(self, CommandRun::Client { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormCommand {
    pub id: String,
    pub name: String,
    pub handlers: Vec<String>,
    pub run: CommandRun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub variant: String,
    pub start: Option<String>,
    pub end: Option<String>,
}

impl std::fmt::Display for Period {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.start, &self.end) {
            (Some(s), Some(e)) => write!(f, "{s}..{e}"),
            _ => f.write_str(&self.variant),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormValue {
    Cell(Cell),
    Period(Period),
}

#[derive(Debug, Clone, PartialEq)]
pub enum AttrValue {
    Cell(Cell),
    Period(Period),
    Object {
        fields: Vec<(FormField, Cell)>,
        tables: Vec<(FormField, Vec<FormField>, Vec<Vec<Cell>>)>,
    },
    Rows {
        columns: Vec<FormField>,
        rows: Vec<Vec<Cell>>,
    },
    Sheet,
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormAttr {
    pub attribute: FormAttribute,
    pub main: bool,
    pub value: AttrValue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Changed {
    Value {
        path: String,
        old: Option<FormValue>,
        new: FormValue,
    },
    Rows {
        path: String,
        count: usize,
        columns: Vec<FormField>,
        rows: Vec<(usize, Vec<Cell>)>,
    },
    Sheet {
        path: String,
    },
    Other {
        path: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetValue {
    pub path: String,
    pub old: Option<FormValue>,
    pub new: Option<FormValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CallOutcome {
    Done {
        ret: Option<Cell>,
        changed: Vec<Changed>,
    },
    Failed {
        reason: Option<String>,
        text: String,
        changed: Vec<Changed>,
        causes: Vec<String>,
    },
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Called {
    pub method: String,
    pub place: MethodPlace,
    pub command: Option<String>,
    pub client: bool,
    pub params: Vec<Value>,
    pub returned: Vec<Option<Cell>>,
    pub set: Vec<SetValue>,
    pub outcome: CallOutcome,
    pub messages: Vec<UserMessage>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormView {
    pub form_id: String,
    pub names: Vec<String>,
    pub title: Option<String>,
    pub title_by_code: bool,
    pub url_given: bool,
    pub no_auto_title: bool,
    pub auto_save_settings: bool,
    pub settings_data_modified: bool,
    pub opening: bool,
    pub variant_key: Option<String>,
    pub read_only: bool,
    pub modified: bool,
    pub editing: Vec<(String, String, Option<String>)>,
    pub attributes: Vec<FormAttr>,
    pub methods: Vec<ServerMethod>,
    pub commands: Vec<FormCommand>,
    pub command_ids: Vec<(String, String)>,
    pub opening_messages: Vec<UserMessage>,
    pub calls: Vec<Called>,
    pub clients: Vec<ClientRun>,
    pub runs: Vec<Ran>,
    pub refused: Option<String>,
    pub not_run: Vec<String>,
    pub warnings: Vec<String>,
    pub items: Vec<ItemEvent>,
    pub current: Option<CurrentView>,
    pub item_states: Vec<FormItem>,
    pub module: Option<FormModule>,
    pub has_ext_modules: bool,
    pub handlers: Vec<EventHandler>,
    pub documents: Vec<crate::session::ReportSheet>,
    pub layout: Option<FormLayout>,
    pub searches: Vec<(i64, String)>,
    pub searching: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormExtModule {
    pub extension: String,
    pub module_name: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormModule {
    pub name: String,
    pub context: String,
    pub without_context: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum FormError {
    #[error("refused before the call: {0}")]
    Refused(String),
    #[error("{answer}: {what}")]
    Shape { answer: &'static str, what: String },
}

fn shape(answer: &'static str, what: impl Into<String>) -> FormError {
    FormError::Shape {
        answer,
        what: what.into(),
    }
}

fn refused(what: impl Into<String>) -> FormError {
    FormError::Refused(what.into())
}

const QUERY: &str = "logForm/query";

fn ws_children<'a, 'i>(n: Node<'a, 'i>, local: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| {
        c.is_element() && c.tag_name().namespace() == Some(NS_WS) && c.tag_name().name() == local
    })
}

fn read_commands_with_ids(body: &[u8]) -> Result<Vec<(String, String, Vec<String>)>, FormError> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| shape(QUERY, e.to_string()))?;
    let mut out = Vec::new();
    for c in ws_children(doc.root_element(), "command") {
        let id = attr(c, "id").unwrap_or_default();
        let name = attr(c, "name").ok_or_else(|| shape(QUERY, "a command without its name"))?;
        let handlers = c
            .descendants()
            .filter(|h| {
                h.is_element()
                    && h.tag_name().namespace() == Some(NS_LF)
                    && h.tag_name().name() == "handler"
            })
            .filter_map(|h| attr(h, "handlerName").filter(|s| !s.is_empty()))
            .collect();
        out.push((id, name, handlers));
    }
    Ok(out)
}

pub fn read_commands(body: &[u8]) -> Result<Vec<(String, Vec<String>)>, FormError> {
    Ok(read_commands_with_ids(body)?
        .into_iter()
        .map(|(_, name, handlers)| (name, handlers))
        .collect())
}

pub fn read_command_ids(body: &[u8]) -> Vec<(String, String)> {
    let text = xml::value_text(body);
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    ws_children(doc.root_element(), "command")
        .filter_map(|c| Some((attr(c, "id")?, attr(c, "name")?)))
        .collect()
}

pub fn read_command_chains(body: &[u8]) -> Result<Vec<(String, FormEventChain)>, FormError> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| shape(QUERY, e.to_string()))?;
    let mut out = Vec::new();
    for c in ws_children(doc.root_element(), "command") {
        let name = attr(c, "name").ok_or_else(|| shape(QUERY, "a command without its name"))?;
        out.push((name, handlers::read_slots(c)));
    }
    Ok(out)
}

pub fn read_modifying(body: &[u8]) -> Result<Vec<String>, FormError> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| shape(QUERY, e.to_string()))?;
    Ok(ws_children(doc.root_element(), "command")
        .filter(|c| attr(*c, "modifiesData").as_deref() == Some("true"))
        .filter_map(|c| attr(c, "name"))
        .collect())
}

pub fn read_methods(body: &[u8]) -> Result<(Vec<ServerMethod>, Option<ModuleId>), FormError> {
    let ids = match parse_form_module_ids(body) {
        Ok(ids) => ids,
        Err(ModulesError::Answer(crate::answer::AnswerError::Missing { field, .. }))
            if field == "moduleIds" =>
        {
            return Ok((Vec::new(), None));
        }
        Err(e) => return Err(shape(QUERY, e.to_string())),
    };
    let method = |m: &FormMethod, place| ServerMethod {
        name: m.name.clone(),
        function: m.kind == MemberKind::Func,
        params: m.params,
        required: m.required(),
        place,
        export: m.export,
    };
    let mut methods: Vec<ServerMethod> = ids
        .server_methods
        .iter()
        .map(|m| method(m, MethodPlace::Server))
        .collect();
    methods.extend(
        ids.server_methods_without_context
            .iter()
            .map(|m| method(m, MethodPlace::ServerWithoutContext)),
    );
    Ok((methods, Some(ids.context)))
}

pub fn read_all_methods(body: &[u8]) -> Result<(Vec<ServerMethod>, Vec<FormModuleIds>), FormError> {
    let all = parse_all_form_module_ids(body).map_err(|e| shape(QUERY, e.to_string()))?;
    let method = |m: &FormMethod, place| ServerMethod {
        name: m.name.clone(),
        function: m.kind == MemberKind::Func,
        params: m.params,
        required: m.required(),
        place,
        export: m.export,
    };
    let mut methods = Vec::new();
    for ids in &all {
        methods.extend(
            ids.server_methods
                .iter()
                .map(|m| method(m, MethodPlace::Server)),
        );
        methods.extend(
            ids.server_methods_without_context
                .iter()
                .map(|m| method(m, MethodPlace::ServerWithoutContext)),
        );
    }
    Ok((methods, all))
}

fn find_method<'a>(methods: &'a [ServerMethod], name: &str) -> Option<&'a ServerMethod> {
    methods.iter().rfind(|m| same_name(&m.name, name))
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn words(code: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in code.char_indices() {
        match (is_ident_char(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, &code[s..i]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, &code[s..]));
    }
    out
}

fn body_of<'c>(code: &'c str, name: &str) -> Option<&'c str> {
    let w = words(code);
    let starts = ["процедура", "procedure", "функция", "function"];
    let ends = [
        "конецпроцедуры",
        "endprocedure",
        "конецфункции",
        "endfunction",
    ];
    let mut found = None;
    for (i, (_, word)) in w.iter().enumerate() {
        if !starts.contains(&word.to_lowercase().as_str()) {
            continue;
        }
        let Some((at, n)) = w.get(i + 1) else {
            continue;
        };
        if !same_name(n, name) {
            continue;
        }
        let after = &code[at + n.len()..];
        let Some(open) = after.find('(') else {
            continue;
        };
        if !after[..open].trim().is_empty() {
            continue;
        }
        let Some(close) = after[open..].find(')').map(|c| open + c) else {
            continue;
        };
        let mut from = at + n.len() + close + 1;
        let rest = &code[from..];
        let trimmed = rest.trim_start();
        let lead = rest.len() - trimmed.len();
        let first: String = trimmed.chars().take_while(|c| is_ident_char(*c)).collect();
        if ["экспорт", "export"].contains(&first.to_lowercase().as_str()) {
            from += lead + first.len();
        }
        let Some(end) = w
            .iter()
            .skip(i + 2)
            .find(|(p, x)| *p >= from && ends.contains(&x.to_lowercase().as_str()))
        else {
            continue;
        };
        if found.is_some() {
            return None;
        }
        found = Some(&code[from..end.0]);
    }
    found
}

fn command_run_with(
    handlers: &[String],
    methods: &[ServerMethod],
    client: Option<&str>,
    ext_clients: &[String],
    commons: Option<&mut calls::Commons>,
) -> CommandRun {
    let [handler] = handlers else {
        return CommandRun::Client {
            handler: handlers.first().cloned(),
            calls: Vec::new(),
            reason: if handlers.is_empty() {
                "the command has no handler of the form (a standard command of the platform)"
                    .to_string()
            } else {
                format!(
                    "the command has {} handlers (an extension): not run",
                    handlers.len()
                )
            },
        };
    };
    if let Some(m) = find_method(methods, handler) {
        return CommandRun::Server(m.name.clone());
    }
    let client_only = |calls: Vec<String>, reason: &str| CommandRun::Client {
        handler: Some(handler.clone()),
        calls,
        reason: reason.to_string(),
    };
    let found_code = ext_clients
        .iter()
        .rev()
        .map(|s| code::Code::of(s))
        .find(|c| body_of(&c.text, handler).is_some())
        .or_else(|| client.map(code::Code::of));
    let Some(code) = found_code else {
        return client_only(
            Vec::new(),
            "the handler runs on the client and the client module was not read",
        );
    };
    let Some(body) = body_of(&code.text, handler) else {
        return client_only(
            Vec::new(),
            "the handler runs on the client (it is not in the client part of the module)",
        );
    };
    let calls = calls::calls_of(&code, body, methods, commons);
    let statements: Vec<&str> = body
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let alone = match statements.as_slice() {
        [one] => one
            .strip_suffix(')')
            .and_then(|s| s.trim_end().strip_suffix('('))
            .map(str::trim_end),
        _ => None,
    };
    if let Some(m) = alone.and_then(|name| {
        find_method(methods, name).filter(|m| m.required == 0 && name.chars().all(is_ident_char))
    }) {
        return CommandRun::ClientCallsServer {
            handler: handler.clone(),
            method: m.name.clone(),
        };
    }
    let reason = if calls.is_empty() {
        "the handler runs on the client and calls no server method of the form"
    } else {
        "the handler runs on the client and does more than call one server method without parameters"
    };
    client_only(calls, reason)
}

pub fn commands_of(
    query: &[u8],
    methods: &[ServerMethod],
    client: Option<&str>,
) -> Result<Vec<FormCommand>, FormError> {
    commands_with(query, methods, client, &[], None)
}

fn commands_with(
    query: &[u8],
    methods: &[ServerMethod],
    client: Option<&str>,
    ext_clients: &[String],
    mut commons: Option<&mut calls::Commons>,
) -> Result<Vec<FormCommand>, FormError> {
    Ok(read_commands_with_ids(query)?
        .into_iter()
        .map(|(id, name, handlers)| {
            let run = command_run_with(
                &handlers,
                methods,
                client,
                ext_clients,
                commons.as_deref_mut(),
            );
            FormCommand {
                id,
                name,
                handlers,
                run,
            }
        })
        .collect())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DcsAvailableSettings {
    pub parameters: Vec<String>,
    pub filter_fields: Vec<String>,
}

struct Opened {
    fid: String,
    url_given: bool,
    title: Option<String>,
    title_by_code: bool,
    form_title: Option<(String, bool)>,
    read_only: Option<bool>,
    properties: Vec<(String, bool)>,
    stored: Vec<String>,
    saving: Vec<(String, Vec<String>)>,
    active_fields: Vec<(String, String)>,
    dcs_available: Option<DcsAvailableSettings>,
}

fn read_opened(body: &[u8]) -> Result<Opened, FormError> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| shape(QUERY, e.to_string()))?;
    let root = doc.root_element();
    let fid = ws_children(root, "fid")
        .next()
        .and_then(|n| n.text())
        .ok_or_else(|| shape(QUERY, "no fid"))?
        .to_string();
    let set_title = code_title(root);
    let title_by_code = set_title.is_some();
    let title = set_title.or_else(|| dd_title(root));
    let read_only = form_read_only(root);
    let properties: Vec<(String, bool)> = ws_children(root, "property")
        .map(|p| {
            let id = attr(p, "id").ok_or_else(|| shape(QUERY, "a property without its id"))?;
            Ok((id, p.attribute("main").and_then(boolean) == Some(true)))
        })
        .collect::<Result<_, FormError>>()?;
    let stored = ws_children(root, "property")
        .filter(|p| p.attribute("storedData").and_then(boolean) == Some(true))
        .filter_map(|p| attr(p, "id"))
        .collect();
    let saving = ws_children(root, "property")
        .filter_map(|p| Some((attr(p, "id")?, p)))
        .flat_map(|(id, p)| {
            p.children()
                .filter(|c| c.is_element() && c.tag_name().name() == "savingContent")
                .map(move |c| {
                    let steps = c
                        .children()
                        .filter(|x| x.is_element() && x.tag_name().name() == "id")
                        .map(|x| x.text().unwrap_or("").trim().to_string())
                        .collect();
                    (id.clone(), steps)
                })
        })
        .collect();
    let active_fields = ws_children(root, "cd")
        .flat_map(|cd| {
            cd.children()
                .filter(|t| t.is_element() && t.tag_name().name() == "t")
        })
        .filter_map(|t| {
            let field = t
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "activeFieldId")?
                .text()?
                .trim()
                .to_string();
            Some((attr(t, "id")?, field))
        })
        .collect();
    let dcs_available = parse_dcs_available_settings(root);
    let url_given = ws_children(root, "elchs").any(|e| {
        e.descendants().any(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(NS_LF)
                && n.tag_name().name() == "formURL"
                && n.parent_element()
                    .is_some_and(|m| m.tag_name().name() == "main")
        })
    });
    Ok(Opened {
        fid,
        url_given,
        title,
        title_by_code,
        form_title: None,
        read_only,
        properties,
        stored,
        saving,
        active_fields,
        dcs_available,
    })
}

fn parse_dcs_available_settings(root: Node<'_, '_>) -> Option<DcsAvailableSettings> {
    const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let mut parameters = Vec::new();
    let mut filter_fields = Vec::new();
    let mut found = false;
    for cd in ws_children(root, "cd") {
        for m in cd
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "m")
        {
            for ccd in m
                .children()
                .filter(|n| n.is_element() && n.tag_name().name() == "ccd")
            {
                if ccd
                    .attribute((NS_XSI, "type"))
                    .is_none_or(|t| !t.ends_with("DCSAvailableSettingsInfoCache"))
                {
                    continue;
                }
                found = true;
                for n in ccd.descendants().filter(|n| n.is_element()) {
                    match n.tag_name().name() {
                        "parameter" => {
                            if let Some(p) = n
                                .children()
                                .find(|c| c.is_element() && c.tag_name().name() == "dataPathInt")
                                .and_then(|c| c.text())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                && !parameters
                                    .iter()
                                    .any(|x: &String| x.eq_ignore_ascii_case(p))
                            {
                                parameters.push(p.to_string());
                            }
                        }
                        "fields" => {
                            let is_filter = n
                                .children()
                                .find(|c| c.is_element() && c.tag_name().name() == "use")
                                .and_then(|c| c.text())
                                .is_some_and(|u| u.trim() == "4");
                            if !is_filter {
                                continue;
                            }
                            for f in n
                                .children()
                                .filter(|c| c.is_element() && c.tag_name().name() == "field")
                            {
                                if let Some(p) = f
                                    .children()
                                    .find(|c| {
                                        c.is_element() && c.tag_name().name() == "dataPathInt"
                                    })
                                    .and_then(|c| c.text())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    && !filter_fields
                                        .iter()
                                        .any(|x: &String| x.eq_ignore_ascii_case(p))
                                {
                                    filter_fields.push(p.to_string());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    found.then_some(DcsAvailableSettings {
        parameters,
        filter_fields,
    })
}

fn props_of<'a, 'i>(
    root: Node<'a, 'i>,
    properties: usize,
    what: &'static str,
) -> Result<Vec<Option<Node<'a, 'i>>>, FormError> {
    let Some(props) = ws_children(root, "props").next() else {
        if properties == 0 {
            return Ok(Vec::new());
        }
        return Err(shape(
            what,
            format!("props has 0 values for {properties} attributes (property)"),
        ));
    };
    let values: Vec<Node> = uo_children(props).collect();
    if let Some(sparse) = crate::formdescr::sparse_nodes(props, &values, properties)
        .map_err(|e| shape(what, format!("props: {e}")))?
    {
        return Ok(sparse);
    }
    if values.len() != properties {
        return Err(shape(
            what,
            format!(
                "props has {} values for {} attributes (property)",
                values.len(),
                properties
            ),
        ));
    }
    Ok(values.into_iter().map(Some).collect())
}

fn raw_of(n: Node) -> String {
    let doc = n.document();
    let text = doc.input_text();
    text[n.range()].to_string()
}

fn field_cell(n: Node, f: &FormField, types: &[MdType]) -> Cell {
    match cell(n, f, implied_type(&f.ty, types).as_ref()) {
        Ok(c) => c,
        Err(_) if n.children().any(|c| c.is_element()) => Cell::Raw(raw_of(n)),
        Err(_) => Cell::Raw(n.text().unwrap_or("").to_string()),
    }
}

fn shown(n: Node, f: &FormField, types: &[MdType]) -> Option<Cell> {
    cell(n, f, implied_type(&f.ty, types).as_ref()).ok()
}

fn rows_of(
    n: Node,
    columns: &[FormField],
    types: &[MdType],
) -> (Option<usize>, Vec<(usize, Vec<Cell>)>) {
    let count = n.attribute("count").and_then(|c| c.parse().ok());
    let mut rows = Vec::new();
    let items: Vec<Node> = uo_children(n)
        .flat_map(|c| match c.tag_name().name() {
            "item" => vec![c],
            "items" => uo_children(c)
                .filter(|i| i.tag_name().name() == "item")
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    for (k, item) in items.into_iter().enumerate() {
        let holder = uo_children(item)
            .find(|c| c.tag_name().name() == "structure")
            .unwrap_or(item);
        let values: Vec<Node> = uo_children(holder)
            .filter(|v| v.tag_name().name() == "v")
            .collect();
        let index = item
            .attribute("index")
            .and_then(|i| i.parse().ok())
            .unwrap_or(k);
        let row = values
            .iter()
            .zip(columns)
            .map(|(v, c)| field_cell(*v, c, types))
            .collect();
        rows.push((index, row));
    }
    (count, rows)
}

fn own_value(n: Node, a: &FormAttribute, types: &[MdType]) -> AttrValue {
    if a.is_spreadsheet() {
        return AttrValue::Sheet;
    }
    if a.is_chart() {
        return AttrValue::Other(raw_of(n));
    }
    if a.object.is_some() {
        return AttrValue::Other(raw_of(n));
    }
    match shown(n, &a.field, types) {
        Some(c) => AttrValue::Cell(c),
        None => AttrValue::Other(raw_of(n)),
    }
}

fn used_fields(a: &FormAttr) -> Option<(String, Vec<String>)> {
    let AttrValue::Other(raw) = &a.value else {
        return None;
    };
    let used: Vec<String> = raw
        .split("UsedField ")
        .skip(1)
        .filter_map(|x| {
            x.split('>')
                .next()?
                .split("Name=\"")
                .nth(1)?
                .split('"')
                .next()
        })
        .map(str::to_string)
        .collect();
    (!used.is_empty()).then(|| (a.attribute.field.display_name().to_string(), used))
}

fn main_value(n: Node, data: &FormData, types: &[MdType]) -> AttrValue {
    let values: Vec<Node> = uo_children(n)
        .filter(|v| v.tag_name().name() == "v")
        .collect();
    let slot_nodes = match crate::formdescr::sparse_nodes(n, &values, data.layout.len()) {
        Ok(Some(sparse)) => sparse,
        Ok(None) if values.len() == data.layout.len() => values.into_iter().map(Some).collect(),
        _ => return AttrValue::Other(raw_of(n)),
    };
    let mut fields = Vec::new();
    let mut tables = Vec::new();
    for (opt_v, slot) in slot_nodes.iter().zip(&data.layout) {
        match (*slot, opt_v) {
            (Slot::Field(i), Some(v)) => {
                let f = &data.fields[i];
                fields.push((f.clone(), field_cell(*v, f, types)));
            }
            (Slot::Field(i), None) => {
                let f = &data.fields[i];
                fields.push((f.clone(), Cell::Raw(String::new())));
            }
            (Slot::Table(i), Some(v)) => {
                let t = &data.tables[i];
                let (_, rows) = rows_of(*v, &t.columns, types);
                tables.push((
                    t.field.clone(),
                    t.columns.clone(),
                    rows.into_iter().map(|(_, r)| r).collect(),
                ));
            }
            (Slot::Table(i), None) => {
                let t = &data.tables[i];
                tables.push((t.field.clone(), t.columns.clone(), Vec::new()));
            }
            (Slot::Records(r), Some(v)) => {
                let rec = &data.records[r];
                let given = record_set_collections(*v, rec, "logForm/query").unwrap_or_default();
                for ti in &rec.sets {
                    let t = &data.tables[*ti];
                    let rows = given
                        .iter()
                        .find(|(g, _)| g == ti)
                        .map(|(_, c)| rows_of(*c, &t.columns, types).1)
                        .unwrap_or_default();
                    tables.push((
                        t.field.clone(),
                        t.columns.clone(),
                        rows.into_iter().map(|(_, r)| r).collect(),
                    ));
                }
            }
            (Slot::Records(r), None) => {
                let rec = &data.records[r];
                for ti in &rec.sets {
                    let t = &data.tables[*ti];
                    tables.push((t.field.clone(), t.columns.clone(), Vec::new()));
                }
            }
            (Slot::Other, _) => {}
        }
    }
    AttrValue::Object { fields, tables }
}

#[derive(Clone)]
struct Described {
    attributes: Vec<FormAttribute>,
    data: Option<FormData>,
    collections: HashMap<String, Vec<FormField>>,
    trees: HashMap<String, Vec<FormField>>,
    objects: HashMap<String, FormData>,
    unreadable_root: Vec<String>,
}

fn described(descr: &[u8], main_id: Option<&str>) -> Result<Described, SessionError> {
    let attributes = report::read_attributes(descr)?;
    let unreadable_root = crate::formdescr::read_unreadable_root(descr);
    let data = match main_id {
        Some(id) => FormData::from_answer_main(descr, id).ok(),
        None => FormData::from_answer(descr, &mut Vec::new()).ok(),
    };
    let collections = collection_columns(descr).map_err(ObjectError::from)?;
    let trees = tree_columns(descr).map_err(ObjectError::from)?;
    let mut objects = HashMap::new();
    for a in attributes.iter().filter(|a| a.object.is_some()) {
        if let Ok(d) = FormData::from_answer_main(descr, &a.field.id) {
            objects.insert(a.field.id.clone(), d);
        }
    }
    Ok(Described {
        attributes,
        data,
        collections,
        trees,
        objects,
        unreadable_root,
    })
}

fn state_of(
    answer: &[u8],
    what: &'static str,
    properties: &[(String, bool)],
    d: &Described,
    types: &[MdType],
) -> Result<FormState, FormError> {
    let text = xml::value_text(answer);
    let doc = xml_tree::parse(&text).map_err(|e| shape(what, e.to_string()))?;
    let root = doc.root_element();
    let (values, properties): (Vec<Option<Node>>, Vec<(String, bool)>) =
        if properties.is_empty() && !d.attributes.is_empty() {
            let values = props_of(root, d.attributes.len(), what)?;
            let main = d.data.as_ref().map(|data| data.object.clone());
            let properties = d
                .attributes
                .iter()
                .map(|a| {
                    (
                        a.field.id.clone(),
                        main.as_deref() == a.field.name.as_deref(),
                    )
                })
                .collect();
            (values, properties)
        } else {
            (props_of(root, properties.len(), what)?, properties.to_vec())
        };
    let mut attrs = Vec::new();
    let mut nodes = Vec::new();
    for a in &d.attributes {
        let at = properties.iter().position(|(id, _)| *id == a.field.id);
        attrs.push(FormAttr {
            attribute: a.clone(),
            main: at.is_some_and(|i| properties[i].1),
            value: AttrValue::Other(String::new()),
        });
        nodes.push(at.and_then(|i| values[i]));
    }
    let mut st = FormState::from_values(attrs, &nodes, d, types);
    st.dd = ws_children(root, "dd").next().map(items::Dd::read);
    st.description_counters(root);
    Ok(st)
}

type Target<'a> = (usize, Option<(usize, &'a FormField)>, &'a FormField);

fn saves_in_settings(
    saving: &[(String, Vec<String>)],
    st: &FormState,
    d: &Described,
    path: &str,
) -> bool {
    let mut parts = path.splitn(3, '.');
    let head = parts.next().unwrap_or(path);
    let Some(attr) = st.attrs.iter().find(|a| named(&a.attribute.field, head)) else {
        return false;
    };
    let id = &attr.attribute.field.id;
    let step = match parts.next() {
        None => None,
        Some(f) => match target_of(&format!("{head}.{f}"), st, d) {
            Ok((_, _, field)) => Some(field.id.clone()),
            Err(_) => return false,
        },
    };
    saving.iter().any(|(s, steps)| {
        s == id
            && match (&step, steps.first()) {
                (None, _) | (_, None) => true,
                (Some(c), Some(first)) => c == first,
            }
    })
}

fn target_of<'a>(name: &str, st: &'a FormState, d: &'a Described) -> Result<Target<'a>, FormError> {
    let data = d.data.as_ref();
    let attrs = &st.attrs;
    let main = attrs.iter().position(|a| a.main);
    let in_main = |field: &str| -> Result<Target<'a>, FormError> {
        let (Some(at), Some(data)) = (main, data) else {
            return Err(refused(format!("{name}: no such attribute of the form")));
        };
        let place = data
            .layout
            .iter()
            .position(|s| matches!(s, Slot::Field(i) if named(&data.fields[*i], field)));
        match place {
            Some(p) => {
                let Slot::Field(i) = data.layout[p] else {
                    unreachable!("the place of a field")
                };
                Ok((at, Some((p, &data.fields[i])), &data.fields[i]))
            }
            None if data.tables.iter().any(|t| named(&t.field, field)) => Err(refused(format!(
                "{name}: a tabular section is changed by its rows ({name}[N].Поле=…, --delete-row, --clear-table)"
            ))),
            None => Err(refused(format!(
                "{name}: no such field of the main attribute"
            ))),
        }
    };
    if let Some((head, field)) = name.split_once('.') {
        if main.is_some_and(|m| named(&attrs[m].attribute.field, head)) {
            return in_main(field);
        }
        if let Some(at) = attrs.iter().position(|a| named(&a.attribute.field, head))
            && let Kind::Object(id) = &st.kinds[at]
            && let Some(od) = d.objects.get(id)
        {
            return object_field(name, at, od, field, st);
        }
        return Err(refused(format!(
            "{name}: only the fields of the main attribute are set by a path"
        )));
    }
    if let Some(i) = attrs.iter().position(|a| named(&a.attribute.field, name)) {
        let a = &attrs[i];
        if a.main {
            return Err(refused(format!(
                "{name}: the main attribute is set by its fields ({name}.Поле)"
            )));
        }
        return match st.kinds[i] {
            Kind::Rows(_) => Err(refused(format!(
                "{name}: a value table is changed by its rows ({name}[N].Колонка=…, --delete-row, --clear-table)"
            ))),
            Kind::Value | Kind::Period if a.attribute.object.is_none() => {
                Ok((i, None, &a.attribute.field))
            }
            _ => Err(refused(format!(
                "{name}: an attribute of this type is not set (not implemented)"
            ))),
        };
    }
    in_main(name)
}

fn object_field<'a>(
    name: &str,
    at: usize,
    od: &'a FormData,
    field: &str,
    st: &FormState,
) -> Result<Target<'a>, FormError> {
    let Some(p) = od
        .layout
        .iter()
        .position(|s| matches!(s, Slot::Field(i) if named(&od.fields[*i], field)))
    else {
        return Err(refused(format!("{name}: no such field of the attribute")));
    };
    let Slot::Field(i) = od.layout[p] else {
        unreachable!("the place of a field")
    };
    let f = &od.fields[i];
    let observed = matches!(f.ty.ids.as_slice(), [one] if one == BOOLEAN_ID || one == STRING_ID);
    if !observed {
        return Err(refused(format!(
            "{name}: a field of this type of a constants set is not set (not implemented)"
        )));
    }
    if !st.object_slots.iter().any(|(q, _)| *q == at) {
        return Err(refused(format!(
            "{name}: the value of the attribute is not known whole"
        )));
    }
    Ok((at, Some((p, f)), f))
}

const BOOLEAN_ID: &str = "5d4125ad-f6e7-4313-be32-f71d0ab60915";
const STRING_ID: &str = "9b6abf8b-0173-48e5-b0a0-83b21fcf63c5";

fn is_period(f: &FormField) -> bool {
    matches!(f.ty.ids.as_slice(), [one] if one.eq_ignore_ascii_case(state::PERIOD))
}

fn form_value(
    input: &Input,
    field: &FormField,
    types: &[MdType],
) -> Result<(FormValue, String), String> {
    if let Input::Xml(x) = input {
        let el = format!("<uo:v>{x}</uo:v>");
        return Ok((FormValue::Cell(Cell::Raw(el.clone())), el));
    }
    if is_period(field) {
        let (Input::Text(t) | Input::Value(Value::String(t))) = input else {
            return Err(
                "a standard period is set by its text: ГГГГ-ММ-ДД..ГГГГ-ММ-ДД or a variant (ThisYear…)"
                    .to_string(),
            );
        };
        let (variant, dates) = dcs::period_parts(t)?;
        let inner = dcs::period(t)?;
        let (start, end) = dates.unzip();
        return Ok((
            FormValue::Period(Period {
                variant: variant.to_string(),
                start,
                end,
            }),
            format!("<uo:v>{inner}</uo:v>"),
        ));
    }
    let implied = implied_type(&field.ty, types);
    let list = TypeName::new(NS_CORE, "ValueListType");
    if implied.as_ref() == Some(&list) {
        let v = match input {
            Input::Value(v @ Value::ValueList(_)) => v.clone(),
            Input::Text(t) if t.is_empty() => Value::ValueList(ValueList::default()),
            _ => {
                return Err(
                    "a value list is set by its typed JSON (--set-json Имя='{\"vl\":{\"items\":[…]}}'), an empty text clears it"
                        .to_string(),
                );
            }
        };
        let x = xml::value_element_as("uo:v", &v, Some(&list)).map_err(|e| e.to_string())?;
        return Ok((FormValue::Cell(Cell::Value(v)), x));
    }
    if let Input::Value(v @ (Value::Structure(_) | Value::Array(_))) = input
        && implied.is_none()
        && field.ty.ids.is_empty()
    {
        let x = xml::value_element_as("uo:v", v, None).map_err(|e| e.to_string())?;
        return Ok((FormValue::Cell(Cell::Value(v.clone())), x));
    }
    let v = field_value(input, field, types)?;
    let x = value_xml(&v, implied.is_none()).map_err(|e| e.to_string())?;
    Ok((FormValue::Cell(Cell::Value(v)), x))
}

fn settings_have_chart(raw: &str) -> Option<bool> {
    let wrapped = format!(
        "<r xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
         xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
         xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
         xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
         xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\">{raw}</r>"
    );
    let doc = xml_tree::parse(&wrapped).ok()?;
    let kind = |n: &roxmltree::Node| {
        n.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
            .map(|t| t.rsplit(':').next().unwrap_or(t).to_string())
    };
    fn items<'a, 'i>(n: roxmltree::Node<'a, 'i>) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
        n.children()
            .filter(|c| c.is_element() && c.tag_name().name() == "item")
    }
    fn any_chart(n: roxmltree::Node, kind: &dyn Fn(&roxmltree::Node) -> Option<String>) -> bool {
        items(n).any(|i| match kind(&i).as_deref() {
            Some("StructureItemChart") => true,
            Some("StructureItemGroup") => any_chart(i, kind),
            _ => false,
        })
    }
    Some(
        doc.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "settings")
            .is_some_and(|s| any_chart(s, &kind)),
    )
}

fn composer_of_main<'a>(
    head: &str,
    st: &'a FormState,
    d: &Described,
) -> Option<(usize, usize, &'a str)> {
    let at = st
        .attrs
        .iter()
        .position(|a| a.main && named(&a.attribute.field, head))?;
    let data = d.data.as_ref()?;
    let is_composer = |f: &FormField| {
        f.name.as_deref() == Some("SettingsComposer")
            || f.name_ru.as_deref() == Some("КомпоновщикНастроек")
    };
    let (slot, field) = data.layout.iter().enumerate().find_map(|(p, s)| match s {
        Slot::Field(i) if is_composer(&data.fields[*i]) => Some((p, &data.fields[*i])),
        _ => None,
    })?;
    let AttrValue::Object { fields, .. } = &st.attrs[at].value else {
        return None;
    };
    match fields.iter().find(|(f, _)| f.id == field.id)? {
        (_, Cell::Raw(raw)) => Some((at, slot, raw.as_str())),
        _ => None,
    }
}

fn value_now(st: &FormState, at: usize, f: Option<&FormField>) -> Option<FormValue> {
    match (&st.attrs[at].value, f) {
        (AttrValue::Cell(c), None) => Some(FormValue::Cell(c.clone())),
        (AttrValue::Period(p), None) => Some(FormValue::Period(p.clone())),
        (AttrValue::Object { fields, .. }, Some(f)) => fields
            .iter()
            .find(|(x, _)| x.id == f.id)
            .map(|(_, c)| FormValue::Cell(c.clone())),
        _ => None,
    }
}

fn table_of(
    name: &str,
    st: &FormState,
    data: Option<&FormData>,
) -> Result<(Place, FormTable, String), FormError> {
    let main = st.attrs.iter().position(|a| a.main);
    let in_main = |t: &str| -> Result<(Place, FormTable, String), FormError> {
        let (Some(at), Some(data)) = (main, data) else {
            return Err(refused(format!("{name}: no such table of the form")));
        };
        let ti = data
            .tables
            .iter()
            .position(|x| named(&x.field, t))
            .ok_or_else(|| {
                refused(format!(
                    "{name}: no such tabular section of the main attribute"
                ))
            })?;
        let path = format!(
            "{}.{}",
            st.attrs[at].attribute.field.display_name(),
            data.tables[ti].field.display_name()
        );
        Ok(((at, Some(ti)), data.tables[ti].clone(), path))
    };
    if let Some((head, t)) = name.split_once('.') {
        if main.is_some_and(|m| named(&st.attrs[m].attribute.field, head)) {
            return in_main(t);
        }
        return Err(refused(format!(
            "{name}: only the tabular sections of the main attribute are named by a path"
        )));
    }
    if let Some(i) = st
        .attrs
        .iter()
        .position(|a| named(&a.attribute.field, name))
    {
        return match &st.kinds[i] {
            Kind::Rows(columns) => Ok((
                (i, None),
                FormTable {
                    field: st.attrs[i].attribute.field.clone(),
                    columns: columns.clone(),
                    item: String::new(),
                },
                st.attrs[i].attribute.field.display_name().to_string(),
            )),
            _ => Err(refused(format!(
                "{name}: the attribute is not a value table"
            ))),
        };
    }
    in_main(name)
}

fn pchs_of(
    change: &ObjectChange,
    st: &FormState,
    d: &Described,
    types: &[MdType],
) -> Result<(String, Vec<SetValue>), FormError> {
    if change.set.is_empty()
        && change.tables.is_empty()
        && st.journal.iter().all(|(_, j)| j.is_empty())
        && st.sheet_trees.iter().all(|(_, t)| !t.modified)
    {
        return Ok((report::EMPTY_PCHS.to_string(), Vec::new()));
    }
    let data = d.data.as_ref();
    let attrs = &st.attrs;
    let mut own: Vec<(usize, String)> = Vec::new();
    let mut main: Vec<(usize, String)> = Vec::new();
    let mut main_at = None;
    let mut objects: Vec<(usize, Vec<(usize, String)>)> = Vec::new();
    let mut applied = Vec::new();
    let mut settings: Vec<(&str, usize, user_settings::Part, Value)> = Vec::new();
    for a in &change.set {
        let Some((head, i, part)) = user_settings::parse_path(&a.name) else {
            continue;
        };
        let Input::Value(v) = &a.input else {
            return Err(user_settings::refused(
                &a.name,
                "a value typed as a text is found before the call",
            ));
        };
        settings.push((head, i, part, v.clone()));
    }
    if let Some((head, _, _, _)) = settings.first() {
        if settings.iter().any(|(h, _, _, _)| !same_name(h, head)) {
            return Err(refused(
                "the user settings of two composers in one call (not observed)",
            ));
        }
        let (at, slot, raw) = composer_of_main(head, st, d)
            .ok_or_else(|| refused(format!("{head}: no composer of the main attribute")))?;
        let edits: Vec<(usize, user_settings::Part, Value)> = settings
            .iter()
            .map(|(_, i, p, v)| (*i, *p, v.clone()))
            .collect();
        let composer = user_settings::composer_with(raw, &edits)
            .map_err(|e| refused(format!("{head}: {e}")))?;
        main_at = Some(at);
        main.push((slot, format!("<uo:v>{composer}</uo:v>")));
        for (_, i, part, v) in &settings {
            let path = format!(
                "{head}.SETTINGSCOMPOSER.USERSETTINGS[{i}].{}",
                match part {
                    user_settings::Part::Use => "USE",
                    user_settings::Part::Value => "VALUE",
                }
            );
            applied.push(SetValue {
                old: user_settings::current(raw, *i, *part)
                    .map(|v| FormValue::Cell(Cell::Value(v))),
                path,
                new: Some(FormValue::Cell(Cell::Value(v.clone()))),
            });
        }
    }
    for a in &change.set {
        if user_settings::parse_path(&a.name).is_some() {
            continue;
        }
        let (at, in_main, field) = target_of(&a.name, st, d)?;
        settable(field, &a.name).map_err(|e| match e {
            ObjectError::Change(m) => refused(m),
            e => refused(e.to_string()),
        })?;
        let (new, x) =
            form_value(&a.input, field, types).map_err(|e| refused(format!("{}: {e}", a.name)))?;
        let path = match in_main {
            Some((_, f)) => format!(
                "{}.{}",
                attrs[at].attribute.field.display_name(),
                f.display_name()
            ),
            None => field.display_name().to_string(),
        };
        let object = matches!(st.kinds[at], Kind::Object(_));
        let twice = match in_main {
            Some((p, _)) if object => objects
                .iter()
                .any(|(q, fs)| *q == at && fs.iter().any(|(r, _)| *r == p)),
            Some((p, _)) => {
                main_at = Some(at);
                main.iter().any(|(q, _)| *q == p)
            }
            None => own.iter().any(|(q, _)| *q == at),
        };
        if twice {
            return Err(refused(format!("{}: the attribute is set twice", a.name)));
        }
        match in_main {
            Some((p, _)) if object => match objects.iter_mut().find(|(q, _)| *q == at) {
                Some((_, fs)) => fs.push((p, x)),
                None => objects.push((at, vec![(p, x)])),
            },
            Some((p, _)) => main.push((p, x)),
            None => own.push((at, x)),
        }
        applied.push(SetValue {
            path,
            old: value_now(st, at, in_main.map(|(_, f)| f)),
            new: Some(new),
        });
    }
    let mut ops = 0usize;
    let mut seen: Vec<Place> = Vec::new();
    let mut sets: Vec<(usize, String)> = Vec::new();
    for t in &change.tables {
        let (place, table, path) = table_of(&t.name, st, data)?;
        if seen.contains(&place) {
            return Err(refused(format!("{}: the table is given twice", t.name)));
        }
        seen.push(place);
        settable(&table.field, &t.name).map_err(|e| match e {
            ObjectError::Change(m) => refused(m),
            e => refused(e.to_string()),
        })?;
        let rows = st.rows(place).ok_or_else(|| {
            refused(format!(
                "{}: the rows of the table are not known after an earlier answer",
                t.name
            ))
        })?;
        let read = ObjectTable {
            field: table.field.clone(),
            columns: table.columns.clone(),
            rows: rows.cells(),
        };
        let raw = rows.raw_table(&table.columns, types);
        let mut edit = t.clone();
        edit.name = table.field.display_name().to_string();
        let (x, n, changes) =
            table_xml(&raw, &table, Some(&read), Some(&edit), types).map_err(|e| match e {
                ObjectError::Change(m) => refused(m),
                e => refused(e.to_string()),
            })?;
        ops += n;
        let short = table.field.display_name();
        applied.extend(changes.into_iter().map(|c| SetValue {
            path: match c.path.strip_prefix(short) {
                Some(rest) => format!("{path}{rest}"),
                None => c.path,
            },
            old: c.old.map(FormValue::Cell),
            new: c.new.map(FormValue::Cell),
        }));
        match place {
            (at, Some(ti)) if record_set_of(data, ti).is_some() => {
                main_at = Some(at);
                sets.push((ti, x));
            }
            (at, Some(ti)) => {
                main_at = Some(at);
                let slot = data
                    .and_then(|d| d.layout.iter().position(|s| *s == Slot::Table(ti)))
                    .ok_or_else(|| refused(format!("{}: no slot of the table", t.name)))?;
                main.push((slot, x));
            }
            (at, None) => own.push((at, x)),
        }
    }
    for (key, j) in &st.journal {
        if j.is_empty() {
            continue;
        }
        let place: Place = (key.attr(), key.table());
        let table = coll::table_of_key(st, d, *key)
            .ok_or_else(|| refused("a collection the client code changed is not known"))?;
        if seen.contains(&place) {
            return Err(refused(format!(
                "{}: the client code changed the table, it is not changed again before the call",
                table.field.display_name()
            )));
        }
        seen.push(place);
        let (x, n) = coll::journal_xml(st, *key, j, &table, types).map_err(refused)?;
        ops += n;
        applied.extend(j.applied().iter().cloned());
        match place {
            (at, Some(ti)) if record_set_of(data, ti).is_some() => {
                main_at = Some(at);
                sets.push((ti, x));
            }
            (at, Some(ti)) => {
                main_at = Some(at);
                let slot = data
                    .and_then(|d| d.layout.iter().position(|s| *s == Slot::Table(ti)))
                    .ok_or_else(|| refused("no slot of the table the client code changed"))?;
                main.push((slot, x));
            }
            (at, None) => own.push((at, x)),
        }
    }
    if let Some(d) = data {
        for (r, rec) in d.records.iter().enumerate() {
            let mut given: Vec<(usize, String)> = Vec::new();
            for (p, ti) in rec.sets.iter().enumerate() {
                if let Some((_, x)) = sets.iter().find(|(t, _)| t == ti) {
                    given.push((p, record_set_value(x).map_err(refused)?));
                }
            }
            if given.is_empty() {
                continue;
            }
            let slot = d
                .layout
                .iter()
                .position(|s| *s == Slot::Records(r))
                .ok_or_else(|| refused("no slot of the record sets"))?;
            let fields = if given.len() == rec.sets.len() {
                String::new()
            } else {
                let places: Vec<String> = given.iter().map(|(p, _)| p.to_string()).collect();
                format!(" fields=\"{}\"", places.join(" "))
            };
            let body: String = given.into_iter().map(|(_, x)| x).collect();
            main.push((slot, format!("<uo:v{fields}>{body}</uo:v>")));
        }
    }
    let mut values: Vec<(usize, String)> = own;
    for (at, t) in &st.sheet_trees {
        if t.modified && !values.iter().any(|(q, _)| q == at) {
            let common = t.common_part().map_err(refused)?;
            values.push((*at, format!("<uo:v>{common}</uo:v>")));
        }
    }
    for (at, fs) in objects {
        let Some((_, slots)) = st.object_slots.iter().find(|(q, _)| *q == at) else {
            return Err(refused("the value of the attribute is not known whole"));
        };
        let mut slots = slots.clone();
        for (p, x) in fs {
            if let Some(s) = slots.get_mut(p) {
                *s = x;
            }
        }
        values.push((at, format!("<uo:v>{}</uo:v>", slots.concat())));
    }
    if let Some(at) = main_at {
        main.sort_by_key(|(p, _)| *p);
        let places: Vec<String> = main.iter().map(|(p, _)| p.to_string()).collect();
        let body: String = main.into_iter().map(|(_, x)| x).collect();
        values.push((
            at,
            format!("<uo:v fields=\"{}\">{body}</uo:v>", places.join(" ")),
        ));
    }
    values.sort_by_key(|(p, _)| *p);
    let places: Vec<String> = values.iter().map(|(p, _)| p.to_string()).collect();
    let body: String = values.into_iter().map(|(_, x)| x).collect();
    let fields = if attrs.len() > 1 {
        format!(" fields=\"{}\"", places.join(" "))
    } else {
        String::new()
    };
    let (sin, seq) = if ops > 0 {
        (st.sin + 1, st.seq + ops as u64)
    } else {
        (st.sin, st.seq)
    };
    Ok((
        format!(
            "<pchs sinDesc=\"{}\" sin=\"{sin}\" seq=\"{seq}\"><uo:structure{fields}>{body}</uo:structure></pchs>",
            st.desc
        ),
        applied,
    ))
}

fn code_title(root: Node) -> Option<String> {
    ws_children(root, "elchs")
        .flat_map(|e| e.descendants())
        .filter(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(NS_LF)
                && n.tag_name().name() == "main"
        })
        .flat_map(|m| m.children())
        .filter(|n| n.is_element() && n.tag_name().name() == "title")
        .filter_map(|n| n.text().map(str::to_string))
        .last()
}

fn form_read_only(root: Node) -> Option<bool> {
    ws_children(root, "elchs")
        .flat_map(|e| e.descendants())
        .filter(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(NS_LF)
                && n.tag_name().name() == "main"
        })
        .filter_map(|n| n.attribute("readOnly").and_then(boolean))
        .last()
}

fn synch_read_only(body: &[u8]) -> Option<bool> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).ok()?;
    let els = ws_children(doc.root_element(), "els").next()?;
    Some(els.attribute("readOnly").and_then(boolean) == Some(true))
}

pub(crate) fn shown_title(form: Option<&(String, bool)>, data: Option<String>) -> Option<String> {
    let Some((title, auto)) = form else {
        return data;
    };
    let auto_part = if *auto {
        data.unwrap_or_default()
    } else {
        String::new()
    };
    Some(if title.is_empty() {
        auto_part
    } else if auto_part.is_empty() {
        title.clone()
    } else {
        format!("{title}: {auto_part}")
    })
}

fn answered_lock(text: &str) -> Option<bool> {
    let doc = xml_tree::parse(text).ok()?;
    let dd = ws_children(doc.root_element(), "dd").next()?;
    items::Dd::read(dd).locked()
}

fn dd_title(root: Node) -> Option<String> {
    ws_children(root, "dd")
        .next()
        .and_then(|dd| {
            dd.descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "attl")
        })
        .and_then(|n| n.text().map(str::to_string))
}

pub fn call_without_context_request(
    form_id: &str,
    fid: &str,
    method: &str,
    params: &[Value],
) -> Result<Vec<u8>, FormError> {
    let params = xml::params_xml(params).map_err(|e| refused(e.to_string()))?;
    Ok(format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         id=\"{}\" fid=\"{}\"><generic xmlns:m=\"{NS_MODULES}\" xmlns:uo=\"{NS_UO}\" name=\"{}\">{params}</generic>\
         </request>",
        escape_attr(form_id),
        escape_attr(fid),
        escape_attr(method)
    )
    .into_bytes())
}

enum Answer {
    Done {
        ret: Option<Cell>,
    },
    Failed {
        reason: Option<String>,
        text: String,
        causes: Vec<String>,
    },
}

const CALL: &str = "logForm/call";

fn ret_of<'a, 'i>(n: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    n.children().find(|c| {
        c.is_element()
            && c.tag_name().namespace() == Some(NS_MODULES)
            && c.tag_name().name() == "ret"
    })
}

fn read_answer(status: u16, body: &[u8]) -> Result<Answer, FormError> {
    let text = xml::value_text(body);
    let doc = match xml_tree::parse(&text) {
        Ok(d) => d,
        Err(_) if status != 200 => {
            let first: String = text
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(500)
                .collect();
            return Err(shape(CALL, format!("HTTP {status}: {first}")));
        }
        Err(e) => return Err(shape(CALL, e.to_string())),
    };
    let root = doc.root_element();
    if root.tag_name().namespace() == Some(NS_VRS) && root.tag_name().name() == "exception" {
        let reason = attr(root, "reason");
        let text = xml::parse_exception(body);
        let text = match &reason {
            Some(r) => text
                .strip_prefix(&format!("{r}: "))
                .map(str::to_string)
                .unwrap_or(text),
            None => text,
        };
        let causes = xml::exception_causes(body);
        return Ok(Answer::Failed {
            reason,
            text,
            causes,
        });
    }
    if status != 200 {
        return Err(shape(CALL, format!("HTTP {status} without an exception")));
    }
    if root.tag_name().namespace() != Some(NS_WS)
        || !matches!(root.tag_name().name(), "request" | "response")
    {
        return Err(shape(
            CALL,
            format!("the root is <{}>", root.tag_name().name()),
        ));
    }
    let ret = ret_of(root).or_else(|| ws_children(root, "prm").next().and_then(ret_of));
    Ok(Answer::Done {
        ret: ret.map(answer_cell),
    })
}

fn answer_cell(n: Node) -> Cell {
    match xml::typed_value(n, None) {
        Ok(v) => Cell::Value(v),
        Err(_) if n.children().any(|c| c.is_element()) => Cell::Raw(raw_of(n)),
        Err(_) => Cell::Raw(n.text().unwrap_or("").to_string()),
    }
}

fn returned_params(body: &[u8]) -> Vec<Option<Cell>> {
    let text = xml::value_text(body);
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    let root = doc.root_element();
    let holder = if ret_holder_is_root(root) {
        Some(root)
    } else {
        ws_children(root, "prm").next()
    };
    holder
        .map(|h| {
            h.children()
                .filter(|c| {
                    c.is_element()
                        && c.tag_name().namespace() == Some(NS_MODULES)
                        && c.tag_name().name() == "param"
                })
                .map(|n| {
                    if n.attributes().len() == 0 && !n.has_children() {
                        None
                    } else {
                        Some(answer_cell(n))
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn ret_holder_is_root(root: Node) -> bool {
    root.children().any(|c| {
        c.is_element()
            && c.tag_name().namespace() == Some(NS_MODULES)
            && matches!(c.tag_name().name(), "ret" | "param")
    })
}

fn changes_of(
    answer: &[u8],
    attrs: &[FormAttr],
    data: Option<&FormData>,
    types: &[MdType],
) -> Result<Vec<Changed>, FormError> {
    let text = xml::value_text(answer);
    let doc = xml_tree::parse(&text).map_err(|e| shape(CALL, e.to_string()))?;
    let Some(structure) = ws_children(doc.root_element(), "pchs")
        .next()
        .and_then(|p| uo_children(p).find(|c| c.tag_name().name() == "structure"))
    else {
        return Ok(Vec::new());
    };
    let values: Vec<Node> = uo_children(structure)
        .filter(|v| v.tag_name().name() == "v")
        .collect();
    let places = positions(structure, values.len(), CALL)?;
    let mut out = Vec::new();
    for (place, v) in places.into_iter().zip(values) {
        let Some(a) = attrs.get(place) else {
            return Err(shape(
                CALL,
                format!("pchs names the attribute {place} of {}", attrs.len()),
            ));
        };
        let name = a.attribute.field.display_name().to_string();
        match (&a.value, data, a.main) {
            (AttrValue::Object { fields, .. }, Some(data), true) => {
                main_changes(v, &name, fields, data, types, &mut out)?;
            }
            (AttrValue::Rows { columns, .. }, _, _) => {
                if table_changed(v) {
                    let (count, rows) = rows_of(v, columns, types);
                    out.push(Changed::Rows {
                        path: name,
                        count: count.unwrap_or(rows.len()),
                        columns: columns.clone(),
                        rows,
                    });
                }
            }
            (AttrValue::Period(old), _, _) => {
                let new = state::period_of(v);
                match new {
                    Some(p) if p == *old => {}
                    Some(p) => out.push(Changed::Value {
                        path: name,
                        old: Some(FormValue::Period(old.clone())),
                        new: FormValue::Period(p),
                    }),
                    None => out.push(Changed::Other { path: name }),
                }
            }
            _ if a.attribute.is_spreadsheet() => {
                let changed = v
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "changes")
                    .any(|c| {
                        c.children()
                            .any(|n| n.is_element() && n.tag_name().name() != "commonPart")
                    });
                if changed {
                    out.push(Changed::Sheet { path: name });
                }
            }
            (old, _, _) => match own_value(v, &a.attribute, types) {
                AttrValue::Other(_) if v.attribute("count").is_some() && !table_changed(v) => {}
                AttrValue::Other(new) if matches!(old, AttrValue::Other(o) if *o == new) => {}
                AttrValue::Cell(new) => {
                    let old = match old {
                        AttrValue::Cell(c) => Some(c.clone()),
                        _ => None,
                    };
                    if old.as_ref() != Some(&new) {
                        out.push(Changed::Value {
                            path: name,
                            old: old.map(FormValue::Cell),
                            new: FormValue::Cell(new),
                        });
                    }
                }
                _ => out.push(Changed::Other { path: name }),
            },
        }
    }
    Ok(out)
}

fn table_changed(n: Node) -> bool {
    n.attribute("fullChanged") == Some("true")
        || uo_children(n).any(|c| match c.tag_name().name() {
            "operations" | "items" => c.children().any(|x| x.is_element()),
            "item" => true,
            _ => false,
        })
}

fn redescribe(run: &mut FormRun, answer: &[u8]) -> Result<Option<Vec<Changed>>, FormError> {
    let text = xml::value_text(answer);
    let doc = xml_tree::parse(&text).map_err(|e| shape(CALL, e.to_string()))?;
    let Some(pdchs) = ws_children(doc.root_element(), "pdchs").next() else {
        return Ok(None);
    };
    let removed = pdchs
        .descendants()
        .any(|n| n.is_element() && n.tag_name().name() == "removed");
    if removed {
        return Err(refused(
            "an attribute of the form removed by a server call (pdchs uo:removed)".to_string(),
        ));
    }
    let other = pdchs.children().any(|n| {
        n.is_element() && (n.tag_name().name() != "changed" || n.attribute("name") != Some("root"))
    });
    if other {
        return Err(refused(
            "a change of the description by a server call other than of its root".to_string(),
        ));
    }
    let as_response = match (text.find("<request"), text.rfind("</request>")) {
        (Some(a), Some(b)) if a < b => format!(
            "{}<response{}</response>{}",
            &text[..a],
            &text[a + "<request".len()..b],
            &text[b + "</request>".len()..]
        ),
        _ => {
            return Err(shape(
                CALL,
                "the root of the answer is not request".to_string(),
            ));
        }
    };
    let added = report::read_added_attributes(as_response.as_bytes(), run.d.attributes.len())
        .map_err(|e| shape(CALL, e.to_string()))?;
    run.d.attributes.extend(added);
    run.d
        .unreadable_root
        .extend(crate::formdescr::read_added_unreadable(
            as_response.as_bytes(),
        ));
    let mut after = state_of(answer, CALL, &[], &run.d, &run.types)?;
    let mut changed = diff(&run.st.attrs, &after.attrs);
    for a in after.attrs.iter().skip(run.st.attrs.len()) {
        if let AttrValue::Cell(y) = &a.value {
            changed.push(Changed::Value {
                path: a.attribute.field.display_name().to_string(),
                old: None,
                new: FormValue::Cell(y.clone()),
            });
        }
    }
    after.journal = std::mem::take(&mut run.st.journal);
    if after.dd.is_none() {
        after.dd = run.st.dd.take();
    }
    run.st = after;
    Ok(Some(changed))
}

fn diff(before: &[FormAttr], after: &[FormAttr]) -> Vec<Changed> {
    let mut out = Vec::new();
    let rows = |path: String, columns: &[FormField], rows: &[Vec<Cell>]| Changed::Rows {
        path,
        count: rows.len(),
        columns: columns.to_vec(),
        rows: rows.iter().cloned().enumerate().collect(),
    };
    for (b, a) in before.iter().zip(after) {
        let name = a.attribute.field.display_name().to_string();
        match (&b.value, &a.value) {
            (x, y) if x == y => {}
            (AttrValue::Cell(x), AttrValue::Cell(y)) => out.push(Changed::Value {
                path: name,
                old: Some(FormValue::Cell(x.clone())),
                new: FormValue::Cell(y.clone()),
            }),
            (AttrValue::Period(x), AttrValue::Period(y)) => out.push(Changed::Value {
                path: name,
                old: Some(FormValue::Period(x.clone())),
                new: FormValue::Period(y.clone()),
            }),
            (AttrValue::Rows { .. }, AttrValue::Rows { columns, rows: r }) => {
                out.push(rows(name, columns, r));
            }
            (
                AttrValue::Object {
                    fields: bf,
                    tables: bt,
                },
                AttrValue::Object { fields, tables },
            ) => {
                for (f, c) in fields {
                    let old = bf.iter().find(|(g, _)| g.id == f.id).map(|(_, c)| c);
                    if old != Some(c) {
                        out.push(Changed::Value {
                            path: format!("{name}.{}", f.display_name()),
                            old: old.cloned().map(FormValue::Cell),
                            new: FormValue::Cell(c.clone()),
                        });
                    }
                }
                for (t, columns, r) in tables {
                    let old = bt.iter().find(|(g, _, _)| g.id == t.id).map(|(_, _, r)| r);
                    if old != Some(r) {
                        out.push(rows(format!("{name}.{}", t.display_name()), columns, r));
                    }
                }
            }
            (_, AttrValue::Sheet) => {}
            _ => out.push(Changed::Other { path: name }),
        }
    }
    out
}

fn positions(n: Node, count: usize, answer: &'static str) -> Result<Vec<usize>, FormError> {
    let places: Vec<usize> = match attr(n, "fields") {
        Some(f) => f
            .split_whitespace()
            .map(|p| {
                p.parse()
                    .map_err(|_| shape(answer, format!("bad pchs fields {p:?}")))
            })
            .collect::<Result<_, _>>()?,
        None => (0..count).collect(),
    };
    if places.len() != count {
        return Err(shape(
            answer,
            format!("pchs: {} fields, {count} values", places.len()),
        ));
    }
    Ok(places)
}

fn record_set_of(data: Option<&FormData>, ti: usize) -> Option<usize> {
    data?.records.iter().position(|r| r.sets.contains(&ti))
}

fn record_set_value(x: &str) -> Result<String, String> {
    let inner = x
        .strip_prefix("<uo:v")
        .and_then(|r| r.strip_suffix("</uo:v>"))
        .ok_or_else(|| format!("the changes of a record set are not a collection: {x}"))?;
    Ok(format!(
        "<uo:v><uo:structure fields=\"\"/><uo:collection{inner}</uo:collection></uo:v>"
    ))
}

pub(super) fn record_set_collections<'a, 'i>(
    v: Node<'a, 'i>,
    rec: &crate::formdescr::FormRecords,
    answer: &'static str,
) -> Result<Vec<(usize, Node<'a, 'i>)>, FormError> {
    let sets: Vec<Node> = uo_children(v)
        .filter(|x| x.tag_name().name() == "v")
        .collect();
    let places = positions(v, sets.len(), answer)?;
    let mut out = Vec::new();
    for (p, s) in places.into_iter().zip(sets) {
        let ti = *rec.sets.get(p).ok_or_else(|| {
            shape(
                answer,
                format!(
                    "the record set {p} of {} of {}",
                    rec.sets.len(),
                    rec.field.display_name()
                ),
            )
        })?;
        if let Some(c) = uo_children(s).find(|c| c.tag_name().name() == "collection") {
            out.push((ti, c));
        }
    }
    Ok(out)
}

fn main_changes(
    v: Node,
    name: &str,
    before: &[(FormField, Cell)],
    data: &FormData,
    types: &[MdType],
    out: &mut Vec<Changed>,
) -> Result<(), FormError> {
    let values: Vec<Node> = uo_children(v)
        .filter(|x| x.tag_name().name() == "v")
        .collect();
    let places = positions(v, values.len(), CALL)?;
    for (p, x) in places.into_iter().zip(values) {
        match data.layout.get(p) {
            Some(Slot::Field(i)) => {
                let f = &data.fields[*i];
                let new = field_cell(x, f, types);
                let old = before
                    .iter()
                    .find(|(b, _)| b.id == f.id)
                    .map(|(_, c)| c.clone());
                if old.as_ref() != Some(&new) {
                    out.push(Changed::Value {
                        path: format!("{name}.{}", f.display_name()),
                        old: old.map(FormValue::Cell),
                        new: FormValue::Cell(new),
                    });
                }
            }
            Some(Slot::Table(_)) if !table_changed(x) => {}
            Some(Slot::Table(i)) => {
                let t = &data.tables[*i];
                let (count, rows) = rows_of(x, &t.columns, types);
                out.push(Changed::Rows {
                    path: format!("{name}.{}", t.field.display_name()),
                    count: count.unwrap_or(rows.len()),
                    columns: t.columns.clone(),
                    rows,
                });
            }
            Some(Slot::Records(r)) => {
                for (ti, c) in record_set_collections(x, &data.records[*r], CALL)? {
                    if !table_changed(c) {
                        continue;
                    }
                    let t = &data.tables[ti];
                    let (count, rows) = rows_of(c, &t.columns, types);
                    out.push(Changed::Rows {
                        path: format!(
                            "{name}.{}.{}",
                            data.records[*r].field.display_name(),
                            t.field.display_name()
                        ),
                        count: count.unwrap_or(rows.len()),
                        columns: t.columns.clone(),
                        rows,
                    });
                }
            }
            Some(Slot::Other) => {}
            None => {
                return Err(shape(
                    CALL,
                    format!(
                        "pchs names the field {p} of {} of {name}",
                        data.layout.len()
                    ),
                ));
            }
        }
    }
    Ok(())
}

type Planned = (ServerMethod, Vec<Value>, Option<String>);

fn method_of(
    action: &FormAction,
    methods: &[ServerMethod],
    commands: &[FormCommand],
    has_module: bool,
) -> Result<Planned, FormError> {
    match action {
        FormAction::Event { target, .. } => Err(refused(format!(
            "--event {target}: the handler of an event runs on the client"
        ))),
        FormAction::Call { name, params } => {
            let m = match find_method(methods, name) {
                Some(m) => m.clone(),
                None if !has_module => ServerMethod {
                    name: name.clone(),
                    function: false,
                    params: params.len() as u32,
                    required: 0,
                    place: MethodPlace::Server,
                    export: false,
                },
                None => {
                    let names: Vec<&str> = methods.iter().map(|m| m.name.as_str()).collect();
                    return Err(refused(format!(
                        "{name} is not a server method of the form (a client procedure is not called); server methods: {}",
                        if names.is_empty() {
                            "none".to_string()
                        } else {
                            names.join(", ")
                        }
                    )));
                }
            };
            if has_module
                && (params.len() > m.params as usize || params.len() < m.required as usize)
            {
                return Err(refused(format!(
                    "{}: {} parameters for a method of {} ({} required)",
                    m.name,
                    params.len(),
                    m.params,
                    m.required
                )));
            }
            Ok((m, params.clone(), None))
        }
        FormAction::Command(name) => {
            let c = commands
                .iter()
                .find(|c| same_name(&c.name, name))
                .ok_or_else(|| {
                    let names: Vec<&str> = commands.iter().map(|c| c.name.as_str()).collect();
                    refused(format!(
                        "{name}: no such command of the form; commands: {}",
                        if names.is_empty() {
                            "none".to_string()
                        } else {
                            names.join(", ")
                        }
                    ))
                })?;
            let method = match &c.run {
                CommandRun::Server(m) | CommandRun::ClientCallsServer { method: m, .. } => m,
                CommandRun::Client { calls, reason, .. } => {
                    let hint = if calls.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "; the server methods it calls: {} (remote form --call, with the parameters the handler passes)",
                            calls.join(", ")
                        )
                    };
                    return Err(refused(format!(
                        "the command {} runs on the client and is not run: {reason}{hint}",
                        c.name
                    )));
                }
            };
            let m = find_method(methods, method)
                .cloned()
                .ok_or_else(|| refused(format!("{method}: not a server method of the form")))?;
            Ok((m, Vec::new(), Some(c.name.clone())))
        }
    }
}

fn synch_request(key: &str) -> Vec<u8> {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
         <key>{}</key></request>",
        xml::escape_text(key)
    )
    .into_bytes()
}

const SYNCH: &str = "logForm/synchException";

fn synch_counters(answer: &[u8]) -> Result<(u64, u64), FormError> {
    let text = xml::value_text(answer);
    let doc = xml_tree::parse(&text).map_err(|e| shape(SYNCH, e.to_string()))?;
    let d = ws_children(doc.root_element(), "descriptions")
        .next()
        .ok_or_else(|| shape(SYNCH, "no descriptions"))?;
    let counter = |name: &str| {
        d.attribute(name)
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or_else(|| shape(SYNCH, format!("descriptions without {name}")))
    };
    Ok((counter("sinUo")?, counter("seqUo")?))
}

fn step_text(a: &FormAction) -> String {
    match a {
        FormAction::Command(c) => format!("command {c}"),
        FormAction::Call { name, .. } => format!("call {name}"),
        FormAction::Event { target, .. } => format!("event {target}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ran {
    Call(usize),
    Client(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClientEvent {
    Call(usize),
    Module {
        module: String,
        method: String,
        ret: Option<Value>,
        failed: Option<String>,
    },
    Output {
        kind: String,
        text: String,
    },
    Dialog {
        kind: String,
        text: String,
        answer: String,
        by: String,
        buttons: Vec<String>,
        title: String,
    },
    Form {
        what: String,
        form: usize,
        name: String,
        detail: Option<String>,
    },
    FormCall {
        form: usize,
        call: usize,
    },
    Callback {
        kind: CallbackKind,
        procedure: String,
        module: String,
    },
    CallbackFailed {
        procedure: String,
        text: String,
        module: Option<String>,
        line: Option<u32>,
    },
    IdleLeft {
        procedure: String,
        module: String,
        interval_ms: u64,
        once: bool,
        due_ms: u64,
        skipped: bool,
    },
    AwaitLeft {
        procedure: String,
        module: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackKind {
    Notify,
    Queued,
    Idle { run: u32 },
    Resumed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClientOutcome {
    Done,
    Failed {
        text: String,
        module: String,
        line: u32,
        cause: Option<String>,
    },
    Refused {
        text: String,
        module: Option<String>,
        line: Option<u32>,
    },
    Unknown(String),
    NeedsAnswer {
        text: String,
        module: Option<String>,
        line: Option<u32>,
    },
    Unsupported {
        text: String,
        module: String,
        line: u32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClientRun {
    pub command: String,
    pub event: Option<String>,
    pub handler: String,
    pub events: Vec<ClientEvent>,
    pub pending: Vec<SetValue>,
    pub outcome: ClientOutcome,
    pub forms: Vec<FormView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormEvent {
    OnOpen,
    BeforeClose,
    OnClose,
    ChoiceProcessing,
    NotificationProcessing,
    BeforeWrite,
    AfterWrite,
    OnSettingsChange,
}

impl FormEvent {
    const IDS: [(&'static str, FormEvent); 8] = [
        ("3ccc650e-f631-4cae-8e33-3eaac610b5f9", FormEvent::OnOpen),
        (
            "52dbb775-1631-4fd5-8c55-1615b5881dac",
            FormEvent::BeforeClose,
        ),
        ("ca21cd18-35b2-4281-b5c8-016ecc8da8ac", FormEvent::OnClose),
        (
            "1d632984-de3c-4b4b-ad9f-d69682a10182",
            FormEvent::ChoiceProcessing,
        ),
        (
            "3699f6a3-9a2a-4c82-a775-6ff4824a08ca",
            FormEvent::NotificationProcessing,
        ),
        (
            "9cc34712-da5f-4faa-a653-343d2085fbe8",
            FormEvent::BeforeWrite,
        ),
        (
            "047d4d09-961c-4bdc-8519-eef10674c35b",
            FormEvent::AfterWrite,
        ),
        (
            "58a9c022-69bc-495e-aab1-32be2210fb79",
            FormEvent::OnSettingsChange,
        ),
    ];

    fn of_id(id: &str) -> Option<FormEvent> {
        Self::IDS
            .iter()
            .find(|(i, _)| i.eq_ignore_ascii_case(id))
            .map(|(_, e)| *e)
    }
}

pub fn read_form_events(body: &[u8]) -> Result<Vec<(FormEvent, String)>, FormError> {
    const A: &str = "logForm/elements";
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| shape(A, e.to_string()))?;
    let mut out = Vec::new();
    for e in doc.root_element().children().filter(|n| {
        n.is_element() && n.tag_name().namespace() == Some(NS_LF) && n.tag_name().name() == "event"
    }) {
        let Some(ev) = e.attribute("id").and_then(FormEvent::of_id) else {
            continue;
        };
        let handler = e
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "handler")
            .find(|n| {
                n.attribute("callType").is_none_or(|c| c == "Before")
                    && n.attribute("handlerName").is_some_and(|h| !h.is_empty())
            })
            .and_then(|n| n.attribute("handlerName"));
        if let Some(h) = handler {
            out.push((ev, h.to_string()));
        }
    }
    Ok(out)
}

pub fn read_form_event_chains(body: &[u8]) -> Result<Vec<(FormEvent, FormEventChain)>, FormError> {
    const A: &str = "logForm/elements";
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| shape(A, e.to_string()))?;
    let mut out = Vec::new();
    for e in doc.root_element().children().filter(|n| {
        n.is_element() && n.tag_name().namespace() == Some(NS_LF) && n.tag_name().name() == "event"
    }) {
        let Some(ev) = e.attribute("id").and_then(FormEvent::of_id) else {
            continue;
        };
        let chain = handlers::read_slots(e);
        if !chain.is_empty() {
            out.push((ev, chain));
        }
    }
    Ok(out)
}

pub enum Opening {
    Opened(Box<FormRun>),
    Refused {
        reason: Option<String>,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    Server {
        method: ServerMethod,
        params: Vec<Value>,
        command: Option<String>,
    },
    Client {
        command: String,
        handler: String,
    },
    Event(EventPlan),
}

pub struct FormRun {
    form: OpenedForm,
    opened: Opened,
    d: Described,
    st: FormState,
    types: Vec<MdType>,
    has_module: bool,
    client_text: Option<String>,
    ext_modules: Vec<FormExtModule>,
    command_chains: Vec<(String, FormEventChain)>,
    whole_module: bool,
    common_texts: calls::CommonTexts,
    module_name: Option<String>,
    modules: Vec<ModuleDef>,
    items: Option<items::Items>,
    modifying: Vec<String>,
    presented: std::collections::HashMap<crate::value::Ref, String>,
    early_elchs: Vec<(bool, items::ElemChange)>,
    opening_layout: Option<String>,
    conf: String,
    lists: Vec<crate::dlist::FormListRows>,
    list_used: Vec<(String, Vec<String>)>,
    list_versions: Vec<(u32, u64)>,
    list_pending_settings: Vec<(u32, String)>,
    close_change: Option<ObjectChange>,
    list_roots: Vec<(i64, String)>,
    tree_tables: Vec<String>,
    defs: Vec<u8>,
    events: Option<Vec<(FormEvent, String)>>,
    event_chains: Option<Vec<(FormEvent, FormEventChain)>>,
    all_event_chains: Option<Vec<(Option<String>, String, FormEventChain)>>,
    sheet_answers: Vec<Vec<u8>>,
    user_types: Option<Vec<Vec<String>>>,
    states: Vec<String>,
    main_add_props: Vec<(u32, Value)>,
    main_add_props_journal: Vec<u32>,
    view: FormView,
    locked: bool,
}

impl FormRun {
    pub fn set_close_change(&mut self, change: ObjectChange) {
        self.close_change = Some(change);
    }

    pub(crate) fn detached(conf: &str, defs: &[u8]) -> FormRun {
        let d = Described {
            attributes: Vec::new(),
            data: None,
            collections: HashMap::new(),
            trees: HashMap::new(),
            objects: HashMap::new(),
            unreadable_root: Vec::new(),
        };
        let st = FormState::from_values(Vec::new(), &[], &d, &[]);
        let mut view = FormView::default();
        let modules = match modules::parse_defs(defs) {
            Ok(m) => m,
            Err(e) => {
                view.warnings.push(format!(
                    "the modules of the configuration were not read: {e}"
                ));
                Vec::new()
            }
        };
        FormRun {
            form: OpenedForm::none(),
            opened: Opened {
                fid: String::new(),
                url_given: false,
                title: None,
                title_by_code: false,
                form_title: None,
                read_only: None,
                properties: Vec::new(),
                stored: Vec::new(),
                saving: Vec::new(),
                active_fields: Vec::new(),
                dcs_available: None,
            },
            d,
            st,
            types: Vec::new(),
            has_module: false,
            client_text: None,
            ext_modules: Vec::new(),
            command_chains: Vec::new(),
            whole_module: false,
            common_texts: Default::default(),
            module_name: None,
            modules,
            items: None,
            modifying: Vec::new(),
            locked: false,
            presented: Default::default(),
            early_elchs: Vec::new(),
            opening_layout: None,
            conf: conf.to_string(),
            lists: Vec::new(),
            list_used: Vec::new(),
            list_versions: Vec::new(),
            list_pending_settings: Vec::new(),
            close_change: None,
            list_roots: Vec::new(),
            tree_tables: Vec::new(),
            defs: defs.to_vec(),
            events: None,
            event_chains: None,
            all_event_chains: None,
            sheet_answers: Vec::new(),
            user_types: None,
            states: Vec::new(),
            main_add_props: Vec::new(),
            main_add_props_journal: Vec::new(),
            view,
        }
    }

    pub fn main_add_prop(&self, id: u32) -> Option<&Value> {
        self.main_add_props
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, v)| v)
    }

    pub fn result_view_mode(&self) -> Option<&str> {
        match self.main_add_prop(items::MAIN_PROP_RESULT_VIEW_MODE)? {
            Value::SysEnum(_, name) => Some(name.as_str()),
            _ => None,
        }
    }

    pub fn is_main_report_form(&self) -> bool {
        matches!(
            self.main_add_prop(items::MAIN_PROP_REPORT_FORM_TYPE),
            Some(Value::String(s)) if s == "Main"
        )
    }

    pub fn report_has_chart(&self) -> Option<bool> {
        let head = self
            .st
            .attrs
            .iter()
            .find(|a| a.main)?
            .attribute
            .field
            .display_name();
        let (_, _, raw) = composer_of_main(head, &self.st, &self.d)?;
        settings_have_chart(raw)
    }

    pub fn report_form_open(&self, kind: u8, compat: u32) -> Result<(String, Vec<String>), String> {
        let main = self
            .st
            .attrs
            .iter()
            .find(|a| a.main)
            .ok_or("the report form has no main attribute")?;
        let AttrValue::Object { fields, .. } = &main.value else {
            return Err("the main attribute of the report form is no report".into());
        };
        let mut composer = None;
        let mut type_id = None;
        for (f, c) in fields {
            match (f.name.as_deref(), c) {
                (Some("SettingsComposer"), Cell::Raw(raw)) => composer = Some(raw.as_str()),
                (Some("ReportObjectTypeID"), Cell::Value(Value::Uuid(u))) => {
                    type_id = Some(u.to_string())
                }
                (Some("ReportObjectTypeID"), Cell::Value(Value::String(u))) => {
                    type_id = Some(u.clone())
                }
                (Some("ReportObjectTypeID"), Cell::Raw(u)) => type_id = Some(u.clone()),
                _ => {
                    return Err(format!(
                        "the attribute {} of a report in the parameters of its forms is not implemented",
                        f.display_name()
                    ));
                }
            }
        }
        let composer = composer.ok_or("the report has no settings composer")?;
        if !self.form.fop.is_empty() {
            return Err(
                "the parameters of the functional options of a report form in the parameters of its forms are not \
                 implemented"
                    .into(),
            );
        }
        let report = match self.main_add_prop(22) {
            Some(Value::String(s))
                if !s.is_empty() && s != "00000000-0000-0000-0000-000000000000" =>
            {
                s.clone()
            }
            _ => return Err("the report form gives no id of its report (property 22)".into()),
        };
        let md = match kind {
            0 => 9,
            4 => 12,
            1 => 8,
            _ => return Err(format!("a form of a report of the kind {kind}")),
        };
        let mut prms: Vec<(&str, String)> = Vec::new();
        let variant = report_prms::settings_val(composer, "settings", "Settings")?
            .ok_or("the composer of the report has no settings")?;
        prms.push(("Вариант", variant));
        if kind != 4
            && let Some(us) = report_prms::settings_val(composer, "userSettings", "UserSettings")?
        {
            prms.push(("ПользовательскиеНастройки", us));
        }
        for (name, id) in [
            ("КлючВарианта", 13),
            ("ПредставлениеВарианта", 18),
            ("КлючПользовательскихНастроек", 15),
            ("ПредставлениеПользовательскихНастроек", 19),
        ] {
            prms.push((name, report_prms::plain_val(self.main_add_prop(id))?));
        }
        if kind != 1 && compat > 80302 {
            let type_id = type_id.ok_or(
                "the report has no type id: the source of the available settings of its forms is not implemented",
            )?;
            prms.push((
                "ИсточникДоступныхНастроек",
                report_prms::source_val(&type_id, self.instance_id()),
            ));
        }
        prms.sort_by_key(|(n, _)| n.to_lowercase());
        Ok((
            format!("urn:form:md:{md}:{report}"),
            prms.into_iter()
                .map(|(n, v)| format!("<prm><name>{n}</name>{v}</prm>"))
                .collect(),
        ))
    }

    pub fn variant_modified(&self) -> bool {
        matches!(
            self.main_add_prop(items::MAIN_PROP_VARIANT_MODIFIED),
            Some(Value::Bool(true))
        )
    }

    pub fn user_settings_modified(&self) -> bool {
        matches!(
            self.main_add_prop(items::MAIN_PROP_USER_SETTINGS_MODIFIED),
            Some(Value::Bool(true))
        )
    }

    pub fn set_main_add_prop(&mut self, id: u32, value: Value) {
        let current = self.main_add_prop(id).cloned().or_else(|| {
            matches!(
                id,
                items::MAIN_PROP_VARIANT_MODIFIED | items::MAIN_PROP_USER_SETTINGS_MODIFIED
            )
            .then_some(Value::Bool(false))
        });
        if current.as_ref() == Some(&value) {
            return;
        }
        if let Some((_, slot)) = self.main_add_props.iter_mut().find(|(k, _)| *k == id) {
            *slot = value;
        } else {
            self.main_add_props.push((id, value));
        }
        if !self.main_add_props_journal.contains(&id) {
            self.main_add_props_journal.push(id);
        }
    }

    fn apply_server_main_add_props(&mut self, props: Vec<(u32, Value)>) {
        for (id, val) in props {
            if let Some((_, slot)) = self.main_add_props.iter_mut().find(|(k, _)| *k == id) {
                *slot = val;
            } else {
                self.main_add_props.push((id, val));
            }
        }
    }

    fn main_add_props_elchs_inner(&self) -> String {
        if self.main_add_props_journal.is_empty() {
            return String::new();
        }
        let changed: Vec<(u32, &Value)> = self
            .main_add_props_journal
            .iter()
            .filter_map(|&id| self.main_add_prop(id).map(|v| (id, v)))
            .collect();
        items::main_add_props_elemcs(&changed)
    }

    pub fn detached_like(&self) -> FormRun {
        let mut run = FormRun::detached(&self.conf, &self.defs);
        run.types = self.types.clone();
        run
    }

    pub(crate) fn set_types(&mut self, types: Vec<MdType>) {
        self.types = types;
    }

    pub(crate) fn sheet_answers(&self) -> &[Vec<u8>] {
        &self.sheet_answers
    }

    pub(crate) fn states(&self) -> &[String] {
        &self.states
    }

    pub fn opened_form(&self) -> &OpenedForm {
        &self.form
    }

    pub fn is_detached(&self) -> bool {
        self.opened.fid.is_empty()
    }

    pub fn view(&self) -> &FormView {
        &self.view
    }

    pub fn view_mut(&mut self) -> &mut FormView {
        &mut self.view
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn multiple_values(&self, item: &str) -> Option<&str> {
        self.items.as_ref()?.multiple_values(item)
    }

    pub fn table_choice_mode(&self, id: i64) -> bool {
        self.items.as_ref().is_some_and(|i| i.choice_mode(id))
    }

    pub fn list_level(&self, id: i64) -> u32 {
        self.lists
            .iter()
            .find(|l| l.table == id)
            .map_or(0, |l| l.depth)
    }

    pub fn attributes(&self) -> &[FormAttr] {
        &self.st.attrs
    }

    pub fn attr_unreadable(&self, index: usize) -> bool {
        self.st.attrs.get(index).is_some_and(|a| {
            self.d
                .unreadable_root
                .iter()
                .any(|id| id == &a.attribute.field.id)
        })
    }

    pub fn object_field_unreadable(&self, attr_index: usize, field_id: &str) -> bool {
        let Some(a) = self.st.attrs.get(attr_index) else {
            return false;
        };
        if a.main {
            return self
                .d
                .data
                .as_ref()
                .is_some_and(|d| d.unreadable.iter().any(|id| id == field_id));
        }
        self.d
            .objects
            .get(&a.attribute.field.id)
            .is_some_and(|d| d.unreadable.iter().any(|id| id == field_id))
    }

    pub fn stored_data(&self, id: &str) -> bool {
        self.opened.stored.iter().any(|s| s == id)
    }

    pub fn saved_in_settings(&self, id: &str) -> bool {
        self.opened
            .saving
            .iter()
            .any(|(s, steps)| s == id && steps.is_empty())
    }

    pub fn saves_in_settings(&self, path: &str) -> bool {
        saves_in_settings(&self.opened.saving, &self.st, &self.d, path)
    }

    pub fn has_client_module(&self) -> bool {
        self.has_module
    }

    pub fn client_module(&self) -> Option<&str> {
        self.client_text.as_deref()
    }

    pub fn ext_modules(&self) -> &[FormExtModule] {
        &self.ext_modules
    }

    pub fn command_chain(&self, name: &str) -> Option<&FormEventChain> {
        self.command_chains
            .iter()
            .find(|(n, _)| same_name(n, name))
            .map(|(_, c)| c)
    }

    pub fn form_event_chain(&self, e: FormEvent) -> Option<&FormEventChain> {
        self.event_chains
            .as_ref()?
            .iter()
            .find(|(x, _)| *x == e)
            .map(|(_, c)| c)
    }

    pub fn item_event_chain(&self, item: Option<&str>, event_id: &str) -> Option<&FormEventChain> {
        self.all_event_chains
            .as_ref()?
            .iter()
            .find(|(i, id, _)| {
                id.eq_ignore_ascii_case(event_id)
                    && match (i.as_deref(), item) {
                        (None, None) => true,
                        (Some(a), Some(b)) => same_name(a, b),
                        _ => false,
                    }
            })
            .map(|(_, _, c)| c)
    }

    pub fn module_name(&self) -> Option<&str> {
        self.module_name.as_deref()
    }

    pub fn form_id(&self) -> &str {
        &self.form.id
    }

    pub fn instance_id(&self) -> &str {
        &self.form.fid
    }

    fn read_handlers(&mut self, body: &[u8], fetch: &mut calls::Fetch) {
        let mut fields: Vec<String> = Vec::new();
        let mut sheets = Vec::new();
        for a in &self.d.attributes {
            fields.push(a.field.display_name().to_string());
            if a.is_spreadsheet() {
                sheets.push(a.field.display_name().to_string());
            }
        }
        if let Some(data) = &self.d.data {
            fields.extend(data.fields.iter().map(|f| f.display_name().to_string()));
            for t in &data.tables {
                fields.push(t.field.display_name().to_string());
                fields.extend(t.columns.iter().map(|f| f.display_name().to_string()));
            }
        }
        for columns in self.d.collections.values().chain(self.d.trees.values()) {
            fields.extend(columns.iter().map(|f| f.display_name().to_string()));
        }
        let ext_texts: Vec<String> = self.ext_modules.iter().map(|m| m.text.clone()).collect();
        let mut commons = calls::Commons::new(&self.modules, &mut self.common_texts, fetch);
        let mut cx = handlers::HandlerContext {
            methods: &self.view.methods,
            client: self.client_text.as_deref(),
            ext_clients: &ext_texts,
            whole: self.whole_module,
            commons: Some(&mut commons),
            fields,
            sheets,
        };
        let read = handlers::handlers_of(body, &mut cx);
        let warnings = std::mem::take(&mut commons.warnings);
        match read {
            Ok(h) => self.view.handlers = h,
            Err(e) => self.view.warnings.push(format!(
                "the handlers of the events of the form were not read: {e}"
            )),
        }
        self.view.warnings.extend(warnings);
    }

    pub fn handler_of(&self, e: FormEvent) -> Option<&str> {
        self.events
            .as_ref()?
            .iter()
            .find(|(x, _)| *x == e)
            .map(|(_, h)| h.as_str())
    }

    pub fn modules(&self) -> &[ModuleDef] {
        &self.modules
    }

    pub fn typed(&self, a: &Assign) -> Result<(String, Value), FormError> {
        if let Some((_, i, part)) = user_settings::parse_path(&a.name) {
            return self.user_setting_typed(&a.name, i, part, &a.input);
        }
        let path = self.path_of(&a.name)?;
        let (_, _, field) = target_of(&a.name, &self.st, &self.d)?;
        let (v, _) = form_value(&a.input, field, &self.types)
            .map_err(|e| refused(format!("{}: {e}", a.name)))?;
        match v {
            FormValue::Cell(Cell::Value(v)) => Ok((path, v)),
            _ => Err(refused(format!(
                "{}: this value is not set before a command whose handler runs on the client (not implemented)",
                a.name
            ))),
        }
    }

    pub fn catalog_ref_type(&self, name: &str) -> Option<crate::value::TypeName> {
        if let Some((_, i, user_settings::Part::Value)) = user_settings::parse_path(name) {
            return self.user_setting_catalog(i);
        }
        let (_, _, field) = target_of(name, &self.st, &self.d).ok()?;
        let t = crate::object::implied_type(&field.ty, &self.types)?;
        (t.ns() == crate::value::NS_CONFIG && t.local().starts_with("CatalogRef.")).then_some(t)
    }

    fn user_setting_catalog(&self, i: usize) -> Option<crate::value::TypeName> {
        let types = self.user_types.as_ref()?.get(i)?;
        let [one] = types.as_slice() else {
            return None;
        };
        let t = crate::value::TypeName::parse(one)?;
        (t.ns() == crate::value::NS_CONFIG && t.local().starts_with("CatalogRef.")).then_some(t)
    }

    fn user_setting_typed(
        &self,
        name: &str,
        i: usize,
        part: user_settings::Part,
        input: &Input,
    ) -> Result<(String, Value), FormError> {
        if self.user_types.as_ref().is_none_or(|t| i >= t.len()) {
            return Err(user_settings::refused(
                name,
                "no such user setting of the composer",
            ));
        }
        match (part, input) {
            (user_settings::Part::Use, Input::Value(v @ Value::Bool(_))) => {
                Ok((name.to_string(), v.clone()))
            }
            (user_settings::Part::Value, Input::Value(v @ Value::Ref(r)))
                if self
                    .user_types
                    .as_ref()
                    .and_then(|t| t.get(i))
                    .is_some_and(|t| {
                        t.iter()
                            .any(|x| TypeName::parse(x).as_ref() == Some(r.type_name()))
                    }) =>
            {
                Ok((name.to_string(), v.clone()))
            }
            (user_settings::Part::Value, Input::Text(_))
                if self.user_setting_catalog(i).is_some() =>
            {
                Err(user_settings::refused(
                    name,
                    "a reference is found by its text in the choice data",
                ))
            }
            _ => Err(user_settings::refused(
                name,
                "this value of a user setting (not observed)",
            )),
        }
    }

    pub fn number_field(&self, name: &str) -> bool {
        target_of(name, &self.st, &self.d).is_ok_and(|(_, _, field)| {
            crate::object::implied_type(&field.ty, &self.types)
                .is_some_and(|t| t.ns() == crate::value::NS_XS && t.local() == "decimal")
        })
    }

    pub fn enum_ref_type(&self, name: &str) -> Option<crate::value::TypeName> {
        let field = match target_of(name, &self.st, &self.d) {
            Ok((_, _, f)) => f,
            Err(_) => {
                let (head, field) = name.split_once('.')?;
                let at = self
                    .st
                    .attrs
                    .iter()
                    .position(|a| named(&a.attribute.field, head))?;
                let Kind::Object(id) = &self.st.kinds[at] else {
                    return None;
                };
                let od = self.d.objects.get(id)?;
                od.fields.iter().find(|f| named(f, field))?
            }
        };
        let t = crate::object::implied_type(&field.ty, &self.types)?;
        (t.ns() == crate::value::NS_CONFIG && t.local().starts_with("EnumRef.")).then_some(t)
    }

    pub fn reference_types(&self, ids: &[&str]) -> Option<Vec<crate::value::TypeName>> {
        ids.iter()
            .map(|id| {
                let t = self
                    .types
                    .iter()
                    .find(|t| t.type_id.eq_ignore_ascii_case(id))?;
                let (en, _) = t.kind.value_type()?;
                let name = crate::value::TypeName::new(
                    crate::value::NS_CONFIG,
                    &format!("{en}.{}", t.name),
                );
                crate::value::config_ref_class(&name).map(|_| name)
            })
            .collect()
    }

    pub fn catalog_names(&self) -> Vec<String> {
        self.types
            .iter()
            .filter(|t| t.kind == crate::metadata::MdKind::Catalog)
            .map(|t| t.name.clone())
            .collect()
    }

    pub fn ref_type_names(&self) -> Vec<(String, String)> {
        use crate::metadata::MdKind;
        self.types
            .iter()
            .filter_map(|t| {
                let (ru, en) = match t.kind {
                    MdKind::Catalog => ("СправочникСсылка", "CatalogRef"),
                    MdKind::Document => ("ДокументСсылка", "DocumentRef"),
                    MdKind::Enum => ("ПеречислениеСсылка", "EnumRef"),
                    MdKind::ExchangePlan => ("ПланОбменаСсылка", "ExchangePlanRef"),
                    MdKind::ChartOfCharacteristicTypes => (
                        "ПланВидовХарактеристикСсылка",
                        "ChartOfCharacteristicTypesRef",
                    ),
                    MdKind::ChartOfAccounts => ("ПланСчетовСсылка", "ChartOfAccountsRef"),
                    MdKind::ChartOfCalculationTypes => {
                        ("ПланВидовРасчетаСсылка", "ChartOfCalculationTypesRef")
                    }
                    MdKind::BusinessProcess => ("БизнесПроцессСсылка", "BusinessProcessRef"),
                    MdKind::Task => ("ЗадачаСсылка", "TaskRef"),
                    _ => return None,
                };
                Some((format!("{ru}.{}", t.name), format!("{en}.{}", t.name)))
            })
            .collect()
    }

    pub fn modifies_data(&self, name: &str) -> bool {
        self.modifying.iter().any(|c| c == name)
    }

    pub fn data_refs(&self) -> Vec<crate::value::Ref> {
        fn cell(c: &Cell) -> Option<&Value> {
            match c {
                Cell::Value(v) => Some(v),
                _ => None,
            }
        }
        let mut values: Vec<&Value> = Vec::new();
        for a in &self.view.attributes {
            match &a.value {
                AttrValue::Cell(c) => values.extend(cell(c)),
                AttrValue::Object { fields, tables } => {
                    values.extend(fields.iter().filter_map(|(_, c)| cell(c)));
                    for (_, _, rows) in tables {
                        values.extend(rows.iter().flatten().filter_map(cell));
                    }
                }
                AttrValue::Rows { rows, .. } => {
                    values.extend(rows.iter().flatten().filter_map(cell));
                }
                _ => {}
            }
        }
        crate::refs::collect(values)
    }

    pub fn presented(&self, r: &crate::value::Ref) -> Option<&str> {
        self.presented.get(r).map(String::as_str)
    }

    pub fn remember(&mut self, p: &crate::refs::Presentations) {
        for (r, t) in p.items() {
            if let crate::refs::Presentation::Valid(t) | crate::refs::Presentation::NotFound(t) = t
            {
                self.presented.insert(r.clone(), t.clone());
            }
        }
    }

    pub fn set_attr_local(&mut self, name: &str, v: Value) -> Result<(), String> {
        let a = self
            .st
            .attrs
            .iter_mut()
            .find(|a| crate::write::same_name(a.attribute.field.display_name(), name))
            .ok_or_else(|| format!("no attribute {name}"))?;
        match &a.value {
            AttrValue::Cell(_) | AttrValue::Other(_) => {
                a.value = AttrValue::Cell(Cell::Value(v));
                Ok(())
            }
            _ => Err(format!("the attribute {name} has no plain value")),
        }
    }

    pub fn main_reference(&self) -> Option<crate::value::Ref> {
        let main = self.st.attrs.iter().find(|a| a.main)?;
        match self.value_of(&format!("{}.Ссылка", main.attribute.field.display_name()))? {
            Value::Ref(r) => Some(r),
            _ => None,
        }
    }

    pub fn value_of(&self, name: &str) -> Option<Value> {
        if let Some((head, i, part)) = user_settings::parse_path(name) {
            let (_, _, raw) = composer_of_main(head, &self.st, &self.d)?;
            return user_settings::current(raw, i, part);
        }
        let (at, in_main, _) = target_of(name, &self.st, &self.d).ok()?;
        match value_now(&self.st, at, in_main.map(|(_, f)| f))? {
            FormValue::Cell(Cell::Value(v)) => Some(v),
            _ => None,
        }
    }

    pub fn snapshot_with(&self, changes: &[(String, Value)]) -> FormView {
        let mut v = self.snapshot();
        let settings: Vec<(&str, usize, user_settings::Part, Value)> = changes
            .iter()
            .filter_map(|(n, value)| {
                user_settings::parse_path(n).map(|(h, i, p)| (h, i, p, value.clone()))
            })
            .collect();
        if let Some((head, _, _, _)) = settings.first()
            && let Some((at, slot, raw)) = composer_of_main(head, &self.st, &self.d)
            && let Some(composer) =
                self.d
                    .data
                    .as_ref()
                    .and_then(|data| match data.layout.get(slot) {
                        Some(Slot::Field(i)) => Some(&data.fields[*i]),
                        _ => None,
                    })
        {
            let edits: Vec<(usize, user_settings::Part, Value)> = settings
                .iter()
                .filter(|(h, _, _, _)| same_name(h, head))
                .map(|(_, i, p, v)| (*i, *p, v.clone()))
                .collect();
            if let Ok(x) = user_settings::composer_with(raw, &edits)
                && let Some(a) = v.attributes.get_mut(at)
                && let AttrValue::Object { fields, .. } = &mut a.value
                && let Some((_, c)) = fields.iter_mut().find(|(f, _)| f.id == composer.id)
            {
                *c = Cell::Raw(x);
            }
        }
        for (name, value) in changes {
            if user_settings::parse_path(name).is_some() {
                continue;
            }
            let Ok((at, in_main, _)) = target_of(name, &self.st, &self.d) else {
                continue;
            };
            let Some(a) = v.attributes.get_mut(at) else {
                continue;
            };
            let period = match value {
                Value::String(t) => dcs::period_parts(t).ok().map(|(variant, dates)| {
                    let (start, end) = dates.unzip();
                    Period {
                        variant: variant.to_string(),
                        start,
                        end,
                    }
                }),
                _ => None,
            };
            match (&mut a.value, in_main) {
                (AttrValue::Cell(c), None) => *c = Cell::Value(value.clone()),
                (AttrValue::Period(p), None) => {
                    if let Some(new) = period {
                        *p = new;
                    }
                }
                (AttrValue::Object { fields, .. }, Some((_, f))) => {
                    if let Some((x, c)) = fields.iter_mut().find(|(x, _)| x.id == f.id) {
                        *c = match (is_period(x), &value) {
                            (true, Value::String(t)) => match dcs::period(t) {
                                Ok(inner) => Cell::Raw(format!(
                                    "<uo:v xmlns:uo=\"{NS_UO}\" xmlns:v8=\"{NS_CORE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{inner}</uo:v>"
                                )),
                                Err(_) => continue,
                            },
                            _ => Cell::Value(value.clone()),
                        };
                    }
                }
                _ => {}
            }
        }
        v
    }

    pub fn path_of(&self, name: &str) -> Result<String, FormError> {
        if user_settings::parse_path(name).is_some() {
            return Ok(name.to_string());
        }
        let (at, in_main, field) = target_of(name, &self.st, &self.d)?;
        Ok(match in_main {
            Some((_, f)) => format!(
                "{}.{}",
                self.st.attrs[at].attribute.field.display_name(),
                f.display_name()
            ),
            None => field.display_name().to_string(),
        })
    }

    pub fn structure_field(&self, raw: &str, field: &str) -> Result<Value, String> {
        crate::recipe::raw_structure_field(raw, &crate::report::root_namespaces(&self.form), field)
    }

    pub fn raw_value(&self, raw: &str) -> Option<crate::xml::RawValue> {
        crate::recipe::raw_value(raw, &crate::report::root_namespaces(&self.form))
    }

    pub fn raw_period(&self, raw: &str) -> Option<Period> {
        let ns = crate::report::root_namespaces(&self.form);
        let text = format!("<w {ns}>{raw}</w>");
        let doc = xml_tree::parse(&text).ok()?;
        state::period_of(doc.root_element().first_element_child()?)
    }

    pub fn dcs_available(&self) -> Option<&DcsAvailableSettings> {
        self.opened.dcs_available.as_ref()
    }

    pub fn method(&self, name: &str) -> Option<&ServerMethod> {
        find_method(&self.view.methods, name)
    }

    pub fn plan(&self, action: &FormAction, client: bool) -> Result<Plan, FormError> {
        if let FormAction::Event { target, page, text } = action {
            if !client {
                return Err(refused(format!(
                    "--event {target}: the handler of an event runs on the client"
                )));
            }
            return self
                .event_plan(target, page.as_deref(), text.as_deref())
                .map(Plan::Event);
        }
        if let (true, FormAction::Command(name), Some(_)) = (client, action, &self.client_text)
            && let Some(c) = self.view.commands.iter().find(|c| same_name(&c.name, name))
            && let CommandRun::Client {
                handler: Some(h), ..
            } = &c.run
            && !c.handlers.is_empty()
        {
            return Ok(Plan::Client {
                command: c.name.clone(),
                handler: h.clone(),
            });
        }
        let (method, params, command) = method_of(
            action,
            &self.view.methods,
            &self.view.commands,
            self.has_module,
        )?;
        Ok(Plan::Server {
            method,
            params,
            command,
        })
    }
}

impl<R: RandomSource> Session<R> {
    pub fn run_form(&mut self, req: &FormRequest) -> Result<FormView, SessionError> {
        let mut run = self.form_open(&req.target, false)?;
        let planned = req
            .steps
            .iter()
            .map(|s| run.plan(&s.action, false))
            .collect::<Result<Vec<_>, _>>();
        let planned = match planned {
            Ok(p) => p,
            Err(e) => return Err(self.form_abort(run, e.into())),
        };
        self.form_opening_messages(&mut run);
        for (k, (step, plan)) in req.steps.iter().zip(planned).enumerate() {
            let Plan::Server {
                method,
                params,
                command,
            } = plan
            else {
                unreachable!("a client plan is not made without `client`")
            };
            let called =
                self.form_method_call(&mut run, &step.change, &method, &params, command, false);
            let at = match called {
                Ok(at) => at,
                Err(e) if k == 0 => return Err(self.form_abort(run, e)),
                Err(e) => {
                    run.refuse(&req.steps[k..], e);
                    break;
                }
            };
            run.view.runs.push(Ran::Call(at));
            if !matches!(run.view.calls[at].outcome, CallOutcome::Done { .. }) {
                run.view.not_run = steps_text(&req.steps[k + 1..]);
                break;
            }
        }
        Ok(self.form_close(run))
    }

    pub fn form_open(
        &mut self,
        target: &FormTarget,
        client: bool,
    ) -> Result<FormRun, SessionError> {
        self.form_open_params(target, &[], client)
    }

    pub fn form_open_params(
        &mut self,
        target: &FormTarget,
        params: &[(String, Value)],
        client: bool,
    ) -> Result<FormRun, SessionError> {
        let pro = self.prologue(true)?;
        let types = self.session_types("the types of the values of the form")?;
        let (key, reference, processor) = match target {
            FormTarget::Form(k) => (k.clone(), None, None),
            FormTarget::Object { reference, key } => (
                match key {
                    Some(k) => k.clone(),
                    None => form_key(reference)?,
                },
                Some(reference),
                None,
            ),
            FormTarget::External { key, processor } => {
                (key.clone(), None, Some(processor.as_str()))
            }
        };
        let (fid, answer) = self.open_form_of(&key, reference, processor, params)?;
        let opened = self.form_in(
            (&pro.conf, &pro.defs),
            &answer,
            types,
            reference,
            client,
            client,
        );
        self.closing_on_error(&fid, opened)
    }

    pub fn form_open_with(
        &mut self,
        from: &FormRun,
        key: &str,
        params: &[(String, Value)],
    ) -> Result<Opening, SessionError> {
        self.form_open_with_raw(from, key, params, &[])
    }

    pub fn form_open_with_raw(
        &mut self,
        from: &FormRun,
        key: &str,
        params: &[(String, Value)],
        raw: &[(String, String)],
    ) -> Result<Opening, SessionError> {
        self.form_open_with_url(from, key, params, raw, None)
    }

    pub fn form_open_with_url(
        &mut self,
        from: &FormRun,
        key: &str,
        params: &[(String, Value)],
        raw: &[(String, String)],
        url: Option<&str>,
    ) -> Result<Opening, SessionError> {
        let req = report::query_request_values_url(key, params, raw, url)?;
        self.form_open_request(from, &req)
    }

    pub fn form_open_choice(
        &mut self,
        from: &FormRun,
        current: &crate::value::Ref,
    ) -> Result<Opening, SessionError> {
        self.form_open_choice_with(from, current, &[])
    }

    pub fn form_open_choice_with(
        &mut self,
        from: &FormRun,
        current: &crate::value::Ref,
        extra: &[(String, Value)],
    ) -> Result<Opening, SessionError> {
        let ty = current.type_name();
        let local = ty.local();
        let Some(name) = local.strip_prefix("CatalogRef.") else {
            return Err(FormError::Refused(format!(
                "the choice form of the type {local} (not observed)"
            ))
            .into());
        };
        let types = self.session_types("the type of the choice form")?;
        let type_id = types
            .iter()
            .find(|t| t.kind == crate::metadata::MdKind::Catalog && t.name == name)
            .map(|t| t.type_id.clone())
            .ok_or_else(|| {
                SessionError::Protocol(format!("no type {local} in the types of the session"))
            })?;
        let id = self.form_of_type(&type_id, 5)?;
        let req = report::choice_query_request_with(&id, current, extra)?;
        self.form_open_request(from, &req)
    }

    pub fn form_open_folder_choice(
        &mut self,
        from: &FormRun,
        current: &crate::value::Ref,
    ) -> Result<Opening, SessionError> {
        let ty = current.type_name();
        let local = ty.local();
        let Some(name) = local.strip_prefix("CatalogRef.") else {
            return Err(FormError::Refused(format!(
                "the choice form of groups of the type {local} (not observed)"
            ))
            .into());
        };
        let body = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" \
             xmlns:d1p1=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
             xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"d1p1:{}\">{}</request>",
            xml::escape_attr(local),
            current.uuid()
        );
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "misc/hierarchyKind",
            "POST",
            "/e1cib/misc/hierarchyKind",
            &h,
            &body::zstd_compress(body.as_bytes()),
            &[200],
        )?;
        let answer = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&answer);
        let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
            .map_err(|e| SessionError::Protocol(format!("misc/hierarchyKind: {e}")))?;
        let got = doc.root_element().text().map(str::trim).unwrap_or_default();
        if got != "2" {
            return Err(FormError::Refused(format!(
                "the choice form of groups of {local} with misc/hierarchyKind {got} (not observed)"
            ))
            .into());
        }
        let types = self.session_types("the type of the choice form of groups")?;
        let type_id = types
            .iter()
            .find(|t| t.kind == crate::metadata::MdKind::Catalog && t.name == name)
            .map(|t| t.type_id.clone())
            .ok_or_else(|| {
                SessionError::Protocol(format!("no type {local} in the types of the session"))
            })?;
        let id = self.form_of_type(&type_id, 6)?;
        let req = report::folder_choice_query_request(&id, current)?;
        self.form_open_request(from, &req)
    }

    pub fn ref_form_id(
        &mut self,
        of: &crate::value::Ref,
        kind: u32,
    ) -> Result<String, SessionError> {
        let ty = of.type_name();
        let local = ty.local();
        let (stem, name) = local
            .split_once('.')
            .ok_or_else(|| SessionError::Protocol(format!("the type {local} names no object")))?;
        let md = crate::metadata::MdKind::of_stem(stem.strip_suffix("Ref").unwrap_or(stem));
        let types = self.session_types("the type of the form")?;
        let type_id = types
            .iter()
            .find(|t| t.kind == md && t.name == name)
            .map(|t| t.type_id.clone())
            .ok_or_else(|| {
                SessionError::Protocol(format!("no type {local} in the types of the session"))
            })?;
        self.form_of_type(&type_id, kind)
    }

    pub fn catalog_form_id(
        &mut self,
        of: &crate::value::Ref,
        kind: u32,
    ) -> Result<String, SessionError> {
        let ty = of.type_name();
        let local = ty.local();
        let Some(name) = local.strip_prefix("CatalogRef.") else {
            return Err(
                FormError::Refused(format!("the form of the type {local} (not observed)")).into(),
            );
        };
        let types = self.session_types("the type of the form")?;
        let type_id = types
            .iter()
            .find(|t| t.kind == crate::metadata::MdKind::Catalog && t.name == name)
            .map(|t| t.type_id.clone())
            .ok_or_else(|| {
                SessionError::Protocol(format!("no type {local} in the types of the session"))
            })?;
        self.form_of_type(&type_id, kind)
    }

    pub fn form_open_choice_form(
        &mut self,
        from: &FormRun,
        form: &str,
        current: &crate::value::Ref,
        extra: &[(String, Value)],
    ) -> Result<Opening, SessionError> {
        let req =
            report::choice_query_request_with(&format!("urn:form:md:0:{form}"), current, extra)?;
        self.form_open_request(from, &req)
    }

    pub fn form_open_create(
        &mut self,
        from: &FormRun,
        current: &crate::value::Ref,
        text: &str,
    ) -> Result<Opening, SessionError> {
        let ty = current.type_name();
        let local = ty.local();
        let Some(name) = local.strip_prefix("CatalogRef.") else {
            return Err(FormError::Refused(format!(
                "the form of a new object of the type {local} (not observed)"
            ))
            .into());
        };
        let types = self.session_types("the type of the form of a new object")?;
        let type_id = types
            .iter()
            .find(|t| t.kind == crate::metadata::MdKind::Catalog && t.name == name)
            .map(|t| t.type_id.clone())
            .ok_or_else(|| {
                SessionError::Protocol(format!("no type {local} in the types of the session"))
            })?;
        let id = self.form_of_type(&type_id, 0)?;
        let req = report::create_query_request(&id, text);
        self.form_open_request(from, &req)
    }

    pub fn form_write_choice_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
    ) -> Result<usize, SessionError> {
        let method = ServerMethod {
            name: "controller::write".into(),
            function: true,
            params: 3,
            required: 3,
            place: MethodPlace::Server,
            export: false,
        };
        let shown = [
            Value::Structure(crate::value::Structure::new()),
            Value::Bool(true),
            Value::String(String::new()),
        ];
        let raw = "<m:param xsi:type=\"v8:Structure\"/><m:param xsi:type=\"xs:boolean\">true</m:param>\
                   <m:param xsi:type=\"xs:string\"/>";
        self.call_with(run, change, &method, &shown, Some(raw), None, false)
    }

    pub fn form_open_value(
        &mut self,
        from: &FormRun,
        value: &crate::value::Ref,
    ) -> Result<Opening, SessionError> {
        let ty = value.type_name();
        let local = ty.local();
        let (kind, name, level, group) = show_value_kind(local).map_err(FormError::Refused)?;
        let body = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" \
             xmlns:d1p1=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
             xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"d1p1:{}\">{}</request>",
            xml::escape_attr(local),
            value.uuid()
        );
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "misc/hierarchy",
            "POST",
            "/e1cib/misc/hierarchy",
            &h,
            &body::zstd_compress(body.as_bytes()),
            &[200],
        )?;
        let answer = Self::decoded(&resp)?;
        let text = String::from_utf8_lossy(&answer);
        let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
            .map_err(|e| SessionError::Protocol(format!("misc/hierarchy: {e}")))?;
        let got = doc.root_element().text().map(str::trim).unwrap_or_default();
        if got != level {
            return Err(FormError::Refused(format!(
                "ПоказатьЗначение of {local} with misc/hierarchy {got} (not observed)"
            ))
            .into());
        }
        let types = self.session_types("the type of the object form")?;
        let type_id = types
            .iter()
            .find(|t| t.kind == kind && t.name == name)
            .map(|t| t.type_id.clone())
            .ok_or_else(|| {
                SessionError::Protocol(format!("no type {local} in the types of the session"))
            })?;
        let id = self.form_of_type(&type_id, 0)?;
        let req =
            crate::object::open_request_with(&id, None, None, &show_value_params(value, group))
                .map_err(|e| SessionError::Protocol(format!("logForm?cmd=query: {e}")))?;
        self.form_open_request(from, req.as_bytes())
    }

    pub fn form_open_in_list(
        &mut self,
        from: &FormRun,
        value: &crate::value::Ref,
        object: Option<&str>,
    ) -> Result<Opening, SessionError> {
        let ty = value.type_name();
        let local = ty.local();
        let id = match object {
            Some(uuid) if !local.starts_with("CatalogRef.") => self.form_of_type(uuid, 4)?,
            _ => {
                let Some(name) = local.strip_prefix("CatalogRef.") else {
                    return Err(FormError::Refused(format!(
                        "ПоказатьВСписке of a value of the type {local} (not observed)"
                    ))
                    .into());
                };
                let types = self.session_types("the type of the list form")?;
                let type_id = types
                    .iter()
                    .find(|t| t.kind == crate::metadata::MdKind::Catalog && t.name == name)
                    .map(|t| t.type_id.clone())
                    .ok_or_else(|| {
                        SessionError::Protocol(format!(
                            "no type {local} in the types of the session"
                        ))
                    })?;
                self.form_of_type(&type_id, 4)?
            }
        };
        let req = crate::object::open_request_with(
            &id,
            None,
            None,
            &[("ТекущаяСтрока".into(), Value::Ref(value.clone()))],
        )
        .map_err(|e| SessionError::Protocol(format!("logForm?cmd=query: {e}")))?;
        self.form_open_request(from, req.as_bytes())
    }

    fn form_open_request(&mut self, from: &FormRun, req: &[u8]) -> Result<Opening, SessionError> {
        let conf = self.config_version()?;
        let types = self.session_types("the types of the values of the form")?;
        let req = body::zstd_compress(req);
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            QUERY,
            "POST",
            "/e1cib/logForm?cmd=query",
            &h,
            &req,
            &[200, 400],
        )?;
        let answer = Self::decoded(&resp)?;
        if resp.status == 400 {
            return match read_answer(resp.status, &answer)? {
                Answer::Failed { reason, text, .. } => Ok(Opening::Refused { reason, text }),
                Answer::Done { .. } => Err(shape(QUERY, "HTTP 400 without an exception").into()),
            };
        }
        let fid = crate::object::opened(&answer).map_err(ObjectError::from)?;
        let opened = self
            .form_in((&conf, &from.defs), &answer, types, None, true, true)
            .and_then(|mut run| {
                self.form_events(&mut run)?;
                Ok(run)
            });
        self.closing_on_error(&fid, opened)
            .map(|run| Opening::Opened(Box::new(run)))
    }

    pub fn form_documents(&mut self, run: &mut FormRun, limits: crate::spreadsheet::SheetLimits) {
        let mut docs: Vec<crate::session::ReportSheet> = Vec::new();
        let answers = run.sheet_answers.clone();
        for answer in &answers {
            match self.sheets_of(answer, limits) {
                Ok(sheets) => {
                    for sheet in sheets {
                        match docs.iter_mut().find(|s| s.position == sheet.position) {
                            Some(old) => *old = sheet,
                            None => docs.push(sheet),
                        }
                    }
                }
                Err(e) => run.view.warnings.push(format!(
                    "a spreadsheet document the call changed was not read: {e}"
                )),
            }
        }
        run.view.documents = docs;
    }

    pub(crate) fn client_module_text(&mut self, id: &ModuleId) -> Result<String, String> {
        self.module_source(id)
            .map(|s| xml::plain_text(&s.text))
            .map_err(|e| e.to_string())
    }

    pub fn form_events(&mut self, run: &mut FormRun) -> Result<(), SessionError> {
        if run.events.is_some() {
            return Ok(());
        }
        if run.form.id.is_empty() {
            run.events = Some(Vec::new());
            run.event_chains = Some(Vec::new());
            run.all_event_chains = Some(Vec::new());
            return Ok(());
        }
        let conf = self.config_version()?;
        let roles = self
            .login_info()
            .and_then(|i| i.roles_id.clone())
            .unwrap_or_else(|| "0".to_string());
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let iweb = self.iweb();
        let eff_conf = if run.form.id.starts_with("urn:form:ext:") {
            run.form.confver.as_deref().unwrap_or(&conf)
        } else {
            &conf
        };
        let alt_q = if run.form.id.starts_with("urn:form:ext:") {
            run.form
                .alt_id
                .as_deref()
                .map(|a| format!("&altFormId={}", crate::object::form_id_query(a)))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let resp = self.step(
            "logForm/elements",
            "GET",
            &format!(
                "/e1cib/logForm?sysver={sysver}&cmd=elements&clang=ru&formId={}&confver={eff_conf}&rolesId={roles}\
&iweb={iweb}{alt_q}",
                crate::object::form_id_query(&run.form.id)
            ),
            &h,
            &[],
            &[200],
        )?;
        let body = Self::decoded(&resp)?;
        run.events = Some(read_form_events(&body)?);
        run.event_chains = Some(read_form_event_chains(&body)?);
        run.all_event_chains = Some(handlers::read_event_chains(&body)?);
        run.read_handlers(&body, &mut |id| self.client_module_text(id));
        if !run.items_loaded() {
            let _ = run.items_from(&body);
        }
        self.form_layout(run);
        Ok(())
    }

    pub fn forms_close(&mut self, runs: Vec<FormRun>) -> Vec<FormView> {
        runs.into_iter().map(|r| self.form_close(r)).collect()
    }

    pub fn form_opening_messages(&mut self, run: &mut FormRun) {
        match self.user_messages() {
            Ok(m) => run.view.opening_messages = m,
            Err(e) => run
                .view
                .warnings
                .push(format!("the messages of the opening were not read: {e}")),
        }
    }

    pub fn form_close(&mut self, mut run: FormRun) -> FormView {
        run.close_items();
        if run.is_detached() {
            return run.view;
        }
        self.save_setting_before_close(&mut run);
        if let Err(e) = self.close_form(&run.opened.fid) {
            run.view
                .warnings
                .push(format!("the form was not closed: {e}"));
        }
        run.view
    }

    pub fn forms_close_at_once(&mut self, runs: Vec<FormRun>) -> Vec<FormView> {
        let mut runs = runs;
        for r in &mut runs {
            r.close_items();
            if !r.is_detached() {
                self.save_setting_before_close(r);
            }
        }
        let fids: Vec<&str> = runs
            .iter()
            .filter(|r| !r.is_detached())
            .map(|r| r.opened.fid.as_str())
            .collect();
        let failed = if fids.is_empty() {
            None
        } else {
            self.close_forms(&fids).err().map(|e| e.to_string())
        };
        runs.into_iter()
            .map(|mut r| {
                if let Some(e) = failed.as_ref().filter(|_| !r.is_detached()) {
                    r.view
                        .warnings
                        .push(format!("the form was not closed: {e}"));
                }
                r.view
            })
            .collect()
    }

    pub fn form_abort(&mut self, run: FormRun, e: SessionError) -> SessionError {
        match self.closing::<()>(&run.opened.fid, Err(e)) {
            Err(e) => e,
            Ok(()) => SessionError::Protocol("the form was closed without its error".into()),
        }
    }

    fn closing_on_error<T>(
        &mut self,
        fid: &str,
        outcome: Result<T, SessionError>,
    ) -> Result<T, SessionError> {
        match outcome {
            Ok(v) => Ok(v),
            Err(e) => self.closing(fid, Err(e)),
        }
    }

    pub(crate) fn form_in(
        &mut self,
        (conf, defs): (&str, &[u8]),
        answer: &[u8],
        types: Vec<MdType>,
        reference: Option<&Ref>,
        with_wo: bool,
        always_client: bool,
    ) -> Result<FormRun, SessionError> {
        let opened = read_opened(answer)?;
        let form = report::read_opened(answer)?;
        let descr = self.form_description(conf, answer)?;
        let main_id = opened
            .properties
            .iter()
            .find(|(_, m)| *m)
            .map(|(id, _)| id.as_str());
        let mut d = described(&descr, main_id)?;
        let mut added_warning = None;
        match report::read_added_attributes(answer, d.attributes.len()) {
            Ok(added) => {
                d.attributes.extend(added);
                d.unreadable_root
                    .extend(crate::formdescr::read_added_unreadable(answer));
            }
            Err(e) => {
                added_warning = Some(format!("the attributes the form added are not read: {e}"))
            }
        }
        let st = state_of(answer, QUERY, &opened.properties, &d, &types)?;
        let (methods, all_ids) = read_all_methods(answer)?;
        let ids = all_ids.first().cloned();
        let client_id = ids.as_ref().map(|i| i.context.clone());
        let module_name = ids.as_ref().map(|i| i.module_name.clone());
        let module = ids.as_ref().map(|i| FormModule {
            name: i.module_name.clone(),
            context: i.context.to_string(),
            without_context: i.without_context.as_ref().map(ModuleId::to_string),
        });
        let mut warnings: Vec<String> = added_warning.into_iter().collect();
        let names = read_commands(answer)?;
        let command_chains = read_command_chains(answer)?;
        let modifying = read_modifying(answer)?;
        let needs_client = all_ids.len() > 1
            || names.iter().any(|(_, h)| match h.as_slice() {
                [one] => find_method(&methods, one).is_none(),
                _ => false,
            });
        let client = match (&client_id, needs_client || always_client) {
            (Some(id), true) => match self.module_source(id) {
                Ok(s) => Some(s.text),
                Err(e) => {
                    warnings.push(format!("the client module of the form was not read: {e}"));
                    None
                }
            },
            _ => None,
        };
        let client_text = client.as_ref().map(|b| xml::plain_text(b));
        let wo = ids.as_ref().and_then(|i| i.without_context.clone());
        let mut whole_module = wo.is_none();
        let full_text = match (&client_text, wo.filter(|_| with_wo)) {
            (Some(ctx), Some(id)) => match self.module_source(&id) {
                Ok(s) => {
                    whole_module = true;
                    Some(merge_parts(ctx, &xml::plain_text(&s.text)))
                }
                Err(e) => {
                    warnings.push(format!(
                        "the out-of-context part of the form module was not read: {e}"
                    ));
                    Some(ctx.clone())
                }
            },
            (ctx, _) => ctx.clone(),
        };
        let mut ext_modules = Vec::new();
        if needs_client || always_client {
            for ext_id in all_ids.iter().skip(1) {
                let ext_ctx = match self.module_source(&ext_id.context) {
                    Ok(s) => xml::plain_text(&s.text),
                    Err(e) => {
                        warnings.push(format!(
                            "the extension client module {} was not read: {e}",
                            ext_id.module_name
                        ));
                        continue;
                    }
                };
                let ext_text = match ext_id.without_context.as_ref().filter(|_| with_wo) {
                    Some(wo_id) => match self.module_source(wo_id) {
                        Ok(s) => merge_parts(&ext_ctx, &xml::plain_text(&s.text)),
                        Err(e) => {
                            warnings.push(format!(
                                "the extension out-of-context module {} was not read: {e}",
                                ext_id.module_name
                            ));
                            ext_ctx
                        }
                    },
                    None => ext_ctx,
                };
                let extension = ext_id
                    .module_name
                    .split_once(' ')
                    .map(|(ext, _)| ext.to_string())
                    .unwrap_or_else(|| ext_id.context.extension().unwrap_or_default().to_string());
                ext_modules.push(FormExtModule {
                    extension,
                    module_name: ext_id.module_name.clone(),
                    text: ext_text,
                });
            }
        }
        let modules = match modules::parse_defs(defs) {
            Ok(m) => m,
            Err(e) => {
                warnings.push(format!(
                    "the modules of the configuration were not read: {e}"
                ));
                Vec::new()
            }
        };
        let ext_texts: Vec<String> = ext_modules.iter().map(|m| m.text.clone()).collect();
        let mut common_texts = calls::CommonTexts::default();
        let commands = {
            let mut fetch = |id: &ModuleId| self.client_module_text(id);
            let mut commons = calls::Commons::new(&modules, &mut common_texts, &mut fetch);
            let commands = commands_with(
                answer,
                &methods,
                full_text.as_deref(),
                &ext_texts,
                Some(&mut commons),
            )?;
            warnings.append(&mut commons.warnings);
            commands
        };
        if let Some((r, attr)) = reference.zip(st.attrs.iter().find(|a| a.main)) {
            check_reference(r, attr)?;
        }
        let view = FormView {
            form_id: form.id.clone(),
            names: form.names.clone(),
            title: opened.title.clone(),
            title_by_code: opened.title_by_code,
            url_given: opened.url_given,
            read_only: opened.read_only.unwrap_or(false),
            attributes: st.attrs.clone(),
            methods,
            commands,
            command_ids: read_command_ids(answer),
            warnings,
            module,
            has_ext_modules: !ext_modules.is_empty(),
            variant_key: xml_tree::parse(&xml::value_text(answer))
                .ok()
                .and_then(|d| items::form_variant_key(d.root_element())),
            ..FormView::default()
        };
        let lists = crate::dlist::form_portions(answer, &crate::dlist::TypeIndex::new(&types));
        let list_versions = crate::dlist::list_versions(answer);
        let list_roots = crate::dlist::list_roots(answer);
        let text = xml::value_text(answer);
        let early_elchs = xml_tree::parse(&text)
            .map(|doc| items::elchs_of(doc.root_element()))
            .unwrap_or_default()
            .into_iter()
            .map(|c| (false, c))
            .collect();
        let main_add_props = xml_tree::parse(&text)
            .ok()
            .map(|doc| items::form_add_prop_values(doc.root_element(), items::MAIN_PROPS_READ))
            .unwrap_or_default();
        let opening_layout = text.contains("<hippo").then(|| text.to_string());
        let locked = st
            .dd
            .as_ref()
            .and_then(items::Dd::locked)
            .unwrap_or_default();
        let list_used = st.attrs.iter().filter_map(used_fields).collect();
        Ok(FormRun {
            form,
            opened,
            d,
            st,
            types,
            has_module: client_id.is_some(),
            client_text: full_text,
            ext_modules,
            command_chains,
            whole_module,
            common_texts,
            module_name,
            modules,
            items: None,
            modifying,
            locked,
            presented: Default::default(),
            early_elchs,
            opening_layout,
            conf: conf.to_string(),
            lists,
            list_used,
            list_versions,
            list_pending_settings: Vec::new(),
            close_change: None,
            list_roots,
            tree_tables: Vec::new(),
            defs: defs.to_vec(),
            events: None,
            event_chains: None,
            all_event_chains: None,
            sheet_answers: Vec::new(),
            user_types: crate::dcs::user_setting_types(answer),
            states: Vec::new(),
            main_add_props,
            main_add_props_journal: Vec::new(),
            view,
        })
    }

    pub fn form_lock(&mut self, run: &mut FormRun) -> Result<(), SessionError> {
        let r = run
            .main_reference()
            .filter(|r| !r.is_empty())
            .ok_or_else(|| refused("the lock of a form without the reference of an object"))?;
        let method = ServerMethod {
            name: "form::forceLockProperties".into(),
            function: true,
            params: 6,
            required: 6,
            place: MethodPlace::ServerWithoutContext,
            export: false,
        };
        let version = run
            .st
            .attrs
            .iter()
            .find(|a| a.main)
            .and_then(|m| {
                run.value_of(&format!(
                    "{}.ВерсияДанных",
                    m.attribute.field.display_name()
                ))
            })
            .and_then(|v| match v {
                Value::String(s) if !s.is_empty() => Some(s),
                _ => None,
            })
            .unwrap_or_else(|| "AAAAAQAAAAA=".to_string());
        let params = [
            Value::Bool(true),
            Value::String(run.opened.fid.clone()),
            Value::Bool(false),
            Value::String("obj".into()),
            Value::Ref(r),
            Value::String(version),
        ];
        let at =
            self.form_method_call(run, &ObjectChange::default(), &method, &params, None, false)?;
        match run.view.calls.get(at).map(|c| &c.outcome) {
            Some(CallOutcome::Done { ret, .. }) => {
                run.locked =
                    !matches!(ret, Some(Cell::Value(Value::Number(n))) if n.to_string() != "0");
                Ok(())
            }
            other => Err(refused(format!("form::forceLockProperties: {other:?}")).into()),
        }
    }

    pub fn form_method_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
        method: &ServerMethod,
        params: &[Value],
        command: Option<String>,
        client: bool,
    ) -> Result<usize, SessionError> {
        self.call_with(run, change, method, params, None, command, client)
    }

    pub fn form_write_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
        document_mode: Option<&str>,
    ) -> Result<usize, SessionError> {
        self.write_call(run, change, document_mode, false)
    }

    pub fn form_write_close_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
        document_mode: Option<&str>,
    ) -> Result<usize, SessionError> {
        self.write_call(run, change, document_mode, true)
    }

    fn write_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
        document_mode: Option<&str>,
        flag: bool,
    ) -> Result<usize, SessionError> {
        if let Some(m) = document_mode
            && !matches!(m, "Write" | "Posting" | "UndoPosting")
        {
            return Err(refused(format!("{m}: not a mode of the write of a document")).into());
        }
        let count = if document_mode.is_some() { 4 } else { 3 };
        let method = ServerMethod {
            name: "controller::write".into(),
            function: true,
            params: count,
            required: count,
            place: MethodPlace::Server,
            export: false,
        };
        let mut mode = crate::value::Structure::new();
        let mut shown = Vec::new();
        if let Some(m) = document_mode {
            mode.insert("РежимЗаписи", Value::String(m.to_string()))
                .map_err(|e| SessionError::Protocol(e.to_string()))?;
            shown.push(Value::Structure(mode));
            shown.push(Value::Bool(crate::write::posting(m)));
        } else {
            shown.push(Value::Structure(mode));
        }
        shown.push(Value::Bool(flag));
        shown.push(Value::String(String::new()));
        let raw = crate::write::params_flag_xml(document_mode, flag);
        self.call_with(run, change, &method, &shown, Some(&raw), None, false)
    }

    pub fn form_save_setting(&mut self, run: &mut FormRun) -> Result<usize, SessionError> {
        let change = run.close_change.take().unwrap_or_default();
        let name = run
            .view
            .names
            .get(1)
            .or(run.view.names.last())
            .cloned()
            .filter(|n| !n.is_empty())
            .ok_or_else(|| refused("form::saveSetting of a form without its name"))?;
        let method = ServerMethod {
            name: "form::saveSetting".into(),
            function: false,
            params: 4,
            required: 4,
            place: MethodPlace::Server,
            export: false,
        };
        let shown = [
            Value::String(name.clone()),
            Value::Null,
            Value::Null,
            Value::Bool(true),
        ];
        let raw = format!(
            "<m:param xsi:type=\"xs:string\">{}</m:param><m:param xsi:nil=\"true\"/><m:param xsi:nil=\"true\"/>\
             <m:param xsi:type=\"xs:boolean\">true</m:param>",
            xml::escape_text(&name)
        );
        self.call_with(run, &change, &method, &shown, Some(&raw), None, false)
    }

    fn save_setting_before_close(&mut self, run: &mut FormRun) {
        if !(run.view.settings_data_modified && run.view.auto_save_settings) {
            return;
        }
        let failed = match self.form_save_setting(run) {
            Ok(at) => match run.view.calls.get(at).map(|c| &c.outcome) {
                Some(CallOutcome::Done { .. }) => {
                    run.view.settings_data_modified = false;
                    None
                }
                other => Some(format!("{other:?}")),
            },
            Err(e) => Some(e.to_string()),
        };
        if let Some(e) = failed {
            run.view.warnings.push(format!(
                "the data of the form were not saved in the settings: {e}"
            ));
        }
    }

    pub fn form_read_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
    ) -> Result<usize, SessionError> {
        let method = ServerMethod {
            name: "controller::read".into(),
            function: false,
            params: 0,
            required: 0,
            place: MethodPlace::Server,
            export: false,
        };
        self.call_with(run, change, &method, &[], Some(""), None, false)
    }

    pub fn form_compose_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
    ) -> Result<usize, SessionError> {
        let params = crate::dcs::compose_params(18);
        let method = ServerMethod {
            name: crate::dcs::COMPOSE_RESULT.into(),
            function: false,
            params: params.len() as u32,
            required: params.len() as u32,
            place: MethodPlace::Server,
            export: false,
        };
        self.call_with(run, change, &method, &params, None, None, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn call_with(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
        method: &ServerMethod,
        params: &[Value],
        raw: Option<&str>,
        command: Option<String>,
        client: bool,
    ) -> Result<usize, SessionError> {
        self.call_with_pchs(run, change, method, params, raw, command, client, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn call_with_pchs(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
        method: &ServerMethod,
        params: &[Value],
        raw: Option<&str>,
        command: Option<String>,
        client: bool,
        pchs: Option<String>,
    ) -> Result<usize, SessionError> {
        let mut warnings = Vec::new();
        let prepared = self.prepare_call(run, change, method, params, raw, pchs, &mut warnings);
        run.view.warnings.append(&mut warnings);
        let (body, set) = prepared?;
        let mut returned = Vec::new();
        let outcome = self.send_call(run, method, body, &mut warnings, &mut returned);
        run.view.warnings.append(&mut warnings);
        let messages = match self.user_messages() {
            Ok(m) => m,
            Err(e) => {
                run.view
                    .warnings
                    .push(format!("the messages to the user were not read: {e}"));
                Vec::new()
            }
        };
        run.view.calls.push(Called {
            method: method.name.clone(),
            place: method.place,
            command,
            client,
            params: params.to_vec(),
            returned,
            set,
            outcome,
            messages,
        });
        Ok(run.view.calls.len() - 1)
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_call(
        &mut self,
        run: &mut FormRun,
        change: &ObjectChange,
        method: &ServerMethod,
        params: &[Value],
        raw: Option<&str>,
        written: Option<String>,
        warnings: &mut Vec<String>,
    ) -> Result<(Vec<u8>, Vec<SetValue>), SessionError> {
        Ok(match method.place {
            MethodPlace::Server => {
                let own = written.is_none();
                let (pchs, set) = match written {
                    Some(p) => (p, Vec::new()),
                    None => pchs_of(change, &run.st, &run.d, &run.types)?,
                };
                if own && pchs != report::EMPTY_PCHS {
                    run.st
                        .apply_own(&state::request_doc(&pchs), &run.d, &run.types, warnings)?;
                }
                let mut elchs_inner = run.main_add_props_elchs_inner();
                if let Some(items) = run.items.as_ref() {
                    elchs_inner.push_str(&items.elchs_inner());
                }
                let elchs = items::wrap_elchs(&elchs_inner);
                let modified = run.view.modified;
                let dd = run.dd_text(modified, run.locked);
                let changes = format!("{elchs}{pchs}");
                let body = match raw {
                    Some(raw) => report::call_request_dd_xml(
                        &run.form,
                        &method.name,
                        raw,
                        &changes,
                        dd.as_deref(),
                    )?,
                    None => report::call_request_dd(
                        &run.form,
                        &method.name,
                        params,
                        &changes,
                        dd.as_deref(),
                    )?,
                };
                run.st.journal.clear();
                run.main_add_props_journal.clear();
                for (_, t) in &mut run.st.sheet_trees {
                    t.modified = false;
                }
                if let Some(items) = run.items.as_mut() {
                    items.take_elchs();
                }
                (body, set)
            }
            MethodPlace::ServerWithoutContext => {
                if !(change.set.is_empty() && change.tables.is_empty()) {
                    return Err(refused(format!(
                        "{} is a server method without context: it does not see the attributes of the form, they are not set",
                        method.name
                    ))
                    .into());
                }
                (
                    call_without_context_request(
                        &run.form.id,
                        &run.opened.fid,
                        &method.name,
                        params,
                    )?,
                    Vec::new(),
                )
            }
        })
    }

    fn send_call(
        &mut self,
        run: &mut FormRun,
        method: &ServerMethod,
        body: Vec<u8>,
        warnings: &mut Vec<String>,
        returned: &mut Vec<Option<Cell>>,
    ) -> CallOutcome {
        let (step, path) = match method.place {
            MethodPlace::Server => ("logForm/call", "/e1cib/logForm?cmd=call"),
            MethodPlace::ServerWithoutContext => {
                ("logForm/callWOContext", "/e1cib/logForm?cmd=callWOContext")
            }
        };
        let req_body = body::zstd_compress(&body);
        let h = self.headers("application/xml", true, true);
        let resp = match self.step_once(step, "POST", path, &h, &req_body, &[200, 400, 500]) {
            Ok(r) => r,
            Err(e) => return CallOutcome::Unknown(e.to_string()),
        };
        let decoded = match Self::decoded(&resp) {
            Ok(b) => b,
            Err(e) => return CallOutcome::Unknown(e.to_string()),
        };
        let redescribed = if method.place == MethodPlace::Server
            && matches!(read_answer(resp.status, &decoded), Ok(Answer::Done { .. }))
        {
            match redescribe(run, &decoded) {
                Ok(r) => r,
                Err(e) => return CallOutcome::Unknown(e.to_string()),
            }
        } else {
            None
        };
        let (d, types) = (&run.d, &run.types);
        match read_answer(resp.status, &decoded) {
            Err(e) => CallOutcome::Unknown(e.to_string()),
            Ok(Answer::Done { ret }) => {
                *returned = returned_params(&decoded);
                let changed = match redescribed {
                    Some(c) => c,
                    None => match changes_of(&decoded, &run.st.attrs, d.data.as_ref(), types) {
                        Ok(c) => c,
                        Err(e) => return CallOutcome::Unknown(e.to_string()),
                    },
                };
                if changed.iter().any(|c| matches!(c, Changed::Sheet { .. })) {
                    run.sheet_answers.push(decoded.clone());
                }
                if method.place == MethodPlace::Server {
                    run.states = report::read_states(&decoded);
                }
                if method.place == MethodPlace::Server {
                    let text = xml::value_text(&decoded);
                    let before = run.current();
                    if let Err(e) = run.st.apply(&text, d, types, warnings) {
                        warnings.push(format!(
                            "the data of the form are not followed after the call: {e}"
                        ));
                    }
                    if let Some(group) = run.left_page_current(&before) {
                        run.current_mut().item = Some(group);
                    }
                    if let Some(locked) = answered_lock(&text) {
                        run.locked = locked;
                    }
                    run.answer_items(&text, warnings);
                    run.keep_tree_roots();
                    if let Some(k) = xml_tree::parse(&text)
                        .ok()
                        .and_then(|d| items::form_variant_key(d.root_element()))
                    {
                        run.view.variant_key = Some(k);
                    }
                    if let Ok(doc) = xml_tree::parse(&text) {
                        let props =
                            items::form_add_prop_values(doc.root_element(), items::MAIN_PROPS_READ);
                        run.apply_server_main_add_props(props);
                    }
                    if let Some(on) = xml_tree::parse(&text)
                        .ok()
                        .and_then(|d| form_read_only(d.root_element()))
                    {
                        run.view.read_only = on;
                        run.opened.read_only = Some(on);
                    }
                    if let Some(t) = xml_tree::parse(&text)
                        .ok()
                        .and_then(|d| code_title(d.root_element()))
                    {
                        run.view.title = Some(t);
                        run.view.title_by_code = true;
                    }
                    if !run.view.title_by_code
                        && let Some(t) = xml_tree::parse(&text)
                            .ok()
                            .and_then(|d| dd_title(d.root_element()))
                    {
                        run.view.title = shown_title(run.opened.form_title.as_ref(), Some(t));
                    }
                    run.answer_layout(&text);
                }
                self.set_last_exception(None);
                self.set_last_error(None);
                CallOutcome::Done { ret, changed }
            }
            Ok(Answer::Failed {
                reason,
                text,
                causes,
            }) => {
                let exc_info = xml::parse_exception_info(&decoded);
                let changed = if method.place == MethodPlace::Server {
                    match self.synch(&run.form.remote_key, run.st.desc, d, types) {
                        Ok((mut after, closed)) => {
                            if let Some(on) = closed {
                                run.view.read_only = on;
                                run.opened.read_only = Some(on);
                            }
                            let changed = diff(&run.st.attrs, &after.attrs);
                            if let Some(locked) = after.dd.as_ref().and_then(items::Dd::locked) {
                                run.locked = locked;
                            }
                            if after.dd.is_none() {
                                after.dd = run.st.dd.take();
                            }
                            run.st = after;
                            changed
                        }
                        Err(e) => {
                            warnings.push(format!(
                                "the data of the form after the exception were not read: {e}"
                            ));
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                self.set_last_exception(Some(exc_info));
                self.set_last_error(xml::parse_server_error(&decoded));
                CallOutcome::Failed {
                    reason,
                    text,
                    changed,
                    causes,
                }
            }
        }
    }

    fn synch(
        &mut self,
        key: &str,
        desc: u64,
        d: &Described,
        types: &[MdType],
    ) -> Result<(FormState, Option<bool>), SessionError> {
        let req = body::zstd_compress(&synch_request(key));
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            SYNCH,
            "POST",
            "/e1cib/logForm?cmd=synchException",
            &h,
            &req,
            &[200],
        )?;
        let answer = Self::decoded(&resp)?;
        let mut st = state_of(&answer, SYNCH, &[], d, types)?;
        st.apply(&xml::value_text(&answer), d, types, &mut Vec::new())?;
        (st.sin, st.seq) = synch_counters(&answer)?;
        st.desc = st.desc.max(desc);
        Ok((st, synch_read_only(&answer)))
    }

    pub fn sort_collection(
        &mut self,
        run: &mut FormRun,
        c: Coll,
        by: &[(String, bool)],
        pending: &[(String, Value)],
    ) -> Result<(), SessionError> {
        let path = run.coll_uobject_path(c).map_err(refused)?;
        let change = ObjectChange {
            set: pending
                .iter()
                .map(|(name, value)| Assign {
                    name: name.clone(),
                    input: Input::Value(value.clone()),
                })
                .collect(),
            tables: Vec::new(),
        };
        let (pchs, _) = pchs_of(&change, &run.st, &run.d, &run.types)?;
        let pchs_wire = if pchs == report::EMPTY_PCHS {
            "<pchs/>".to_string()
        } else {
            pchs.replacen(
                "<pchs ",
                "<pchs xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" ",
                1,
            )
        };
        let key = run.form.remote_key.to_ascii_uppercase();
        let req = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<key>{}</key><path>{}</path>{}<comparator/>{}</request>",
            crate::xml::escape_text(&key),
            crate::xml::escape_text(&path),
            by.iter()
                .map(|(id, asc)| format!(
                    "<sortParam><id>{}</id><asc>{asc}</asc></sortParam>",
                    crate::xml::escape_text(id)
                ))
                .collect::<String>(),
            pchs_wire,
        );
        let req_body = body::zstd_compress(req.as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step_once(
            "uobjects/sort",
            "POST",
            "/e1cib/uobjects?cmd=sort",
            &h,
            &req_body,
            &[200],
        )?;
        let decoded = Self::decoded(&resp)?;
        let mut warnings = Vec::new();
        if pchs != report::EMPTY_PCHS {
            run.st.apply_own(
                &state::request_doc(&pchs),
                &run.d,
                &run.types,
                &mut warnings,
            )?;
        }
        run.st.journal.clear();
        for (_, t) in &mut run.st.sheet_trees {
            t.modified = false;
        }
        let text = xml::value_text(&decoded);
        run.st.apply(&text, &run.d, &run.types, &mut warnings)?;
        run.st.journal.clear();
        run.view.warnings.append(&mut warnings);
        Ok(())
    }
}

fn merge_parts(ctx: &str, wo: &str) -> String {
    let mut other = wo.split('\n');
    let mut lines: Vec<String> = ctx
        .split('\n')
        .map(|line| {
            let o = other.next().unwrap_or("");
            if line.trim().is_empty() && !o.trim().is_empty() {
                let end = if line.ends_with('\r') { "\r" } else { "" };
                format!("{}{end}", o.trim_end_matches('\r'))
            } else {
                line.to_string()
            }
        })
        .collect();
    lines.extend(other.map(str::to_string));
    lines.join("\n")
}

pub fn steps_text(steps: &[FormStep]) -> Vec<String> {
    steps.iter().map(|s| step_text(&s.action)).collect()
}

impl FormRun {
    pub fn refuse(&mut self, rest: &[FormStep], e: SessionError) {
        let text = match e {
            SessionError::Form(FormError::Refused(m)) => m,
            e => e.to_string(),
        };
        if let Some(first) = rest.first() {
            self.view.refused = Some(format!("{}: {text}", step_text(&first.action)));
        }
        self.view.not_run = steps_text(rest);
    }
}

fn check_reference(r: &Ref, main: &FormAttr) -> Result<(), SessionError> {
    let AttrValue::Object { fields, .. } = &main.value else {
        return Ok(());
    };
    let shown = fields
        .iter()
        .find(|(f, _)| f.name.as_deref() == Some("Ref"))
        .map(|(_, c)| c);
    match shown {
        Some(Cell::Value(Value::Ref(got))) if got.uuid() == r.uuid() => Ok(()),
        Some(c) => Err(ObjectError::OtherObject {
            asked: format!("{}({})", r.type_name(), r.uuid()),
            got: match c {
                Cell::Value(Value::Ref(g)) => format!("{}({})", g.type_name(), g.uuid()),
                other => format!("{other:?}"),
            },
        }
        .into()),
        None => Ok(()),
    }
}

fn show_value_kind(
    local: &str,
) -> Result<(crate::metadata::MdKind, &str, &'static str, bool), String> {
    if let Some(n) = local.strip_prefix("CatalogRef.") {
        return Ok((crate::metadata::MdKind::Catalog, n, "0", true));
    }
    if let Some(n) = local.strip_prefix("DocumentRef.") {
        return Ok((crate::metadata::MdKind::Document, n, "2", false));
    }
    Err(format!(
        "ПоказатьЗначение of a value of the type {local} (not observed)"
    ))
}

fn show_value_params(value: &crate::value::Ref, group: bool) -> Vec<(String, Value)> {
    let mut out = vec![("Ключ".to_string(), Value::Ref(value.clone()))];
    if group {
        out.push(("ЭтоГруппа".into(), Value::Bool(false)));
    }
    out
}
