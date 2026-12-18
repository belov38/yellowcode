use crate::config::ManagedConfigTxnSource;
use crate::{Error, Result};
use brace::Guid;
use mdconf::templates::Template;
use onecd::Database;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

struct UnmeteredCache {
    budget: memory_budget::MemoryBudget,
    list: Vec<mdconf::EntryMeta>,
    index: mdconf::startup::ManagedIndex,
    templates: HashMap<(Guid, bool), Option<Template>>,
}

impl UnmeteredCache {
    fn build(src: &crate::config::ConfigTxnSource) -> Result<UnmeteredCache> {
        let list = mdconf::EntrySource::list(src)
            .map_err(|e| Error::Unsupported(format!("templates entries: {e}")))?;
        let budget =
            memory_budget::MemoryBudget::try_new(memory_budget::Limits::new(OWN_BUDGET_BYTES))
                .map_err(|e| Error::Unsupported(format!("templates: {e}")))?;
        let own = Unmetered {
            src,
            list: &list,
            budget: &budget,
        };
        let entries = mdconf::ManagedEntries::new(&own)
            .map_err(|e| Error::Unsupported(format!("templates entries: {e:?}")))?;
        let index = mdconf::startup::ManagedIndex::build(&entries)
            .map_err(|e| Error::Unsupported(format!("templates index: {e:?}")))?;
        Ok(UnmeteredCache {
            budget,
            list,
            index,
            templates: HashMap::new(),
        })
    }
}

#[derive(Clone)]
pub struct TemplateReader {
    db: Arc<Database>,
    cache: Arc<Mutex<Option<UnmeteredCache>>>,
    extension_templates: Arc<HashMap<Guid, Template>>,
}

impl TemplateReader {
    pub(crate) fn new(
        db: Arc<Database>,
        extension_templates: Arc<HashMap<Guid, Template>>,
    ) -> TemplateReader {
        TemplateReader {
            db,
            cache: Arc::new(Mutex::new(None)),
            extension_templates,
        }
    }

    pub fn warm(&self) -> Result<()> {
        let txn = self.db.read();
        if txn.memory_budget().is_some() {
            return Ok(());
        }
        let mut guard = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_none() {
            let src = crate::config::ConfigTxnSource::read(&txn, "CONFIG")?;
            *guard = Some(UnmeteredCache::build(&src)?);
        }
        Ok(())
    }

    pub fn read(&self, id: Guid, common: bool) -> Result<Option<memory_budget::Charged<Template>>> {
        if let Some(tpl) = self.extension_templates.get(&id) {
            return Ok(Some(charge_unmetered(tpl.clone())?));
        }
        let txn = self.db.read();
        let Some(budget) = txn.memory_budget().cloned() else {
            let mut guard = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(cached) = guard.as_ref()
                && let Some(hit) = cached.templates.get(&(id, common))
            {
                let hit = hit.clone();
                drop(guard);
                drop(txn);
                return hit.map(charge_unmetered).transpose();
            }
            let src = crate::config::ConfigTxnSource::read(&txn, "CONFIG")?;
            if guard.is_none() {
                *guard = Some(UnmeteredCache::build(&src)?);
            }
            let Some(cached) = guard.as_mut() else {
                return Err(Error::Unsupported("templates cache uninitialized".into()));
            };
            let own = Unmetered {
                src: &src,
                list: &cached.list,
                budget: &cached.budget,
            };
            let entries = mdconf::ManagedEntries::new(&own)
                .map_err(|e| Error::Unsupported(format!("templates entries: {e:?}")))?;
            let mut diagnostics = mdconf::startup::ManagedDiagnostics::new(&cached.budget)
                .map_err(|e| Error::Unsupported(format!("templates: {e:?}")))?;
            let tpl = mdconf::startup::read_one_template(
                &entries,
                &cached.index,
                id,
                common,
                &mut diagnostics,
            )
            .map_err(|e| Error::Unsupported(format!("template: {e:?}")))?;
            cached
                .templates
                .insert((id, common), tpl.as_deref().cloned());
            return Ok(tpl);
        };
        let src = ManagedConfigTxnSource::read_in(&txn, "CONFIG", &budget)?;
        one(&src, id, common)
    }
}

fn charge_unmetered(tpl: Template) -> Result<memory_budget::Charged<Template>> {
    let budget = memory_budget::MemoryBudget::try_new(memory_budget::Limits::new(OWN_BUDGET_BYTES))
        .map_err(|e| Error::Unsupported(format!("templates: {e}")))?;
    let mut files = memory_budget::BudgetedVec::<(String, Vec<u8>)>::try_with_capacity(
        &budget,
        memory_budget::Category::Metadata,
        tpl.files.len(),
    )
    .map_err(|e| Error::Unsupported(format!("templates: {e}")))?;
    for entry in tpl.files {
        files
            .try_push(entry)
            .map_err(|e| Error::Unsupported(format!("templates: {e}")))?;
    }
    Ok(files.into_charged_vec().map(|files| Template {
        kind: tpl.kind,
        files,
    }))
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
        .map_err(|e| Error::Unsupported(format!("templates: {e:?}")))?;
    mdconf::startup::read_one_template(&entries, &index, id, common, &mut diagnostics)
        .map_err(|e| Error::Unsupported(format!("template: {e:?}")))
}

struct Unmetered<'a> {
    src: &'a crate::config::ConfigTxnSource<'a>,
    list: &'a [mdconf::EntryMeta],
    budget: &'a memory_budget::MemoryBudget,
}

impl mdconf::ManagedEntrySource for Unmetered<'_> {
    type Error = mdconf::Error;

    fn list(&self) -> &[mdconf::EntryMeta] {
        self.list
    }

    fn memory_budget(&self) -> &memory_budget::MemoryBudget {
        self.budget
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
        let Some(bytes) = mdconf::EntrySource::stored_bounded(self.src, name, limit)? else {
            return Ok(None);
        };
        let budget_error =
            |e: memory_budget::BudgetError| mdconf::Error::Io(std::io::Error::other(e.to_string()));
        let mut copy = memory_budget::BudgetedVec::try_with_capacity(
            self.budget,
            memory_budget::Category::Metadata,
            bytes.len(),
        )
        .map_err(budget_error)?;
        copy.try_extend_from_slice(&bytes).map_err(budget_error)?;
        Ok(Some(copy.into_charged_vec()))
    }
}
