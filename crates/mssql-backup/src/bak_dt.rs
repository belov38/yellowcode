use std::{
    cell::RefCell,
    cmp::Ordering,
    fs::File,
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};

use dtfile::{DtWriter, TableHead};
use ibschema::{
    columns::{ColType, Column},
    values::ColumnValue,
};

use crate::{
    bak_catalog::{Catalog, CatalogIndex, DBO_SCHEMA_ID, TableName},
    bak_config_source::{self, Names, compare_names},
    bak_direct::{self, Error},
    bak_idle,
    bak_lob::{LobUnits, read_lob},
    bak_read::{self, PageReader},
    bak_table::{Row, RowOptions, TableDef},
    bak_values::{SqlType, Value},
    config_cf::CfOptions,
    sql_blob, sql_catalog, sql_config_spool, sql_dt, sql_folder, sql_inventory, sql_schema_storage,
    sql_schema_wire,
    sql_support::{self, Flags},
    sql_users,
    sql_values::SqlCell,
    sqlcmd::{
        self, DtOptions, DtReport, SqlMemory,
        export::{DtSource, Resolve, Section},
    },
};

const MAX_CELL_BYTES: u64 = 64 * 1024 * 1024;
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
}

pub fn convert_dt_direct(
    source: &Path,
    output: &Path,
    options: DtOptions,
    memory: &SqlMemory,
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
    let direct = bak_idle::idle_options(CfOptions::default());
    let mut opened = bak_direct::open_streams(file, container, file_bytes, &direct)?;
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
    let gated = match opened.gate(&direct, bak_idle::idle_gate(&refused)) {
        Ok(gated) => gated,
        Err(Error::Gate(refusal)) => {
            return Err(match refused.into_inner() {
                Some(scope) => Error::Scope(scope),
                None => Error::Gate(refusal),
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
        if self.units.is_none() {
            self.units = Some(LobUnits::load(reader, self.table)?);
        }
        let units = self
            .units
            .as_ref()
            .ok_or_else(|| inconsistent("the large-object units were not loaded"))?;
        let mut bytes = Vec::new();
        match read_lob(reader, units, root, &mut bytes, MAX_CELL_BYTES)? {
            None => Ok(None),
            Some(_) => Ok(Some(bytes)),
        }
    }
}

fn scan_rows<S: bak_read::PageSource>(
    reader: &mut PageReader<S>,
    table: &TableDef,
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
        && catalog != read
    {
        return Err(inconsistent(&format!(
            "the table {} has {read} rows on its pages and {catalog} in the catalog",
            table.name
        )));
    }
    Ok(read)
}

fn cell_of<S: bak_read::PageSource>(
    reader: &mut PageReader<S>,
    lobs: &mut Lobs<'_>,
    ty: ColType,
    column: &str,
    value: Value,
) -> Result<SqlCell, Error> {
    let other = || Error::Unsupported {
        reason: format!("the column {column} holds a value of another kind than its 1C type"),
    };
    Ok(match (ty, value) {
        (_, Value::Null) => SqlCell::Null,
        (ColType::L | ColType::B(_) | ColType::VB(_) | ColType::I, Value::Bytes(bytes)) => {
            SqlCell::Binary(bytes)
        }
        (ColType::L | ColType::B(_) | ColType::VB(_) | ColType::I, Value::LobRef(root)) => {
            match lobs.read(reader, &root)? {
                None => SqlCell::Null,
                Some(bytes) => SqlCell::Binary(bytes),
            }
        }
        (ColType::NC(_) | ColType::NVC(_) | ColType::NT, Value::Text(text)) => SqlCell::Text(text),
        (ColType::NC(_) | ColType::NVC(_) | ColType::NT, Value::LobRef(root)) => {
            match lobs.read(reader, &root)? {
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

pub(crate) struct BackupSource<'a, S: bak_read::PageSource> {
    reader: &'a mut PageReader<S>,
    catalog: &'a Catalog,
    index: &'a CatalogIndex,
    names: Names,
    staging: &'a Path,
    schema_bytes: Option<Vec<u8>>,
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
            index,
            names,
            staging,
            schema_bytes: None,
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

    fn has_rows(&mut self, name: &str) -> Result<bool, Error> {
        let table = project(&self.table(name)?, &[])?;
        let mut scan = table.scan_with(self.reader, RowOptions::default())?;
        Ok(scan.next(self.reader)?.is_some())
    }

    fn count_rows(&mut self, name: &str) -> Result<u64, Error> {
        let table = project(&self.table(name)?, &[])?;
        scan_rows(self.reader, &table, |_, _, _| Ok(()))
    }

    fn cell_rows(
        &mut self,
        table: &str,
        columns: &[Column],
        mut visit: impl FnMut(Vec<SqlCell>) -> Result<(), Error>,
    ) -> Result<u64, Error> {
        let names: Vec<&str> = columns.iter().map(|column| column.name.as_str()).collect();
        let table = self.projected(&self.table(table)?, &names)?;
        scan_rows(self.reader, &table, |reader, lobs, row| {
            let mut cells = Vec::with_capacity(columns.len());
            for (column, value) in columns.iter().zip(row.values) {
                cells.push(cell_of(reader, lobs, column.ty, &column.name, value)?);
            }
            visit(cells)
        })
    }

    fn value_rows(
        &mut self,
        table: &str,
        columns: &[&str],
        mut visit: impl FnMut(Vec<Value>) -> Result<(), Error>,
    ) -> Result<u64, Error> {
        let table = self.projected(&self.table(table)?, columns)?;
        scan_rows(self.reader, &table, |reader, lobs, row| {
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
    ) -> Result<sql_support::PublicSupportPresence, Error> {
        let flag = |present: bool| u8::from(present);
        let users = flag(self.has_rows("V8USERS")?);
        let params = self.table("Params")?;
        let file_name = self.column(&params, "FileName")?;
        let params = project(&params, &[file_name])?;
        let mut legacy_users = false;
        scan_rows(self.reader, &params, |_, _, row| {
            if let Some(Value::Text(name)) = row.values.first()
                && name.trim_end_matches(' ').to_lowercase() == "users.usr"
            {
                legacy_users = true;
            }
            Ok(())
        })?;
        let policies = flag(self.has_rows("V8USERPWDPLCS")?);
        let compromised = flag(self.has_rows("V8CMSDPWDS")?);
        let auth_keys = flag(self.has_rows("V8USERSMATKEYS")?);
        let storage_content = flag(self.has_rows("BinaryDataStorageContent")?);
        let storage_version = flag(self.has_rows("BinaryDataStorageVersion")?);
        let external_stores = flag(self.has_rows("ExternalBinDataStrgsList")?);
        let external_blobs = flag(self.has_rows("ExternalBinDataStrgsBList")?);
        let config_cas = flag(self.has_rows("ConfigCAS")?);
        let config_cas_save = flag(self.has_rows("ConfigCASSave")?);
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
        let version_unverified = flag(
            !(versions.len() == 1
                && first
                    == Some((
                        Some(sql_support::VERIFIED_IB_VERSION.0),
                        Some(sql_support::VERIFIED_IB_VERSION.1),
                    ))),
        );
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

impl<S: bak_read::PageSource> DtSource for BackupSource<'_, S> {
    const SQL: &'static str = "";

    fn schema(&mut self) -> Result<sql_schema_wire::SnapshotSchema, sqlcmd::Error> {
        self.step(Self::read_schema)
    }

    fn inventory(&mut self) -> Result<Vec<String>, sqlcmd::Error> {
        self.step(|source| {
            let mut names = Vec::new();
            for table in source.index.tables() {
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
        self.step(|source| source.count_rows("BINARYDATA"))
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
    ) -> Result<sql_support::PublicSupportPresence, sqlcmd::Error> {
        self.step(|source| source.read_support(has_extension_storage))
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
        self.step(|source| {
            let tables =
                bak_config_source::locate_tables_in(source.reader, source.catalog, source.names)?;
            let staged = bak_config_source::stage_config_with(
                source.reader,
                &tables,
                source.staging,
                &bak_config_source::Options::default(),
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
            let rows = source.value_rows("BINARYDATA", &names, |values| {
                builder
                    .check_room()
                    .map_err(|e| export(format!("binary storage: {e}")))?;
                let [Value::Bytes(key), offset, part, data] = values.as_slice() else {
                    return Err(export("binary storage: a row without a key"));
                };
                let key: [u8; 16] = key
                    .as_slice()
                    .try_into()
                    .map_err(|_| export("binary storage: invalid storage key"))?;
                let Value::Bytes(data) = data else {
                    return Err(export("binary storage: a NULL payload"));
                };
                builder
                    .push(sql_blob::BlobPart {
                        key,
                        offset: number(offset)?,
                        number: number(part)?,
                        data: data.clone(),
                    })
                    .map_err(|e| export(format!("binary storage: {e}")))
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
        let columns = sql_folder::source_columns(head)
            .map_err(|e| sqlcmd::Error::from_message(format!("folder export failed: {e}")))?;
        let rows =
            self.step(|source| Folder::stage(source, &head.phys_name, &columns, year_offset))?;
        let mut rows = rows;
        let written = sql_folder::write_folder_rows(dt, head, actual, |_, consume| {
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
        let mut rows: Vec<Vec<ColumnValue>> = Vec::new();
        self.step(|source| {
            source.cell_rows(&head.phys_name, &head.columns, |cells| {
                let mut values = Vec::with_capacity(cells.len());
                for (column, cell) in head.columns.iter().zip(cells) {
                    values.push(
                        crate::sql_values::convert_cell(column, cell, year_offset)
                            .map_err(|e| export(format!("users: {e}")))?,
                    );
                }
                rows.push(values);
                Ok(())
            })
        })?;
        sql_users::write_user_values(dt, head, year_offset, head.source.clone(), |consume| {
            for values in rows {
                consume(values)
                    .map_err(|e| sql_users::Error::Sql(crate::sql_rows::Error::Consumer(e)))?;
            }
            Ok(())
        })
        .map_err(|e| self.fail(export(format!("users export failed: {e}"))))
    }

    fn write_password_policies<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        _columns: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, sqlcmd::Error> {
        let mut rows: Vec<Vec<ColumnValue>> = Vec::new();
        self.step(|source| {
            source.cell_rows(&head.phys_name, &head.columns, |cells| {
                let mut values = Vec::with_capacity(cells.len());
                for (column, cell) in head.columns.iter().zip(cells) {
                    values.push(
                        crate::sql_values::convert_cell(column, cell, year_offset)
                            .map_err(|e| export(format!("password policies: {e}")))?,
                    );
                }
                rows.push(values);
                Ok(())
            })
        })?;
        sql_users::write_policy_values(dt, head, |consume| {
            for values in rows {
                consume(values)
                    .map_err(|e| sql_users::Error::Sql(crate::sql_rows::Error::Consumer(e)))?;
            }
            Ok(())
        })
        .map_err(|e| self.fail(export(format!("password policies export failed: {e}"))))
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
        let mut rows = 0_u64;
        for (index, head) in heads.iter().enumerate() {
            let mut failure: Option<Error> = None;
            let written = sql_dt::write_cell_table(dt, head, year_offset, resolve, |sink| {
                let result = self.cell_rows(&head.phys_name, &head.columns, |cells| {
                    sink(cells).map_err(export)
                });
                result.map(drop).map_err(|error| {
                    let text = error.to_string();
                    failure = Some(error);
                    text
                })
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
                    return Err(self.fail(match failure {
                        Some(Error::Export { .. }) | None => export(what),
                        Some(other) => other,
                    }));
                }
            };
            rows = rows
                .checked_add(count)
                .ok_or_else(|| sqlcmd::Error::from_message("data row count overflow"))?;
        }
        Ok(rows)
    }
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
