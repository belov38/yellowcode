#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
#![forbid(unsafe_code)]

pub mod api;
mod binary;
pub mod bind;
pub mod collab;
#[cfg(feature = "collate")]
pub mod collate;
pub mod collections;
mod convert;
pub mod enums;
mod errproc;
mod errproc_settings;
mod fs;
mod globals;
mod http_request;
mod json;
mod mail;
mod mail_message;
mod notification;
pub mod present;
pub mod serial;
mod session;
mod sort;
mod symbols;
mod text;
pub mod typedesc;
mod ui;
pub mod values;
mod xdto;
mod xml;
mod ziparc;
mod zipwrite;

pub use binary::{binary_buffer_bytes, new_binary_buffer, stream_bytes};
pub use collections::{
    add_repeated_column, array_items, is_fixed_array, is_fixed_map, is_fixed_structure, map_pairs,
    map_put, new_array, new_fixed_array_of, new_fixed_map, new_fixed_structure_of, new_map,
    new_map_of, new_structure, new_value_list, structure_fields, structure_get, value_list_items,
    value_table_row_cells,
};
pub use fs::MemFs;
pub use globals::data::encoding_from_value;
pub use globals::tz::server_local_now;
pub use serial::codec::{InternalReader, InternalWriter, ValueCodec, register_codec};
pub use serial::opaque::{FdParagraph, stored_formatted_document};
pub use serial::storage::{
    new_value_storage, value_storage_bytes, value_storage_from_bytes, value_storage_of_cell,
};
pub use serial::xmlvalue::{from_xml_string, to_xml_string};
pub use typedesc::{
    AllowedLength, AllowedSign, BinaryQualifiers, DateParts, DateQualifiers, NumberQualifiers,
    StringQualifiers, TypeDescription, cast_value, new_type_description, type_description_of,
    types_of_set,
};
pub use ui::color::color_of_lexical;
pub use ui::fdoc::is_made_by_code as formatted_document_made_by_code;
pub use ui::formatted::markup_of as formatted_string_markup;
pub use ui::picture::{PictureParts, picture_bytes, picture_of_parts, picture_parts};
pub use ui::shortcut;
pub mod formatted_html {
    pub use crate::ui::fdoc::{
        ITEMS_HTML, Paragraph, Run, SharedParagraphs, UnseenHtml, add_args, get_html_args,
        html_of_paragraphs, new_epoch, paragraph_items, paragraphs_bytes, paragraphs_of_html,
        set_html_args, text_of_paragraphs,
    };
}
pub use ui::{PictureNames, StyleItem, StyleItemKind, StyleItems, picture_library};
pub use values::{YearMonthDay, standard_period_days};
pub use xdto::{
    ReservedXdtoName, ScalarProjection, XdtoCodec, XdtoCtx, XdtoData, register_xdto_codec,
};

use bsl_vm::Registry;
use std::sync::Arc;

pub fn register(reg: &mut Registry) {
    reg.set_presenter(Arc::new(present::present));
    convert::register(reg);
    enums::register(reg);
    errproc::register(reg);
    errproc_settings::register(reg);
    symbols::register(reg);
    collections::register(reg);
    values::register(reg);
    typedesc::register(reg);
    binary::register(reg);
    globals::register(reg);
    json::register(reg);
    mail::register(reg);
    mail_message::register(reg);
    notification::register(reg);
    serial::register(reg);
    fs::register(reg);
    text::register(reg);
    ui::register(reg);
    xml::register(reg);
    xdto::register(reg);
    ziparc::register(reg);
    zipwrite::register(reg);
    http_request::register(reg);
    values::placeholder::register(reg);
}

#[cfg(all(test, feature = "collate"))]
extern crate self as bsl_stdlib;
#[cfg(all(test, feature = "collate"))]
#[path = "../tests/support/mod.rs"]
mod collate_test_support;
