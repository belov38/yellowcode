use crate::source::{DataSource, ExecEnv};
use ibschema::storage::{StorageMap, TableId};
use query_ir::host::{AccessPolicy, HostError, PresentationInput, SessionValues, TxnId};
use query_ir::{BindHost, QStr, StorageBinding};
use query_syntax::Lang;
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug, PartialEq)]
pub enum MissingPresentation {
    Text(QStr),
    Null,
    NullBesideReference { is_null: bool },
}

pub trait ExecHost: BindHost {
    fn admit_batch(
        &self,
        _: &query_syntax::ast::Batch,
        _: &crate::TempTables,
    ) -> Result<(), query_ir::ExecError> {
        Ok(())
    }
    fn schema(&self) -> &query_ir::schema::SchemaOwner;
    fn storage(&self) -> &StorageBinding;
    fn map(&self) -> &StorageMap;
    fn access(&self) -> &dyn AccessPolicy;
    fn session(&self) -> &dyn SessionValues;
    fn read_source(&self) -> Box<dyn DataSource + '_>;
    fn txn(&self) -> Option<TxnId>;
    fn txn_rolled_back(&self, t: TxnId) -> bool;
    fn check_txn(&self) -> Result<(), HostError>;
    fn runtime_failed(&self);
    fn failed_with(&self, _: &query_ir::ExecError) {}
    fn presentation(&self, p: &PresentationInput) -> Result<QStr, HostError>;
    fn presentation_of_missing(
        &self,
        _: &PresentationInput,
    ) -> Option<Result<MissingPresentation, HostError>> {
        None
    }
    fn lock_for_update(&self, tables: &[TableId]) -> Result<(), HostError>;
    fn lock_for_read(&self, tables: &[TableId]) -> Result<(), HostError>;
    fn lang(&self) -> Lang;
    fn cancelled(&self) -> &AtomicBool;
    fn env(&self) -> ExecEnv<'_>;
    #[doc(hidden)]
    fn plan_options(&self) -> crate::plan::PlanOptions {
        crate::plan::PlanOptions::default()
    }
}
