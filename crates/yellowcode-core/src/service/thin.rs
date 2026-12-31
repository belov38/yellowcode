use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub use infobase::templates::TemplateReader;
pub use memory_budget::Charged;
pub use onec_client::body::{decode_bounded, deflate_compress, zstd_compress};
pub use onec_client::cred::{self, cred_from_json, cred_json, server as cred_server};
pub use onec_client::refs::{
    Presentation, build_answer as build_refs_answer, parse_request as parse_refs_request,
};
pub use onec_client::roxmltree;
pub use onec_client::tabular::{ListItem as WireListItem, ValueList as WireValueList};
pub use onec_client::user_settings::{
    SearchValue, WireSaveArrayItem, WireSearchHistoryItem, WireSetting,
    build_user_setting_response, parse_user_setting, parse_user_settings_array,
};
pub use onec_client::value::{
    Array, Date, Decimal, EnumRef, Kind, MAX_DEPTH, Map, Ref, Structure, TypeName, UiPart, Uuid,
    Value,
};
pub use onec_client::xml::{
    CallParam, CallPart, XmlError, build_call_response, build_call_response_parts, call_enum,
    parse_call_request, parse_call_request_parts, parse_value_document, value_document,
};
pub use onec_client::xml_tree;
pub use sha1::Sha1;
pub use sha2::{Digest, Sha256};

pub struct FileBase {
    base: Arc<infobase::Infobase>,
    config: Arc<mdconf::Configuration>,
    dir: std::path::PathBuf,
    unrestored: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserRowError {
    Busy,
    Other(String),
}

impl std::fmt::Display for UserRowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UserRowError::Busy => f.write_str("the writer of the base is busy"),
            UserRowError::Other(why) => f.write_str(why),
        }
    }
}

pub type UserRowEdit<'a> = dyn FnMut(&[u8]) -> Option<(Vec<u8>, onecd::DateTime)> + 'a;

pub trait UserRowWriter: Send + Sync {
    fn rewrite(
        &self,
        id: &[u8; 16],
        wait: Duration,
        edit: &mut UserRowEdit<'_>,
    ) -> Result<bool, UserRowError>;
}

#[derive(Clone)]
pub struct UserRows(Arc<infobase::Infobase>);

impl UserRows {
    pub fn of(base: Arc<infobase::Infobase>) -> UserRows {
        UserRows(base)
    }
}

impl UserRowWriter for UserRows {
    fn rewrite(
        &self,
        id: &[u8; 16],
        wait: Duration,
        edit: &mut UserRowEdit<'_>,
    ) -> Result<bool, UserRowError> {
        use ibschema::values::ColumnValue;
        let other = |e: infobase::Error| UserRowError::Other(e.to_string());
        let mut txn = self.0.service_write(wait).map_err(|e| match e {
            infobase::Error::WriterBusy => UserRowError::Busy,
            e => other(e),
        })?;
        let columns = txn.user_columns().map_err(other)?;
        let at = |name: &str| {
            columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| UserRowError::Other(format!("V8USERS has no column {name}")))
        };
        let (id_col, data_col, changed_col) = (at("ID")?, at("DATA")?, at("CHANGED")?);
        for (slot, mut row) in txn.users().map_err(other)? {
            if !matches!(row.get(id_col), Some(ColumnValue::Bytes(b)) if b.as_slice() == id) {
                continue;
            }
            let Some(ColumnValue::Bytes(data)) = row.get(data_col) else {
                return Err(UserRowError::Other(
                    "V8USERS: DATA is not stored bytes".to_owned(),
                ));
            };
            let Some((data, changed)) = edit(data) else {
                return Ok(true);
            };
            for (col, value) in [
                (data_col, ColumnValue::Bytes(data)),
                (changed_col, ColumnValue::DateTime(changed)),
            ] {
                *row.get_mut(col)
                    .ok_or_else(|| UserRowError::Other("V8USERS: a short row".to_owned()))? = value;
            }
            txn.update_user(slot, &row).map_err(other)?;
            txn.commit().map_err(other)?;
            return Ok(true);
        }
        Ok(false)
    }
}

pub fn parameter_default(
    module: &bsl_vm::CompiledModule,
    method: &str,
    index: usize,
) -> Option<bsl_vm::Value> {
    use bsl_compiler::ir::Const;
    let (_, m) = module.method(method)?;
    let c = module.consts.get(m.params.get(index)?.default? as usize)?;
    Some(match c {
        Const::Number(n) => bsl_vm::Value::Number(n.clone()),
        Const::String(s) => bsl_vm::Value::String(bsl_vm::Str::from_units(s)),
        Const::Date(d) => bsl_vm::Value::Date(*d),
        Const::Bool(b) => bsl_vm::Value::Bool(*b),
        Const::Undefined => bsl_vm::Value::Undefined,
        Const::Null => bsl_vm::Value::Null,
    })
}

pub use infobase::extensions::{ExtensionFacts, ExtensionLogic, ROOT_KIND as EXTENSION_ROOT};

fn served_extensions(base: &infobase::Infobase) -> Result<(), String> {
    match base.extension_logic().served_refusal() {
        None => Ok(()),
        Some(why) => Err(format!(
            "a base with configuration extensions is not served yet: {why}"
        )),
    }
}

impl FileBase {
    pub fn template_reader(&self) -> TemplateReader {
        self.base.template_reader()
    }

    pub fn open(path: &Path) -> Result<FileBase, String> {
        Self::open_restoring(path, None)
    }

    pub fn open_restoring(
        path: &Path,
        restore: Option<Arc<dyn mdconf::ModuleRestorer>>,
    ) -> Result<FileBase, String> {
        let options = infobase::OpenOptions {
            restore_modules: restore,
            lazy_templates: true,
            ..infobase::OpenOptions::mode(infobase::OpenMode::ReadWrite)
        };
        let base = infobase::Infobase::open(path, options).map_err(|e| match e {
            infobase::Error::SchemaMismatch(_) => {
                "the schema of the base differs from the rules of its configuration".to_owned()
            }
            other => format!("cannot open the base: {other}"),
        })?;
        for w in base.warnings() {
            match w {
                infobase::Warning::Extensions => {
                    served_extensions(&base)?;
                }
                infobase::Warning::PendingConfiguration => {
                    return Err(
                        "the database configuration of the base differs from the main one (not updated)"
                            .to_owned(),
                    );
                }
                infobase::Warning::ReadOnlyFormat(why) => {
                    return Err(format!("the base can only be read: {why}"));
                }
                _ => {}
            }
        }
        let config = base
            .configuration()
            .ok_or_else(|| "the base has no configuration".to_owned())?;
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        Ok(FileBase {
            base: Arc::new(base),
            config,
            dir,
            unrestored: Vec::new(),
        })
    }

    pub fn set_unrestored_modules(&mut self, modules: Vec<String>) {
        self.unrestored = modules;
    }

    pub fn unrestored_modules(&self) -> &[String] {
        &self.unrestored
    }

    pub fn store(&self) -> Arc<dyn ibschema::store::Store> {
        self.base.store()
    }

    pub fn configuration(&self) -> Arc<mdconf::Configuration> {
        Arc::clone(&self.config)
    }

    pub fn extensions(&self) -> (&infobase::extensions::ExtensionLogic, Option<&str>, bool) {
        (
            self.base.extension_logic(),
            self.base.extension_model_refusal(),
            self.base
                .warnings()
                .contains(&infobase::Warning::Extensions),
        )
    }

    pub fn configuration_warning(&self) -> Option<String> {
        self.base.warnings().iter().find_map(|w| match w {
            infobase::Warning::UnlistedUpdates(files) => Some(format!(
                "в базе остались копии динамических обновлений без записи о них, файлов с отличиями: {files}; читается \
                 конфигурация без этих копий, как в 1С, она может быть старой"
            )),
            _ => None,
        })
    }

    pub fn user_rows(&self) -> UserRows {
        UserRows(Arc::clone(&self.base))
    }

    pub fn database(&self) -> &onecd::Database {
        self.base.raw().db()
    }

    pub fn session_env(&self) -> Arc<dyn bsl_vm::SessionEnv> {
        let locale = self.locale();
        Arc::new(
            bsl_testhost::StandEnv::bench_default()
                .with_ib_locale(&locale)
                .with_locale(&locale)
                .with_time_zone(&crate::remote::client_time_zone()),
        )
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn params_file(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let file = self
            .base
            .raw()
            .folder_file("PARAMS", name)
            .map_err(|e| format!("PARAMS/{name}: {e}"))?;
        let Some(file) = file else {
            return Ok(None);
        };
        if file.data.starts_with(&[0xEF, 0xBB, 0xBF]) || file.data.starts_with(b"{") {
            return Ok(Some(file.data));
        }
        infobase::raw::inflate_raw(&file.data)
            .map(Some)
            .map_err(|e| format!("PARAMS/{name}: {e}"))
    }

    pub fn password_policy_rows(&self) -> Option<Vec<Vec<u8>>> {
        const MAX_POLICIES: usize = 1000;
        const MAX_POLICY_BYTES: usize = 64 * 1024;
        let read = self.base.raw().db().read();
        let table = read.table("V8USERPWDPLCS").ok()?;
        let (col, _) = table.descr().field("DATA")?;
        let mut rows = Vec::new();
        for item in table.scan() {
            if rows.len() >= MAX_POLICIES {
                return None;
            }
            let (_, values) = item.ok()?;
            let data = match values.get(col)? {
                onecd::Value::Image(onecd::BlobVal::Ref(r))
                    if (r.len as usize) <= MAX_POLICY_BYTES =>
                {
                    table.blob_bytes(*r).ok()?
                }
                onecd::Value::Image(onecd::BlobVal::Data(b)) | onecd::Value::Binary(b)
                    if b.len() <= MAX_POLICY_BYTES =>
                {
                    b.clone()
                }
                _ => return None,
            };
            rows.push(data);
        }
        Some(rows)
    }

    pub fn locale(&self) -> String {
        self.base.raw().db().info().locale
    }
}
