use crate::Application;
use ibschema::fields::FieldValue;

#[derive(Debug, Clone)]
pub struct ErrorProcessingRecord {
    pub user: String,
    pub object: String,
    pub settings: String,
    pub text: Option<String>,
}

pub fn error_processing_records(app: &Application) -> Result<Vec<ErrorProcessingRecord>, String> {
    let storage = app.store().storage();
    let Some(id) = storage.table_by_name("ErrorProcessingSettings") else {
        return Ok(Vec::new());
    };
    let table = storage.table(id).clone();
    let at = |name: &str| {
        table
            .field_by_name(name)
            .map(|f| usize::from(f.0))
            .ok_or_else(|| format!("the error processing settings lack the column {name}"))
    };
    let (user, object, settings, data) = (
        at("UserId")?,
        at("ObjectKey")?,
        at("SettingsKey")?,
        at("SettingsData")?,
    );
    let key = |row: &[FieldValue], at: usize| match row.get(at) {
        Some(FieldValue::String(s)) => s.clone(),
        _ => String::new(),
    };
    let txn = app.store().read().map_err(|e| format!("{e:?}"))?;
    let mut out = Vec::new();
    for item in txn.scan(id).map_err(|e| format!("{e:?}"))? {
        let (_, row) = item.map_err(|e| format!("{e:?}"))?;
        let text = match row.get(data) {
            Some(FieldValue::Storage(b) | FieldValue::Binary(b)) => stream_text(b),
            _ => None,
        };
        out.push(ErrorProcessingRecord {
            user: key(&row, user),
            object: key(&row, object),
            settings: key(&row, settings),
            text,
        });
    }
    Ok(out)
}

pub(super) fn stream_text(blob: &[u8]) -> Option<String> {
    let c = v8cont::Container::open(blob).ok()?;
    if c.entries().len() != 1 {
        return None;
    }
    let entry = c.entries().iter().find(|e| e.name == "$Stream$")?;
    let data = c.read_data(entry).ok()?;
    let text = std::str::from_utf8(&data).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    Some(text.trim_end_matches('\0').replace("\r\n", "\n"))
}
