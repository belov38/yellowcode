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
pub mod extensions;

use std::io::{self, Write};

pub use assemble::write_rows;
pub use cfe::{CasRowSource, CasTable, CasTables, CfeError, CfeView, write_cfe};
pub use config_save::MainRefusal;
pub use extensions::{Extension, ExtensionsInfoRow, list_extensions};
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

pub fn write_cf(
    tables: Tables<'_>,
    view: View,
    source: &mut dyn RowSource,
    out: &mut dyn Write,
) -> Result<Option<dynamic_update::Summary>, Error> {
    let plan = match view {
        View::Stored => Plan::of(Table::Config, tables.config),
        View::Database => database(tables.config, source)?,
        View::Main => config_save::plan(tables, source)?,
    };
    let rows: Vec<Row> = plan.entries.iter().map(|entry| entry.row.clone()).collect();
    write_rows(
        &rows,
        &mut Placed {
            source,
            entries: &plan.entries,
        },
        out,
    )?;
    Ok(plan.summary)
}

struct Entry {
    row: Row,
    table: Table,
    index: usize,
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
                })
                .collect(),
            summary: None,
        }
    }
}

fn database(config: &[Row], source: &mut dyn RowSource) -> Result<Plan, Error> {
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
    for placed in &applied.entries {
        let (Some(meta), Some(data)) = (config.get(placed.meta), config.get(placed.data)) else {
            return Err(Error::Invalid("entry index"));
        };
        let mut row = meta.clone();
        if let Some(name) = &placed.name {
            row.name.clone_from(name);
        }
        row.size = data.size;
        entries.push(Entry {
            row,
            table: Table::Config,
            index: placed.data,
        });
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
