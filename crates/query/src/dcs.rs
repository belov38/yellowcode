use crate::dcs_lineage::{Lineage, SourceField};
use crate::query_obj::Query;
use crate::{QueryHost, errors};
use bsl_vm::{CallResult, Execution, Value};
use query_exec::BatchError;
use query_ir::NoTempTables;
use query_syntax::ParseMode;

pub struct DcsQueryShape {
    pub columns: Vec<(String, Value)>,
    pub params: Vec<(String, Value)>,
    pub off: Vec<bool>,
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
    let answer = query_exec::batch::answering(&batch.stmts);
    if let Some(main) = stmts.get(answer) {
        for c in &main.columns {
            let ty = c.ty.clone().without_null();
            columns.push((c.name.clone(), crate::columns::description(ex, host, &ty)?));
        }
    }
    let off = columns_off(ex, host, &stmts, answer, columns.len());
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
        off,
    })
}

fn columns_off(
    ex: &mut Execution,
    host: &dyn QueryHost,
    stmts: &[std::sync::Arc<query_ir::sema::CompiledStmt>],
    answer: usize,
    n: usize,
) -> Vec<bool> {
    use query_ir::sema::TempOut;
    use query_ir::tir::StmtKind;
    let mut lineage = Lineage::default();
    let mut last = Vec::new();
    for (i, st) in stmts.iter().enumerate() {
        let StmtKind::Query(q) = &st.typed.kind else {
            continue;
        };
        if let Some(TempOut::Put(t)) = &st.temp_out {
            lineage.put(&t.name, q);
        }
        if i == answer && st.temp_out.is_none() {
            last = lineage.query(q);
        }
    }
    let mut all: Vec<SourceField> = Vec::new();
    for c in &last {
        for s in c {
            if !all.contains(s) {
                all.push(s.clone());
            }
        }
    }
    if all.is_empty() {
        return vec![false; n];
    }
    let flags = host.source_fields_off(ex, &all);
    let mut out: Vec<bool> = last
        .iter()
        .map(|c| {
            !c.is_empty()
                && c.iter().all(|s| {
                    all.iter()
                        .position(|a| a == s)
                        .and_then(|i| flags.get(i).copied())
                        .unwrap_or(false)
                })
        })
        .collect();
    out.resize(n, false);
    out
}
