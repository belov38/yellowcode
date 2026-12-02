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
        let Some(budget) = txn.memory_budget().cloned() else {
            let src = crate::config::ConfigTxnSource::read(&txn, "CONFIG")?;
            let list = mdconf::EntrySource::list(&src)
                .map_err(|e| Error::Unsupported(format!("templates entries: {e}")))?;
            let own = Unmetered {
                src,
                list,
                budget: memory_budget::MemoryBudget::try_new(memory_budget::Limits::new(
                    OWN_BUDGET_BYTES,
                ))
                .map_err(|e| Error::Unsupported(format!("templates: {e}")))?,
            };
            return one(&own, id, common);
        };
        let src = ManagedConfigTxnSource::read_in(&txn, "CONFIG", &budget)?;
        one(&src, id, common)
    }
}

const OWN_BUDGET_BYTES: u64 = 1 << 30;

fn one<S: mdconf::ManagedEntrySource>(
    src: &S,
    id: Guid,
    common: bool,
) -> Result<Option<memory_budget::Charged<Template>>>
where
    S::Error: std::fmt::Debug,
{
    let entries = mdconf::ManagedEntries::new(src)
        .map_err(|e| Error::Unsupported(format!("templates entries: {e:?}")))?;
    let index = mdconf::startup::ManagedIndex::build(&entries)
        .map_err(|e| Error::Unsupported(format!("templates index: {e:?}")))?;
    let mut diagnostics = mdconf::startup::ManagedDiagnostics::new(src.memory_budget())
        .map_err(|e| Error::Unsupported(format!("templates: {e}")))?;
    mdconf::startup::read_one_template(&entries, &index, id, common, &mut diagnostics)
        .map_err(|e| Error::Unsupported(format!("template: {e:?}")))
}

struct Unmetered<'a> {
    src: crate::config::ConfigTxnSource<'a>,
    list: Vec<mdconf::EntryMeta>,
    budget: memory_budget::MemoryBudget,
}

impl mdconf::ManagedEntrySource for Unmetered<'_> {
    type Error = mdconf::Error;

    fn list(&self) -> &[mdconf::EntryMeta] {
        &self.list
    }

    fn memory_budget(&self) -> &memory_budget::MemoryBudget {
        &self.budget
    }

    fn stored(
        &self,
        name: &str,
    ) -> std::result::Result<Option<memory_budget::Charged<Vec<u8>>>, Self::Error> {
        self.stored_bounded(name, usize::MAX)
    }

    fn stored_bounded(
        &self,
        name: &str,
        limit: usize,
    ) -> std::result::Result<Option<memory_budget::Charged<Vec<u8>>>, Self::Error> {
        let Some(bytes) = mdconf::EntrySource::stored_bounded(&self.src, name, limit)? else {
            return Ok(None);
        };
        let budget_error =
            |e: memory_budget::BudgetError| mdconf::Error::Io(std::io::Error::other(e.to_string()));
        let mut copy = memory_budget::BudgetedVec::try_with_capacity(
            &self.budget,
            memory_budget::Category::Metadata,
            bytes.len(),
        )
        .map_err(budget_error)?;
        copy.try_extend_from_slice(&bytes).map_err(budget_error)?;
        Ok(Some(copy.into_charged_vec()))
    }
}
