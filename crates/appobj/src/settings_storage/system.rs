use super::error_processing::stream_text;
use super::{
    Columns, Fresh, Keys, Mark, OBJECT_KEY_LEN, Put, Rule, change_rows, container, mark_of, now,
    put_in, table_in, universal_now,
};
use crate::Application;
use bsl_vm::Execution;
use ibschema::fields::FieldValue;
use ibschema::values::RefId;

type FoundRecord = (String, Option<Vec<u8>>);

pub type SettingsFile = (String, Vec<u8>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemSettingsRecord {
    pub version: String,
    pub text: Option<String>,
}

pub fn system_settings_record(
    app: &Application,
    object: &str,
    settings: &str,
    user: &str,
) -> Result<Option<SystemSettingsRecord>, String> {
    Ok(
        find_record(app, object, settings, user)?.map(|(version, data)| SystemSettingsRecord {
            version,
            text: data.as_deref().and_then(stream_text),
        }),
    )
}

fn system_settings_blob(
    app: &Application,
    object: &str,
    settings: &str,
    user: &str,
) -> Result<Option<Vec<u8>>, String> {
    Ok(find_record(app, object, settings, user)?.and_then(|(_, data)| data))
}

type FoundRecordIn = (String, Option<Vec<u8>>, String);

fn find_record(
    app: &Application,
    object: &str,
    settings: &str,
    user: &str,
) -> Result<Option<FoundRecord>, String> {
    Ok(
        find_record_in(app, "SystemSettings", object, settings, user)?
            .map(|(version, data, _)| (version, data)),
    )
}

fn find_record_in(
    app: &Application,
    table_name: &str,
    object: &str,
    settings: &str,
    user: &str,
) -> Result<Option<FoundRecordIn>, String> {
    let storage = app.store().storage();
    let Some(id) = storage.table_by_name(table_name) else {
        return Ok(None);
    };
    let table = storage.table(id).clone();
    let unscoped = !table.separators.is_empty() && app.options().area().is_none();
    let at = |name: &str| {
        table
            .field_by_name(name)
            .map(|f| usize::from(f.0))
            .ok_or_else(|| format!("the system settings lack the column {name}"))
    };
    let (user_at, object_at, settings_at, version_at, data_at) = (
        at("UserId")?,
        at("ObjectKey")?,
        at("SettingsKey")?,
        at("Version")?,
        at("SettingsData")?,
    );
    let presentation_at = at("SettingsPresentation").ok();
    let key = |row: &[FieldValue], at: usize| match row.get(at) {
        Some(FieldValue::String(s)) => s.clone(),
        _ => String::new(),
    };
    let rule = Rule::of(app, &Columns::of(&table).map_err(|e| format!("{e:?}"))?);
    let txn = app.store().read().map_err(|e| format!("{e:?}"))?;
    let (mut found, mut unmarked) = (None, None);
    for item in txn
        .scan_fields(id, &super::key_fields(&table), None)
        .map_err(|e| format!("{e:?}"))?
    {
        let (h, row) = item.map_err(|e| format!("{e:?}"))?;
        if !rule.text(&key(&row, user_at), user)
            || !rule.text(&key(&row, settings_at), settings)
            || !rule.object(&key(&row, object_at), object)
        {
            continue;
        }
        if unscoped {
            return Err("a record of the system settings of a separated base".to_string());
        }
        match mark_of(app, &table, &row) {
            Mark::Used => {
                found = Some(h);
                break;
            }
            Mark::Unmarked => unmarked = unmarked.or(Some(h)),
            Mark::Foreign => {}
        }
    }
    if let Some(h) = found.or(unmarked) {
        let row = txn.get(id, h).map_err(|e| format!("{e:?}"))?;
        let version = match row.get(version_at) {
            Some(FieldValue::Uuid(u)) => u.to_string(),
            Some(FieldValue::Binary(b)) if b.len() == 16 => RefId(
                b.as_slice()
                    .try_into()
                    .map_err(|_| "the version of a record".to_string())?,
            )
            .to_uuid()
            .to_string(),
            _ => return Err("the version of a record of the system settings".to_string()),
        };
        let data = match row.get(data_at) {
            Some(FieldValue::Storage(b) | FieldValue::Binary(b)) => Some(b.to_vec()),
            _ => None,
        };
        let presentation = presentation_at.map(|p| key(&row, p)).unwrap_or_default();
        return Ok(Some((version, data, presentation)));
    }
    Ok(None)
}

pub fn system_settings_files(
    app: &Application,
    object: &str,
    settings: &str,
    user: &str,
) -> Result<Option<Vec<SettingsFile>>, String> {
    let Some(blob) = system_settings_blob(app, object, settings, user)? else {
        return Ok(None);
    };
    container_files(&blob).map(Some)
}

fn container_files(blob: &[u8]) -> Result<Vec<SettingsFile>, String> {
    let c =
        v8cont::Container::open(blob).map_err(|e| format!("the container of a record: {e:?}"))?;
    let mut files = Vec::new();
    for e in c.entries() {
        let mut data = c
            .read_data(e)
            .map_err(|e| format!("a file of the container of a record: {e:?}"))?;
        if e.name == "$Stream$" {
            if data.starts_with(b"\xef\xbb\xbf") {
                data.drain(..3);
            }
            while data.last() == Some(&0) {
                data.pop();
            }
        }
        files.push((e.name.clone(), data));
    }
    Ok(files)
}

pub fn settings_files_in(
    app: &Application,
    table_name: &str,
    object: &str,
    settings: &str,
    user: &str,
) -> Result<Option<Vec<SettingsFile>>, String> {
    let Some((_, Some(blob), _)) = find_record_in(app, table_name, object, settings, user)? else {
        return Ok(None);
    };
    container_files(&blob).map(Some)
}

#[allow(
    clippy::too_many_arguments,
    reason = "the keys and the value of one record"
)]
pub fn save_settings_parts_in(
    app: &Application,
    ex: &mut Execution,
    table_name: &str,
    object: &str,
    settings: &str,
    user: &str,
    presentation: Option<&str>,
    text: &str,
    parts: &[Vec<u8>],
) -> Result<String, String> {
    if app.options().read_only_scope.is_some() {
        return Err("the application is read-only".to_string());
    }
    if object.chars().count() > OBJECT_KEY_LEN {
        return Err("the object key of the settings is too long".to_string());
    }
    let now = now(ex).map_err(|e| format!("{e:?}"))?;
    let changed = universal_now(ex).map_err(|e| format!("{e:?}"))?;
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let blob = container::build(body, parts, now)?;
    let fresh = Fresh {
        object,
        settings,
        user,
        presentation,
        data: Some(blob),
        changed,
    };
    let version = put_in(app, table_name, ex, "Сохранить", &fresh).map_err(|e| format!("{e:?}"))?;
    Ok(version.to_string())
}

pub fn save_system_settings_text(
    app: &Application,
    ex: &mut Execution,
    object: &str,
    settings: &str,
    user: &str,
    text: &str,
) -> Result<String, String> {
    save_system_settings_parts(app, ex, object, settings, user, text, &[])
}

pub fn save_system_settings_parts(
    app: &Application,
    ex: &mut Execution,
    object: &str,
    settings: &str,
    user: &str,
    text: &str,
    parts: &[Vec<u8>],
) -> Result<String, String> {
    if app.options().read_only_scope.is_some() {
        return Err("the application is read-only".to_string());
    }
    if object.chars().count() > OBJECT_KEY_LEN {
        return Err("the object key of the system settings is too long".to_string());
    }
    let now = now(ex).map_err(|e| format!("{e:?}"))?;
    let changed = universal_now(ex).map_err(|e| format!("{e:?}"))?;
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let blob = container::build(body, parts, now)?;
    let fresh = Fresh {
        object,
        settings,
        user,
        presentation: Some(""),
        data: Some(blob),
        changed,
    };
    let version =
        put_in(app, "SystemSettings", ex, "Сохранить", &fresh).map_err(|e| format!("{e:?}"))?;
    Ok(version.to_string())
}

pub fn delete_system_settings_record(
    app: &Application,
    ex: &mut Execution,
    object: &str,
    settings: &str,
    user: &str,
) -> Result<(), String> {
    if app.options().read_only_scope.is_some() {
        return Err("the application is read-only".to_string());
    }
    let (id, table) = table_in(app, "SystemSettings", "Удалить").map_err(|e| format!("{e:?}"))?;
    let cols = Columns::of(&table).map_err(|e| format!("{e:?}"))?;
    let rule = Rule::of(app, &cols);
    change_rows(
        app,
        ex,
        id,
        |r| {
            Keys::of(r, &cols).map(|k| {
                rule.text(&k.user, user)
                    && rule.object(&k.object, object)
                    && rule.text(&k.settings, settings)
            })
        },
        Put::Insert(None),
    )
    .map_err(|e| format!("{e:?}"))?;
    Ok(())
}
