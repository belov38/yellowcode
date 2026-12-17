use crate::query_obj::Query;
use crate::{QueryHost, errors};
use bsl_vm::{CallResult, Execution, Value};
use query_exec::BatchError;
use query_ir::NoTempTables;
use query_syntax::ParseMode;

pub struct DcsQueryShape {
    pub columns: Vec<(String, Value)>,
    pub params: Vec<(String, Value)>,
}

pub fn dcs_query_shape(
    ex: &mut Execution,
    query: &Value,
    text: &str,
) -> Option<CallResult<DcsQueryShape>> {
    let q = query.as_object()?.as_any().downcast_ref::<Query>()?;
    let provider = q.provider();
    Some(crate::manager::with_host(ex, &*provider, |ex, host| {
        shape(ex, host, text)
    }))
}

fn shape(ex: &mut Execution, host: &dyn QueryHost, text: &str) -> CallResult<DcsQueryShape> {
    let schema = host.schema();
    let compile = |ex: &Execution, e| errors::batch_error(ex, text, BatchError::Compile(e));
    let batch =
        query_ir::compile_batch(text, ParseMode::Dcs, schema).map_err(|e| compile(ex, e))?;
    let stmts = query_ir::analyze_batch_static(&batch, text, schema, &NoTempTables)
        .map_err(|e| compile(ex, e))?;
    let params = query_ir::find_parameters(&batch, text, schema, &NoTempTables)
        .map_err(|e| compile(ex, e))?;
    let mut columns = Vec::new();
    if let Some(last) = stmts.last() {
        for c in &last.columns {
            let ty = c.ty.clone().without_null();
            columns.push((c.name.clone(), crate::columns::description(ex, host, &ty)?));
        }
    }
    let mut out = Vec::new();
    for p in &params {
        out.push((
            p.name.clone(),
            crate::columns::description(ex, host, &p.ty)?,
        ));
    }
    Ok(DcsQueryShape {
        columns,
        params: out,
    })
}
