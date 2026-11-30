use std::{collections::HashSet, io::Write};

use v8cont::{DataSource, EntrySpec, Format, StorageVer, WriteOptions};

use crate::{Error, Row};

struct SortedData<'a> {
    source: &'a mut dyn DataSource,
    indices: &'a [usize],
}

impl DataSource for SortedData<'_> {
    fn write_data(&mut self, index: usize, out: &mut dyn Write) -> v8cont::Result<()> {
        let original = self
            .indices
            .get(index)
            .ok_or_else(|| v8cont::Error::LayoutMismatch("CONFIG entry index".into()))?;
        self.source.write_data(*original, out)
    }
}

fn sorted_specs(rows: &[Row]) -> Result<(Vec<usize>, Vec<EntrySpec>), Error> {
    if rows.is_empty() {
        return Err(Error::Invalid("CONFIG is empty"));
    }
    if !rows.iter().any(|row| row.name.eq_ignore_ascii_case("root")) {
        return Err(Error::Invalid("CONFIG has no root entry"));
    }
    let mut names = HashSet::new();
    let mut entries = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        if row.name.is_empty() || !row.name.is_ascii() || row.name.as_bytes().contains(&0) {
            return Err(Error::Unsupported(
                "empty, non-ASCII, or NUL-containing entry name",
            ));
        }
        if !names.insert(row.name.to_ascii_lowercase()) {
            return Err(Error::Invalid("duplicate entry name"));
        }
        entries.push((
            index,
            EntrySpec {
                name: row.name.clone(),
                ctime: row.creation,
                mtime: row.modified,
                attrs: 0,
                data_len: Some(row.size),
            },
        ));
    }
    entries.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    Ok(entries.into_iter().unzip())
}

pub fn write_rows(
    rows: &[Row],
    data: &mut dyn DataSource,
    out: &mut dyn Write,
) -> Result<(), Error> {
    write_rows_placed(rows, &[], 0, data, out).map(|_| ())
}

pub(crate) fn write_rows_placed(
    rows: &[Row],
    first: &[usize],
    extra: u64,
    data: &mut dyn DataSource,
    out: &mut dyn Write,
) -> Result<u32, Error> {
    let (indices, specs) = sorted_specs(rows)?;
    let mut position = vec![usize::MAX; rows.len()];
    for (at, &row) in indices.iter().enumerate() {
        if let Some(slot) = position.get_mut(row) {
            *slot = at;
        }
    }
    let mut placed = vec![false; rows.len()];
    let mut physical = Vec::with_capacity(rows.len());
    for &row in first {
        let at = position
            .get(row)
            .copied()
            .ok_or(Error::Invalid("placed entry index"))?;
        let slot = placed
            .get_mut(at)
            .ok_or(Error::Invalid("placed entry index"))?;
        if std::mem::replace(slot, true) {
            return Err(Error::Invalid("entry placed twice"));
        }
        physical.push(at);
    }
    physical.extend((0..specs.len()).filter(|&at| !placed.get(at).copied().unwrap_or(true)));
    let storage_ver = u64::try_from(rows.len())
        .ok()
        .and_then(|n| n.checked_add(extra))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(Error::Unsupported("storage_ver beyond u32"))?;
    let mut options = WriteOptions::top_level(Format::F16);
    options.storage_ver = StorageVer::Fixed(storage_ver);
    let mut sorted = SortedData {
        source: data,
        indices: &indices,
    };
    v8cont::write_container_in_order(out, &specs, &physical, &mut sorted, &options)?;
    Ok(storage_ver)
}
