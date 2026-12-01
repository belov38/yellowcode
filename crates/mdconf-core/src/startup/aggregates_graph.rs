use crate::parts::{Aggregate, parse_aggregates};
use crate::startup::{
    ManagedConfigurationGraph, ManagedObjectsError,
    index::{GuidText, text},
    values::append,
};
use crate::{EntryData, ManagedEntries, ManagedEntrySource, MdKind};
use memory_budget::{BudgetError, BudgetedVec, Category};
impl ManagedConfigurationGraph {
    pub fn load_aggregates<S: ManagedEntrySource + ?Sized>(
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
            if object.kind != MdKind::AccumulationRegister {
                continue;
            }
            if object.parts.aggregates.is_some() {
                return Err(BudgetError::Overflow.into());
            }
            let mut dims = BudgetedVec::new(budget, Category::Metadata)?;
            for d in object.dimensions() {
                dims.try_push(d.id)?;
            }
            let id = GuidText::new(object.id);
            let name = text(budget, &[id.as_str()?, ".3"])?;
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
                        .miss(&["misc:aggregates:not_brace"])?;
                    continue;
                }
            };
            let list = match parse_aggregates(dims.as_slice(), node) {
                Ok(list) => list,
                Err(why) => {
                    self.graph.diagnostics.miss(&["misc:aggregates:", why])?;
                    continue;
                }
            };
            let mut charged =
                BudgetedVec::try_with_capacity(budget, Category::Metadata, list.len())?
                    .into_charged_vec();
            for a in list {
                let mut dimensions =
                    BudgetedVec::try_with_capacity(budget, Category::Metadata, a.dimensions.len())?;
                for d in &a.dimensions {
                    dimensions.try_push(*d)?;
                }
                let item = dimensions.into_charged_vec().map(|dimensions| Aggregate {
                    id: a.id,
                    use_: a.use_,
                    periodicity: a.periodicity,
                    dimensions,
                });
                charged = append(charged, item)?;
            }
            self.graph.objects = self.graph.objects.install(
                at,
                charged,
                |object| object.parts.aggregates.is_none(),
                |object, list| {
                    object.parts.aggregates = Some(list);
                    None
                },
            )?;
        }
        Ok(self)
    }
}
