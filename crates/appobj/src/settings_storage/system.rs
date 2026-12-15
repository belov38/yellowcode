use super::error_processing::stream_text;
use super::{
    Columns, Fresh, Keys, OBJECT_KEY_LEN, Put, change_rows, container, now, put_in, table_in,
    universal_now,
};
use crate::Application;
use bsl_prim::fold_name;
use bsl_vm::Execution;
use ibschema::fields::FieldValue;
use ibschema::values::RefId;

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
    let storage = app.store().storage();
    let Some(id) = storage.table_by_name("SystemSettings") else {
        return Ok(None);
    };
    let table = storage.table(id).clone();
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
    let key = |row: &[FieldValue], at: usize| match row.get(at) {
        Some(FieldValue::String(s)) => s.clone(),
        _ => String::new(),
    };
    let object = fold_name(object);
    let txn = app.store().read().map_err(|e| format!("{e:?}"))?;
    for item in txn.scan(id).map_err(|e| format!("{e:?}"))? {
        let (_, row) = item.map_err(|e| format!("{e:?}"))?;
        if key(&row, user_at) != user
            || key(&row, settings_at) != settings
            || fold_name(&key(&row, object_at)) != object
        {
            continue;
        }
        if !table.separators.is_empty() {
            return Err("a record of the system settings of a separated base".to_string());
        }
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
        let text = match row.get(data_at) {
            Some(FieldValue::Storage(b) | FieldValue::Binary(b)) => stream_text(b),
            _ => None,
        };
        return Ok(Some(SystemSettingsRecord { version, text }));
    }
    Ok(None)
}

pub fn save_system_settings_text(
    app: &Application,
    ex: &mut Execution,
    object: &str,
    settings: &str,
    user: &str,
    text: &str,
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
    let blob = container::build(body, &[], now)?;
    let fresh = Fresh {
        object,
        settings,
        user,
        presentation: "",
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
    if cols.hashed.is_none() {
        return Err("deleting a record from an old-format settings table".to_string());
    }
    let folded = fold_name(object);
    change_rows(
        app,
        ex,
        id,
        |r| {
            Keys::of(r, &cols)
                .map(|k| k.user == user && k.object == folded && k.settings == settings)
        },
        Put::Insert(None),
    )
    .map_err(|e| format!("{e:?}"))?;
    Ok(())
}
