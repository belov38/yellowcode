#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod access_right;
mod addin;
mod aggregates;
pub mod app;
mod auth_settings;
mod bgjobs;
mod client_env;
mod client_iface;
mod client_types;
pub mod iface_layout;
mod new_object;
mod notices;
mod odata;
mod password_policies;
mod templates;
mod transfer;
pub use access_right::unhindered;
pub use templates::{TemplateSource, component_template};
pub type TemplateId = brace::Guid;
pub use md_model::templates::Template as ConfigTemplate;
mod changes;
pub mod choice_data;
mod closed;
pub use closed::{OBJECT_STANDARD_ATTRS, common_applies, is_table};
mod codes;
mod commit_guard;
mod current_language;
mod data_lock;
mod delete;
pub mod error;
pub mod errors;
mod event_log;
mod event_log_read;
mod event_log_structure;
mod event_names;
mod event_use;
mod events;
mod exchange_msg;
mod exchange_params;
mod exclusive;
mod extensions;
mod find_refs;
mod fo_version;
pub mod form_choice;
mod fts;
mod functional_option;
mod hierarchy;
mod history;
mod history_params;
mod home_page;
mod host;
mod ib_timezone;
pub use ib_timezone::ParamsSource;

pub fn md5(input: &[u8]) -> [u8; 16] {
    ib_timezone::md5(input)
}
pub mod intercepts;
pub mod journal;
mod kind_managers;
pub mod locks;
pub mod log_events;
pub mod managers;
mod meta;
mod misc_globals;
pub mod model;
pub mod modules;
pub mod names;
mod navlink;
mod numerator;
mod object_locks;
mod open_change;
pub use object_locks::{force_unlock, lock_form_data};
pub mod objects;
mod objtab;
pub use objtab::{SectionState, put_section_state, section_state};
mod picture_lib;
pub use picture_lib::{std_picture_name, std_picture_name_by_id};
mod platform_values;
mod posting;
mod predefined;
pub mod present;
mod query_builder;
mod queryhost;
pub mod raised;
mod read;
mod read_budget;
mod read_scope;
mod readtab;
mod records;
mod recordset;
mod regread;
mod report_builder;
mod rights;
mod rls;
mod sched;
mod select;
mod separation_mode;
mod sequences;
pub use separation_mode::{LogSeparator, separators_conditionally_off};
mod row_check;
pub mod row_filter;
mod serial;
mod server_env;
pub mod session;
mod session_info;
mod session_lock;
mod set_exports;
mod settings_cfg;
pub use settings_cfg::HANDLER_RAISED as HANDLER_OF_A_STORAGE_RAISED;
mod settings_desc;
mod settings_storage;
mod style;
pub mod temp_storage;
#[doc(hidden)]
pub mod totals;
pub mod txn;
mod txn_globals;
pub mod types;
mod user_message;
mod users;
pub mod values;
mod write;
mod write_checks;
mod write_hooks;
mod xml_strings;

pub use app::*;
pub use bgjobs::{FIRST_LOOK_MS, JobHost, JobStart, Planner, ThreadJobHost, local_now, run_job};
pub use error::{AppError, Result};
pub use query::{
    closed_columns as query_closed_columns, result_columns as query_columns,
    rows_failed as query_rows_failed,
};
pub use queryhost::CallQueryProvider;
pub use read_scope::{DataArea, ReadOnlyScope};
pub use recordset::is_empty_record_key;
#[doc(hidden)]
pub use regread::{FormSetEdit, QueryingMethod, form_set_edit, record_manager_key_names};
pub use rights::{
    MovementsRead, Right, RightTarget, hides_records, movements_read, reads_under_rights,
};
pub use session::*;
pub use settings_storage::{
    ErrorProcessingRecord, ReadsSetting, SearchHistoryItem, SystemSettingsRecord, UserSettingLoad,
    UserSettingSaveItem, UserSettingValue, UserSettingsError, can_save_user_data,
    delete_system_settings_record, error_processing_records, save_settings_parts_in,
    save_system_settings_parts, save_system_settings_text, settings_files_in,
    system_settings_files, system_settings_record, user_settings_delete, user_settings_load,
    user_settings_load_default, user_settings_save, user_settings_save_array,
    user_settings_version,
};
pub use txn_globals::{
    LeftOpen, begin_level, commit_level, end_form_level, end_left_open, roll_back_level,
    take_undone, transaction_depth, transaction_failed, written_by_platform,
};
pub use user_message::{TakenMessage, take_messages};
pub use xml_strings::register as register_xml_strings;
