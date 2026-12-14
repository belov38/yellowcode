use super::error_processing::stream_text;
use crate::Application;
use bsl_prim::fold_name;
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
