use crate::config::{MeteredConfigSource, OpenLease, present_service_tables};
use crate::create::{CreateOptions, create_empty};
use crate::error::{Error, Result};
use crate::maybe_charged::MaybeCharged;
use crate::pin::{self, SchemaPin, WarnWrite};
use crate::raw::RawIb;
use crate::seed::seed;
use crate::store1cd::Store1cd;
use ibschema::dbnames::DbNames;
use ibschema::logical::LogicalSchema;
use ibschema::rules::{self, Built, RulesOptions};
use ibschema::storage::{FieldId, StorageMap, TableId};
use ibschema::store::{Store, WriterGate};
use mdconf::ConfigurationExt;
use mdconf::{Configuration, LoadMeter, LoadOptions, LoadProfile};
use onecd::{Database, Format, Locking};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use crate::config::check_schema;

const SI_FILES: [&str; 3] = [
    "1a621f0f-5568-4183-bd9f-f6ef670e7090.si",
    "2203278d-ef4f-4f68-98f1-feb257d53ecc.si",
    "a07b62f0-1f01-484a-93d9-d42764cedac0.si",
];

const MIN_WRITABLE_COMPAT: u32 = 80311;

const PINNED_WHY: &str =
    "the object of a pinned table that differs from the rules is read only as a whole";

const ACCOUNTING_READ_ONLY_WHY: &str = "the accounting register has tables in a form the rules do not build (a \
     NOT NULL ext dimension value with a type that is not a reference, or EDHash or a shortened totals key with a \
     string among the ext dimensions or the dimensions without an accounting flag): read only as a whole";

const ACCOUNTING_EMPTY_ONLY_WHY: &str = "a string that is not empty in a dimension of an accounting register with \
     EDHash or a shortened totals key: its totals were not compared with 1C";

#[derive(Default)]
struct AccountingTables {
    closed: Vec<TableId>,
    empty_only: Vec<(TableId, Vec<FieldId>)>,
}

impl AccountingTables {
    fn of(
        built: &Built,
        actual: &LogicalSchema,
        map: &StorageMap,
        opts: &OpenOptions,
    ) -> AccountingTables {
        let mut forms = crate::config::accounting_forms(built, actual);
        let mut empty_only = Vec::new();
        for (name, fields) in &forms.empty_only {
            let found = map.table_by_name(name).and_then(|t| {
                let info = map.try_table(t)?;
                let ids: Option<Vec<FieldId>> =
                    fields.iter().map(|f| info.field_by_name(f)).collect();
                Some((t, ids?))
            });
            match found {
                Some(of) => empty_only.push(of),
                None => forms.closed.push(name.clone()),
            }
        }
        let closed = (built.objects.iter())
            .filter(|o| o.tables.iter().any(|t| forms.closed.contains(&t.logical)))
            .flat_map(|o| o.tables.iter())
            .filter(|t| !t.logical.contains('.'))
            .filter_map(|t| map.table_by_name(&t.logical))
            .collect();
        #[cfg(feature = "stand-writes")]
        if opts.write_accounting_strings {
            return AccountingTables::default();
        }
        #[cfg(not(feature = "stand-writes"))]
        let _ = opts;
        AccountingTables { closed, empty_only }
    }

    fn guard(&self, store: Store1cd) -> Store1cd {
        store
            .refusing_writes(&self.closed, ACCOUNTING_READ_ONLY_WHY)
            .refusing_strings(&self.empty_only, ACCOUNTING_EMPTY_ONLY_WHY)
    }
}

const EXTENSIONS_WHY: &str = "extensions";

const EXTENSIONS_UNOBSERVED_WHY: &str =
    "extensions: writes of this kind of table to its X1 twin are not observed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    ReadOnly,
    ReadWrite,
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SchemaCheck {
    #[default]
    Strict,
    Warn,
}

#[derive(Debug, Clone)]
pub struct OpenOptions {
    pub memory_budget: Option<memory_budget::MemoryBudget>,
    pub mode: OpenMode,
    pub max_dirty_bytes: usize,
    pub cache_bytes: usize,
    pub locking: Locking,
    pub schema_check: SchemaCheck,
    pub load_profile: LoadProfile,
    pub warn_write: Option<WarnWrite>,
    pub restore_modules: Option<Arc<dyn mdconf::ModuleRestorer>>,
    pub lazy_templates: bool,
    #[cfg(feature = "stand-writes")]
    pub write_accounting_strings: bool,
}

impl Default for OpenOptions {
    fn default() -> Self {
        OpenOptions::mode(OpenMode::ReadOnly)
    }
}

impl OpenOptions {
    pub fn mode(mode: OpenMode) -> OpenOptions {
        let e = onecd::OpenOptions::read_only();
        OpenOptions {
            memory_budget: None,
            mode,
            max_dirty_bytes: e.max_dirty_bytes,
            cache_bytes: e.cache_bytes,
            locking: Locking::Exclusive,
            schema_check: SchemaCheck::Strict,
            load_profile: LoadProfile::Full,
            warn_write: None,
            #[cfg(feature = "stand-writes")]
            write_accounting_strings: false,
            restore_modules: None,
            lazy_templates: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    NoSchemaStorage,
    PendingConfiguration,
    MissingSi(Vec<String>),
    Extensions,
    ReadOnlyFormat(String),
    SchemaMismatch(Vec<String>),
    UnsupportedObjects(Vec<String>),
    StoredConfiguration(String),
    UnlistedUpdates(usize),
}

pub struct Infobase {
    path: PathBuf,
    mode: OpenMode,
    raw: RawIb,
    map: Arc<StorageMap>,
    config: Option<Arc<Configuration>>,
    gate: Arc<WriterGate>,
    warnings: Vec<Warning>,
    write_refusal: Option<String>,
    pinned: Vec<TableId>,
    extension_logic: crate::extensions::ExtensionLogic,
    extension_model_refusal: Option<String>,
    extension_templates: Arc<std::collections::HashMap<brace::Guid, mdconf::templates::Template>>,
    store: Arc<Store1cd>,
    dbnames: MaybeCharged<DbNames>,
    schema: MaybeCharged<Arc<LogicalSchema>>,
    metadata: Option<OpenLease>,
}

#[cfg(feature = "calibration")]
#[doc(hidden)]
pub static OPEN_PROBE: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

#[doc(hidden)]
#[inline]
pub fn probe(stage: &str) {
    #[cfg(feature = "calibration")]
    if let Some(f) = OPEN_PROBE.get() {
        f(stage);
    }
    #[cfg(not(feature = "calibration"))]
    let _ = stage;
}

#[cfg(feature = "calibration")]
#[doc(hidden)]
pub static OPEN_INPUT_PROBE: std::sync::OnceLock<fn(&str, u64)> = std::sync::OnceLock::new();

#[doc(hidden)]
#[inline]
pub fn probe_input(name: &str, value: u64) {
    #[cfg(feature = "calibration")]
    if let Some(f) = OPEN_INPUT_PROBE.get() {
        f(name, value);
    }
    #[cfg(not(feature = "calibration"))]
    let _ = (name, value);
}

const METADATA_VALUE_LIMIT: u64 = zraw::DEFAULT_LIMIT;

fn memory(error: memory_budget::MemoryLimit) -> Error {
    Error::Memory(memory_budget::BudgetError::Limit(error))
}

fn memory_first(error: Error) -> Error {
    match error {
        Error::Engine(onecd::Error::Memory(e))
        | Error::Inflate(zraw::ManagedInflateError::Memory(e))
        | Error::Schema(ibschema::Error::Memory(e)) => Error::Memory(e),
        Error::ConfigTable {
            source: mdconf::Error::Memory(m),
            ..
        }
        | Error::Config(mdconf::Error::Memory(m)) => memory(m),
        other => {
            let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&other);
            while let Some(e) = cause {
                if let Some(b) = e.downcast_ref::<memory_budget::BudgetError>() {
                    return Error::Memory(*b);
                }
                if let Some(m) = e.downcast_ref::<memory_budget::MemoryLimit>() {
                    return memory(*m);
                }
                cause = e.source();
            }
            other
        }
    }
}

fn schema_error(error: ibschema::Error) -> Error {
    match error {
        ibschema::Error::Memory(e) => Error::Memory(e),
        other => Error::Schema(other),
    }
}

fn extension_schema_error(error: ibschema::Error, len: usize) -> Error {
    match error {
        ibschema::Error::Memory(e) => Error::Memory(e),
        other => Error::Unsupported(format!(
            "SCHEMASTORAGE: the extension schema (SCHEMAID 1, {len} bytes) does not parse: {other}"
        )),
    }
}

fn extension_moved_tables(
    map: &StorageMap,
    main: &LogicalSchema,
    extension: &LogicalSchema,
    composed: bool,
) -> Result<Vec<TableId>> {
    use ibschema::logical::Table;
    fn check(logical: &str, main: &Table, extension: &Table) -> Result<()> {
        for f in &main.fields {
            match extension.field(&f.name) {
                Some(e) if e.types == f.types && e.nullable == f.nullable => {}
                _ => {
                    return Err(Error::Inconsistent(format!(
                        "{logical}: field {} of the main schema is missing or differs in the extension schema \
                         (SCHEMASTORAGE SCHEMAID 1)",
                        f.name
                    )));
                }
            }
        }
        Ok(())
    }
    let mut moved = Vec::new();
    let push =
        |moved: &mut Vec<TableId>, logical: &str, main: &Table, extension: &Table| -> Result<()> {
            check(logical, main, extension)?;
            let id = map.table_by_name(logical).ok_or_else(|| {
                Error::Inconsistent(format!("{logical}: in DBSCHEMA but not in the storage map"))
            })?;
            moved.push(id);
            Ok(())
        };
    for et in &extension.tables {
        let Some(mt) = main.tables.iter().find(|t| t.name == et.name) else {
            if composed {
                if let Some(id) = map.table_by_name(&et.name) {
                    moved.push(id);
                }
                for en in &et.nested {
                    if let Some(id) = map.table_by_name(&format!("{}.{}", et.name, en.name)) {
                        moved.push(id);
                    }
                }
            }
            continue;
        };
        push(&mut moved, &et.name, mt, et)?;
        for en in &et.nested {
            if let Some(mn) = mt.nested.iter().find(|n| n.name == en.name) {
                push(&mut moved, &format!("{}.{}", et.name, en.name), mn, en)?;
            } else if composed
                && let Some(id) = map.table_by_name(&format!("{}.{}", et.name, en.name))
            {
                moved.push(id);
            }
        }
    }
    Ok(moved)
}

fn load_config_metered(
    txn: &onecd::ReadTxn,
    budget: &memory_budget::MemoryBudget,
    lease: &Arc<OpenLease>,
    stored: Option<&mut Option<String>>,
    unlisted: &mut usize,
) -> Result<Option<(Configuration, u64)>> {
    use crate::config::metered::model;
    probe("open:config_index");
    let src = match stored {
        Some(refused) => {
            let (src, why) =
                crate::config::ManagedConfigTxnSource::read_or_stored(txn, "CONFIG", budget)?;
            *refused = why;
            src
        }
        None => crate::config::ManagedConfigTxnSource::read_in(txn, "CONFIG", budget)?,
    };
    if src.is_empty() {
        return Ok(None);
    }
    *unlisted = crate::config::updates::unlisted(
        src.list().iter().map(|meta| meta.name.as_str()),
        &mut |name| Ok(src.stored(name)?.map(|bytes| bytes.to_vec())),
    )?;
    let entries = u64::try_from(src.list().len()).unwrap_or(u64::MAX);
    probe("open:config_load");
    lease
        .grow(
            model::PER_ENTRY
                .saturating_mul(entries)
                .saturating_add(model::CONFIG_FIXED),
            false,
        )
        .map_err(memory)?;
    let src = MeteredConfigSource::new(src, budget.clone());
    let load = LoadOptions {
        keep_source: false,
        profile: LoadProfile::Query,
        meter: Some(Arc::clone(lease) as Arc<dyn LoadMeter>),
        ..LoadOptions::default()
    };
    let cfg = Configuration::load(&src, &load).map_err(|source| match source {
        mdconf::Error::Memory(m) => memory(m),
        source => Error::ConfigTable {
            table: "CONFIG".to_string(),
            source,
        },
    })?;
    Ok(Some((cfg, entries)))
}

fn moved_refusals(
    map: &StorageMap,
    moved: &[TableId],
    composed: bool,
) -> (Vec<TableId>, Vec<TableId>) {
    if !composed {
        return (moved.to_vec(), Vec::new());
    }
    let catalog = |id: TableId| {
        map.try_table(id).is_some_and(|t| {
            t.owner.is_none()
                && t.logical.trim_end_matches(|c: char| c.is_ascii_digit())
                    == ibschema::names::purpose::REFERENCE
        })
    };
    let mut unobserved: Vec<TableId> = moved.iter().copied().filter(|&id| !catalog(id)).collect();
    for (n, t) in map.tables().iter().enumerate() {
        let Ok(n) = u32::try_from(n) else { continue };
        let id = TableId(n);
        if t.owner.is_some_and(|o| moved.contains(&o) && catalog(o)) && !unobserved.contains(&id) {
            unobserved.push(id);
        }
    }
    (Vec::new(), unobserved)
}

fn unlisted_twins(db: &Database, map: &StorageMap, moved: &[TableId]) -> Vec<TableId> {
    let names = db.read().table_names();
    map.tables()
        .iter()
        .enumerate()
        .filter_map(|(n, t)| {
            let id = TableId(u32::try_from(n).ok()?);
            let twin = format!("{}X1", t.phys);
            (!moved.contains(&id) && names.iter().any(|x| x.eq_ignore_ascii_case(&twin)))
                .then_some(id)
        })
        .collect()
}

pub(crate) fn configuration_in_budget(
    file: &Path,
    budget: &memory_budget::MemoryBudget,
) -> Result<Option<Configuration>> {
    let fixed = OpenLease::reserve_fixed(budget)?;
    let db = Database::open(
        file,
        onecd::OpenOptions {
            memory_budget: Some(budget.clone()),
            locking: Locking::None,
            ..onecd::OpenOptions::read_only()
        },
    )
    .map_err(|e| memory_first(e.into()))?;
    let db = Arc::new(db);
    let evictor: std::sync::Weak<dyn memory_budget::Evictor + Send> =
        Arc::<Database>::downgrade(&db);
    let budget = budget.try_with_evictor(evictor)?;
    let lease = Arc::new(OpenLease::new(
        fixed,
        Arc::clone(&db) as Arc<dyn memory_budget::Evictor + Send>,
    ));
    let txn = db.read();
    let mut stored = None;
    let cfg = load_config_metered(&txn, &budget, &lease, Some(&mut stored), &mut 0)
        .map_err(memory_first)?;
    Ok(cfg.map(|(cfg, _)| cfg))
}

impl Infobase {
    pub fn open(path: &Path, opts: OpenOptions) -> Result<Infobase> {
        Self::open_with(path, opts, false)
    }

    pub(crate) fn open_carried_over(path: &Path, opts: OpenOptions) -> Result<Infobase> {
        Self::open_with(path, opts, true)
    }

    fn open_with(path: &Path, opts: OpenOptions, stored_configuration: bool) -> Result<Infobase> {
        let file = if path.is_dir() {
            path.join("1Cv8.1CD")
        } else {
            path.to_path_buf()
        };
        if let Some(request) = &opts.warn_write {
            if opts.mode != OpenMode::ReadWrite || opts.schema_check != SchemaCheck::Warn {
                return Err(Error::Unsupported(
                    "warn_write needs OpenMode::ReadWrite and SchemaCheck::Warn".into(),
                ));
            }
            pin::check_file(&file, &request.sealed_sha256)?;
        }
        let mut eo = onecd::OpenOptions {
            memory_budget: opts.memory_budget.clone(),
            locking: opts.locking,
            cache_bytes: opts.cache_bytes,
            max_dirty_bytes: opts.max_dirty_bytes,
            ..onecd::OpenOptions::read_only()
        };
        if opts.mode == OpenMode::ReadWrite {
            eo.mode = onecd::Mode::ReadWrite;
        }
        let fixed = match &opts.memory_budget {
            Some(budget)
                if opts.load_profile == LoadProfile::Query && opts.mode != OpenMode::ReadWrite =>
            {
                Some(OpenLease::reserve_fixed(budget)?)
            }
            _ => None,
        };
        let mut extension_logic = if opts.mode == OpenMode::ReadWrite {
            crate::extensions::ExtensionLogic::read(&file)
        } else {
            crate::extensions::ExtensionLogic::default()
        };
        let db = match Database::open(&file, eo) {
            Ok(db) => Arc::new(db),
            Err(onecd::Error::Unsupported(onecd::Unsupported::WriteLegacyFormat)) => {
                return Err(Error::Unsupported("8.2.14 format: read only".into()));
            }
            Err(e) if fixed.is_some() => return Err(memory_first(e.into())),
            Err(e) => return Err(e.into()),
        };
        let legacy = db.info().format == Format::V8214;
        if let (Some(fixed), Some(budget)) = (fixed, &opts.memory_budget) {
            return Self::open_metered(
                file,
                &opts,
                stored_configuration,
                budget.clone(),
                fixed,
                db,
                legacy,
            )
            .map_err(memory_first);
        }
        let raw = RawIb::from_db(db);

        let dbnames = DbNames::parse(&raw.dbnames_text()?)?;
        let schema_text = raw.dbschema_text()?;
        let schema = Arc::new(LogicalSchema::from_text(&schema_text)?);
        let mut warnings = Vec::new();
        let mut extension_schema = None;
        match raw.schema_storage_state()? {
            None => warnings.push(Warning::NoSchemaStorage),
            Some((s, _)) if s.current != schema_text => {
                return Err(Error::Inconsistent(
                    "SCHEMASTORAGE.CURRENTSCHEMA differs from DBSCHEMA".into(),
                ));
            }
            Some((_, Some(text))) => {
                extension_schema = Some(
                    LogicalSchema::from_text(&text)
                        .map_err(|e| extension_schema_error(e, text.len()))?,
                );
            }
            Some((_, None)) => {}
        }
        let extension_storage = extension_schema.is_some();
        if extension_storage {
            warnings.push(Warning::Extensions);
        }

        let mut write_refusal = None;
        let mut pinned = Vec::new();
        let mut closed = Vec::new();
        let mut accounting = AccountingTables::default();
        let kept_schema = MaybeCharged::Legacy(Arc::clone(&schema));
        let main_schema = Arc::clone(&schema);
        let mut extension_rows = false;
        let mut extension_rows_checked = false;
        let mut extension_model_refusal = None;
        let mut extension_templates = std::collections::HashMap::new();
        let mut composed = false;
        let mut composable = false;
        let (map, config) = if opts.mode == OpenMode::Raw {
            write_refusal = Some("raw mode".to_string());
            (StorageMap::from_schema(schema)?, None)
        } else {
            let mut unlisted = 0;
            let loaded = match crate::config::load_configuration_with(
                &raw,
                "CONFIG",
                opts.load_profile,
                opts.lazy_templates,
                opts.restore_modules.clone(),
                &mut unlisted,
            ) {
                Err(Error::DynamicUpdate(why)) if stored_configuration => {
                    warnings.push(Warning::StoredConfiguration(why));
                    crate::config::load_configuration_stored(&raw, "CONFIG", opts.load_profile)?
                }
                other => other?,
            };
            warnings.extend((unlisted > 0).then_some(Warning::UnlistedUpdates(unlisted)));
            match loaded {
                None => (StorageMap::from_schema(schema)?, None),
                Some(mut cfg) => {
                    let warn = opts.schema_check == SchemaCheck::Warn;
                    let base = present_service_tables(&seed().schema, &dbnames);
                    let built = rules::build_on(
                        &cfg,
                        &mut dbnames.clone(),
                        &base,
                        &RulesOptions {
                            skip_unsupported: warn,
                        },
                        &schema,
                    )?;
                    let actual = Arc::clone(&schema);
                    let mut diff = check_schema(&built, &actual);
                    if !diff.is_empty() && !warn {
                        return Err(Error::SchemaMismatch(diff));
                    }
                    composable = diff.is_empty() && built.skipped.is_empty();
                    let mut rebuilt_map: Option<StorageMap> = None;
                    let mut main_built = Some(built);
                    if composable {
                        if let Some(t) = actual.table("ExtensionsInfo") {
                            let phys = ibschema::columns::phys_table_name(t, None);
                            if !raw.has_table(&phys) {
                                return Err(Error::Inconsistent(format!(
                                    "ExtensionsInfo is in DBSCHEMA but the 1CD has no table {phys}"
                                )));
                            }
                            extension_rows = raw.has_rows(&phys)?;
                            if !extension_rows {
                                extension_logic = crate::extensions::ExtensionLogic::default();
                            }
                        } else {
                            extension_logic = crate::extensions::ExtensionLogic::default();
                        }
                        extension_rows_checked = true;
                        if extension_storage || extension_rows {
                            match crate::extensions::prepare_compose(
                                &raw,
                                &cfg,
                                extension_schema.as_ref(),
                                &dbnames,
                                opts.load_profile,
                            ) {
                                Ok(prepared) if !prepared.storage_changed() => {
                                    match prepared.apply_unchanged(&mut cfg) {
                                        Ok(templates) => {
                                            composed = true;
                                            extension_templates = templates;
                                        }
                                        Err(why) => {
                                            extension_model_refusal = Some(why);
                                        }
                                    }
                                }
                                Ok(prepared) => {
                                    main_built = None;
                                    match prepared.finish_rebuilt(
                                        &mut cfg,
                                        &main_schema,
                                        extension_schema.as_ref(),
                                        &dbnames,
                                        &base,
                                    ) {
                                        Ok(rebuilt) => {
                                            let merged_arc = Arc::new(rebuilt.schema);
                                            match StorageMap::new(
                                                Arc::clone(&merged_arc),
                                                &rebuilt.built,
                                            ) {
                                                Ok(mut map) => {
                                                    map.set_scheduled_jobs(
                                                        rules::scheduled_job_links(&cfg, &dbnames),
                                                    );
                                                    accounting = AccountingTables::of(
                                                        &rebuilt.built,
                                                        &merged_arc,
                                                        &map,
                                                        &opts,
                                                    );
                                                    if let Some(request) = &opts.warn_write {
                                                        (pinned, closed) = pin::check_pin(
                                                            &request.pin,
                                                            &rebuilt.built,
                                                            &merged_arc,
                                                            &[],
                                                            &map,
                                                            raw.db(),
                                                        )?;
                                                    }
                                                    composed = true;
                                                    extension_templates = rebuilt.templates;
                                                    rebuilt_map = Some(map);
                                                }
                                                Err(e) => {
                                                    rebuilt.rollback.undo(&mut cfg);
                                                    extension_model_refusal = Some(format!(
                                                        "the storage map of the model with the extensions: {e}"
                                                    ));
                                                }
                                            }
                                        }
                                        Err(why) => {
                                            extension_model_refusal = Some(why);
                                        }
                                    }
                                }
                                Err(why) => {
                                    extension_model_refusal = Some(why);
                                }
                            }
                        }
                    }
                    let map = match rebuilt_map {
                        Some(map) => map,
                        None => {
                            let built = match main_built {
                                Some(b) => b,
                                None => rules::build_on(
                                    &cfg,
                                    &mut dbnames.clone(),
                                    &base,
                                    &RulesOptions {
                                        skip_unsupported: warn,
                                    },
                                    &schema,
                                )?,
                            };
                            let mut left_out = Vec::new();
                            let mut map = if diff.is_empty() {
                                StorageMap::new(schema, &built)?
                            } else {
                                let (map, notes) = StorageMap::new_lenient(schema, &built)?;
                                left_out.clone_from(&notes);
                                diff.extend(notes);
                                map
                            };
                            map.set_scheduled_jobs(rules::scheduled_job_links(&cfg, &dbnames));
                            let pinned_open = opts.warn_write.is_some();
                            if let Some(request) = &opts.warn_write {
                                (pinned, closed) = pin::check_pin(
                                    &request.pin,
                                    &built,
                                    &actual,
                                    &left_out,
                                    &map,
                                    raw.db(),
                                )?;
                            }
                            accounting = AccountingTables::of(&built, &actual, &map, &opts);
                            if !diff.is_empty() {
                                if !pinned_open {
                                    write_refusal.get_or_insert_with(|| {
                                        "schema differs from the rules".to_string()
                                    });
                                }
                                warnings.push(Warning::SchemaMismatch(diff));
                            }
                            if !built.skipped.is_empty() {
                                write_refusal
                                    .get_or_insert_with(|| "kinds without rules".to_string());
                                warnings.push(Warning::UnsupportedObjects(built.skipped.clone()));
                            }
                            map
                        }
                    };
                    (map, Some(Arc::new(cfg)))
                }
            }
        };
        if let Some(request) = &opts.warn_write
            && config.is_none()
            && request.pin != SchemaPin::default()
        {
            return Err(Error::SchemaPin(vec![
                "the base has no configuration, so it has none of the pinned differences".into(),
            ]));
        }

        if raw.has_rows("CONFIGSAVE")? {
            warnings.push(Warning::PendingConfiguration);
        }
        if raw.has_rows("CONFIG")? {
            let mut missing = Vec::new();
            for n in SI_FILES {
                if raw.folder_file("PARAMS", n)?.is_none() {
                    missing.push(n.to_string());
                }
            }
            if !missing.is_empty() {
                warnings.push(Warning::MissingSi(missing));
            }
        }
        if let Some(cfg) = &config {
            let c = cfg.compatibility_mode().0;
            if c < MIN_WRITABLE_COMPAT {
                warnings.push(Warning::ReadOnlyFormat(format!(
                    "compatibility mode {c} is below {MIN_WRITABLE_COMPAT}"
                )));
            }
        }
        if !extension_rows_checked {
            if let Some(t) = map
                .table_by_name("ExtensionsInfo")
                .and_then(|id| map.tables().get(id.0 as usize))
            {
                if !raw.has_table(&t.phys) {
                    return Err(Error::Inconsistent(format!(
                        "ExtensionsInfo is in DBSCHEMA but the 1CD has no table {}",
                        t.phys
                    )));
                }
                let rows = raw.has_rows(&t.phys)?;
                extension_rows = rows;
                if !rows {
                    extension_logic = crate::extensions::ExtensionLogic::default();
                }
            } else {
                extension_logic = crate::extensions::ExtensionLogic::default();
            }
        }
        if extension_rows && !extension_storage {
            warnings.push(Warning::Extensions);
        }
        if config.is_some() && !composable && (extension_storage || extension_rows) {
            extension_model_refusal = Some("the main model differs from the rules".into());
        }
        if legacy {
            warnings.push(Warning::ReadOnlyFormat("8.2.14 format".into()));
        }
        if opts.mode == OpenMode::ReadWrite
            && let Some(Warning::ReadOnlyFormat(why)) = warnings
                .iter()
                .find(|w| matches!(w, Warning::ReadOnlyFormat(_)))
        {
            return Err(Error::Unsupported(format!("{why}: read only")));
        }
        if opts.mode == OpenMode::ReadWrite
            && let Some(why) = &write_refusal
            && warnings.iter().any(|w| {
                matches!(
                    w,
                    Warning::SchemaMismatch(_) | Warning::UnsupportedObjects(_)
                )
            })
        {
            return Err(Error::Unsupported(format!("{why}: read only")));
        }
        let gate = WriterGate::new();
        let moved = match &extension_schema {
            Some(extension) => extension_moved_tables(&map, &main_schema, extension, composed)?,
            None => Vec::new(),
        };
        let (mut refused, unobserved) = moved_refusals(&map, &moved, composed);
        refused.extend(unlisted_twins(raw.db(), &map, &moved));
        let store = accounting.guard(
            Store1cd::new_with_extension_tables(
                Arc::clone(raw.db_arc()),
                Arc::new(map),
                Arc::clone(&gate),
                write_refusal.clone(),
                &moved,
            )?
            .refusing_writes(&unobserved, EXTENSIONS_UNOBSERVED_WHY)
            .refusing_writes(&refused, EXTENSIONS_WHY)
            .refusing_writes(&closed, PINNED_WHY),
        );
        let store = Arc::new(store);
        let map = Arc::clone(store.map());
        Ok(Infobase {
            path: file,
            mode: opts.mode,
            raw,
            map,
            config,
            gate,
            warnings,
            write_refusal,
            pinned,
            extension_logic,
            extension_model_refusal,
            extension_templates: Arc::new(extension_templates),
            store,
            dbnames: MaybeCharged::Legacy(dbnames),
            schema: kept_schema,
            metadata: None,
        })
    }

    fn open_metered(
        file: PathBuf,
        opts: &OpenOptions,
        stored_configuration: bool,
        budget: memory_budget::MemoryBudget,
        fixed: memory_budget::Reservation,
        db: Arc<Database>,
        legacy: bool,
    ) -> Result<Infobase> {
        use crate::config::metered::model;
        use crate::raw::managed::{
            dbnames_text_in_budgeted, dbschema_text_in_budgeted, folder_file_data_in_budgeted,
            has_rows_in_budgeted, schema_storage_extension_in_budgeted,
            schema_storage_main_in_budgeted,
        };
        let evictor: std::sync::Weak<dyn memory_budget::Evictor + Send> =
            Arc::<Database>::downgrade(&db);
        let budget = budget.try_with_evictor(evictor)?;
        let lease = Arc::new(OpenLease::new(
            fixed,
            Arc::clone(&db) as Arc<dyn memory_budget::Evictor + Send>,
        ));
        let grow = |bytes: u64, retained: bool| lease.grow(bytes, retained).map_err(memory);
        let raw = RawIb::from_db(Arc::clone(&db));
        let txn = db.read();
        probe("open:dbnames");
        let names_text = dbnames_text_in_budgeted(&txn, &budget, METADATA_VALUE_LIMIT)?;
        let names_len = u64::try_from(names_text.len()).unwrap_or(u64::MAX);
        let dbnames = DbNames::parse_budgeted(&names_text, &budget).map_err(schema_error)?;
        drop(names_text);
        probe("open:dbschema");
        let schema_text = dbschema_text_in_budgeted(&txn, &budget, METADATA_VALUE_LIMIT)?;
        let schema_len = u64::try_from(schema_text.len()).unwrap_or(u64::MAX);
        let schema = LogicalSchema::from_text_budgeted(&schema_text, &budget)
            .map_err(schema_error)?
            .map(Arc::new);
        probe("open:schema_storage");
        let mut warnings = Vec::new();
        let mut extension_storage = false;
        match schema_storage_main_in_budgeted(&txn, &budget, METADATA_VALUE_LIMIT)? {
            None => warnings.push(Warning::NoSchemaStorage),
            Some((current, _)) if current.as_slice() != schema_text.as_slice() => {
                return Err(Error::Inconsistent(
                    "SCHEMASTORAGE.CURRENTSCHEMA differs from DBSCHEMA".into(),
                ));
            }
            Some((_, extensions)) => extension_storage = extensions,
        }
        drop(schema_text);
        let (extension_schema, ext_schema_len) = if extension_storage {
            let text = schema_storage_extension_in_budgeted(&txn, &budget, METADATA_VALUE_LIMIT)?
                .ok_or(Error::InconsistentStatic(
                "SCHEMASTORAGE: the extension row disappeared",
            ))?;
            let ext_len = u64::try_from(text.len()).unwrap_or(u64::MAX);
            let parsed = LogicalSchema::from_text_budgeted(&text, &budget)
                .map_err(|e| extension_schema_error(e, text.len()))?;
            (Some(parsed), ext_len)
        } else {
            (None, 0)
        };
        if extension_storage {
            warnings.push(Warning::Extensions);
        }
        let mut extension_rows = false;
        let mut extension_rows_checked = false;
        let mut extension_model_refusal = None;
        let mut effective_schema_len = schema_len;
        let mut composable = false;

        let mut write_refusal = None;
        let mut accounting = AccountingTables::default();
        let plain_map = |grow: &dyn Fn(u64, bool) -> Result<()>,
                         schema: &memory_budget::Charged<Arc<LogicalSchema>>|
         -> Result<StorageMap> {
            grow(model::PER_MAP_BYTE.saturating_mul(schema_len), true)?;
            Ok(StorageMap::from_schema(Arc::clone(schema))?)
        };
        let (map, config, schema, old_schema) = if opts.mode == OpenMode::Raw {
            write_refusal = Some("raw mode".to_string());
            let map = plain_map(&grow, &schema)?;
            (map, None, schema, None)
        } else {
            let mut stored = None;
            let mut unlisted = 0;
            let loaded = load_config_metered(
                &txn,
                &budget,
                &lease,
                stored_configuration.then_some(&mut stored),
                &mut unlisted,
            )?;
            warnings.extend((unlisted > 0).then_some(Warning::UnlistedUpdates(unlisted)));
            warnings.extend(stored.map(Warning::StoredConfiguration));
            match loaded {
                None => {
                    let map = plain_map(&grow, &schema)?;
                    (map, None, schema, None)
                }
                Some((mut cfg, entries)) => {
                    let (decoded, inflated) = lease.admitted();
                    probe_input("entries", entries);
                    probe_input("decoded_entries", decoded);
                    probe_input("inflated_bytes", inflated);
                    let (held, copied) = lease.admitted_shapes();
                    probe_input("held_max", held);
                    probe_input("copied_bytes", copied);
                    probe_input("dbnames_bytes", names_len);
                    probe_input("dbschema_bytes", schema_len);
                    let rules_bytes = model::PER_DBNAMES_BYTE
                        .saturating_mul(names_len)
                        .saturating_add(model::PER_RULES_BYTE.saturating_mul(schema_len));
                    probe("open:rules");
                    grow(rules_bytes, false)?;
                    let warn = opts.schema_check == SchemaCheck::Warn;
                    let seed =
                        crate::seed::seed_with_memory(&budget).map_err(|error| match error {
                            crate::seed::SeedMemoryError::Budget(error) => Error::Memory(error),
                            error => Error::Seed(error),
                        })?;
                    let base = present_service_tables(&seed.schema, &dbnames);
                    let built = rules::build_on(
                        &cfg,
                        &mut (*dbnames).clone(),
                        &base,
                        &RulesOptions {
                            skip_unsupported: warn,
                        },
                        &schema,
                    )?;
                    let mut diff = check_schema(&built, &schema);
                    if !diff.is_empty() && !warn {
                        return Err(Error::SchemaMismatch(diff));
                    }
                    composable = diff.is_empty() && built.skipped.is_empty();
                    let mut main_built = Some(built);
                    let mut composed_map: Option<(
                        StorageMap,
                        memory_budget::Charged<Arc<LogicalSchema>>,
                    )> = None;
                    let mut probed_map = false;
                    if composable {
                        if let Some(t) = schema.table("ExtensionsInfo") {
                            let phys = ibschema::columns::phys_table_name(t, None);
                            if txn.find_table(&phys)?.is_none() {
                                return Err(Error::Inconsistent(format!(
                                    "ExtensionsInfo is in DBSCHEMA but the 1CD has no table {phys}"
                                )));
                            }
                            extension_rows = has_rows_in_budgeted(&txn, &phys, &budget)?;
                        }
                        extension_rows_checked = true;
                        if extension_storage || extension_rows {
                            match crate::extensions::prepare_compose_metered(
                                crate::extensions::MeteredComposePrepare {
                                    txn: &txn,
                                    budget: &budget,
                                    lease: &lease,
                                    main: &cfg,
                                    extension: extension_schema.as_deref(),
                                    dbnames: &dbnames,
                                    names_len,
                                },
                            ) {
                                Ok(prepared) if !prepared.storage_changed() => {
                                    match prepared.apply_unchanged(&mut cfg) {
                                        Ok(()) => {}
                                        Err(crate::extensions::ComposeError::Memory(e)) => {
                                            return Err(Error::Memory(e));
                                        }
                                        Err(crate::extensions::ComposeError::Refused(why)) => {
                                            extension_model_refusal = Some(why);
                                        }
                                    }
                                }
                                Ok(prepared) => {
                                    main_built = None;
                                    lease.shrink(rules_bytes).map_err(memory)?;
                                    match prepared.finish_rebuilt(
                                        &budget,
                                        &mut cfg,
                                        &schema,
                                        extension_schema.as_deref(),
                                        &dbnames,
                                        &base,
                                        names_len,
                                        schema_len,
                                        ext_schema_len,
                                    ) {
                                        Ok(mut rebuilt) => {
                                            probe("open:map");
                                            probed_map = true;
                                            let new_map_bytes = model::PER_MAP_BYTE
                                                .saturating_mul(rebuilt.schema_len);
                                            match rebuilt.guard.grow(new_map_bytes) {
                                                Err(crate::extensions::ComposeError::Memory(e)) => {
                                                    rebuilt.rollback.undo(&mut cfg);
                                                    return Err(Error::Memory(e));
                                                }
                                                Err(crate::extensions::ComposeError::Refused(
                                                    why,
                                                )) => {
                                                    rebuilt.rollback.undo(&mut cfg);
                                                    extension_model_refusal = Some(why);
                                                }
                                                Ok(()) => {
                                                    match StorageMap::new(
                                                        Arc::clone(&rebuilt.schema),
                                                        &rebuilt.built,
                                                    ) {
                                                        Ok(map) => {
                                                            accounting = AccountingTables::of(
                                                                &rebuilt.built,
                                                                &rebuilt.schema,
                                                                &map,
                                                                opts,
                                                            );
                                                            let new_schema_len = rebuilt.schema_len;
                                                            let new_schema = rebuilt.schema;
                                                            drop(rebuilt.built);
                                                            drop(rebuilt.guard);
                                                            grow(new_map_bytes, true)?;
                                                            effective_schema_len = new_schema_len;
                                                            composed_map = Some((map, new_schema));
                                                        }
                                                        Err(e) => {
                                                            drop(rebuilt.built);
                                                            drop(rebuilt.guard);
                                                            rebuilt.rollback.undo(&mut cfg);
                                                            extension_model_refusal = Some(
                                                                format!(
                                                                    "the storage map of the model with the extensions: {e}"
                                                                ),
                                                            );
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        Err(crate::extensions::ComposeError::Memory(e)) => {
                                            return Err(Error::Memory(e));
                                        }
                                        Err(crate::extensions::ComposeError::Refused(why)) => {
                                            extension_model_refusal = Some(why);
                                        }
                                    }
                                }
                                Err(crate::extensions::ComposeError::Memory(e)) => {
                                    return Err(Error::Memory(e));
                                }
                                Err(crate::extensions::ComposeError::Refused(why)) => {
                                    extension_model_refusal = Some(why);
                                }
                            }
                        }
                    }
                    match composed_map {
                        Some((map, new_schema)) => {
                            drop(base);
                            (map, Some(Arc::new(cfg)), new_schema, Some(schema))
                        }
                        None => {
                            let built = match main_built {
                                Some(b) => b,
                                None => {
                                    grow(rules_bytes, false)?;
                                    rules::build_on(
                                        &cfg,
                                        &mut (*dbnames).clone(),
                                        &base,
                                        &RulesOptions {
                                            skip_unsupported: warn,
                                        },
                                        &schema,
                                    )?
                                }
                            };
                            drop(base);
                            if !probed_map {
                                probe("open:map");
                            }
                            grow(model::PER_MAP_BYTE.saturating_mul(schema_len), true)?;
                            let map = if diff.is_empty() {
                                StorageMap::new(Arc::clone(&schema), &built)?
                            } else {
                                let (map, notes) =
                                    StorageMap::new_lenient(Arc::clone(&schema), &built)?;
                                diff.extend(notes);
                                map
                            };
                            accounting = AccountingTables::of(&built, &schema, &map, opts);
                            if !diff.is_empty() {
                                write_refusal.get_or_insert_with(|| {
                                    "schema differs from the rules".to_string()
                                });
                                warnings.push(Warning::SchemaMismatch(diff));
                            }
                            if !built.skipped.is_empty() {
                                write_refusal
                                    .get_or_insert_with(|| "kinds without rules".to_string());
                                warnings.push(Warning::UnsupportedObjects(built.skipped.clone()));
                            }
                            drop(built);
                            lease.shrink(rules_bytes).map_err(memory)?;
                            (map, Some(Arc::new(cfg)), schema, None)
                        }
                    }
                }
            }
        };

        probe("open:service");
        if has_rows_in_budgeted(&txn, "CONFIGSAVE", &budget)? {
            warnings.push(Warning::PendingConfiguration);
        }
        if has_rows_in_budgeted(&txn, "CONFIG", &budget)? {
            let mut missing = Vec::new();
            for n in SI_FILES {
                let found =
                    folder_file_data_in_budgeted(&txn, "PARAMS", n, &budget, METADATA_VALUE_LIMIT)?;
                if found.is_none() {
                    missing.push(n.to_string());
                }
            }
            if !missing.is_empty() {
                warnings.push(Warning::MissingSi(missing));
            }
        }
        if let Some(cfg) = &config {
            let c = cfg.compatibility_mode().0;
            if c < MIN_WRITABLE_COMPAT {
                warnings.push(Warning::ReadOnlyFormat(format!(
                    "compatibility mode {c} is below {MIN_WRITABLE_COMPAT}"
                )));
            }
        }
        if !extension_rows_checked
            && let Some(t) = map
                .table_by_name("ExtensionsInfo")
                .and_then(|id| map.tables().get(id.0 as usize))
        {
            if txn.find_table(&t.phys)?.is_none() {
                return Err(Error::Inconsistent(format!(
                    "ExtensionsInfo is in DBSCHEMA but the 1CD has no table {}",
                    t.phys
                )));
            }
            extension_rows = has_rows_in_budgeted(&txn, &t.phys, &budget)?;
        }
        if extension_rows && !extension_storage {
            warnings.push(Warning::Extensions);
        }
        if config.is_some() && !composable && (extension_storage || extension_rows) {
            extension_model_refusal = Some("the main model differs from the rules".into());
        }
        if legacy {
            warnings.push(Warning::ReadOnlyFormat("8.2.14 format".into()));
        }
        drop(txn);
        probe("open:store");
        grow(
            model::PER_PHYS_BYTE.saturating_mul(effective_schema_len),
            true,
        )?;
        let readers = model::PER_STORE_TABLE.saturating_mul(map.tables().len() as u64);
        grow(readers, false)?;
        let gate = WriterGate::new();
        let moved = match &extension_schema {
            Some(extension) => {
                let composed = old_schema.is_some();
                let main = old_schema.as_deref().unwrap_or(&schema);
                extension_moved_tables(&map, main, extension, composed)?
            }
            None => Vec::new(),
        };
        drop(old_schema);
        drop(extension_schema);
        let store = accounting.guard(
            Store1cd::new_with_extension_tables(
                Arc::clone(&db),
                Arc::new(map),
                Arc::clone(&gate),
                write_refusal.clone(),
                &moved,
            )?
            .refusing_writes(&moved, EXTENSIONS_WHY),
        );
        let store = Arc::new(store);
        let map = Arc::clone(store.map());
        lease.shrink(readers).map_err(memory)?;
        probe("open:done");
        let lease = Arc::try_unwrap(lease).map_err(|_| {
            Error::InconsistentStatic("metadata lease still shared after the configuration load")
        })?;
        db.keep_opened_files();
        Ok(Infobase {
            path: file,
            mode: opts.mode,
            raw,
            map,
            config,
            gate,
            warnings,
            write_refusal,
            pinned: Vec::new(),
            extension_logic: Default::default(),
            extension_model_refusal,
            extension_templates: Arc::new(std::collections::HashMap::new()),
            store,
            dbnames: MaybeCharged::Charged(dbnames),
            schema: MaybeCharged::Charged(schema),
            metadata: Some(lease),
        })
    }

    pub fn create(dir: &Path, opts: &CreateOptions) -> Result<Infobase> {
        create_empty(dir, opts)?;
        Infobase::open(dir, OpenOptions::mode(OpenMode::ReadWrite))
    }

    pub fn mode(&self) -> OpenMode {
        self.mode
    }
    pub fn file(&self) -> &Path {
        &self.path
    }
    pub fn raw(&self) -> &RawIb {
        &self.raw
    }
    pub fn dbnames(&self) -> &DbNames {
        &self.dbnames
    }
    pub fn storage(&self) -> &Arc<StorageMap> {
        &self.map
    }
    pub fn configuration(&self) -> Option<Arc<Configuration>> {
        self.config.clone()
    }
    pub fn template_reader(&self) -> crate::templates::TemplateReader {
        crate::templates::TemplateReader::new(
            Arc::clone(self.raw.db_arc()),
            Arc::clone(&self.extension_templates),
        )
    }
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }
    pub fn gate(&self) -> &Arc<WriterGate> {
        &self.gate
    }
    pub fn store(&self) -> Arc<dyn Store> {
        Arc::clone(&self.store) as Arc<dyn Store>
    }
    pub fn extension_logic(&self) -> &crate::extensions::ExtensionLogic {
        &self.extension_logic
    }
    pub fn extension_model_refusal(&self) -> Option<&str> {
        self.extension_model_refusal.as_deref()
    }
    pub fn write_refusal(&self) -> Option<&str> {
        self.write_refusal.as_deref()
    }
    pub fn pinned_tables(&self) -> &[TableId] {
        &self.pinned
    }
    pub fn into_startup_owners(self) -> StartupOwners {
        let db = Arc::clone(self.raw.db_arc());
        let (metadata, transient) = match self.metadata {
            Some(lease) => {
                let transient = lease.bytes().saturating_sub(lease.retained());
                (Some(lease.into_reservation()), transient)
            }
            None => (None, 0),
        };
        StartupOwners {
            store: self.store as Arc<dyn Store>,
            map: self.map,
            config: self.config,
            warnings: self.warnings,
            db,
            dbnames: self.dbnames,
            schema: self.schema,
            metadata,
            transient,
        }
    }

    pub fn open_lease(&self) -> Option<&OpenLease> {
        self.metadata.as_ref()
    }
}

pub struct StartupOwners {
    pub store: Arc<dyn Store>,
    pub map: Arc<StorageMap>,
    pub config: Option<Arc<Configuration>>,
    pub warnings: Vec<Warning>,
    pub db: Arc<Database>,
    pub dbnames: MaybeCharged<DbNames>,
    pub schema: MaybeCharged<Arc<LogicalSchema>>,
    pub metadata: Option<memory_budget::Reservation>,
    pub transient: u64,
}
