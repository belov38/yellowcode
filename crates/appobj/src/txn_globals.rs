use crate::Application;
use crate::meta::{arg_value, type_mismatch};
use crate::txn::CallTxn;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use std::rc::Rc;
use std::sync::Arc;

fn outside_call() -> HostError {
    let t = "internal: the transaction functions outside of a call";
    HostError::text(t, t)
}

fn txn_of(ex: &mut Execution) -> Result<Rc<CallTxn>, HostError> {
    CallTxn::of_call(ex).ok_or_else(outside_call)
}

fn begin(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let control = match arg_value(ex, args, 0)? {
        Value::Undefined => None,
        mode => Some(crate::data_lock::control_of(&mode).ok_or_else(|| type_mismatch(1))?),
    };
    txn_of(ex)?.begin_explicit(control);
    Ok(Value::Undefined)
}

fn of_the_script(ex: &mut Execution, txn: &CallTxn) -> CallResult<()> {
    if txn.of_platform() {
        return Err(crate::txn::TxnError::NotActive.call_error(ex));
    }
    Ok(())
}

pub fn written_by_platform(ex: &mut Execution, on: bool) -> bool {
    CallTxn::of_call(ex).is_some_and(|txn| txn.set_platform(on))
}

pub fn begin_level(ex: &mut Execution, by_client: bool) -> bool {
    let txn = CallTxn::of_call(ex);
    if let Some(txn) = &txn {
        txn.begin_form(by_client);
    }
    txn.is_some()
}

pub fn commit_level(ex: &mut Execution) -> CallResult<()> {
    let txn = txn_of(ex)?;
    let app = crate::session::application(ex).ok_or_else(outside_call)?;
    crate::fo_version::commit(ex, &app, &txn).map(drop)
}

pub fn roll_back_level(ex: &mut Execution) {
    if let (Some(txn), Some(app)) = (CallTxn::of_call(ex), crate::session::application(ex)) {
        let _ = txn.rollback_by_script(&*app);
    }
}

fn commit(app: &Application, ex: &mut Execution) -> CallResult<Value> {
    let txn = txn_of(ex)?;
    of_the_script(ex, &txn)?;
    crate::fo_version::commit(ex, app, &txn)?;
    Ok(Value::Undefined)
}

fn rollback(app: &Application, ex: &mut Execution) -> CallResult<Value> {
    let txn = txn_of(ex)?;
    of_the_script(ex, &txn)?;
    if txn.depth() > 1 {
        txn.note_failure(
            ex,
            &HostError::text("ОтменитьТранзакцию()", "RollbackTransaction()").into(),
        );
    }
    txn.rollback_by_script(app).map_err(|e| e.call_error(ex))?;
    Ok(Value::Undefined)
}

pub fn transaction_depth(ex: &mut Execution) -> u32 {
    CallTxn::of_call(ex).map_or(0, |txn| txn.depth())
}

pub fn end_form_level(ex: &mut Execution, depth: u32) {
    if transaction_depth(ex) > depth {
        roll_back_level(ex);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeftOpen {
    Nothing,
    Empty,
    Data,
}

pub fn end_left_open(ex: &mut Execution, depth: u32) -> LeftOpen {
    let (Some(txn), Some(app)) = (CallTxn::of_call(ex), crate::session::application(ex)) else {
        return LeftOpen::Nothing;
    };
    if txn.depth() <= depth {
        return LeftOpen::Nothing;
    }
    let data = txn.has_writer();
    while txn.depth() > depth && txn.rollback(&*app).is_ok() {}
    if data {
        LeftOpen::Data
    } else {
        LeftOpen::Empty
    }
}

pub fn take_undone(ex: &mut Execution) -> Option<String> {
    CallTxn::of_call(ex).and_then(|txn| txn.take_undone())
}

pub fn transaction_failed(ex: &mut Execution) -> Option<String> {
    CallTxn::of_call(ex).and_then(|txn| txn.failure())
}

fn active(ex: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    Ok(Value::Bool(
        CallTxn::of_call(ex).is_some_and(|txn| txn.active()),
    ))
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    reg.global_fn("НачатьТранзакцию", "BeginTransaction", Arc::new(begin));
    let on_commit = app.clone();
    reg.global_fn(
        "ЗафиксироватьТранзакцию",
        "CommitTransaction",
        Arc::new(move |ex, _| commit(&on_commit, ex)),
    );
    let on_rollback = app.clone();
    reg.global_fn(
        "ОтменитьТранзакцию",
        "RollbackTransaction",
        Arc::new(move |ex, _| rollback(&on_rollback, ex)),
    );
    reg.global_fn("ТранзакцияАктивна", "TransactionActive", Arc::new(active));
}
