use crate::parts::{AdditionalIndex, IndexField, parse_additional_indexes};
use crate::startup::{
    ManagedConfigurationGraph, ManagedObjectsError,
    index::{GuidText, text},
    values::append,
};
use crate::{EntryData, ManagedEntries, ManagedEntrySource};
use md_xmlout::codec::parts::additional_indexes::entry_suffix;
use memory_budget::{BudgetError, BudgetedVec, Category, Charged, MemoryBudget};

fn charged_fields(
    budget: &MemoryBudget,
    fields: &[IndexField],
) -> Result<Charged<Vec<IndexField>>, BudgetError> {
    let mut out = BudgetedVec::try_with_capacity(budget, Category::Metadata, fields.len())?;
    for f in fields {
        out.try_push(*f)?;
    }
    Ok(out.into_charged_vec())
}

impl ManagedConfigurationGraph {
    pub fn load_additional_indexes<S: ManagedEntrySource + ?Sized>(
        mut self,
        entries: &ManagedEntries<'_, S>,
        keep: bool,
    ) -> Result<Self, ManagedObjectsError<S::Error>> {
        let budget = entries.memory_budget();
        if !self
            .graph
            .objects
            .objects
            .reservation()
            .budget()
            .same_scope(budget)
        {
            return Err(BudgetError::Overflow.into());
        }
        for at in 0..self.graph.objects.locations.len() {
            let object = self
                .graph
                .objects
                .resolve(at)
                .ok_or(BudgetError::Overflow)?;
            let Some(suffix) = entry_suffix(object.kind) else {
                continue;
            };
            if object.parts.additional_indexes.is_some() {
                return Err(BudgetError::Overflow.into());
            }
            let id = GuidText::new(object.id);
            let name = text(budget, &[id.as_str()?, ".", suffix])?;
            let data = entries.get(name.as_str())?;
            if !keep {
                entries.forget(name.as_str());
            }
            let node = match data.as_deref() {
                None => continue,
                Some(EntryData::Brace(doc)) => &doc.root,
                Some(_) => {
                    self.graph
                        .diagnostics
                        .miss(&["misc:additional_indexes:not_brace"])?;
                    continue;
                }
            };
            let list = match parse_additional_indexes(object, node) {
                Ok(list) => list,
                Err(why) => {
                    self.graph
                        .diagnostics
                        .miss(&["misc:additional_indexes:", why])?;
                    continue;
                }
            };
            let mut charged =
                BudgetedVec::try_with_capacity(budget, Category::Metadata, list.len())?
                    .into_charged_vec();
            for ix in list {
                let name = text(budget, &[&ix.name])?.into_string()?;
                let indexed = charged_fields(budget, &ix.indexed)?;
                let additional = charged_fields(budget, &ix.additional)?;
                let item = name.try_zip(indexed)?.try_zip(additional)?.map(
                    |((name, indexed), additional)| AdditionalIndex {
                        id: ix.id,
                        name,
                        table: ix.table,
                        indexed,
                        additional,
                    },
                );
                charged = append(charged, item)?;
            }
            self.graph.objects = self.graph.objects.install(
                at,
                charged,
                |object| object.parts.additional_indexes.is_none(),
                |object, list| {
                    object.parts.additional_indexes = Some(list);
                    None
                },
            )?;
        }
        Ok(self)
    }
}
