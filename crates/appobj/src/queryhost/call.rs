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
use query_exec::{DataSource, ExecEnv, Row, RowIter, StoreSource, TempTables};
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
}
impl QueryCallState {
    pub(crate) fn new(app: Weak<Application>, txn: Rc<CallTxn>) -> Rc<Self> {
        Rc::new(Self {
            app,
            active: Cell::new(true),
            cancel: Arc::new(AtomicBool::new(false)),
            txn,
        })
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
        let host = CallQueryHost {
            provider: self,
            call,
            session: SessionView {
                user,
                privileged: ex.effective_flags().privileged,
                app: self.app.clone(),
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
            txn: txn.as_deref(),
            own: OnceCell::new(),
            touched: Cell::new(false),
            day: crate::aggregates::stats::session_day(ex),
            pending: RefCell::new(None),
        };
        f(ex, &host);
    }
}

struct SessionView {
    user: Option<SessionUser>,
    privileged: bool,
    app: Arc<Application>,
}
impl SessionView {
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
        if !read.is_applicable(obj.kind) {
            return Err(rights_later("P6-ReadNotApplicable"));
        }
        let mut own_fields: Vec<(brace::Guid, Option<brace::Guid>)> = Vec::new();
        let mut stack: Vec<(&md_model::Child, Option<brace::Guid>)> =
            obj.children.iter().map(|c| (c, None)).collect();
        while let Some((c, section)) = stack.pop() {
            let section =
                section.or_else(|| (c.tag == md_model::ChildTag::TabularSection).then_some(c.id));
            own_fields.push((c.id, section));
            stack.extend(c.children.iter().map(|k| (k, section)));
        }
        let reads_field = |id: &brace::Guid| {
            let section = own_fields
                .iter()
                .find(|(f, _)| f == id)
                .and_then(|(_, s)| *s);
            fields.all
                || fields.fields.contains(id)
                || matches!(table.part, query_ir::TablePart::Tabular(ts) if Some(ts) == section || ts == *id)
                || section.is_some_and(|s| {
                    s == *id
                        && own_fields
                            .iter()
                            .any(|(f, fs)| *fs == Some(s) && fields.fields.contains(f))
                })
        };
        for role in user.roles.iter().filter_map(|id| config.object(*id)) {
            let Some(rights) = role.rights() else {
                continue;
            };
            let object = md_model::parts::RightTarget::Object(table.object);
            if rights
                .restrictions(&object, read)
                .iter()
                .any(|r| !r.condition.trim().is_empty() || !r.fields.is_empty())
            {
                return Err(rights_later("P6-RecordLevelRestriction"));
            }
            let field_right = rights.objects.iter().any(|o| {
                let named = match &o.target {
                    md_model::parts::RightTarget::Child { id, field: true } => {
                        own_fields.iter().any(|(f, _)| f == id) && reads_field(id)
                    }
                    md_model::parts::RightTarget::StandardAttribute { owner, .. } => {
                        *owner == table.object
                    }
                    _ => false,
                };
                named && o.rights.iter().any(|rv| rv.right == read)
            });
            let fields_by_default = rights.set_for_attributes_by_default
                || !rights.value(&object, read)
                || !own_fields.iter().any(|(f, _)| reads_field(f));
            if field_right || !fields_by_default {
                return Err(rights_later("P6-FieldRights"));
            }
        }
        if self.app.has_right(
            user,
            crate::RightTarget::Object(table.object),
            crate::Right(read),
        ) {
            Ok(Access::Unrestricted)
        } else {
            Ok(Access::Deny)
        }
    }
}
impl SessionValues for SessionView {
    fn session_param(&self, _: &str) -> Result<QValue, HostError> {
        Err(HostError::new("Q7e-BindDemandResume / P0 + P6"))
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
    txn: Option<&'a CallTxn>,
    own: OnceCell<Option<Ref<'a, Box<dyn WriteTxn>>>>,
    touched: Cell<bool>,
    day: Option<ibschema::DateTime>,
    pending: RefCell<Option<bsl_vm::Exception>>,
}
fn later(what: &'static str, stage: &'static str) -> ExecError {
    ExecError::Later { what, stage }
}
impl<'a> CallQueryHost<'a> {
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
    fn admit_batch(
        &self,
        batch: &query_syntax::ast::Batch,
        temp: &TempTables,
    ) -> Result<(), ExecError> {
        self.ready()?;
        crate::aggregates::stats::admit(&self.provider.app, self.txn, self.day, batch)?;
        let _ = temp;
        self.own_writer();
        Ok(())
    }
    fn schema(&self) -> &query_ir::schema::SchemaOwner {
        &self.provider.ctx.schema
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
            return Box::new(StoreSource::new(txn, self.map()));
        }
        match self
            .snapshot
            .get_or_init(|| self.provider.app.store().read())
        {
            Ok(txn) => Box::new(StoreSource::new(&**txn, self.map())),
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
    fn presentation(&self, ex: &mut Execution, p: &PresentationInput) -> Result<QStr, HostError> {
        if let Some(s) = super::presentation::text(&self.provider.app, ex, p) {
            return Ok(s);
        }
        match super::presentation::with_handler(&self.provider.app, ex, p) {
            Some(Ok(s)) => Ok(s),
            Some(Err(e)) => {
                let x = match e {
                    bsl_vm::CallError::Exc(x) => x,
                    bsl_vm::CallError::Host(h) => ex.error(h),
                };
                *self.pending.borrow_mut() = Some(x);
                let mut error =
                    HostError::new("ПРЕДСТАВЛЕНИЕ: исключение обработчика представления");
                error.payload = Some(Arc::new(query::PresentationException));
                Err(error)
            }
            None => Err(HostError::new("Q7e-PresentationSnapshot / Q7c + P6")),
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
