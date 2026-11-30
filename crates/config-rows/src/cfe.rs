use std::collections::HashMap;
use std::io::Write;

use base64::Engine as _;
use v8cont::{
    ChainLayout, DataSource, EntrySpec, FileHeader, Format, Layout, PageRec, V8Time, write_exact,
};

use crate::Row;
use crate::extensions::{Extension, save_prefix};
use crate::main_order;

pub const MANIFEST_STORED_BYTES: u64 = 1 << 20;
pub const MANIFEST_TEXT_BYTES: u64 = 4 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CasTable {
    ConfigCas,
    ConfigCasSave,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CasTables<'a> {
    pub config_cas: &'a [Row],
    pub config_cas_save: &'a [Row],
}

pub trait CasRowSource {
    fn write_row(
        &mut self,
        table: CasTable,
        index: usize,
        out: &mut dyn Write,
    ) -> v8cont::Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CfeView {
    #[default]
    Main,
    Database,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CfeSource {
    Applied,
    Saved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CfeSummary {
    pub source: CfeSource,
    pub entries: usize,
    pub bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum CfeError {
    #[error("the extension was never applied and has no saved version")]
    NoVersion,
    #[error(
        "ConfigCASSave holds {0} rows of the extension without its configinfo (a saved version without its manifest) is not supported"
    )]
    PartialSave(usize),
    #[error("ConfigCAS has no manifest of the generation of the extension")]
    NoManifest,
    #[error("the manifest is longer than {MANIFEST_STORED_BYTES} stored bytes")]
    ManifestTooLong,
    #[error("the manifest: {0}")]
    Manifest(&'static str),
    #[error("the manifest names {0} entries without a row")]
    MissingEntries(usize),
    #[error("{0}")]
    Order(&'static str),
    #[error("the CFE would be over the addresses of Format15")]
    TooLarge,
    #[error("reading the manifest: {0}")]
    Io(#[from] std::io::Error),
    #[error("the CFE container: {0}")]
    Container(#[from] v8cont::Error),
}

const PAGE: u64 = 0x200;
const PAGE_HEADER: u64 = 31;
const TOC_RECORD: u64 = 12;
const ENTRY_HEADER: u64 = 24;
const FILE_HEADER: u64 = 16;
const F15_LIMIT: u64 = 0x7fff_ffff;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfeEntry {
    pub name: String,
    pub ctime: V8Time,
    pub mtime: V8Time,
    pub size: u64,
}

#[derive(Debug, Clone)]
struct Entry {
    entry: CfeEntry,
    table: CasTable,
    index: usize,
    saved_row: bool,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn by_name(rows: &[Row]) -> HashMap<String, usize> {
    rows.iter()
        .enumerate()
        .map(|(i, r)| (r.name.to_ascii_lowercase(), i))
        .collect()
}

pub(crate) fn top_level_values(text: &str) -> Option<Vec<(usize, usize)>> {
    let (mut depth, mut quoted, mut spans, mut start) = (0usize, false, Vec::new(), 0usize);
    let mut gap_ok = true;
    for (at, c) in text.char_indices() {
        if depth == 0 && c != '{' {
            gap_ok &= c == ',' || c.is_ascii_whitespace();
            continue;
        }
        match c {
            '"' => quoted = !quoted,
            '{' if !quoted => {
                if depth == 0 {
                    start = at;
                }
                depth += 1;
            }
            '}' if !quoted => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    spans.push((start, at + 1));
                }
            }
            _ => {}
        }
    }
    (gap_ok && depth == 0 && !quoted).then_some(spans)
}

pub fn manifest_entries(text: &[u8]) -> Result<Vec<(String, [u8; 20])>, CfeError> {
    let bad = CfeError::Manifest;
    let text = std::str::from_utf8(text).map_err(|_| bad("not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let spans = top_level_values(text).ok_or(bad("not brace values separated by commas"))?;
    let [first, _, third] = spans.as_slice() else {
        return Err(bad("not three values"));
    };
    let value = |(a, z): (usize, usize)| {
        text.get(a..z)
            .and_then(|t| brace::parse(t).ok())
            .ok_or(bad("a value does not parse"))
    };
    let head = value(*first)?;
    let version = head
        .as_list()
        .and_then(|l| match l {
            [zero, structure, ..] if zero.as_u32() == Some(0) => {
                structure.as_list()?.first()?.as_u32()
            }
            _ => None,
        })
        .ok_or(bad("the first value"))?;
    if !matches!(version, 216 | 217) {
        return Err(bad("a structure version other than 216 and 217"));
    }
    let node = value(*third)?;
    let Some([count, pairs @ ..]) = node.as_list() else {
        return Err(bad("the entry list"));
    };
    let n = count.as_u32().ok_or(bad("the entry count"))?;
    if usize::try_from(n).ok().and_then(|n| n.checked_mul(2)) != Some(pairs.len()) {
        return Err(bad("the entry count"));
    }
    pairs
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[name, digest]| {
            let name = name.as_str().ok_or(bad("an entry name"))?;
            let digest = base64::engine::general_purpose::STANDARD
                .decode(digest.as_atom().ok_or(bad("an entry digest"))?)
                .map_err(|_| bad("an entry digest"))?;
            let digest: [u8; 20] = digest
                .try_into()
                .map_err(|_| bad("an entry digest is not SHA-1"))?;
            Ok((name.to_owned(), digest))
        })
        .collect()
}

fn observed(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'.' || b == b'-')
}

pub fn check_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<(), CfeError> {
    let mut previous: Option<&str> = None;
    for name in names {
        if !observed(name) {
            return Err(CfeError::Order(
                "an entry name outside [0-9a-z.-]: its place in the table of contents is not observed",
            ));
        }
        if name == "configinfo" || previous.is_some_and(|p| p >= name) {
            return Err(CfeError::Order(
                "the manifest is not sorted by name or repeats a name: the order of its blocks is not observed",
            ));
        }
        previous = Some(name);
    }
    Ok(())
}

struct Capped {
    bytes: Vec<u8>,
    limit: u64,
}

impl Write for Capped {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let fits = (self.bytes.len() as u64)
            .checked_add(buf.len() as u64)
            .is_some_and(|total| total <= self.limit);
        if !fits {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a row source wrote more than the size of its row",
            ));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn read_manifest(
    source: &mut dyn CasRowSource,
    table: CasTable,
    index: usize,
    size: u64,
) -> Result<Vec<u8>, CfeError> {
    if size > MANIFEST_STORED_BYTES {
        return Err(CfeError::ManifestTooLong);
    }
    let mut stored = Capped {
        bytes: Vec::new(),
        limit: size,
    };
    source.write_row(table, index, &mut stored)?;
    if u64::try_from(stored.bytes.len()).ok() != Some(size) {
        return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
    }
    zraw::inflate(&stored.bytes, MANIFEST_TEXT_BYTES)
        .map_err(|_| CfeError::Manifest("does not inflate within its limit"))
}

fn plan(
    tables: CasTables<'_>,
    ext: &Extension,
    view: CfeView,
    source: &mut dyn CasRowSource,
) -> Result<(CfeSource, Vec<Entry>), CfeError> {
    let prefix = save_prefix(&ext.id);
    let saved: Vec<usize> = match view {
        CfeView::Database => Vec::new(),
        CfeView::Main => tables
            .config_cas_save
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.name
                    .get(..prefix.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(&prefix))
            })
            .map(|(i, _)| i)
            .collect(),
    };
    let entry = |rows: &[Row], table, index: usize, name: &str| -> Result<Entry, CfeError> {
        let row = rows.get(index).ok_or(CfeError::Manifest("a row index"))?;
        Ok(Entry {
            entry: CfeEntry {
                name: name.to_owned(),
                ctime: row.creation,
                mtime: row.modified,
                size: row.size,
            },
            table,
            index,
            saved_row: table == CasTable::ConfigCasSave,
        })
    };
    let cas = by_name(tables.config_cas);
    let (kind, info) = if saved.is_empty() {
        let generation = ext.generation.ok_or(CfeError::NoVersion)?;
        let index = *cas.get(&hex(&generation)).ok_or(CfeError::NoManifest)?;
        (
            CfeSource::Applied,
            entry(tables.config_cas, CasTable::ConfigCas, index, "configinfo")?,
        )
    } else {
        let manifest = format!("{prefix}configinfo");
        let index = *saved
            .iter()
            .find(|&&i| {
                tables
                    .config_cas_save
                    .get(i)
                    .is_some_and(|r| r.name.eq_ignore_ascii_case(&manifest))
            })
            .ok_or(CfeError::PartialSave(saved.len()))?;
        (
            CfeSource::Saved,
            entry(
                tables.config_cas_save,
                CasTable::ConfigCasSave,
                index,
                "configinfo",
            )?,
        )
    };
    let text = read_manifest(source, info.table, info.index, info.entry.size)?;
    let pairs = manifest_entries(&text)?;
    check_names(pairs.iter().map(|(n, _)| n.as_str()))?;
    let save = by_name(tables.config_cas_save);
    let mut entries = Vec::with_capacity(pairs.len() + 1);
    let mut missing = 0usize;
    for (name, digest) in &pairs {
        let save_index = (kind == CfeSource::Saved)
            .then(|| save.get(&format!("{prefix}{name}").to_ascii_lowercase()))
            .flatten();
        if let Some(&index) = cas.get(&hex(digest)) {
            let mut e = entry(tables.config_cas, CasTable::ConfigCas, index, name)?;
            e.saved_row = save_index.is_some();
            entries.push(e);
        } else if let Some(&index) = save_index {
            entries.push(entry(
                tables.config_cas_save,
                CasTable::ConfigCasSave,
                index,
                name,
            )?);
        } else {
            missing += 1;
        }
    }
    if missing > 0 {
        return Err(CfeError::MissingEntries(missing));
    }
    entries.push(info);
    Ok((kind, entries))
}

fn header_len(name: &str) -> u64 {
    ENTRY_HEADER + 2 * name.encode_utf16().count() as u64
}

fn layout(entries: &[CfeEntry], toc: &[usize]) -> Result<Layout, CfeError> {
    let n = entries.len() as u64;
    let toc_len = n.checked_mul(TOC_RECORD).ok_or(CfeError::TooLarge)?;
    let mut at = FILE_HEADER;
    let mut toc_pages = vec![PageRec(at, PAGE, toc_len)];
    at += PAGE_HEADER + PAGE;
    let mut physical = Vec::with_capacity(entries.len());
    for (added, e) in (1u64..).zip(entries) {
        let h = header_len(&e.name);
        let header = PageRec(at, h, h);
        at = at.checked_add(PAGE_HEADER + h).ok_or(CfeError::TooLarge)?;
        if added * TOC_RECORD > toc_pages.len() as u64 * PAGE {
            toc_pages.push(PageRec(at, PAGE, 0));
            at = at
                .checked_add(PAGE_HEADER + PAGE)
                .ok_or(CfeError::TooLarge)?;
        }
        let data = PageRec(at, e.size.max(PAGE), e.size);
        at = at
            .checked_add(PAGE_HEADER)
            .and_then(|a| a.checked_add(data.1))
            .ok_or(CfeError::TooLarge)?;
        physical.push(ChainLayout {
            header: vec![header],
            data: Some(vec![data]),
        });
    }
    if at > F15_LIMIT {
        return Err(CfeError::TooLarge);
    }
    Ok(Layout {
        format: Format::F15,
        header: FileHeader {
            next_free_page: F15_LIMIT,
            page_size: PAGE as u32,
            storage_ver: u32::try_from(n).map_err(|_| CfeError::TooLarge)?,
            reserved: 0,
        },
        file_len: at,
        toc: toc_pages,
        entries: toc
            .iter()
            .map(|&i| physical.get(i).cloned().ok_or(CfeError::TooLarge))
            .collect::<Result<_, _>>()?,
        patches: Vec::new(),
    })
}

struct Placed<'a> {
    data: &'a mut dyn DataSource,
    toc: &'a [usize],
}

impl DataSource for Placed<'_> {
    fn write_data(&mut self, index: usize, out: &mut dyn Write) -> v8cont::Result<()> {
        let block = *self
            .toc
            .get(index)
            .ok_or_else(|| v8cont::Error::LayoutMismatch("CFE entry index".into()))?;
        self.data.write_data(block, out)
    }
}

fn toc_order(entries: &[CfeEntry]) -> Vec<usize> {
    let mut toc: Vec<usize> = (0..entries.len()).collect();
    toc.sort_by(|&a, &b| {
        let name = |i: usize| entries.get(i).map_or("", |e| e.name.as_str());
        name(a).cmp(name(b))
    });
    toc
}

fn check_entries(entries: &[CfeEntry]) -> Result<(), CfeError> {
    let Some((last, manifest)) = entries.split_last() else {
        return Err(CfeError::Order("no configinfo"));
    };
    if last.name != "configinfo" {
        return Err(CfeError::Order("configinfo is not the last entry"));
    }
    check_names(manifest.iter().map(|e| e.name.as_str()))
}

pub fn cfe_len(entries: &[CfeEntry]) -> Result<u64, CfeError> {
    check_entries(entries)?;
    Ok(layout(entries, &toc_order(entries))?.file_len)
}

pub fn write_entries(
    entries: &[CfeEntry],
    data: &mut dyn DataSource,
    out: &mut dyn Write,
) -> Result<u64, CfeError> {
    check_entries(entries)?;
    write_blocks(entries, data, out)
}

fn write_blocks(
    entries: &[CfeEntry],
    data: &mut dyn DataSource,
    out: &mut dyn Write,
) -> Result<u64, CfeError> {
    let toc = toc_order(entries);
    let layout = layout(entries, &toc)?;
    let specs: Vec<EntrySpec> = toc
        .iter()
        .filter_map(|&i| entries.get(i))
        .map(|e| EntrySpec {
            name: e.name.clone(),
            ctime: e.ctime,
            mtime: e.mtime,
            attrs: 0,
            data_len: Some(e.size),
        })
        .collect();
    write_exact(
        out,
        &layout,
        &[],
        None,
        &specs,
        &mut Placed { data, toc: &toc },
    )?;
    Ok(layout.file_len)
}

struct Rows<'a> {
    source: &'a mut dyn CasRowSource,
    entries: &'a [Entry],
}

impl DataSource for Rows<'_> {
    fn write_data(&mut self, index: usize, out: &mut dyn Write) -> v8cont::Result<()> {
        let entry = self
            .entries
            .get(index)
            .ok_or_else(|| v8cont::Error::LayoutMismatch("CFE entry index".into()))?;
        self.source.write_row(entry.table, entry.index, out)
    }
}

fn saved_order(planned: Vec<Entry>) -> Result<Vec<Entry>, CfeError> {
    let (saved, rest): (Vec<Entry>, Vec<Entry>) = planned.into_iter().partition(|e| e.saved_row);
    let names: Vec<&str> = saved.iter().map(|e| e.entry.name.as_str()).collect();
    let order = main_order::platform_order(&names)
        .ok_or(CfeError::Order("an entry name outside lower-case ASCII"))?;
    let mut slots: Vec<Option<Entry>> = saved.into_iter().map(Some).collect();
    let mut blocks = order
        .into_iter()
        .map(|i| slots.get_mut(i).and_then(Option::take))
        .collect::<Option<Vec<_>>>()
        .ok_or(CfeError::Order("the order of the platform lost an entry"))?;
    blocks.extend(rest);
    Ok(blocks)
}

pub fn write_cfe(
    tables: CasTables<'_>,
    ext: &Extension,
    view: CfeView,
    source: &mut dyn CasRowSource,
    out: &mut dyn Write,
) -> Result<CfeSummary, CfeError> {
    let (kind, mut planned) = plan(tables, ext, view, source)?;
    if kind == CfeSource::Saved {
        planned = saved_order(planned)?;
    }
    let entries: Vec<CfeEntry> = planned.iter().map(|e| e.entry.clone()).collect();
    let bytes = write_blocks(
        &entries,
        &mut Rows {
            source,
            entries: &planned,
        },
        out,
    )?;
    Ok(CfeSummary {
        source: kind,
        entries: entries.len(),
        bytes,
    })
}
