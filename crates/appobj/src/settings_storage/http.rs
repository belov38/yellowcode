use super::{
    Access, Columns, Fresh, Keys, OBJECT_KEY_LEN, Put, Storage, container, decode, key_of,
    key_too_long, names_a_storage, now, put_in, settings_text, structure_breaks, too_long,
    universal_now,
};
use crate::Application;
use crate::read::{read_view, store_call_error};
use crate::read_budget as budget;
use crate::txn::CallTxn;
use bsl_prim::fold_name;
use bsl_vm::{CallError, Execution, HostError, Value};
use ibschema::fields::FieldValue;
use ibschema::values::{RefId, Uuid16};
use platform_catalog::TypeIdx;
use std::sync::Arc;

const CLSID_SEARCH_HISTORY: &str = "a92a9892-86ab-48d1-91c6-754a3c40bfa5";
const CLSID_WINDOW_SETTINGS: &str = "63a2bd5a-67e3-40d1-86dd-c52a31209da2";
const CLSID_HELP_SETTINGS: &str = "f3cae74e-d0e4-4d3f-a607-f9a49ffe1cc3";
const CLSID_CLIENT_SETTINGS: &str = "c2884475-436b-4b59-9fc6-98d34c0cf3d5";
const CLSID_GLOBAL_SEARCH_HISTORY: &str = "31b7d045-28e3-45ed-b21d-b1a6355a52f1";
const TYPE_CLIENT_INTERFACE: &str = "a78eb151-4b15-4521-962d-b210ab03a094";

#[derive(Debug, Clone)]
pub struct SearchHistoryItem {
    pub path: String,
    pub comp: i64,
    pub value: Value,
    pub pres: String,
}

#[derive(Debug, Clone)]
pub enum UserSettingValue {
    Bsl(Value),
    SearchHistory(Vec<SearchHistoryItem>),
    WindowSettings(Vec<(String, String)>),
    ClientInterface(String),
    HelpSettings {
        ih: Value,
        sh: Value,
    },
    ClientSettings {
        flags: u32,
        debug_server_http: String,
        main_style: Option<String>,
    },
    GlobalSearchHistory(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct UserSettingLoad {
    pub version: Uuid16,
    pub value: Option<UserSettingValue>,
}

#[derive(Debug, Clone)]
pub struct UserSettingSaveItem {
    pub storage_kind: Option<u64>,
    pub object_key: String,
    pub settings_key: String,
    pub user: Option<String>,
    pub value: UserSettingValue,
}

#[derive(Debug, Clone)]
pub enum UserSettingsError {
    BadRequest(String),
    NotImplemented(String),
    Unread(String),
    Internal(String),
}

pub type ReadsSetting<'a> =
    &'a mut dyn FnMut(&mut Execution, &UserSettingValue) -> Result<(), String>;

impl std::fmt::Display for UserSettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UserSettingsError::BadRequest(s)
            | UserSettingsError::NotImplemented(s)
            | UserSettingsError::Unread(s)
            | UserSettingsError::Internal(s) => f.write_str(s),
        }
    }
}

struct KindSpec {
    table: &'static str,
    default_table: Option<&'static str>,
    configured_prop: Option<&'static str>,
    optional_table: bool,
}

fn kind_spec(kind: u64) -> Option<KindSpec> {
    Some(match kind {
        0 => KindSpec {
            table: "SystemSettings",
            default_table: Some("DefaultSystemSettings"),
            configured_prop: None,
            optional_table: false,
        },
        1 => KindSpec {
            table: "CommonSettings",
            default_table: None,
            configured_prop: Some("CommonSettingsStorage"),
            optional_table: false,
        },
        2 => KindSpec {
            table: "RepSettings",
            default_table: None,
            configured_prop: Some("ReportsUserSettingsStorage"),
            optional_table: false,
        },
        3 => KindSpec {
            table: "RepVarSettings",
            default_table: None,
            configured_prop: Some("ReportsVariantsStorage"),
            optional_table: false,
        },
        4 => KindSpec {
            table: "FrmDtSettings",
            default_table: None,
            configured_prop: Some("FormDataSettingsStorage"),
            optional_table: false,
        },
        5 => KindSpec {
            table: "DynListSettings",
            default_table: None,
            configured_prop: Some("DynamicListsUserSettingsStorage"),
            optional_table: false,
        },
        6 => KindSpec {
            table: "ErrorProcessingSettings",
            default_table: None,
            configured_prop: None,
            optional_table: true,
        },
        7 => KindSpec {
            table: "URLExternalData",
            default_table: None,
            configured_prop: None,
            optional_table: true,
        },
        8 => KindSpec {
            table: "InternalSettings",
            default_table: Some("DefaultInternalSettings"),
            configured_prop: None,
            optional_table: true,
        },
        _ => return None,
    })
}

fn storage_for(
    app: &Arc<Application>,
    kind: u64,
) -> Result<(Storage, KindSpec), UserSettingsError> {
    let Some(spec) = kind_spec(kind) else {
        return Err(UserSettingsError::NotImplemented(format!(
            "userSettings: storageKind={kind}"
        )));
    };
    if let Some(prop) = spec.configured_prop
        && names_a_storage(app, prop)
    {
        return Err(UserSettingsError::NotImplemented(format!(
            "userSettings: прикладное хранилище настроек ({prop})"
        )));
    }
    if spec.optional_table && app.store().storage().table_by_name(spec.table).is_none() {
        return Err(UserSettingsError::NotImplemented(format!(
            "userSettings: таблица {} отсутствует в базе",
            spec.table
        )));
    }
    Ok((
        Storage {
            app: Arc::clone(app),
            table: spec.table,
            ty: TypeIdx(0),
        },
        spec,
    ))
}

fn exception_text(exc: &bsl_vm::Exception) -> String {
    match exc {
        bsl_vm::Exception::Catchable(info) => info.brief(),
        bsl_vm::Exception::Fatal(f) => f.text.clone(),
    }
}

fn classify_call_error(ex: &mut Execution, err: CallError) -> UserSettingsError {
    let exc = ex.call_error(err);
    let text = exception_text(&exc);
    if text.contains("Не реализовано в реплике") || text.contains("Not implemented in the replica")
    {
        UserSettingsError::NotImplemented(text)
    } else if matches!(exc, bsl_vm::Exception::Fatal(_)) {
        UserSettingsError::Internal(text)
    } else {
        UserSettingsError::BadRequest(text)
    }
}

pub fn can_save_user_data(app: &Application, ex: &mut Execution) -> bool {
    let Some(user) = crate::session::call_ctx(ex).map(|c| c.sess.user().clone()) else {
        return false;
    };
    if user.no_users {
        return true;
    }
    let Some(r) = md_model::parts::Right::from_name("SaveUserData") else {
        return false;
    };
    app.has_right(&user, crate::RightTarget::Configuration, crate::Right(r))
}

fn has_admin_right(app: &Application, ex: &mut Execution) -> bool {
    let Some(user) = crate::session::call_ctx(ex).map(|c| c.sess.user().clone()) else {
        return false;
    };
    if user.no_users {
        return true;
    }
    let Some(r) = md_model::parts::Right::from_name("Administration") else {
        return false;
    };
    app.has_right(&user, crate::RightTarget::Configuration, crate::Right(r))
}

fn extract_uuid(v: Option<&FieldValue>) -> Option<Uuid16> {
    match v {
        Some(FieldValue::Uuid(u)) => Some(*u),
        Some(FieldValue::Binary(b)) if b.len() == 16 => b
            .as_slice()
            .try_into()
            .ok()
            .map(|bytes| RefId(bytes).to_uuid()),
        _ => None,
    }
}

struct DefaultRow {
    version: Uuid16,
    blob: Option<Vec<u8>>,
}

fn read_default_row(
    app: &Arc<Application>,
    ex: &mut Execution,
    table_name: &str,
    folded_object: &str,
) -> Result<Option<DefaultRow>, UserSettingsError> {
    let storage = app.store().storage();
    let Some(id) = storage.table_by_name(table_name) else {
        return Ok(None);
    };
    let table = storage.table(id).clone();
    if !table.separators.is_empty() && app.options().area().is_none() {
        return Err(UserSettingsError::NotImplemented(format!(
            "userSettings: {table_name} в базе с разделением данных"
        )));
    }
    let at = |name: &str| {
        table
            .field_by_name(name)
            .map(|f| usize::from(f.0))
            .ok_or_else(|| UserSettingsError::Internal(format!("{table_name} lacks column {name}")))
    };
    let (obj_at, ver_at, data_at) = (at("ObjectKey")?, at("Version")?, at("SettingsData")?);
    let call_txn = CallTxn::of_call(ex);
    let mut view =
        read_view(ex, call_txn.as_deref(), app).map_err(|e| classify_call_error(ex, e))?;
    let ceiling = ex.options().memory_limit.unwrap_or(u64::MAX);
    let remaining = ceiling.saturating_sub(ex.retained_workspace_bytes());
    let memory = view
        .read_memory(remaining)
        .map_err(|e| classify_call_error(ex, store_call_error(ex, e)))?;
    let txn = view.txn();
    for item in txn
        .scan_fields(id, &super::key_fields(&table), None)
        .map_err(|e| classify_call_error(ex, store_call_error(ex, e)))?
    {
        ex.charge(1)
            .map_err(|e| UserSettingsError::Internal(exception_text(&e)))?;
        let (h, row) = item.map_err(|e| classify_call_error(ex, store_call_error(ex, e)))?;
        budget::admit(ex, &memory, budget::stored_row(&row))
            .map_err(|e| classify_call_error(ex, CallError::Exc(e)))?;
        let key = key_of(&row, obj_at).map_err(|e| classify_call_error(ex, e.into()))?;
        if fold_name(&key) == folded_object {
            let row = txn
                .get(id, h)
                .map_err(|e| classify_call_error(ex, store_call_error(ex, e)))?;
            budget::admit(ex, &memory, budget::stored_row(&row))
                .map_err(|e| classify_call_error(ex, CallError::Exc(e)))?;
            let version = extract_uuid(row.get(ver_at)).unwrap_or(Uuid16::NIL);
            let data = match row.get(data_at) {
                Some(FieldValue::Storage(b) | FieldValue::Binary(b)) if !b.is_empty() => {
                    Some(b.clone())
                }
                _ => None,
            };
            return Ok(Some(DefaultRow {
                version,
                blob: data,
            }));
        }
    }
    Ok(None)
}

fn brace_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

fn encode_setting(
    ex: &mut Execution,
    value: &UserSettingValue,
) -> Result<(String, Vec<Vec<u8>>), UserSettingsError> {
    match value {
        UserSettingValue::Bsl(v) => settings_text(ex, v).map_err(|e| classify_call_error(ex, e)),
        UserSettingValue::SearchHistory(items) => {
            let mut out = format!("{{\"#\",{CLSID_SEARCH_HISTORY},\r\n{{0,{}", items.len());
            if !items.is_empty() {
                out.push_str(",\r\n");
                for (idx, item) in items.iter().enumerate() {
                    if idx > 0 {
                        out.push_str(",\r\n");
                    }
                    let (val_text, parts) =
                        settings_text(ex, &item.value).map_err(|e| classify_call_error(ex, e))?;
                    if !parts.is_empty() {
                        return Err(UserSettingsError::NotImplemented(
                            "dl:SearchHistory со значением, имеющим двоичные части".to_owned(),
                        ));
                    }
                    out.push('{');
                    out.push_str(&brace_quote(&item.path));
                    out.push(',');
                    out.push_str(&item.comp.to_string());
                    out.push_str(",\r\n");
                    out.push_str(&val_text);
                    out.push(',');
                    out.push_str(&brace_quote(&item.pres));
                    out.push('}');
                }
                out.push_str("\r\n");
            }
            out.push_str("}\r\n}");
            Ok((out, Vec::new()))
        }
        UserSettingValue::ClientInterface(text) => Ok((text.clone(), Vec::new())),
        UserSettingValue::HelpSettings { ih, sh } => {
            let mut body = vec![brace::Node::int(0)];
            for list in [ih, sh] {
                let mut w = bsl_stdlib::serial::codec::InternalWriter::storage();
                let node = w
                    .write_value(ex, list)
                    .map_err(|e| classify_call_error(ex, CallError::Exc(e)))?;
                let inner = match node.as_list() {
                    Some([tag, _, body]) if tag.as_str() == Some("#") => Some(body.clone()),
                    _ => None,
                }
                .ok_or_else(|| {
                    UserSettingsError::NotImplemented(
                        "us:HelpSettings: список не СписокЗначений".to_owned(),
                    )
                })?;
                body.push(inner);
            }
            let root = brace::Node::list(vec![
                brace::Node::str("#"),
                brace::Node::atom(CLSID_HELP_SETTINGS),
                brace::Node::list(body),
            ]);
            Ok((brace::to_text_with(&root, brace::Newline::CrLf), Vec::new()))
        }
        UserSettingValue::ClientSettings {
            flags,
            debug_server_http,
            main_style,
        } => {
            let style = match main_style.as_deref() {
                None => vec![brace::Node::int(0)],
                Some(text) => composite_id_nodes(text).ok_or_else(|| {
                    UserSettingsError::NotImplemented(format!(
                        "us:ClientSettings: mainStyle {text:?}"
                    ))
                })?,
            };
            let root = brace::Node::list(vec![
                brace::Node::str("#"),
                brace::Node::atom(CLSID_CLIENT_SETTINGS),
                brace::Node::list(vec![
                    brace::Node::int(2),
                    brace::Node::atom(flags.to_string()),
                    brace::Node::str(debug_server_http),
                    brace::Node::list(style),
                ]),
            ]);
            Ok((brace::to_text_with(&root, brace::Newline::CrLf), Vec::new()))
        }
        UserSettingValue::GlobalSearchHistory(items) => {
            let mut body = vec![
                brace::Node::int(0),
                brace::Node::atom(items.len().to_string()),
            ];
            body.extend(
                items
                    .iter()
                    .map(|s| brace::Node::list(vec![brace::Node::str(s)])),
            );
            let root = brace::Node::list(vec![
                brace::Node::str("#"),
                brace::Node::atom(CLSID_GLOBAL_SEARCH_HISTORY),
                brace::Node::list(body),
            ]);
            Ok((brace::to_text_with(&root, brace::Newline::CrLf), Vec::new()))
        }
        UserSettingValue::WindowSettings(entries) => {
            let mut out = format!("{{\"#\",{CLSID_WINDOW_SETTINGS},\r\n{{3,{}", entries.len());
            for (k, v) in entries {
                let normalized = v.replace("\r\n", "\n").replace('\n', "\r\n");
                out.push(',');
                out.push_str(&brace_quote(k));
                out.push(',');
                out.push_str(&brace_quote(&normalized));
            }
            out.push_str("}\r\n}");
            Ok((out, Vec::new()))
        }
    }
}

fn decode_setting(
    ex: &mut Execution,
    blob: &[u8],
) -> Result<Option<UserSettingValue>, UserSettingsError> {
    if blob.is_empty() {
        return Ok(None);
    }
    let c = v8cont::Container::open(blob).map_err(|_| {
        UserSettingsError::NotImplemented("userSettings: неизвестный формат контейнера".to_owned())
    })?;
    let Some(entry) = c.entries().iter().find(|e| e.name == "$Stream$") else {
        return Err(UserSettingsError::NotImplemented(
            "userSettings: контейнер без $Stream$".to_owned(),
        ));
    };
    let raw = c.read_data(entry).map_err(|_| {
        UserSettingsError::NotImplemented("userSettings: чтение $Stream$".to_owned())
    })?;
    let text = std::str::from_utf8(&raw).map_err(|_| {
        UserSettingsError::NotImplemented("userSettings: $Stream$ не UTF-8".to_owned())
    })?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let clean = structure_breaks(text.trim_end_matches('\0'), "\r\n", "\n");
    if clean.starts_with(&format!("{{\"#\",{CLSID_SEARCH_HISTORY},")) {
        return decode_search_history(ex, &clean).map(Some);
    }
    if clean.starts_with(&format!("{{\"#\",{TYPE_CLIENT_INTERFACE},")) {
        return Ok(Some(UserSettingValue::ClientInterface(structure_breaks(
            &clean, "\n", "\r\n",
        ))));
    }
    if clean.starts_with(&format!("{{\"#\",{CLSID_WINDOW_SETTINGS},")) {
        return decode_window_settings(&clean).map(Some);
    }
    if clean.starts_with(&format!("{{\"#\",{CLSID_HELP_SETTINGS},")) {
        return decode_help_settings(ex, &clean).map(Some);
    }
    if clean.starts_with(&format!("{{\"#\",{CLSID_CLIENT_SETTINGS},")) {
        return decode_client_settings(&clean).map(Some);
    }
    if clean.starts_with(&format!("{{\"#\",{CLSID_GLOBAL_SEARCH_HISTORY},")) {
        return decode_global_search_history(&clean).map(Some);
    }
    let val = decode(ex, blob).map_err(|e| classify_call_error(ex, e))?;
    if matches!(val, Value::Undefined) {
        Ok(None)
    } else {
        Ok(Some(UserSettingValue::Bsl(val)))
    }
}

fn decode_search_history(
    ex: &mut Execution,
    text: &str,
) -> Result<UserSettingValue, UserSettingsError> {
    let bad = |why: &str| {
        UserSettingsError::NotImplemented(format!("userSettings: dl:SearchHistory ({why})"))
    };
    let root = brace::parse(text).map_err(|_| bad("brace parse"))?;
    let [tag, clsid, body] = root.as_list().ok_or_else(|| bad("not a list"))? else {
        return Err(bad("root arity"));
    };
    if tag.as_str() != Some("#") || clsid.text() != Some(CLSID_SEARCH_HISTORY) {
        return Err(bad("clsid"));
    }
    let body = body.as_list().ok_or_else(|| bad("body not a list"))?;
    if body.first().and_then(|n| n.as_atom()) != Some("0") {
        return Err(bad("version"));
    }
    let count = body
        .get(1)
        .and_then(|n| n.as_u32())
        .ok_or_else(|| bad("count"))? as usize;
    let raw_items = body
        .get(2..)
        .filter(|s| s.len() == count)
        .ok_or_else(|| bad("item count"))?;
    let mut items = Vec::with_capacity(count);
    for entry in raw_items {
        let [path, comp, val_node, pres] = entry.as_list().ok_or_else(|| bad("item arity"))? else {
            return Err(bad("item fields"));
        };
        let path = path.as_str().ok_or_else(|| bad("path"))?.to_owned();
        let comp = comp
            .as_atom()
            .and_then(|a| a.parse::<i64>().ok())
            .ok_or_else(|| bad("comp"))?;
        let pres = pres.as_str().ok_or_else(|| bad("pres"))?.to_owned();
        let val_text = brace::to_text_with(val_node, brace::Newline::Lf);
        let units: Vec<u16> = val_text.encode_utf16().collect();
        let value = bsl_stdlib::serial::internal::value_from_internal(ex, &units)
            .map_err(|_| bad("item value"))?;
        items.push(SearchHistoryItem {
            path,
            comp,
            value,
            pres,
        });
    }
    Ok(UserSettingValue::SearchHistory(items))
}

fn decode_help_settings(
    ex: &mut Execution,
    text: &str,
) -> Result<UserSettingValue, UserSettingsError> {
    let bad = |why: &str| {
        UserSettingsError::NotImplemented(format!("userSettings: us:HelpSettings ({why})"))
    };
    let root = brace::parse(text).map_err(|_| bad("brace parse"))?;
    let [tag, clsid, body] = root.as_list().ok_or_else(|| bad("not a list"))? else {
        return Err(bad("root arity"));
    };
    if tag.as_str() != Some("#") || clsid.text() != Some(CLSID_HELP_SETTINGS) {
        return Err(bad("clsid"));
    }
    let body = body.as_list().ok_or_else(|| bad("body not a list"))?;
    let empty = bsl_stdlib::new_value_list(Vec::new());
    let mut w = bsl_stdlib::serial::codec::InternalWriter::storage();
    let probe = w
        .write_value(ex, &empty)
        .map_err(|_| bad("СписокЗначений"))?;
    let list_type = probe
        .as_list()
        .and_then(|l| l.get(1).cloned())
        .ok_or_else(|| bad("СписокЗначений"))?;
    let mut lists = Vec::with_capacity(2);
    for at in [1, 2] {
        let inner = body
            .get(at)
            .filter(|n| n.is_list())
            .ok_or_else(|| bad("list"))?;
        let whole = brace::Node::list(vec![
            brace::Node::str("#"),
            list_type.clone(),
            inner.clone(),
        ]);
        let units: Vec<u16> = brace::to_text_with(&whole, brace::Newline::Lf)
            .encode_utf16()
            .collect();
        lists.push(
            bsl_stdlib::serial::internal::value_from_internal(ex, &units)
                .map_err(|_| bad("list value"))?,
        );
    }
    let sh = lists.pop().ok_or_else(|| bad("sh"))?;
    let ih = lists.pop().ok_or_else(|| bad("ih"))?;
    Ok(UserSettingValue::HelpSettings { ih, sh })
}

fn composite_id_nodes(text: &str) -> Option<Vec<brace::Node>> {
    let (id, uuid) = match text.split_once(':') {
        Some((id, uuid)) => (id, Some(uuid)),
        None => (text, None),
    };
    let id: i64 = id.trim().parse().ok()?;
    let mut nodes = vec![brace::Node::atom(id.to_string())];
    if let Some(uuid) = uuid {
        let uuid = uuid.trim().to_ascii_lowercase();
        let ok = uuid.len() == 36
            && uuid.char_indices().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == '-'
                } else {
                    c.is_ascii_hexdigit()
                }
            });
        if !ok {
            return None;
        }
        nodes.push(brace::Node::atom(uuid));
    }
    Some(nodes)
}

fn decode_client_settings(text: &str) -> Result<UserSettingValue, UserSettingsError> {
    let bad = |why: &str| {
        UserSettingsError::NotImplemented(format!("userSettings: us:ClientSettings ({why})"))
    };
    let root = brace::parse(text).map_err(|_| bad("brace parse"))?;
    let [tag, clsid, body] = root.as_list().ok_or_else(|| bad("not a list"))? else {
        return Err(bad("root arity"));
    };
    if tag.as_str() != Some("#") || clsid.text() != Some(CLSID_CLIENT_SETTINGS) {
        return Err(bad("clsid"));
    }
    let body = body.as_list().ok_or_else(|| bad("body not a list"))?;
    let ver = body
        .first()
        .and_then(|n| n.as_atom())
        .and_then(|a| a.parse::<i64>().ok())
        .ok_or_else(|| bad("version"))?;
    let flags = body
        .get(1)
        .and_then(|n| n.as_u32())
        .ok_or_else(|| bad("flags"))?;
    let debug_server_http = if ver >= 1 {
        body.get(2)
            .and_then(|n| n.as_str())
            .ok_or_else(|| bad("debugServerHTTP"))?
            .to_owned()
    } else {
        String::new()
    };
    let main_style = if ver >= 2 {
        let parts = body
            .get(3)
            .and_then(|n| n.as_list())
            .ok_or_else(|| bad("mainStyle"))?;
        match parts {
            [id] if id.as_atom() == Some("0") => None,
            [id] => Some(id.as_atom().ok_or_else(|| bad("mainStyle id"))?.to_owned()),
            [id, uuid, ..] => Some(format!(
                "{}:{}",
                id.as_atom().ok_or_else(|| bad("mainStyle id"))?,
                uuid.text().ok_or_else(|| bad("mainStyle uuid"))?
            )),
            [] => return Err(bad("mainStyle")),
        }
    } else {
        None
    };
    Ok(UserSettingValue::ClientSettings {
        flags,
        debug_server_http,
        main_style,
    })
}

fn decode_global_search_history(text: &str) -> Result<UserSettingValue, UserSettingsError> {
    let bad = |why: &str| {
        UserSettingsError::NotImplemented(format!("userSettings: app:GlobalSearchHistory ({why})"))
    };
    let root = brace::parse(text).map_err(|_| bad("brace parse"))?;
    let [tag, clsid, body] = root.as_list().ok_or_else(|| bad("not a list"))? else {
        return Err(bad("root arity"));
    };
    if tag.as_str() != Some("#") || clsid.text() != Some(CLSID_GLOBAL_SEARCH_HISTORY) {
        return Err(bad("clsid"));
    }
    let body = body.as_list().ok_or_else(|| bad("body not a list"))?;
    let count = body
        .get(1)
        .and_then(|n| n.as_u32())
        .ok_or_else(|| bad("count"))? as usize;
    let raw = body.get(2..2 + count).ok_or_else(|| bad("item count"))?;
    let mut items = Vec::with_capacity(count);
    for item in raw {
        let s = item
            .as_list()
            .and_then(|l| l.first())
            .and_then(|n| n.as_str())
            .ok_or_else(|| bad("item"))?;
        items.push(s.to_owned());
    }
    Ok(UserSettingValue::GlobalSearchHistory(items))
}

fn decode_window_settings(text: &str) -> Result<UserSettingValue, UserSettingsError> {
    let bad = |why: &str| {
        UserSettingsError::NotImplemented(format!("userSettings: us:WindowSettings ({why})"))
    };
    let root = brace::parse(text).map_err(|_| bad("brace parse"))?;
    let [tag, clsid, body] = root.as_list().ok_or_else(|| bad("not a list"))? else {
        return Err(bad("root arity"));
    };
    if tag.as_str() != Some("#") || clsid.text() != Some(CLSID_WINDOW_SETTINGS) {
        return Err(bad("clsid"));
    }
    let body = body.as_list().ok_or_else(|| bad("body not a list"))?;
    if body.first().and_then(|n| n.as_atom()) != Some("3") {
        return Err(bad("version"));
    }
    let count = body
        .get(1)
        .and_then(|n| n.as_u32())
        .ok_or_else(|| bad("count"))? as usize;
    let raw_pairs = body
        .get(2..)
        .filter(|s| s.len() == count * 2)
        .ok_or_else(|| bad("pair count"))?;
    let mut entries = Vec::with_capacity(count);
    for [key_node, val_node] in raw_pairs.as_chunks::<2>().0 {
        let k = key_node.as_str().ok_or_else(|| bad("viewKey"))?.to_owned();
        let v = val_node
            .as_str()
            .ok_or_else(|| bad("viewElement"))?
            .replace("\r\n", "\n");
        entries.push((k, v));
    }
    Ok(UserSettingValue::WindowSettings(entries))
}

fn is_form_settings_key(object_key: &str) -> bool {
    let folded = fold_name(object_key);
    folded.ends_with("/настройкиформы") || folded.ends_with("/formsettings")
}

fn bump_all_forms_version(
    app: &Arc<Application>,
    ex: &mut Execution,
    user: Option<&str>,
) -> Result<(), UserSettingsError> {
    if app
        .store()
        .storage()
        .table_by_name("InternalSettings")
        .is_none()
    {
        return Ok(());
    }
    let storage = Storage {
        app: Arc::clone(app),
        table: "InternalSettings",
        ty: TypeIdx(0),
    };
    let (key, target_user) = match user {
        Some(u) => ("Common/AllFormsSettingsVersion", u),
        None => ("Common/AllFormsDefaultSettingsVersion", ""),
    };
    let (text, parts) =
        settings_text(ex, &Value::Undefined).map_err(|e| classify_call_error(ex, e))?;
    let local = now(ex).map_err(|e| classify_call_error(ex, e))?;
    let blob = container::build(&text, &parts, local).map_err(|why| {
        UserSettingsError::Internal(format!("all forms version container: {why}"))
    })?;
    let changed = universal_now(ex).map_err(|e| classify_call_error(ex, e))?;
    let fresh = Fresh {
        object: key,
        settings: "",
        user: target_user,
        presentation: "",
        data: Some(blob),
        changed,
    };
    storage
        .put(ex, "Сохранить", &fresh)
        .map_err(|e| classify_call_error(ex, e))?;
    Ok(())
}

pub fn user_settings_version(
    app: &Arc<Application>,
    ex: &mut Execution,
    storage_kind: u64,
    object_key: &str,
    settings_key: &str,
    user_id: Option<String>,
) -> Result<Uuid16, UserSettingsError> {
    let (storage, spec) = storage_for(app, storage_kind)?;
    storage
        .admit_own_read(ex)
        .map_err(|e| classify_call_error(ex, e))?;
    let user = storage
        .own_user(ex, "Загрузить", user_id, Access::Read)
        .map_err(|e| classify_call_error(ex, e))?;
    let folded = fold_name(object_key);
    if let Some(rec) = storage
        .find(ex, "Загрузить", &folded, settings_key, &user)
        .map_err(|e| classify_call_error(ex, e))?
    {
        return Ok(rec.version.unwrap_or(Uuid16::NIL));
    }
    if settings_key.is_empty()
        && let Some(def_table) = spec.default_table
        && let Some(DefaultRow {
            version: def_ver,
            blob: Some(_),
        }) = read_default_row(app, ex, def_table, &folded)?
    {
        return Ok(def_ver);
    }
    Ok(Uuid16::NIL)
}

pub fn user_settings_load(
    app: &Arc<Application>,
    ex: &mut Execution,
    storage_kind: u64,
    object_key: &str,
    settings_key: &str,
    user_id: Option<String>,
) -> Result<UserSettingLoad, UserSettingsError> {
    let (storage, spec) = storage_for(app, storage_kind)?;
    storage
        .admit_own_read(ex)
        .map_err(|e| classify_call_error(ex, e))?;
    let user = storage
        .own_user(ex, "Загрузить", user_id, Access::Read)
        .map_err(|e| classify_call_error(ex, e))?;
    let folded = fold_name(object_key);
    let rec = storage
        .find(ex, "Загрузить", &folded, settings_key, &user)
        .map_err(|e| classify_call_error(ex, e))?;
    let (version, value) = match rec {
        Some(r) => {
            let ver = r.version.unwrap_or(Uuid16::NIL);
            let val = match r.data.as_deref() {
                Some(blob) => decode_setting(ex, blob)?,
                None => None,
            };
            (ver, val)
        }
        None => (Uuid16::NIL, None),
    };
    if value.is_some() {
        return Ok(UserSettingLoad { version, value });
    }
    if settings_key.is_empty()
        && let Some(def_table) = spec.default_table
        && let Some(DefaultRow {
            version: def_ver,
            blob: Some(blob),
        }) = read_default_row(app, ex, def_table, &folded)?
        && let Some(val) = decode_setting(ex, &blob)?
    {
        let out_ver = if version == Uuid16::NIL {
            def_ver
        } else {
            version
        };
        return Ok(UserSettingLoad {
            version: out_ver,
            value: Some(val),
        });
    }
    Ok(UserSettingLoad {
        version,
        value: None,
    })
}

pub fn user_settings_load_default(
    app: &Arc<Application>,
    ex: &mut Execution,
    object_key: &str,
) -> Result<Option<UserSettingValue>, UserSettingsError> {
    let (storage, _) = storage_for(app, 0)?;
    storage
        .admit_own_read(ex)
        .map_err(|e| classify_call_error(ex, e))?;
    let folded = fold_name(object_key);
    let Some(DefaultRow {
        blob: Some(blob), ..
    }) = read_default_row(app, ex, "DefaultSystemSettings", &folded)?
    else {
        return Ok(None);
    };
    decode_setting(ex, &blob)
}

#[allow(
    clippy::too_many_arguments,
    reason = "the keys and the value of one record"
)]
pub fn user_settings_save(
    app: &Arc<Application>,
    ex: &mut Execution,
    storage_kind: u64,
    object_key: &str,
    settings_key: &str,
    user_id: Option<String>,
    value: &UserSettingValue,
    reads: ReadsSetting<'_>,
) -> Result<Uuid16, UserSettingsError> {
    const MEMBER: &str = "Сохранить";
    let (storage, _) = storage_for(app, storage_kind)?;
    storage
        .admit_own_write(ex, MEMBER)
        .map_err(|e| classify_call_error(ex, e))?;
    if object_key.chars().count() > OBJECT_KEY_LEN {
        return Err(classify_call_error(
            ex,
            too_long(object_key, key_too_long).into(),
        ));
    }
    let user = storage
        .own_user(ex, MEMBER, user_id, Access::Save)
        .map_err(|e| classify_call_error(ex, e))?;
    let (text, parts) = encode_setting(ex, value)?;
    let local = now(ex).map_err(|e| classify_call_error(ex, e))?;
    let blob = container::build(&text, &parts, local)
        .map_err(|why| UserSettingsError::Internal(format!("settings container: {why}")))?;
    let folded = fold_name(object_key);
    let stored = storage
        .find(ex, MEMBER, &folded, settings_key, &user)
        .map_err(|e| classify_call_error(ex, e))?;
    if let Some(blob) = stored.as_ref().and_then(|r| r.data.as_deref()) {
        let read = match decode_setting(ex, blob) {
            Ok(Some(old)) => reads(ex, &old),
            Ok(None) => Ok(()),
            Err(e) => Err(e.to_string()),
        };
        read.map_err(|why| {
            UserSettingsError::Unread(format!(
                "настройка {object_key:?} {settings_key:?} не сохранена: прежняя не прочитана ({why}), сохранение удалило \
бы её"
            ))
        })?;
    }
    let presentation = stored.map(|r| r.presentation).unwrap_or_default();
    let changed = universal_now(ex).map_err(|e| classify_call_error(ex, e))?;
    let fresh = Fresh {
        object: object_key,
        settings: settings_key,
        user: &user,
        presentation: &presentation,
        data: Some(blob),
        changed,
    };
    let version = put_in(&storage.app, storage.table, ex, MEMBER, &fresh)
        .map_err(|e| classify_call_error(ex, e))?;
    if storage_kind == 0 && is_form_settings_key(object_key) {
        bump_all_forms_version(app, ex, Some(&user))?;
    }
    Ok(version)
}

pub fn user_settings_save_array(
    app: &Arc<Application>,
    ex: &mut Execution,
    items: &[UserSettingSaveItem],
    reads: ReadsSetting<'_>,
) -> Result<(), UserSettingsError> {
    if !can_save_user_data(app, ex) {
        return Ok(());
    }
    let mut kind: u64 = 0;
    let mut unread = Vec::new();
    for item in items {
        if let Some(k) = item.storage_kind {
            kind = k;
        }
        let saved = user_settings_save(
            app,
            ex,
            kind,
            &item.object_key,
            &item.settings_key,
            item.user.clone(),
            &item.value,
            reads,
        );
        match saved {
            Err(UserSettingsError::Unread(why)) => unread.push(why),
            other => drop(other?),
        }
    }
    if !unread.is_empty() {
        return Err(UserSettingsError::Unread(unread.join("; ")));
    }
    Ok(())
}

pub fn user_settings_delete(
    app: &Arc<Application>,
    ex: &mut Execution,
    storage_kind: u64,
    object_key: Option<&str>,
    settings_key: Option<&str>,
    user_id: Option<String>,
) -> Result<(), UserSettingsError> {
    const MEMBER: &str = "Удалить";
    let (storage, _) = storage_for(app, storage_kind)?;
    storage
        .admit_own_write(ex, MEMBER)
        .map_err(|e| classify_call_error(ex, e))?;
    if !can_save_user_data(app, ex) {
        return Err(classify_call_error(
            ex,
            crate::rights::access_violation().into(),
        ));
    }
    let session_user = crate::session::call_ctx(ex)
        .map(|c| c.sess.user().clone())
        .ok_or_else(|| {
            classify_call_error(
                ex,
                HostError::not_implemented("P6", "application write security provider").into(),
            )
        })?;
    let target_user: Option<String> = match user_id {
        None if session_user.no_users => None,
        None => {
            if !has_admin_right(app, ex) {
                return Err(classify_call_error(
                    ex,
                    crate::rights::access_violation().into(),
                ));
            }
            None
        }
        Some(given) if session_user.no_users => Some(given),
        Some(given) => {
            if fold_name(&given) == fold_name(&session_user.name) {
                Some(session_user.name.clone())
            } else if has_admin_right(app, ex) {
                Some(given)
            } else {
                return Err(classify_call_error(
                    ex,
                    crate::rights::access_violation().into(),
                ));
            }
        }
    };
    let (id, table) = storage
        .table(MEMBER)
        .map_err(|e| classify_call_error(ex, e))?;
    let cols = Columns::of(&table).map_err(|e| classify_call_error(ex, e.into()))?;
    let folded_object = object_key.map(fold_name);
    let matches = |k: &Keys| {
        target_user.as_ref().is_none_or(|u| *u == k.user)
            && folded_object.as_ref().is_none_or(|o| *o == k.object)
            && settings_key.is_none_or(|s| s == k.settings)
    };
    if cols.hashed.is_none() {
        let existing = storage
            .records(ex, MEMBER, true, matches)
            .map_err(|e| classify_call_error(ex, e))?;
        if existing.is_empty() {
            return Ok(());
        }
        return Err(UserSettingsError::NotImplemented(
            "userSettings delete: таблица настроек старого формата".to_owned(),
        ));
    }
    storage
        .change(ex, id, &cols, matches, Put::Insert(None))
        .map_err(|e| classify_call_error(ex, e))?;
    if storage_kind == 0 && object_key.is_some_and(is_form_settings_key) {
        bump_all_forms_version(app, ex, target_user.as_deref())?;
    }
    Ok(())
}
