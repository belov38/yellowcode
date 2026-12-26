pub mod addin;
pub mod adopted;
pub(crate) mod appearance;
pub(crate) mod auto_graft;
pub(crate) mod autoitems;
mod call;
mod characteristic;
pub(crate) mod list_fields;
pub use call::{
    KeptMessage, composer_of_call_param, form_messages_body, is_spreadsheet_doc, message_reference,
    messages_body, spreadsheet_of_call_param, spreadsheet_param_xml, spreadsheet_ret_xml,
};
pub use data_param::form_data_of_call_param;
mod choice;
mod choice_list;
mod choice_rebuild;
pub mod cmi;
mod command_layout;
mod compose;
pub(crate) mod composer_items;
mod created;
mod created_place;
mod customize;
mod customize_store;
mod data_param;
mod dcs;
pub mod descr;
mod details;
mod dlist;
mod dlist_names;
pub(crate) mod elements;
pub mod extmd;
pub mod files;
pub(crate) mod fo;
mod form_choice;
mod generated;
pub mod gsearch;
mod hierarchy;
mod hippo;
mod list_call;
pub(crate) mod list_quick;
pub(crate) use call::{same_event, write_action_event};
pub(crate) use created::{FIELD_EVENTS, PictureKind, picture_kind};
pub(crate) use hippo::platform_text;
pub(crate) use report_fields::{title_of_name, title_text};
pub mod host;
pub mod misc;
mod moxel;
pub(crate) mod pform;
mod presentation;
pub mod query;
mod quick;
mod record_set;
mod relayout;
mod report_cd;
mod report_fields;
pub(crate) mod report_form;
pub(crate) mod rights;
mod rows;
pub mod session;
pub(crate) mod sysform;
pub(crate) mod sysform_allfunc;
pub(crate) mod sysform_dcs_dialogs;
pub(crate) mod sysform_favorites;
pub(crate) mod sysform_find;
pub(crate) mod sysform_header;
pub(crate) mod sysform_help;
pub(crate) mod sysform_history;
pub(crate) mod sysform_history_filter;
pub(crate) mod sysform_home;
pub(crate) mod sysform_lock;
pub(crate) mod sysform_output;
pub(crate) mod sysform_period;
pub(crate) mod sysform_report;
pub(crate) mod sysform_scale;
pub(crate) mod sysform_settings;
pub(crate) mod sysform_spreadsheet85;
pub(crate) mod sysform_storage;
pub(crate) mod sysform_url;
mod trdata;
mod trprops;
mod type_restriction;
pub mod wire;
mod xml;

pub(crate) fn exc_text(e: &bsl_vm::Exception) -> String {
    match e {
        bsl_vm::Exception::Catchable(i) => {
            let mut t = i.description.to_string_lossy();
            let mut c = i.cause.clone();
            while let Some(x) = c {
                t.push_str(" <- ");
                t.push_str(&x.description.to_string_lossy());
                c = x.cause.clone();
            }
            t
        }
        bsl_vm::Exception::Fatal(f) => format!("fatal: {f:?}"),
    }
}
