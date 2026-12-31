use super::{CallBindHost, to_value};
use crate::app::QueryCtx;
use crate::session::CallContext;
use crate::txn::CallTxn;
use crate::types::Category;
use crate::{AppError, Application, SessionUser};
use bsl_vm::{Execution, Value};
use ibschema::storage::{IndexId, StorageMap, TableId};
use ibschema::store::{ReadTxn, StoreError, WriteTxn};
use query::{QueryHost, QueryHostProvider};
use query_exec::{DataSource, ExecEnv, MissingPresentation, Row, RowIter, StoreSource, TempTables};
use query_ir::host::{PresentationInput, TxnId};
use query_ir::{
    Access, AccessPolicy, BindHost, ExecError, FieldSet, HostError, PredefinedName, QStr, QTableId,
    QType, QValue, SessionValues, SourceTable, StorageBinding,
};
use std::cell::{Cell, OnceCell, Ref, RefCell};
use std::ops::Bound;
use std::rc::Rc;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

pub(crate) struct QueryCallState {
    app: Weak<Application>,
    active: Cell<bool>,
    cancel: Arc<AtomicBool>,
    txn: Rc<CallTxn>,
    balance_counters: Arc<query_exec::vt_cache::BalanceCounters>,
}
impl QueryCallState {
    pub(crate) fn new(app: Weak<Application>, txn: Rc<CallTxn>) -> Rc<Self> {
        Rc::new(Self {
            app,
            active: Cell::new(true),
            cancel: Arc::new(AtomicBool::new(false)),
            txn,
            balance_counters: Arc::default(),
        })
    }
    pub(crate) fn app(&self) -> Option<Arc<Application>> {
        self.app.upgrade()
    }

    pub(crate) fn end(&self) {
        self.active.set(false);
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub struct CallQueryProvider {
    app: Arc<Application>,
    ctx: Arc<QueryCtx>,
}
impl CallQueryProvider {
    pub fn new(app: Arc<Application>) -> crate::Result<Self> {
        let ctx = app
            .query_ctx_text()
            .map_err(|e| AppError::Unsupported(e.to_owned()))?
            .clone();
        Ok(Self { app, ctx })
    }
}
impl QueryHostProvider for CallQueryProvider {
    fn with_host(&self, ex: &mut Execution, f: &mut dyn FnMut(&mut Execution, &dyn QueryHost)) {
        let (call, user) = ex
            .host_data_ref()
            .and_then(|c| c.downcast_ref::<CallContext>())
            .map(|c| (Some(c.query.clone()), Some(c.sess.user().clone())))
            .unwrap_or((None, None));
        let cancel = call
            .as_ref()
            .map(|c| c.cancel.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(true)));
        let txn = call.as_ref().map(|c| c.txn.clone());
        let performers = if call.is_some() {
            performers(&self.app, ex)
        } else {
            Vec::new()
        };
        let privileged = ex.effective_flags().privileged;
        let records = match &user {
            Some(u) if !u.no_users && !privileged => crate::records::View::of_call(ex, &self.app),
            _ => None,
        };
        let host = CallQueryHost {
            provider: self,
            call,
            session: SessionView {
                user,
                privileged,
                app: self.app.clone(),
                records: std::sync::Mutex::new(records),
                performers: std::sync::Mutex::new(performers),
                view: std::sync::atomic::AtomicBool::new(false),
                prepared: std::sync::Mutex::default(),
            },
            cancel,
            mem_limit: ex
                .options()
                .memory_limit
                .unwrap_or(u64::MAX)
                .min(self.app.options().query_mem_limit),
            lang: match ex.lang() {
                bsl_vm::Lang::Ru => query_syntax::Lang::Ru,
                bsl_vm::Lang::En => query_syntax::Lang::En,
            },
            snapshot: OnceCell::new(),
            snapshot_epoch: Cell::new(None),
            txn: txn.as_deref(),
            own: OnceCell::new(),
            touched: Cell::new(false),
            day: crate::aggregates::stats::session_day(ex),
            pending: RefCell::new(None),
            querying_handlers: Cell::new(0),
        };
        f(ex, &host);
    }
}

struct SessionView {
    user: Option<SessionUser>,
    privileged: bool,
    app: Arc<Application>,
    records: std::sync::Mutex<Option<Arc<crate::records::View>>>,
    performers: std::sync::Mutex<Vec<(String, Option<QValue>)>>,
    view: std::sync::atomic::AtomicBool,
    prepared: std::sync::Mutex<Vec<crate::model::Uuid16>>,
}

fn performers(app: &Arc<Application>, ex: &mut Execution) -> Vec<(String, Option<QValue>)> {
    let names: Vec<String> = app
        .model()
        .config
        .of_kind(md_model::MdKind::Task)
        .filter_map(|t| match t.prop("CurrentPerformer") {
            Some(md_model::Value::Ref(r)) => {
                r.name.strip_prefix("SessionParameter.").map(str::to_owned)
            }
            _ => None,
        })
        .collect();
    let mut out: Vec<(String, Option<QValue>)> = Vec::new();
    for n in names {
        if out.iter().any(|(x, _)| x == &n) {
            continue;
        }
        let v = crate::session::session_param_if_set(app, ex, &n)
            .ok()
            .flatten()
            .as_ref()
            .and_then(performer_value);
        out.push((n, v));
    }
    out
}
fn performer_value(v: &Value) -> Option<QValue> {
    let obj = match v {
        Value::Bool(b) => return Some(QValue::Bool(*b)),
        Value::String(s) => return Some(QValue::String(QStr::from_str(&s.to_string_lossy()))),
        Value::Number(n) => return Some(QValue::Number(n.clone())),
        Value::Object(obj) => obj,
        _ => return None,
    };
    let r = obj
        .as_any()
        .downcast_ref::<crate::values::refs::RefObject>()?;
    Some(QValue::Ref {
        table: r.table_number()?,
        id: r.r.id.0,
    })
}
impl SessionView {
    fn records(
        &self,
        user: &SessionUser,
        table: &SourceTable,
        read: md_model::parts::Right,
    ) -> Result<Vec<Arc<query_ir::AccessPredicate>>, HostError> {
        use crate::records::Records;
        if !crate::records::any_condition(&self.app, user, table.object, read) {
            return Ok(Vec::new());
        }
        let view = self.records.lock().unwrap_or_else(|e| e.into_inner());
        let named = matches!(
            table.part,
            query_ir::TablePart::Main | query_ir::TablePart::Tabular(_)
        ) || self.app.model().by_uuid(table.object).is_some_and(|id| {
            use crate::model::ObjKind::{AccumulationRegister, InformationRegister, Task};
            let kind = self.app.model().obj(id).kind;
            matches!(kind, AccumulationRegister | InformationRegister)
                || kind == Task && matches!(table.part, query_ir::TablePart::Virtual(_))
        });
        let found = view
            .as_ref()
            .map(|v| v.records(&self.app, user, table.object, read, named));
        let why = match found {
            Some(Records::Free) => return Ok(Vec::new()),
            Some(Records::Conditions(conditions)) => return Ok(conditions),
            Some(Records::Restricted(why)) => why,
            Some(Records::Unset(_))
                if !(self.prepared.lock())
                    .unwrap_or_else(|e| e.into_inner())
                    .contains(&table.object)
                    && crate::records::given_plain(&self.app, user, table.object, read) =>
            {
                return Ok(Vec::new());
            }
            Some(Records::Unset(name)) => format!("параметр сеанса {name} не прочитан до запроса"),
            None => "вне вызова".into(),
        };
        Err(rights_later(&format!("P6-RecordLevelRestriction: {why}")))
    }

    fn admitted(&self) -> bool {
        self.user.is_some()
    }
}
fn rights_later(what: &str) -> HostError {
    HostError::new(format!("Не реализовано в реплике (Запрос.{what})"))
}
impl AccessPolicy for SessionView {
    fn read_policy(&self, table: &SourceTable, fields: &FieldSet) -> Result<Access, HostError> {
        let Some(user) = self.user.as_ref() else {
            return Err(HostError::new("Q7e-SessionSecurity / P6"));
        };
        if user.no_users || self.privileged {
            return Ok(Access::Unrestricted);
        }
        let Some(read) = md_model::parts::Right::from_name("Read") else {
            return Err(rights_later("P6-RightRead"));
        };
        let config = &self.app.model().config;
        let Some(obj) = config.object(table.object) else {
            return Err(rights_later("P6-UnknownObject"));
        };
        if obj.kind == md_model::MdKind::Enum {
            return Ok(Access::Unrestricted);
        }
        if obj.kind == md_model::MdKind::FilterCriterion {
            return Ok(Access::Unrestricted);
        }
        if !read.is_applicable(obj.kind) {
            return Err(rights_later("P6-ReadNotApplicable"));
        }
        let conditions = self.records(user, table, read)?;
        if obj.kind == md_model::MdKind::DocumentJournal
            && self.app.has_right(
                user,
                crate::RightTarget::Object(table.object),
                crate::Right(read),
            )
            && crate::journal::hides_documents(&self.app, user, table.object)
        {
            return Err(rights_later("P6-JournalDocumentRights"));
        }
        if self.app.has_right(
            user,
            crate::RightTarget::Object(table.object),
            crate::Right(read),
        ) {
            if self.view.load(std::sync::atomic::Ordering::Relaxed)
                && self.app.reads_closed(user, obj, table, fields)
            {
                return Err(rights_later(&format!(
                    "компоновка данных: поле без права «Просмотр» таблицы {}.{}",
                    obj.kind.as_str(),
                    obj.name
                )));
            }
            Ok(if conditions.is_empty() {
                Access::Unrestricted
            } else {
                Access::Restricted(conditions)
            })
        } else {
            Ok(Access::Deny)
        }
    }
}
impl SessionValues for SessionView {
    fn session_param(&self, name: &str) -> Result<QValue, HostError> {
        let folded = bsl_prim::fold_name(name);
        let set = self
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|view| view.value(&self.app, name));
        if let Some(v) = set {
            return Ok(v);
        }
        match self
            .performers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(n, _)| bsl_prim::fold_name(n) == folded)
        {
            Some((_, Some(v))) => Ok(v.clone()),
            Some((n, None)) => Err(HostError::new(format!(
                "Не реализовано в реплике (Запрос: параметр сеанса {n} текущего исполнителя задачи не установлен до \
                 запроса)"
            ))),
            None => Err(HostError::new("Q7e-BindDemandResume / P0 + P6")),
        }
    }
    fn separators(&self) -> Result<Vec<query_ir::SeparatorFilter>, HostError> {
        Ok(Vec::new())
    }
    fn user(&self) -> Option<&query_ir::UserRef> {
        None
    }
}
struct CallQueryHost<'a> {
    provider: &'a CallQueryProvider,
    call: Option<Rc<QueryCallState>>,
    session: SessionView,
    cancel: Arc<AtomicBool>,
    mem_limit: u64,
    lang: query_syntax::Lang,
    snapshot: OnceCell<Result<Box<dyn ReadTxn + Send>, StoreError>>,
    snapshot_epoch: Cell<Option<u64>>,
    txn: Option<&'a CallTxn>,
    own: OnceCell<Option<Ref<'a, Box<dyn WriteTxn>>>>,
    touched: Cell<bool>,
    day: Option<ibschema::DateTime>,
    pending: RefCell<Option<bsl_vm::Exception>>,
    querying_handlers: Cell<u32>,
}
fn later(what: &'static str, stage: &'static str) -> ExecError {
    ExecError::Later { what, stage }
}
impl<'a> CallQueryHost<'a> {
    fn vt_cache(&self) -> Option<query_exec::vt_cache::VtCacheView> {
        let counters = self.call.as_ref().map(|c| c.balance_counters.clone());
        let epoch = self.snapshot_epoch.get();
        let cache = match epoch {
            Some(_) if QueryHost::txn(self).is_none() => Some(self.provider.app.vt_cache().clone()),
            _ => None,
        };
        if cache.is_none() && counters.is_none() {
            return None;
        }
        Some(query_exec::vt_cache::VtCacheView::new(
            cache,
            epoch.unwrap_or(0),
            counters,
        ))
    }
    fn own_writer(&self) -> Option<&Ref<'a, Box<dyn WriteTxn>>> {
        let txn = self.txn?;
        self.own.get_or_init(|| txn.writer_ref()).as_ref()
    }
}
impl CallQueryHost<'_> {
    fn lock_tables(&self, tables: &[TableId], for_update: bool) -> Result<(), HostError> {
        let Some(txn) = self.txn else {
            return Ok(());
        };
        crate::data_lock::lock_tables(&self.provider.app, txn, tables, for_update).map_err(|_| {
            let lang = match self.lang {
                query_syntax::Lang::Ru => platform_catalog::messages::Lang::Ru,
                query_syntax::Lang::En => platform_catalog::messages::Lang::En,
            };
            HostError::new(crate::errors::render(
                crate::errors::keys::DB_LOCKING,
                &[],
                lang,
            ))
        })
    }

    fn ready(&self) -> Result<(), ExecError> {
        if !self.call.as_ref().is_some_and(|c| {
            c.active.get()
                && c.app
                    .upgrade()
                    .is_some_and(|a| Arc::ptr_eq(&a, &self.provider.app))
        }) {
            return Err(later("Q7e-CallContext", "P1"));
        }
        if !self.session.admitted() {
            return Err(later("Q7e-SessionSecurity", "P6"));
        }
        if self
            .provider
            .ctx
            .map
            .tables()
            .iter()
            .any(|t| !t.separators.is_empty())
            && self.provider.app.options().area().is_none()
        {
            return Err(later("Q7e-SessionSeparators", "P6 + Q7c"));
        }
        Ok(())
    }

    fn reference_type(&self, t: &QType) -> Option<bsl_vm::TypeId> {
        if let [query_ir::Other::SysEnum(idx)] = t.others.as_slice()
            && *t == QType::other(query_ir::Other::SysEnum(*idx))
        {
            return Some(bsl_vm::TypeId::of_catalog(*idx));
        }
        if *t == QType::other(query_ir::Other::PointInTime) {
            let i = platform_catalog::catalog()
                .types()
                .iter()
                .position(|ty| ty.id == "PointInTime")?;
            return Some(bsl_vm::TypeId::of_catalog(platform_catalog::TypeIdx(
                u16::try_from(i).ok()?,
            )));
        }
        if let [query_ir::Other::RoutePoint(atom)] = t.others.as_slice()
            && *t == QType::other(query_ir::Other::RoutePoint(*atom))
        {
            let app = &self.provider.app;
            let obj = app.model().by_uuid(self.schema().ref_info(*atom).object)?;
            return app.types()?.type_of(obj, Category::RoutePointRef);
        }
        let [atom] = t.refs.as_slice() else {
            return None;
        };
        if *t != QType::reference(*atom) {
            return None;
        }
        let app = &self.provider.app;
        let obj = app.model().by_uuid(self.schema().ref_info(*atom).object)?;
        app.types()?.type_of(obj, Category::Ref)
    }
}
impl CallQueryHost<'_> {
    fn prepare_records(&self, ex: &mut Execution, text: &str) -> Result<(), ExecError> {
        let Some(user) = self.session.user.as_ref() else {
            return Ok(());
        };
        if user.no_users || self.session.privileged {
            return Ok(());
        }
        let Some(read) = md_model::parts::Right::from_name("Read") else {
            return Ok(());
        };
        let app = &self.provider.app;
        for object in tables_named(app, text) {
            crate::records::in_call(ex, app, user, object, read).map_err(|_| {
                ExecError::Host(rights_later("P6-RecordLevelRestriction: вне вызова"))
            })?;
            (self.session.prepared.lock())
                .unwrap_or_else(|e| e.into_inner())
                .push(object);
        }
        let view = crate::records::View::of_call(ex, app);
        *self
            .session
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = view;
        Ok(())
    }
}

fn tables_named(app: &Application, text: &str) -> Vec<crate::model::Uuid16> {
    let mut words: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        for (i, part) in line.split('"').enumerate() {
            let code = if i % 2 == 0 { part } else { "" };
            let (code, comment) = match code.split_once("//") {
                Some((code, _)) => (code, true),
                None => (code, false),
            };
            let mut word = String::new();
            for c in code.chars().chain([' ']) {
                if c == '_' || c.is_alphanumeric() {
                    word.push(c);
                    continue;
                }
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                if c == '.' {
                    words.push(".".into());
                }
            }
            if comment {
                break;
            }
        }
    }
    for w in words.windows(3) {
        let [kind, dot, name] = w else { continue };
        if dot != "." {
            continue;
        }
        let found = crate::model::ObjKind::from_word(kind)
            .and_then(|kind| app.model().find(kind, name))
            .map(|id| app.model().obj(id).md);
        if let Some(md) = found
            && !out.contains(&md)
        {
            out.push(md);
        }
    }
    out
}

impl BindHost for CallQueryHost<'_> {
    fn week_start(&self) -> Result<u32, HostError> {
        CallBindHost::new(&self.provider.app).week_start()
    }
    fn predefined_ref(&self, p: &PredefinedName) -> Result<QValue, HostError> {
        CallBindHost::in_call(&self.provider.app, self.txn).predefined_ref(p)
    }
    fn predefined_names(&self, t: QTableId) -> Result<Vec<([u8; 16], String)>, HostError> {
        CallBindHost::new(&self.provider.app).predefined_names(t)
    }
    fn touch_table(&self, t: TableId) -> Result<(), HostError> {
        self.ready().map_err(|e| HostError::new(e.to_string()))?;
        CallBindHost::new(&self.provider.app).touch_table(t)?;
        self.touched.set(true);
        Ok(())
    }
}
impl QueryHost for CallQueryHost<'_> {
    fn prepare_execution(&self, _: &mut Execution) -> Result<(), ExecError> {
        self.ready()
    }
    fn prepare_text(&self, ex: &mut Execution, text: &str) -> Result<(), ExecError> {
        self.prepare_records(ex, text)?;
        let folded = bsl_prim::fold_name(text);
        if !folded.contains(&bsl_prim::fold_name("ЗадачиПоИсполнителю"))
            && !folded.contains(&bsl_prim::fold_name("TasksByExecutive"))
        {
            return Ok(());
        }
        let unset: Vec<String> = self
            .session
            .performers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, v)| v.is_none())
            .map(|(n, _)| n.clone())
            .collect();
        for name in unset {
            let v = crate::session::read_session_param(&self.provider.app, ex, &name)
                .ok()
                .flatten();
            let q = v.as_ref().and_then(performer_value);
            if let Some((_, slot)) = self
                .session
                .performers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter_mut()
                .find(|(n, _)| *n == name)
            {
                *slot = q;
            }
        }
        Ok(())
    }
    fn admit_batch(
        &self,
        batch: &query_syntax::ast::Batch,
        temp: &TempTables,
    ) -> Result<(), ExecError> {
        self.ready()?;
        crate::aggregates::stats::admit(&self.provider.app, self.txn, self.day, batch)?;
        let _ = temp;
        Ok(())
    }
    fn schema(&self) -> &query_ir::schema::SchemaOwner {
        &self.provider.ctx.schema
    }
    fn several_defined_types(&self) -> Arc<std::collections::HashSet<[u8; 16]>> {
        let made = || {
            let config = &self.provider.app.model().config;
            let ids = config.several_defined_types();
            Arc::new(ids.iter().map(|id| *id.as_bytes()).collect())
        };
        self.provider.ctx.several_defined.get_or_init(made).clone()
    }
    fn source_fields_off(&self, ex: &mut Execution, fields: &[query::SourceField]) -> Vec<bool> {
        let set = super::fo_fields::OffSet::new(&self.provider.app, ex);
        let schema = &self.provider.ctx.schema;
        fields.iter().map(|s| set.source_off(schema, s)).collect()
    }
    fn source_fields_closed(&self, ex: &mut Execution, fields: &[query::SourceField]) -> Vec<bool> {
        let app = &self.provider.app;
        if ex.effective_flags().privileged || !app.session_has_role_restrictions(ex) {
            return vec![false; fields.len()];
        }
        let schema = &self.provider.ctx.schema;
        let closed = crate::session::call_ctx(ex).and_then(|ctx| {
            let of = super::closed_fields::Closed::new(app, ctx.sess.user())?;
            Some(fields.iter().map(|s| of.source(schema, s)).collect())
        });
        closed.unwrap_or_else(|| vec![true; fields.len()])
    }
    fn ask_view(&self) {
        (self.session.view).store(true, std::sync::atomic::Ordering::Relaxed);
    }
    fn storage(&self) -> &StorageBinding {
        &self.provider.ctx.binding
    }
    fn map(&self) -> &StorageMap {
        &self.provider.ctx.map
    }
    fn access(&self) -> &dyn AccessPolicy {
        &self.session
    }
    fn session(&self) -> &dyn SessionValues {
        &self.session
    }
    fn read_source(&self) -> Box<dyn DataSource + '_> {
        if let Err(error) = self.ready() {
            return Box::new(FailedSource {
                map: self.map(),
                error,
            });
        }
        if !self.touched.get() {
            return Box::new(FailedSource {
                map: self.map(),
                error: later("Q7e-SnapshotBeforeTouch", "P4 native/ruling"),
            });
        }
        if let Some(own) = self.own_writer() {
            let txn: &dyn ReadTxn = &***own;
            return Box::new(StoreSource::new(txn, self.map()).with_vt_cache(self.vt_cache()));
        }
        match self.snapshot.get_or_init(|| {
            let app = &self.provider.app;
            let before = app.write_epoch();
            let txn = app.store().read();
            let after = app.write_epoch();
            self.snapshot_epoch
                .set((txn.is_ok() && before == after).then_some(before));
            txn
        }) {
            Ok(txn) => {
                Box::new(StoreSource::new(&**txn, self.map()).with_vt_cache(self.vt_cache()))
            }
            Err(e) => {
                let error = match e {
                    StoreError::Memory(m) => ExecError::Memory(*m),
                    StoreError::SnapshotTooOld => ExecError::Runtime(query_ir::RuntimeError {
                        chain: vec![query_syntax::QueryError::new(
                            query_syntax::MsgId::SELECT_ERROR_RUNTIMEERROR,
                            None,
                        )],
                    }),
                    _ => ExecError::Fatal(format!("query snapshot: {e}")),
                };
                Box::new(FailedSource {
                    map: self.map(),
                    error,
                })
            }
        }
    }
    fn txn(&self) -> Option<TxnId> {
        self.txn.and_then(CallTxn::id).map(TxnId)
    }
    fn txn_rolled_back(&self, t: TxnId) -> bool {
        self.txn.is_some_and(|txn| txn.was_rolled_back(t.0))
    }
    fn check_txn(&self) -> Result<(), HostError> {
        self.ready().map_err(|e| HostError::new(e.to_string()))?;
        if self.txn.is_some_and(CallTxn::poisoned) {
            let failure =
                query_syntax::QueryError::new(query_syntax::MsgId::SELECT_ERROR_RUNTIMEERROR, None);
            let lang = match self.lang {
                query_syntax::Lang::Ru => platform_catalog::messages::Lang::Ru,
                query_syntax::Lang::En => platform_catalog::messages::Lang::En,
            };
            let poisoned = HostError::new(crate::errors::render(
                crate::errors::keys::TRANSACTION_POISONED,
                &[],
                lang,
            ));
            return Err(HostError::new(
                failure.message(self.lang, query_syntax::ScriptVariant::Russian),
            )
            .with_cause(poisoned));
        }
        Ok(())
    }
    fn runtime_failed(&self) {
        if let Some(txn) = self.txn {
            txn.poison();
        }
    }
    fn failed_with(&self, ex: &mut Execution, text: &str) {
        if let Some(txn) = self.txn {
            let e = bsl_vm::HostError::text(text, text);
            txn.note_failure(ex, &e.into());
        }
    }
    fn presentation(&self, ex: &mut Execution, p: &PresentationInput) -> Result<QStr, HostError> {
        if let Some(s) = super::presentation::text(&self.provider.app, ex, p) {
            return Ok(s);
        }
        let runs = self
            .call
            .as_ref()
            .map(|c| c.balance_counters.computed.load(Ordering::Relaxed));
        let got = super::presentation::with_handler(&self.provider.app, ex, p);
        self.count_querying_handler(runs, p)?;
        match got {
            Some(Ok(s)) => Ok(s),
            Some(Err(e)) => Err(self.handler_failed(ex, e)),
            None => Err(HostError::new(PRESENTATION_REFUSAL)),
        }
    }
    fn presentation_of_missing(
        &self,
        ex: &mut Execution,
        p: &PresentationInput,
    ) -> Option<Result<MissingPresentation, HostError>> {
        let runs = self
            .call
            .as_ref()
            .map(|c| c.balance_counters.computed.load(Ordering::Relaxed));
        let got = super::presentation::missing(&self.provider.app, ex, p)?;
        if let Err(e) = self.count_querying_handler(runs, p) {
            return Some(Err(e));
        }
        match got {
            Ok(text) => text.map(Ok),
            Err(e) => Some(Err(self.handler_failed(ex, e))),
        }
    }
    fn take_exception(&self) -> Option<bsl_vm::Exception> {
        self.pending.borrow_mut().take()
    }
    fn lock_for_update(&self, tables: &[TableId]) -> Result<(), HostError> {
        self.lock_tables(tables, true)
    }
    fn lock_for_read(&self, tables: &[TableId]) -> Result<(), HostError> {
        self.lock_tables(tables, false)
    }
    fn lang(&self) -> query_syntax::Lang {
        self.lang
    }
    fn cancelled(&self) -> &AtomicBool {
        &self.cancel
    }
    fn env(&self) -> ExecEnv<'_> {
        ExecEnv {
            collation: &*self.provider.ctx.collation,
            native: None,
            cancel: &self.cancel,
            stop: None,
            mem_limit: self.mem_limit,
            max_number_limbs: 4096,
            memory: None,
            lease: None,
            evictor: None,
        }
    }
    fn to_value(&self, ex: &mut Execution, v: &QValue) -> Result<Value, bsl_vm::HostError> {
        if let QValue::Type(t) = v
            && let Some(ty) = self.reference_type(t)
        {
            return Ok(Value::Type(ty));
        }
        if let QValue::PointInTime(m) = v {
            return super::moment_value(&self.provider.app, ex, m);
        }
        to_value(&self.provider.app, v, None)
    }
    fn lines_table(&self, ex: &mut Execution, v: &Value) -> bsl_vm::CallResult<Option<Value>> {
        let Some(o) = v.as_object() else {
            return Ok(None);
        };
        let any = o.as_any();
        if let Some(set) = any.downcast_ref::<crate::regread::AccumSet>() {
            return set.lines_table(ex).map(Some);
        }
        if any.is::<crate::objtab::ObjTab>()
            || crate::readtab::is_section(v)
            || any.is::<crate::recordset::RecordSet>()
            || any.is::<crate::regread::acc::AccSet>()
        {
            return Ok(Some(ex.call_method(v, "Unload", &mut [], true)?));
        }
        Ok(None)
    }
    fn from_value(
        &self,
        ex: &mut Execution,
        v: &Value,
    ) -> Result<Option<QValue>, bsl_vm::HostError> {
        if let Some(q) = point_or_boundary(self, ex, v)? {
            return Ok(Some(q));
        }
        let Value::Object(obj) = v else {
            return Ok(None);
        };
        let Some(r) = obj
            .as_any()
            .downcast_ref::<crate::values::refs::RefObject>()
        else {
            return Ok(None);
        };
        if !r.belongs_to(&self.provider.app) {
            return Err(bsl_vm::HostError::not_implemented(
                "Запрос",
                "Q7e-ForeignReference",
            ));
        }
        let table = r
            .table_number()
            .ok_or_else(|| bsl_vm::HostError::not_implemented("Запрос", "Q7e-ReferenceTable"))?;
        Ok(Some(QValue::Ref {
            table,
            id: r.r.id.0,
        }))
    }
}

const PRESENTATION_REFUSAL: &str = "Q7e-PresentationSnapshot / Q7c + P6";

const QUERYING_HANDLERS_MAX: u32 = 100;

impl CallQueryHost<'_> {
    fn count_querying_handler(
        &self,
        runs: Option<u64>,
        p: &PresentationInput,
    ) -> Result<(), HostError> {
        let (Some(call), Some(runs)) = (&self.call, runs) else {
            return Ok(());
        };
        if call.balance_counters.computed.load(Ordering::Relaxed) == runs {
            return Ok(());
        }
        let n = self.querying_handlers.get() + 1;
        self.querying_handlers.set(n);
        if n <= QUERYING_HANDLERS_MAX {
            return Ok(());
        }
        let app = &self.provider.app;
        let name = match &p.reference {
            QValue::Ref { table, .. } => app.model().obj_of_ref_number(*table).map(|o| {
                let def = app.model().obj(o);
                format!(
                    "{}.{}",
                    def.kind.name(platform_catalog::messages::Lang::Ru),
                    def.name
                )
            }),
            _ => None,
        };
        Err(HostError::new(format!(
            "Не реализовано в реплике (ПРЕДСТАВЛЕНИЕ в запросе: обработчик представления {} читает остатки \
             регистра бухгалтерии больше чем для {QUERYING_HANDLERS_MAX} ссылок одного запроса)",
            name.unwrap_or_default()
        )))
    }
    fn handler_failed(&self, ex: &mut Execution, e: bsl_vm::CallError) -> HostError {
        let x = match e {
            bsl_vm::CallError::Exc(x) => x,
            bsl_vm::CallError::Host(h) => ex.error(h),
        };
        *self.pending.borrow_mut() = Some(x);
        let mut error = HostError::new("ПРЕДСТАВЛЕНИЕ: исключение обработчика представления");
        error.payload = Some(Arc::new(query::PresentationException));
        error
    }
}

fn copy_failed(_: bsl_vm::Exception) -> bsl_vm::HostError {
    bsl_vm::HostError::text(
        "internal: the copy of a parameter of the query failed",
        "internal: the copy of a parameter of the query failed",
    )
}

fn point_or_boundary(
    host: &CallQueryHost<'_>,
    ex: &mut Execution,
    v: &Value,
) -> Result<Option<QValue>, bsl_vm::HostError> {
    if let Some((point, kind)) = bsl_stdlib::api::boundary_parts(ex, v).map_err(copy_failed)? {
        let point = match point {
            Value::Date(d) => QValue::Date(d),
            other => match moment_of(host, ex, &other)? {
                Some(m) => m,
                None => return Ok(None),
            },
        };
        let include = matches!(kind, bsl_stdlib::api::BoundaryKind::Including);
        return Ok(Some(QValue::Boundary(Box::new(
            query_ir::value::Boundary { point, include },
        ))));
    }
    moment_of(host, ex, v)
}

fn moment_of(
    host: &CallQueryHost<'_>,
    ex: &mut Execution,
    v: &Value,
) -> Result<Option<QValue>, bsl_vm::HostError> {
    let Some((date, reference)) =
        bsl_stdlib::api::point_in_time_parts(ex, v).map_err(copy_failed)?
    else {
        return Ok(None);
    };
    let reference = match &reference {
        Value::Undefined => None,
        Value::Object(o) => {
            let Some(r) = o.as_any().downcast_ref::<crate::values::refs::RefObject>() else {
                return Ok(None);
            };
            if !r.belongs_to(&host.provider.app) {
                return Ok(None);
            }
            let Some(table) = r.table_number() else {
                return Ok(None);
            };
            Some((table, r.r.id.0))
        }
        _ => return Ok(None),
    };
    Ok(Some(QValue::PointInTime(Box::new(
        query_ir::value::Moment { date, reference },
    ))))
}

struct FailedSource<'a> {
    map: &'a StorageMap,
    error: ExecError,
}
impl FailedSource<'_> {
    fn error(&self) -> ExecError {
        self.error.clone()
    }
}
impl DataSource for FailedSource<'_> {
    fn map(&self) -> &StorageMap {
        self.map
    }
    fn scan(&self, _: TableId) -> Result<RowIter<'_>, ExecError> {
        Err(self.error())
    }
    fn range(
        &self,
        _: TableId,
        _: IndexId,
        _: Bound<&[QValue]>,
        _: Bound<&[QValue]>,
        _: bool,
    ) -> Result<RowIter<'_>, ExecError> {
        Err(self.error())
    }
    fn get_by_id(&self, _: TableId, _: &QValue) -> Result<Option<Row>, ExecError> {
        Err(self.error())
    }
    fn row_count_estimate(&self, _: TableId) -> u64 {
        0
    }
}
