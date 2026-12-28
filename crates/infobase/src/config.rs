use crate::error::{Error, Result};
use crate::raw::{FolderEntry, FolderIndex, FolderTxnIndex, RawIb};
use ibschema::dbnames::DbNames;
use ibschema::logical::{LogicalSchema, Table};
use ibschema::rules::{self, Built, RulesOptions};
use ibschema::storage::StorageMap;
use mdconf::ConfigurationExt;
use mdconf::{Configuration, EntryMeta, EntrySource, LoadOptions, LoadProfile, Stages};
use onecd::{DateTime, Numeric, ReadTxn};
use std::collections::HashMap;
use std::sync::Arc;
use v8cont::V8Time;

mod managed;
pub mod metered;
pub mod updates;
pub use managed::ManagedConfigTxnSource;
pub use metered::{MeteredConfigSource, OpenLease};

pub struct ConfigSource {
    index: FolderIndex,
    entries: Entries,
}

struct Entries {
    metas: Vec<EntryMeta>,
    files: Vec<usize>,
    by_name: HashMap<String, usize>,
}

impl Entries {
    fn stored(files: &[FolderEntry], table: &str) -> Result<Self> {
        let (metas, by_name) = entry_metas(files, table)?;
        Ok(Self {
            files: (0..metas.len()).collect(),
            metas,
            by_name,
        })
    }

    fn read(
        files: &[FolderEntry],
        table: &str,
        data: impl Fn(usize) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let stored = Self::stored(files, table)?;
        if !updates::is_config(table) || !stored.by_name.contains_key(updates::MARKER_NAME) {
            return Ok(stored);
        }
        let described: Vec<updates::Entry<'_>> = files
            .iter()
            .map(|file| {
                let size = file.data_size.to_string().parse().unwrap_or(u64::MAX);
                updates::Entry {
                    name: &file.name,
                    parts: updates::parts_of(size),
                    stored_size: size,
                }
            })
            .collect();
        let Some(updated) = updates::updated(&described, &mut |at| data(at))? else {
            return Ok(stored);
        };
        let mut out = Self {
            metas: Vec::with_capacity(updated.len()),
            files: Vec::with_capacity(updated.len()),
            by_name: HashMap::with_capacity(updated.len()),
        };
        for file in updated {
            let (Some(meta), Some(copy)) =
                (stored.metas.get(file.meta), stored.metas.get(file.data))
            else {
                return Err(Error::InconsistentStatic("a file of a dynamic update"));
            };
            let mut meta = meta.clone();
            meta.mtime = copy.mtime;
            if let Some(name) = file.name {
                meta.name = name;
            }
            out.by_name.insert(meta.name.clone(), out.metas.len());
            out.metas.push(meta);
            out.files.push(file.data);
        }
        Ok(out)
    }

    fn file(&self, name: &str) -> Option<usize> {
        self.files.get(*self.by_name.get(name)?).copied()
    }
}

pub fn v8time_of(d: &DateTime) -> V8Time {
    V8Time::from_civil(
        i32::from(d.year),
        u32::from(d.month),
        u32::from(d.day),
        u32::from(d.hour),
        u32::from(d.minute),
        u32::from(d.second),
    )
    .unwrap_or(V8Time(0))
}

fn attrs_of(n: &Numeric, table: &str, name: &str) -> Result<u32> {
    let bad = || Error::Inconsistent(format!("{table}: {name}: bad ATTRIBUTES"));
    if n.scale() != 0 || (n.is_negative() && n.digits().iter().any(|&d| d != 0)) {
        return Err(bad());
    }
    n.digits().iter().try_fold(0u32, |acc, &d| {
        acc.checked_mul(10)
            .and_then(|a| a.checked_add(u32::from(d)))
            .ok_or_else(bad)
    })
}

fn entry_metas(
    entries: &[FolderEntry],
    table: &str,
) -> Result<(Vec<EntryMeta>, HashMap<String, usize>)> {
    let mut metas = Vec::with_capacity(entries.len());
    let mut by_name = HashMap::new();
    for f in entries {
        let meta = EntryMeta {
            attrs: attrs_of(&f.attributes, table, &f.name)?,
            ctime: v8time_of(&f.creation),
            mtime: v8time_of(&f.modified),
            name: f.name.clone(),
        };
        by_name.entry(meta.name.clone()).or_insert(metas.len());
        metas.push(meta);
    }
    Ok((metas, by_name))
}

pub struct ConfigTxnSource<'a> {
    index: FolderTxnIndex<'a>,
    entries: Entries,
}

impl<'a> ConfigTxnSource<'a> {
    pub fn read(txn: &'a ReadTxn, table: &str) -> Result<Self> {
        let index = FolderTxnIndex::read(txn, table)?;
        let entries = Entries::read(&index.entries, table, |at| index.data(at))?;
        Ok(Self { index, entries })
    }

    pub(crate) fn read_or_stored(txn: &'a ReadTxn, table: &str) -> Result<(Self, Option<String>)> {
        match Self::read(txn, table) {
            Err(Error::DynamicUpdate(why)) => {
                let index = FolderTxnIndex::read(txn, table)?;
                let entries = Entries::stored(&index.entries, table)?;
                Ok((Self { index, entries }, Some(why)))
            }
            other => other.map(|source| (source, None)),
        }
    }

    pub fn read_bounded(
        txn: &'a ReadTxn,
        table: &str,
        max_rows: usize,
        max_name: usize,
    ) -> Result<Self> {
        let index = FolderTxnIndex::read_bounded(txn, table, max_rows, max_name)?;
        let entries = Entries::read(&index.entries, table, |at| index.data(at))?;
        Ok(Self { index, entries })
    }

    pub fn is_empty(&self) -> bool {
        self.entries.metas.is_empty()
    }
}

impl EntrySource for ConfigTxnSource<'_> {
    fn list(&self) -> mdconf::Result<Vec<EntryMeta>> {
        Ok(self.entries.metas.clone())
    }

    fn stored(&self, name: &str) -> mdconf::Result<Option<Vec<u8>>> {
        let Some(i) = self.entries.file(name) else {
            return Ok(None);
        };
        self.index
            .data(i)
            .map(Some)
            .map_err(|e| mdconf::Error::Io(std::io::Error::other(format!("{name}: {e}"))))
    }

    fn stored_len(&self, name: &str) -> mdconf::Result<Option<u64>> {
        let Some(i) = self.entries.file(name) else {
            return Ok(None);
        };
        self.index.data_len(i).map(Some).map_err(|_| {
            mdconf::Error::Io(std::io::Error::other("CONFIG stored length unavailable"))
        })
    }

    fn stored_bounded(&self, name: &str, limit: usize) -> mdconf::Result<Option<Vec<u8>>> {
        let Some(i) = self.entries.file(name) else {
            return Ok(None);
        };
        self.index
            .data_bounded(i, limit)
            .map(Some)
            .map_err(|e| mdconf::Error::Io(std::io::Error::other(format!("{name}: {e}"))))
    }
}

pub fn load_configuration_in(txn: &ReadTxn, table: &str) -> Result<Option<Configuration>> {
    let src = ConfigTxnSource::read(txn, table)?;
    load_source(&src, src.is_empty(), table)
}

impl ConfigSource {
    pub fn read(ib: &RawIb, table: &str) -> Result<ConfigSource> {
        let index = ib.folder_index(table)?;
        let entries = Entries::read(&index.entries, table, |at| index.data(at))?;
        Ok(ConfigSource { index, entries })
    }

    pub fn read_stored(ib: &RawIb, table: &str) -> Result<ConfigSource> {
        let index = ib.folder_index(table)?;
        let entries = Entries::stored(&index.entries, table)?;
        Ok(ConfigSource { index, entries })
    }

    pub fn is_empty(&self) -> bool {
        self.entries.metas.is_empty()
    }
}

impl EntrySource for ConfigSource {
    fn list(&self) -> mdconf::Result<Vec<EntryMeta>> {
        Ok(self.entries.metas.clone())
    }
    fn stored(&self, name: &str) -> mdconf::Result<Option<Vec<u8>>> {
        let Some(i) = self.entries.file(name) else {
            return Ok(None);
        };
        self.index
            .data(i)
            .map(Some)
            .map_err(|e| mdconf::Error::Io(std::io::Error::other(format!("{name}: {e}"))))
    }
    fn stored_bounded(&self, name: &str, limit: usize) -> mdconf::Result<Option<Vec<u8>>> {
        let Some(i) = self.entries.file(name) else {
            return Ok(None);
        };
        self.index
            .data_bounded(i, limit)
            .map(Some)
            .map_err(|e| mdconf::Error::Io(std::io::Error::other(format!("{name}: {e}"))))
    }
}

pub fn load_configuration(ib: &RawIb, table: &str) -> Result<Option<Configuration>> {
    load_configuration_profile(ib, table, LoadProfile::Full)
}

pub fn load_configuration_profile(
    ib: &RawIb,
    table: &str,
    profile: LoadProfile,
) -> Result<Option<Configuration>> {
    load_configuration_restoring(ib, table, profile, None)
}

pub fn load_configuration_restoring(
    ib: &RawIb,
    table: &str,
    profile: LoadProfile,
    restore: Option<std::sync::Arc<dyn mdconf::ModuleRestorer>>,
) -> Result<Option<Configuration>> {
    load_configuration_with(ib, table, profile, false, restore, &mut 0)
}

pub(crate) fn load_configuration_with(
    ib: &RawIb,
    table: &str,
    profile: LoadProfile,
    lazy_templates: bool,
    restore: Option<std::sync::Arc<dyn mdconf::ModuleRestorer>>,
    unlisted: &mut usize,
) -> Result<Option<Configuration>> {
    let src = ConfigSource::read(ib, table)?;
    *unlisted = updates::unlisted(
        src.entries.metas.iter().map(|meta| meta.name.as_str()),
        &mut |name| src.stored(name).map_err(Error::Config),
    )?;
    load_source_with(
        &src,
        src.is_empty(),
        table,
        profile,
        lazy_templates,
        restore,
    )
}

pub(crate) fn load_configuration_stored(
    ib: &RawIb,
    table: &str,
    profile: LoadProfile,
) -> Result<Option<Configuration>> {
    let (lazy_templates, restore) = (false, None);
    let src = ConfigSource::read_stored(ib, table)?;
    load_source_with(
        &src,
        src.is_empty(),
        table,
        profile,
        lazy_templates,
        restore,
    )
}

fn load_source(src: &dyn EntrySource, empty: bool, table: &str) -> Result<Option<Configuration>> {
    load_source_with(src, empty, table, LoadProfile::Full, false, None)
}

fn load_source_with(
    src: &dyn EntrySource,
    empty: bool,
    table: &str,
    profile: LoadProfile,
    lazy_templates: bool,
    restore: Option<std::sync::Arc<dyn mdconf::ModuleRestorer>>,
) -> Result<Option<Configuration>> {
    if empty {
        return Ok(None);
    }
    let (profile, extra_stages) = if lazy_templates && profile == LoadProfile::Full {
        (LoadProfile::Query, Stages::ALL.minus(Stages::TEMPLATES))
    } else {
        (profile, Stages::NONE)
    };
    let opts = LoadOptions {
        keep_source: false,
        profile,
        extra_stages,
        restore_modules: restore,
        check_form_translation: !lazy_templates,
        peek_helps: lazy_templates,
        ..LoadOptions::default()
    };
    let cfg = Configuration::load(src, &opts).map_err(|source| Error::ConfigTable {
        table: table.to_string(),
        source,
    })?;
    Ok(Some(cfg))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableDiff {
    Missing(String),
    Extra(String),
    Differs(String, Vec<u8>, Vec<u8>),
}

impl TableDiff {
    pub fn table(&self) -> &str {
        match self {
            TableDiff::Missing(n) | TableDiff::Extra(n) | TableDiff::Differs(n, ..) => n,
        }
    }
}

fn one_table(t: &Table) -> Vec<u8> {
    LogicalSchema {
        tables: vec![t.clone()],
    }
    .to_text()
}

pub fn legacy_equivalent(ours: &Table, actual: &Table) -> bool {
    table_equivalence(ours, actual).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Equivalence {
    Same,
    NoStrings,
    ReadOnly,
}

pub fn table_equivalence(ours: &Table, actual: &Table) -> Option<Equivalence> {
    let mut a = actual.clone();
    legacy_slice_index(ours, &mut a);
    legacy_journal_add_order(ours, &mut a);
    legacy_by_field_name(ours, &mut a);
    if same_but_order(ours, &a) {
        return Some(Equivalence::Same);
    }
    let written = shortened_totals_key(ours, &mut a) | ext_dimension_hash(ours, &mut a);
    let not_null = not_null_ext_dimension_value(ours, &mut a);
    if !(written || not_null) || !same_but_order(ours, &a) {
        return None;
    }
    let references = |t: &Table| {
        use ibschema::logical::TypeCode;
        t.field(ibschema::names::field::VALUE).is_some_and(|f| {
            f.types
                .iter()
                .all(|t| matches!(t.code, TypeCode::R | TypeCode::E))
        })
    };
    Some(if not_null && !references(actual) {
        Equivalence::ReadOnly
    } else {
        Equivalence::NoStrings
    })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct AccountingForms {
    pub closed: Vec<String>,
    pub empty_only: Vec<(String, Vec<String>)>,
}

pub fn accounting_forms(built: &Built, actual: &LogicalSchema) -> AccountingForms {
    let mut out = AccountingForms::default();
    for o in &built.objects {
        let of = || {
            o.tables
                .iter()
                .map(|t| t.logical.as_str())
                .filter(|n| !n.contains('.'))
                .filter_map(|n| Some((built.schema.table(n)?, actual.table(n)?)))
        };
        let forms: Vec<(String, Equivalence)> = of()
            .filter(|(o, a)| one_table(o) != one_table(a))
            .filter_map(|(o, a)| Some((o.name.clone(), table_equivalence(o, a)?)))
            .filter(|(_, e)| *e != Equivalence::Same)
            .collect();
        if forms.is_empty() {
            continue;
        }
        let strings = totals_strings(of().map(|(_, a)| a));
        out.closed.extend(
            forms
                .into_iter()
                .filter(|(_, e)| *e == Equivalence::ReadOnly || strings.is_none())
                .map(|(n, _)| n),
        );
        for (_, a) in of() {
            let of_table: Vec<String> = (a.fields.iter())
                .filter(|f| {
                    (strings.iter().flatten()).any(|d| {
                        (f.name.strip_prefix(d.as_str()))
                            .is_some_and(|side| matches!(side, "" | "Dt" | "Ct"))
                    })
                })
                .map(|f| f.name.clone())
                .collect();
            if !of_table.is_empty() {
                out.empty_only.push((a.name.clone(), of_table));
            }
        }
    }
    out
}

fn totals_strings<'a>(tables: impl Iterator<Item = &'a Table>) -> Option<Vec<String>> {
    use ibschema::logical::{TypeCode, VAR};
    use ibschema::names::purpose;
    let mut out: Vec<String> = Vec::new();
    for t in tables {
        let of = |p: &&str| numbered(&t.name, p);
        let pair = numbered(&t.name, purpose::ACC_RG_CT);
        if ![purpose::ACC_RG_AT, purpose::ACC_RG_CT, purpose::ACC_RG_ED]
            .iter()
            .any(of)
        {
            continue;
        }
        for f in &t.fields {
            if !f.types.iter().any(|t| t.code == TypeCode::S) {
                continue;
            }
            let side = |n: &'a str| n.strip_suffix("Dt").or_else(|| n.strip_suffix("Ct"));
            let name = if pair {
                side(&f.name)
            } else {
                Some(f.name.as_str())
            };
            let variable =
                matches!(f.types.as_slice(), [t] if t.length & VAR != 0 && t.length != VAR);
            match name {
                Some(n) if variable && f.nullable && numbered(n, "Fld") => {
                    if !out.iter().any(|x| x == n) {
                        out.push(n.to_string());
                    }
                }
                _ => return None,
            }
        }
    }
    Some(out)
}

fn same_but_order(ours: &Table, actual: &Table) -> bool {
    let (mut o, mut a) = (ours.clone(), actual.clone());
    sort_fields(&mut o);
    sort_fields(&mut a);
    one_table(&o) == one_table(&a)
}

fn numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn shortened_totals_key(ours: &Table, actual: &mut Table) -> bool {
    use ibschema::names::{field as f, purpose};
    if !numbered(&actual.name, purpose::ACC_RG_AT) {
        return false;
    }
    let by_period = |t: &Table| t.indexes.iter().position(|i| i.name == "ByPeriod");
    let (Some(oi), Some(ai)) = (by_period(ours), by_period(actual)) else {
        return false;
    };
    let (Some(o), Some(a)) = (ours.indexes.get(oi), actual.indexes.get(ai)) else {
        return false;
    };
    let split = |v: &[String]| match v.split_last() {
        Some((last, head)) if last == f::SPLITTER => (head.to_vec(), true),
        _ => (v.to_vec(), false),
    };
    let ((of, os), (af, as_)) = (split(&o.fields), split(&a.fields));
    let Some(last_value) = of.iter().rposition(|x| x.starts_with(f::VALUE)) else {
        return false;
    };
    let shortened = o.unique
        && !a.unique
        && os == as_
        && af.len() < of.len()
        && af.len() > last_value
        && of.starts_with(&af)
        && (a.clustered, a.flag2, a.n3, &a.list, a.n4, a.n5)
            == (o.clustered, o.flag2, o.n3, &o.list, o.n4, o.n5);
    if shortened && let Some(slot) = actual.indexes.get_mut(ai) {
        *slot = o.clone();
    }
    shortened
}

fn ext_dimension_hash(ours: &Table, actual: &mut Table) -> bool {
    use ibschema::logical::TypeCode;
    if !numbered(&actual.name, ibschema::names::purpose::ACC_RG) {
        return false;
    }
    let hash = |fl: &ibschema::logical::Field| {
        matches!(fl.name.as_str(), "EDHash" | "EDHashDt" | "EDHashCt")
            && !fl.nullable
            && matches!(fl.types.as_slice(), [t] if t.code == TypeCode::N && t.length == 10 && t.precision == 0)
            && ours.field(&fl.name).is_none()
    };
    let tail = actual.fields.iter().rev().take_while(|fl| hash(fl)).count();
    if tail == 0 || actual.fields.iter().filter(|fl| hash(fl)).count() != tail {
        return false;
    }
    actual.fields.truncate(actual.fields.len() - tail);
    true
}

fn not_null_ext_dimension_value(ours: &Table, actual: &mut Table) -> bool {
    use ibschema::names::{field as f, purpose};
    if !numbered(&actual.name, purpose::ACC_RG_ED) {
        return false;
    }
    let built_null = ours.field(f::VALUE).is_some_and(|fl| fl.nullable);
    match actual.fields.iter_mut().find(|fl| fl.name == f::VALUE) {
        Some(fl) if built_null && !fl.nullable => {
            fl.nullable = true;
            true
        }
        _ => false,
    }
}

fn legacy_journal_add_order(ours: &Table, actual: &mut Table) {
    use ibschema::names::purpose;
    if !numbered(&actual.name, purpose::DOCUMENT_JOURNAL) {
        return;
    }
    for a in actual.indexes.iter_mut() {
        let Some(o) = ours.indexes.iter().find(|o| o.name == a.name) else {
            continue;
        };
        if a.fields == o.fields || a.fields.len() != o.fields.len() || !same_index_flags(o, a) {
            continue;
        }
        let p = a
            .fields
            .iter()
            .zip(&o.fields)
            .take_while(|(x, y)| x == y)
            .count();
        let (Some(at), Some(ot)) = (a.fields.get(p..), o.fields.get(p..)) else {
            continue;
        };
        let (mut at, mut ot) = (at.to_vec(), ot.to_vec());
        if !at.iter().all(|n| n.starts_with("Fld")) {
            continue;
        }
        at.sort();
        ot.sort();
        if at == ot {
            a.fields = o.fields.clone();
        }
    }
}

fn legacy_by_field_name(ours: &Table, actual: &mut Table) {
    for a in actual.indexes.iter_mut() {
        let Some((prefix, fld)) = ["ByParentField", "ByOwnerField", "ByField"]
            .into_iter()
            .find_map(|p| a.name.strip_prefix(p).map(|rest| (p, rest)))
        else {
            continue;
        };
        if !numbered(fld, "Fld") || ours.indexes.iter().any(|o| o.name == a.name) {
            continue;
        }
        let mut cands = ours.indexes.iter().filter(|o| {
            numbered(&o.name, prefix)
                && o.fields == a.fields
                && o.fields
                    .iter()
                    .find(|f| f.starts_with("Fld"))
                    .map(String::as_str)
                    == Some(fld)
                && same_index_flags(o, a)
        });
        if let (Some(o), None) = (cands.next(), cands.next()) {
            a.name = o.name.clone();
        }
    }
    for n in actual.nested.iter_mut() {
        if let Some(o) = ours.nested.iter().find(|o| o.name == n.name) {
            legacy_by_field_name(o, n);
        }
    }
}

fn same_index_flags(o: &ibschema::logical::Index, a: &ibschema::logical::Index) -> bool {
    (
        o.unique,
        o.clustered,
        o.flag2,
        o.n3,
        &o.list,
        &o.included,
        o.n4,
        o.n5,
    ) == (
        a.unique,
        a.clustered,
        a.flag2,
        a.n3,
        &a.list,
        &a.included,
        a.n4,
        a.n5,
    )
}

fn legacy_slice_index(ours: &Table, actual: &mut Table) {
    use ibschema::names::{field as f, purpose};
    if !numbered(&actual.name, purpose::INFO_RG_SL) && !numbered(&actual.name, purpose::INFO_RG_SF)
    {
        return;
    }
    let by_dims = |t: &Table| t.indexes.iter().position(|i| i.name == purpose::BY_DIMS);
    let (Some(oi), Some(ai)) = (by_dims(ours), by_dims(actual)) else {
        return;
    };
    let (Some(o), Some(a)) = (ours.indexes.get(oi), actual.indexes.get(ai)) else {
        return;
    };
    let Some((last, dims)) = o.fields.split_last() else {
        return;
    };
    let legacy = o.clustered
        && last == f::PERIOD
        && !dims.is_empty()
        && a.unique
        && !a.clustered
        && a.fields == dims
        && (a.flag2, a.n3, &a.list, a.n4, a.n5) == (o.flag2, o.n3, &o.list, o.n4, o.n5);
    if legacy && let Some(slot) = actual.indexes.get_mut(ai) {
        *slot = o.clone();
    }
}

fn sort_fields(t: &mut Table) {
    t.fields.sort_by(|a, b| a.name.cmp(&b.name));
    t.indexes.sort_by(|a, b| a.name.cmp(&b.name));
    for n in &mut t.nested {
        sort_fields(n);
    }
}

pub fn schema_diff(ours: &LogicalSchema, actual: &LogicalSchema) -> Vec<TableDiff> {
    let mut out = Vec::new();
    for t in &actual.tables {
        match ours.table(&t.name) {
            None => out.push(TableDiff::Missing(t.name.clone())),
            Some(o) => {
                let (a, b) = (one_table(o), one_table(t));
                if a != b && !legacy_equivalent(o, t) {
                    out.push(TableDiff::Differs(t.name.clone(), a, b));
                }
            }
        }
    }
    for o in &ours.tables {
        if actual.table(&o.name).is_none() {
            out.push(TableDiff::Extra(o.name.clone()));
        }
    }
    out
}

pub fn verify_built(built: &Built, actual: &LogicalSchema) -> Result<()> {
    if !built.allocated.is_empty() {
        const SHOWN: usize = 8;
        let mut list: Vec<String> = built
            .allocated
            .iter()
            .take(SHOWN)
            .map(|n| format!("({}, {})", n.uuid, n.purpose))
            .collect();
        if built.allocated.len() > SHOWN {
            list.push("...".into());
        }
        return Err(Error::Inconsistent(format!(
            "DBNames has no number for {} (uuid, purpose) entries the configuration needs: {}",
            built.allocated.len(),
            list.join(", ")
        )));
    }
    let list: Vec<String> = schema_diff(&built.schema, actual)
        .iter()
        .map(|d| {
            let what = match d {
                TableDiff::Missing(_) => "missing",
                TableDiff::Extra(_) => "extra",
                TableDiff::Differs(..) => "differs",
            };
            format!("{} {what}", d.table())
        })
        .collect();
    if list.is_empty() {
        Ok(())
    } else {
        Err(Error::SchemaMismatch(list))
    }
}

pub fn storage_of(ib: &RawIb, base: &LogicalSchema) -> Result<StorageMap> {
    Ok(storage_and_config(ib, base)?.0)
}

pub fn storage_and_config(
    ib: &RawIb,
    base: &LogicalSchema,
) -> Result<(StorageMap, Option<Configuration>)> {
    let dbschema = Arc::new(LogicalSchema::from_text(&ib.dbschema_text()?)?);
    let Some(cfg) = load_configuration(ib, "CONFIG")? else {
        return Ok((StorageMap::from_schema(dbschema)?, None));
    };
    let mut names = DbNames::parse(&ib.dbnames_text()?)?;
    let jobs = rules::scheduled_job_links(&cfg, &names);
    let built = rules::build_on(&cfg, &mut names, base, &RulesOptions::default(), &dbschema)?;
    verify_built(&built, &dbschema)?;
    let mut map = StorageMap::new(dbschema, &built)?;
    map.set_scheduled_jobs(jobs);
    Ok((map, Some(cfg)))
}

pub fn present_service_tables(base: &LogicalSchema, names: &DbNames) -> LogicalSchema {
    LogicalSchema {
        tables: base
            .tables
            .iter()
            .filter(|t| names.number(brace::Guid::NIL, &t.name).is_some())
            .cloned()
            .collect(),
    }
}

pub fn storage_and_config_lenient(
    ib: &RawIb,
    base: &LogicalSchema,
) -> Result<(StorageMap, Option<Configuration>, Vec<String>)> {
    let dbschema = Arc::new(LogicalSchema::from_text(&ib.dbschema_text()?)?);
    let Some(cfg) = load_configuration(ib, "CONFIG")? else {
        return Ok((StorageMap::from_schema(dbschema)?, None, Vec::new()));
    };
    let mut names = DbNames::parse(&ib.dbnames_text()?)?;
    let opts = RulesOptions {
        skip_unsupported: true,
    };
    let base = present_service_tables(base, &names);
    let jobs = rules::scheduled_job_links(&cfg, &names);
    let built = rules::build_on(&cfg, &mut names, &base, &opts, &dbschema)?;
    let mut notes = check_schema(&built, &dbschema);
    let (mut map, left_out) = StorageMap::new_lenient(dbschema, &built)?;
    map.set_scheduled_jobs(jobs);
    notes.extend(left_out);
    Ok((map, Some(cfg), notes))
}

pub fn check_schema(built: &Built, actual: &LogicalSchema) -> Vec<String> {
    let mut out: Vec<String> = object_table_diffs(built, actual)
        .iter()
        .map(|d| match d {
            TableDiff::Differs(n, ours, theirs) => {
                format!("{n} differs: {}", first_difference(ours, theirs))
            }
            TableDiff::Extra(n) => format!("{n}: not in DBSCHEMA"),
            TableDiff::Missing(n) => format!("{n}: not in the built schema"),
        })
        .collect();
    out.extend(allocated_lines(built));
    out
}

pub fn object_table_diffs(built: &Built, actual: &LogicalSchema) -> Vec<TableDiff> {
    let names: std::collections::HashSet<&str> = built
        .objects
        .iter()
        .flat_map(|o| o.tables.iter())
        .map(|t| t.logical.as_str())
        .filter(|n| !n.contains('.'))
        .collect();
    let pick = |s: &LogicalSchema| LogicalSchema {
        tables: s
            .tables
            .iter()
            .filter(|t| names.contains(t.name.as_str()))
            .cloned()
            .collect(),
    };
    schema_diff(&pick(&built.schema), &pick(actual))
}

pub fn allocated_lines(built: &Built) -> Vec<String> {
    built
        .allocated
        .iter()
        .map(|n| format!("DBNames has no {} for {}", n.purpose, n.uuid))
        .collect()
}

fn first_difference(ours: &[u8], actual: &[u8]) -> String {
    let at = ours
        .iter()
        .zip(actual)
        .position(|(a, b)| a != b)
        .unwrap_or(ours.len().min(actual.len()));
    let from = at.saturating_sub(16);
    let cut = |t: &[u8]| {
        let end = (at + 24).min(t.len());
        String::from_utf8_lossy(t.get(from..end).unwrap_or_default()).replace('\n', " ")
    };
    format!(
        "at byte {at}: built `{}`, actual `{}`",
        cut(ours),
        cut(actual)
    )
}
