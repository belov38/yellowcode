use std::{
    cell::{Cell, OnceCell, RefCell},
    cmp::Ordering,
    fs::File,
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::mpsc,
};

use dtfile::{DtWriter, TableHead};
use ibschema::{
    columns::{ColType, Column},
    values::ColumnValue,
};

use crate::{
    bak_catalog::{Catalog, CatalogIndex, DBO_SCHEMA_ID, TableName},
    bak_compressed::DamageProbe,
    bak_config_source::{self, Names, compare_names},
    bak_direct::{self, Error, Scope},
    bak_idle,
    bak_lob::{LobUnits, read_lob},
    bak_read::{self, PageReader},
    bak_replay::{Limits as ReplayLimits, Replayed},
    bak_table::{Row, RowOptions, TableDef},
    bak_values::{SqlType, Value},
    config_cf::CfOptions,
    sql_blob, sql_catalog, sql_config_spool, sql_dt, sql_folder, sql_inventory, sql_schema_storage,
    sql_schema_wire,
    sql_support::{self, Flags},
    sql_users,
    sql_values::{LARGE_VALUE_BYTES, LargeCell, SqlCell},
    sqlcmd::{
        self, DtOptions, DtReport, SqlMemory,
        export::{DtSource, Resolve, Section},
    },
};

const MAX_CELL_BYTES: u64 = crate::sql_values::MAX_VALUE_BYTES as u64;
const SYS_SCHEMA_ID: i32 = 4;
const EMPTY_GENERATION: &[u8] = &[
    0xEF, 0xBB, 0xBF, 0x7B, 0x30, 0x2C, 0x0D, 0x0A, 0x7B, 0x30, 0x7D, 0x0D, 0x0A, 0x7D,
];

#[derive(Debug)]
#[non_exhaustive]
pub struct DirectDtReport {
    pub dt: DtReport,
    pub pages_read: u64,
    pub integrity: bak_read::IntegrityReport,
    pub backup: bak_direct::BackupFacts,
    pub map: bak_direct::MapFacts,
    pub gate: Option<crate::bak_consistency::Proof>,
    pub replay: Option<crate::bak_replay::Report>,
}

pub fn convert_dt_direct(
    source: &Path,
    output: &Path,
    options: DtOptions,
    memory: &SqlMemory,
) -> Result<DirectDtReport, Error> {
    let probe = OnceCell::new();
    let replayed = Cell::new(false);
    let result = convert_dt(source, output, options, memory, &probe, &replayed);
    let result = match probe.get() {
        Some(probe) => bak_direct::with_damage(result, probe),
        None => result,
    };
    if replayed.get() {
        result.map_err(Error::under_load)
    } else {
        result
    }
}

fn convert_dt(
    source: &Path,
    output: &Path,
    options: DtOptions,
    memory: &SqlMemory,
    probe: &OnceCell<DamageProbe>,
    busy: &Cell<bool>,
) -> Result<DirectDtReport, Error> {
    bak_direct::check_output(output)?;
    let staging_dir = bak_direct::parent(output);
    let mut staging = bak_direct::staging_file(staging_dir).map_err(|source| Error::Io {
        during: bak_direct::IoStep::CreateStaging,
        source,
    })?;
    let (file, file_bytes) = bak_direct::open_source(source)?;
    let container = file.try_clone().map_err(|error| Error::Source {
        path: source.to_path_buf(),
        source: error,
    })?;
    let damage = bak_direct::damage_probe(&file, source)?;
    let damage = probe.get_or_init(|| damage);
    let mut direct = bak_idle::idle_options(CfOptions::default());
    direct.replay = Some(ReplayLimits::within_memory(memory.budget));
    let mut opened = bak_direct::open_streams(file, container, file_bytes, &direct)?;
    busy.set(opened.replay.is_some());
    let _laid = match &opened.replay {
        Some(replayed) => {
            let bytes = replayed
                .report
                .laid_pages
                .saturating_mul(crate::bak_checksum::PAGE_SIZE as u64);
            Some(
                memory
                    .ledger
                    .try_reserve(memory_budget::Category::ReaderWorking, bytes)
                    .map_err(|_| {
                        Error::Scope(bak_direct::Scope::LogWindowLimit {
                            what: format!(
                                "the {} pages the replay of the log laid ({} MiB) do not fit the memory budget; raise --memory-limit to about {}",
                                replayed.report.laid_pages,
                                bytes.div_ceil(1 << 20),
                                crate::bak_need::as_limit(
                                    bytes.saturating_mul(4).max(memory.budget.saturating_mul(2))
                                )
                            ),
                        })
                    })?,
            )
        }
        None => None,
    };
    let catalog = Catalog::open(&mut opened.reader)?;
    let index = catalog.index(&mut opened.reader)?;
    let dt = {
        let mut pages = BackupSource::new(
            &mut opened.reader,
            &catalog,
            &index,
            opened.names,
            staging_dir,
        );
        pages.tables.replay = opened.replay.as_ref();
        let mut buffered = BufWriter::new(staging.as_file_mut());
        let exported =
            sqlcmd::export::export_strict(&mut pages, &mut buffered, options, memory, staging_dir);
        match (exported, pages.failure.take()) {
            (Ok(report), None) => report,
            (Ok(_), Some(failure)) | (Err(_), Some(failure)) => return Err(failure),
            (Err(refusal), None) => {
                return Err(Error::Export {
                    what: refusal.to_string(),
                });
            }
        }
    };
    let pages_read = opened.reader.read_set().page_count();
    let refused = RefCell::new(None);
    let gated = match opened.gate(
        &direct,
        bak_direct::gate_unless_damaged(damage, true, bak_idle::idle_gate(&refused)),
    ) {
        Ok(gated) => gated,
        Err(Error::Gate(refusal)) => {
            return Err(match refused.into_inner() {
                Some(scope) => Error::Scope(scope),
                None => bak_direct::unfit_sums(damage, Error::Gate(refusal)),
            });
        }
        Err(other) => return Err(other),
    };
    staging.as_file().sync_all().map_err(|source| Error::Io {
        during: bak_direct::IoStep::SyncDt,
        source,
    })?;
    staging
        .persist_noclobber(output)
        .map_err(|error| match error.error.kind() {
            std::io::ErrorKind::AlreadyExists => Error::OutputExists(output.to_path_buf()),
            _ => Error::Io {
                during: bak_direct::IoStep::Publish,
                source: error.error,
            },
        })?;
    Ok(DirectDtReport {
        dt,
        pages_read,
        integrity: gated.integrity,
        backup: gated.backup,
        map: gated.map,
        gate: gated.proof,
        replay: gated.replay.map(|replayed| replayed.report),
    })
}

pub fn sql_column(column: &crate::bak_values::ColumnDef) -> sql_catalog::SqlColumn {
    let (max_length, precision, scale) = match column.ty {
        SqlType::Numeric { precision, scale } => (column.max_len, precision, scale),
        SqlType::TinyInt => (1, 3, 0),
        SqlType::SmallInt => (2, 5, 0),
        SqlType::Int => (4, 10, 0),
        SqlType::BigInt => (8, 19, 0),
        SqlType::Bit => (1, 1, 0),
        SqlType::DateTime => (8, 23, 3),
        SqlType::DateTime2(scale) => (
            column.max_len,
            if scale == 0 { 19 } else { 20 + scale },
            scale,
        ),
        SqlType::Unsupported("timestamp") => (8, 0, 0),
        _ => (column.max_len, 0, 0),
    };
    sql_catalog::SqlColumn {
        name: column.name.clone(),
        sql_type: column.ty.name().to_owned(),
        max_length,
        precision,
        scale,
        nullable: column.nullable,
    }
}

fn not_replayed(what: String) -> Error {
    Error::Scope(Scope::LogReplay {
        code: "log_redo_mismatch",
        what,
    })
}

fn project(table: &TableDef, keep: &[usize]) -> Result<TableDef, Error> {
    let mut columns = Vec::with_capacity(keep.len());
    for &index in keep {
        columns.push(
            table
                .columns
                .get(index)
                .cloned()
                .ok_or_else(|| inconsistent("a projected column is not in the table"))?,
        );
    }
    let mut projected = table.clone();
    projected.columns = columns;
    for slot in &mut projected.layout {
        slot.column = slot
            .column
            .and_then(|old| keep.iter().position(|&kept| kept == old));
    }
    Ok(projected)
}

fn inconsistent(what: &str) -> Error {
    Error::Damaged {
        what: what.to_owned(),
    }
}

fn export(what: impl Into<String>) -> Error {
    Error::Export { what: what.into() }
}

struct Lobs<'t> {
    table: &'t TableDef,
    units: Option<LobUnits>,
}

impl Lobs<'_> {
    fn read<S: bak_read::PageSource>(
        &mut self,
        reader: &mut PageReader<S>,
        root: &crate::bak_values::LobRoot,
    ) -> Result<Option<Vec<u8>>, Error> {
        let mut bytes = Vec::new();
        Ok(self.read_into(reader, root, &mut bytes)?.then_some(bytes))
    }

    fn read_into<S: bak_read::PageSource>(
        &mut self,
        reader: &mut PageReader<S>,
        root: &crate::bak_values::LobRoot,
        sink: &mut dyn Write,
    ) -> Result<bool, Error> {
        self.read_limited(reader, root, sink, MAX_CELL_BYTES)
    }

    fn read_large<S: bak_read::PageSource>(
        &mut self,
        reader: &mut PageReader<S>,
        root: &crate::bak_values::LobRoot,
        staging: &Path,
    ) -> Result<Option<SqlCell>, Error> {
        let mut sink = Spill {
            held: Vec::new(),
            file: None,
            staging,
            len: 0,
        };
        let read = self.read_limited(reader, root, &mut sink, crate::bak_lob::MAX_LOB_BYTES);
        let Spill {
            held, file, len, ..
        } = sink;
        if !read? {
            return Ok(None);
        }
        Ok(Some(match file {
            None => SqlCell::Binary(held),
            Some(file) => SqlCell::Large(LargeCell::Staged {
                file: file.into_inner().map_err(|e| Error::Io {
                    during: bak_direct::IoStep::CreateStaging,
                    source: e.into_error(),
                })?,
                len,
            }),
        }))
    }

    fn read_limited<S: bak_read::PageSource>(
        &mut self,
        reader: &mut PageReader<S>,
        root: &crate::bak_values::LobRoot,
        sink: &mut dyn Write,
        limit: u64,
    ) -> Result<bool, Error> {
        if self.units.is_none() {
            self.units = Some(LobUnits::load(reader, self.table)?);
        }
        let units = self
            .units
            .as_ref()
            .ok_or_else(|| inconsistent("the large-object units were not loaded"))?;
        Ok(read_lob(reader, units, root, sink, limit)?.is_some())
    }
}

struct Spill<'p> {
    held: Vec<u8>,
    file: Option<BufWriter<File>>,
    staging: &'p Path,
    len: u64,
}

impl Write for Spill<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let len = self.len.saturating_add(data.len() as u64);
        if self.file.is_none() && len > LARGE_VALUE_BYTES {
            let mut file = BufWriter::new(tempfile::tempfile_in(self.staging)?);
            file.write_all(&self.held)?;
            self.held = Vec::new();
            self.file = Some(file);
        }
        match self.file.as_mut() {
            Some(file) => file.write_all(data)?,
            None => self.held.extend_from_slice(data),
        }
        self.len = len;
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self.file.as_mut() {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

fn text_too_large(column: &str, len: Option<u64>) -> Error {
    let size = len.map_or_else(|| "more".to_owned(), |len| format!("{len}"));
    export(format!(
        "the column {column} holds a string of {size} bytes of UTF-16, more than the {} MiB of a string that the DT is written from",
        MAX_CELL_BYTES >> 20
    ))
}

fn scan_rows<S: bak_read::PageSource>(
    reader: &mut PageReader<S>,
    table: &TableDef,
    slack: Option<u64>,
    mut visit: impl FnMut(&mut PageReader<S>, &mut Lobs<'_>, Row) -> Result<(), Error>,
) -> Result<u64, Error> {
    let mut scan = table.scan_with(reader, RowOptions::default())?;
    let mut lobs = Lobs { table, units: None };
    let mut read = 0_u64;
    loop {
        let row = match scan.next(reader)? {
            None => break,
            Some(live) => table.row_of(&live)?,
        };
        read += 1;
        visit(reader, &mut lobs, row)?;
    }
    if let Some(catalog) = table.catalog_row_count()
        && catalog.abs_diff(read) > slack.unwrap_or(0)
    {
        let name = &table.name;
        return Err(match slack {
            None => inconsistent(&format!(
                "the table {name} has {read} rows on its pages and {catalog} in the catalog"
            )),
            Some(0) => not_replayed(format!(
                "the table {name} has {read} rows on its pages after the replay, and {catalog} by the catalog and the log"
            )),
            Some(slack) => not_replayed(format!(
                "the table {name} has {read} rows on its pages after the replay and {catalog} in the catalog, more than the {slack} rows the replayed log window changes"
            )),
        });
    }
    Ok(read)
}

fn cell_of<S: bak_read::PageSource>(
    reader: &mut PageReader<S>,
    lobs: &mut Lobs<'_>,
    ty: ColType,
    column: &str,
    value: Value,
    staging: Option<&Path>,
) -> Result<SqlCell, Error> {
    let other = || Error::Unsupported {
        reason: format!("the column {column} holds a value of another kind than its 1C type"),
    };
    Ok(match (ty, value) {
        (_, Value::Null) => SqlCell::Null,
        (ColType::L | ColType::B(_) | ColType::VB(_) | ColType::I, Value::Bytes(bytes)) => {
            SqlCell::Binary(bytes)
        }
        (ColType::I, Value::LobRef(root)) if staging.is_some() => {
            let staging = staging.ok_or_else(|| inconsistent("no staging directory"))?;
            lobs.read_large(reader, &root, staging)?
                .unwrap_or(SqlCell::Null)
        }
        (ColType::L | ColType::B(_) | ColType::VB(_) | ColType::I, Value::LobRef(root)) => {
            match lobs.read(reader, &root)? {
                None => SqlCell::Null,
                Some(bytes) => SqlCell::Binary(bytes),
            }
        }
        (ColType::NC(_) | ColType::NVC(_) | ColType::NT, Value::Text(text)) => SqlCell::Text(text),
        (ColType::NC(_) | ColType::NVC(_) | ColType::NT, Value::LobRef(root)) => {
            if let Some(len) = root.declared_size()
                && len > MAX_CELL_BYTES
            {
                return Err(text_too_large(column, Some(len)));
            }
            let read = match lobs.read(reader, &root) {
                Err(Error::Limit { what }) if what == crate::bak_lob::OVER_LIMIT => {
                    return Err(text_too_large(column, None));
                }
                read => read?,
            };
            match read {
                None => SqlCell::Null,
                Some(bytes) => {
                    let (units, rest) = bytes.as_chunks::<2>();
                    if !rest.is_empty() {
                        return Err(inconsistent("a large text of an odd number of bytes"));
                    }
                    let units: Vec<u16> =
                        units.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
                    SqlCell::Text(String::from_utf16(&units).map_err(|_| Error::Unsupported {
                        reason: format!("the column {column} holds text that is not UTF-16"),
                    })?)
                }
            }
        }
        (ColType::N(_, _), Value::Decimal(text)) => SqlCell::Decimal(text),
        (ColType::N(_, _), Value::I64(number)) => SqlCell::Decimal(number.to_string()),
        (ColType::DT, Value::DateTime(text)) => SqlCell::Date(text),
        _ => return Err(other()),
    })
}

fn integer(value: &Value) -> Result<Option<i64>, Error> {
    match value {
        Value::Null => Ok(None),
        Value::I64(number) => Ok(Some(*number)),
        Value::Decimal(text) => text
            .parse::<i64>()
            .map(Some)
            .map_err(|_| inconsistent("a number with a fraction where a whole number is expected")),
        _ => Err(inconsistent(
            "a value that is not a number where a number is expected",
        )),
    }
}

#[derive(Clone, Copy)]
struct Tables<'a> {
    index: &'a CatalogIndex,
    names: Names,
    replay: Option<&'a Replayed>,
}

impl Tables<'_> {
    fn slack(&self, table: &TableDef) -> Option<u64> {
        self.replay.map(|replayed| replayed.row_slack(table))
    }

    fn table(&self, name: &str) -> Result<TableDef, Error> {
        let table = self.found(name)?;
        let over = self.replay.map_or(0, |replayed| replayed.rows_over(&table));
        let Some(rows) = table.catalog_row_count().filter(|_| over != 0) else {
            return Ok(table);
        };
        let rows = rows.checked_add_signed(over).ok_or_else(|| {
            not_replayed(format!(
                "the log takes more rows off the table {name} than the catalog says it has"
            ))
        })?;
        Ok(table.with_catalog_row_count(Some(rows)))
    }

    fn found(&self, name: &str) -> Result<TableDef, Error> {
        match self.index.table(name) {
            Ok(table) => Ok(table),
            Err(bak_read::Error::NotFound { .. } | bak_read::Error::Unsupported(_))
                if self.names != Names::Exact =>
            {
                let wanted = name.to_lowercase();
                let found: Vec<&TableName> = self
                    .index
                    .tables()
                    .iter()
                    .filter(|table| {
                        table.schema_id == DBO_SCHEMA_ID && table.name.to_lowercase() == wanted
                    })
                    .collect();
                match found.as_slice() {
                    [only] => Ok(self.index.table(&only.name)?),
                    [] => Err(export(format!("the base has no table dbo.{name}"))),
                    _ => Err(Error::Unsupported {
                        reason: format!(
                            "the base has two tables whose names differ from dbo.{name} only in case"
                        ),
                    }),
                }
            }
            Err(bak_read::Error::NotFound { .. }) => {
                Err(export(format!("the base has no table dbo.{name}")))
            }
            Err(other) => Err(other.into()),
        }
    }

    fn column(&self, table: &TableDef, name: &str) -> Result<usize, Error> {
        let exact: Vec<usize> = (0..table.columns.len())
            .filter(|&i| table.columns.get(i).is_some_and(|c| c.name == name))
            .collect();
        let found: Vec<usize> = if exact.is_empty() && self.names != Names::Exact {
            (0..table.columns.len())
                .filter(|&i| {
                    table
                        .columns
                        .get(i)
                        .is_some_and(|c| c.name.eq_ignore_ascii_case(name))
                })
                .collect()
        } else {
            exact
        };
        match found.as_slice() {
            [only] => Ok(*only),
            [] => Err(export(format!(
                "the table dbo.{} has no column {name}",
                table.name
            ))),
            _ => Err(Error::Unsupported {
                reason: format!(
                    "the table dbo.{} has two columns whose names differ from {name} only in case",
                    table.name
                ),
            }),
        }
    }

    fn projected(&self, table: &TableDef, names: &[&str]) -> Result<TableDef, Error> {
        let keep = names
            .iter()
            .map(|name| self.column(table, name))
            .collect::<Result<Vec<_>, _>>()?;
        project(table, &keep)
    }
}

fn cell_rows_in<S: bak_read::PageSource>(
    reader: &mut PageReader<S>,
    tables: Tables<'_>,
    table: &str,
    columns: &[Column],
    staging: Option<&Path>,
    mut visit: impl FnMut(Vec<SqlCell>) -> Result<(), Error>,
) -> Result<u64, Error> {
    let names: Vec<&str> = columns.iter().map(|column| column.name.as_str()).collect();
    let table = tables.projected(&tables.table(table)?, &names)?;
    scan_rows(reader, &table, tables.slack(&table), |reader, lobs, row| {
        let mut cells = Vec::with_capacity(columns.len());
        for (column, value) in columns.iter().zip(row.values) {
            cells.push(cell_of(
                reader,
                lobs,
                column.ty,
                &column.name,
                value,
                staging,
            )?);
        }
        visit(cells)
    })
}

pub(crate) struct BackupSource<'a, S: bak_read::PageSource> {
    reader: &'a mut PageReader<S>,
    catalog: &'a Catalog,
    tables: Tables<'a>,
    names: Names,
    staging: &'a Path,
    schema_bytes: Option<Vec<u8>>,
    types: sql_catalog::ColumnTypes,
    pub(crate) failure: Option<Error>,
}

impl<'a, S: bak_read::PageSource> BackupSource<'a, S> {
    pub(crate) fn new(
        reader: &'a mut PageReader<S>,
        catalog: &'a Catalog,
        index: &'a CatalogIndex,
        names: Names,
        staging: &'a Path,
    ) -> BackupSource<'a, S> {
        BackupSource {
            reader,
            catalog,
            tables: Tables {
                index,
                names,
                replay: None,
            },
            names,
            staging,
            schema_bytes: None,
            types: sql_catalog::ColumnTypes::Current,
            failure: None,
        }
    }

    fn fail(&mut self, error: Error) -> sqlcmd::Error {
        let message = error.to_string();
        if self.failure.is_none() {
            self.failure = Some(error);
        }
        sqlcmd::Error::from_message(message)
    }

    fn step<T>(
        &mut self,
        step: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, sqlcmd::Error> {
        step(self).map_err(|error| self.fail(error))
    }

    fn table(&self, name: &str) -> Result<TableDef, Error> {
        self.tables.table(name)
    }

    fn column(&self, table: &TableDef, name: &str) -> Result<usize, Error> {
        self.tables.column(table, name)
    }

    fn projected(&self, table: &TableDef, names: &[&str]) -> Result<TableDef, Error> {
        self.tables.projected(table, names)
    }

    fn has_rows(&mut self, name: &str) -> Result<bool, Error> {
        let table = project(&self.table(name)?, &[])?;
        let mut scan = table.scan_with(self.reader, RowOptions::default())?;
        Ok(scan.next(self.reader)?.is_some())
    }

    fn count_rows(&mut self, name: &str) -> Result<u64, Error> {
        let table = project(&self.table(name)?, &[])?;
        let slack = self.tables.slack(&table);
        scan_rows(self.reader, &table, slack, |_, _, _| Ok(()))
    }

    fn cell_rows(
        &mut self,
        table: &str,
        columns: &[Column],
        visit: impl FnMut(Vec<SqlCell>) -> Result<(), Error>,
    ) -> Result<u64, Error> {
        cell_rows_in(self.reader, self.tables, table, columns, None, visit)
    }

    fn value_rows(
        &mut self,
        table: &str,
        columns: &[&str],
        mut visit: impl FnMut(Vec<Value>) -> Result<(), Error>,
    ) -> Result<u64, Error> {
        let table = self.projected(&self.table(table)?, columns)?;
        let slack = self.tables.slack(&table);
        scan_rows(self.reader, &table, slack, |reader, lobs, row| {
            let mut values = Vec::with_capacity(row.values.len());
            for value in row.values {
                values.push(match value {
                    Value::LobRef(root) => match lobs.read(reader, &root)? {
                        None => Value::Null,
                        Some(bytes) => Value::Bytes(bytes),
                    },
                    other => other,
                });
            }
            visit(values)
        })
    }

    fn write_system_rows<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        year_offset: i32,
        what: &str,
        write: impl FnOnce(
            &mut DtWriter<W>,
            &mut dyn FnMut(
                &mut dyn FnMut(Vec<ColumnValue>) -> Result<(), String>,
            ) -> Result<(), sql_users::Error>,
        ) -> Result<u64, sql_users::Error>,
    ) -> Result<u64, sqlcmd::Error> {
        let mut failure: Option<Error> = None;
        let mut rows = |consume: &mut dyn FnMut(Vec<ColumnValue>) -> Result<(), String>| {
            let mut refused: Option<String> = None;
            let scanned = self.cell_rows(&head.phys_name, &head.columns, |cells| {
                let mut values = Vec::with_capacity(cells.len());
                for (column, cell) in head.columns.iter().zip(cells) {
                    values.push(
                        crate::sql_values::convert_cell(column, cell, year_offset)
                            .map_err(|e| export(format!("{what}: {e}")))?,
                    );
                }
                consume(values).map_err(|text| {
                    refused = Some(text);
                    inconsistent("the writer refused a row")
                })
            });
            match (scanned, refused) {
                (_, Some(text)) => Err(sql_users::Error::Sql(crate::sql_rows::Error::Consumer(
                    text,
                ))),
                (Ok(_), None) => Ok(()),
                (Err(error), None) => {
                    let text = error.to_string();
                    failure = Some(error);
                    Err(sql_users::Error::Sql(crate::sql_rows::Error::Consumer(
                        text,
                    )))
                }
            }
        };
        let written = write(dt, &mut rows);
        match (written, failure) {
            (Ok(count), None) => Ok(count),
            (_, Some(failure)) => Err(self.fail(failure)),
            (Err(e), None) => Err(self.fail(export(format!("{what} export failed: {e}")))),
        }
    }

    fn read_schema(&mut self) -> Result<sql_schema_wire::SnapshotSchema, Error> {
        let limits = sql_schema_wire::Limits::default();
        let mut rows = Vec::new();
        self.value_rows("DBSCHEMA", &["SerializedData"], |mut values| {
            rows.push(values.pop().unwrap_or(Value::Null));
            Ok(())
        })?;
        let raw = match rows.as_slice() {
            [Value::Bytes(bytes)] => bytes.clone(),
            [_] => return Err(export("DBSchema.SerializedData is NULL or not binary")),
            _ => {
                return Err(export(format!(
                    "the table DBSchema has {} rows, and one is expected",
                    rows.len()
                )));
            }
        };
        if raw.len() > limits.max_schema_bytes {
            return Err(Error::Limit {
                what: "the schema of the base is larger than 16 MiB".to_owned(),
            });
        }
        let year_table = self.table("_YearOffset")?;
        let year_offset =
            bak_config_source::read_year_offset_in(self.reader, &year_table, self.names)?;
        if !(0..=9999).contains(&year_offset) {
            return Err(export(format!(
                "the year offset {year_offset} is out of range"
            )));
        }
        let schema = ibschema::logical::LogicalSchema::from_text(&raw)
            .map_err(|e| export(format!("invalid logical schema: {e}")))?;
        self.schema_bytes = Some(raw.clone());
        Ok(sql_schema_wire::SnapshotSchema {
            schema,
            year_offset,
            raw_bytes: raw,
        })
    }

    fn read_schema_storage(
        &mut self,
        actual: &[sql_catalog::SqlColumn],
    ) -> Result<Vec<sql_schema_storage::RawRow>, Error> {
        let limits = sql_schema_storage::Limits::default();
        let ordered = sql_schema_storage::validate_catalog(actual)
            .map_err(|e| export(format!("SchemaStorage catalog: {e}")))?;
        let names: Vec<&str> = ordered.iter().map(|column| column.name.as_str()).collect();
        let mut rows = Vec::new();
        self.value_rows("SchemaStorage", &names, |values| {
            if rows.len() >= limits.max_rows {
                return Err(Error::Limit {
                    what: "rows of SchemaStorage".to_owned(),
                });
            }
            let [id, status, current, created, dropped] = values.as_slice() else {
                return Err(inconsistent(
                    "a SchemaStorage row has another number of cells",
                ));
            };
            let number = |value: &Value| {
                integer(value)?.ok_or_else(|| export("a NULL number in SchemaStorage"))
            };
            let bytes = |value: &Value| match value {
                Value::Bytes(bytes) if bytes.len() <= limits.max_schema_bytes => Ok(bytes.clone()),
                Value::Bytes(_) => Err(Error::Limit {
                    what: "a schema of SchemaStorage is larger than 16 MiB".to_owned(),
                }),
                _ => Err(export("a NULL or non-binary schema in SchemaStorage")),
            };
            rows.push(sql_schema_storage::RawRow {
                schema_id: number(id)?,
                status: number(status)?,
                current_schema: bytes(current)?,
                new_gen_created: bytes(created)?,
                new_gen_dropped: bytes(dropped)?,
            });
            Ok(())
        })?;
        Ok(rows)
    }

    fn read_support(
        &mut self,
        has_extension_storage: bool,
        compromised_table: bool,
        config_cas_tables: bool,
    ) -> Result<sql_support::PublicSupportPresence, Error> {
        let flag = |present: bool| u8::from(present);
        let users = flag(self.has_rows("V8USERS")?);
        let params = self.table("Params")?;
        let file_name = self.column(&params, "FileName")?;
        let params = project(&params, &[file_name])?;
        let mut legacy_users = false;
        let slack = self.tables.slack(&params);
        scan_rows(self.reader, &params, slack, |_, _, row| {
            if let Some(Value::Text(name)) = row.values.first()
                && name.trim_end_matches(' ').to_lowercase() == "users.usr"
            {
                legacy_users = true;
            }
            Ok(())
        })?;
        let policies = flag(self.has_rows("V8USERPWDPLCS")?);
        let compromised = flag(compromised_table && self.has_rows("V8CMSDPWDS")?);
        let auth_keys = flag(self.has_rows("V8USERSMATKEYS")?);
        let storage_content = flag(self.has_rows("BinaryDataStorageContent")?);
        let storage_version = flag(self.has_rows("BinaryDataStorageVersion")?);
        let external_stores = flag(self.has_rows("ExternalBinDataStrgsList")?);
        let external_blobs = flag(self.has_rows("ExternalBinDataStrgsBList")?);
        let config_cas = flag(config_cas_tables && self.has_rows("ConfigCAS")?);
        let config_cas_save = flag(config_cas_tables && self.has_rows("ConfigCASSave")?);
        let schema_unstable = flag(!self.schema_is_stable()?);
        let mut versions: Vec<(Option<i64>, Option<i64>)> = Vec::new();
        self.value_rows(
            "IBVersion",
            &["IBVersion", "PlatformVersionReq"],
            |values| {
                let [version, required] = values.as_slice() else {
                    return Err(inconsistent("an IBVersion row has another number of cells"));
                };
                versions.push((integer(version)?, integer(required)?));
                Ok(())
            },
        )?;
        versions.sort();
        let first = versions.first().copied();
        let rows = i64::try_from(versions.len()).unwrap_or(i64::MAX);
        let version_unverified = flag(!sql_support::public_ib_version(
            rows,
            first.and_then(|(version, _)| version),
            first.and_then(|(_, required)| required),
        ));
        let flags = Flags {
            users,
            legacy_users: flag(legacy_users),
            policies,
            compromised,
            auth_keys,
            storage_content,
            storage_version,
            external_stores,
            external_blobs,
            config_cas,
            config_cas_save,
            schema_unstable,
            version_unverified,
            ib_version_rows: i64::try_from(versions.len()).ok(),
            ib_version: first.and_then(|(version, _)| version),
            platform_version_req: first.and_then(|(_, required)| required),
        };
        match sql_support::support_findings_public(flags, has_extension_storage) {
            Ok(Ok(presence)) => Ok(presence),
            Ok(Err(found)) => Err(export(format!("system data check failed: {found}"))),
            Err(other) => Err(export(format!("system data check failed: {other}"))),
        }
    }

    fn schema_is_stable(&mut self) -> Result<bool, Error> {
        let schema = match &self.schema_bytes {
            Some(bytes) => bytes.clone(),
            None => return Ok(false),
        };
        let mut rows = 0_u64;
        let mut stable = false;
        self.value_rows(
            "SchemaStorage",
            &[
                "SchemaID",
                "Status",
                "CurrentSchema",
                "NewGenCreated",
                "NewGenDropped",
            ],
            |values| {
                rows += 1;
                if let [
                    id,
                    status,
                    Value::Bytes(current),
                    Value::Bytes(created),
                    Value::Bytes(dropped),
                ] = values.as_slice()
                    && integer(id)? == Some(0)
                    && integer(status)? == Some(100)
                    && *current == schema
                    && created.as_slice() == EMPTY_GENERATION
                    && dropped.as_slice() == EMPTY_GENERATION
                {
                    stable = true;
                }
                Ok(())
            },
        )?;
        let schemas = self.count_rows("DBSchema")?;
        Ok(rows == 1 && schemas == 1 && stable)
    }
}

impl<S: bak_read::PageSource + Send> DtSource for BackupSource<'_, S> {
    const SQL: &'static str = "";

    fn schema(&mut self) -> Result<sql_schema_wire::SnapshotSchema, sqlcmd::Error> {
        self.step(Self::read_schema)
    }

    fn inventory(&mut self) -> Result<Vec<String>, sqlcmd::Error> {
        self.step(|source| {
            let mut names = Vec::new();
            for table in source.tables.index.tables() {
                if table.schema_id == SYS_SCHEMA_ID {
                    continue;
                }
                if table.schema_id != DBO_SCHEMA_ID {
                    return Err(Error::Unsupported {
                        reason: "the base has a user table outside the schema dbo".to_owned(),
                    });
                }
                names.push(table.name.clone());
            }
            if names.is_empty() || names.len() > sql_inventory::Limits::default().max_tables {
                return Err(export("the base has no user tables or too many"));
            }
            names.sort_by_key(|name| name.to_lowercase());
            Ok(names)
        })
    }

    fn storage_count(&mut self) -> Result<u64, sqlcmd::Error> {
        self.step(|source| {
            let table = source.table("BINARYDATA")?;
            match table.catalog_row_count() {
                Some(rows) if rows > 0 && source.tables.slack(&table).unwrap_or(0) == 0 => Ok(rows),
                _ => source.count_rows("BINARYDATA"),
            }
        })
    }

    fn catalog(&mut self, table: &str) -> Result<Vec<sql_catalog::SqlColumn>, sqlcmd::Error> {
        self.step(|source| {
            Ok(source
                .table(table)?
                .columns
                .iter()
                .map(sql_column)
                .collect())
        })
    }

    fn schema_storage(
        &mut self,
        actual: &[sql_catalog::SqlColumn],
    ) -> Result<Vec<sql_schema_storage::RawRow>, sqlcmd::Error> {
        self.step(|source| source.read_schema_storage(actual))
    }

    fn support(
        &mut self,
        has_extension_storage: bool,
        compromised_table: bool,
        config_cas_tables: bool,
    ) -> Result<sql_support::PublicSupportPresence, sqlcmd::Error> {
        self.step(|source| {
            source.read_support(has_extension_storage, compromised_table, config_cas_tables)
        })
    }

    fn column_types(&mut self, types: sql_catalog::ColumnTypes) {
        self.types = types;
    }

    fn extensions_ngs(&mut self, tables: &[&str]) -> Result<Vec<String>, sqlcmd::Error> {
        self.step(|source| {
            let mut nonempty = Vec::new();
            for table in tables {
                if source.has_rows(table)? {
                    nonempty.push((*table).to_owned());
                }
            }
            nonempty.sort_unstable_by_key(|name| name.to_ascii_lowercase());
            Ok(nonempty)
        })
    }

    fn config(
        &mut self,
        builder: sql_config_spool::Builder,
    ) -> Result<sql_config_spool::Spool, sqlcmd::Error> {
        let options = bak_config_source::Options {
            single_part: self.types == sql_catalog::ColumnTypes::Format82,
            ..bak_config_source::Options::default()
        };
        self.step(|source| {
            let tables =
                bak_config_source::locate_tables_in(source.reader, source.catalog, source.names)?;
            let staged = bak_config_source::stage_config_with(
                source.reader,
                &tables,
                source.staging,
                &options,
                |_| Ok(builder),
            )?;
            Ok(staged.spool)
        })
    }

    fn catalog_batch(
        &mut self,
        tables: &[&str],
    ) -> Result<Vec<sql_catalog::TableCatalog>, sqlcmd::Error> {
        self.step(|source| {
            tables
                .iter()
                .map(|name| {
                    Ok(sql_catalog::TableCatalog {
                        pages: 0,
                        columns: source.table(name)?.columns.iter().map(sql_column).collect(),
                    })
                })
                .collect()
        })
    }

    fn storage_spool(
        &mut self,
        storage: &sql_catalog::TableCatalog,
        count: u64,
        memory: &SqlMemory,
    ) -> Result<sql_blob::Spool, sqlcmd::Error> {
        self.step(|source| {
            let columns = crate::sql_server::storage_columns(&storage.columns)
                .map_err(|e| export(format!("binary storage: {e}")))?;
            let names: Vec<String> = columns
                .iter()
                .map(|quoted| {
                    quoted
                        .trim_start_matches('[')
                        .trim_end_matches(']')
                        .replace("]]", "]")
                })
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut builder = sql_blob::SpoolBuilder::new(source.staging, count, &memory.ledger)
                .map_err(|e| export(format!("binary storage: {e}")))?;
            let number = |value: &Value| -> Result<u64, Error> {
                integer(value)?
                    .and_then(|number| u64::try_from(number).ok())
                    .ok_or_else(|| export("binary storage: invalid nonnegative storage number"))
            };
            let table = source.projected(&source.table("BINARYDATA")?, &names)?;
            let slack = source.tables.slack(&table);
            let rows = scan_rows(source.reader, &table, slack, |reader, lobs, row| {
                if builder.check_room().is_err() {
                    return Ok(());
                }
                let [Value::Bytes(key), offset, part, data] = row.values.as_slice() else {
                    return Err(export("binary storage: a row without a key"));
                };
                let key: [u8; 16] = key
                    .as_slice()
                    .try_into()
                    .map_err(|_| export("binary storage: invalid storage key"))?;
                let (offset, part) = (number(offset)?, number(part)?);
                let taken = builder.push_streamed(key, offset, part, |sink| match data {
                    Value::Bytes(bytes) => sink
                        .write_all(bytes)
                        .map(|()| true)
                        .map_err(|e| export(format!("binary storage: {e}"))),
                    Value::LobRef(root) => {
                        lobs.read_limited(reader, root, sink, crate::bak_lob::MAX_LOB_BYTES)
                    }
                    _ => Ok(false),
                });
                match taken {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(export("binary storage: a NULL payload")),
                    Err(sql_blob::StreamFailure::Fill(error)) => Err(error),
                    Err(sql_blob::StreamFailure::Spool(text)) => {
                        Err(export(format!("binary storage: {text}")))
                    }
                }
            })?;
            builder
                .finish(rows)
                .map_err(|e| export(format!("binary storage: {e}")))
        })
    }

    fn write_folder<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        actual: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, sqlcmd::Error> {
        let columns = sql_folder::folder_columns(head, self.types)
            .map_err(|e| sqlcmd::Error::from_message(format!("folder export failed: {e}")))?;
        let rows =
            self.step(|source| Folder::stage(source, &head.phys_name, &columns, year_offset))?;
        let mut rows = rows;
        let written = sql_folder::write_folder_rows(dt, head, actual, self.types, |_, consume| {
            rows.replay(consume)
                .map_err(|e| sql_folder::Error::Sql(crate::sql_rows::Error::Consumer(e)))
        });
        match written {
            Ok(count) => Ok(count),
            Err(e) => {
                let failure = rows.failure.take();
                Err(match failure {
                    Some(failure) => self.fail(failure),
                    None => self.fail(export(format!("folder export failed: {e}"))),
                })
            }
        }
    }

    fn users_email_count(&mut self) -> Result<u64, sqlcmd::Error> {
        self.step(|source| {
            let mut count = 0_u64;
            source.value_rows("V8USERS", &["Email"], |values| {
                if let Some(Value::Text(address)) = values.first()
                    && !address.is_empty()
                {
                    count += 1;
                }
                Ok(())
            })?;
            Ok(count)
        })
    }

    fn write_users<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        _columns: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, sqlcmd::Error> {
        self.write_system_rows(dt, head, year_offset, "users", |dt, rows| {
            sql_users::write_user_values(dt, head, year_offset, head.source.clone(), rows)
        })
    }

    fn write_password_policies<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        _columns: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, sqlcmd::Error> {
        self.write_system_rows(dt, head, year_offset, "password policies", |dt, rows| {
            sql_users::write_policy_values(dt, head, rows)
        })
    }

    fn write_tables<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        heads: &[TableHead],
        _catalogs: &[sql_catalog::TableCatalog],
        section: Section,
        year_offset: i32,
        resolve: &mut Resolve<'_>,
    ) -> Result<u64, sqlcmd::Error> {
        let tables = self.tables;
        let staging = self.staging;
        let reader = &mut *self.reader;
        let written = std::thread::scope(|scope| {
            let (rows_out, rows_in) = mpsc::sync_channel::<Rows>(ROWS_IN_FLIGHT);
            let pages = std::thread::Builder::new()
                .name("dt-pages".into())
                .spawn_scoped(scope, move || {
                    read_tables(reader, tables, heads, staging, &rows_out)
                });
            let pages = match pages {
                Ok(pages) => pages,
                Err(source) => {
                    return Err(Error::Io {
                        during: bak_direct::IoStep::CreateStaging,
                        source,
                    });
                }
            };
            let written = write_read_tables(dt, heads, section, year_offset, resolve, rows_in);
            pages
                .join()
                .map_err(|_| inconsistent("the reader of the pages stopped"))?;
            Ok(written)
        });
        match written {
            Ok(Ok(rows)) => Ok(rows),
            Ok(Err(failure)) | Err(failure) => Err(self.fail(failure)),
        }
    }
}

enum Rows {
    Batch(Vec<Vec<SqlCell>>),
    End(Result<u64, Error>),
}

const ROWS_IN_FLIGHT: usize = 4;
const BATCH_ROWS: usize = 256;
const BATCH_BYTES: usize = 1 << 20;

fn cell_bytes(cell: &SqlCell) -> usize {
    std::mem::size_of::<SqlCell>()
        + match cell {
            SqlCell::Binary(bytes) => bytes.len(),
            SqlCell::Text(text) | SqlCell::Decimal(text) | SqlCell::Date(text) => text.len(),
            SqlCell::Null | SqlCell::Large(_) => 0,
        }
}

fn read_tables<S: bak_read::PageSource>(
    reader: &mut PageReader<S>,
    tables: Tables<'_>,
    heads: &[TableHead],
    staging: &Path,
    out: &mpsc::SyncSender<Rows>,
) {
    for head in heads {
        let mut batch = Vec::new();
        let mut bytes = 0_usize;
        let read = cell_rows_in(
            reader,
            tables,
            &head.phys_name,
            &head.columns,
            Some(staging),
            |cells| {
                bytes = bytes.saturating_add(cells.iter().map(cell_bytes).sum());
                batch.push(cells);
                if batch.len() >= BATCH_ROWS || bytes >= BATCH_BYTES {
                    bytes = 0;
                    out.send(Rows::Batch(std::mem::take(&mut batch)))
                        .map_err(|_| inconsistent("the writer of the DT stopped"))?;
                }
                Ok(())
            },
        );
        if !batch.is_empty() && out.send(Rows::Batch(batch)).is_err() {
            return;
        }
        let ended = read.is_ok();
        if out.send(Rows::End(read)).is_err() || !ended {
            return;
        }
    }
}

fn write_read_tables<W: Write>(
    dt: &mut DtWriter<W>,
    heads: &[TableHead],
    section: Section,
    year_offset: i32,
    resolve: &mut Resolve<'_>,
    rows_in: mpsc::Receiver<Rows>,
) -> Result<u64, Error> {
    let mut rows = 0_u64;
    for (index, head) in heads.iter().enumerate() {
        let mut failure: Option<Error> = None;
        let written = sql_dt::write_cell_table(dt, head, year_offset, resolve, |sink| {
            loop {
                match rows_in.recv() {
                    Ok(Rows::Batch(batch)) => {
                        for cells in batch {
                            sink(cells)?;
                        }
                    }
                    Ok(Rows::End(Ok(_))) => return Ok(()),
                    Ok(Rows::End(Err(error))) => {
                        let text = error.to_string();
                        failure = Some(error);
                        return Err(text);
                    }
                    Err(_) => {
                        let error = inconsistent("the reader of the pages stopped");
                        let text = error.to_string();
                        failure = Some(error);
                        return Err(text);
                    }
                }
            }
        });
        let count = match written {
            Ok(count) => count,
            Err(e) => {
                let what = match section {
                    Section::Main => format!(
                        "table {} of {} ({}): {e}",
                        index + 1,
                        heads.len(),
                        head.phys_name
                    ),
                    Section::Extension => format!(
                        "extension table {} of {} ({}): {e}",
                        index + 1,
                        heads.len(),
                        head.phys_name
                    ),
                };
                return Err(match failure {
                    Some(Error::Export { .. }) | None => export(what),
                    Some(other) => other,
                });
            }
        };
        rows = rows
            .checked_add(count)
            .ok_or_else(|| export("data row count overflow"))?;
    }
    Ok(rows)
}

struct Folder {
    rows: Vec<StagedPart>,
    file: File,
    failure: Option<Error>,
}

struct StagedPart {
    name: String,
    part: i64,
    values: Vec<ColumnValue>,
    data: Option<(u64, u64)>,
}

const FOLDER_DATA: usize = 5;
const FOLDER_PART: usize = 6;

impl Folder {
    fn stage<S: bak_read::PageSource>(
        source: &mut BackupSource<'_, S>,
        table: &str,
        columns: &[Column],
        year_offset: i32,
    ) -> Result<Folder, Error> {
        let mut file = tempfile::tempfile_in(source.staging).map_err(|source| Error::Io {
            during: bak_direct::IoStep::CreateStaging,
            source,
        })?;
        let mut writer = BufWriter::new(&mut file);
        let mut at = 0_u64;
        let mut rows = Vec::new();
        source.cell_rows(table, columns, |cells| {
            let mut values = Vec::with_capacity(cells.len());
            for (column, cell) in columns.iter().zip(cells) {
                values.push(
                    crate::sql_values::convert_cell(column, cell, year_offset)
                        .map_err(|e| export(format!("folder {table}: {e}")))?,
                );
            }
            let name = match values.first() {
                Some(ColumnValue::Str(name)) => name.clone(),
                _ => String::new(),
            };
            let part = match values.get(FOLDER_PART) {
                Some(ColumnValue::Number(number)) => {
                    number.to_string().parse::<i64>().unwrap_or(i64::MIN)
                }
                _ => i64::MIN,
            };
            let data = match values.get_mut(FOLDER_DATA) {
                Some(slot @ ColumnValue::Bytes(_)) => {
                    let ColumnValue::Bytes(bytes) = std::mem::replace(slot, ColumnValue::Null)
                    else {
                        return Err(inconsistent("a folder row lost its data"));
                    };
                    writer.write_all(&bytes).map_err(|source| Error::Io {
                        during: bak_direct::IoStep::CreateStaging,
                        source,
                    })?;
                    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                    let place = (at, len);
                    at = at.saturating_add(len);
                    Some(place)
                }
                _ => None,
            };
            rows.push(StagedPart {
                name,
                part,
                values,
                data,
            });
            Ok(())
        })?;
        writer.flush().map_err(|source| Error::Io {
            during: bak_direct::IoStep::CreateStaging,
            source,
        })?;
        drop(writer);
        rows.sort_by(|a, b| match compare_names(&a.name, &b.name) {
            Ordering::Equal => a.part.cmp(&b.part),
            other => other,
        });
        Ok(Folder {
            rows,
            file,
            failure: None,
        })
    }

    fn replay(
        &mut self,
        consume: &mut dyn FnMut(Vec<ColumnValue>) -> Result<(), String>,
    ) -> Result<(), String> {
        for row in std::mem::take(&mut self.rows) {
            let mut values = row.values;
            if let Some((at, len)) = row.data {
                let mut bytes =
                    vec![0_u8; usize::try_from(len).map_err(|_| "folder part too large")?];
                let read = self
                    .file
                    .seek(SeekFrom::Start(at))
                    .and_then(|_| self.file.read_exact(&mut bytes));
                if let Err(source) = read {
                    let text = source.to_string();
                    self.failure = Some(Error::Io {
                        during: bak_direct::IoStep::CreateStaging,
                        source,
                    });
                    return Err(text);
                }
                if let Some(slot) = values.get_mut(FOLDER_DATA) {
                    *slot = ColumnValue::Bytes(bytes);
                }
            }
            consume(values)?;
        }
        Ok(())
    }
}
