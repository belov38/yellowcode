use std::{collections::HashSet, io::Write};

use v8cont::{
    ChainLayout, DataSource, EntrySpec, FileHeader, Format, Layout, PageRec, Patch, StorageVer,
    WriteOptions, entry_header_bytes,
};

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
    write_rows_placed(rows, &[], 0, &[], data, out).map(|_| ())
}

pub(crate) fn write_rows_placed(
    rows: &[Row],
    first: &[usize],
    extra: u64,
    reserved: &[Option<Reserved>],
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
    if reserved.iter().all(Option::is_none) {
        v8cont::write_container_in_order(out, &specs, &physical, &mut sorted, &options)?;
        return Ok(storage_ver);
    }
    let mut by_position: Vec<Option<&Reserved>> = vec![None; specs.len()];
    for (row, stored) in reserved.iter().enumerate() {
        if let (Some(&at), Some(stored)) = (position.get(row), stored)
            && let Some(slot) = by_position.get_mut(at)
        {
            *slot = Some(stored);
        }
    }
    let (layout, residue) = laid_out(&specs, &physical, &by_position, storage_ver)?;
    v8cont::write_exact(out, &layout, &residue, None, &specs, &mut sorted)?;
    Ok(storage_ver)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reserved {
    pub size: u64,
    pub tail: Vec<u8>,
}

const MIN_PAGE: u64 = 0x200;

pub(crate) fn object_of(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

fn laid_out(
    specs: &[EntrySpec],
    physical: &[usize],
    reserved: &[Option<&Reserved>],
    storage_ver: u32,
) -> Result<(Layout, Vec<u8>), Error> {
    let f = Format::F16;
    let ph = f.page_header_size();
    let overflow = || Error::Unsupported("layout size beyond u64");
    let add = |a: u64, b: u64| a.checked_add(b).ok_or_else(overflow);
    let count = u64::try_from(specs.len()).map_err(|_| overflow())?;
    let toc_size = count
        .checked_mul(f.toc_record_size())
        .ok_or_else(overflow)?;
    let toc_page = toc_size.max(f.default_toc_page());
    let toc_addr = f.file_header_size();
    let mut pos = add(add(toc_addr, ph)?, toc_page)?;
    let mut entries: Vec<Option<ChainLayout>> = vec![None; specs.len()];
    let (mut patches, mut residue) = (Vec::new(), Vec::new());
    let spec = |at: usize| specs.get(at).ok_or(Error::Invalid("entry index"));
    let mut run = 0;
    while let Some(&head) = physical.get(run) {
        let object = object_of(&spec(head)?.name);
        let end = physical
            .iter()
            .skip(run)
            .position(|&at| specs.get(at).is_none_or(|s| object_of(&s.name) != object))
            .map_or(physical.len(), |k| run + k);
        let members = physical.get(run..end).unwrap_or_default();
        for &at in members {
            let s = spec(at)?;
            let header = entry_header_bytes(s.ctime, s.mtime, s.attrs, &s.name);
            let hlen = u64::try_from(header.len()).map_err(|_| overflow())?;
            let header_page = PageRec(pos, hlen, hlen);
            pos = add(add(pos, ph)?, hlen)?;
            let data = match s.data_len {
                Some(len) => {
                    let stored = reserved.get(at).copied().flatten();
                    let page = stored.map_or(len, |stored| stored.size).max(MIN_PAGE);
                    if let Some(stored) = stored.filter(|stored| !stored.tail.is_empty()) {
                        let tail = u64::try_from(stored.tail.len()).map_err(|_| overflow())?;
                        if add(len, tail)? != stored.size {
                            return Err(Error::Invalid("stored tail length"));
                        }
                        patches.push(Patch {
                            offset: add(add(add(f.base(), pos)?, ph)?, len)?,
                            len: tail,
                        });
                        residue.extend_from_slice(&stored.tail);
                    }
                    let first = PageRec(pos, page, len);
                    pos = add(add(pos, ph)?, page)?;
                    Some(vec![first])
                }
                None => None,
            };
            if let Some(slot) = entries.get_mut(at) {
                *slot = Some(ChainLayout {
                    header: vec![header_page],
                    data,
                });
            }
        }
        for &at in members {
            let Some(Some(ChainLayout {
                data: Some(pages), ..
            })) = entries.get_mut(at)
            else {
                continue;
            };
            let Some(first) = pages.first_mut() else {
                continue;
            };
            let PageRec(addr, page, len) = *first;
            if len <= page {
                continue;
            }
            if add(add(addr, ph)?, page)? == pos {
                first.1 = len;
                pos = add(add(addr, ph)?, len)?;
            } else {
                let rest = (len - page).max(MIN_PAGE);
                pages.push(PageRec(pos, rest, 0));
                pos = add(add(pos, ph)?, rest)?;
            }
        }
        run = end;
    }
    let entries = entries
        .into_iter()
        .map(|entry| entry.ok_or(Error::Invalid("entry not placed")))
        .collect::<Result<Vec<_>, _>>()?;
    let layout = Layout {
        format: f,
        header: FileHeader {
            next_free_page: f.undefined(),
            page_size: MIN_PAGE as u32,
            storage_ver,
            reserved: 0,
        },
        file_len: add(f.base(), pos)?,
        toc: vec![PageRec(toc_addr, toc_page, toc_size)],
        entries,
        patches,
    };
    Ok((layout, residue))
}
