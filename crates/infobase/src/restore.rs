use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use brace::binary::{BinNode, ReadLimits};
use dtfile::container::{DtVersion, inflate_reader, read_header};
use dtfile::elements::RawReader;
use dtfile::{DtReader, Event, Source, TableHead};
use ibschema::columns::ColType;
use ibschema::logical::LogicalSchema;
use ibschema::values::ColumnValue;
use onecd::{BlobVal, Database, FieldType, Locking, Numeric, Row, SyncMode, TableDescr, Value};
use sha2::{Digest, Sha256};

use crate::colval::col_type_of;
use crate::physical::old_indexes::{HASH_COLUMN, separation_hash, separators_in_hash};
use crate::physical::{NameCase, descrs, descrs_of};
use crate::raw::FolderFile;
use crate::seed::seed;
use crate::{Error, Infobase, OpenMode, OpenOptions, Result, SchemaCheck, Warning, folder};

mod extensions;
mod fit;
mod ibcmd;
mod users;

pub use fit::{Decision, FitOptions, ReducedIndexes, TablePlan, plan_dt};

const SYSTEM: [&str; 14] = [
    "IBVERSION",
    "CONFIG",
    "CONFIGSAVE",
    "PARAMS",
    "FILES",
    "DEPOTFILES",
    "CONFIGCAS",
    "CONFIGCASSAVE",
    "DBSCHEMA",
    "SCHEMASTORAGE",
    "V8USERS",
    "V8USERSMATKEYS",
    "V8USERPWDPLCS",
    "V8CMSDPWDS",
];
const FOLDERS: [&str; 7] = [
    "Config",
    "ConfigSave",
    "Params",
    "Files",
    "DepotFiles",
    "ConfigCAS",
    "ConfigCASSave",
];
const MIB: u64 = 1024 * 1024;
const PAGE: usize = 8192;
const COMPAT: std::ops::RangeInclusive<i64> = 80301..=80501;
const COMPAT_F2: [i64; 2] = [2, 80214];
const EXTENSION_FOLDERS: i64 = 80306;
const SCHEMA_TEXT_MAX: usize = 64 * MIB as usize;
const TABLES_MAX: usize = 65_536;
const FILES_MAX: u64 = 1_000_000;
const FOLDER_KEYS_MAX: usize = 64 * MIB as usize;
const ROW_NODES: u64 = 1_000_000;
const FOLDER_HEADER_SHARE: u64 = 64 * 1024;
const SCHEMA_NODES_CAP: u64 = 16 << 20;
const ROW_ATOM_CAP: u64 = 256 * MIB;
const ROW_RETAINED_CAP: u64 = 1024 * MIB;
pub(crate) const STAGING_PREFIX: &str = ".yellowcode-restore-";
pub(crate) const LOCK_NAME: &str = ".lock";
pub(crate) const DATABASE_NAME: &str = "1Cv8.1CD";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreLimits {
    pub cache_bytes: usize,
    pub max_dirty_bytes: usize,
    pub row_bytes: u64,
    pub atom_bytes: u64,
    pub schema_nodes: u64,
    pub metadata_bytes: u64,
}

impl RestoreLimits {
    pub fn from_budget(b: u64) -> RestoreLimits {
        let share = |percent: u64, cap: u64| (b / 100 * percent).min(cap) / MIB * MIB;
        let row = share(10, ROW_RETAINED_CAP);
        RestoreLimits {
            cache_bytes: usize::try_from(share(15, 256 * MIB)).unwrap_or(usize::MAX),
            max_dirty_bytes: usize::try_from(share(20, 512 * MIB)).unwrap_or(usize::MAX),
            row_bytes: row,
            atom_bytes: row.min(ROW_ATOM_CAP),
            schema_nodes: (b / 100 * 25 / 100).min(SCHEMA_NODES_CAP),
            metadata_bytes: b / 4 / MIB * MIB,
        }
    }
}

impl RestoreLimits {
    pub(crate) fn least_budget(admits: impl Fn(&RestoreLimits) -> bool) -> Option<u64> {
        let at = |mib: u64| admits(&RestoreLimits::from_budget(mib * MIB));
        let (mut low, mut high) = (0u64, 1u64 << 24);
        if !at(high) {
            return None;
        }
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if mid > 0 && at(mid) {
                high = mid;
            } else {
                low = mid;
            }
        }
        Some(high * MIB)
    }
}

impl Default for RestoreLimits {
    fn default() -> RestoreLimits {
        RestoreLimits::from_budget(1024 * MIB)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Fit,
    Read,
    Metadata,
    Sync,
    Verify,
    Publish,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub source_read: u64,
    pub source_len: u64,
    pub table: String,
    pub rows: u64,
    pub files: u64,
    pub written: u64,
    pub elapsed: std::time::Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreEvent {
    Progress(Progress),
    Note(String),
    Reduced(ReducedIndexes),
}

#[derive(Default)]
pub struct RestoreOptions<'a> {
    pub limits: RestoreLimits,
    pub memory_budget: Option<memory_budget::MemoryBudget>,
    pub without_users: bool,
    pub events: Option<&'a mut dyn FnMut(&RestoreEvent)>,
    pub fit: FitOptions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    pub source_bytes: u64,
    pub files: u64,
    pub rows: u64,
    pub tables: usize,
    pub users_dropped: u64,
    pub batches: u64,
    pub peak_pending_bytes: usize,
    pub source_sha256: String,
    pub index_constraints: onecd::IndexConstraintSummary,
    pub warnings: Vec<OpenWarning>,
    pub reduced_indexes: Vec<ReducedIndexes>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWarning {
    pub kind: &'static str,
    pub items: usize,
}

fn bad(what: impl std::fmt::Display) -> Error {
    Error::Unsupported(format!("DT restore: {what}"))
}

fn pending_owner(name: &str) -> Result<brace::Guid> {
    name.split_once("__")
        .filter(|(_, element)| !element.is_empty())
        .and_then(|(id, _)| brace::Guid::parse(id))
        .ok_or_else(|| bad("a ConfigCASSave file name is not <extension ID>__<element>"))
}
fn io<T>(result: io::Result<T>) -> Result<T> {
    result.map_err(|e| Error::Inconsistent(format!("DT restore I/O: {e}")))
}

fn inflate_dbnames(
    data: &[u8],
    budget: &memory_budget::MemoryBudget,
) -> Result<memory_budget::Charged<Vec<u8>>> {
    zraw::inflate_budgeted(data, 16 * MIB, budget, memory_budget::Category::Metadata).map_err(
        |error| match error {
            zraw::ManagedInflateError::Memory(error) => Error::Memory(error),
            other => bad(other),
        },
    )
}

struct Tap<R> {
    inner: R,
    read: std::sync::Arc<std::sync::atomic::AtomicU64>,
    hash: std::sync::Arc<std::sync::Mutex<Sha256>>,
}
impl<R: Read> Read for Tap<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        let done = buf.get(..n).ok_or_else(|| io::Error::other("read count"))?;
        self.hash
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .update(done);
        self.read
            .fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
}

fn expect(actual: Option<Event>, expected: Event) -> Result<()> {
    if actual == Some(expected) {
        Ok(())
    } else {
        Err(bad("element order, layout or value"))
    }
}

fn copy_system_rows<R: Read>(
    reader: &mut DtReader<R>,
    head: &TableHead,
    table: &str,
    batches: &mut Batches<'_>,
    run: &mut Run<'_, '_>,
    notes: &mut Notes<'_, '_>,
) -> Result<u64> {
    run.table = table.into();
    run.progress(notes, Phase::Read);
    let descriptor = system_descriptors()?
        .into_iter()
        .find(|d| d.name == table)
        .ok_or_else(|| bad("seed policy table"))?;
    let plan = Plan::new(&descriptor, head)?;
    let mut count = 0u64;
    loop {
        match reader.next_event()? {
            Some(Event::TableEnd) => return Ok(count),
            Some(Event::Row(row)) => {
                check_row(head, &row)?;
                let tx = batches.unit(plan.estimate(&row), table)?;
                let row = plan.row(row)?;
                tx.table(table)?.insert(&row)?;
                count += 1;
            }
            _ => return Err(bad("missing system table end")),
        }
    }
}

fn check_row(head: &TableHead, row: &[ColumnValue]) -> Result<()> {
    if row.len() != head.columns.len() {
        return Err(bad("row width"));
    }
    for (c, v) in head.columns.iter().zip(row) {
        c.check(v).map_err(bad)?;
    }
    Ok(())
}

fn system_descriptors() -> Result<Vec<TableDescr>> {
    SYSTEM
        .into_iter()
        .map(|name| {
            seed()
                .tables
                .iter()
                .find(|d| d.name == name)
                .cloned()
                .ok_or_else(|| bad("seed system descriptor"))
        })
        .collect()
}

fn whole_files(compat: i64) -> bool {
    COMPAT_F2.contains(&compat)
}

fn has_folder(compat: i64, name: &str) -> bool {
    !(matches!(name, "ConfigCAS" | "ConfigCASSave") && !(EXTENSION_FOLDERS..).contains(&compat))
}

fn system_descriptors_of(compat: i64) -> Result<Vec<TableDescr>> {
    Ok(system_descriptors()?
        .into_iter()
        .filter(|d| {
            FOLDERS
                .iter()
                .find(|f| f.eq_ignore_ascii_case(&d.name))
                .is_none_or(|f| has_folder(compat, f))
        })
        .map(|d| {
            let folder = FOLDERS.iter().any(|f| f.eq_ignore_ascii_case(&d.name));
            if folder && whole_files(compat) {
                folder::whole_file_table(&d)
            } else {
                d
            }
        })
        .collect())
}

fn protected_names() -> Result<HashSet<String>> {
    let mut names: HashSet<String> = SYSTEM.into_iter().map(str::to_owned).collect();
    for d in ibcmd::extra_tables()? {
        names.insert(d.name.to_ascii_uppercase());
    }
    Ok(names)
}

fn application_import_scope(heads: &[TableHead], catalog: &[String]) -> Result<HashSet<String>> {
    import_scope(heads, catalog, &Source::DataBase)
}

fn import_scope(
    heads: &[TableHead],
    catalog: &[String],
    source: &Source,
) -> Result<HashSet<String>> {
    let protected = protected_names()?;
    let mut actual = HashMap::with_capacity(catalog.len());
    for name in catalog {
        if actual.insert(name.to_ascii_uppercase(), name).is_some() {
            return Err(bad(
                "ambiguous physical catalog name in application import scope",
            ));
        }
    }
    let mut scope = HashSet::with_capacity(heads.len());
    for head in heads {
        let name = &head.phys_name;
        let canonical = name.to_ascii_uppercase();
        if &head.source != source || protected.contains(&canonical) {
            return Err(bad(format!("excluded application import table {name}")));
        }
        if actual.get(&canonical).copied() != Some(&canonical) {
            return Err(bad(format!(
                "missing or nonexact application import table {name}"
            )));
        }
        if !scope.insert(canonical) {
            return Err(bad(format!("ambiguous application import table {name}")));
        }
    }
    Ok(scope)
}

fn reduced(logical: Vec<TableDescr>, plans: &[TablePlan]) -> Vec<TableDescr> {
    let mut kept: HashMap<String, &[String]> = HashMap::new();
    for p in plans {
        if matches!(p.decision, Decision::ClusteredOnly { .. }) {
            kept.entry(p.table.to_ascii_uppercase())
                .or_insert(p.kept.as_slice());
        }
    }
    if kept.is_empty() {
        return logical;
    }
    logical
        .into_iter()
        .map(|d| match kept.get(&d.name.to_ascii_uppercase()) {
            Some(k) => fit::reduce(&d, k),
            None => d,
        })
        .collect()
}

fn cap_hit(error: Error, plan: Option<&TablePlan>) -> Error {
    let (
        Some(p),
        Error::Engine(onecd::Error::Constraint(onecd::Constraint::ValueDoesNotFit {
            field,
            why,
            ..
        })),
    ) = (plan, &error)
    else {
        return error;
    };
    if why != "internal file length limit" {
        return error;
    }
    let what = match field.as_str() {
        "index" => format!(
            "indexes estimated {} GiB",
            fit::gib(fit::loaded_estimate(p))
        ),
        "data" => format!("data {} GiB", fit::gib(p.data_bytes)),
        "blob" => format!("blobs {} GiB", fit::gib(p.blob_bytes)),
        _ => return error,
    };
    bad(format!(
        "{error}; table {}: {} rows, {what}",
        p.table, p.rows
    ))
}

#[derive(Clone, Copy)]
struct SystemTables {
    compat: i64,
    compromised: bool,
    depot_files: bool,
}

fn descriptors(
    schema: &LogicalSchema,
    users: &TableDescr,
    policies: &TableDescr,
    plans: &[TablePlan],
    system: SystemTables,
) -> Result<Vec<TableDescr>> {
    let SystemTables {
        compat,
        compromised,
        depot_files,
    } = system;
    let mut all: Vec<TableDescr> = system_descriptors_of(compat)?
        .into_iter()
        .filter(|d| compromised || d.name != "V8CMSDPWDS")
        .filter(|d| depot_files || d.name != "DEPOTFILES")
        .map(|d| match d.name.as_str() {
            "V8USERS" => users.clone(),
            "V8USERPWDPLCS" => policies.clone(),
            _ => d,
        })
        .collect();
    all.extend(reduced(descrs_of(schema, NameCase::Upper, compat)?, plans));
    all.extend(ibcmd::extra_tables()?);
    Ok(all)
}

fn named_row(descriptor: &TableDescr, table: &str, values: &[(&str, Value)]) -> Result<Row> {
    descriptor
        .fields
        .iter()
        .map(|f| {
            if f.ty == FieldType::RV {
                return Ok(Value::RowVersion([0; 4]));
            }
            values
                .iter()
                .find(|(n, _)| *n == f.name)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| bad(format!("unmapped {table}.{}", f.name)))
        })
        .collect()
}

fn into_onecd(v: ColumnValue, ty: ColType) -> Result<Value> {
    Ok(match (v, ty) {
        (ColumnValue::Null, _) if ty != ColType::RV => Value::Null,
        (ColumnValue::Str(s), ColType::NC(_)) => Value::Char(s),
        (ColumnValue::Str(s), ColType::NVC(_)) => Value::VarChar(s),
        (ColumnValue::Str(s), ColType::NT) => Value::NText(BlobVal::Data(
            s.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        )),
        (ColumnValue::Bytes(b), ColType::B(_) | ColType::VB(_)) => Value::Binary(b),
        (ColumnValue::Bytes(b), ColType::I) => Value::Image(BlobVal::Data(b)),
        (ColumnValue::Bool(b), ColType::L) => Value::Bool(b),
        (ColumnValue::Number(n), ColType::N(..)) => Value::Numeric(n),
        (ColumnValue::DateTime(d), ColType::DT) => Value::DateTime(d),
        (v, ty) => return crate::colval::to_onecd(&v, ty),
    })
}

fn value_bytes(v: &ColumnValue) -> usize {
    match v {
        ColumnValue::Str(s) => s.len().saturating_mul(2),
        ColumnValue::Bytes(b) => b.len(),
        _ => 16,
    }
}

fn row_hash(row: &[ColumnValue], columns: [usize; 2]) -> Result<Value> {
    let value = |i: usize| match row.get(i) {
        Some(ColumnValue::Number(n)) => n.to_string().parse::<u64>().ok(),
        _ => None,
    };
    let [a, b] = columns;
    value(a)
        .zip(value(b))
        .and_then(|(a, b)| separation_hash([a, b]))
        .map(|h| Value::Numeric(Numeric::from_i64(h)))
        .ok_or_else(|| bad("a separator value whose hash in mode 8.2 is not known"))
}

struct Plan {
    table: String,
    fields: Vec<Option<(usize, ColType)>>,
    indexes: usize,
    hash: Option<(usize, [usize; 2])>,
}

impl Plan {
    fn new(descriptor: &TableDescr, head: &TableHead) -> Result<Plan> {
        let mut used = HashSet::new();
        let mut fields = Vec::with_capacity(descriptor.fields.len());
        for field in &descriptor.fields {
            if field.ty == FieldType::RV || field.name == HASH_COLUMN {
                fields.push(None);
                continue;
            }
            let (i, c) = head
                .columns
                .iter()
                .enumerate()
                .find(|(_, c)| c.name.eq_ignore_ascii_case(&field.name))
                .ok_or_else(|| bad("unmapped physical field"))?;
            if !used.insert(i) || col_type_of(field) != Some(c.ty) || field.nullable != c.nullable {
                return Err(bad("physical column mapping"));
            }
            fields.push(Some((i, c.ty)));
        }
        if used.len() != head.columns.len() {
            return Err(bad("unused transfer column"));
        }
        Ok(Plan {
            table: descriptor.name.clone(),
            fields,
            indexes: descriptor.indexes.len(),
            hash: None,
        })
    }

    fn of_table(
        descriptor: &TableDescr,
        head: &TableHead,
        t: &ibschema::logical::Table,
        owned: bool,
        compat: i64,
    ) -> Result<Plan> {
        let mut plan = Plan::new(descriptor, head)?;
        let hashed = if owned {
            None
        } else {
            separators_in_hash(t, compat)?
        };
        if let Some(names) = hashed {
            let column = |name: &str| {
                head.columns
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| bad("separator column"))
            };
            let [a, b] = &names;
            let at = descriptor
                .fields
                .iter()
                .position(|f| f.name == HASH_COLUMN)
                .ok_or_else(|| bad("separation hash column"))?;
            plan.hash = Some((at, [column(a)?, column(b)?]));
        }
        Ok(plan)
    }

    fn estimate(&self, row: &[ColumnValue]) -> usize {
        row.iter()
            .map(value_bytes)
            .fold(0usize, usize::saturating_add)
            .saturating_add(self.indexes.saturating_add(2).saturating_mul(4 * PAGE))
    }

    fn row(&self, row: Vec<ColumnValue>) -> Result<Row> {
        let hash = match self.hash {
            Some((at, columns)) => Some((at, row_hash(&row, columns)?)),
            None => None,
        };
        let mut row = self.columns(row)?;
        if let Some((at, value)) = hash {
            *row.get_mut(at).ok_or_else(|| bad("row width"))? = value;
        }
        Ok(row)
    }

    fn columns(&self, row: Vec<ColumnValue>) -> Result<Row> {
        let mut cells: Vec<Option<ColumnValue>> = row.into_iter().map(Some).collect();
        self.fields
            .iter()
            .map(|f| match f {
                None => Ok(Value::RowVersion([0; 4])),
                Some((usize::MAX, _)) => Ok(Value::Null),
                Some((i, ty)) => into_onecd(
                    cells
                        .get_mut(*i)
                        .and_then(Option::take)
                        .ok_or_else(|| bad("row width"))?,
                    *ty,
                ),
            })
            .collect()
    }
}

impl Plan {
    fn with_absent(descriptor: &TableDescr, head: &TableHead, absent: &[&str]) -> Result<Plan> {
        let present = TableDescr {
            fields: descriptor
                .fields
                .iter()
                .filter(|f| !absent.contains(&f.name.as_str()))
                .cloned()
                .collect(),
            ..descriptor.clone()
        };
        let partial = Plan::new(&present, head)?;
        let mut mapped = partial.fields.into_iter();
        let mut fields = Vec::with_capacity(descriptor.fields.len());
        for f in &descriptor.fields {
            if absent.contains(&f.name.as_str()) {
                if !f.nullable {
                    return Err(bad("absent field must be nullable"));
                }
                fields.push(Some((usize::MAX, ColType::NVC(0))));
            } else {
                fields.push(mapped.next().ok_or_else(|| bad("field mapping"))?);
            }
        }
        Ok(Plan {
            table: descriptor.name.clone(),
            fields,
            indexes: descriptor.indexes.len(),
            hash: None,
        })
    }
}

fn users_as_is(head: &TableHead, row: &[ColumnValue]) -> bool {
    ["EAUTH", "ADMROLE", "USSPRH"].iter().all(|name| {
        head.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
            .and_then(|i| row.get(i))
            .is_some_and(|v| *v != ColumnValue::Null)
    })
}

fn separated_users(seed: &TableDescr) -> TableDescr {
    let index = |name: &str, unique: bool, fields: &[(&str, u32)]| onecd::IndexDescr {
        name: name.into(),
        unique,
        fields: fields
            .iter()
            .map(|(f, n)| onecd::IndexField {
                name: (*f).into(),
                prefix_len: *n,
            })
            .collect(),
    };
    TableDescr {
        indexes: vec![
            index("IDIDX", true, &[("ID", 16)]),
            index("BYUSNAME", false, &[("USSPRH", 0), ("NAME", 64)]),
            index("BYNAME", false, &[("NAME", 64)]),
            index("BYUSDESCR", false, &[("USSPRH", 0), ("DESCR", 128)]),
            index("BYUSOSNAME", false, &[("USSPRH", 0), ("OSNAME", 128)]),
            index("BYOSNAME", false, &[("OSNAME", 128)]),
            index("BYROLESID", false, &[("ROLESID", 0)]),
            index("BYSHOW", false, &[("SHOW", 0)]),
            index("BYEAUTH", false, &[("ADMROLE", 0), ("EAUTH", 0)]),
            index("BYUSEMAIL_V8USERS", false, &[("USSPRH", 0), ("EMAIL", 128)]),
            index("BYEMAIL_V8USERS", false, &[("EMAIL", 128)]),
        ],
        ..seed.clone()
    }
}

fn separated_policies(seed: &TableDescr) -> TableDescr {
    let mut policies = seed.clone();
    for index in &mut policies.indexes {
        index.unique = false;
    }
    policies
}

fn users_separated(database: &Path, budget: Option<&memory_budget::MemoryBudget>) -> Result<bool> {
    let cfg = match budget {
        Some(budget) => crate::open::configuration_in_budget(database, budget)?,
        None => {
            let raw = crate::raw::RawIb::open_with(
                database,
                onecd::OpenOptions {
                    locking: Locking::None,
                    ..onecd::OpenOptions::read_only()
                },
            )?;
            match crate::config::load_configuration_profile(
                &raw,
                "CONFIG",
                mdconf::LoadProfile::Query,
            ) {
                Err(Error::DynamicUpdate(_)) => crate::config::load_configuration_stored(
                    &raw,
                    "CONFIG",
                    mdconf::LoadProfile::Query,
                )?,
                other => other?,
            }
        }
    };
    let Some(cfg) = cfg else {
        return Ok(false);
    };
    Ok(cfg
        .objects
        .iter()
        .filter(|o| o.kind == mdconf::MdKind::CommonAttribute)
        .any(|o| {
            o.props.iter().any(|p| {
                matches!(
                    p.name.as_str(),
                    "UsersSeparation" | "AuthenticationSeparation"
                ) && matches!(&p.value, mdconf::Value::Text(v) if v == "Separate")
            })
        }))
}

fn row_limit(error: Error, limits: &RestoreLimits) -> Error {
    let Error::Dt(dtfile::Error::Limit { what, .. }) = &error else {
        return error;
    };
    let limit = match *what {
        "atom bytes" if limits.atom_bytes < ROW_ATOM_CAP => limits.atom_bytes,
        "retained bytes" if limits.row_bytes < ROW_RETAINED_CAP => limits.row_bytes,
        _ => return error,
    };
    bad(format!(
        "a DT row or file is over the row share of the memory budget ({what} {} MiB); \
         increase --memory-limit",
        limit / MIB
    ))
}

fn file_estimate(len: usize) -> usize {
    len.saturating_add(
        folder::part_count(len)
            .saturating_mul(3)
            .saturating_mul(4 * PAGE),
    )
}

const NATIVE_COMMIT_PAGES: u64 = 128;
const PAGE_BYTES: u64 = PAGE as u64;
const BLOB_BLOCK: u64 = 256;
const BLOB_BLOCK_DATA: u64 = 250;

fn pages_touched(lo: u64, hi: u64) -> u64 {
    if hi <= lo {
        0
    } else {
        (hi - 1) / PAGE_BYTES - lo / PAGE_BYTES + 1
    }
}

struct CommitMeter {
    record: u64,
    data_start: u64,
    data_end: u64,
    blob_start: u64,
    blob_end: u64,
}

impl CommitMeter {
    fn new(record_len: u32) -> Self {
        let record = u64::from(record_len);
        CommitMeter {
            record,
            data_start: 0,
            data_end: record,
            blob_start: 0,
            blob_end: 0,
        }
    }

    fn row(&mut self, blob_lens: impl IntoIterator<Item = usize>) -> bool {
        self.data_end = self.data_end.saturating_add(self.record);
        for len in blob_lens {
            if len == 0 {
                continue;
            }
            if self.blob_end == 0 {
                self.blob_end = BLOB_BLOCK;
            }
            let blocks = (len as u64).div_ceil(BLOB_BLOCK_DATA);
            self.blob_end = self
                .blob_end
                .saturating_add(blocks.saturating_mul(BLOB_BLOCK));
        }
        let touched = pages_touched(self.data_start, self.data_end)
            .saturating_add(pages_touched(self.blob_start, self.blob_end));
        if touched > NATIVE_COMMIT_PAGES {
            self.data_start = self.data_end;
            self.blob_start = self.blob_end;
            true
        } else {
            false
        }
    }
}

fn blob_lens(row: &onecd::Row) -> impl Iterator<Item = usize> + '_ {
    row.iter().filter_map(|v| match v {
        Value::Text(BlobVal::Data(b))
        | Value::NText(BlobVal::Data(b))
        | Value::Image(BlobVal::Data(b)) => Some(b.len()),
        _ => None,
    })
}

struct Batches<'db> {
    db: &'db Database,
    tx: Option<onecd::WriteTxn<'db>>,
    limit: usize,
    commits: u64,
    peak: usize,
}

impl<'db> Batches<'db> {
    fn new(db: &'db Database, limits: &RestoreLimits) -> Batches<'db> {
        Batches {
            db,
            tx: None,
            limit: limits.max_dirty_bytes,
            commits: 0,
            peak: 0,
        }
    }

    fn unit(&mut self, estimate: usize, what: &str) -> Result<&mut onecd::WriteTxn<'db>> {
        if estimate > self.limit / 4 * 3 {
            return Err(bad(format!(
                "{what} needs about {} MiB of the batch limit {} MiB; increase --memory-limit",
                estimate as u64 / MIB,
                self.limit as u64 / MIB
            )));
        }
        let pending = self.tx.as_ref().map_or(0, onecd::WriteTxn::pending_bytes);
        if self.tx.is_some() && pending.saturating_add(estimate) > self.limit / 2 {
            self.commit()?;
        }
        if self.tx.is_none() {
            self.tx = Some(self.db.write()?);
        }
        self.tx.as_mut().ok_or_else(|| bad("batch transaction"))
    }

    fn commit(&mut self) -> Result<()> {
        if let Some(tx) = self.tx.take() {
            if tx.pending_bytes() == 0 {
                return Ok(());
            }
            self.peak = self.peak.max(tx.pending_bytes());
            #[cfg(test)]
            inject("batch")?;
            tx.commit()?;
            self.commits += 1;
        }
        Ok(())
    }
}

struct FolderSink<'a, 'db> {
    batches: &'a mut Batches<'db>,
    table: &'a str,
    file: &'a FolderFile,
    buf: Vec<u8>,
    part_capacity: usize,
    capacity_limit: usize,
    part: u64,
    whole: bool,
    error: Option<Error>,
}

impl FolderSink<'_, '_> {
    fn flush_part(&mut self) -> Result<()> {
        let bytes = std::mem::take(&mut self.buf);
        let tx = self.batches.unit(
            file_estimate(bytes.len()),
            &format!("file {} part", self.file.name),
        )?;
        if self.whole {
            folder::insert_whole_file(tx, self.table, self.file, bytes)?;
        } else {
            folder::insert_new_part(tx, self.table, self.file, self.part, bytes)?;
        }
        self.part = self
            .part
            .checked_add(1)
            .ok_or_else(|| bad("folder part overflow"))?;
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        if !self.buf.is_empty() || self.part == 0 {
            self.flush_part()?;
        }
        Ok(())
    }
}

impl Write for FolderSink<'_, '_> {
    fn write(&mut self, mut input: &[u8]) -> io::Result<usize> {
        let original = input.len();
        while !input.is_empty() {
            if self.buf.capacity() == 0 {
                self.buf
                    .try_reserve_exact(self.part_capacity)
                    .map_err(|_| io::Error::other("folder part allocation failed"))?;
                if self.buf.capacity() > self.capacity_limit {
                    return Err(io::Error::other("folder part exceeds memory share"));
                }
            }
            let room = if self.whole {
                usize::MAX
            } else {
                folder::PART_SIZE - self.buf.len()
            };
            let take = room.min(input.len());
            let (chunk, rest) = input
                .split_at_checked(take)
                .ok_or_else(|| io::Error::other("invalid folder part boundary"))?;
            self.buf.extend_from_slice(chunk);
            input = rest;
            if !self.whole
                && self.buf.len() == folder::PART_SIZE
                && let Err(error) = self.flush_part()
            {
                self.error = Some(error);
                return Err(io::Error::other("cannot write folder part"));
            }
        }
        Ok(original)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    static FAILURE: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    static FAIL_AFTER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn database_options(limits: &RestoreLimits) -> onecd::OpenOptions {
    onecd::OpenOptions {
        locking: Locking::None,
        cache_bytes: limits.cache_bytes,
        max_dirty_bytes: limits.max_dirty_bytes,
        max_retained_bytes: 0,
        sync: SyncMode::Off,
        ..onecd::OpenOptions::read_write()
    }
}

pub fn restore_dt_new_file(source: &Path, target: &Path) -> Result<RestoreReport> {
    restore_dt_new_file_with(source, target, &mut RestoreOptions::default())
}

pub fn restore_dt_new_file_with(
    source: &Path,
    target: &Path,
    opts: &mut RestoreOptions<'_>,
) -> Result<RestoreReport> {
    restore(source, target, opts, || Ok(()))
}

struct Notes<'a, 'b> {
    events: &'a mut Option<&'b mut dyn FnMut(&RestoreEvent)>,
}
impl Notes<'_, '_> {
    fn send(&mut self, event: RestoreEvent) {
        if let Some(f) = self.events.as_deref_mut() {
            f(&event);
        }
    }
}

pub(crate) fn sweep(parent: &Path) {
    let _ = sweep_staging(parent, &mut Notes { events: &mut None });
}

fn sweep_staging(parent: &Path, notes: &mut Notes<'_, '_>) -> Result<()> {
    let entries = match fs::read_dir(parent) {
        Ok(e) => e,
        Err(e) => return io(Err(e)),
    };
    for entry in entries {
        let entry = io(entry)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with(STAGING_PREFIX) || !io(entry.file_type())?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let lock = match File::options()
            .read(true)
            .write(true)
            .open(dir.join(LOCK_NAME))
        {
            Ok(f) => f,
            Err(_) => {
                notes.send(RestoreEvent::Note(format!(
                    "staging directory {name} has no lock file; left in place"
                )));
                continue;
            }
        };
        match lock.try_lock() {
            Ok(()) => {
                drop(lock);
                let size = dir_size(&dir);
                match fs::remove_dir_all(&dir) {
                    Ok(()) => notes.send(RestoreEvent::Note(format!(
                        "removed abandoned staging directory {name} ({} MB)",
                        size / 1_000_000
                    ))),
                    Err(e) => notes.send(RestoreEvent::Note(format!(
                        "abandoned staging directory {name} could not be removed: {e}"
                    ))),
                }
            }
            Err(fs::TryLockError::WouldBlock) => notes.send(RestoreEvent::Note(format!(
                "staging directory {name} belongs to a restore in progress; left in place"
            ))),
            Err(fs::TryLockError::Error(e)) => notes.send(RestoreEvent::Note(format!(
                "staging directory {name}: lock check failed ({e}); left in place"
            ))),
        }
    }
    Ok(())
}

fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok()?.metadata().ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

fn transient(e: &io::Error) -> bool {
    #[cfg(test)]
    if e.kind() == io::ErrorKind::ResourceBusy {
        return true;
    }
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32))
}

#[cfg(windows)]
fn publication_leaf(path: &Path) -> Result<&std::ffi::OsStr> {
    use std::os::windows::ffi::OsStrExt;

    let name = path
        .file_name()
        .ok_or_else(|| bad("publication requires a file name"))?;
    if matches!(name.encode_wide().last(), Some(0x20 | 0x2e)) {
        return Err(bad(
            "Windows output file name must not end in a trailing dot or space",
        ));
    }
    Ok(name)
}

#[cfg(windows)]
fn publication_path(path: &Path) -> Result<PathBuf> {
    let name = publication_leaf(path)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(io(fs::canonicalize(parent))?.join(name))
}

fn persist(from: &Path, to: &Path) -> Result<()> {
    publish(from, to).map_err(|e| bad(format!("publication: {e}")))
}

pub fn publish(from: &Path, to: &Path) -> std::result::Result<(), String> {
    #[cfg(windows)]
    let (from, to) = (
        publication_path(from).map_err(|e| e.to_string())?,
        publication_path(to).map_err(|e| e.to_string())?,
    );
    #[cfg(windows)]
    let (from, to) = (from.as_path(), to.as_path());
    let mut path = tempfile::TempPath::try_from_path(from).map_err(|e| e.to_string())?;
    let mut pause = std::time::Duration::from_millis(100);
    for attempt in 0.. {
        #[cfg(test)]
        if let Some(e) = PERSIST_FAULT.with(|f| f.borrow_mut().pop()) {
            if transient(&e) && attempt < 9 {
                std::thread::sleep(pause);
                pause = (pause * 2).min(std::time::Duration::from_millis(3200));
                continue;
            }
            let _ = path.keep();
            return Err(e.to_string());
        }
        match path.persist_noclobber(to) {
            Ok(()) => return Ok(()),
            Err(e) if transient(&e.error) && attempt < 9 => {
                path = e.path;
                std::thread::sleep(pause);
                pause = (pause * 2).min(std::time::Duration::from_millis(3200));
            }
            Err(e) => {
                let _ = e.path.keep();
                return Err(e.error.to_string());
            }
        }
    }
    Err("too many retries".into())
}

#[cfg(test)]
thread_local! {
    static PERSIST_FAULT: std::cell::RefCell<Vec<io::Error>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

fn probe_publication(staging: &Path, parent: &Path) -> Result<()> {
    let probe = staging.join("probe");
    io(File::create_new(&probe))?;
    let name = format!(".yellowcode-probe-{:016x}", rand::random::<u64>());
    let published = parent.join(name);
    #[cfg(test)]
    inject("probe")?;
    persist(&probe, &published).map_err(|e| {
        bad(format!(
            "the target directory does not support publication without replacement ({e})"
        ))
    })?;
    io(fs::remove_file(&published))?;
    sync_dir(parent);
    Ok(())
}

struct Expected {
    schema: LogicalSchema,
    extension: Option<extensions::Verified>,
    compat: i64,
    counts: Vec<u64>,
    compromised: bool,
    depot_files: bool,
    files: u64,
    rows: u64,
    dbnames: memory_budget::Charged<Vec<u8>>,
    users_dropped: u64,
    matching_keys: u64,
    users_descr: TableDescr,
    policies_descr: TableDescr,
    plans: Vec<TablePlan>,
    extension_memory: Option<extensions::Memory>,
}

struct Run<'o, 'e> {
    opts: &'o RestoreOptions<'e>,
    started: Instant,
    source_len: u64,
    read: std::sync::Arc<std::sync::atomic::AtomicU64>,
    database: PathBuf,
    rows: u64,
    files: u64,
    table: String,
    last_progress: u64,
}

impl Run<'_, '_> {
    fn progress(&mut self, notes: &mut Notes<'_, '_>, phase: Phase) {
        let written = fs::metadata(&self.database).map_or(0, |m| m.len());
        notes.send(RestoreEvent::Progress(Progress {
            phase,
            source_read: self.read.load(std::sync::atomic::Ordering::Relaxed),
            source_len: self.source_len,
            table: self.table.clone(),
            rows: self.rows,
            files: self.files,
            written,
            elapsed: self.started.elapsed(),
        }));
    }
    fn tick(&mut self, notes: &mut Notes<'_, '_>) {
        let n = self.rows + self.files;
        if n >= self.last_progress + 65_536 {
            self.last_progress = n;
            self.progress(notes, Phase::Read);
        }
    }
}

fn restore(
    source: &Path,
    target: &Path,
    opts: &mut RestoreOptions<'_>,
    before_publish: impl FnOnce() -> Result<()>,
) -> Result<RestoreReport> {
    #[cfg(windows)]
    publication_leaf(target)?;
    match fs::symlink_metadata(target) {
        Ok(_) => return Err(bad("target already exists")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(bad(e)),
    }
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let mut events = opts.events.take();
    let mut notes = Notes {
        events: &mut events,
    };
    let result = run(source, target, &parent, opts, &mut notes, before_publish);
    opts.events = events;
    result
}

fn parse_locale(bytes: &[u8], parse_share: u64) -> Result<&'static str> {
    let budget = memory_budget::MemoryBudget::new(memory_budget::Limits::new(parse_share));
    let node = brace::parse_bytes_budgeted(bytes, &budget, memory_budget::Category::Metadata)
        .map_err(|error| match error {
            brace::ManagedParseError::Memory(_) => {
                bad("locale.inf parse exceeds memory share; increase --memory-limit")
            }
            other => bad(other),
        })?;
    match node
        .as_list()
        .and_then(|v| v.first())
        .and_then(brace::Node::as_str)
    {
        Some("ru_RU") => Ok("ru_RU"),
        Some("en_US") => Ok("en_US"),
        _ => Err(bad("unsupported locale.inf locale")),
    }
}

fn open_dt<R: Read>(
    mut input: R,
    limits: &RestoreLimits,
) -> Result<(DtReader<zraw::InflateReader<R>>, ReadLimits)> {
    let header = read_header(&mut input)?;
    if header.ev {
        return Err(bad("only an ordinary DT"));
    }
    let row_limits = ReadLimits {
        atom_bytes: limits.atom_bytes,
        retained_bytes: limits.row_bytes,
        nodes: ROW_NODES,
    };
    let mut raw = RawReader::from_payload(inflate_reader(input)?, header);
    raw.set_read_limits(row_limits);
    Ok((DtReader::from_raw(raw), row_limits))
}

fn read_preamble<R: Read>(reader: &mut DtReader<R>) -> Result<i64> {
    let f2 = reader.header().version == DtVersion::F2;
    let compat = match reader.next_event()? {
        Some(Event::CompatibilityMode(mode)) => mode,
        _ => return Err(bad("element order, layout or value")),
    };
    let known = if f2 {
        COMPAT_F2.contains(&compat)
    } else {
        COMPAT.contains(&compat)
    };
    if !known {
        return Err(bad(format!(
            "compatibility mode {compat} in a DT of format {}; a new file base can be written for the modes 8.2.13, \
             8.2.16 (F2) and 8.3.1-8.5.1 (F3)",
            if f2 { "F2" } else { "F3" }
        )));
    }
    expect(
        reader.next_event()?,
        custom_flag("IndexCompatibility", i128::from(!f2)),
    )?;
    match reader.next_event()? {
        Some(e) if e == custom_flag("UseMVCC", 0) || (!f2 && e == custom_flag("UseMVCC", 1)) => {}
        _ => return Err(bad("element order, layout or value")),
    }
    Ok(compat)
}

fn ib_version(compat: i64) -> (u32, u32) {
    match compat {
        2 | 80214 => (0, 80214),
        80301..=80305 => (1, 80301),
        80306 | 80307 => (2, 80306),
        80308 | 80309 => (3, 80308),
        80310 => (4, 80310),
        80311 => (5, 80311),
        80312 => (6, 80312),
        _ => seed().ibversion,
    }
}

fn same_mode(compat: i64, stored: u32) -> bool {
    match stored {
        0 => whole_files(compat),
        _ => compat == i64::from(stored),
    }
}

fn custom_flag(name: &str, value: i128) -> Event {
    Event::CustomFlag {
        name: name.into(),
        value: BinNode::Atom(brace::binary::Atom::int(value)),
    }
}

fn folder_header_limits(limits: &RestoreLimits, row_limits: ReadLimits) -> (u64, ReadLimits) {
    let share = (limits.row_bytes / 4).min(FOLDER_HEADER_SHARE);
    (
        share,
        ReadLimits {
            atom_bytes: row_limits.atom_bytes.min(share),
            retained_bytes: share,
            nodes: row_limits.nodes,
        },
    )
}

fn folder_header<R: Read>(
    reader: &mut DtReader<R>,
    head: &TableHead,
) -> Result<Option<Vec<ColumnValue>>> {
    let Some(metadata) = reader.folder_row_header()? else {
        return Ok(None);
    };
    if metadata.len() != 5 {
        return Err(bad("folder transfer columns"));
    }
    for (column, value) in head.columns.iter().take(5).zip(&metadata) {
        column.check(value).map_err(bad)?;
    }
    Ok(Some(metadata))
}

fn folder_file_name(metadata: &[ColumnValue]) -> Result<&str> {
    match metadata {
        [ColumnValue::Str(name), _, _, _, ColumnValue::Number(_)] => Ok(name),
        _ => Err(bad("folder transfer columns")),
    }
}

fn folder_length(metadata: &[ColumnValue]) -> Result<u64> {
    match metadata {
        [_, _, _, _, ColumnValue::Number(size)] => size
            .to_string()
            .parse()
            .map_err(|_| bad("invalid folder DATASIZE")),
        _ => Err(bad("folder transfer columns")),
    }
}

fn counted_file(without_users: bool, table: &str, name: &str) -> bool {
    !(without_users && table == "PARAMS" && name.eq_ignore_ascii_case("users.usr"))
}

fn discard_file<R: Read>(reader: &mut DtReader<R>, length: u64) -> Result<()> {
    if reader.copy_folder_binary_with_work_limit(&mut io::sink(), length, ROW_NODES)? != length {
        return Err(bad("folder DATASIZE differs from stored bytes"));
    }
    Ok(())
}

fn probe_locale(
    source: &Path,
    limits: &RestoreLimits,
    without_users: bool,
    file_limit: u64,
) -> Result<&'static str> {
    let input = BufReader::with_capacity(1 << 20, io(File::open(source))?);
    let (mut reader, row_limits) = open_dt(input, limits)?;
    read_preamble(&mut reader)?;
    let (header_share, header_limits) = folder_header_limits(limits, row_limits);
    let mut files = 0u64;
    for folder_name in FOLDERS.iter().take(3) {
        let head = TableHead::system(&Source::Folder((*folder_name).into()))
            .ok_or_else(|| bad("system head"))?;
        expect(reader.next_event()?, Event::TableStart(head.clone()))?;
        reader.set_read_limits(header_limits);
        while let Some(metadata) = folder_header(&mut reader, &head)? {
            let name = folder_file_name(&metadata)?;
            if counted_file(without_users, &head.phys_name, name) {
                files = files
                    .checked_add(1)
                    .ok_or_else(|| bad("folder file limit"))?;
                if files > file_limit {
                    return Err(bad("folder file limit"));
                }
            }
            let length = folder_length(&metadata)?;
            if head.phys_name == "PARAMS" && name.eq_ignore_ascii_case("locale.inf") {
                if length.saturating_add(header_share) > limits.row_bytes {
                    return Err(bad(
                        "folder file exceeds the row share; increase --memory-limit",
                    ));
                }
                let mut bytes = Vec::new();
                bytes
                    .try_reserve_exact(
                        usize::try_from(length).map_err(|_| bad("folder file size overflow"))?,
                    )
                    .map_err(|_| bad("folder file allocation failed"))?;
                if (bytes.capacity() as u64).saturating_add(header_share) > limits.row_bytes {
                    return Err(bad(
                        "folder file exceeds the row share; increase --memory-limit",
                    ));
                }
                if reader.copy_folder_binary_with_work_limit(&mut bytes, length, ROW_NODES)?
                    != length
                {
                    return Err(bad("folder DATASIZE differs from stored bytes"));
                }
                return parse_locale(
                    &bytes,
                    limits.row_bytes - header_share - bytes.capacity() as u64,
                );
            }
            discard_file(&mut reader, length)?;
        }
        reader.set_read_limits(row_limits);
    }
    Err(bad("missing locale.inf"))
}

fn run(
    source: &Path,
    target: &Path,
    parent: &Path,
    opts: &RestoreOptions<'_>,
    notes: &mut Notes<'_, '_>,
    before_publish: impl FnOnce() -> Result<()>,
) -> Result<RestoreReport> {
    let started = Instant::now();
    sweep_staging(parent, notes)?;
    let staging = io(tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(parent))?;
    let lock = io(File::create_new(staging.path().join(LOCK_NAME)))?;
    lock.try_lock()
        .map_err(|e| bad(format!("staging lock: {e:?}")))?;
    probe_publication(staging.path(), parent)?;

    let before = io(fs::metadata(source))?;
    let stamp = |m: &fs::Metadata| (m.len(), m.modified().ok());
    let locale = probe_locale(source, &opts.limits, opts.without_users, FILES_MAX)
        .map_err(|e| row_limit(e, &opts.limits))?;
    if stamp(&before) != stamp(&io(fs::metadata(source))?) {
        return Err(bad("the source changed while it was read"));
    }
    let mut extension_memory = extensions::Memory::new(&opts.limits, opts.memory_budget.as_ref())?;
    let plans = fit::prepass(
        source,
        staging.path(),
        locale,
        opts,
        notes,
        &mut extension_memory,
    )?;
    if notes.events.is_some() {
        let _reports_memory = extension_memory.reduced_reports(&plans)?;
        for reduced in ReducedIndexes::of(&plans) {
            notes.send(RestoreEvent::Reduced(reduced));
        }
    }
    if stamp(&before) != stamp(&io(fs::metadata(source))?) {
        return Err(bad("the source changed while it was read"));
    }
    let read = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let hash = std::sync::Arc::new(std::sync::Mutex::new(Sha256::new()));
    let input = Tap {
        inner: BufReader::with_capacity(1 << 20, io(File::open(source))?),
        read: read.clone(),
        hash: hash.clone(),
    };
    let (mut reader, row_limits) = open_dt(input, &opts.limits)?;
    let database = staging.path().join(DATABASE_NAME);
    let mut state = Run {
        opts,
        started,
        source_len: before.len(),
        read,
        database: database.clone(),
        rows: 0,
        files: 0,
        table: String::new(),
        last_progress: 0,
    };
    let (mut expected, commits, peak) = stream(
        &mut reader,
        &mut state,
        notes,
        row_limits,
        locale,
        plans,
        &mut extension_memory,
    )
    .map_err(|e| row_limit(e, &opts.limits))?;
    drop(reader);
    expected.extension_memory = Some(extension_memory);

    let after = io(fs::metadata(source))?;
    if stamp(&before) != stamp(&after) {
        return Err(bad("the source changed while it was read"));
    }
    let sha = hash
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .finalize();
    let source_sha256: String = sha.iter().map(|b| format!("{b:02x}")).collect();

    state.progress(notes, Phase::Sync);
    #[cfg(test)]
    inject("sync")?;
    io(io(File::options().write(true).open(&database))?.sync_all())?;
    state.progress(notes, Phase::Verify);
    #[cfg(test)]
    inject("verify")?;
    let mut checked = final_checks(&database, &expected, opts)?;
    before_publish()?;
    let _reports_memory = expected
        .extension_memory
        .as_ref()
        .ok_or_else(|| bad("missing restore metadata scope"))?
        .reduced_reports(&expected.plans)?;
    let reduced_indexes = ReducedIndexes::of(&expected.plans)
        .into_iter()
        .zip(std::mem::take(&mut checked.objects.values))
        .map(|(r, (object, service))| ReducedIndexes {
            object,
            service,
            ..r
        })
        .collect();
    let report = RestoreReport {
        source_bytes: before.len(),
        files: expected.files,
        rows: expected.rows,
        tables: expected.counts.len() - FOLDERS.len() - 3,
        users_dropped: expected.users_dropped,
        batches: commits,
        peak_pending_bytes: peak,
        source_sha256,
        index_constraints: checked.index_constraints,
        warnings: checked.warnings,
        reduced_indexes,
    };
    let constraints = &report.index_constraints;
    let notify_duplicates = notes.events.is_some() && constraints.indexes_with_duplicates != 0;
    let _note_memory = if notify_duplicates {
        Some(
            expected
                .extension_memory
                .as_ref()
                .ok_or_else(|| bad("missing restore metadata scope"))?
                .scratch(1024)?,
        )
    } else {
        None
    };
    let duplicate_note = notify_duplicates.then(|| format!(
        "snapshot import preserved {} duplicate entries in {} group(s) across {} declared-unique index(es); strict uniqueness audit reports them",
        constraints.duplicate_entries, constraints.duplicate_groups, constraints.indexes_with_duplicates,
    ));
    state.progress(notes, Phase::Publish);
    #[cfg(test)]
    inject("publish")?;
    persist(&database, target)?;
    sync_dir(parent);
    drop(lock);
    if let Some(note) = duplicate_note {
        notes.send(RestoreEvent::Note(note));
    }
    Ok(report)
}

fn read_schema<R: Read>(
    reader: &mut DtReader<R>,
    limits: &RestoreLimits,
    row_limits: ReadLimits,
    compromised: &mut dyn FnMut(&mut DtReader<R>, &TableHead) -> Result<()>,
) -> Result<LogicalSchema> {
    let schema_limits = ReadLimits {
        atom_bytes: SCHEMA_TEXT_MAX as u64,
        retained_bytes: SCHEMA_TEXT_MAX as u64,
        nodes: limits.schema_nodes,
    };
    reader.set_read_limits(schema_limits);
    let mut next = reader.next_event();
    let head =
        TableHead::system(&Source::CompromisedPasswords).ok_or_else(|| bad("system head"))?;
    if matches!(&next, Ok(Some(Event::TableStart(h))) if *h == head) {
        reader.set_read_limits(row_limits);
        compromised(reader, &head)?;
        reader.set_read_limits(schema_limits);
        next = reader.next_event();
    }
    let schema = match next {
        Ok(Some(Event::DataBaseStart(schema))) => schema,
        Ok(_) => return Err(bad("expected one DataBase")),
        Err(dtfile::Error::Limit { what: "nodes", .. }) => {
            return Err(bad(if limits.schema_nodes < SCHEMA_NODES_CAP {
                format!(
                    "schema node limit {} (a share of the memory budget); increase --memory-limit",
                    limits.schema_nodes
                )
            } else {
                format!("schema node limit {}", limits.schema_nodes)
            }));
        }
        Err(dtfile::Error::Limit { .. }) => return Err(bad("schema byte limit")),
        Err(e) => return Err(e.into()),
    };
    reader.set_read_limits(row_limits);
    Ok(schema)
}

fn stream<R: Read>(
    reader: &mut DtReader<R>,
    run: &mut Run<'_, '_>,
    notes: &mut Notes<'_, '_>,
    row_limits: ReadLimits,
    locale: &str,
    plans: Vec<TablePlan>,
    extension_memory: &mut extensions::Memory,
) -> Result<(Expected, u64, usize)> {
    let limits = run.opts.limits;
    let compat = read_preamble(reader)?;
    let mut db = Database::create(
        &run.database,
        onecd::CreateOptions {
            format: onecd::Format::V838,
            page_size: PAGE as u32,
            locale: locale.into(),
            open: database_options(&limits),
        },
    )?;
    let mut batches = Batches::new(&db, &limits);
    let mut commits = 0u64;
    let mut peak = 0usize;
    {
        let tx = batches.unit(0, "system tables")?;
        for d in system_descriptors_of(compat)?
            .into_iter()
            .filter(|d| d.name != "V8USERS" && d.name != "V8USERPWDPLCS")
        {
            tx.create_table(&d)?;
        }
        let ibversion = tx.read_table("IBVERSION")?.descr().clone();
        let (version, required) = ib_version(compat);
        let row = named_row(
            &ibversion,
            "IBVERSION",
            &[
                (
                    "IBVERSION",
                    Value::Numeric(Numeric::from_i64(i64::from(version))),
                ),
                (
                    "PLATFORMVERSIONREQ",
                    Value::Numeric(Numeric::from_i64(i64::from(required))),
                ),
            ],
        )?;
        tx.table("IBVERSION")?.insert(&row)?;
    }
    batches.commit()?;

    let mut counts = Vec::new();
    let mut locale_seen = false;
    let mut dbnames = None;
    let dbnames_budget =
        run.opts.memory_budget.clone().unwrap_or_else(|| {
            memory_budget::MemoryBudget::new(memory_budget::Limits::new(34 * MIB))
        });
    let mut users_dropped = 0u64;
    let mut key_bytes = 0usize;
    let collate = onecd::IcuCollate;
    let mut pending_owners: HashSet<brace::Guid> = HashSet::new();
    let mut next = reader.next_event()?;
    let mut depot_files = true;
    for folder_name in FOLDERS {
        let head = TableHead::system(&Source::Folder(folder_name.into()))
            .ok_or_else(|| bad("system head"))?;
        let expected = Event::TableStart(head.clone());
        if !has_folder(compat, folder_name) {
            counts.push(0);
            continue;
        }
        if folder_name == "DepotFiles" && next.as_ref() != Some(&expected) {
            counts.push(0);
            depot_files = false;
            batches.unit(0, "DEPOTFILES")?.drop_table("DEPOTFILES")?;
            continue;
        }
        expect(next.take(), expected)?;
        run.table = head.phys_name.clone();
        run.progress(notes, Phase::Read);
        let filename = system_descriptors()?
            .into_iter()
            .find(|d| d.name == head.phys_name)
            .and_then(|d| d.field("FILENAME").map(|(_, f)| f.clone()))
            .ok_or_else(|| bad("folder FILENAME"))?;
        let mut keys = HashSet::new();
        let mut count = 0;
        let (header_share, header_limits) = folder_header_limits(&limits, row_limits);
        reader.set_read_limits(header_limits);
        while let Some(metadata) = folder_header(reader, &head)? {
            let [
                ColumnValue::Str(name),
                ColumnValue::DateTime(creation),
                ColumnValue::DateTime(modified),
                ColumnValue::Number(attributes),
                ColumnValue::Number(size),
            ] = metadata.as_slice()
            else {
                return Err(bad("folder transfer columns"));
            };
            if head.phys_name == "CONFIGCASSAVE" {
                pending_owners.insert(pending_owner(name)?);
            }
            let length = folder_length(&metadata)?;
            let f = FolderFile {
                name: name.clone(),
                creation: *creation,
                modified: *modified,
                attributes: attributes.clone(),
                data_size: size.clone(),
                data: Vec::new(),
            };
            let key = onecd::collate::field_string_key(&collate, locale, &filename, &f.name)?;
            key_bytes = key_bytes.saturating_add(key.len());
            if key_bytes > FOLDER_KEYS_MAX {
                return Err(bad("folder name key limit"));
            }
            if !keys.insert(key) {
                return Err(bad("duplicate collated folder identity"));
            }
            let locale_file =
                head.phys_name == "PARAMS" && f.name.eq_ignore_ascii_case("locale.inf");
            let dbnames_file = head.phys_name == "PARAMS" && f.name.eq_ignore_ascii_case("DBNames");
            if !counted_file(run.opts.without_users, &head.phys_name, &f.name) {
                discard_file(reader, length)?;
                continue;
            }
            run.files += 1;
            if run.files > FILES_MAX {
                return Err(bad("folder file limit"));
            }
            let special = locale_file || dbnames_file;
            let part_size = if whole_files(compat) {
                length
            } else {
                length.min(folder::PART_SIZE as u64)
            };
            let needed = header_share.saturating_add(if special { length } else { part_size });
            let part_limit = if special {
                limits.row_bytes
            } else {
                limits.row_bytes - header_share
            };
            if needed > limits.row_bytes || part_size > part_limit {
                return Err(bad(format!(
                    "folder {} needs {needed} row bytes, limit {}; increase --memory-limit",
                    f.name, limits.row_bytes
                )));
            }
            let part_capacity =
                usize::try_from(part_size).map_err(|_| bad("folder part size overflow"))?;
            let capacity_limit = usize::try_from(part_limit).unwrap_or(usize::MAX);
            let mut sink = FolderSink {
                batches: &mut batches,
                table: &head.phys_name,
                file: &f,
                buf: Vec::new(),
                part_capacity,
                capacity_limit,
                part: 0,
                whole: whole_files(compat),
                error: None,
            };
            let copied = if special {
                let mut bytes = Vec::new();
                bytes
                    .try_reserve_exact(
                        usize::try_from(length).map_err(|_| bad("folder file size overflow"))?,
                    )
                    .map_err(|_| bad("folder file allocation failed"))?;
                if (bytes.capacity() as u64).saturating_add(header_share) > limits.row_bytes {
                    return Err(bad(
                        "folder file exceeds the row share; increase --memory-limit",
                    ));
                }
                let copied =
                    reader.copy_folder_binary_with_work_limit(&mut bytes, length, ROW_NODES)?;
                if locale_file {
                    let parse_share = limits.row_bytes - header_share - bytes.capacity() as u64;
                    if parse_locale(&bytes, parse_share)? != locale {
                        return Err(bad("locale.inf changed between passes"));
                    }
                    if locale_seen {
                        return Err(bad("duplicate locale.inf"));
                    }
                    locale_seen = true;
                }
                if dbnames_file {
                    if dbnames.is_some() {
                        return Err(bad("duplicate DBNames"));
                    }
                    dbnames = Some(inflate_dbnames(&bytes, &dbnames_budget)?);
                }
                if let Err(error) = sink.write_all(&bytes) {
                    return Err(sink.error.take().unwrap_or_else(|| bad(error)));
                }
                copied
            } else {
                let result =
                    reader.copy_folder_binary_with_work_limit(&mut sink, length, ROW_NODES);
                if let Some(error) = sink.error.take() {
                    return Err(error);
                }
                result?
            };
            if copied != length {
                return Err(bad("folder DATASIZE differs from stored bytes"));
            }
            sink.finish()?;
            count += 1;
            run.tick(notes);
        }
        reader.set_read_limits(row_limits);
        counts.push(count);
        drop(keys);
        next = reader.next_event()?;
    }
    if !locale_seen {
        return Err(bad("missing locale.inf"));
    }
    let users = match next {
        Some(Event::TableStart(h)) if h.source == Source::Users || h.source == Source::UsersSpr => {
            h
        }
        _ => return Err(bad("element order, layout or value")),
    };
    let expected_users = TableHead::system(&users.source).ok_or_else(|| bad("system head"))?;
    if users != expected_users {
        return Err(bad("element order, layout or value"));
    }
    run.table = "V8USERS".into();
    run.progress(notes, Phase::Read);
    let prepared = users::prepare(reader, &users, run)?;
    users_dropped += prepared.dropped;
    let seed_users = system_descriptors()?
        .into_iter()
        .find(|d| d.name == "V8USERS")
        .ok_or_else(|| bad("seed V8USERS"))?;
    let mut policies_descr = system_descriptors()?
        .into_iter()
        .find(|d| d.name == "V8USERPWDPLCS")
        .ok_or_else(|| bad("seed V8USERPWDPLCS"))?;
    let mut users_descr = seed_users.clone();
    let mut facts = users::Facts::without_configuration();
    if counts.first().is_some_and(|&n| n != 0) {
        batches.commit()?;
        commits += batches.commits;
        peak = peak.max(batches.peak);
        drop(batches);
        drop(db);
        let separated = if prepared.rebuild {
            facts = users::facts(&run.database, run.opts.memory_budget.as_ref())?;
            facts.separated
        } else {
            users_separated(&run.database, run.opts.memory_budget.as_ref())?
        };
        db = Database::open(&run.database, database_options(&limits))?;
        batches = Batches::new(&db, &limits);
        if separated {
            users_descr = separated_users(&seed_users);
            policies_descr = separated_policies(&policies_descr);
        }
    }
    batches
        .unit(4 * PAGE, "V8USERS")?
        .create_table(&users_descr)?;
    batches
        .unit(4 * PAGE, "V8USERPWDPLCS")?
        .create_table(&policies_descr)?;
    let (stored_users, matching_keys) =
        prepared.write(&users, &users_descr, &mut batches, &facts, run.opts)?;
    drop(facts);
    counts.push(stored_users);
    let policies =
        TableHead::system(&Source::PasswordPolicies).ok_or_else(|| bad("system head"))?;
    expect(reader.next_event()?, Event::TableStart(policies.clone()))?;
    counts.push(copy_system_rows(
        reader,
        &policies,
        "V8USERPWDPLCS",
        &mut batches,
        run,
        notes,
    )?);
    let mut compromised = None;
    let schema = read_schema(reader, &limits, row_limits, &mut |reader, head| {
        compromised = Some(copy_system_rows(
            reader,
            head,
            "V8CMSDPWDS",
            &mut batches,
            run,
            notes,
        )?);
        Ok(())
    })?;
    counts.push(compromised.unwrap_or(0));
    if compromised.is_none() {
        batches.unit(0, "V8CMSDPWDS")?.drop_table("V8CMSDPWDS")?;
    }
    let text = schema.to_text();
    if text.len() > SCHEMA_TEXT_MAX {
        return Err(bad("schema byte limit"));
    }
    if schema.walk().len() > TABLES_MAX {
        return Err(bad("schema table limit"));
    }
    let heads = TableHead::database(&schema)?;
    if plans.len() < heads.len()
        || plans
            .iter()
            .zip(&heads)
            .any(|(p, h)| !p.table.eq_ignore_ascii_case(&h.phys_name))
    {
        return Err(bad("the tables differ from the pre-pass"));
    }
    let mut logical = reduced(descrs_of(&schema, NameCase::Upper, compat)?, &plans);
    {
        let catalog: Vec<String> = logical
            .iter()
            .map(|d| d.name.clone())
            .chain(protected_names()?)
            .collect();
        application_import_scope(&heads, &catalog)?;
    }
    let mut names: HashSet<String> = SYSTEM.into_iter().map(str::to_owned).collect();
    for d in &logical {
        if d.name.to_ascii_uppercase().contains("BINARYDATA")
            || !names.insert(d.name.to_uppercase())
        {
            return Err(bad("unsupported or duplicate physical table"));
        }
    }
    for descriptor in ibcmd::extra_tables()? {
        if !names.insert(descriptor.name.to_uppercase()) {
            return Err(bad("unsupported or duplicate physical table"));
        }
        logical.push(descriptor);
    }
    batches.commit()?;
    for d in &logical {
        let tx = batches.unit(4 * PAGE, "table description")?;
        tx.create_table(d)?;
    }
    {
        let tx = batches.unit(text.len().saturating_mul(3), "schema")?;
        let dbschema = tx.read_table("DBSCHEMA")?.descr().clone();
        let row = named_row(
            &dbschema,
            "DBSCHEMA",
            &[("SERIALIZEDDATA", Value::Image(BlobVal::Data(text.clone())))],
        )?;
        tx.table("DBSCHEMA")?.insert(&row)?;
        let storage = tx.read_table("SCHEMASTORAGE")?.descr().clone();
        let row = named_row(
            &storage,
            "SCHEMASTORAGE",
            &[
                (
                    "SCHEMAID",
                    Value::Numeric(Numeric::from_i64(i64::from(seed().schemastorage.0))),
                ),
                (
                    "STATUS",
                    Value::Numeric(Numeric::from_i64(i64::from(seed().schemastorage.1))),
                ),
                ("CURRENTSCHEMA", Value::Image(BlobVal::Data(text))),
                (
                    "NEWGENCREATED",
                    Value::Image(BlobVal::Data(seed().newgen.clone())),
                ),
                (
                    "NEWGENDROPPED",
                    Value::Image(BlobVal::Data(seed().newgen.clone())),
                ),
            ],
        )?;
        tx.table("SCHEMASTORAGE")?.insert(&row)?;
    }
    batches.commit()?;
    commits += batches.commits;
    peak = peak.max(batches.peak);
    drop(batches);
    drop(db);
    let dbnames = dbnames.ok_or_else(|| bad("missing DBNames"))?;
    let partial = Expected {
        schema,
        extension: None,
        extension_memory: None,
        compat,
        counts,
        files: run.files,
        rows: 0,
        dbnames,
        users_dropped,
        matching_keys,
        users_descr,
        policies_descr,
        plans,
        compromised: compromised.is_some(),
        depot_files,
    };
    run.table.clear();
    run.progress(notes, Phase::Metadata);
    #[cfg(test)]
    inject("metadata")?;
    check_metadata(&run.database, &partial, run.opts, false)?;

    let db = Database::open(&run.database, database_options(&limits))?;
    let scope = application_import_scope(&heads, &db.info().tables)?;
    let mut batches = Batches::new(&db, &limits);
    let mut counts = partial.counts;
    let walk = partial.schema.walk();
    for ((head, table_plan), (logical, owner)) in heads.into_iter().zip(&partial.plans).zip(walk) {
        expect(reader.next_event()?, Event::TableStart(head.clone()))?;
        run.table = head.phys_name.clone();
        run.progress(notes, Phase::Read);
        batches.commit()?;
        let (plan, mut meter) = {
            let tx = batches.unit(0, "table")?;
            let table = tx.read_table(&head.phys_name)?;
            let meter = CommitMeter::new(table.layout().record_len);
            let descriptor = table.descr().clone();
            let plan = Plan::of_table(&descriptor, &head, logical, owner.is_some(), compat)?;
            if !scope.contains(&plan.table) {
                return Err(bad("application row outside import scope"));
            }
            (plan, meter)
        };
        let mut count = 0u64;
        let unit = format!("a row of {}", plan.table);
        loop {
            match reader.next_event()? {
                Some(Event::TableEnd) => break,
                Some(Event::Row(row)) => {
                    check_row(&head, &row)?;
                    if head.phys_name.eq_ignore_ascii_case("_EXTENSIONSINFO")
                        && let Some(ColumnValue::Bytes(id)) = row.first()
                        && let Ok(id) = <[u8; 16]>::try_from(id.as_slice())
                    {
                        pending_owners.remove(&ibschema::values::RefId(id).to_uuid());
                    }
                    let tx = batches.unit(plan.estimate(&row), &unit)?;
                    let row = plan.row(row)?;
                    tx.table_for_restore(&plan.table)?
                        .insert(&row)
                        .map_err(|e| cap_hit(e.into(), Some(table_plan)))?;
                    if meter.row(blob_lens(&row)) {
                        batches.commit()?;
                    }
                    count += 1;
                    run.rows += 1;
                    run.tick(notes);
                }
                _ => return Err(bad("missing logical table end")),
            }
        }
        batches.commit()?;
        if count != table_plan.rows {
            return Err(bad(format!(
                "table {}: {count} rows, the pre-pass counted {}",
                head.phys_name, table_plan.rows
            )));
        }
        counts.push(count);
    }
    if let Some(owner) = pending_owners.iter().min() {
        return Err(bad(format!(
            "ConfigCASSave has saved changes of extension {owner}, which _ExtensionsInfo does not list"
        )));
    }
    let extension = match reader.next_event()? {
        Some(Event::DataBaseEnd) if partial.plans.len() == partial.schema.walk().len() => {
            if reader.next_event()?.is_some() {
                return Err(bad("element after DataBase"));
            }
            None
        }
        Some(Event::ExtensionsStart) => {
            let main_len = partial.schema.walk().len();
            let [_, _, _, _, _, cas, cas_save, ..] = counts.as_slice() else {
                return Err(bad("missing extension folder counts"));
            };
            let (main_plans, extension_plans) = partial
                .plans
                .split_at_checked(main_len)
                .ok_or_else(|| bad("missing extension table plans"))?;
            extensions::profile(compat, [*cas, *cas_save], main_plans)?;
            let mut block = extensions::Block::read(
                reader,
                &partial.schema,
                &limits,
                row_limits,
                extension_memory,
                run.opts.memory_budget.as_ref(),
            )?;
            counts.extend(block.load(reader, run, notes, &mut batches, &db, extension_plans)?);
            Some(block.finish(reader, extension_memory)?)
        }
        _ => return Err(bad("element order, layout or value")),
    };
    batches.commit()?;
    commits += batches.commits;
    peak = peak.max(batches.peak);
    drop(batches);
    drop(db);
    Ok((
        Expected {
            counts,
            rows: run.rows,
            extension,
            ..partial
        },
        commits,
        peak,
    ))
}

fn open_check(path: &Path, opts: &RestoreOptions<'_>) -> Result<Infobase> {
    let ib = Infobase::open_carried_over(
        path,
        OpenOptions {
            locking: Locking::None,
            schema_check: SchemaCheck::Warn,
            memory_budget: opts.memory_budget.clone(),
            load_profile: mdconf::LoadProfile::Query,
            ..OpenOptions::mode(OpenMode::ReadOnly)
        },
    )?;
    for w in ib.warnings() {
        match w {
            Warning::SchemaMismatch(_)
            | Warning::UnsupportedObjects(_)
            | Warning::Extensions
            | Warning::PendingConfiguration
            | Warning::StoredConfiguration(_)
            | Warning::UnlistedUpdates(_)
            | Warning::ReadOnlyFormat(_) => {}
            other => return Err(bad(format!("open warning: {other:?}"))),
        }
    }
    Ok(ib)
}

fn open_warnings(ib: &Infobase) -> Vec<OpenWarning> {
    ib.warnings()
        .iter()
        .filter_map(|w| match w {
            Warning::SchemaMismatch(v) => Some(OpenWarning {
                kind: "SchemaMismatch",
                items: v.len(),
            }),
            Warning::UnsupportedObjects(v) => Some(OpenWarning {
                kind: "UnsupportedObjects",
                items: v.len(),
            }),
            Warning::Extensions => Some(OpenWarning {
                kind: "Extensions",
                items: 1,
            }),
            Warning::PendingConfiguration => Some(OpenWarning {
                kind: "PendingConfiguration",
                items: 1,
            }),
            Warning::UnlistedUpdates(files) => Some(OpenWarning {
                kind: "UnlistedDynamicUpdates",
                items: *files,
            }),
            Warning::StoredConfiguration(_) => Some(OpenWarning {
                kind: "DynamicUpdateNotApplied",
                items: 1,
            }),
            _ => None,
        })
        .collect()
}

type TableObject = (Option<String>, Option<String>);

fn table_object<'a>(
    storage: &'a ibschema::storage::StorageMap,
    phys: &str,
) -> (Option<&'a str>, Option<&'a str>) {
    let Some(t) = storage
        .tables()
        .iter()
        .find(|t| t.phys.eq_ignore_ascii_case(phys))
    else {
        return (None, None);
    };
    if !t.md_name.is_empty() {
        return (Some(t.md_name.as_str()), None);
    }
    let owner =
        t.md.and_then(|md| storage.object(md))
            .and_then(|o| storage.try_table(o.main))
            .map(|main| main.md_name.as_str())
            .filter(|name| !name.is_empty());
    let purpose = Some(t.purpose.as_str()).filter(|p| !p.is_empty());
    match owner {
        Some(owner) => (Some(owner), purpose),
        None => (None, None),
    }
}

#[derive(Default)]
struct ObjectNames {
    values: Vec<TableObject>,
    _memory: Option<memory_budget::Reservation>,
}

fn reduced_objects(ib: &Infobase, expected: &Expected) -> Result<ObjectNames> {
    let reduced = || {
        expected
            .plans
            .iter()
            .filter(|p| matches!(p.decision, Decision::ClusteredOnly { .. }))
    };
    let memory = expected
        .extension_memory
        .as_ref()
        .ok_or_else(|| bad("missing restore metadata scope"))?;
    let hold = memory.object_names(reduced().map(|p| table_object(ib.storage(), &p.table)))?;
    let mut values = Vec::with_capacity(reduced().count());
    for plan in reduced() {
        let (object, service) = table_object(ib.storage(), &plan.table);
        values.push((object.map(str::to_owned), service.map(str::to_owned)));
    }
    Ok(ObjectNames {
        values,
        _memory: Some(hold),
    })
}

fn check_metadata(
    path: &Path,
    expected: &Expected,
    opts: &RestoreOptions<'_>,
    with_objects: bool,
) -> Result<(Vec<OpenWarning>, ObjectNames)> {
    let ib = open_check(path, opts)?;
    if ib.raw().dbschema_text()? != expected.schema.to_text()
        || ib.raw().dbnames_text()?.as_slice() != expected.dbnames.as_slice()
    {
        return Err(bad("schema or DBNames"));
    }
    match ib.configuration() {
        Some(cfg) => {
            if !same_mode(expected.compat, cfg.compatibility_mode().0) {
                return Err(bad(format!(
                    "DT compatibility mode {} differs from CONFIG {}",
                    expected.compat,
                    cfg.compatibility_mode().0
                )));
            }
        }
        None => {
            if expected.schema == seed().schema {
                if !matches!(expected.compat, 80327 | 80501) {
                    return Err(bad("unqualified no-config schema/data"));
                }
            } else {
                if expected.compat != 80501 || !ibcmd::matches(&expected.schema)? {
                    return Err(bad("unqualified no-config schema/data"));
                }
                ibcmd::check_metadata(&ib)?;
            }
        }
    }
    Ok((
        open_warnings(&ib),
        if with_objects {
            reduced_objects(&ib, expected)?
        } else {
            ObjectNames::default()
        },
    ))
}

struct FinalCheck {
    warnings: Vec<OpenWarning>,
    index_constraints: onecd::IndexConstraintSummary,
    objects: ObjectNames,
}

fn final_checks(path: &Path, expected: &Expected, opts: &RestoreOptions<'_>) -> Result<FinalCheck> {
    let (mut warnings, objects) = check_metadata(path, expected, opts, true)?;
    let db = Database::open(
        path,
        onecd::OpenOptions {
            locking: Locking::None,
            cache_bytes: opts.limits.cache_bytes,
            ..onecd::OpenOptions::read_only()
        },
    )?;
    let mut heads = TableHead::database(&expected.schema)?;
    let mut scope = application_import_scope(&heads, &db.info().tables)?;
    if let Some(extension) = &expected.extension {
        scope.extend(import_scope(
            &extension.heads,
            &db.info().tables,
            &Source::Extension(1),
        )?);
        heads.extend(extension.heads.iter().cloned());
    }
    let report = db.verify_with(onecd::VerifyOptions::for_imported_tables(&scope))?;
    if !report.violations.is_empty() {
        return Err(bad("engine verification"));
    }
    let mut expected_descrs = descriptors(
        &expected.schema,
        &expected.users_descr,
        &expected.policies_descr,
        &expected.plans,
        SystemTables {
            compat: expected.compat,
            compromised: expected.compromised,
            depot_files: expected.depot_files,
        },
    )?;
    if let Some(extension) = &expected.extension {
        expected_descrs.extend(extension.descriptors.iter().cloned());
    }
    let mut names: Vec<_> = expected_descrs.iter().map(|d| d.name.clone()).collect();
    names.sort();
    let mut actual = db.info().tables;
    actual.sort();
    if actual != names {
        return Err(bad("final catalog"));
    }
    let rows_of = |name: &str| {
        report
            .table_rows
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, c)| *c)
            .ok_or_else(|| bad(format!("final count of {name}")))
    };
    for table in ibcmd::extra_tables()? {
        if rows_of(&table.name)? != 0 {
            return Err(bad("unexpected binary-data storage rows"));
        }
    }
    let read = db.read();
    let mut actual_counts = Vec::new();
    for name in FOLDERS {
        if !has_folder(expected.compat, name) || (name == "DepotFiles" && !expected.depot_files) {
            actual_counts.push(0);
            continue;
        }
        let table = read.table(name)?;
        if whole_files(expected.compat) {
            actual_counts.push(rows_of(name)?);
            continue;
        }
        let part = table
            .descr()
            .field("PARTNO")
            .ok_or_else(|| bad("folder PARTNO"))?
            .0;
        let mut count = 0;
        for row in table.scan() {
            let (_, row) = row?;
            if matches!(row.get(part), Some(Value::Numeric(n)) if n.eq_value(&Numeric::from_i64(0)))
            {
                count += 1;
            }
        }
        actual_counts.push(count);
    }
    for name in ["V8USERS", "V8USERPWDPLCS", "V8CMSDPWDS"] {
        if name == "V8CMSDPWDS" && !expected.compromised {
            actual_counts.push(0);
            continue;
        }
        actual_counts.push(rows_of(name)?);
    }
    for head in &heads {
        actual_counts.push(rows_of(&head.phys_name)?);
    }
    if actual_counts != expected.counts {
        return Err(bad("final row/file counts"));
    }
    for d in expected_descrs {
        let table = read.table(&d.name)?;
        let mut actual = table.descr().clone();
        actual.files = [0; 3];
        if actual != d {
            return Err(bad(format!("final descriptor {}", d.name)));
        }
    }
    let t = read.table("IBVERSION")?;
    let rows = t.scan().collect::<onecd::Result<Vec<_>>>()?;
    let [(_, row)] = rows.as_slice() else {
        return Err(bad("IBVERSION cardinality"));
    };
    let (version, required) = ib_version(expected.compat);
    for (field, n) in [("IBVERSION", version), ("PLATFORMVERSIONREQ", required)] {
        let index = t
            .descr()
            .field(field)
            .ok_or_else(|| bad("IBVERSION field"))?
            .0;
        if !matches!(row.get(index), Some(Value::Numeric(value)) if value.eq_value(&Numeric::from_i64(i64::from(n))))
        {
            return Err(bad("IBVERSION policy"));
        }
    }
    let t = read.table("SCHEMASTORAGE")?;
    if let Some(extension) = &expected.extension {
        extension.verify_storage(&t)?;
    } else {
        let rows = t.scan().collect::<onecd::Result<Vec<_>>>()?;
        let [(_, row)] = rows.as_slice() else {
            return Err(bad("SCHEMASTORAGE cardinality"));
        };
        let field = |name: &str| -> Result<&Value> {
            let index = t
                .descr()
                .field(name)
                .ok_or_else(|| bad("SCHEMASTORAGE field"))?
                .0;
            row.get(index).ok_or_else(|| bad("SCHEMASTORAGE row"))
        };
        let bytes = |v: &Value| -> Result<Vec<u8>> {
            match v {
                Value::Image(BlobVal::Ref(r)) => Ok(t.blob_bytes(*r)?),
                Value::Image(BlobVal::Data(b)) => Ok(b.clone()),
                _ => Err(bad("SCHEMASTORAGE blob")),
            }
        };
        let number = |v: &Value, n: u32| matches!(v, Value::Numeric(x) if x.eq_value(&Numeric::from_i64(i64::from(n))));
        if !number(field("SCHEMAID")?, seed().schemastorage.0)
            || !number(field("STATUS")?, seed().schemastorage.1)
            || bytes(field("CURRENTSCHEMA")?)? != expected.schema.to_text()
            || bytes(field("NEWGENCREATED")?)? != seed().newgen
            || bytes(field("NEWGENDROPPED")?)? != seed().newgen
        {
            return Err(bad("SCHEMASTORAGE policy"));
        }
    }
    if rows_of("V8USERSMATKEYS")? != expected.matching_keys {
        return Err(bad("V8USERSMATKEYS row count"));
    }
    if report.index_constraints.indexes_with_duplicates != 0 {
        warnings.push(OpenWarning {
            kind: "ImportedUniqueIndexDuplicates",
            items: usize::try_from(report.index_constraints.indexes_with_duplicates)
                .map_err(|_| bad("imported index count does not fit warning items"))?,
        });
    }
    Ok(FinalCheck {
        warnings,
        index_constraints: report.index_constraints,
        objects,
    })
}
