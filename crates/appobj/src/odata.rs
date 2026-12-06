use crate::Application;
use crate::read::{read_view, store_call_error};
use crate::session::call_ctx;
use crate::session_info::outside_call;
use crate::txn::CallTxn;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use std::sync::Arc;

const TABLE: &str = ibschema::names::purpose::ODATA_SETTINGS;

fn refused(what: &str) -> HostError {
    HostError::not_implemented("ПолучитьСоставСтандартногоИнтерфейсаOData", what)
}

fn standard_odata_content(
    app: &Application,
    ex: &mut Execution,
    args: &mut [Arg],
) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").raw().into());
    }
    if call_ctx(ex).is_none() {
        return Err(outside_call().into());
    }
    let Some(id) = app.store().storage().table_by_name(TABLE) else {
        return Err(refused("база без таблицы состава").into());
    };
    let call_txn = CallTxn::of_call(ex);
    let mut view = read_view(ex, call_txn.as_deref(), app)?;
    let saved = {
        let txn = view.txn();
        let mut rows = txn.scan(id).map_err(|e| store_call_error(ex, e))?;
        ex.charge(1)?;
        rows.next().is_some()
    };
    if saved {
        return Err(refused("чтение сохранённого состава").into());
    }
    Ok(bsl_stdlib::new_array(Vec::new()))
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let app = app.clone();
    reg.global_fn(
        "ПолучитьСоставСтандартногоИнтерфейсаOData",
        "GetStandardODataInterfaceContent",
        Arc::new(move |ex, args| standard_odata_content(&app, ex, args)),
    );
}
