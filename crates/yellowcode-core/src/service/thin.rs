use std::path::Path;
use std::sync::Arc;

pub use onec_client::body::{decode_bounded, deflate_compress, zstd_compress};
pub use onec_client::cred::{self, cred_from_json, cred_json, server as cred_server};
pub use onec_client::refs::{
    Presentation, build_answer as build_refs_answer, parse_request as parse_refs_request,
};
pub use onec_client::value::{
    Array, Date, Decimal, Kind, MAX_DEPTH, Map, Ref, Structure, TypeName, Uuid, Value,
};
pub use onec_client::xml::{XmlError, build_call_response, parse_call_request};
pub use sha2::{Digest, Sha256};

pub struct FileBase {
    base: infobase::Infobase,
    config: Arc<mdconf::Configuration>,
}

impl FileBase {
    pub fn open(path: &Path) -> Result<FileBase, String> {
        let options = infobase::OpenOptions::mode(infobase::OpenMode::ReadWrite);
        let base = infobase::Infobase::open(path, options).map_err(|e| match e {
            infobase::Error::SchemaMismatch(_) => {
                "the schema of the base differs from the rules of its configuration".to_owned()
            }
            other => format!("cannot open the base: {other}"),
        })?;
        for w in base.warnings() {
            match w {
                infobase::Warning::Extensions => {
                    return Err("a base with configuration extensions is not served yet".to_owned());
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
        Ok(FileBase { base, config })
    }

    pub fn store(&self) -> Arc<dyn ibschema::store::Store> {
        self.base.store()
    }

    pub fn configuration(&self) -> Arc<mdconf::Configuration> {
        Arc::clone(&self.config)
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

    pub fn locale(&self) -> String {
        self.base.raw().db().info().locale
    }
}
