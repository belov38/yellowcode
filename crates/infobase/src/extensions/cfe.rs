use config_rows::cfe::{CfeError, cfe_len, write_entries};
use std::sync::Arc;
use v8cont::DataSource;

pub use config_rows::cfe::{CfeEntry, check_names};

pub const MAX_BYTES: u64 = 64 << 20;
pub const MAX_KEPT_BYTES: u64 = 256 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowEntry {
    pub entry: CfeEntry,
    pub attrs: u32,
}

pub fn within(total: u64, len: u64, limit: u64) -> Option<u64> {
    total.checked_add(len).filter(|&next| next <= limit)
}

pub fn keep(
    kept: &mut u64,
    data: Result<Arc<[u8]>, String>,
    limit: u64,
) -> Result<Arc<[u8]>, String> {
    let bytes = data?;
    let next = within(*kept, bytes.len() as u64, limit)
        .ok_or_else(|| format!("the data of all extensions: more than {limit} bytes"))?;
    *kept = next;
    Ok(bytes)
}

pub fn size(entries: &[RowEntry]) -> Result<u64, String> {
    if let Some(e) = entries.iter().find(|e| e.attrs != 0) {
        return Err(format!(
            "the entry {:?}: the attributes {} of its row are not observed",
            e.entry.name, e.attrs
        ));
    }
    let plain: Vec<CfeEntry> = entries.iter().map(|e| e.entry.clone()).collect();
    cfe_len(&plain).map_err(|e| e.to_string())
}

pub fn container(
    entries: &[RowEntry],
    data: &mut dyn DataSource,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let size = size(entries)?;
    if size > limit {
        return Err(format!("more than {limit} bytes"));
    }
    let plain: Vec<CfeEntry> = entries.iter().map(|e| e.entry.clone()).collect();
    let mut out = Vec::with_capacity(usize::try_from(size).unwrap_or_default());
    write_entries(&plain, data, &mut out).map_err(|e| match e {
        CfeError::Container(v8cont::Error::Io(e)) => e.to_string(),
        e => e.to_string(),
    })?;
    Ok(out)
}
