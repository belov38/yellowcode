use std::{
    io::{self, Write},
    path::Path,
};

use brace::binary::{Atom, BinNode};
use dtfile::{
    DtWriter, Source, TableHead,
    container::{DtHeader, DtVersion},
};

use super::{
    DtOptions, DtReport, Error, Request, SqlMemory, err, ordinary_users_admitted,
    public_inventory_refusal, run, run_limited, storage_limit, trace_ignored_extra_tables,
    trace_unexpected_extension_twins, user_emails_admitted,
};
use crate::{
    sql_blob, sql_catalog, sql_config_spool, sql_dt, sql_folder, sql_inventory, sql_metadata,
    sql_schema_storage, sql_schema_wire, sql_server::SqlPlan, sql_support, sql_users,
};

pub(crate) type Resolve<'a> = sql_dt::Storage<'a>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Main,
    Extension,
}

pub(crate) trait DtSource {
    const SQL: &'static str;
    fn schema(&mut self) -> Result<sql_schema_wire::SnapshotSchema, Error>;
    fn inventory(&mut self) -> Result<Vec<String>, Error>;
    fn storage_count(&mut self) -> Result<u64, Error>;
    fn catalog(&mut self, table: &str) -> Result<Vec<sql_catalog::SqlColumn>, Error>;
    fn schema_storage(
        &mut self,
        actual: &[sql_catalog::SqlColumn],
    ) -> Result<Vec<sql_schema_storage::RawRow>, Error>;
    fn support(
        &mut self,
        has_extension_storage: bool,
        compromised_table: bool,
        config_cas_tables: bool,
    ) -> Result<sql_support::PublicSupportPresence, Error>;
    fn column_types(&mut self, types: sql_catalog::ColumnTypes);
    fn extensions_ngs(&mut self, tables: &[&str]) -> Result<Vec<String>, Error>;
    fn config(
        &mut self,
        builder: sql_config_spool::Builder,
    ) -> Result<sql_config_spool::Spool, Error>;
    fn catalog_batch(&mut self, tables: &[&str]) -> Result<Vec<sql_catalog::TableCatalog>, Error>;
    fn storage_spool(
        &mut self,
        storage: &sql_catalog::TableCatalog,
        count: u64,
        memory: &SqlMemory,
    ) -> Result<sql_blob::Spool, Error>;
    fn write_folder<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        actual: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, Error>;
    fn users_email_count(&mut self) -> Result<u64, Error>;
    fn write_users<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        columns: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, Error>;
    fn write_password_policies<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        columns: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, Error>;
    fn write_tables<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        heads: &[TableHead],
        catalogs: &[sql_catalog::TableCatalog],
        section: Section,
        year_offset: i32,
        resolve: &mut Resolve<'_>,
    ) -> Result<u64, Error>;
}

pub(crate) fn export_strict<S: DtSource, W: Write>(
    source: &mut S,
    out: &mut W,
    options: DtOptions,
    memory: &SqlMemory,
    staging: &Path,
) -> Result<DtReport, Error> {
    let schema = source.schema()?;
    let inventory = source.inventory()?;
    let storage_count = {
        let count = source.storage_count()?;
        let need = sql_blob::index_bytes(count).ok_or_else(|| {
            err(format!(
                "{}binary storage count failed: storage row count overflow",
                S::SQL
            ))
        })?;
        if need > sql_blob::IndexRefusal::limit_for(memory.budget) {
            return Err(err(worded::<S>(
                sql_blob::IndexRefusal {
                    rows: count,
                    need,
                    budget: memory.budget,
                    fallback: memory.fallback,
                }
                .to_string(),
            )));
        }
        count
    };
    let extension_storage = if inventory
        .iter()
        .any(|table| table.eq_ignore_ascii_case("SchemaStorage"))
    {
        let actual = source.catalog("SchemaStorage")?;
        let raw_rows = source.schema_storage(&actual)?;
        match sql_schema_storage::validate_schema_storage(raw_rows, &schema.raw_bytes) {
            Ok(sql_schema_storage::SchemaStorageState::MainOnly) => None,
            Ok(sql_schema_storage::SchemaStorageState::WithExtension(ext)) => Some(ext),
            Err(sql_schema_storage::Error::Unsupported(reason)) => {
                return Err(err(format!("unsupported extension storage: {reason}")));
            }
            Err(e) => {
                return Err(err(format!("{}schema storage export failed: {e}", S::SQL)));
            }
        }
    } else {
        None
    };
    let (depot_files, compromised_table, config_cas_tables, ignored_extra_tables) = {
        let ext_ref = extension_storage
            .as_ref()
            .map(|ext| (ext.schema_id, &ext.schema));
        match sql_inventory::validate_inventory_with_extensions(
            &schema.schema,
            ext_ref,
            &inventory,
            options.ignore_extra_tables,
        ) {
            Ok(found) => {
                if !found.ignored_extra_tables.is_empty() {
                    trace_ignored_extra_tables(
                        &schema.schema,
                        ext_ref,
                        &found.ignored_extra_tables,
                    );
                }
                (
                    found.depot_files,
                    found.compromised_passwords,
                    found.config_cas_tables,
                    found.ignored_extra_tables,
                )
            }
            Err(sql_inventory::Error::Mismatch(mismatch)) => {
                return Err(inventory_refusal::<S>(&schema.schema, ext_ref, &mismatch));
            }
            Err(sql_inventory::Error::UnexpectedExtensionTwins(twins)) => {
                trace_unexpected_extension_twins(&schema.schema, ext_ref, &twins);
                return Err(err(
                    sql_inventory::Error::UnexpectedExtensionTwins(twins).to_string()
                ));
            }
            Err(e) => return Err(err(e.to_string())),
        }
    };
    let heads = TableHead::database(&schema.schema).map_err(|e| err(e.to_string()))?;
    let ext_heads = match &extension_storage {
        Some(ext) => {
            TableHead::extension(ext.schema_id, &ext.schema).map_err(|e| err(e.to_string()))?
        }
        None => Vec::new(),
    };
    let public = source.support(
        extension_storage.is_some(),
        compromised_table,
        config_cas_tables,
    )?;
    let types = if public.format_82 {
        sql_catalog::ColumnTypes::Format82
    } else if public.legacy_column_types {
        sql_catalog::ColumnTypes::Legacy
    } else {
        sql_catalog::ColumnTypes::Current
    };
    source.column_types(types);
    if public.config_cas_present || extension_storage.is_some() {
        let ngs_tables: Vec<&str> = heads
            .iter()
            .map(|head| head.phys_name.as_str())
            .filter(|name| {
                name.eq_ignore_ascii_case("_ExtensionsInfoNGS")
                    || name.eq_ignore_ascii_case("_ExtensionsRestructNGS")
            })
            .collect();
        if !ngs_tables.is_empty() {
            let nonempty = source.extensions_ngs(&ngs_tables)?;
            if !nonempty.is_empty() {
                return Err(err(format!(
                    "{}system data check failed: в базе есть незавершённая реструктуризация расширений (не пусты таблицы: {}); DT для такой базы пока не поддерживается",
                    S::SQL,
                    nonempty.join(", ")
                )));
            }
        }
    }
    let presence = sql_support::UsersPresence {
        users_present: public.users_present,
        legacy_users_present: public.legacy_users_present,
    };
    let mut staged = {
        let limits = sql_config_spool::Limits {
            max_files: 1_000_000,
            max_parts: 1024,
            max_file_bytes: 16 * 1024 * 1024 * 1024,
            max_total_bytes: 16 * 1024 * 1024 * 1024,
        };
        let builder = sql_config_spool::Builder::new_in(schema.year_offset, limits, staging)
            .map_err(|e| err(format!("creating CONFIG staging file: {e}")))?
            .allow_empty();
        Some(source.config(builder)?)
    };
    let configuration = staged
        .as_ref()
        .is_some_and(|spool| !spool.rows().is_empty());
    let profile = {
        let spool = staged
            .as_mut()
            .ok_or_else(|| err("missing CONFIG staging"))?;
        if !configuration {
            sql_metadata::DtProfile::WITHOUT_CONFIGURATION
        } else {
            sql_metadata::dt_profile_staged(spool, sql_metadata::PROFILE_BUDGET_BYTES)
                .map_err(|e| err(e.to_string()))?
        }
    };
    let layout = profile.layout;
    match layout {
        sql_metadata::UsersLayout::Users8 => {
            ordinary_users_admitted(true, presence.users_present, presence.legacy_users_present)
                .map_err(err)?;
        }
        sql_metadata::UsersLayout::UsersSpr11 => {
            if presence.legacy_users_present && !presence.users_present {
                return Err(err("legacy users without user rows"));
            }
        }
    }
    if (profile.version == DtVersion::F2) != (types == sql_catalog::ColumnTypes::Format82) {
        return Err(err(format!(
            "{}system data check failed: режим совместимости конфигурации {} не соответствует формату хранения базы (IBVersion {}); такая база не проверена",
            S::SQL,
            sql_metadata::compatibility_name(profile.compatibility),
            if types == sql_catalog::ColumnTypes::Format82 {
                "0, формат 8.2"
            } else {
                "8.3 и новее"
            }
        )));
    }
    let config_cas_folders = config_cas_tables;
    match profile.version {
        DtVersion::F3 if !config_cas_tables => {
            let ext_ref = extension_storage
                .as_ref()
                .map(|ext| (ext.schema_id, &ext.schema));
            return Err(inventory_refusal::<S>(
                &schema.schema,
                ext_ref,
                &sql_inventory::missing_config_cas(),
            ));
        }
        DtVersion::F2 if public.config_cas_present || extension_storage.is_some() => {
            return Err(err(format!(
                "{}system data check failed: в базе режима совместимости {} есть расширения конфигурации (не пусты таблицы ConfigCAS или SchemaStorage расширений); DT формата F2 с расширениями не сверен",
                S::SQL,
                sql_metadata::compatibility_name(profile.compatibility)
            )));
        }
        _ => {}
    }
    let (storage_catalog, catalogs, ext_catalogs) = {
        let names: Vec<&str> = std::iter::once("BINARYDATA")
            .chain(heads.iter().map(|head| head.phys_name.as_str()))
            .chain(ext_heads.iter().map(|head| head.phys_name.as_str()))
            .collect();
        let mut tables = source.catalog_batch(&names)?.into_iter();
        let storage = tables
            .next()
            .ok_or_else(|| err("missing storage catalog"))?;
        let mut all_catalogs: Vec<sql_catalog::TableCatalog> = tables.collect();
        if all_catalogs.len() < heads.len() {
            return Err(err("missing SQL catalog"));
        }
        let ext_catalogs = all_catalogs.split_off(heads.len());
        (storage, all_catalogs, ext_catalogs)
    };
    let mut storage = None;
    if storage_count != 0 {
        let spool = source.storage_spool(&storage_catalog, storage_count, memory)?;
        if spool.rows() != storage_count {
            return Err(err(format!(
                "{}data export failed: binary storage: the rows differ from the storage count",
                S::SQL
            )));
        }
        storage = Some(spool);
    }
    let mut dt = DtWriter::new_threaded(
        &mut *out,
        DtHeader {
            version: profile.version,
            ev: false,
        },
    )
    .map_err(|e| err(e.to_string()))?;
    dt.compatibility_mode(profile.dt_compatibility)
        .map_err(|e| err(e.to_string()))?;
    for (flag, value) in [
        ("IndexCompatibility", profile.index_compatibility),
        ("UseMVCC", profile.use_mvcc),
    ] {
        let value = if value { 1 } else { 0 };
        dt.custom_flag(flag, &BinNode::Atom(Atom::int(value)))
            .map_err(|e| err(e.to_string()))?;
    }
    let mut files = 0_u64;
    for name in [
        "Config",
        "ConfigSave",
        "Params",
        "Files",
        "DepotFiles",
        "ConfigCAS",
        "ConfigCASSave",
    ] {
        if name == sql_inventory::OPTIONAL_SYSTEM_TABLE && !depot_files {
            continue;
        }
        if sql_inventory::CONFIG_CAS_TABLES.contains(&name) && !config_cas_folders {
            continue;
        }
        let head = TableHead::system(&Source::Folder(name.into()))
            .ok_or_else(|| err("missing DT folder layout"))?;
        let actual = source.catalog(&head.phys_name)?;
        let columns = sql_folder::folder_columns(&head, types).map_err(|e| err(e.to_string()))?;
        if name == "Config" {
            if actual.len() != columns.len() {
                return Err(err(format!(
                    "{}folder catalog failed: unexpected column count",
                    S::SQL
                )));
            }
            sql_catalog::validate_columns_typed(&columns, &actual, types)
                .map_err(|e| err(format!("{}folder catalog failed: {e}", S::SQL)))?;
            let mut spool = staged.take().ok_or_else(|| err("missing CONFIG staging"))?;
            let count = sql_folder::write_staged_config(&mut dt, &mut spool)
                .map_err(|e| err(format!("{}folder export failed: {e}", S::SQL)))?;
            files = files
                .checked_add(count)
                .ok_or_else(|| err("folder row count overflow"))?;
            continue;
        }
        let count = source.write_folder(&mut dt, &head, &actual, schema.year_offset)?;
        files = files
            .checked_add(count)
            .ok_or_else(|| err("folder row count overflow"))?;
    }
    let (users, users_with_email) = {
        let (users_source, missing) = match layout {
            sql_metadata::UsersLayout::Users8 => (Source::Users, "missing DT users layout"),
            sql_metadata::UsersLayout::UsersSpr11 => {
                (Source::UsersSpr, "missing DT separated users layout")
            }
        };
        let head = TableHead::system(&users_source).ok_or_else(|| err(missing))?;
        if users_source == Source::Users && !presence.users_present {
            dt.begin_table(&head)
                .and_then(|()| dt.end_table())
                .map_err(|e| err(e.to_string()))?;
            (0, 0)
        } else {
            let actual = source.catalog(&head.phys_name)?;
            let (columns, email) = match users_source {
                Source::Users => sql_users::users_catalog_typed(&actual, types),
                _ => sql_users::users_spr_catalog_typed(&actual, types),
            }
            .map_err(|e| err(e.to_string()))?;
            let with_email = if email {
                source.users_email_count()?
            } else {
                0
            };
            let count = source.write_users(&mut dt, &head, &columns, schema.year_offset)?;
            if (count != 0) != presence.users_present {
                return Err(err(format!("{}user count mismatch", S::SQL)));
            }
            user_emails_admitted(true, with_email, count).map_err(|e| err(worded::<S>(e)))?;
            (count, with_email)
        }
    };
    for policy in [Source::PasswordPolicies, Source::CompromisedPasswords] {
        let head = TableHead::system(&policy).ok_or_else(|| err("missing DT system layout"))?;
        if policy == Source::PasswordPolicies && public.password_policies_present {
            let actual = source.catalog(&head.phys_name)?;
            sql_catalog::validate_columns_typed(&head.columns, &actual, types)
                .map_err(|e| err(format!("{}password policies catalog failed: {e}", S::SQL)))?;
            let count =
                source.write_password_policies(&mut dt, &head, &actual, schema.year_offset)?;
            if count == 0 {
                return Err(err(format!("{}password policy count mismatch", S::SQL)));
            }
            continue;
        }
        if policy == Source::CompromisedPasswords && !compromised_table {
            continue;
        }
        dt.begin_table(&head)
            .and_then(|()| dt.end_table())
            .map_err(|e| err(e.to_string()))?;
    }
    dt.begin_database(&schema.schema)
        .map_err(|e| err(e.to_string()))?;
    let mut resolve =
        |reference: &sql_blob::StorageRef, sink: &mut dyn Write| match storage.as_mut() {
            Some(spool) => spool.copy(reference, sink).map_err(|e| e.to_string()),
            None => sql_blob::resolve_single_part(reference, Vec::new())
                .map(|_| ())
                .map_err(|e| e.to_string()),
        };
    let mut rows = source.write_tables(
        &mut dt,
        &heads,
        &catalogs,
        Section::Main,
        schema.year_offset,
        &mut resolve,
    )?;
    if let Some(ext) = &extension_storage {
        dt.begin_extensions().map_err(|e| err(e.to_string()))?;
        let storage_head = TableHead::system(&Source::SchemaStorage)
            .ok_or_else(|| err("missing DT SchemaStorage layout"))?;
        dt.begin_table(&storage_head)
            .map_err(|e| err(e.to_string()))?;
        for row in &ext.rows {
            dt.row(row).map_err(|e| err(e.to_string()))?;
        }
        dt.end_table().map_err(|e| err(e.to_string()))?;
        dt.begin_extension(ext.schema_id, &ext.schema)
            .map_err(|e| err(e.to_string()))?;
        let count = source.write_tables(
            &mut dt,
            &ext_heads,
            &ext_catalogs,
            Section::Extension,
            schema.year_offset,
            &mut resolve,
        )?;
        rows = rows
            .checked_add(count)
            .ok_or_else(|| err("data row count overflow"))?;
        dt.end_extension().map_err(|e| err(e.to_string()))?;
        dt.end_extensions().map_err(|e| err(e.to_string()))?;
    }
    dt.end_database().map_err(|e| err(e.to_string()))?;
    drop(resolve);
    let unreferenced_storage_rows = match &storage {
        Some(spool) => spool
            .finish(storage_count)
            .map_err(|e| err(e.to_string()))?,
        None if storage_count == 0 => 0,
        None => {
            return Err(err(format!(
                "{}data export failed: binary storage: no spool",
                S::SQL
            )));
        }
    };
    dt.finish().map_err(|e| err(e.to_string()))?;
    out.flush().map_err(|e| err(format!("writing DT: {e}")))?;
    Ok(DtReport {
        tables: heads.len() + ext_heads.len(),
        extension_tables: ext_heads.len(),
        rows,
        files,
        users,
        users_with_email,
        unreferenced_storage_rows,
        ignored_extra_tables,
        f2: profile.version == DtVersion::F2,
        configuration,
    })
}

fn inventory_refusal<S: DtSource>(
    schema: &ibschema::logical::LogicalSchema,
    extension: Option<(u32, &ibschema::logical::LogicalSchema)>,
    mismatch: &sql_inventory::Mismatch,
) -> Error {
    let text = public_inventory_refusal(schema, extension, mismatch);
    err(if S::SQL.is_empty() {
        text.replacen(
            "invalid SQL table inventory",
            "the tables of the database do not match its schema",
            1,
        )
    } else {
        text
    })
}

fn worded<S: DtSource>(text: String) -> String {
    match text.strip_prefix("SQL ") {
        Some(rest) if S::SQL.is_empty() => rest.to_owned(),
        _ => text,
    }
}

pub(crate) struct SqlSource<'a> {
    pub(crate) request: &'a Request,
    pub(crate) plan: &'a SqlPlan,
    pub(crate) framed: bool,
    pub(crate) progress: Option<&'a mut dyn Write>,
    pub(crate) types: sql_catalog::ColumnTypes,
}

impl SqlSource<'_> {
    fn catalog_of(&self, table: &str) -> Result<Vec<sql_catalog::SqlColumn>, Error> {
        let script = self
            .plan
            .catalog_script(table)
            .map_err(|e| err(e.to_string()))?;
        run(self.request, &script, |stdout| {
            sql_catalog::read_catalog(stdout, sql_catalog::Limits::default())
                .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL catalog export failed: {}", e.message)))
    }

    fn say(&mut self, text: &str) -> Result<(), Error> {
        if let Some(progress) = self.progress.as_mut() {
            writeln!(progress, "{text}")
                .map_err(|e: io::Error| err(format!("writing progress: {e}")))?;
        }
        Ok(())
    }
}

impl DtSource for SqlSource<'_> {
    const SQL: &'static str = "SQL ";

    fn schema(&mut self) -> Result<sql_schema_wire::SnapshotSchema, Error> {
        run(self.request, &self.plan.schema_script(), |stdout| {
            sql_schema_wire::read_schema(stdout, sql_schema_wire::Limits::default())
                .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL schema export failed: {}", e.message)))
    }

    fn inventory(&mut self) -> Result<Vec<String>, Error> {
        run(self.request, &self.plan.inventory_script(), |stdout| {
            sql_inventory::read_inventory(stdout, sql_inventory::Limits::default())
                .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL inventory export failed: {}", e.message)))
    }

    fn storage_count(&mut self) -> Result<u64, Error> {
        run(self.request, &self.plan.blob_count_script(), |out| {
            sql_blob::read_storage_count(out).map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL binary storage count failed: {}", e.message)))
    }

    fn catalog(&mut self, table: &str) -> Result<Vec<sql_catalog::SqlColumn>, Error> {
        self.catalog_of(table)
    }

    fn schema_storage(
        &mut self,
        actual: &[sql_catalog::SqlColumn],
    ) -> Result<Vec<sql_schema_storage::RawRow>, Error> {
        let script = self
            .plan
            .schema_storage_script(actual)
            .map_err(|e| err(format!("SQL schema storage catalog failed: {e}")))?;
        run(self.request, &script, |stdout| {
            sql_schema_storage::read_schema_storage(stdout, sql_schema_storage::Limits::default())
                .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL schema storage export failed: {}", e.message)))
    }

    fn support(
        &mut self,
        has_extension_storage: bool,
        compromised_table: bool,
        config_cas_tables: bool,
    ) -> Result<sql_support::PublicSupportPresence, Error> {
        let script = self
            .plan
            .support_script_with(compromised_table, config_cas_tables);
        run(self.request, &script, |stdout| {
            sql_support::read_support_findings_public(stdout, has_extension_storage)
                .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL system data check failed: {}", e.message)))?
        .map_err(|found| err(format!("SQL system data check failed: {found}")))
    }

    fn column_types(&mut self, types: sql_catalog::ColumnTypes) {
        self.types = types;
    }

    fn extensions_ngs(&mut self, tables: &[&str]) -> Result<Vec<String>, Error> {
        let script = self
            .plan
            .extensions_ngs_script(tables)
            .map_err(|e| err(format!("SQL extension state check failed: {e}")))?;
        run(self.request, &script, |stdout| {
            sql_support::read_extensions_ngs(stdout, tables).map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL extension state check failed: {}", e.message)))
    }

    fn config(
        &mut self,
        builder: sql_config_spool::Builder,
    ) -> Result<sql_config_spool::Spool, Error> {
        let script = self.plan.framed_config_script_for(self.types);
        run(self.request, &script, |stdout| {
            sql_config_spool::read_framed(stdout, builder, 128 * 1024 * 1024)
                .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL configuration export failed: {}", e.message)))
    }

    fn catalog_batch(&mut self, tables: &[&str]) -> Result<Vec<sql_catalog::TableCatalog>, Error> {
        let script = self
            .plan
            .catalog_batch_script(tables)
            .map_err(|e| err(e.to_string()))?;
        run(self.request, &script, |stdout| {
            sql_catalog::read_catalog_batch(stdout, tables.len(), sql_catalog::Limits::default())
                .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL catalog export failed: {}", e.message)))
    }

    fn storage_spool(
        &mut self,
        storage: &sql_catalog::TableCatalog,
        count: u64,
        memory: &SqlMemory,
    ) -> Result<sql_blob::Spool, Error> {
        let script = self
            .plan
            .blob_spool_script(&storage.columns)
            .map_err(|e| err(e.to_string()))?;
        let (storage_request, limit) = storage_limit(self.request, storage.pages);
        let directory = super::parent(&self.request.output);
        let data = storage
            .columns
            .iter()
            .find(|column| column.name.eq_ignore_ascii_case("f_data"))
            .ok_or_else(|| err("SQL data export failed: binary storage: no payload column"))?;
        let (request, plan) = (self.request, self.plan);
        let mut fetch = |len: u64, physloc: &[u8; 8], sink: &mut dyn Write| {
            let script = plan
                .large_value_script("BINARYDATA", data, len, physloc)
                .map_err(|e| e.to_string())?;
            run(request, &script, |out| {
                crate::sql_large::read_value(out, len, sink)
            })
            .map_err(|e| format!("reading a large payload: {}", e.message))
        };
        run_limited(&storage_request, &limit, &script, |out| {
            sql_blob::read_spool_large(out, directory, count, &memory.ledger, &mut fetch)
                .map_err(|e| e.to_string())
        })
        .map_err(|e| {
            err(format!(
                "SQL data export failed: binary storage: {}",
                e.message
            ))
        })
    }

    fn write_folder<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        actual: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, Error> {
        let script = self
            .plan
            .folder_table_script_typed(head, actual, self.types)
            .map_err(|e| err(e.to_string()))?;
        let types = self.types;
        run(self.request, &script, |stdout| {
            sql_folder::write_sql_folder_multipart_typed(
                dt,
                head,
                actual,
                stdout,
                year_offset,
                types,
            )
            .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL folder export failed: {}", e.message)))
    }

    fn users_email_count(&mut self) -> Result<u64, Error> {
        run(self.request, &self.plan.users_email_script(), |stdout| {
            sql_support::read_user_email_count(stdout).map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL user email check failed: {}", e.message)))
    }

    fn write_users<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        columns: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, Error> {
        let script = self
            .plan
            .data_table_script_typed(&head.phys_name, &head.columns, columns, self.types)
            .map_err(|e| err(e.to_string()))?;
        run(self.request, &script, |stdout| {
            match head.source {
                Source::Users => sql_users::write_users(dt, head, stdout, year_offset),
                _ => sql_users::write_users_spr(dt, head, stdout, year_offset),
            }
            .map_err(|e| e.to_string())
        })
        .map_err(|e| err(format!("SQL users export failed: {}", e.message)))
    }

    fn write_password_policies<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        head: &TableHead,
        columns: &[sql_catalog::SqlColumn],
        year_offset: i32,
    ) -> Result<u64, Error> {
        let script = self
            .plan
            .data_table_script_typed(&head.phys_name, &head.columns, columns, self.types)
            .map_err(|e| err(e.to_string()))?;
        run(self.request, &script, |stdout| {
            sql_users::write_password_policies(dt, head, stdout, year_offset)
                .map_err(|e| e.to_string())
        })
        .map_err(|e| {
            err(format!(
                "SQL password policies export failed: {}",
                e.message
            ))
        })
    }

    fn write_tables<W: Write>(
        &mut self,
        dt: &mut DtWriter<W>,
        heads: &[TableHead],
        catalogs: &[sql_catalog::TableCatalog],
        section: Section,
        year_offset: i32,
        resolve: &mut Resolve<'_>,
    ) -> Result<u64, Error> {
        let mut rows = 0_u64;
        if self.framed {
            for (index, head) in heads.iter().enumerate() {
                let actual = &catalogs
                    .get(index)
                    .ok_or_else(|| err("missing SQL catalog"))?
                    .columns;
                let script = self
                    .plan
                    .framed_data_table_script(&head.phys_name, &head.columns, actual)
                    .map_err(|e| err(e.to_string()))?;
                let count = run(self.request, &script, |stdout| {
                    sql_dt::write_framed_sql_table_with_resolver(
                        dt,
                        head,
                        stdout,
                        year_offset,
                        |reference| {
                            let mut data = Vec::new();
                            resolve(reference, &mut data)?;
                            Ok(vec![sql_blob::BlobPart {
                                key: reference.key,
                                offset: 0,
                                number: 0,
                                data,
                            }])
                        },
                    )
                    .map_err(|e| e.to_string())
                })
                .map_err(|e| err(format!("SQL data export failed: {}", e.message)))?;
                rows = rows
                    .checked_add(count)
                    .ok_or_else(|| err("data row count overflow"))?;
                if section == Section::Main {
                    self.say(&format!(
                        "yellowcode: SQL data tables {}/{}; rows {rows}",
                        index + 1,
                        heads.len()
                    ))?;
                }
            }
            return Ok(rows);
        }
        let estimates: Vec<u64> = catalogs
            .iter()
            .map(|table| table.pages.saturating_mul(8192))
            .collect();
        for batch in crate::sql_batch::plan(&estimates, crate::sql_batch::LIMITS) {
            let members: Vec<(u64, &TableHead, &sql_catalog::TableCatalog)> = heads
                .iter()
                .zip(catalogs)
                .enumerate()
                .skip(batch.start)
                .take(batch.len())
                .map(|(index, (head, table))| (index as u64 + 1, head, table))
                .collect();
            let script = self
                .plan
                .data_batch_script_large(
                    &members
                        .iter()
                        .map(|(index, head, table)| crate::sql_batch::Table {
                            index: *index,
                            name: &head.phys_name,
                            columns: &head.columns,
                            actual: &table.columns,
                        })
                        .collect::<Vec<_>>(),
                    self.types,
                )
                .map_err(|e| err(e.to_string()))?;
            let (request, plan) = (self.request, self.plan);
            let count = run(self.request, &script, |stdout| {
                let mut frames = crate::sql_rows::Frames::new(stdout);
                let mut count = 0_u64;
                for (index, head, table) in &members {
                    let mut fetch = |column: &ibschema::columns::Column,
                                     len: u64,
                                     physloc: &[u8; 8],
                                     sink: &mut dyn Write| {
                        let actual = table
                            .columns
                            .iter()
                            .find(|actual| actual.name.eq_ignore_ascii_case(&column.name))
                            .ok_or_else(|| format!("no SQL column {}", column.name))?;
                        let script = plan
                            .large_value_script(&head.phys_name, actual, len, physloc)
                            .map_err(|e| e.to_string())?;
                        run(request, &script, |out| {
                            crate::sql_large::read_value(out, len, sink)
                        })
                        .map_err(|e| format!("reading a large value: {}", e.message))
                    };
                    let at = |e: String| match section {
                        Section::Main => {
                            format!("table {index} of {} ({}): {e}", heads.len(), head.phys_name)
                        }
                        Section::Extension => format!(
                            "extension table {index} of {} ({}): {e}",
                            heads.len(),
                            head.phys_name
                        ),
                    };
                    crate::sql_batch::begin(&mut frames, *index).map_err(|e| at(e.to_string()))?;
                    let rows = sql_dt::write_sql_section_large(
                        dt,
                        head,
                        &mut frames,
                        year_offset,
                        &mut *resolve,
                        &mut fetch,
                    )
                    .map_err(|e| at(e.to_string()))?;
                    crate::sql_batch::end(&mut frames, *index, rows)
                        .map_err(|e| at(e.to_string()))?;
                    count += rows;
                }
                frames.end().map_err(|e| e.to_string())?;
                Ok(count)
            })
            .map_err(|e| err(format!("SQL data export failed: {}", e.message)))?;
            rows = rows
                .checked_add(count)
                .ok_or_else(|| err("data row count overflow"))?;
        }
        Ok(rows)
    }
}
