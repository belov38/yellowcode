use crate::{columns, errors, result_obj::ResultData};
use bsl_vm::{Arg, CallResult, Execution, TypeId, Value};
use query_exec::{
    totals::RowRef,
    walk::{self, TreeRow, Unloaded, Walk},
};

pub(crate) fn unload(ex: &mut Execution, data: &ResultData, walk: Walk) -> CallResult<Value> {
    let count = data
        .result
        .totals
        .as_ref()
        .map_or(data.result.rows.len(), |t| t.records.len());
    let payload = data
        .result
        .rows
        .iter()
        .chain(data.result.totals.iter().flat_map(|t| t.totals.iter()))
        .fold(0u64, |n, row| {
            n.saturating_add(query_exec::ops::row_bytes(row))
        });
    ex.reserve(
        payload.saturating_add(
            (count as u64).saturating_mul(
                256u64.saturating_add((data.names.len() as u64).saturating_mul(128)),
            ),
        ),
    )?;
    let unloaded = walk::unload(&data.result, walk).map_err(|e| errors::walk_error(ex, e))?;
    let out = ex.construct(
        columns::idx(if matches!(unloaded, Unloaded::Table(_)) {
            "ValueTable"
        } else {
            "ValueTree"
        })?,
        &mut [],
    )?;
    add_columns(ex, data, &out)?;
    match unloaded {
        Unloaded::Table(rows) => {
            for source in rows {
                ex.charge(1)?;
                let row = ex.call_method(&out, "Add", &mut [], true)?;
                fill(ex, data, &row, source)?;
            }
        }
        Unloaded::Tree(rows) => {
            let roots = ex.get_member(&out, "Rows")?;
            let mut stack: Vec<(&[TreeRow], usize, Value)> = vec![(&rows, 0, roots)];
            while let Some((nodes, i, destination)) = stack.last_mut() {
                ex.charge(1)?;
                let Some(node) = nodes.get(*i) else {
                    stack.pop();
                    continue;
                };
                *i += 1;
                let row = ex.call_method(destination, "Add", &mut [], true)?;
                fill(ex, data, &row, node.row)?;
                if !node.children.is_empty() {
                    let children = ex.get_member(&row, "Rows")?;
                    stack.push((&node.children, 0, children));
                }
            }
        }
    }
    Ok(out)
}
pub(crate) fn as_lines(ex: &mut Execution, v: &Value) -> CallResult<Option<Value>> {
    let Some((data, cursor)) = crate::selection::records(v) else {
        return Ok(None);
    };
    let Some(cursor) = cursor else {
        let walk = if data.result.totals.is_some() {
            Walk::ByGroups
        } else {
            Walk::Direct
        };
        let out = unload(ex, &data, walk)?;
        if walk == Walk::Direct {
            return Ok(Some(out));
        }
        let table = ex.construct(columns::idx("ValueTable")?, &mut [])?;
        add_columns(ex, &data, &table)?;
        let rows = ex.get_member(&out, "Rows")?;
        copy(ex, &data, &rows, &table)?;
        return Ok(Some(table));
    };
    let count = cursor.count();
    ex.reserve(
        (count as u64)
            .saturating_mul(256u64.saturating_add((data.names.len() as u64).saturating_mul(128))),
    )?;
    let table = ex.construct(columns::idx("ValueTable")?, &mut [])?;
    add_columns(ex, &data, &table)?;
    let records = crate::selection::new(data.clone(), cursor)?;
    while matches!(
        ex.call_method(&records, "Next", &mut [], true)?,
        Value::Bool(true)
    ) {
        ex.charge(1)?;
        let row = ex.call_method(&table, "Add", &mut [], true)?;
        for i in 0..data.names.len() {
            let at = Value::from(i as i64);
            let mut args = [Arg::Val(at.clone())];
            let value = ex.call_method(&records, "Get", &mut args, true)?;
            if !crate::result_obj::is_result(&value) {
                ex.index_set(&row, &at, value)?;
            }
        }
    }
    Ok(Some(table))
}
fn copy(ex: &mut Execution, data: &ResultData, rows: &Value, table: &Value) -> CallResult<()> {
    let rows = rows
        .as_object()
        .ok_or_else(|| errors::internal("rows of a tree"))?;
    for i in 0..rows.iter_len(ex).unwrap_or(0) {
        ex.charge(1)?;
        let from = rows.iter_get(ex, i)?;
        let row = ex.call_method(table, "Add", &mut [], true)?;
        for i in 0..data.names.len() {
            let at = Value::from(i as i64);
            let value = ex.index_get(&from, &at)?;
            ex.index_set(&row, &at, value)?;
        }
    }
    Ok(())
}
fn add_columns(ex: &mut Execution, data: &ResultData, out: &Value) -> CallResult<()> {
    let cols = ex.get_member(out, "Columns")?;
    for (i, name) in data.names.iter().enumerate() {
        let col = ex.index_get(&data.columns, &Value::from(i as i64))?;
        let mut td = ex.get_member(&col, "ValueType")?;
        if let Some(d) = bsl_stdlib::type_description_of(&td)
            && d.types() == [TypeId::of_catalog(columns::idx("QueryResult")?)]
        {
            td = bsl_stdlib::new_type_description(bsl_stdlib::TypeDescription::from_type_array(
                &[TypeId::of_catalog(columns::idx("ValueTable")?)],
                None,
                None,
                None,
                None,
                ex.runtime(),
            ));
        }
        if data.type_code_columns.get(i) == Some(&true) {
            let d = bsl_stdlib::type_description_of(&td)
                .ok_or_else(|| errors::internal("query column type description"))?;
            td = bsl_stdlib::new_type_description(bsl_stdlib::TypeDescription::from_type_array(
                d.types(),
                Some(d.number()),
                Some(d.string()),
                Some(d.date()),
                Some(d.binary()),
                ex.runtime(),
            ));
        }
        let name = Value::from(name.as_str());
        let width = ex.get_member(&col, "Width")?;
        let mut args = [name.clone(), td, name, width].map(Arg::Val);
        ex.call_method(&cols, "Add", &mut args, true)?;
    }
    Ok(())
}
fn fill(ex: &mut Execution, data: &ResultData, row: &Value, source: RowRef) -> CallResult<()> {
    for i in 0..data.names.len() {
        let value = data.cell(source, i)?;
        let value = if crate::result_obj::is_result(&value) {
            ex.call_method(&value, "Unload", &mut [], true)?
        } else {
            value
        };
        let value = if data.type_code_columns.get(i) == Some(&true)
            && bsl_stdlib::values::binary_data_bytes(&value).is_some()
        {
            Value::Undefined
        } else {
            value
        };
        ex.index_set(row, &Value::from(i as i64), value)?;
    }
    Ok(())
}
