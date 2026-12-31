pub use crate::collections::{ValueTable, ValueTree};
pub use crate::values::boundary::{BoundaryKind, boundary_parts, new_boundary};
pub use crate::values::moment::{new_point_in_time, point_in_time_parts};
use bsl_vm::{Exception, Execution, Value};
use std::any::Any;

pub fn new_fixed_array(ex: &mut Execution, source: &Value) -> Result<Value, Exception> {
    let source = crate::collections::copy_value(
        ex,
        source,
        crate::collections::accounting::retained_shallow_bytes(source),
    )
    .map_err(|e| ex.call_error(e))?;
    ex.construct(
        crate::typedesc::idx("FixedArray"),
        &mut [bsl_vm::Arg::Val(source)],
    )
}

pub fn new_fixed_structure(ex: &mut Execution, source: &Value) -> Result<Value, Exception> {
    let source = crate::collections::copy_value(
        ex,
        source,
        crate::collections::accounting::retained_shallow_bytes(source),
    )
    .map_err(|e| ex.call_error(e))?;
    ex.construct(
        crate::typedesc::idx("FixedStructure"),
        &mut [bsl_vm::Arg::Val(source)],
    )
}

pub fn system_enum_value(type_name: &str, value_name: &str) -> Option<Value> {
    crate::enums::enum_value(
        platform_catalog::catalog().find_type(type_name)?,
        value_name,
    )
}

pub fn system_enum_names(v: &Value) -> Option<(&'static str, &'static str)> {
    let e = crate::enums::as_enum_value(v)?;
    let info = platform_catalog::catalog()
        .types()
        .get(usize::from(e.type_idx().0))?;
    Some((
        info.name_en.as_str(),
        info.values.get(e.index())?.name_en.as_str(),
    ))
}

pub fn system_enum_xdto(v: &Value) -> Option<(String, String, &'static str)> {
    crate::xdto::system_enum_xdto(v)
}

pub use crate::ui::WirePart;

pub type UiWireParts = (
    &'static str,
    Vec<(&'static str, WirePart)>,
    Option<WirePart>,
);

pub fn ui_wire_parts(v: &Value) -> Option<UiWireParts> {
    if let Some(attrs) = crate::ui::font::wire_attrs(v) {
        return Some(("Font", attrs, None));
    }
    if let Some((width, style)) = crate::ui::frame::wire_parts(v) {
        return Some((
            "Border",
            vec![("width", WirePart::Plain(width.to_string()))],
            Some(WirePart::Name(crate::ui::NS_UI, style)),
        ));
    }
    crate::ui::color::wire_text(v).map(|t| ("Color", Vec::new(), Some(t)))
}

pub fn ui_font_from_wire(attrs: &[(&str, &str)]) -> Option<Value> {
    crate::ui::font::font_of_wire(attrs)
}

pub fn validate_time_zone(units: &[u16]) -> Result<(), bsl_vm::HostError> {
    crate::globals::tz::parse_zone(units)
        .map(|_| ())
        .map_err(crate::bind::intl_error)
}

pub fn canonical_time_zone(name: &str) -> Result<String, bsl_vm::HostError> {
    let units: Vec<u16> = name.encode_utf16().collect();
    crate::globals::tz::parse_zone(&units)
        .map(|z| z.id().to_string())
        .map_err(crate::bind::intl_error)
}

pub fn server_to_session(ex: &Execution, d: bsl_prim::BslDate) -> bsl_prim::BslDate {
    if d == bsl_prim::BslDate::EMPTY || ex.session_time_zone() == ex.env().time_zone() {
        return d;
    }
    let utc = crate::globals::tz::server_zone(ex).map_or(d, |z| z.to_universal(d));
    crate::globals::tz::utc_to_session(ex, utc)
}

pub fn session_to_server(ex: &Execution, d: bsl_prim::BslDate) -> bsl_prim::BslDate {
    if d == bsl_prim::BslDate::EMPTY || ex.session_time_zone() == ex.env().time_zone() {
        return d;
    }
    let utc = crate::globals::tz::session_zone(ex).map_or(d, |z| z.to_universal(d));
    crate::globals::tz::server_zone(ex).map_or(utc, |z| z.to_local(utc))
}

pub fn new_value_table(ex: &mut Execution) -> Result<Value, Exception> {
    ex.construct(crate::typedesc::idx("ValueTable"), &mut [])
}

pub fn new_value_tree(ex: &mut Execution) -> Result<Value, Exception> {
    ex.construct(crate::typedesc::idx("ValueTree"), &mut [])
}

pub fn as_value_table(value: &Value) -> Option<&ValueTable> {
    let actual: &dyn Any = value.as_object()?.as_ref();
    actual.downcast_ref()
}

pub fn as_value_tree(value: &Value) -> Option<&ValueTree> {
    let actual: &dyn Any = value.as_object()?.as_ref();
    actual.downcast_ref()
}
