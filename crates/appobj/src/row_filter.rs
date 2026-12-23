use bsl_vm::{CallResult, Execution, TypeId, Value};

pub fn filter_fields(filter: &Value) -> Option<Vec<(String, Value)>> {
    let structure = platform_catalog::catalog().find_type("Структура")?;
    (filter.type_id() == TypeId::of_catalog(structure))
        .then(|| bsl_stdlib::structure_fields(filter))?
}

pub fn holds(ex: &mut Execution, cell: &Value, value: &Value) -> CallResult<bool> {
    bsl_vm::ops::charge_equal(ex, cell, value)?;
    Ok(same_value(cell, value))
}

pub fn same_value(a: &Value, b: &Value) -> bool {
    !matches!(
        (a, b),
        (Value::Bool(_), Value::Number(_)) | (Value::Number(_), Value::Bool(_))
    ) && bsl_vm::ops::equal(a, b)
}

pub fn listed_names(list: &str) -> impl Iterator<Item = &str> {
    list.split(',')
        .filter(|name| !name.is_empty())
        .map(str::trim)
}
