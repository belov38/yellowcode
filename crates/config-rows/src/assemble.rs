use std::{collections::HashSet, io::Write};

use v8cont::{DataSource, EntrySpec, Format, WriteOptions};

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
    let (indices, specs) = sorted_specs(rows)?;
    let mut sorted = SortedData {
        source: data,
        indices: &indices,
    };
    v8cont::write_container(
        out,
        &specs,
        &mut sorted,
        &WriteOptions::top_level(Format::F16),
    )?;
    Ok(())
}
