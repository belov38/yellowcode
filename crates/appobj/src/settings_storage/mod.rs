use crate::Application;
use crate::meta::{arg_value, member_name};
use crate::read::{admit_data_read, internal, read_view, store_call_error};
use crate::read_budget as budget;
use crate::settings_desc::{Fields, as_description, new_description};
use crate::txn::CallTxn;
use bsl_prim::fold_name;
use bsl_prim::{Collation, Str};
use bsl_vm::{
    Arg, BslDate, CallError, CallResult, Execution, HostError, HostObject, MemberId, Registry,
    TypeId, Value,
};
use ibschema::Numeric;
use ibschema::fields::{FieldValue, encode};
use ibschema::storage::{FieldId, TableId, TableInfo};
use ibschema::store::StoreResult;
use ibschema::values::{RefId, Uuid16};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

mod container;
mod defaults;
mod error_processing;
pub use error_processing::{ErrorProcessingRecord, error_processing_records};
mod http;
pub use http::{
    ReadsSetting, SearchHistoryItem, UserSettingLoad, UserSettingSaveItem, UserSettingValue,
    UserSettingsError, can_save_user_data, user_settings_delete, user_settings_load,
    user_settings_load_default, user_settings_save, user_settings_save_array,
    user_settings_version,
};
mod select;
mod system;
pub use system::{
    SystemSettingsRecord, delete_system_settings_record, save_settings_parts_in,
    save_system_settings_parts, save_system_settings_text, settings_files_in,
    system_settings_files, system_settings_record,
};

struct Global {
    ru: &'static str,
    table: &'static str,
    configured: Option<&'static str>,
    standard: Option<(&'static str, &'static str)>,
}

const STORAGES: [Global; 6] = [
    Global {
        ru: "ХранилищеОбщихНастроек",
        table: "CommonSettings",
        configured: Some("CommonSettingsStorage"),
        standard: Some((
            "ПолучитьСтандартноеХранилищеОбщихНастроек",
            "GetStandardCommonSettingsStorage",
        )),
    },
    Global {
        ru: "ХранилищеСистемныхНастроек",
        table: "SystemSettings",
        configured: None,
        standard: None,
    },
    Global {
        ru: "ХранилищеВариантовОтчетов",
        table: "RepVarSettings",
        configured: Some("ReportsVariantsStorage"),
        standard: Some((
            "ПолучитьСтандартноеХранилищеВариантовОтчетов",
            "GetStandardReportsVariantsStorage",
        )),
    },
    Global {
        ru: "ХранилищеПользовательскихНастроекОтчетов",
        table: "RepSettings",
        configured: Some("ReportsUserSettingsStorage"),
        standard: Some((
            "ПолучитьСтандартноеХранилищеПользовательскихНастроекОтчетов",
            "GetStandardReportsUserSettingsStorage",
        )),
    },
    Global {
        ru: "ХранилищеНастроекДанныхФорм",
        table: "FrmDtSettings",
        configured: Some("FormDataSettingsStorage"),
        standard: Some((
            "ПолучитьСтандартноеХранилищеНастроекДанныхФорм",
            "GetStandardFormDataSettingsStorage",
        )),
    },
    Global {
        ru: "ХранилищеПользовательскихНастроекДинамическихСписков",
        table: "DynListSettings",
        configured: Some("DynamicListsUserSettingsStorage"),
        standard: Some((
            "ПолучитьСтандартноеХранилищеПользовательскихНастроекДинамическихСписков",
            "GetStandardDynamicListsUserSettingsStorage",
        )),
    },
];

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let catalog = catalog();
    let Some(ty) = catalog.find_type("СтандартноеХранилищеНастроекМенеджер")
    else {
        return;
    };
    for g in &STORAGES {
        let table = g.table;
        if let Some((ru, en)) = g.standard
            && catalog.find_global_method(ru).is_some()
        {
            let app = app.clone();
            reg.global_fn(ru, en, Arc::new(move |_, _| Ok(standard(&app, table, ty))));
        }
        let Some(prop) = catalog.find_global_property(g.ru) else {
            continue;
        };
        let named = g.configured.filter(|p| names_a_storage(app, p));
        let app = app.clone();
        match named {
            None => reg.global_prop(
                g.ru,
                &prop.name_en,
                Arc::new(move |_| Ok(standard(&app, table, ty))),
            ),
            Some(p) => {
                let Some(name) = crate::settings_cfg::named_by(&app, p) else {
                    continue;
                };
                reg.global_prop(
                    g.ru,
                    &prop.name_en,
                    Arc::new(move |_| {
                        crate::settings_cfg::manager(&app, &name)
                            .ok_or_else(|| refusal_global(&name).into())
                    }),
                );
            }
        }
    }
}

fn standard(app: &Arc<Application>, table: &'static str, ty: TypeIdx) -> Value {
    Value::Object(Rc::new(Storage {
        app: app.clone(),
        table,
        ty,
    }))
}

fn refusal_global(name: &str) -> HostError {
    HostError::not_implemented("ХранилищеНастроекМенеджер", name)
}

fn names_a_storage(app: &Application, prop: &str) -> bool {
    use md_model::Value as Mv;
    let named = |value: &Mv| match value {
        Mv::Ref(r) => r.id.is_some_and(|id| id != Uuid16::NIL) || !r.name.is_empty(),
        Mv::Text(t) => !t.is_empty(),
        _ => true,
    };
    let props = &app.model().config.props;
    props.iter().any(|p| p.name == prop && named(&p.value))
}

fn refusal(member: &str) -> HostError {
    HostError::not_implemented("СтандартноеХранилищеНастроекМенеджер", member)
}

const OBJECT_KEY_LEN: usize = 256;

const UNDECODED: &str = "Загрузить: запись в хранилище";

struct Storage {
    app: Arc<Application>,
    table: &'static str,
    ty: TypeIdx,
}

fn text_arg(
    ex: &mut Execution,
    args: &[Arg],
    at: usize,
    member: &str,
    what: &str,
) -> CallResult<Option<String>> {
    match arg_value(ex, args, at)? {
        Value::Undefined => Ok(None),
        Value::String(s) => Ok(Some(s.to_string_lossy())),
        v if observed_kind(&v) => text_of(ex, v).map(Some),
        _ => Err(refusal(&format!("{member}: {what}")).into()),
    }
}

pub(super) fn observed_kind(v: &Value) -> bool {
    matches!(
        v,
        Value::Number(_) | Value::Date(_) | Value::Bool(_) | Value::Null | Value::Type(_)
    ) || crate::values::refs::as_ref(v).is_some()
}

pub(crate) fn text_of(ex: &mut Execution, v: Value) -> CallResult<String> {
    match ex.call_global("Строка", &mut [Arg::Val(v)])? {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Err(internal("Строка").into()),
    }
}

fn key_arg(
    ex: &mut Execution,
    args: &[Arg],
    at: usize,
    member: &str,
    what: &str,
) -> CallResult<Option<String>> {
    text_arg(ex, args, at, member, what)
}

fn key_of(row: &[FieldValue], at: usize) -> Result<String, HostError> {
    match row.get(at) {
        Some(FieldValue::String(s)) => Ok(s.clone()),
        Some(FieldValue::Null) => Ok(String::new()),
        _ => Err(internal(
            "the settings table holds a key that is not a string",
        )),
    }
}

pub(super) fn key_fields(table: &TableInfo) -> Vec<FieldId> {
    ["UserId", "ObjectKey", "SettingsKey"]
        .iter()
        .filter_map(|name| table.field_by_name(name))
        .chain(table.separators.iter().filter_map(|s| s.use_field))
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mark {
    Used,
    Unmarked,
    Foreign,
}

pub(super) fn mark_of(app: &Application, table: &TableInfo, row: &[FieldValue]) -> Mark {
    let used = |at: FieldId| matches!(row.get(usize::from(at.0)), Some(FieldValue::Bool(true)));
    if (table.separators.iter())
        .filter_map(|s| s.use_field)
        .all(used)
    {
        Mark::Used
    } else if app.options().separator_params_fixed {
        Mark::Unmarked
    } else {
        Mark::Foreign
    }
}

pub(super) fn marks(table: &TableInfo) -> impl Iterator<Item = (usize, FieldValue)> {
    (table.separators.iter())
        .filter_map(|s| s.use_field)
        .map(|f| (usize::from(f.0), FieldValue::Bool(true)))
}

fn key_hash(key: &str) -> u32 {
    let mut crc = u32::MAX;
    for byte in key.encode_utf16().flat_map(u16::to_le_bytes) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

struct Columns {
    user: usize,
    object: usize,
    settings: usize,
    version: usize,
    presentation: usize,
    data: usize,
    hashed: Option<Hashed>,
}

#[derive(Clone, Copy)]
struct Hashed {
    changed: usize,
    user_hash: usize,
    settings_hash: usize,
}

impl Columns {
    fn of(table: &TableInfo) -> Result<Self, HostError> {
        let opt = |name: &str| table.field_by_name(name).map(|f| usize::from(f.0));
        let at =
            |name: &str| opt(name).ok_or_else(|| internal("the settings table lacks a column"));
        let hashed = match (opt("ChangeDate"), opt("UserIdHash"), opt("SettingsKeyHash")) {
            (Some(changed), Some(user_hash), Some(settings_hash)) => Some(Hashed {
                changed,
                user_hash,
                settings_hash,
            }),
            (None, None, None) => None,
            _ => return Err(internal("the settings table lacks a column")),
        };
        Ok(Self {
            user: at("UserId")?,
            object: at("ObjectKey")?,
            settings: at("SettingsKey")?,
            version: at("Version")?,
            presentation: at("SettingsPresentation")?,
            data: at("SettingsData")?,
            hashed,
        })
    }

    fn changed(&self, row: &[FieldValue]) -> Option<FieldValue> {
        self.hashed.and_then(|h| row.get(h.changed).cloned())
    }
}

fn fitting(table: &TableInfo, at: usize, cands: Vec<FieldValue>) -> Result<FieldValue, HostError> {
    let fid = u16::try_from(at)
        .map(FieldId)
        .map_err(|_| internal("a column of the settings table"))?;
    cands
        .into_iter()
        .find(|c| encode(table, fid, c).is_ok())
        .ok_or_else(|| internal("the settings table does not take a value of the record"))
}

pub(super) struct Rule {
    icu: bsl_prim::IcuCollation,
    old: bool,
}

impl Rule {
    fn of(app: &Application, cols: &Columns) -> Self {
        Self {
            icu: bsl_prim::IcuCollation::new(&app.options().locale),
            old: cols.hashed.is_none(),
        }
    }

    fn order(&self, a: &str, b: &str) -> std::cmp::Ordering {
        let key = |s: &str| {
            let units: Vec<u16> = s.encode_utf16().collect();
            self.icu.try_sort_key_for_sorting(&units).ok()
        };
        match (key(a), key(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => fold_name(a).cmp(&fold_name(b)),
        }
    }

    pub(super) fn object(&self, a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        let (a, b) = (a.trim_end_matches(' '), b.trim_end_matches(' '));
        let usual = |s: &str| {
            s.chars()
                .all(|c| (' '..='~').contains(&c) || ('\u{400}'..='\u{45f}').contains(&c))
        };
        if usual(a) && usual(b) {
            return fold_name(a) == fold_name(b);
        }
        self.order(a, b).is_eq()
    }

    pub(super) fn text(&self, a: &str, b: &str) -> bool {
        a == b || self.old && self.object(a, b)
    }

    fn identity(&self, k: &Keys) -> [Vec<u8>; 3] {
        let object = |s: &str| {
            let s = s.trim_end_matches(' ');
            let units: Vec<u16> = s.encode_utf16().collect();
            (self.icu.try_sort_key_for_sorting(&units)).unwrap_or_else(|_| fold_name(s).into())
        };
        let text = |s: &str| if self.old { object(s) } else { s.into() };
        [object(&k.object), text(&k.settings), text(&k.user)]
    }

    fn records(&self, a: &Record, b: &Record) -> std::cmp::Ordering {
        let text = |x: &str, y: &str| {
            if self.old {
                self.order(x, y)
            } else {
                key_hash(x).cmp(&key_hash(y))
            }
        };
        text(&a.keys.user, &b.keys.user)
            .then_with(|| self.order(&a.keys.object, &b.keys.object))
            .then_with(|| text(&a.keys.settings, &b.keys.settings))
    }
}

struct Keys {
    object: String,
    settings: String,
    user: String,
}

impl Keys {
    fn of(row: &[FieldValue], cols: &Columns) -> Result<Self, HostError> {
        Ok(Self {
            object: key_of(row, cols.object)?,
            settings: key_of(row, cols.settings)?,
            user: key_of(row, cols.user)?,
        })
    }
}

fn breaks(text: &str, quoted: bool, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut inside = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if inside == quoted && rest.starts_with(from) {
            out.push_str(to);
            rest = rest.get(from.len()..).unwrap_or_default();
            continue;
        }
        if c == '"' {
            inside = !inside;
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    out
}

pub(super) fn to_stream(text: &str) -> String {
    breaks(text, true, "\n", "\r\n")
}

fn of_stream(text: &str) -> String {
    text.trim_end_matches('\0').replace("\r\n", "\n")
}

fn storage_error(key: &str, detail: Option<(&str, &str)>) -> HostError {
    use crate::errors::render;
    use platform_catalog::messages::Lang;
    let text = |lang, line: Option<&str>| {
        let head = render(key, &[], lang);
        match line {
            Some(l) => format!("{head}\n{l}"),
            None => head,
        }
    };
    let mut e = HostError::text(
        &text(Lang::Ru, detail.map(|d| d.0)),
        &text(Lang::En, detail.map(|d| d.1)),
    );
    e.categories = Some(bsl_vm::CategorySet::default());
    e
}

fn key_too_long(key: &str, lang: platform_catalog::messages::Lang) -> String {
    let param = match lang {
        platform_catalog::messages::Lang::Ru => "КлючОбъекта",
        platform_catalog::messages::Lang::En => "ObjectKey",
    };
    let limit = OBJECT_KEY_LEN.to_string();
    crate::errors::render(
        crate::errors::keys::SETTINGS_KEY_TOO_LONG,
        &[param, &limit, key],
        lang,
    )
}

fn settings_text(ex: &mut Execution, value: &Value) -> CallResult<(String, Vec<Vec<u8>>)> {
    use bsl_stdlib::serial::codec::InternalWriter;
    let mut w = InternalWriter::storage();
    let node = w.write_value(ex, value)?;
    if w.unstorable() {
        return Err(storage_error(crate::errors::keys::SETTINGS_BAD_FORMAT, None).into());
    }
    ex.reserve(w.estimate().saturating_mul(2))?;
    if w.into_streams().is_empty() {
        return Ok((brace::to_text_with(&node, brace::Newline::CrLf), Vec::new()));
    }
    drop(node);
    let mut w = InternalWriter::new();
    let mut node = w.write_value(ex, value)?;
    ex.reserve(w.estimate().saturating_mul(2))?;
    let mut parts = Vec::new();
    container::split_parts(&mut node, &mut parts)
        .map_err(|why| internal(&format!("the binary parts of the settings: {why}")))?;
    Ok((brace::to_text_with(&node, brace::Newline::CrLf), parts))
}

fn decode(ex: &mut Execution, blob: &[u8]) -> CallResult<Value> {
    let undecoded = || -> CallError { refusal(UNDECODED).into() };
    let c = v8cont::Container::open(blob).map_err(|_| undecoded())?;
    let entry = c
        .entries()
        .iter()
        .find(|e| e.name == "$Stream$")
        .ok_or_else(undecoded)?;
    let data = c.read_data(entry).map_err(|_| undecoded())?;
    let text = std::str::from_utf8(&data).map_err(|_| undecoded())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut text = of_stream(text);
    if text.contains("{#file:") {
        ex.reserve((blob.len() as u64).saturating_mul(4))?;
        let mut node = brace::parse(&text).map_err(|_| undecoded())?;
        let file = |name: &str| {
            let e = c.entries().iter().find(|e| e.name == name)?;
            c.read_data(e).ok()
        };
        container::join_parts(&mut node, &file).map_err(|()| undecoded())?;
        text = brace::to_text_with(&node, brace::Newline::Lf);
    } else if c.entries().len() != 1 {
        return Err(undecoded());
    }
    if brace::parse(&text).is_err()
        && let Some(open) = open_lists(&text)
    {
        text.push_str(&"}".repeat(open));
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    bsl_stdlib::serial::internal::value_from_internal(ex, &units).map_err(|_| undecoded())
}

fn open_lists(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (in_string, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
            }
            (true, '"') => in_string = false,
            (true, _) => {}
            (false, '"') => in_string = true,
            (false, '{') => depth += 1,
            (false, '}') => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    (depth > 0 && !in_string).then_some(depth)
}

struct Record {
    keys: Keys,
    object: String,
    version: Option<Uuid16>,
    presentation: String,
    data: Option<Vec<u8>>,
    changed: Option<FieldValue>,
}

impl Record {
    fn of(row: &[FieldValue], cols: &Columns) -> Result<Self, HostError> {
        let version = match row.get(cols.version) {
            Some(FieldValue::Uuid(u)) => Some(*u),
            Some(FieldValue::Binary(b)) if b.len() == 16 => b
                .as_slice()
                .try_into()
                .ok()
                .map(|bytes| RefId(bytes).to_uuid()),
            _ => None,
        };
        let presentation = match row.get(cols.presentation) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => String::new(),
        };
        let data = match row.get(cols.data) {
            Some(FieldValue::Storage(b) | FieldValue::Binary(b)) => Some(b.clone()),
            _ => None,
        };
        Ok(Self {
            keys: Keys::of(row, cols)?,
            object: key_of(row, cols.object)?,
            version,
            presentation,
            data,
            changed: cols.changed(row),
        })
    }

    fn value(&self, ex: &mut Execution) -> CallResult<Value> {
        match &self.data {
            Some(b) => decode(ex, b),
            None => Ok(Value::Undefined),
        }
    }
}

fn user_arg(
    ex: &mut Execution,
    args: &[Arg],
    at: usize,
    member: &str,
) -> CallResult<Option<String>> {
    text_arg(ex, args, at, member, "имя пользователя")
}

fn presentation_too_long(text: &str, lang: platform_catalog::messages::Lang) -> String {
    let param = match lang {
        platform_catalog::messages::Lang::Ru => "ОписаниеНастроек",
        platform_catalog::messages::Lang::En => "SettingsDescription",
    };
    let limit = OBJECT_KEY_LEN.to_string();
    crate::errors::render(
        crate::errors::keys::SETTINGS_KEY_TOO_LONG,
        &[param, &limit, text],
        lang,
    )
}

fn too_long(text: &str, render: fn(&str, platform_catalog::messages::Lang) -> String) -> HostError {
    use platform_catalog::messages::Lang;
    let (ru, en) = (render(text, Lang::Ru), render(text, Lang::En));
    storage_error(crate::errors::keys::SETTINGS_BAD_KEY, Some((&ru, &en)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Read,
    Save,
    Write,
}

fn administers_data(
    ex: &Execution,
    app: &crate::Application,
    user: &crate::SessionUser,
) -> CallResult<bool> {
    let right = md_model::parts::Right::from_name("DataAdministration")
        .ok_or_else(|| internal("the right DataAdministration"))?;
    Ok(ex.effective_flags().privileged
        || app.has_right(user, crate::RightTarget::Configuration, crate::Right(right)))
}

impl Storage {
    fn table(&self, member: &str) -> CallResult<(TableId, TableInfo)> {
        table_in(&self.app, self.table, member)
    }

    fn admit_read(&self, ex: &mut Execution) -> CallResult<()> {
        admit_data_read(ex)?;
        if !crate::session::call_ctx(ex).is_some_and(|c| c.sess.user().no_users) {
            return Err(
                HostError::not_implemented("P6", "application read security provider").into(),
            );
        }
        Ok(())
    }

    fn own_user(
        &self,
        ex: &mut Execution,
        _member: &str,
        given: Option<String>,
        access: Access,
    ) -> CallResult<String> {
        let Some(user) = crate::session::call_ctx(ex).map(|c| c.sess.user().clone()) else {
            return Err(match access {
                Access::Read => {
                    HostError::not_implemented("P6", "application read security provider")
                }
                Access::Save | Access::Write => {
                    HostError::not_implemented("P6", "application write security provider")
                }
            }
            .into());
        };
        if user.no_users {
            return Ok(given.unwrap_or_default());
        }
        let right = |name: &str| -> CallResult<bool> {
            let r = md_model::parts::Right::from_name(name)
                .ok_or_else(|| internal(&format!("the right {name}")))?;
            Ok(self
                .app
                .has_right(&user, crate::RightTarget::Configuration, crate::Right(r)))
        };
        let privileged = ex.effective_flags().privileged;
        if access != Access::Read && !privileged && !right("SaveUserData")? {
            return Err(crate::rights::access_violation().into());
        }
        match given {
            Some(other) if other != user.name => {
                if privileged || right("DataAdministration")? {
                    Ok(other)
                } else {
                    Err(crate::rights::access_violation().into())
                }
            }
            _ => Ok(user.name.clone()),
        }
    }

    fn rule(&self, member: &str) -> CallResult<Rule> {
        Ok(Rule::of(&self.app, &Columns::of(&self.table(member)?.1)?))
    }

    fn records(
        &self,
        ex: &mut Execution,
        member: &str,
        first: bool,
        keep: impl Fn(&Keys) -> bool,
    ) -> CallResult<Vec<Record>> {
        records_in(&self.app, self.table, ex, member, first, keep)
    }

    fn find(
        &self,
        ex: &mut Execution,
        member: &str,
        object: &str,
        settings: &str,
        user: &str,
    ) -> CallResult<Option<Record>> {
        let rule = self.rule(member)?;
        let found = self.records(ex, member, true, |k| {
            rule.text(&k.user, user)
                && rule.object(&k.object, object)
                && rule.text(&k.settings, settings)
        })?;
        Ok(found.into_iter().next())
    }

    fn load(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "Загрузить";
        self.admit_own_read(ex)?;
        let object = key_arg(ex, args, 0, MEMBER, "ключ объекта")?.unwrap_or_default();
        let settings = key_arg(ex, args, 1, MEMBER, "ключ настроек")?.unwrap_or_default();
        let description = match arg_value(ex, args, 2)? {
            Value::Undefined => None,
            v if as_description(&v).is_some() => Some(v),
            _ => return Err(refusal("Загрузить: описание настроек").into()),
        };
        let named = user_arg(ex, args, 3, MEMBER)?;
        let user = self.own_user(ex, MEMBER, named, Access::Read)?;
        self.table(MEMBER)?;
        let Some(record) = self.find(ex, MEMBER, &object, &settings, &user)? else {
            return Ok(Value::Undefined);
        };
        let value = record.value(ex)?;
        if let Some(d) = description.as_ref().and_then(as_description) {
            d.set_fields(Fields {
                object_key: arg_value(ex, args, 0)?,
                settings_key: given(ex, args, 1)?,
                presentation: Str::from(record.presentation.as_str()),
                user: Str::from(user.as_str()),
            });
        }
        Ok(value)
    }

    fn get_description(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "ПолучитьОписание";
        self.admit_own_read(ex)?;
        let object = key_arg(ex, args, 0, MEMBER, "ключ объекта")?;
        let settings = key_arg(ex, args, 1, MEMBER, "ключ настроек")?.unwrap_or_default();
        let named = user_arg(ex, args, 2, MEMBER)?;
        let user = self.own_user(ex, MEMBER, named, Access::Read)?;
        self.table(MEMBER)?;
        let Some(object) = object else {
            return Ok(Value::Undefined);
        };
        let Some(record) = self.find(ex, MEMBER, &object, &settings, &user)? else {
            return Ok(Value::Undefined);
        };
        new_description(Fields {
            object_key: arg_value(ex, args, 0)?,
            settings_key: given(ex, args, 1)?,
            presentation: Str::from(record.presentation.as_str()),
            user: Str::from(user.as_str()),
        })
        .ok_or_else(|| refusal("ПолучитьОписание: ОписаниеНастроек").into())
    }

    fn save(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "Сохранить";
        self.admit_own_write(ex, MEMBER)?;
        let object = key_arg(ex, args, 0, MEMBER, "ключ объекта")?.unwrap_or_default();
        if object.chars().count() > OBJECT_KEY_LEN {
            return Err(too_long(&object, key_too_long).into());
        }
        let settings = key_arg(ex, args, 1, MEMBER, "ключ настроек")?.unwrap_or_default();
        let value = arg_value(ex, args, 2)?;
        let presentation = match arg_value(ex, args, 3)? {
            Value::Undefined | Value::String(_) => None,
            v => match as_description(&v) {
                Some(d) => Some(d.fields().presentation.to_string_lossy()),
                None => return Err(refusal("Сохранить: описание настроек").into()),
            },
        };
        if let Some(p) = &presentation
            && p.chars().count() > OBJECT_KEY_LEN
        {
            return Err(too_long(p, presentation_too_long).into());
        }
        let named = user_arg(ex, args, 4, MEMBER)?;
        let user = self.own_user(ex, MEMBER, named, Access::Save)?;
        let (text, parts) = settings_text(ex, &value)?;
        let now = now(ex)?;
        let container = container::build(&text, &parts, now)
            .map_err(|why| internal(&format!("the container of the settings: {why}")))?;
        let fresh = Fresh {
            object: &object,
            settings: &settings,
            user: &user,
            presentation: presentation.as_deref(),
            data: Some(container),
            changed: universal_now(ex)?,
        };
        self.put(ex, MEMBER, &fresh)?;
        Ok(Value::Undefined)
    }

    fn set_description(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "УстановитьОписание";
        self.admit_own_write(ex, MEMBER)?;
        let description = arg_value(ex, args, 2)?;
        let Some(d) = as_description(&description) else {
            return Err(value_mismatch(3).into());
        };
        let presentation = d.fields().presentation.to_string_lossy();
        let Some(object) = key_arg(ex, args, 0, MEMBER, "ключ объекта")? else {
            return Err(refusal("УстановитьОписание: ключ объекта Неопределено").into());
        };
        if object.chars().count() > OBJECT_KEY_LEN {
            return Err(too_long(&object, key_too_long).into());
        }
        if presentation.chars().count() > OBJECT_KEY_LEN {
            return Err(too_long(&presentation, presentation_too_long).into());
        }
        let settings = match key_arg(ex, args, 1, MEMBER, "ключ настроек")? {
            Some(s) if !s.is_empty() => s,
            _ => crate::history::random_v4().to_string(),
        };
        let named = user_arg(ex, args, 3, MEMBER)?;
        let user = self.own_user(ex, MEMBER, named, Access::Write)?;
        let fresh = Fresh {
            object: &object,
            settings: &settings,
            user: &user,
            presentation: Some(&presentation),
            data: None,
            changed: universal_now(ex)?,
        };
        self.put(ex, MEMBER, &fresh)?;
        Ok(Value::from(settings.as_str()))
    }

    fn put(&self, ex: &mut Execution, member: &str, fresh: &Fresh<'_>) -> CallResult<Value> {
        put_in(&self.app, self.table, ex, member, fresh)?;
        Ok(Value::Undefined)
    }

    fn delete(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "Удалить";
        self.admit_own_write(ex, MEMBER)?;
        let object = key_arg(ex, args, 0, MEMBER, "ключ объекта")?;
        let settings = key_arg(ex, args, 1, MEMBER, "ключ настроек")?;
        let named = user_arg(ex, args, 2, MEMBER)?;
        let sess_user = crate::session::call_ctx(ex).map(|c| c.sess.user().clone());
        let user = match (named, sess_user.as_ref().filter(|u| !u.no_users)) {
            (None, Some(u)) => {
                let has = |name: &str| -> CallResult<bool> {
                    let r = md_model::parts::Right::from_name(name)
                        .ok_or_else(|| internal(&format!("the right {name}")))?;
                    Ok(self
                        .app
                        .has_right(u, crate::RightTarget::Configuration, crate::Right(r)))
                };
                if !ex.effective_flags().privileged
                    && (!has("SaveUserData")? || !has("DataAdministration")?)
                {
                    return Err(crate::rights::access_violation().into());
                }
                None
            }
            (None, None) => None,
            (Some(n), u_opt) => {
                let effective = match u_opt {
                    Some(u) if fold_name(&n) == fold_name(&u.name) => u.name.clone(),
                    _ => n,
                };
                Some(self.own_user(ex, MEMBER, Some(effective), Access::Write)?)
            }
        };
        let (id, table) = self.table(MEMBER)?;
        let cols = Columns::of(&table)?;
        let rule = Rule::of(&self.app, &cols);
        let matches = |k: &Keys| {
            user.as_ref().is_none_or(|u| rule.text(&k.user, u))
                && object.as_ref().is_none_or(|o| rule.object(&k.object, o))
                && settings.as_ref().is_none_or(|s| rule.text(&k.settings, s))
        };
        self.change(ex, id, &cols, matches, Put::Insert(None))?;
        Ok(Value::Undefined)
    }

    fn select(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "Выбрать";
        self.admit_own_read(ex)?;
        let rule = self.rule(MEMBER)?;
        let filter = match arg_value(ex, args, 0)? {
            Value::Undefined => select::Filter::default(),
            v => {
                let mut text = |v: Value| {
                    if observed_kind(&v) {
                        text_of(ex, v)
                    } else {
                        Err(refusal(&format!("{MEMBER}: отбор значением другого вида")).into())
                    }
                };
                select::Filter::of(&v, &mut text)?
                    .map_err(|why| refusal(&format!("{MEMBER}: {why}")))?
            }
        };
        let mut found = self.records(ex, MEMBER, false, |k| filter.takes(k, &rule))?;
        found.sort_by(|a, b| rule.records(a, b));
        let mut rows = Vec::with_capacity(found.len());
        for r in found {
            let changed = date_value(r.changed.as_ref());
            rows.push(select::Row {
                object: Value::from(r.object.as_str()),
                settings: Value::from(r.keys.settings.as_str()),
                value: select::Stored::new(r.data),
                user: Value::from(r.keys.user.as_str()),
                presentation: Value::from(r.presentation.as_str()),
                changed,
            });
        }
        let user = crate::session::call_ctx(ex).map(|c| c.sess.user().clone());
        let asked = user.filter(|u| !u.no_users && filter.user() != Some(u.name.as_str()));
        let guard = asked.map(|u| (self.app.clone(), u));
        select::new_selection(select::SELECT_TYPE, rows, guard)
            .ok_or_else(|| refusal(MEMBER).into())
    }

    fn get_list(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "ПолучитьСписок";
        self.admit_own_read(ex)?;
        let rule = self.rule(MEMBER)?;
        let object = key_arg(ex, args, 0, MEMBER, "ключ объекта")?;
        let named = user_arg(ex, args, 1, MEMBER)?;
        let user = self.own_user(ex, MEMBER, named, Access::Read)?;
        let list = ex.construct_by_name("СписокЗначений", &mut [])?;
        let Some(object) = object else {
            return Ok(list);
        };
        let mut found = self.records(ex, MEMBER, false, |k| {
            rule.text(&k.user, &user) && rule.object(&k.object, &object)
        })?;
        found.sort_by(|a, b| rule.records(a, b));
        for r in found {
            let mut add = [
                Arg::Val(Value::from(r.keys.settings.as_str())),
                Arg::Val(Value::from(r.presentation.as_str())),
            ];
            ex.call_method(&list, "Добавить", &mut add, false)?;
        }
        Ok(list)
    }

    fn admit_own_read(&self, ex: &mut Execution) -> CallResult<()> {
        if crate::session::call_ctx(ex).is_none() {
            return Err(
                HostError::not_implemented("P6", "application read security provider").into(),
            );
        }
        Ok(())
    }

    fn admit_own_write(&self, ex: &mut Execution, member: &str) -> CallResult<()> {
        if self.app.options().read_only_scope.is_some() {
            return Err(refusal(&format!("{member}: приложение только для чтения")).into());
        }
        if crate::session::call_ctx(ex).is_none() {
            return Err(
                HostError::not_implemented("P6", "application write security provider").into(),
            );
        }
        Ok(())
    }

    fn admit_write(&self, ex: &mut Execution, member: &str) -> CallResult<()> {
        if self.app.options().read_only_scope.is_some() {
            return Err(refusal(&format!("{member}: приложение только для чтения")).into());
        }
        if !crate::session::call_ctx(ex).is_some_and(|c| c.sess.user().no_users) {
            return Err(
                HostError::not_implemented("P6", "application write security provider").into(),
            );
        }
        Ok(())
    }

    fn change(
        &self,
        ex: &mut Execution,
        id: TableId,
        cols: &Columns,
        doomed: impl Fn(&Keys) -> bool,
        put: Put<'_>,
    ) -> CallResult<()> {
        self.change_rows(ex, id, |r| Keys::of(r, cols).map(|k| doomed(&k)), put)
    }

    fn change_rows(
        &self,
        ex: &mut Execution,
        id: TableId,
        doomed: impl Fn(&[FieldValue]) -> Result<bool, HostError>,
        put: Put<'_>,
    ) -> CallResult<()> {
        change_rows(&self.app, ex, id, doomed, put)
    }

    fn unmodeled(&self, m: MemberId) -> CallError {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => refusal(ru).into(),
            None => internal("unknown member of a settings storage").into(),
        }
    }
}

pub(super) enum Put<'a> {
    Insert(Option<Vec<FieldValue>>),
    InPlace(&'a [(usize, FieldValue)]),
}

pub(super) struct Fresh<'a> {
    pub(super) object: &'a str,
    pub(super) settings: &'a str,
    pub(super) user: &'a str,
    pub(super) presentation: Option<&'a str>,
    pub(super) data: Option<Vec<u8>>,
    pub(super) changed: BslDate,
}

pub(super) fn table_in(
    app: &Application,
    table_name: &str,
    member: &str,
) -> CallResult<(TableId, TableInfo)> {
    let storage = app.store().storage();
    let id = storage
        .table_by_name(table_name)
        .ok_or_else(|| internal("the base has no table of the settings storage"))?;
    let table = storage.table(id);
    if !table.separators.is_empty() && app.options().area().is_none() {
        return Err(refusal(&format!("{member}: Разделение данных")).into());
    }
    Ok((id, table.clone()))
}

fn records_in(
    app: &Application,
    table_name: &str,
    ex: &mut Execution,
    member: &str,
    first: bool,
    keep: impl Fn(&Keys) -> bool,
) -> CallResult<Vec<Record>> {
    let (id, table) = table_in(app, table_name, member)?;
    let cols = Columns::of(&table)?;
    let call_txn = CallTxn::of_call(ex);
    let mut view = read_view(ex, call_txn.as_deref(), app)?;
    let ceiling = ex.options().memory_limit.unwrap_or(u64::MAX);
    let remaining = ceiling.saturating_sub(ex.retained_workspace_bytes());
    let memory = view
        .read_memory(remaining)
        .map_err(|e| store_call_error(ex, e))?;
    let txn = view.txn();
    let mut found: Vec<(Keys, Mark, Record)> = Vec::new();
    for item in txn
        .scan_fields(id, &key_fields(&table), None)
        .map_err(|e| store_call_error(ex, e))?
    {
        ex.charge(1)?;
        let (h, row) = item.map_err(|e| store_call_error(ex, e))?;
        budget::admit(ex, &memory, budget::stored_row(&row))?;
        let mark = mark_of(app, &table, &row);
        if mark == Mark::Foreign {
            continue;
        }
        let keys = Keys::of(&row, &cols)?;
        if keep(&keys) {
            let row = txn.get(id, h).map_err(|e| store_call_error(ex, e))?;
            budget::admit(ex, &memory, budget::stored_row(&row))?;
            found.push((keys, mark, Record::of(&row, &cols)?));
            if first && mark == Mark::Used {
                break;
            }
        }
    }
    if found.iter().any(|(_, mark, _)| *mark == Mark::Unmarked) {
        let rule = Rule::of(app, &cols);
        let marked: std::collections::HashSet<_> = (found.iter())
            .filter(|(_, mark, _)| *mark == Mark::Used)
            .map(|(keys, _, _)| rule.identity(keys))
            .collect();
        found.retain(|(keys, mark, _)| {
            *mark == Mark::Used || !marked.contains(&rule.identity(keys))
        });
    }
    let mut found: Vec<Record> = (found.into_iter()).map(|(_, _, record)| record).collect();
    if first {
        found.truncate(1);
    }
    Ok(found)
}

pub(super) fn change_rows(
    app: &Application,
    ex: &mut Execution,
    id: TableId,
    doomed: impl Fn(&[FieldValue]) -> Result<bool, HostError>,
    put: Put<'_>,
) -> CallResult<()> {
    let txn = CallTxn::of_call(ex).ok_or_else(|| internal("a write of settings outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    txn.begin_unlogged();
    let table = app.store().storage().table(id);
    let keys = key_fields(table);
    let written = txn.with_write(app, |w| -> StoreResult<Result<(), HostError>> {
        let (mut handles, mut unmarked) = (Vec::new(), Vec::new());
        for item in w.scan_fields(id, &keys, None)? {
            let (h, stored) = item?;
            match doomed(&stored) {
                Ok(true) => match mark_of(app, table, &stored) {
                    Mark::Used => handles.push(h),
                    Mark::Unmarked => unmarked.push(h),
                    Mark::Foreign => {}
                },
                Ok(false) => {}
                Err(e) => return Ok(Err(e)),
            }
        }
        match put {
            Put::Insert(row) => {
                for h in handles.into_iter().chain(unmarked) {
                    w.delete(id, h)?;
                }
                if let Some(row) = &row {
                    w.insert(id, row)?;
                }
            }
            Put::InPlace(fields) => {
                if handles.is_empty() {
                    std::mem::swap(&mut handles, &mut unmarked);
                }
                for h in unmarked {
                    w.delete(id, h)?;
                }
                for h in handles {
                    let mut row = w.get(id, h)?;
                    for (at, value) in fields.iter().cloned().chain(marks(table)) {
                        if let Some(slot) = row.get_mut(at) {
                            *slot = value;
                        }
                    }
                    w.update(id, h, &row)?;
                }
            }
        }
        Ok(Ok(()))
    });
    txn.end_unlogged();
    let result = match written {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e.into()),
        Err(e) => Err(e.call_error(ex)),
    };
    match result {
        Ok(()) => crate::fo_version::commit(ex, app, &txn).map(|_| ()),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(app);
            Err(e)
        }
    }
}

pub(super) fn put_in(
    app: &Application,
    table_name: &str,
    ex: &mut Execution,
    member: &str,
    fresh: &Fresh<'_>,
) -> CallResult<Uuid16> {
    let changed = query_ir::convert::date_from_q(fresh.changed)
        .ok_or_else(|| internal("the date of the write of the settings"))?;
    let (id, table) = table_in(app, table_name, member)?;
    let cols = Columns::of(&table)?;
    let rule = Rule::of(app, &cols);
    let keys = |k: &Keys| {
        rule.text(&k.user, fresh.user)
            && rule.object(&k.object, fresh.object)
            && rule.text(&k.settings, fresh.settings)
    };
    let stored = records_in(app, table_name, ex, member, true, keys)?.pop();
    let in_place = rule.old && stored.is_some();
    let (user, object, settings) =
        stored
            .as_ref()
            .map_or((fresh.user, fresh.object, fresh.settings), |r| {
                let k = &r.keys;
                (k.user.as_str(), k.object.as_str(), k.settings.as_str())
            });
    let presentation = fresh
        .presentation
        .or(stored.as_ref().map(|r| r.presentation.as_str()));
    let content = fresh.data.as_ref();
    let content = content.or(stored.as_ref().and_then(|r| r.data.as_ref()));
    let mut row = crate::predefined::blank_row(app, &table, &[]);
    let version = crate::history::random_v4();
    let number = |n: u32| FieldValue::Number(Numeric::from_i64(i64::from(n)));
    let data = match content {
        Some(c) => vec![
            FieldValue::Storage(c.clone()),
            FieldValue::Binary(c.clone()),
        ],
        None => vec![FieldValue::Null],
    };
    let fields = [
        (cols.user, vec![FieldValue::String(user.to_string())]),
        (cols.object, vec![FieldValue::String(object.to_string())]),
        (
            cols.settings,
            vec![FieldValue::String(settings.to_string())],
        ),
        (
            cols.version,
            vec![
                FieldValue::Uuid(version),
                FieldValue::Binary(RefId::from_uuid(version).0.to_vec()),
            ],
        ),
        (
            cols.presentation,
            vec![FieldValue::String(
                presentation.unwrap_or_default().to_string(),
            )],
        ),
        (cols.data, data),
    ];
    let record = fields
        .into_iter()
        .map(|(at, cands)| Ok((at, fitting(&table, at, cands)?)))
        .collect::<Result<Vec<_>, HostError>>()?;
    if in_place {
        let own = |at: usize| {
            [cols.user, cols.object, cols.settings].contains(&at)
                || at == cols.presentation && fresh.presentation.is_none()
                || at == cols.data && fresh.data.is_none()
        };
        let record: Vec<_> = record.into_iter().filter(|(at, _)| !own(*at)).collect();
        change_rows(
            app,
            ex,
            id,
            |r| Keys::of(r, &cols).map(|k| keys(&k)),
            Put::InPlace(&record),
        )?;
        return Ok(version);
    }
    for (at, value) in record {
        if let Some(slot) = row.get_mut(at) {
            *slot = value;
        }
    }
    if let Some(hashed) = cols.hashed {
        let fields = [
            (hashed.changed, vec![FieldValue::Date(changed)]),
            (hashed.user_hash, vec![number(key_hash(fresh.user))]),
            (hashed.settings_hash, vec![number(key_hash(fresh.settings))]),
        ];
        for (at, cands) in fields {
            let value = fitting(&table, at, cands)?;
            if let Some(slot) = row.get_mut(at) {
                *slot = value;
            }
        }
    }
    for (at, value) in marks(&table) {
        if let Some(slot) = row.get_mut(at) {
            *slot = value;
        }
    }
    change_rows(
        app,
        ex,
        id,
        |r| Keys::of(r, &cols).map(|k| keys(&k)),
        Put::Insert(Some(row)),
    )?;
    Ok(version)
}

fn date_value(v: Option<&FieldValue>) -> Value {
    match v {
        Some(FieldValue::Date(d)) => Value::Date(query_ir::convert::date_to_q(d)),
        _ => Value::Date(BslDate::EMPTY),
    }
}

fn given(ex: &mut Execution, args: &[Arg], at: usize) -> CallResult<Value> {
    match args.get(at) {
        None | Some(Arg::Omitted) => Ok(Value::Undefined),
        Some(_) => arg_value(ex, args, at),
    }
}

fn value_mismatch(n: usize) -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: VALUE_MISMATCH,
        args: vec![n.to_string()],
        suffix: String::new(),
    });
    e
}

pub(super) fn universal_now(ex: &mut Execution) -> CallResult<BslDate> {
    match ex.call_global("ТекущаяУниверсальнаяДата", &mut [])? {
        Value::Date(d) => Ok(d),
        _ => Err(internal("ТекущаяУниверсальнаяДата").into()),
    }
}

pub(super) fn now(ex: &mut Execution) -> CallResult<BslDate> {
    match ex.call_global("ТекущаяДата", &mut [])? {
        Value::Date(d) => Ok(d),
        _ => Err(internal("ТекущаяДата").into()),
    }
}

impl HostObject for Storage {
    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        visit.work(1)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            HostObject::type_id(self),
        )))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(self.unmodeled(m))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(self.unmodeled(m))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((true, "Загрузить", _)) => self.load(ex, args),
            Some((true, "Сохранить", _)) => self.save(ex, args),
            Some((true, "Удалить", _)) => self.delete(ex, args),
            Some((true, "ПолучитьОписание", _)) => self.get_description(ex, args),
            Some((true, "УстановитьОписание", _)) => {
                self.set_description(ex, args)
            }
            Some((true, "Выбрать", _)) => self.select(ex, args),
            Some((true, "ПолучитьСписок", _)) => self.get_list(ex, args),
            Some((true, "СохранитьНастройкуПоУмолчанию", _)) => {
                self.save_default(ex, args)
            }
            Some((true, "ЗагрузитьНастройкуПоУмолчанию", _)) => {
                self.load_default(ex, args)
            }
            Some((true, "ВыбратьНастройкиПоУмолчанию", _)) => {
                self.select_defaults(ex, args)
            }
            Some((true, "УдалитьНастройкуПоУмолчанию", _)) => {
                self.delete_default(ex, args)
            }
            _ => Err(self.unmodeled(m)),
        }
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(0x7374_0000 | i32::from(self.ty.0))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let same = |o: &Storage| Arc::ptr_eq(&o.app, &self.app) && o.table == self.table;
        Some(other.as_any().downcast_ref::<Storage>().is_some_and(same))
    }
}
