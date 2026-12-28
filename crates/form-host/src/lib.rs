#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod args;
mod assign;
mod attribute;
mod chart;
mod commands;
mod consts;
pub mod data;
pub(crate) mod data_settings;
mod described;
mod dlist_rows;
mod exports;
pub(crate) mod extmd_obj;
mod form;
mod interactive_rights;
mod item_defaults;
mod items;
mod names;
mod opaque;
mod open;
pub mod proto;
mod record_set;
pub mod replay;
pub mod scenario;
mod state_presentation;

pub use form::{AddedAttribute, AttributeChanges, ServerFormObject};
pub use open::{
    FormSpec, OpenError, OpenOutcome, OpenParams, PostingAsked, ServerForm, WriteEvents,
    WriteOutcome, form_names, open_on_server,
};

pub fn register_form_data(reg: &mut bsl_vm::Registry) {
    data::register(reg);
    attribute::register(reg);
}

pub fn register(reg: &mut bsl_vm::Registry) {
    register_form_data(reg);
    chart::register(reg);
    proto::gsearch::register(reg);
    yellowcode_core::remote::planner::register(reg, || {
        std::rc::Rc::new(yellowcode_core::remote::planner::VmLeaves)
    });
}
