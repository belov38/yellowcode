use crate::config::ManagedConfigTxnSource;
use crate::{Error, Result};
use brace::Guid;
use mdconf::templates::Template;
use onecd::Database;
use std::sync::Arc;

#[derive(Clone)]
pub struct TemplateReader {
    db: Arc<Database>,
}

impl TemplateReader {
    pub(crate) fn new(db: Arc<Database>) -> TemplateReader {
        TemplateReader { db }
    }

    pub fn read(&self, id: Guid, common: bool) -> Result<Option<memory_budget::Charged<Template>>> {
        let txn = self.db.read();
        let budget = txn.memory_budget().cloned().ok_or_else(|| {
            Error::Unsupported("templates of an infobase opened without a memory budget".into())
        })?;
        let src = ManagedConfigTxnSource::read_in(&txn, "CONFIG", &budget)?;
        let entries = mdconf::ManagedEntries::new(&src)
            .map_err(|e| Error::Unsupported(format!("templates entries: {e:?}")))?;
        let index = mdconf::startup::ManagedIndex::build(&entries)
            .map_err(|e| Error::Unsupported(format!("templates index: {e}")))?;
        let mut diagnostics = mdconf::startup::ManagedDiagnostics::new(&budget)
            .map_err(|e| Error::Unsupported(format!("templates: {e}")))?;
        let t = mdconf::startup::read_one_template(&entries, &index, id, common, &mut diagnostics)
            .map_err(|e| Error::Unsupported(format!("template: {e:?}")))?;
        Ok(t)
    }
}
