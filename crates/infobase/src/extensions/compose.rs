use super::cas::CasSource;
use crate::config::metered::model;
use crate::config::{ConfigTxnSource, OpenLease};
use crate::maybe_charged::MaybeCharged;
use crate::raw::managed::folder_file_data_in_budgeted;
use crate::raw::{RawIb, inflate_raw};
use ibschema::dbnames::{DbName, DbNames};
use ibschema::logical::LogicalSchema;
use ibschema::rules::{self, Built, RulesOptions};
use mdconf::configinfo::ConfigInfo;
use mdconf::extension_children::decode_attribute;
use mdconf::extension_header::{InstalledHeader, ObjectBelonging};
use mdconf::extension_reader::ExtensionRoot;
use mdconf::model::{
    Child, ChildTag, LocalString, MdObject, MdRef, Prop, SubKind, SubObject, Value,
};
use mdconf::parts::RightTarget;
use mdconf::templates::Template;
use mdconf::{
    Codec, Configuration, ConfigurationExt, EntryBacking, EntryMeta, EntrySource, LoadOptions,
    LoadProfile, MdKind, StoredBytes,
};
use mdschema::{ChildSpec, KindSpec};
use memory_budget::{BudgetError, Category, Charged, Limits, MemoryBudget, MemoryLimit};
use onecd::{BlobVal, Value as Cell};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

const BUDGET: u64 = 512 << 20;

#[derive(Debug)]
pub(crate) enum ComposeError {
    Memory(BudgetError),
    Refused(String),
}

impl From<String> for ComposeError {
    fn from(why: String) -> Self {
        Self::Refused(why)
    }
}

impl From<&str> for ComposeError {
    fn from(why: &str) -> Self {
        Self::Refused(why.to_string())
    }
}

impl ComposeError {
    fn refused(reason: impl Into<String>) -> Self {
        Self::Refused(reason.into())
    }

    fn into_reason(self) -> String {
        match self {
            Self::Memory(e) => e.to_string(),
            Self::Refused(why) => why,
        }
    }

    fn prefixed(self, prefix: &str) -> Self {
        match self {
            Self::Memory(e) => Self::Memory(e),
            Self::Refused(why) => Self::Refused(format!("{prefix}: {why}")),
        }
    }
}

fn find_memory(err: &(dyn std::error::Error + 'static)) -> Option<BudgetError> {
    let mut cause = Some(err);
    while let Some(e) = cause {
        if let Some(b) = e.downcast_ref::<BudgetError>() {
            return Some(*b);
        }
        if let Some(m) = e.downcast_ref::<MemoryLimit>() {
            return Some(BudgetError::Limit(*m));
        }
        if let Some(mdconf::Error::Memory(m)) = e.downcast_ref::<mdconf::Error>() {
            return Some(BudgetError::Limit(*m));
        }
        if let Some(crate::Error::Memory(b)) = e.downcast_ref::<crate::Error>() {
            return Some(*b);
        }
        if let Some(io) = e.downcast_ref::<std::io::Error>()
            && io.kind() == std::io::ErrorKind::OutOfMemory
        {
            return Some(BudgetError::Overflow);
        }
        cause = e.source();
    }
    None
}

fn from_err(prefix: &str, err: impl std::error::Error + 'static) -> ComposeError {
    match find_memory(&err) {
        Some(mem) => ComposeError::Memory(mem),
        None => ComposeError::Refused(format!("{prefix}: {err}")),
    }
}

pub(crate) struct TransientGuard<'a> {
    lease: &'a OpenLease,
    bytes: u64,
}

impl<'a> TransientGuard<'a> {
    fn new(lease: &'a OpenLease) -> Self {
        Self { lease, bytes: 0 }
    }

    pub(crate) fn grow(&mut self, bytes: u64) -> Result<(), ComposeError> {
        if bytes == 0 {
            return Ok(());
        }
        self.lease
            .grow(bytes, false)
            .map_err(|m| ComposeError::Memory(BudgetError::Limit(m)))?;
        self.bytes = self.bytes.saturating_add(bytes);
        Ok(())
    }

    pub(crate) fn shrink(&mut self, bytes: u64) {
        let take = bytes.min(self.bytes);
        let _ = self.lease.shrink(take);
        self.bytes -= take;
    }
}

impl Drop for TransientGuard<'_> {
    fn drop(&mut self) {
        let _ = self.lease.shrink(self.bytes);
        self.bytes = 0;
    }
}

trait ExtEntries {
    fn entry_tree(&self, id: brace::Guid) -> Result<MaybeCharged<brace::Node>, ComposeError>;
    fn has_entry(&self, name: &str) -> Result<bool, ComposeError>;
}

struct Cas<'a> {
    folder: ConfigTxnSource<'a>,
    rows: HashMap<String, String>,
    manifest: String,
    entries: RefCell<HashMap<String, String>>,
}

fn hex(bytes: &[u8; 20]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl<'a> Cas<'a> {
    fn open(txn: &'a onecd::ReadTxn, generation: [u8; 20]) -> crate::Result<Self> {
        let folder = ConfigTxnSource::read(txn, "CONFIGCAS")?;
        let rows = folder
            .list()
            .map_err(|e| crate::Error::Inconsistent(format!("CONFIGCAS: {e}")))?
            .into_iter()
            .map(|e: EntryMeta| (e.name.to_ascii_lowercase(), e.name))
            .collect();
        Ok(Self {
            folder,
            rows,
            manifest: hex(&generation),
            entries: RefCell::new(HashMap::new()),
        })
    }

    fn prepare(&self, manifest: &ConfigInfo) {
        *self.entries.borrow_mut() = manifest
            .entries
            .iter()
            .map(|e| (e.name.to_ascii_lowercase(), hex(&e.stored_sha1)))
            .collect();
    }

    fn row(&self, name: &str) -> Option<String> {
        let key = if name == "configinfo" {
            self.manifest.clone()
        } else {
            self.entries
                .borrow()
                .get(&name.to_ascii_lowercase())?
                .clone()
        };
        self.rows.get(&key).cloned()
    }
}

impl EntrySource for Cas<'_> {
    fn list(&self) -> mdconf::Result<Vec<EntryMeta>> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into())
    }
    fn stored(&self, name: &str) -> mdconf::Result<Option<Vec<u8>>> {
        self.stored_bounded(name, usize::MAX)
    }
    fn stored_len(&self, name: &str) -> mdconf::Result<Option<u64>> {
        match self.row(name) {
            Some(row) => self.folder.stored_len(&row),
            None => Ok(None),
        }
    }
    fn stored_bounded(&self, name: &str, limit: usize) -> mdconf::Result<Option<Vec<u8>>> {
        match self.row(name) {
            Some(row) => self.folder.stored_bounded(&row, limit),
            None => Ok(None),
        }
    }
}

const SUBSYSTEM_CONTENT_PROP: &str = "c6690627-40cf-4741-8719-4e7feb832b84";
const SUBSYSTEM_INCLUDE_CMI_PROP: &str = "7f676314-716a-4d54-8335-a71a3857b21c";

pub(super) struct ExtConfigSource<'a> {
    inner: &'a dyn EntrySource,
    manifest: &'a ConfigInfo,
    root_stored: Vec<u8>,
    version_stored: Vec<u8>,
}

impl<'a> ExtConfigSource<'a> {
    pub(super) fn new(
        inner: &'a dyn EntrySource,
        manifest: &'a ConfigInfo,
    ) -> Result<Self, ComposeError> {
        let root_text = format!("{{2,{},}}", manifest.root_id);
        let root_stored = zraw::deflate(root_text.as_bytes(), zraw::LEVEL_1C)
            .map_err(|e| ComposeError::refused(format!("synthetic extension root: {e}")))?;
        let fmt_ver = manifest.format_version.min(216);
        let version_text = format!("{{{{{fmt_ver},0,{{{},0}}}}}}", manifest.compatibility);
        let version_stored = zraw::deflate(version_text.as_bytes(), zraw::LEVEL_1C)
            .map_err(|e| ComposeError::refused(format!("synthetic extension version: {e}")))?;
        Ok(Self {
            inner,
            manifest,
            root_stored,
            version_stored,
        })
    }

    fn synthetic(&self, name: &str) -> Option<&[u8]> {
        if name.eq_ignore_ascii_case("root") {
            Some(&self.root_stored)
        } else if name.eq_ignore_ascii_case("version") {
            Some(&self.version_stored)
        } else {
            None
        }
    }
}

impl EntrySource for ExtConfigSource<'_> {
    fn list(&self) -> mdconf::Result<Vec<EntryMeta>> {
        let zero = v8cont::V8Time(0);
        let mut out = Vec::with_capacity(self.manifest.entries.len() + 2);
        out.push(EntryMeta {
            name: "root".to_string(),
            ctime: zero,
            mtime: zero,
            attrs: 0,
        });
        out.push(EntryMeta {
            name: "version".to_string(),
            ctime: zero,
            mtime: zero,
            attrs: 0,
        });
        for e in &self.manifest.entries {
            if e.name.eq_ignore_ascii_case("root") || e.name.eq_ignore_ascii_case("version") {
                continue;
            }
            out.push(EntryMeta {
                name: e.name.clone(),
                ctime: zero,
                mtime: zero,
                attrs: 0,
            });
        }
        Ok(out)
    }

    fn stored(&self, name: &str) -> mdconf::Result<Option<Vec<u8>>> {
        if let Some(bytes) = self.synthetic(name) {
            return Ok(Some(bytes.to_vec()));
        }
        Ok(self
            .inner
            .stored_owned_bounded(name, usize::MAX)?
            .map(|b| b.as_slice().to_vec()))
    }

    fn stored_len(&self, name: &str) -> mdconf::Result<Option<u64>> {
        if let Some(bytes) = self.synthetic(name) {
            return Ok(Some(bytes.len() as u64));
        }
        self.inner.stored_len(name)
    }

    fn stored_bounded(&self, name: &str, limit: usize) -> mdconf::Result<Option<Vec<u8>>> {
        if let Some(bytes) = self.synthetic(name) {
            if bytes.len() > limit {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "synthetic entry exceeds limit",
                )
                .into());
            }
            return Ok(Some(bytes.to_vec()));
        }
        Ok(self
            .inner
            .stored_owned_bounded(name, limit)?
            .map(|b| b.as_slice().to_vec()))
    }

    fn stored_owned_bounded(
        &self,
        name: &str,
        limit: usize,
    ) -> mdconf::Result<Option<StoredBytes>> {
        if let Some(bytes) = self.synthetic(name) {
            if bytes.len() > limit {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "synthetic entry exceeds limit",
                )
                .into());
            }
            return Ok(Some(EntryBacking::Native(bytes.to_vec())));
        }
        self.inner.stored_owned_bounded(name, limit)
    }
}

impl ExtEntries for Cas<'_> {
    fn entry_tree(&self, id: brace::Guid) -> Result<MaybeCharged<brace::Node>, ComposeError> {
        let name = id.to_string();
        let stored = self
            .stored_bounded(&name, ENTRY_LIMIT)
            .map_err(|e| from_err(&format!("the entry {name}"), e))?
            .ok_or_else(|| ComposeError::refused(format!("the entry {name} is missing")))?;
        let bytes = inflate_raw(&stored).map_err(|e| from_err(&format!("the entry {name}"), e))?;
        let node =
            brace::parse_bytes(&bytes).map_err(|e| from_err(&format!("the entry {name}"), e))?;
        Ok(MaybeCharged::Legacy(node))
    }

    fn has_entry(&self, name: &str) -> Result<bool, ComposeError> {
        self.stored_len(name)
            .map(|len| len.is_some())
            .map_err(|e| from_err("the rights entry", e))
    }
}

struct MeteredCas<'a> {
    source: CasSource<'a>,
    budget: &'a MemoryBudget,
}

impl ExtEntries for MeteredCas<'_> {
    fn entry_tree(&self, id: brace::Guid) -> Result<MaybeCharged<brace::Node>, ComposeError> {
        let name = id.to_string();
        let stored = self
            .source
            .stored_owned_bounded(&name, ENTRY_LIMIT)
            .map_err(|e| from_err(&format!("the entry {name}"), e))?
            .ok_or_else(|| ComposeError::refused(format!("the entry {name} is missing")))?;
        let bytes = zraw::inflate_budgeted(
            &stored,
            zraw::DEFAULT_LIMIT,
            self.budget,
            Category::Metadata,
        )
        .map_err(|e| from_err(&format!("the entry {name}"), e))?;
        drop(stored);
        let node = brace::parse_bytes_budgeted(&bytes, self.budget, Category::Metadata)
            .map_err(|e| from_err(&format!("the entry {name}"), e))?;
        Ok(MaybeCharged::Charged(node))
    }

    fn has_entry(&self, name: &str) -> Result<bool, ComposeError> {
        self.source
            .stored_len(name)
            .map(|len| len.is_some())
            .map_err(|e| from_err("the rights entry", e))
    }
}

pub(crate) struct PreparedCompose {
    additions: Additions,
    names: Option<DbNames>,
    storage_changed: bool,
}

pub(crate) struct RebuiltCompose {
    pub(crate) schema: LogicalSchema,
    pub(crate) built: Built,
    pub(crate) templates: HashMap<brace::Guid, Template>,
    pub(crate) rollback: Rollback,
}

pub(crate) struct MeteredComposePrepare<'l, 'i> {
    pub(crate) txn: &'i onecd::ReadTxn,
    pub(crate) budget: &'i MemoryBudget,
    pub(crate) lease: &'l OpenLease,
    pub(crate) main: &'i Configuration,
    pub(crate) extension: Option<&'i LogicalSchema>,
    pub(crate) dbnames: &'i DbNames,
    pub(crate) names_len: u64,
}

pub(crate) struct PreparedMeteredCompose<'l> {
    additions: Additions,
    names: Option<DbNames>,
    names_bytes: u64,
    storage_changed: bool,
    guard: TransientGuard<'l>,
}

pub(crate) struct RebuiltMeteredCompose<'l> {
    pub(crate) schema: Charged<Arc<LogicalSchema>>,
    pub(crate) schema_len: u64,
    pub(crate) built: Built,
    pub(crate) rollback: Rollback,
    pub(crate) guard: TransientGuard<'l>,
}

struct Installed {
    id: brace::Guid,
    order: i64,
    purpose_code: i64,
    scope_code: i64,
    master_node_empty: bool,
    name: String,
    generation: Option<[u8; 20]>,
    active: bool,
}

pub(crate) fn prepare_compose(
    raw: &RawIb,
    main: &Configuration,
    extension: Option<&LogicalSchema>,
    dbnames: &DbNames,
    load_profile: LoadProfile,
) -> Result<PreparedCompose, String> {
    let budget = MemoryBudget::new(Limits::new(BUDGET));
    let txn = raw.db().read();
    let installed = installed(&txn, &budget).map_err(ComposeError::into_reason)?;
    let mut additions = Additions::default();
    let mut names: Option<DbNames> = None;
    for ext in &installed {
        if !ext.active {
            if has_ext_dbnames(raw, ext)? {
                return Err(format!("{}: the extension is not active", ext.name));
            }
            continue;
        }
        let generation = ext
            .generation
            .ok_or_else(|| format!("{}: no applied copy in ConfigCAS", ext.name))?;
        let source =
            Cas::open(&txn, generation).map_err(|e| format!("{}: ConfigCAS: {e}", ext.name))?;
        add_extension_with(
            &source,
            &source,
            &|manifest| source.prepare(manifest),
            &budget,
            load_profile,
            main,
            &mut additions,
        )
        .map_err(|e| e.prefixed(&ext.name).into_reason())?;
        merge_names_lazy(raw, ext, dbnames, &mut names)?;
    }
    let storage_changed =
        additions.affects_storage() || extension.is_some_and(|e| !e.tables.is_empty());
    Ok(PreparedCompose {
        additions,
        names,
        storage_changed,
    })
}

impl PreparedCompose {
    pub(crate) fn storage_changed(&self) -> bool {
        self.storage_changed
    }

    pub(crate) fn apply_unchanged(
        self,
        main: &mut Configuration,
    ) -> Result<HashMap<brace::Guid, Template>, String> {
        let (_rollback, templates) = self.additions.apply_in_place(main)?;
        Ok(templates)
    }

    pub(crate) fn finish_rebuilt(
        self,
        main: &mut Configuration,
        schema: &LogicalSchema,
        extension: Option<&LogicalSchema>,
        dbnames: &DbNames,
        base: &LogicalSchema,
    ) -> Result<RebuiltCompose, String> {
        let mut names = self.names.unwrap_or_else(|| dbnames.clone());
        let schema = merged_schema(schema, extension)?;
        let (rollback, templates) = self.additions.apply_in_place(main)?;
        let built_res: Result<Built, String> = (|| {
            let built = rules::build_on(
                main,
                &mut names,
                base,
                &RulesOptions {
                    skip_unsupported: false,
                },
                &schema,
            )
            .map_err(|e| format!("the rules of the model with the extensions: {e}"))?;
            if !built.allocated.is_empty() {
                return Err(format!(
                    "the rules of the model with the extensions need {} DBNames numbers no DBNames has",
                    built.allocated.len()
                ));
            }
            let diff = crate::config::check_schema(&built, &schema);
            if let Some(first) = diff.first() {
                return Err(format!(
                    "the rules of the model with the extensions differ from the merged schema: {first}"
                ));
            }
            Ok(built)
        })();
        match built_res {
            Ok(built) => Ok(RebuiltCompose {
                schema,
                built,
                templates,
                rollback,
            }),
            Err(why) => {
                rollback.undo(main);
                Err(why)
            }
        }
    }
}

pub(crate) fn prepare_compose_metered<'l>(
    input: MeteredComposePrepare<'l, '_>,
) -> Result<PreparedMeteredCompose<'l>, ComposeError> {
    let MeteredComposePrepare {
        txn,
        budget,
        lease,
        main,
        extension,
        dbnames,
        names_len,
    } = input;
    let mut guard = TransientGuard::new(lease);
    let installed = installed(txn, budget)?;
    let mut additions = Additions::default();
    let mut names: Option<DbNames> = None;
    let mut names_bytes = 0u64;
    for ext in &installed {
        if !ext.active {
            if has_ext_dbnames_metered(txn, budget, ext)? {
                return Err(ComposeError::refused(format!(
                    "{}: the extension is not active",
                    ext.name
                )));
            }
            continue;
        }
        let generation = ext.generation.ok_or_else(|| {
            ComposeError::refused(format!("{}: no applied copy in ConfigCAS", ext.name))
        })?;
        let source = CasSource::open(txn, budget, generation)
            .map_err(|e| from_err(&format!("{}: ConfigCAS", ext.name), e))?;
        let entries = MeteredCas { source, budget };
        add_extension_with(
            &entries.source,
            &entries,
            &|manifest| entries.source.prepare(manifest),
            budget,
            LoadProfile::Query,
            main,
            &mut additions,
        )
        .map_err(|e| e.prefixed(&ext.name))?;
        let extra =
            merge_names_metered_lazy(txn, budget, &mut guard, ext, dbnames, names_len, &mut names)?;
        names_bytes = names_bytes.saturating_add(extra);
    }
    let storage_changed =
        additions.affects_storage() || extension.is_some_and(|e| !e.tables.is_empty());
    Ok(PreparedMeteredCompose {
        additions,
        names,
        names_bytes,
        storage_changed,
        guard,
    })
}

impl<'l> PreparedMeteredCompose<'l> {
    pub(crate) fn storage_changed(&self) -> bool {
        self.storage_changed
    }

    pub(crate) fn apply_unchanged(self, main: &mut Configuration) -> Result<(), ComposeError> {
        let (_rollback, _templates) = self
            .additions
            .apply_in_place(main)
            .map_err(ComposeError::refused)?;
        drop(self.names);
        drop(self.guard);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish_rebuilt(
        self,
        budget: &MemoryBudget,
        main: &mut Configuration,
        schema: &LogicalSchema,
        extension: Option<&LogicalSchema>,
        dbnames: &DbNames,
        base: &LogicalSchema,
        names_len: u64,
        schema_len: u64,
        ext_schema_len: u64,
    ) -> Result<RebuiltMeteredCompose<'l>, ComposeError> {
        let PreparedMeteredCompose {
            additions,
            names,
            mut names_bytes,
            mut guard,
            ..
        } = self;
        let mut names = match names {
            Some(n) => n,
            None => {
                let base_bytes = model::PER_DBNAMES_BYTE.saturating_mul(names_len);
                guard.grow(base_bytes)?;
                names_bytes = names_bytes.saturating_add(base_bytes);
                dbnames.clone()
            }
        };
        let merged_est = schema_len.saturating_add(ext_schema_len);
        let schema_scratch = model::PER_RULES_BYTE.saturating_mul(merged_est);
        guard.grow(schema_scratch)?;
        let merged_raw = merged_schema(schema, extension).map_err(ComposeError::refused)?;
        let merged_text = merged_raw.to_text();
        drop(merged_raw);
        let merged_len = u64::try_from(merged_text.len()).unwrap_or(u64::MAX);
        let charged_schema = LogicalSchema::from_text_budgeted(&merged_text, budget)
            .map_err(|e| from_err("the merged schema", e))?
            .map(Arc::new);
        drop(merged_text);
        guard.shrink(schema_scratch);

        let (rollback, _templates) = additions
            .apply_in_place(main)
            .map_err(ComposeError::refused)?;

        let built_res: Result<Built, ComposeError> = (|| {
            let rules_bytes = model::PER_RULES_BYTE.saturating_mul(merged_len);
            guard.grow(rules_bytes)?;
            let built = rules::build_on(
                main,
                &mut names,
                base,
                &RulesOptions {
                    skip_unsupported: false,
                },
                &charged_schema,
            )
            .map_err(|e| from_err("the rules of the model with the extensions", e))?;
            if !built.allocated.is_empty() {
                return Err(ComposeError::refused(format!(
                    "the rules of the model with the extensions need {} DBNames numbers no DBNames has",
                    built.allocated.len()
                )));
            }
            let diff = crate::config::check_schema(&built, &charged_schema);
            if let Some(first) = diff.first() {
                return Err(ComposeError::refused(format!(
                    "the rules of the model with the extensions differ from the merged schema: {first}"
                )));
            }
            drop(names);
            guard.shrink(names_bytes);
            Ok(built)
        })();

        match built_res {
            Ok(built) => Ok(RebuiltMeteredCompose {
                schema: charged_schema,
                schema_len: merged_len,
                built,
                rollback,
                guard,
            }),
            Err(e) => {
                rollback.undo(main);
                Err(e)
            }
        }
    }
}

fn installed(txn: &onecd::ReadTxn, budget: &MemoryBudget) -> Result<Vec<Installed>, ComposeError> {
    let Some(table) = txn
        .find_table("_ExtensionsInfo")
        .map_err(|e| from_err("_ExtensionsInfo", e))?
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for slot in 1..table.num_slots() {
        let Some(row) = table
            .get_managed(slot, budget, Category::Metadata, super::ROW_BYTES)
            .map_err(|e| from_err("_ExtensionsInfo", e))?
        else {
            continue;
        };
        if out.len() == super::MAX_ITEMS {
            return Err(ComposeError::refused(format!(
                "more than {} extensions",
                super::MAX_ITEMS
            )));
        }
        out.push(installed_row(&table, &row, budget)?);
    }
    out.sort_by_key(|x| {
        (
            x.master_node_empty,
            x.purpose_code,
            x.scope_code,
            x.order,
            x.id,
        )
    });
    Ok(out)
}

fn installed_row(
    table: &onecd::TableRead<'_>,
    row: &[Cell],
    budget: &MemoryBudget,
) -> Result<Installed, ComposeError> {
    let bad = |what: &str| ComposeError::refused(format!("_ExtensionsInfo: the {what} of a row"));
    let id = match row.first() {
        Some(Cell::Binary(bytes)) => {
            let raw: [u8; 16] = bytes.as_slice().try_into().map_err(|_| bad("ID"))?;
            ibschema::values::RefId(raw).to_uuid()
        }
        _ => return Err(bad("ID")),
    };
    let int_col = |at: usize, what: &str| -> Result<i64, ComposeError> {
        match row.get(at) {
            Some(Cell::Numeric(n)) if n.scale() == 0 => {
                let abs = n
                    .digits()
                    .iter()
                    .try_fold(0i64, |n, d| n.checked_mul(10)?.checked_add(i64::from(*d)))
                    .ok_or_else(|| bad(what))?;
                Ok(if n.is_negative() { -abs } else { abs })
            }
            _ => Err(bad(what)),
        }
    };
    let order = int_col(1, "order")?;
    let purpose_code = int_col(4, "purpose").unwrap_or(2);
    let scope_code = int_col(5, "scope").unwrap_or(1);
    let master_node_empty = match row.get(7) {
        Some(Cell::Binary(bytes)) => bytes.iter().all(|&b| b == 0),
        _ => true,
    };
    let name = match row.get(2) {
        Some(Cell::VarChar(name)) => name.clone(),
        _ => return Err(bad("name")),
    };
    let bytes = match row.get(6) {
        Some(Cell::Image(BlobVal::Data(bytes))) => bytes.clone(),
        Some(Cell::Image(BlobVal::Ref(reference))) => {
            if reference.len as usize > super::GENERATION_BYTES {
                return Err(ComposeError::refused(format!(
                    "{name}: the zipped information is too long"
                )));
            }
            table
                .blob_bytes_managed(
                    *reference,
                    budget,
                    Category::ReaderWorking,
                    super::GENERATION_BYTES as u64 + 256,
                )
                .map_err(|e| from_err(&format!("{name}: the zipped information"), e))?
                .to_vec()
        }
        _ => {
            return Err(ComposeError::refused(format!(
                "{name}: the zipped information has another type"
            )));
        }
    };
    let generation = super::generation_key(&bytes, budget)
        .map_err(|e| from_err(&format!("{name}: the zipped information"), e))?;
    let active = super::zipped_info(&bytes, budget)
        .map_err(|e| from_err(&format!("{name}: the zipped information"), e))?
        .active;
    Ok(Installed {
        id,
        order,
        purpose_code,
        scope_code,
        master_node_empty,
        name,
        generation,
        active,
    })
}

const ENTRY_LIMIT: usize = 1 << 20;

fn is_full_own_kind(kind: MdKind) -> bool {
    matches!(
        kind,
        MdKind::Catalog
            | MdKind::Report
            | MdKind::Subsystem
            | MdKind::CommonCommand
            | MdKind::EventSubscription
            | MdKind::CommonTemplate
            | MdKind::CommandGroup
            | MdKind::DataProcessor
    )
}

fn header_extends_prop(header: &InstalledHeader<'_>, prop_guid: brace::Guid) -> bool {
    header
        .property_states()
        .any(|st| st.is_ok_and(|s| s.property_id == prop_guid && s.wire_state.raw() == "3"))
}

fn add_extension_with(
    source: &dyn EntrySource,
    entries: &dyn ExtEntries,
    prepare: &dyn Fn(&ConfigInfo),
    budget: &MemoryBudget,
    load_profile: LoadProfile,
    main: &Configuration,
    additions: &mut Additions,
) -> Result<(), ComposeError> {
    let schema = mdschema::schema().map_err(|e| from_err("the metadata schema", e))?;
    let root = ExtensionRoot::read_installed(source, budget, |manifest| {
        prepare(manifest);
        Ok(())
    })
    .map_err(|e| from_err("the root of the extension", e))?
    .ok_or_else(|| ComposeError::refused("the applied copy has no configinfo"))?;
    let subsys_content_guid = brace::Guid::parse(SUBSYSTEM_CONTENT_PROP);
    let subsys_cmi_guid = brace::Guid::parse(SUBSYSTEM_INCLUDE_CMI_PROP);
    let mut borrowed_map: HashMap<brace::Guid, brace::Guid> = HashMap::new();
    let mut full_own_ids: Vec<(MdKind, brace::Guid, String)> = Vec::new();
    let mut borrowed_subsystems: Vec<(brace::Guid, brace::Guid, bool, bool)> = Vec::new();
    let mut objects = root
        .objects(source)
        .map_err(|e| from_err("the objects of the extension", e))?;
    while let Some(object) = objects
        .next()
        .map_err(|e| from_err("an object of the extension", e))?
    {
        let header = object
            .installed_header()
            .map_err(|e| from_err("an object header of the extension", e))?;
        let kind_name = object.reference.kind.unwrap_or("Unknown");
        let path = format!("{kind_name}.{}", header.name);
        let kind = MdKind::from_name(kind_name).ok_or_else(|| {
            ComposeError::refused(format!("{path}: a kind the model does not know"))
        })?;
        match header.belonging() {
            ObjectBelonging::Own => match kind {
                MdKind::CommonPicture => {
                    let object = own_object(entries, main, additions, kind, &header)
                        .map_err(|e| e.prefixed(&path))?;
                    additions.objects.push(object);
                }
                MdKind::Role => {
                    if entries.has_entry(&format!("{}.0", header.id))? {
                        check_unique_id(main, additions, header.id)
                            .map_err(|e| e.prefixed(&path))?;
                        full_own_ids.push((kind, header.id, path));
                    } else {
                        let object = own_object(entries, main, additions, kind, &header)
                            .map_err(|e| e.prefixed(&path))?;
                        additions.objects.push(object);
                    }
                }
                MdKind::CommonModule => {
                    let mut own = own_object(entries, main, additions, kind, &header)
                        .map_err(|e| e.prefixed(&path))?;
                    let tree = entries
                        .entry_tree(object.reference.entry_id)
                        .map_err(|e| e.prefixed(&path))?;
                    let spec = schema.kind(kind_name).ok_or_else(|| {
                        ComposeError::refused(format!("{path}: a kind without a spec"))
                    })?;
                    own.props.extend(
                        common_module_props(spec, &tree)
                            .map_err(|why| ComposeError::refused(format!("{path}: {why}")))?,
                    );
                    own.modules = own_module_text(&object)
                        .map_err(|why| ComposeError::refused(format!("{path}: {why}")))?;
                    additions.objects.push(own);
                }
                k if is_full_own_kind(k) => {
                    check_unique_id(main, additions, header.id).map_err(|e| e.prefixed(&path))?;
                    full_own_ids.push((k, header.id, path));
                }
                _ => {
                    return Err(ComposeError::refused(format!(
                        "{path}: an own object of this kind"
                    )));
                }
            },
            ObjectBelonging::Adopted => {
                let owner = main
                    .find(kind, header.name)
                    .filter(|o| target_is(header.extended_object, o.id))
                    .ok_or_else(|| {
                        ComposeError::refused(format!(
                            "{path}: the borrowed object is not in the main configuration"
                        ))
                    })?;
                borrowed_map.insert(header.id, owner.id);
                if kind == MdKind::Subsystem {
                    let extends_content =
                        subsys_content_guid.is_some_and(|g| header_extends_prop(&header, g));
                    let extends_cmi =
                        subsys_cmi_guid.is_some_and(|g| header_extends_prop(&header, g));
                    if extends_content || extends_cmi {
                        borrowed_subsystems.push((
                            owner.id,
                            header.id,
                            extends_content,
                            extends_cmi,
                        ));
                    }
                    continue;
                }
                let spec = schema.kind(kind_name).ok_or_else(|| {
                    ComposeError::refused(format!("{path}: a kind without a spec"))
                })?;
                if spec.children.is_empty() && spec.subobjects.is_empty() {
                    continue;
                }
                let tree = entries
                    .entry_tree(object.reference.entry_id)
                    .map_err(|e| e.prefixed(&path))?;
                let added = own_children(entries, main, owner, spec, &tree)
                    .map_err(|e| e.prefixed(&path))?;
                if !added.is_empty() {
                    additions
                        .children
                        .push((owner.id, owner.name.clone(), added));
                }
            }
            ObjectBelonging::Unknown => {
                return Err(ComposeError::refused(format!(
                    "{path}: an unknown belonging"
                )));
            }
        }
    }
    drop(objects);
    if !full_own_ids.is_empty() || !borrowed_subsystems.is_empty() {
        let ext_src = ExtConfigSource::new(source, root.manifest())?;
        let opts = LoadOptions {
            keep_source: false,
            profile: load_profile,
            ..LoadOptions::default()
        };
        let ext_cfg = Configuration::load(&ext_src, &opts)
            .map_err(|e| from_err("decoding extension configuration", e))?;
        let mut by_id: HashMap<brace::Guid, MdObject> =
            ext_cfg.objects.into_iter().map(|o| (o.id, o)).collect();
        for (_kind, id, path) in full_own_ids {
            let Some(mut obj) = by_id.remove(&id) else {
                return Err(ComposeError::refused(format!(
                    "{path}: decoded extension lacks the object"
                )));
            };
            remap_object(&mut obj, &borrowed_map);
            collect_object_templates(&obj, &mut additions.templates);
            for gt in &obj.generated_types {
                if let Some(name) = ext_cfg.index.types.get(&gt.type_id) {
                    additions.types.push((gt.type_id, name.clone()));
                }
                if let Some(owner) = ext_cfg.index.type_owners.get(&gt.type_id) {
                    additions.type_owners.push((gt.type_id, owner.clone()));
                }
            }
            additions.objects.push(obj);
        }
        for (main_id, ext_id, extends_content, extends_cmi) in borrowed_subsystems {
            let Some(ext_sub) = by_id.get(&ext_id) else {
                continue;
            };
            let mut refs = Vec::new();
            if extends_content && let Some(Value::RefList(items)) = ext_sub.prop("Content") {
                for r in items {
                    let mut mapped = r.clone();
                    if let Some(id) = mapped.id
                        && let Some(&main_target) = borrowed_map.get(&id)
                    {
                        mapped.id = Some(main_target);
                    }
                    refs.push(mapped);
                }
            }
            let enable_cmi = extends_cmi
                && matches!(
                    ext_sub.prop("IncludeInCommandInterface"),
                    Some(Value::Bool(true))
                );
            if !refs.is_empty() || enable_cmi {
                additions
                    .subsystem_content
                    .push((main_id, refs, enable_cmi));
            }
        }
    }
    Ok(())
}

fn check_unique_id(
    main: &Configuration,
    additions: &Additions,
    id: brace::Guid,
) -> Result<(), ComposeError> {
    if main.index.objs.contains_key(&id)
        || main.object(id).is_some()
        || additions.objects.iter().any(|o| o.id == id)
    {
        return Err(ComposeError::refused(
            "an ID of the extension is in the main configuration",
        ));
    }
    Ok(())
}

fn remap_props(props: &mut [Prop], map: &HashMap<brace::Guid, brace::Guid>) {
    for p in props {
        match &mut p.value {
            Value::Ref(r) => {
                if let Some(id) = r.id
                    && let Some(&main_id) = map.get(&id)
                {
                    r.id = Some(main_id);
                }
            }
            Value::RefList(list) => {
                for r in list {
                    if let Some(id) = r.id
                        && let Some(&main_id) = map.get(&id)
                    {
                        r.id = Some(main_id);
                    }
                }
            }
            _ => {}
        }
    }
}

fn remap_children(children: &mut [Child], map: &HashMap<brace::Guid, brace::Guid>) {
    for c in children {
        remap_props(&mut c.props, map);
        remap_children(&mut c.children, map);
    }
}

fn remap_object(obj: &mut MdObject, map: &HashMap<brace::Guid, brace::Guid>) {
    if map.is_empty() {
        return;
    }
    remap_props(&mut obj.props, map);
    remap_children(&mut obj.children, map);
    for sub in &mut obj.subsystems {
        remap_object(sub, map);
    }
    if let Some(rights) = &mut obj.parts.rights {
        for o in &mut rights.objects {
            match &mut o.target {
                RightTarget::Object(id) => {
                    if let Some(&main_id) = map.get(id) {
                        *id = main_id;
                    }
                }
                RightTarget::Child { id, .. } => {
                    if let Some(&main_id) = map.get(id) {
                        *id = main_id;
                    }
                }
                RightTarget::StandardAttribute { owner, .. } => {
                    if let Some(&main_id) = map.get(owner) {
                        *owner = main_id;
                    }
                }
                RightTarget::Configuration => {}
            }
        }
    }
}

fn collect_object_templates(obj: &MdObject, out: &mut HashMap<brace::Guid, Template>) {
    if let Some(tpl) = &obj.template {
        out.insert(obj.id, tpl.clone());
    }
    for t in &obj.templates {
        if let Some(tpl) = &t.template {
            out.insert(t.id, tpl.clone());
        }
    }
    for sub in &obj.subsystems {
        collect_object_templates(sub, out);
    }
}

fn common_module_props(spec: &mdschema::KindSpec, tree: &brace::Node) -> Result<Vec<Prop>, String> {
    let mut out = Vec::new();
    for (name, p) in &spec.props {
        let (Some(path), codec) = (&p.path, p.codec) else {
            continue;
        };
        let value = match codec {
            Codec::Bool => {
                let atom = tree.get(path).and_then(brace::Node::as_atom);
                match atom {
                    Some("0") => Value::Bool(false),
                    Some("1") => Value::Bool(true),
                    _ => return Err(format!("the property {name} is not a flag")),
                }
            }
            Codec::Enum if name == "ReturnValuesReuse" => {
                let atom = tree
                    .get(path)
                    .and_then(brace::Node::as_atom)
                    .ok_or_else(|| format!("the property {name} is missing"))?;
                let text = p
                    .map
                    .get(atom)
                    .ok_or_else(|| format!("the property {name} has an unknown value"))?;
                Value::Text(text.clone())
            }
            _ => continue,
        };
        out.push(Prop {
            name: name.clone(),
            codec,
            value,
        });
    }
    Ok(out)
}

fn own_module_text(
    object: &mdconf::extension_objects::ExtensionObject<'_>,
) -> Result<Vec<mdconf::model::Module>, String> {
    let mut out = Vec::new();
    for module in object.modules().map_err(|e| e.to_string())? {
        let module = module.map_err(|e| e.to_string())?;
        if module.name() != "Module" {
            continue;
        }
        let text = module.read().map_err(|e| format!("the module: {e}"))?;
        out.push(mdconf::model::Module {
            kind: mdconf::model::ModuleKind::Module,
            source: text.as_ref().to_vec(),
        });
    }
    Ok(out)
}

fn target_is(target: Option<brace::Guid>, id: brace::Guid) -> bool {
    target.is_none_or(|t| t == brace::Guid::NIL || t == id)
}

fn group(node: &brace::Node) -> Result<(brace::Guid, &[brace::Node]), String> {
    let bad = || "a malformed collection".to_string();
    let [class, count, items @ ..] = node.as_list().ok_or_else(bad)? else {
        return Err(bad());
    };
    let class = class.as_guid().ok_or_else(bad)?;
    if count.as_atom().and_then(|c| c.parse::<usize>().ok()) != Some(items.len()) {
        return Err(bad());
    }
    Ok((class, items))
}

fn groups(node: &brace::Node, skip: usize) -> Result<&[brace::Node], String> {
    let bad = || "a malformed list of collections".to_string();
    let list = node.as_list().ok_or_else(bad)?;
    let (count, groups) = list
        .get(skip..)
        .and_then(|l| l.split_first())
        .ok_or_else(bad)?;
    if count.as_atom().and_then(|c| c.parse::<usize>().ok()) != Some(groups.len()) {
        return Err(bad());
    }
    Ok(groups)
}

fn item_header<'n>(
    item: &'n brace::Node,
    path: Option<&[usize]>,
) -> Result<InstalledHeader<'n>, String> {
    let node = path
        .and_then(|p| item.get(p))
        .ok_or("an item without a header")?;
    InstalledHeader::from_node(node).map_err(|e| format!("an item header: {e}"))
}

fn borrowed(header: &InstalledHeader<'_>) -> Result<bool, String> {
    match header.belonging() {
        ObjectBelonging::Adopted => Ok(true),
        ObjectBelonging::Own => Ok(false),
        ObjectBelonging::Unknown => Err(format!("{}: an unknown belonging", header.name)),
    }
}

fn by_class(children: &[(String, ChildSpec)], class: brace::Guid) -> Option<&ChildSpec> {
    children
        .iter()
        .find(|(id, _)| brace::Guid::parse(id) == Some(class))
        .map(|(_, cs)| cs)
}

#[derive(Default)]
struct Added {
    attributes: Vec<Child>,
    templates: Vec<SubObject>,
    sections: Vec<(brace::Guid, Vec<Child>)>,
}

impl Added {
    fn is_empty(&self) -> bool {
        self.attributes.is_empty() && self.templates.is_empty() && self.sections.is_empty()
    }
}

fn own_children(
    entries: &dyn ExtEntries,
    main: &Configuration,
    owner: &MdObject,
    spec: &KindSpec,
    tree: &brace::Node,
) -> Result<Added, ComposeError> {
    let schema = mdschema::schema().map_err(|e| from_err("the metadata schema", e))?;
    let mut added = Added::default();
    for node in groups(tree, 2)? {
        let (class, items) = group(node)?;
        if items.is_empty() {
            continue;
        }
        if let Some(cs) = by_class(&spec.children, class) {
            for item in items {
                let header = item_header(item, cs.header.as_deref())?;
                let name = header.name;
                match cs.tag.as_str() {
                    "Attribute" => {
                        if !borrowed(&header)? {
                            added.attributes.push(
                                decode_attribute(main, owner, class, false, item).ok_or_else(
                                    || format!("{name}: the own attribute does not decode"),
                                )?,
                            );
                        }
                    }
                    "TabularSection" => {
                        if !borrowed(&header)? {
                            return Err(format!("{name}: an own tabular section").into());
                        }
                        let Some(section) = owner.children.iter().find(|c| {
                            c.tag == ChildTag::TabularSection
                                && c.name == name
                                && target_is(header.extended_object, c.id)
                        }) else {
                            return Err(format!(
                                "{name}: the borrowed tabular section is not in the main object"
                            )
                            .into());
                        };
                        let mut own = Vec::new();
                        for node in groups(item, 1)? {
                            let (class, items) = group(node)?;
                            for item in items {
                                let nested = by_class(&cs.children, class).ok_or_else(|| {
                                    format!("{name}: a collection of the tabular section {class}")
                                })?;
                                let header = item_header(item, nested.header.as_deref())?;
                                if borrowed(&header)? {
                                    continue;
                                }
                                if nested.tag != "Attribute" {
                                    return Err(format!(
                                        "{name}.{}: an own {} of a tabular section",
                                        header.name, nested.tag
                                    )
                                    .into());
                                }
                                own.push(
                                    decode_attribute(main, owner, class, true, item).ok_or_else(
                                        || {
                                            format!(
                                                "{name}.{}: the own attribute does not decode",
                                                header.name
                                            )
                                        },
                                    )?,
                                );
                            }
                        }
                        if !own.is_empty() {
                            added.sections.push((section.id, own));
                        }
                    }
                    tag => {
                        if !borrowed(&header)? {
                            return Err(format!("{name}: an own {tag}").into());
                        }
                    }
                }
            }
        } else if let Some((tag, _)) = spec
            .subobjects
            .iter()
            .find(|(_, id)| brace::Guid::parse(id) == Some(class))
        {
            let path = schema
                .kind(tag)
                .and_then(|k| k.header.as_deref())
                .ok_or_else(|| format!("a {tag} without a header"))?;
            for item in items {
                let id = item
                    .as_guid()
                    .ok_or_else(|| format!("a malformed reference to a {tag}"))?;
                let sub = entries.entry_tree(id)?;
                let header = item_header(&sub, Some(path))?;
                if borrowed(&header)? {
                    continue;
                }
                if tag != "Template" {
                    return Err(format!("{}: an own {tag}", header.name).into());
                }
                added.templates.push(own_template(&header)?);
            }
        } else {
            return Err(format!("a collection {class} the kind does not have").into());
        }
    }
    Ok(added)
}

#[derive(Default)]
struct Additions {
    children: Vec<(brace::Guid, String, Added)>,
    objects: Vec<MdObject>,
    subsystem_content: Vec<(brace::Guid, Vec<MdRef>, bool)>,
    types: Vec<(brace::Guid, String)>,
    type_owners: Vec<(brace::Guid, mdconf::index::TypeOwner)>,
    templates: HashMap<brace::Guid, Template>,
}

#[derive(Default)]
pub(crate) struct Rollback {
    ops: Vec<UndoOp>,
}

enum UndoOp {
    RemoveChildrenRange {
        object_idx: usize,
        start: usize,
        count: usize,
    },
    TruncateTsChildren {
        object_idx: usize,
        ts_idx: usize,
        prev_len: usize,
    },
    TruncateTemplates {
        object_idx: usize,
        prev_len: usize,
    },
    RestoreSubs {
        owner_id: brace::Guid,
        existed: bool,
        prev_len: usize,
    },
    RestoreName {
        id: brace::Guid,
        prev: Option<String>,
    },
    RestoreObj {
        id: brace::Guid,
        prev: Option<(MdKind, Option<String>)>,
    },
    RemoveType(brace::Guid),
    RemoveTypeOwner(brace::Guid),
    TruncateOrder(usize),
    TruncateNested(usize),
    TruncateObjects(usize),
    TruncateSubsystemContent {
        sub_id: brace::Guid,
        prev_len: usize,
    },
    RestoreSubsystemPropValue {
        sub_id: brace::Guid,
        prop_idx: usize,
        prev: Value,
    },
    TruncateSubsystemProps {
        sub_id: brace::Guid,
        prev_len: usize,
    },
}

impl Rollback {
    pub(crate) fn undo(mut self, config: &mut Configuration) {
        while let Some(op) = self.ops.pop() {
            match op {
                UndoOp::RemoveChildrenRange {
                    object_idx,
                    start,
                    count,
                } => {
                    if let Some(obj) = config.objects.get_mut(object_idx) {
                        obj.children.drain(start..start + count);
                    }
                }
                UndoOp::TruncateTsChildren {
                    object_idx,
                    ts_idx,
                    prev_len,
                } => {
                    if let Some(ts) = config
                        .objects
                        .get_mut(object_idx)
                        .and_then(|o| o.children.get_mut(ts_idx))
                    {
                        ts.children.truncate(prev_len);
                    }
                }
                UndoOp::TruncateTemplates {
                    object_idx,
                    prev_len,
                } => {
                    if let Some(obj) = config.objects.get_mut(object_idx) {
                        obj.templates.truncate(prev_len);
                    }
                }
                UndoOp::RestoreSubs {
                    owner_id,
                    existed,
                    prev_len,
                } => {
                    if existed {
                        if let Some(v) = config.index.subs.get_mut(&owner_id) {
                            v.truncate(prev_len);
                        }
                    } else {
                        config.index.subs.remove(&owner_id);
                    }
                }
                UndoOp::RestoreName { id, prev } => match prev {
                    Some(old) => {
                        config.index.names.insert(id, old);
                    }
                    None => {
                        config.index.names.remove(&id);
                    }
                },
                UndoOp::RestoreObj { id, prev } => match prev {
                    Some(old) => {
                        config.index.objs.insert(id, old);
                    }
                    None => {
                        config.index.objs.remove(&id);
                    }
                },
                UndoOp::RemoveType(tid) => {
                    config.index.types.remove(&tid);
                }
                UndoOp::RemoveTypeOwner(tid) => {
                    config.index.type_owners.remove(&tid);
                }
                UndoOp::TruncateOrder(prev_len) => {
                    config.index.order.truncate(prev_len);
                }
                UndoOp::TruncateNested(prev_len) => {
                    config.index.nested.truncate(prev_len);
                }
                UndoOp::TruncateObjects(prev_len) => {
                    config.objects.truncate(prev_len);
                }
                UndoOp::TruncateSubsystemContent { sub_id, prev_len } => {
                    if let Some(sub) = find_subsystem_mut(&mut config.objects, sub_id)
                        && let Some(prop) = sub.props.iter_mut().find(|p| p.name == "Content")
                        && let Value::RefList(existing) = &mut prop.value
                    {
                        existing.truncate(prev_len);
                    }
                }
                UndoOp::RestoreSubsystemPropValue {
                    sub_id,
                    prop_idx,
                    prev,
                } => {
                    if let Some(sub) = find_subsystem_mut(&mut config.objects, sub_id)
                        && let Some(prop) = sub.props.get_mut(prop_idx)
                    {
                        prop.value = prev;
                    }
                }
                UndoOp::TruncateSubsystemProps { sub_id, prev_len } => {
                    if let Some(sub) = find_subsystem_mut(&mut config.objects, sub_id) {
                        sub.props.truncate(prev_len);
                    }
                }
            }
        }
    }
}

fn index_own_children(
    config: &mut Configuration,
    owner_name: &str,
    children: &[Child],
    rollback: &mut Rollback,
) {
    for c in children {
        let full = format!("{owner_name}.{:?}.{}", c.tag, c.name);
        let prev = config.index.names.insert(c.id, full.clone());
        rollback.ops.push(UndoOp::RestoreName { id: c.id, prev });
        if !c.children.is_empty() {
            index_own_children(config, &full, &c.children, rollback);
        }
    }
}

fn index_own_subsystems(
    config: &mut Configuration,
    parent_id: brace::Guid,
    parent_name: &str,
    subsystems: &[MdObject],
    rollback: &mut Rollback,
) {
    for s in subsystems {
        let full = format!("{parent_name}.Subsystem.{}", s.name);
        let prev_obj = config
            .index
            .objs
            .insert(s.id, (s.kind, Some(s.name.clone())));
        rollback.ops.push(UndoOp::RestoreObj {
            id: s.id,
            prev: prev_obj,
        });
        let prev_name = config.index.names.insert(s.id, full.clone());
        rollback.ops.push(UndoOp::RestoreName {
            id: s.id,
            prev: prev_name,
        });
        config.index.nested.push((s.id, parent_id));
        if !s.subsystems.is_empty() {
            index_own_subsystems(config, s.id, &full, &s.subsystems, rollback);
        }
    }
}

fn find_subsystem_mut(objects: &mut [MdObject], target_id: brace::Guid) -> Option<&mut MdObject> {
    for o in objects {
        if o.kind == MdKind::Subsystem && o.id == target_id {
            return Some(o);
        }
        if !o.subsystems.is_empty()
            && let Some(found) = find_subsystem_mut(&mut o.subsystems, target_id)
        {
            return Some(found);
        }
    }
    None
}

fn is_non_storage_own_kind(kind: MdKind) -> bool {
    matches!(
        kind,
        MdKind::CommonPicture
            | MdKind::Role
            | MdKind::CommonModule
            | MdKind::Report
            | MdKind::Subsystem
            | MdKind::CommonCommand
            | MdKind::EventSubscription
            | MdKind::CommonTemplate
            | MdKind::CommandGroup
            | MdKind::DataProcessor
    )
}

impl Additions {
    fn affects_storage(&self) -> bool {
        self.children
            .iter()
            .any(|(_, _, a)| !a.attributes.is_empty() || !a.sections.is_empty())
            || self
                .objects
                .iter()
                .any(|o| !is_non_storage_own_kind(o.kind))
    }

    fn apply_in_place(
        self,
        config: &mut Configuration,
    ) -> Result<(Rollback, HashMap<brace::Guid, Template>), String> {
        let mut rollback = Rollback::default();
        for (owner_id, owner_name, added) in self.children {
            if let Err(err) = append_children(config, owner_id, &owner_name, added, &mut rollback) {
                rollback.undo(config);
                return Err(err);
            }
        }
        for (tid, name) in self.types {
            if let std::collections::hash_map::Entry::Vacant(e) = config.index.types.entry(tid) {
                e.insert(name);
                rollback.ops.push(UndoOp::RemoveType(tid));
            }
        }
        for (tid, owner) in self.type_owners {
            if let std::collections::hash_map::Entry::Vacant(e) =
                config.index.type_owners.entry(tid)
            {
                e.insert(owner);
                rollback.ops.push(UndoOp::RemoveTypeOwner(tid));
            }
        }
        if !self.objects.is_empty() {
            rollback
                .ops
                .push(UndoOp::TruncateObjects(config.objects.len()));
            rollback
                .ops
                .push(UndoOp::TruncateOrder(config.index.order.len()));
            rollback
                .ops
                .push(UndoOp::TruncateNested(config.index.nested.len()));
            for object in self.objects {
                let (id, kind, name) = (object.id, object.kind, object.name.clone());
                let full = format!("{}.{name}", kind.as_str());
                config.index.order.push(id);
                let prev_obj = config.index.objs.insert(id, (kind, Some(name)));
                rollback.ops.push(UndoOp::RestoreObj { id, prev: prev_obj });
                let prev_name = config.index.names.insert(id, full.clone());
                rollback.ops.push(UndoOp::RestoreName {
                    id,
                    prev: prev_name,
                });
                index_own_children(config, &full, &object.children, &mut rollback);
                if !object.forms.is_empty() || !object.templates.is_empty() {
                    let existed = config.index.subs.contains_key(&id);
                    let prev_len = config.index.subs.get(&id).map_or(0, Vec::len);
                    rollback.ops.push(UndoOp::RestoreSubs {
                        owner_id: id,
                        existed,
                        prev_len,
                    });
                }
                for form in &object.forms {
                    let prev = config
                        .index
                        .names
                        .insert(form.id, format!("{full}.Form.{}", form.name));
                    rollback.ops.push(UndoOp::RestoreName { id: form.id, prev });
                    config
                        .index
                        .subs
                        .entry(id)
                        .or_default()
                        .push((SubKind::Form, form.id));
                }
                for tpl in &object.templates {
                    let prev = config
                        .index
                        .names
                        .insert(tpl.id, format!("{full}.Template.{}", tpl.name));
                    rollback.ops.push(UndoOp::RestoreName { id: tpl.id, prev });
                    config
                        .index
                        .subs
                        .entry(id)
                        .or_default()
                        .push((SubKind::Template, tpl.id));
                }
                if !object.subsystems.is_empty() {
                    index_own_subsystems(config, id, &full, &object.subsystems, &mut rollback);
                }
                config.objects.push(object);
            }
        }
        for (main_id, refs, enable_cmi) in self.subsystem_content {
            if let Some(sub) = find_subsystem_mut(&mut config.objects, main_id) {
                if !refs.is_empty() {
                    if let Some(prop) = sub.props.iter_mut().find(|p| p.name == "Content") {
                        if let Value::RefList(existing) = &mut prop.value {
                            let prev_len = existing.len();
                            for r in refs {
                                let dup = existing.iter().any(|e| {
                                    (e.id.is_some() && e.id == r.id)
                                        || (!e.name.is_empty() && e.name == r.name)
                                });
                                if !dup {
                                    existing.push(r);
                                }
                            }
                            if existing.len() > prev_len {
                                rollback.ops.push(UndoOp::TruncateSubsystemContent {
                                    sub_id: main_id,
                                    prev_len,
                                });
                            }
                        }
                    } else {
                        let prev_len = sub.props.len();
                        sub.props.push(Prop {
                            name: "Content".to_string(),
                            codec: Codec::MdList,
                            value: Value::RefList(refs),
                        });
                        rollback.ops.push(UndoOp::TruncateSubsystemProps {
                            sub_id: main_id,
                            prev_len,
                        });
                    }
                }
                if enable_cmi {
                    if let Some((prop_idx, prop)) = sub
                        .props
                        .iter_mut()
                        .enumerate()
                        .find(|(_, p)| p.name == "IncludeInCommandInterface")
                    {
                        let prev = std::mem::replace(&mut prop.value, Value::Bool(true));
                        rollback.ops.push(UndoOp::RestoreSubsystemPropValue {
                            sub_id: main_id,
                            prop_idx,
                            prev,
                        });
                    } else {
                        let prev_len = sub.props.len();
                        sub.props.push(Prop {
                            name: "IncludeInCommandInterface".to_string(),
                            codec: Codec::Bool,
                            value: Value::Bool(true),
                        });
                        rollback.ops.push(UndoOp::TruncateSubsystemProps {
                            sub_id: main_id,
                            prev_len,
                        });
                    }
                }
            }
        }
        Ok((rollback, self.templates))
    }
}

fn append_children(
    config: &mut Configuration,
    owner_id: brace::Guid,
    owner_name: &str,
    added: Added,
    rollback: &mut Rollback,
) -> Result<(), String> {
    let full_owner_name = config
        .index
        .names
        .get(&owner_id)
        .cloned()
        .ok_or_else(|| format!("{owner_name}: not in the index"))?;
    let mut names = Vec::new();
    let (object_idx, object) = config
        .objects
        .iter_mut()
        .enumerate()
        .find(|(_, o)| o.id == owner_id)
        .ok_or_else(|| format!("{owner_name}: not in the model"))?;
    if !added.attributes.is_empty() {
        let attributes = object
            .children
            .iter()
            .rposition(|c| c.tag == ChildTag::Attribute)
            .map_or(0, |i| i + 1);
        let count = added.attributes.len();
        for child in &added.attributes {
            names.push((
                child.id,
                format!("{full_owner_name}.Attribute.{}", child.name),
            ));
        }
        object
            .children
            .splice(attributes..attributes, added.attributes);
        rollback.ops.push(UndoOp::RemoveChildrenRange {
            object_idx,
            start: attributes,
            count,
        });
    }
    for (section, own) in added.sections {
        let Some((ts_idx, ts)) = object
            .children
            .iter_mut()
            .enumerate()
            .find(|(_, c)| c.tag == ChildTag::TabularSection && c.id == section)
        else {
            return Err(format!("{owner_name}: the tabular section is gone"));
        };
        let ts_name = format!("{full_owner_name}.TabularSection.{}", ts.name);
        let prev_len = ts.children.len();
        for child in own {
            names.push((child.id, format!("{ts_name}.Attribute.{}", child.name)));
            ts.children.push(child);
        }
        rollback.ops.push(UndoOp::TruncateTsChildren {
            object_idx,
            ts_idx,
            prev_len,
        });
    }
    if !added.templates.is_empty() {
        let prev_tpl_len = object.templates.len();
        let subs_existed = config.index.subs.contains_key(&owner_id);
        let subs_prev_len = config.index.subs.get(&owner_id).map_or(0, Vec::len);
        for template in added.templates {
            names.push((
                template.id,
                format!("{full_owner_name}.Template.{}", template.name),
            ));
            config
                .index
                .subs
                .entry(owner_id)
                .or_default()
                .push((SubKind::Template, template.id));
            object.templates.push(template);
        }
        rollback.ops.push(UndoOp::TruncateTemplates {
            object_idx,
            prev_len: prev_tpl_len,
        });
        rollback.ops.push(UndoOp::RestoreSubs {
            owner_id,
            existed: subs_existed,
            prev_len: subs_prev_len,
        });
    }
    for (id, name) in names {
        let prev = config.index.names.insert(id, name);
        let dup = prev.is_some();
        rollback.ops.push(UndoOp::RestoreName { id, prev });
        if dup {
            return Err(format!(
                "{owner_name}: an ID of the extension is in the main configuration"
            ));
        }
    }
    Ok(())
}

fn own_object(
    entries: &dyn ExtEntries,
    main: &Configuration,
    additions: &Additions,
    kind: MdKind,
    header: &mdconf::extension_header::InstalledHeader<'_>,
) -> Result<MdObject, ComposeError> {
    if main.index.objs.contains_key(&header.id)
        || main.object(header.id).is_some()
        || additions.objects.iter().any(|o| o.id == header.id)
    {
        return Err(ComposeError::refused(
            "an ID of the extension is in the main configuration",
        ));
    }
    if kind == MdKind::Role && entries.has_entry(&format!("{}.0", header.id))? {
        return Err(ComposeError::refused("a role of an extension with rights"));
    }
    let (name, synonym, comment) = header_texts(header).map_err(ComposeError::refused)?;
    let object = MdObject {
        kind,
        id: header.id,
        name: name.clone(),
        synonym: synonym.clone(),
        comment: comment.clone(),
        props: header_props(name, synonym, comment),
        generated_types: Vec::new(),
        this_node: None,
        children: Vec::new(),
        forms: Vec::new(),
        templates: Vec::new(),
        recalculations: Vec::new(),
        external: Vec::new(),
        subsystems: Vec::new(),
        modules: Vec::new(),
        parts: Default::default(),
        form: None,
        template: None,
        flowchart: None,
    };
    Ok(object)
}

fn header_texts(header: &InstalledHeader<'_>) -> Result<(String, LocalString, String), String> {
    let synonym = local_string(header.synonym).ok_or("the synonym does not read")?;
    Ok((header.name.to_string(), synonym, header.comment.to_string()))
}

fn header_props(name: String, synonym: LocalString, comment: String) -> Vec<Prop> {
    let text = |name: &str, value: String| Prop {
        name: name.into(),
        codec: Codec::Str,
        value: Value::Text(value),
    };
    vec![
        text("Name", name),
        Prop {
            name: "Synonym".into(),
            codec: Codec::LStr,
            value: Value::LStr(synonym),
        },
        text("Comment", comment),
    ]
}

fn own_template(header: &InstalledHeader<'_>) -> Result<SubObject, String> {
    let (name, synonym, comment) = header_texts(header)?;
    Ok(SubObject {
        kind: SubKind::Template,
        id: header.id,
        name: name.clone(),
        props: header_props(name, synonym, comment),
        module: None,
        form: None,
        template: None,
    })
}

fn local_string(node: &brace::Node) -> Option<LocalString> {
    let list = node.as_list()?;
    let count: usize = list.first()?.as_atom()?.parse().ok()?;
    if list.len() != 1 + 2 * count {
        return None;
    }
    let items = (0..count)
        .map(|i| {
            Some((
                list.get(1 + 2 * i)?.text()?.to_string(),
                list.get(2 + 2 * i)?.text()?.to_string(),
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(LocalString(items))
}

fn has_ext_dbnames(raw: &RawIb, ext: &Installed) -> Result<bool, String> {
    let file = format!("DBNames-Ext-{}", ext.id);
    let Some(found) = raw
        .folder_file("PARAMS", &file)
        .map_err(|e| format!("PARAMS {file}: {e}"))?
    else {
        return Ok(false);
    };
    let text = inflate_raw(&found.data).map_err(|e| format!("PARAMS {file}: {e}"))?;
    let own = DbNames::parse(&text).map_err(|e| format!("PARAMS {file}: {e}"))?;
    Ok(!own.entries().is_empty())
}

fn has_ext_dbnames_metered(
    txn: &onecd::ReadTxn,
    budget: &MemoryBudget,
    ext: &Installed,
) -> Result<bool, ComposeError> {
    let file = format!("DBNames-Ext-{}", ext.id);
    let prefix = format!("PARAMS {file}");
    let Some(stored) =
        folder_file_data_in_budgeted(txn, "PARAMS", &file, budget, zraw::DEFAULT_LIMIT)
            .map_err(|e| from_err(&prefix, e))?
    else {
        return Ok(false);
    };
    let text = zraw::inflate_budgeted(&stored, zraw::DEFAULT_LIMIT, budget, Category::Metadata)
        .map_err(|e| from_err(&prefix, e))?;
    drop(stored);
    let own = DbNames::parse_budgeted(&text, budget).map_err(|e| from_err(&prefix, e))?;
    Ok(!own.entries().is_empty())
}

fn merge_names_lazy(
    raw: &RawIb,
    ext: &Installed,
    dbnames: &DbNames,
    names: &mut Option<DbNames>,
) -> Result<(), String> {
    let file = format!("DBNames-Ext-{}", ext.id);
    let Some(found) = raw
        .folder_file("PARAMS", &file)
        .map_err(|e| format!("PARAMS {file}: {e}"))?
    else {
        return Ok(());
    };
    let text = inflate_raw(&found.data).map_err(|e| format!("PARAMS {file}: {e}"))?;
    let own = DbNames::parse(&text).map_err(|e| format!("PARAMS {file}: {e}"))?;
    let target = names.get_or_insert_with(|| dbnames.clone());
    merge_dbnames(&file, &own, target)
}

fn merge_names_metered_lazy(
    txn: &onecd::ReadTxn,
    budget: &MemoryBudget,
    guard: &mut TransientGuard<'_>,
    ext: &Installed,
    dbnames: &DbNames,
    names_len: u64,
    names: &mut Option<DbNames>,
) -> Result<u64, ComposeError> {
    let file = format!("DBNames-Ext-{}", ext.id);
    let prefix = format!("PARAMS {file}");
    let Some(stored) =
        folder_file_data_in_budgeted(txn, "PARAMS", &file, budget, zraw::DEFAULT_LIMIT)
            .map_err(|e| from_err(&prefix, e))?
    else {
        return Ok(0);
    };
    let text = zraw::inflate_budgeted(&stored, zraw::DEFAULT_LIMIT, budget, Category::Metadata)
        .map_err(|e| from_err(&prefix, e))?;
    drop(stored);
    let text_len = u64::try_from(text.len()).unwrap_or(u64::MAX);
    let own = DbNames::parse_budgeted(&text, budget).map_err(|e| from_err(&prefix, e))?;
    drop(text);
    let mut grown = 0u64;
    if names.is_none() {
        let base_bytes = model::PER_DBNAMES_BYTE.saturating_mul(names_len);
        guard.grow(base_bytes)?;
        grown = grown.saturating_add(base_bytes);
        *names = Some(dbnames.clone());
    }
    let extra = model::PER_DBNAMES_BYTE.saturating_mul(text_len);
    guard.grow(extra)?;
    grown = grown.saturating_add(extra);
    if let Some(target) = names.as_mut() {
        merge_dbnames(&file, &own, target).map_err(ComposeError::refused)?;
    }
    Ok(grown)
}

fn merge_dbnames(file: &str, own: &DbNames, names: &mut DbNames) -> Result<(), String> {
    for entry in own.entries() {
        match names.number(entry.uuid, &entry.purpose) {
            Some(n) if n == entry.number => {}
            Some(n) => {
                return Err(format!(
                    "PARAMS {file}: {} {} is {} in DBNames, {} in the extension",
                    entry.uuid, entry.purpose, n, entry.number
                ));
            }
            None => names
                .push(DbName {
                    uuid: entry.uuid,
                    purpose: entry.purpose.clone(),
                    number: entry.number,
                })
                .map_err(|e| format!("PARAMS {file}: {e}"))?,
        }
    }
    Ok(())
}

fn merged_schema(
    main: &LogicalSchema,
    extension: Option<&LogicalSchema>,
) -> Result<LogicalSchema, String> {
    let mut merged = main.clone();
    for table in extension.map(|e| e.tables.as_slice()).unwrap_or_default() {
        if let Some(slot) = merged.tables.iter_mut().find(|t| t.name == table.name) {
            *slot = table.clone();
        } else {
            merged.tables.push(table.clone());
        }
    }
    Ok(merged)
}
