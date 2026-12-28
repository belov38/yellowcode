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
mod host;
pub use host::{PresentationException, QueryHost, QueryHostProvider, VmExecHost};
pub use query_ir::fold;
mod dcs;
mod dcs_lineage;
pub use dcs_lineage::SourceField;
mod errors;
mod query_obj;
pub use query_obj::{of_composition, result_columns, rows_failed};
pub mod schema;
pub use dcs::{DcsQueryShape, closed_columns, dcs_query_shape};
pub use result_obj::dcs_format_scale;

pub fn register(reg: &mut bsl_vm::Registry, provider: std::sync::Arc<dyn QueryHostProvider>) {
    use bsl_vm::TypeImpl;
    use std::sync::Arc;
    schema::register_with_host(reg, provider.clone());
    if let Some(ty) = platform_catalog::catalog().find_type("Query") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |ex, args| {
                    query_obj::Query::construct(ex, args, ty, provider.clone())
                })),
            },
        );
    }
    if let Some(ty) = platform_catalog::catalog().find_type("TempTablesManager") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, _| Ok(manager::Manager::construct(ty)))),
            },
        );
    }
}

pub mod values;

mod columns;
mod manager;
mod params_desc;
mod result_obj;
mod selection;

mod unload;
