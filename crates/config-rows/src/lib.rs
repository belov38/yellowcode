#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod assemble;
pub mod cfe;
mod config_save;
pub mod dynamic_update;
pub mod ext_root;
pub mod extensions;
mod main_order;

use std::io::{self, Write};

pub use assemble::write_rows;
pub use cfe::{
    CasRowSource, CasTable, CasTables, CfeEntry, CfeError, CfeView, cfe_len, write_cfe,
    write_entries,
};
pub use config_save::MainRefusal;
pub use extensions::{Extension, ExtensionsInfoRow, ZippedInfo, list_extensions, zipped_info};
pub use v8cont::V8Time;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub creation: V8Time,
    pub modified: V8Time,
    pub size: u64,
    pub parts: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Table {
    Config,
    ConfigSave,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Tables<'a> {
    pub config: &'a [Row],
    pub config_save: &'a [Row],
}

pub trait RowSource {
    fn write_row(&mut self, table: Table, index: usize, out: &mut dyn Write) -> v8cont::Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    Stored,
    #[default]
    Database,
    Main,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Storage {
    #[default]
    Dbms,
    File,
}

pub const FILE_PAGE_DATA: u64 = 0x200 - 55;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid configuration rows: {0}")]
    Invalid(&'static str),
    #[error("unsupported configuration rows: {0}")]
    Unsupported(&'static str),
    #[error("configuration container: {0}")]
    Container(#[from] v8cont::Error),
    #[error("{0}")]
    DynamicUpdate(#[from] dynamic_update::Error),
    #[error("reading a configuration row: {0}")]
    Io(#[from] io::Error),
    #[error(
        "the main configuration (ConfigSave over Config) cannot be assembled [{}]: {detail}",
        .refusal.code()
    )]
    Main {
        refusal: MainRefusal,
        detail: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockOrder {
    Names,
    Platform,
    Approximate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub dynamic_update: Option<dynamic_update::Summary>,
    pub block_order: BlockOrder,
    pub storage: Storage,
    pub storage_ver: u32,
}

pub fn write_cf(
    tables: Tables<'_>,
    view: View,
    storage: Storage,
    source: &mut dyn RowSource,
    out: &mut dyn Write,
) -> Result<Written, Error> {
    let mut plan = match view {
        View::Stored => Plan::of(Table::Config, tables.config),
        View::Database => database(tables.config, storage, source)?,
        View::Main => config_save::plan(tables, storage, source)?,
    };
    let rows: Vec<Row> = plan.entries.iter().map(|entry| entry.row.clone()).collect();
    let saved: Vec<usize> = (0..plan.entries.len())
        .filter(|&at| {
            plan.entries
                .get(at)
                .is_some_and(|entry| entry.table == Table::ConfigSave)
        })
        .collect();
    let names: Vec<&str> = saved
        .iter()
        .filter_map(|&at| rows.get(at).map(|row| row.name.as_str()))
        .collect();
    let (first, block_order) = if saved.is_empty() {
        (Vec::new(), BlockOrder::Names)
    } else if let Some(order) = main_order::platform_order(&names) {
        let first = order
            .iter()
            .filter_map(|&at| saved.get(at).copied())
            .collect();
        (first, BlockOrder::Platform)
    } else {
        let mut first = saved;
        first.sort_by(|&a, &b| {
            rows.get(a)
                .map(|r| &r.name)
                .cmp(&rows.get(b).map(|r| &r.name))
        });
        (first, BlockOrder::Approximate)
    };
    let reserved: Vec<Option<assemble::Reserved>> = plan
        .entries
        .iter_mut()
        .map(|entry| entry.reserved.take())
        .collect();
    let extra = plan
        .entries
        .iter()
        .try_fold(0u64, |sum, entry| sum.checked_add(entry.counts))
        .ok_or(Error::Unsupported("storage_ver beyond u32"))?;
    let storage_ver = assemble::write_rows_placed(
        &rows,
        &first,
        extra,
        &reserved,
        &mut Placed {
            source,
            entries: &plan.entries,
        },
        out,
    )?;
    Ok(Written {
        dynamic_update: plan.summary,
        block_order,
        storage,
        storage_ver,
    })
}

struct Entry {
    row: Row,
    table: Table,
    index: usize,
    counts: u64,
    reserved: Option<assemble::Reserved>,
}

struct Plan {
    entries: Vec<Entry>,
    summary: Option<dynamic_update::Summary>,
}

impl Plan {
    fn of(table: Table, rows: &[Row]) -> Self {
        Plan {
            entries: rows
                .iter()
                .enumerate()
                .map(|(index, row)| Entry {
                    row: row.clone(),
                    table,
                    index,
                    counts: 0,
                    reserved: None,
                })
                .collect(),
            summary: None,
        }
    }
}

fn database(config: &[Row], storage: Storage, source: &mut dyn RowSource) -> Result<Plan, Error> {
    let described: Vec<dynamic_update::Entry<'_>> = config
        .iter()
        .map(|row| dynamic_update::Entry {
            name: &row.name,
            parts: row.parts,
            stored_size: row.size,
        })
        .collect();
    let mut read = |index: usize| read_row(source, config, Table::Config, index);
    let Some(applied) = dynamic_update::plan(&described, &mut read)? else {
        return Ok(Plan::of(Table::Config, config));
    };
    let mut entries = Vec::with_capacity(applied.entries.len());
    let mut stored_of = Vec::with_capacity(applied.entries.len());
    for placed in &applied.entries {
        let (Some(meta), Some(data)) = (config.get(placed.meta), config.get(placed.data)) else {
            return Err(Error::Invalid("entry index"));
        };
        let mut row = meta.clone();
        if let Some(name) = &placed.name {
            row.name.clone_from(name);
        }
        row.size = data.size;
        let counts = if placed.name.is_some() {
            match storage {
                Storage::Dbms => 0,
                Storage::File => 1,
            }
        } else if placed.meta == placed.data {
            0
        } else {
            let counted = match storage {
                Storage::Dbms => true,
                Storage::File => {
                    meta.size > FILE_PAGE_DATA || differs(source, config, placed.meta, placed.data)?
                }
            };
            if counted { 2 } else { 0 }
        };
        let replaced = placed.name.is_none() && placed.meta != placed.data;
        entries.push(Entry {
            row,
            table: Table::Config,
            index: placed.data,
            counts,
            reserved: replaced.then(|| assemble::Reserved {
                size: meta.size,
                tail: Vec::new(),
            }),
        });
        stored_of.push(placed.meta);
    }
    if storage == Storage::File {
        let mut objects: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for entry in &entries {
            *objects
                .entry(assemble::object_of(&entry.row.name))
                .or_default() += 1;
        }
        let several: std::collections::HashSet<String> = objects
            .into_iter()
            .filter(|&(_, n)| n > 1)
            .map(|(object, _)| object.to_owned())
            .collect();
        for entry in &mut entries {
            if several.contains(assemble::object_of(&entry.row.name)) {
                entry.reserved = None;
            }
        }
    }
    for (entry, &meta) in entries.iter_mut().zip(&stored_of) {
        if let Some(stored) = entry.reserved.as_mut()
            && stored.size > entry.row.size
        {
            let bytes = read_row(source, config, Table::Config, meta)?;
            let from = usize::try_from(entry.row.size).map_err(|_| Error::Invalid("entry size"))?;
            stored.tail = bytes.get(from..).unwrap_or_default().to_vec();
        }
    }
    Ok(Plan {
        entries,
        summary: Some(applied.summary),
    })
}

fn read_row(
    source: &mut dyn RowSource,
    rows: &[Row],
    table: Table,
    index: usize,
) -> io::Result<Vec<u8>> {
    let size = rows
        .get(index)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "entry index"))?
        .size;
    let mut bounded = Bounded {
        bytes: Vec::new(),
        limit: size,
    };
    source
        .write_row(table, index, &mut bounded)
        .map_err(|error| match error {
            v8cont::Error::Io(error) => error,
            v8cont::Error::LayoutMismatch(_) => io::Error::from(io::ErrorKind::UnexpectedEof),
            other => io::Error::other(other),
        })?;
    if u64::try_from(bounded.bytes.len()).ok() != Some(size) {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(bounded.bytes)
}

fn differs(source: &mut dyn RowSource, config: &[Row], a: usize, b: usize) -> io::Result<bool> {
    let (Some(left), Some(right)) = (config.get(a), config.get(b)) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "entry index"));
    };
    if left.size != right.size {
        return Ok(true);
    }
    let expected = read_row(source, config, Table::Config, a)?;
    let mut compare = Compare {
        expected: &expected,
        at: 0,
        equal: true,
    };
    source
        .write_row(Table::Config, b, &mut compare)
        .map_err(|error| match error {
            v8cont::Error::Io(error) => error,
            v8cont::Error::LayoutMismatch(_) => io::Error::from(io::ErrorKind::UnexpectedEof),
            other => io::Error::other(other),
        })?;
    if compare.at != expected.len() {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(!compare.equal)
}

struct Compare<'a> {
    expected: &'a [u8],
    at: usize,
    equal: bool,
}

impl Write for Compare<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let end = self
            .at
            .checked_add(buf.len())
            .filter(|&end| end <= self.expected.len())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "a row source wrote more than the size of its row",
                )
            })?;
        if self.expected.get(self.at..end) != Some(buf) {
            self.equal = false;
        }
        self.at = end;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Bounded {
    bytes: Vec<u8>,
    limit: u64,
}

impl Write for Bounded {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let held = u64::try_from(self.bytes.len()).unwrap_or(u64::MAX);
        let fits = u64::try_from(buf.len())
            .ok()
            .and_then(|len| held.checked_add(len))
            .is_some_and(|total| total <= self.limit);
        if !fits {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a row source wrote more than the size of its row",
            ));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Placed<'a> {
    source: &'a mut dyn RowSource,
    entries: &'a [Entry],
}

impl v8cont::DataSource for Placed<'_> {
    fn write_data(&mut self, index: usize, out: &mut dyn Write) -> v8cont::Result<()> {
        let entry = self
            .entries
            .get(index)
            .ok_or_else(|| v8cont::Error::LayoutMismatch("configuration entry index".into()))?;
        self.source.write_row(entry.table, entry.index, out)
    }
}
