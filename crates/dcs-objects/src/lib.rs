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

mod aggregate;
mod appearance;
mod avail;
mod balance;
mod calc;
mod charts;
mod compose;
mod detail;
mod details;
mod field;
mod folders;
mod grid;
mod group;
mod hier;
mod host_fields;
mod id;
mod looks;
mod node;
pub mod optional;
mod output;
mod param_expr;
mod parts;
mod pivot;
mod process;
mod quick;
mod records;
mod spec;
mod storage;
mod table;
mod template_lib;
mod vc_compose;
mod vc_output;
mod widths;
mod xdto;
mod xml;

pub use avail::{ListColumn, query_columns};
pub use charts::{ChartScales, chart_scales};
pub use details::{CellDetails, FieldKind, FieldValue, cell_details};
pub use field::{BALANCE_PERIODS, field_path, new_field, new_parameter};
pub use host_fields::{FieldsHost, HostField};
pub use node::{
    ComposerChanges, apply_user_settings_xml, clear_fixed_settings, clear_user_settings,
    composer_changes, composer_notifications, copy_of_settings, data_set_fields_matter,
    data_set_fields_notifications, is_settings, is_user_settings, load_list_settings,
    new_conditional_appearance, new_data_set_fields, new_filter, new_list_composer, new_settings,
    reset_composer_changes, reset_composer_notifications, restore_variant_settings,
    set_composer_notifications, set_fields_host, set_list_parameters, settings_with_appearance,
};
pub use quick::{QuickKind, QuickSetting, quick_settings, title_of_name};
pub use template_lib::{OwnTemplate, register_library};
pub use xml::{
    UserFieldExpr, chart_color_keys, schema_from_xml, settings_from_xml,
    settings_user_field_expressions, user_settings_from_xml,
};

pub fn details_number(v: &bsl_vm::Value) -> Option<u32> {
    details::number(v)
}

pub fn enum_lexical(v: &bsl_vm::Value) -> Option<&'static str> {
    let e = bsl_stdlib::enums::as_enum_value(v)?;
    platform_catalog::catalog()
        .type_info(e.type_idx())
        .name_en
        .starts_with("DataComposition")
        .then(|| e.name_en())
}

pub fn id_text(v: &bsl_vm::Value) -> Option<String> {
    id::text_of(v).map(str::to_string)
}

use bsl_vm::{Registry, TypeImpl};
use std::sync::Arc;

pub(crate) fn run_query(
    ex: &mut bsl_vm::Execution,
    q: &bsl_vm::Value,
) -> Result<bsl_vm::Value, bsl_vm::Exception> {
    query::of_composition(q);
    ex.call_method(q, "Выполнить", &mut [], true)
}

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
    id::register();
    for key in [
        "DataCompositionFilterItem",
        "DataCompositionSettingsParameterValue",
        "DataCompositionFilter",
        "DataCompositionOrder",
        "DataCompositionSelectedFields",
        "DataCompositionConditionalAppearance",
    ] {
        if let Some(t) = c.find_type(key) {
            let _ = bsl_stdlib::register_xdto_codec(t, Arc::new(xdto::ItemCodec(key)));
        }
    }
    if let Some(t) = c.find_type("DataCompositionUserSettings") {
        let _ = bsl_stdlib::register_xdto_codec(t, Arc::new(xdto::UserSettingsCodec));
        bsl_stdlib::register_codec(t, Arc::new(storage::UserSettingsStorage));
    }
    for (id, ctor) in [
        (
            "DataCompositionTemplateComposer",
            Arc::new(compose::construct_composer) as bsl_vm::CtorFn,
        ),
        ("DataCompositionProcessor", Arc::new(process::construct)),
        (
            "DataCompositionResultSpreadsheetDocumentOutputProcessor",
            Arc::new(output::construct),
        ),
        ("DataCompositionDetailsData", Arc::new(details::construct)),
        (
            "ПроцессорВыводаРезультатаКомпоновкиДанныхВКоллекциюЗначений",
            Arc::new(vc_output::construct),
        ),
        (
            "DataCompositionAvailableSettingsSource",
            Arc::new(node::construct_source),
        ),
    ] {
        if let Some(t) = c.find_type(id) {
            reg.type_impl(t, TypeImpl { ctor: Some(ctor) });
        }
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
