#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]
#![forbid(unsafe_code)]

mod field;
mod node;
mod spec;
mod storage;
mod xdto;
mod xml;

pub use field::{field_path, new_field, new_parameter};
pub use node::{new_conditional_appearance, new_filter, new_settings};
pub use xml::{schema_from_xml, settings_from_xml};

use bsl_vm::{Registry, TypeImpl};
use std::sync::Arc;

pub fn register(reg: &mut Registry) {
    let c = platform_catalog::catalog();
    if let Some(t) = c.find_type("DataCompositionField") {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(field::construct_field)),
            },
        );
    }
    if let Some(t) = c.find_type("DataCompositionParameter") {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(field::construct_parameter)),
            },
        );
    }
    if let Some(t) = c.find_type("DataCompositionSettings") {
        let _ = bsl_stdlib::register_xdto_codec(t, Arc::new(xdto::SettingsCodec));
        bsl_stdlib::register_codec(t, Arc::new(storage::SettingsStorage));
    }
    for id in spec::CONSTRUCTIBLE {
        if let Some(t) = c.find_type(id) {
            let id: &'static str = id;
            reg.type_impl(
                t,
                TypeImpl {
                    ctor: Some(Arc::new(move |_, _| node::construct(id))),
                },
            );
        }
    }
}
