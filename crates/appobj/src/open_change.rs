use crate::txn::CallTxn;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

pub(crate) struct OpenChange<T> {
    kept: T,
    open: Mutex<HashMap<usize, T>>,
}

fn key(txn: &Rc<CallTxn>) -> usize {
    Rc::as_ptr(txn) as usize
}

impl<T: Clone + Send + 'static> OpenChange<T> {
    pub(crate) fn new(kept: T) -> Arc<OpenChange<T>> {
        Arc::new(OpenChange {
            kept,
            open: Mutex::default(),
        })
    }

    fn changes(&self) -> MutexGuard<'_, HashMap<usize, T>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn seen_by(&self, txn: Option<&Rc<CallTxn>>) -> T {
        txn.and_then(|t| self.changes().get(&key(t)).cloned())
            .unwrap_or_else(|| self.kept.clone())
    }
}

pub(crate) fn change<T: Clone + Send + 'static>(
    value: &Arc<OpenChange<T>>,
    txn: &Rc<CallTxn>,
    to: T,
) -> bool {
    let of = key(txn);
    if !value.changes().contains_key(&of) {
        let back = value.clone();
        let undo = move || {
            back.changes().remove(&of);
        };
        if !txn.on_rollback(undo) {
            return false;
        }
    }
    value.changes().insert(of, to);
    true
}
