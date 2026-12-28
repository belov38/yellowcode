use crate::app::QueryCtx;
use crate::model::Uuid16;
use crate::queryhost::{CallBindHost, exec_error};
use crate::records::{Records, View};
use crate::write::user_refusal;
use crate::{Application, session::call_ctx};
use bsl_vm::{CallResult, Execution, HostError};
use ibschema::store::{ReadTxn, Row};
use memory_budget::{Category as MemoryCategory, Limits, MemoryBudget, RequestMemory};
use query_exec::{AccessCtx, ExecEnv, RowView, eval_access};
use query_ir::{AccessPredicate, QValue};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub(crate) struct RowRights {
    app: Arc<Application>,
    ctx: Arc<QueryCtx>,
    view: Arc<View>,
    conditions: Vec<Vec<Arc<AccessPredicate>>>,
    memory: u64,
}

impl RowRights {
    pub(crate) fn of(
        ex: &mut Execution,
        app: &Application,
        md: Uuid16,
        rights: &[&str],
    ) -> Result<Option<RowRights>, HostError> {
        Self::read(ex, app, md, rights, false)
    }

    fn read(
        ex: &mut Execution,
        app: &Application,
        md: Uuid16,
        rights: &[&str],
        again: bool,
    ) -> Result<Option<RowRights>, HostError> {
        if ex.effective_flags().privileged {
            return Ok(None);
        }
        let Some(user) = call_ctx(ex).map(|c| c.sess.user().clone()) else {
            return Ok(None);
        };
        if user.no_users {
            return Ok(None);
        }
        let before = View::of_call(ex, app);
        let mut conditions = Vec::new();
        for name in rights {
            let right = md_model::parts::Right::from_name(name)
                .ok_or_else(|| user_refusal(&format!("право {name} не найдено")))?;
            match crate::records::in_call(ex, app, &user, md, right)? {
                Records::Free => {}
                Records::Conditions(c) => conditions.push(c),
                other => {
                    let why = other.refusal().unwrap_or_default();
                    return Err(restricted(&why));
                }
            }
        }
        let (Some(before), Some(view)) = (before, View::of_call(ex, app)) else {
            return Err(restricted("вне вызова"));
        };
        if rights.len() > 1 && !Arc::ptr_eq(&before, &view) {
            return if again {
                Err(restricted("параметры сеанса меняются при чтении условий"))
            } else {
                Self::read(ex, app, md, rights, true)
            };
        }
        if conditions.is_empty() {
            return Ok(None);
        }
        let storage = app.store().storage();
        if app.options().area().is_none()
            && storage.tables().iter().any(|t| !t.separators.is_empty())
        {
            return Err(restricted("данные разделены, область данных не задана"));
        }
        let ctx = app.query_ctx_text().map_err(restricted)?;
        if conditions.iter().flatten().any(|p| p.is_full())
            && app
                .model()
                .by_uuid(md)
                .and_then(|id| app.model().storage_of(id))
                .is_none_or(|st| st.ref_number.is_none())
        {
            return Err(restricted("полная форма условия у таблицы без ссылки"));
        }
        let Some(app) = app.arc() else {
            return Err(restricted("вне вызова"));
        };
        let memory = app
            .options()
            .query_mem_limit
            .min(ex.options().memory_limit.unwrap_or(u64::MAX))
            .saturating_sub(ex.retained_workspace_bytes());
        Ok(Some(RowRights {
            app,
            ctx: ctx.clone(),
            view,
            conditions,
            memory,
        }))
    }

    pub(crate) fn passes(
        &self,
        txn: &dyn ReadTxn,
        table: ibschema::storage::TableId,
        row: &Row,
    ) -> Result<bool, HostError> {
        let host = CallBindHost::new(&self.app);
        let access = AccessCtx {
            schema: &self.ctx.schema,
            storage: &self.ctx.binding,
            map: &self.ctx.map,
            host: &host,
            sess: self,
        };
        let no_memory = || HostError::not_implemented("P6", "память проверки условия записи");
        let budget = MemoryBudget::try_new(Limits::new(self.memory)).map_err(|_| no_memory())?;
        let request = RequestMemory {
            budget: budget.clone(),
            row_limit: self.memory,
        };
        let paid = budget
            .try_reserve(MemoryCategory::Execution, 0)
            .map_err(|_| no_memory())?;
        let cancel = AtomicBool::new(false);
        let env = ExecEnv {
            collation: self.ctx.collation.as_ref(),
            native: None,
            cancel: &cancel,
            stop: None,
            mem_limit: self.memory,
            max_number_limbs: crate::select::MAX_LIMBS,
            memory: Some(&request),
            lease: Some(&paid),
            evictor: None,
        };
        let row = RowView::from_row(table, row);
        for of_right in &self.conditions {
            let mut passed = false;
            for p in of_right {
                if eval_access(p, &row, txn, &access, &env).map_err(|e| exec_error(&e))?
                    == Some(true)
                {
                    passed = true;
                    break;
                }
            }
            if !passed {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn admit<'r>(
        &self,
        txn: &dyn ReadTxn,
        table: ibschema::storage::TableId,
        rows: impl IntoIterator<Item = &'r Row>,
    ) -> Result<(), HostError> {
        for row in rows {
            if !self.passes(txn, table, row)? {
                return Err(crate::select::record_denied());
            }
        }
        Ok(())
    }
}

pub(crate) fn admit<'r>(
    rights: Option<&RowRights>,
    txn: &dyn ReadTxn,
    table: ibschema::storage::TableId,
    rows: impl IntoIterator<Item = &'r Row>,
) -> Result<(), HostError> {
    rights.map_or(Ok(()), |r| r.admit(txn, table, rows))
}

pub(crate) fn refuse_conditions(
    ex: &mut Execution,
    app: &Application,
    md: Uuid16,
    rights: &[&str],
    what: &str,
) -> CallResult<()> {
    match RowRights::of(ex, app, md, rights)? {
        None => Ok(()),
        Some(_) => Err(restricted(what).into()),
    }
}

fn restricted(why: &str) -> HostError {
    user_refusal(&format!("ограничение на уровне записей: {why}"))
}

impl query_ir::SessionValues for RowRights {
    fn session_param(&self, name: &str) -> Result<QValue, query_ir::HostError> {
        self.view
            .value(&self.app, name)
            .ok_or_else(|| query_ir::HostError::new(format!("P6: session parameter {name}")))
    }

    fn separators(&self) -> Result<Vec<query_ir::SeparatorFilter>, query_ir::HostError> {
        Ok(Vec::new())
    }

    fn user(&self) -> Option<&query_ir::UserRef> {
        None
    }
}
