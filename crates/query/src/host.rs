use bsl_vm::{Execution, HostError as VmHostError, Value};
use ibschema::storage::{StorageMap, TableId};
use query_exec::{DataSource, ExecEnv, MissingPresentation};
use query_ir::host::{AccessPolicy, HostError, PresentationInput, SessionValues, TxnId};
use query_ir::{BindHost, QStr, QValue, StorageBinding};
use query_syntax::Lang;
use std::sync::{Arc, atomic::AtomicBool};

pub trait QueryHost: BindHost {
    fn prepare_execution(&self, _: &mut Execution) -> Result<(), query_ir::ExecError> {
        Ok(())
    }
    fn prepare_text(&self, _: &mut Execution, _text: &str) -> Result<(), query_ir::ExecError> {
        Ok(())
    }
    fn admit_batch(
        &self,
        _: &query_syntax::ast::Batch,
        _: &query_exec::TempTables,
    ) -> Result<(), query_ir::ExecError> {
        Ok(())
    }
    fn schema(&self) -> &query_ir::schema::SchemaOwner;
    fn several_defined_types(&self) -> std::sync::Arc<std::collections::HashSet<[u8; 16]>> {
        std::sync::Arc::default()
    }
    fn storage(&self) -> &StorageBinding;
    fn map(&self) -> &StorageMap;
    fn access(&self) -> &dyn AccessPolicy;
    fn session(&self) -> &dyn SessionValues;
    fn read_source(&self) -> Box<dyn DataSource + '_>;
    fn txn(&self) -> Option<TxnId>;
    fn txn_rolled_back(&self, t: TxnId) -> bool;
    fn check_txn(&self) -> Result<(), HostError>;
    fn runtime_failed(&self);
    fn failed_with(&self, _: &mut Execution, _: &str) {}
    fn presentation(&self, ex: &mut Execution, p: &PresentationInput) -> Result<QStr, HostError>;
    fn presentation_of_missing(
        &self,
        _: &mut Execution,
        _: &PresentationInput,
    ) -> Option<Result<MissingPresentation, HostError>> {
        None
    }
    fn lock_for_update(&self, tables: &[TableId]) -> Result<(), HostError>;
    fn lock_for_read(&self, tables: &[TableId]) -> Result<(), HostError>;
    fn lang(&self) -> Lang;
    fn cancelled(&self) -> &AtomicBool;
    fn env(&self) -> ExecEnv<'_>;
    fn to_value(&self, ex: &mut Execution, v: &QValue) -> Result<Value, VmHostError>;
    #[allow(clippy::wrong_self_convention)]
    fn from_value(&self, ex: &mut Execution, v: &Value) -> Result<Option<QValue>, VmHostError>;
    fn lines_table(&self, _: &mut Execution, _: &Value) -> bsl_vm::CallResult<Option<Value>> {
        Ok(None)
    }
    fn take_exception(&self) -> Option<bsl_vm::Exception> {
        None
    }
    fn source_fields_off(&self, _: &mut Execution, fields: &[crate::SourceField]) -> Vec<bool> {
        vec![false; fields.len()]
    }
    fn source_fields_closed(&self, _: &mut Execution, fields: &[crate::SourceField]) -> Vec<bool> {
        vec![false; fields.len()]
    }
    fn ask_view(&self) {}
}

pub struct PresentationException;

pub trait QueryHostProvider: Send + Sync {
    fn with_host(&self, ex: &mut Execution, f: &mut dyn FnMut(&mut Execution, &dyn QueryHost));
}

use query_exec::ExecHost;
use query_ir::{PredefinedName, QTableId};
use std::cell::RefCell;

pub(crate) struct PresentationBorrowConflict;

pub struct VmExecHost<'a> {
    ex: RefCell<&'a mut Execution>,
    host: &'a dyn QueryHost,
}
impl<'a> VmExecHost<'a> {
    pub fn new(ex: &'a mut Execution, host: &'a dyn QueryHost) -> Self {
        Self {
            ex: RefCell::new(ex),
            host,
        }
    }
}
impl BindHost for VmExecHost<'_> {
    fn predefined_ref(&self, p: &PredefinedName) -> Result<QValue, HostError> {
        self.host.predefined_ref(p)
    }
    fn touch_table(&self, t: TableId) -> Result<(), HostError> {
        self.host.touch_table(t)
    }
    fn predefined_names(&self, t: QTableId) -> Result<Vec<([u8; 16], String)>, HostError> {
        self.host.predefined_names(t)
    }
    fn week_start(&self) -> Result<u32, HostError> {
        self.host.week_start()
    }
}
impl ExecHost for VmExecHost<'_> {
    fn admit_batch(
        &self,
        batch: &query_syntax::ast::Batch,
        temp: &query_exec::TempTables,
    ) -> Result<(), query_ir::ExecError> {
        self.host.admit_batch(batch, temp)
    }
    fn schema(&self) -> &query_ir::schema::SchemaOwner {
        self.host.schema()
    }
    fn storage(&self) -> &StorageBinding {
        self.host.storage()
    }
    fn map(&self) -> &StorageMap {
        self.host.map()
    }
    fn access(&self) -> &dyn AccessPolicy {
        self.host.access()
    }
    fn session(&self) -> &dyn SessionValues {
        self.host.session()
    }
    fn read_source(&self) -> Box<dyn DataSource + '_> {
        self.host.read_source()
    }
    fn txn(&self) -> Option<TxnId> {
        self.host.txn()
    }
    fn txn_rolled_back(&self, t: TxnId) -> bool {
        self.host.txn_rolled_back(t)
    }
    fn check_txn(&self) -> Result<(), HostError> {
        self.host.check_txn()
    }
    fn runtime_failed(&self) {
        self.host.runtime_failed();
    }
    fn failed_with(&self, e: &query_ir::ExecError) {
        if let Ok(mut ex) = self.ex.try_borrow_mut() {
            self.host.failed_with(&mut ex, &e.to_string());
        }
    }
    fn presentation(&self, p: &PresentationInput) -> Result<QStr, HostError> {
        let mut ex = self.ex.try_borrow_mut().map_err(|_| {
            let mut error = HostError::new("internal: reentrant query presentation");
            error.payload = Some(Arc::new(PresentationBorrowConflict));
            error
        })?;
        self.host.presentation(&mut ex, p)
    }
    fn presentation_of_missing(
        &self,
        p: &PresentationInput,
    ) -> Option<Result<MissingPresentation, HostError>> {
        let mut ex = match self.ex.try_borrow_mut() {
            Ok(ex) => ex,
            Err(_) => {
                let mut error = HostError::new("internal: reentrant query presentation");
                error.payload = Some(Arc::new(PresentationBorrowConflict));
                return Some(Err(error));
            }
        };
        self.host.presentation_of_missing(&mut ex, p)
    }
    fn lock_for_update(&self, t: &[TableId]) -> Result<(), HostError> {
        self.host.lock_for_update(t)
    }
    fn lock_for_read(&self, t: &[TableId]) -> Result<(), HostError> {
        self.host.lock_for_read(t)
    }
    fn lang(&self) -> Lang {
        self.host.lang()
    }
    fn cancelled(&self) -> &AtomicBool {
        self.host.cancelled()
    }
    fn env(&self) -> ExecEnv<'_> {
        self.host.env()
    }
}
