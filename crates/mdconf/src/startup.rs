pub use crate::facade::{C6Graph, FormsGraph, ManagedConfigurationLoad};
pub use crate::selected_codecs::{
    read_selected_flowchart, read_selected_form, read_selected_template,
};
pub use crate::selected_form_facts::{FormFactFrame, write_form_facts, write_form_facts_checked};
pub use md_forms::startup::ManagedForm;
pub use mdconf_core::startup::*;

pub fn read_one_template<S: crate::ManagedEntrySource + ?Sized>(
    entries: &crate::ManagedEntries<'_, S>,
    index: &ManagedIndex,
    id: brace::Guid,
    common: bool,
    diagnostics: &mut ManagedDiagnostics,
) -> Result<Option<memory_budget::Charged<crate::templates::Template>>, ManagedObjectsError<S::Error>>
{
    md_graphics::startup::c6_codec::one_template(entries, index, id, common, true, diagnostics)
}
