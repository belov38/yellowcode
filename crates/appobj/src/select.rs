use crate::Application;
use crate::app::QueryCtx;
use crate::errors::{self, keys};
use crate::meta::{arg_value, member_name, type_mismatch};
use crate::model::{CodeType, NumberPeriodicity, ObjId, ObjKind, StdAttr, TypeAtom};
use crate::queryhost::{CallBindHost, exec_error, to_value};
use crate::read::{field_index, read_view, store_call_error, tabular_index};
use crate::read_budget as budget;
use crate::readtab::tabular_value;
use crate::session::call_ctx;
use crate::txn::CallTxn;
use crate::types::Category;
use crate::values::field::default_of;
use crate::values::refs::{RefValue, as_ref, empty_ref};
use bsl_prim::BslDate;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId, Value,
};
use ibschema::values::RefId;
use memory_budget::{Category as MemoryCategory, MemoryBudget, RequestMemory, Reservation};
use platform_catalog::messages::Lang;
use query_exec::{ExecEnv, ExecEnvOwned, RowStream, execute_store};
use query_ir::build::{BuildValue, Selection};
use query_ir::{BindCtx, FieldRole, ParamValue, ParamValues, QFieldId, QStr, QValue, StdRole};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const ATTR_BASE: u32 = 1 << 20;
const TAB_BASE: u32 = 1 << 21;
pub(crate) const MAX_LIMBS: u64 = 4096;

#[derive(Default)]
pub(crate) struct SelectSpec {
    pub parent: Option<Value>,
    pub owner: Option<Value>,
    pub filter: Option<(String, Value)>,
    pub order: Vec<(String, bool)>,
    pub hierarchical: bool,
    pub parent_no: usize,
    pub owner_no: usize,
    pub period: Option<(Value, Value)>,
    pub starts_with: Option<(String, String)>,
    pub exact: Option<(String, Value)>,
    pub top: Option<u64>,
    pub ref_order: bool,
    pub this_node: bool,
}

pub(crate) struct Params {
    items: Vec<(String, Value)>,
}

impl Params {
    pub fn collect(ex: &mut Execution, args: &[Arg], names: &[String]) -> CallResult<Params> {
        let mut items = Vec::with_capacity(names.len());
        for (i, n) in names.iter().enumerate() {
            items.push((n.clone(), arg_value(ex, args, i)?));
        }
        Ok(Params { items })
    }

    fn raw(&self, name: &str) -> Option<&Value> {
        self.items.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    fn opt(&self, name: &str) -> Option<&Value> {
        self.raw(name)
            .filter(|v| !matches!(v, Value::Undefined | Value::Null))
    }

    fn number(&self, name: &str) -> usize {
        self.items
            .iter()
            .position(|(n, _)| n == name)
            .map_or(0, |i| i + 1)
    }
}

fn internal(text: &str) -> HostError {
    HostError::text(&format!("internal: {text}"), &format!("internal: {text}"))
}

fn l5(key: &'static str, args: &[&str]) -> HostError {
    HostError::text(
        &errors::render(key, args, Lang::Ru),
        &errors::render(key, args, Lang::En),
    )
}

pub(crate) fn value_mismatch(n: usize) -> HostError {
    l5(keys::PARAMETER_VALUE_MISMATCH, &[&n.to_string()])
}

fn cant_order() -> HostError {
    l5(keys::CANT_ORDER_BY_THIS_FIELD, &[])
}

pub(crate) fn wrong_attribute() -> HostError {
    l5(keys::WRONG_ATTRIBUTE, &[])
}

struct NoValues;

impl ParamValues for NoValues {
    fn get(&self, _: &str) -> Option<ParamValue> {
        None
    }
}

fn value_to_q(app: &Application, v: &Value) -> Option<QValue> {
    Some(match v {
        Value::Bool(b) => QValue::Bool(*b),
        Value::Number(n) => QValue::Number(n.clone()),
        Value::String(s) => QValue::String(QStr::from_str(&s.to_string_lossy())),
        Value::Date(d) => QValue::Date(*d),
        Value::Object(_) => {
            if let Some(r) = as_ref(v) {
                let table = app.model().storage_of(r.obj)?.ref_number?;
                return Some(QValue::Ref { table, id: r.id.0 });
            }
            QValue::Uuid(bsl_stdlib::values::uuid_bytes(v)?)
        }
        _ => return None,
    })
}

fn admits(app: &Application, ts: &crate::model::TypeSet, q: &QValue) -> bool {
    if ts.atoms.is_empty() {
        return true;
    }
    ts.atoms.iter().any(|a| match (a, q) {
        (TypeAtom::Bool, QValue::Bool(_))
        | (TypeAtom::Number, QValue::Number(_))
        | (TypeAtom::String, QValue::String(_))
        | (TypeAtom::Date, QValue::Date(_))
        | (TypeAtom::Uuid, QValue::Uuid(_)) => true,
        (TypeAtom::Ref(o), QValue::Ref { table, .. }) => {
            app.model().obj_of_ref_number(*table) == Some(*o)
        }
        (TypeAtom::AnyRef(kind), QValue::Ref { table, .. }) => app
            .model()
            .obj_of_ref_number(*table)
            .is_some_and(|o| kind.is_none_or(|k| app.model().obj(o).kind == k)),
        _ => false,
    })
}

struct Prepared {
    ctx: Arc<QueryCtx>,
    stmt: query_ir::ir::StmtS,
    cols: Vec<Option<usize>>,
    ref_col: Option<usize>,
    parent_col: Option<usize>,
    version_col: Option<usize>,
    subtree: Option<RefId>,
    empty: bool,
    observed_empty: bool,
    observed_rest: bool,
}

fn std_field(qt: &query_ir::QTable, role: StdRole) -> Option<QFieldId> {
    qt.fields
        .iter()
        .position(|f| f.role == FieldRole::Std(role))
        .and_then(|i| u16::try_from(i).ok())
        .map(QFieldId)
}

fn ref_q(app: &Application, r: RefValue) -> Option<QValue> {
    let table = app.model().storage_of(r.obj)?.ref_number?;
    Some(QValue::Ref { table, id: r.id.0 })
}

fn prepare(app: &Application, obj: ObjId, spec: &SelectSpec) -> Result<Prepared, HostError> {
    app.predefined()
        .ensure(app, obj, &crate::predefined::AreaKey::default())?;
    let def = app.model().obj(obj);
    if spec.hierarchical && !def.behavior.hierarchical {
        return Err(l5(keys::NON_HIERARCHICAL, &[]));
    }
    let ctx = app.query_ctx()?.clone();
    let t = ctx
        .schema
        .object_table(def.md)
        .ok_or_else(|| internal("the object has no query table"))?;
    let qt = ctx.schema.table(t);
    let by_name = |name: &str| ctx.schema.find_field(t, name);
    let mut cols: Vec<QFieldId> = qt
        .star
        .iter()
        .copied()
        .filter(|f| {
            qt.fields.get(usize::from(f.0)).is_some_and(|x| {
                x.nested.is_none() && x.role != FieldRole::Std(StdRole::PredefinedDataName)
            })
        })
        .collect();
    let mut want = vec![
        std_field(qt, StdRole::Ref),
        std_field(qt, StdRole::Parent),
        std_field(qt, StdRole::Predefined),
        std_field(qt, StdRole::DataVersion),
    ];
    if def.behavior.predefined_count > 0 {
        want.push(std_field(qt, StdRole::PredefinedDataName));
    }
    for f in want.into_iter().flatten() {
        if !cols.contains(&f) {
            cols.push(f);
        }
    }
    let col_of = |f: Option<QFieldId>| f.and_then(|f| cols.iter().position(|c| *c == f));
    let ref_col = col_of(std_field(qt, StdRole::Ref));
    let parent_col = col_of(std_field(qt, StdRole::Parent));
    let version_col = col_of(std_field(qt, StdRole::DataVersion));
    let colmap: Vec<Option<usize>> = cols
        .iter()
        .map(|c| {
            def.fields
                .iter()
                .position(|fd| by_name(&fd.name) == Some(*c))
        })
        .collect();

    let mut sel = Selection::of(&ctx.schema, t).columns(&cols);
    let mut empty = false;
    let mut subtree = None;

    let numbers = (
        if spec.parent_no == 0 {
            1
        } else {
            spec.parent_no
        },
        if spec.owner_no == 0 { 2 } else { spec.owner_no },
    );
    for (value, role, number) in [
        (&spec.parent, StdRole::Parent, numbers.0),
        (&spec.owner, StdRole::Owner, numbers.1),
    ] {
        let Some(v) = value
            .as_ref()
            .filter(|v| !matches!(v, Value::Undefined | Value::Null))
        else {
            continue;
        };
        let Some(r) = as_ref(v) else {
            return Err(type_mismatch(number));
        };
        let Some(f) = std_field(qt, role) else {
            continue;
        };
        let right_object = if role == StdRole::Parent {
            r.obj == obj
        } else {
            def.behavior.owners.contains(&app.model().obj(r.obj).md)
        };
        if !right_object {
            return Err(type_mismatch(number));
        }
        if role == StdRole::Parent && spec.hierarchical {
            if !r.is_empty() {
                subtree = Some(r.id);
            }
            continue;
        }
        match ref_q(app, r) {
            Some(q) => sel = sel.eq(f, BuildValue::Value(q)),
            None => empty = true,
        }
    }

    let resolve_eq = |name: &str,
                      v: &Value,
                      number: usize,
                      strict: bool|
     -> Result<Option<(QFieldId, QValue)>, HostError> {
        let fd = field_index(def, name)
            .and_then(|i| def.fields.get(i))
            .ok_or_else(|| value_mismatch(number))?;
        let f = by_name(&fd.name).ok_or_else(|| value_mismatch(number))?;
        let q = value_to_q(app, v).filter(|q| admits(app, &fd.types, q));
        if q.is_none() && strict {
            let seen = seen_kind(app, v);
            let refused = |field: &str| {
                HostError::not_implemented(
                    &format!("{}Менеджер", def.kind.name(Lang::Ru)),
                    &format!("Выбрать: отбор по {field} {name} значением другого типа"),
                )
            };
            match fd.std {
                Some(StdAttr::Description)
                    if matches!(
                        seen,
                        Some(
                            Seen::Number
                                | Seen::Undefined
                                | Seen::Null
                                | Seen::Date
                                | Seen::DocumentRef
                        )
                    ) => {}
                None | Some(StdAttr::Code) if seen.is_some() && observed_string_field(def, fd) => {}
                None if seen == Some(Seen::Number) && observed_number_field(fd) => {}
                Some(
                    StdAttr::Parent
                    | StdAttr::Owner
                    | StdAttr::Ref
                    | StdAttr::IsFolder
                    | StdAttr::DeletionMark,
                ) if seen.is_some() => return Err(value_mismatch(number)),
                None => return Err(refused("реквизиту")),
                Some(_) => return Err(refused("стандартному реквизиту")),
            }
        }
        Ok(q.map(|q| (f, q)))
    };
    let mut observed_empty = false;
    let mut observed_rest = false;
    for (pair, number, strict) in [(&spec.filter, 3, true), (&spec.exact, 1, false)] {
        if let Some((name, v)) = pair {
            match resolve_eq(name, v, number, strict)? {
                Some((f, q)) => sel = sel.eq(f, BuildValue::Value(q)),
                None => {
                    empty = true;
                    observed_empty |= strict;
                    observed_rest |= strict
                        && !spec.hierarchical
                        && matches!(v, Value::Number(_))
                        && field_index(def, name)
                            .and_then(|i| def.fields.get(i))
                            .is_some_and(|fd| {
                                matches!(fd.std, Some(StdAttr::Description))
                                    || observed_string_field(def, fd)
                            });
                }
            }
        }
    }
    if spec.this_node {
        let f = std_field(qt, StdRole::ThisNode).ok_or_else(|| internal("no field ЭтотУзел"))?;
        sel = sel.eq(f, BuildValue::Value(QValue::Bool(true)));
    }
    if let Some((name, prefix)) = &spec.starts_with {
        let f = field_index(def, name)
            .and_then(|i| def.fields.get(i))
            .and_then(|fd| by_name(&fd.name))
            .ok_or_else(|| internal("no field for the prefix"))?;
        sel = sel.starts_with(f, BuildValue::Value(QValue::String(QStr::from_str(prefix))));
    }
    if let Some((lo, hi)) = &spec.period {
        let f = std_field(qt, StdRole::Date).ok_or_else(|| internal("no date field"))?;
        let end = |v: &Value, number: usize| match v {
            Value::Date(d) if *d != BslDate::EMPTY => Ok(Some(BuildValue::Value(QValue::Date(*d)))),
            Value::Date(_) | Value::Undefined | Value::Null => Ok(None),
            _ => Err(type_mismatch(number)),
        };
        let (lo, hi) = (end(lo, 1)?, end(hi, 2)?);
        if lo.is_some() || hi.is_some() {
            sel = sel.range(f, lo, hi);
        }
    }

    let ref_f = std_field(qt, StdRole::Ref);
    let mut keys: Vec<(QFieldId, bool)> = Vec::new();
    if !spec.ref_order {
        if spec.hierarchical
            && let Some(f) = std_field(qt, StdRole::IsFolder)
        {
            keys.push((f, spec.order.first().is_none_or(|(_, desc)| !*desc)));
        }
        if spec.order.is_empty() {
            let by_code = def.behavior.present_by_code;
            let (d, c) = (
                std_field(qt, StdRole::Description),
                std_field(qt, StdRole::Code),
            );
            let main =
                if by_code { c.or(d) } else { d.or(c) }.or_else(|| std_field(qt, StdRole::Date));
            keys.extend(main.map(|f| (f, false)));
        } else {
            for (name, desc) in &spec.order {
                let f = field_index(def, name)
                    .and_then(|i| def.fields.get(i))
                    .and_then(|fd| by_name(&fd.name))
                    .ok_or_else(cant_order)?;
                keys.push((f, *desc));
            }
        }
    }
    if let Some(f) = ref_f
        && !keys.iter().any(|(k, _)| *k == f)
    {
        keys.push((f, false));
    }
    sel = sel.order(&keys);
    if spec.hierarchical {
        sel = sel.hierarchical();
    }
    if let Some(n) = spec.top {
        sel = sel.top(n);
    }
    let stmt = sel
        .build()
        .map_err(|e| internal(&format!("selection: {e}")))?;
    Ok(Prepared {
        ctx,
        stmt,
        cols: colmap,
        ref_col,
        parent_col,
        version_col,
        subtree: subtree.filter(|_| ref_col.is_some() && parent_col.is_some()),
        empty,
        observed_empty,
        observed_rest,
    })
}

struct InterimSelectionSecurity {
    md: crate::model::Uuid16,
    conditions: Vec<Arc<query_ir::AccessPredicate>>,
    session: Option<(Arc<Application>, Arc<crate::records::View>)>,
}

impl InterimSelectionSecurity {
    fn for_call(
        ex: &mut Execution,
        app: &Application,
        obj: ObjId,
        what: &str,
    ) -> Result<Self, HostError> {
        if app.options().area().is_none()
            && app
                .store()
                .storage()
                .tables()
                .iter()
                .any(|t| !t.separators.is_empty())
        {
            return Err(HostError::not_implemented(
                "P1ro",
                "explicit read area required",
            ));
        }
        let def = app.model().obj(obj);
        let (read, conditions) = crate::rights::data_read_conditions(ex, app, def.md)?;
        match read {
            crate::rights::DataRead::Allowed => {
                let session = if conditions.is_empty() {
                    None
                } else {
                    app.arc().zip(crate::records::View::of_call(ex, app))
                };
                Ok(Self {
                    md: def.md,
                    conditions,
                    session,
                })
            }
            crate::rights::DataRead::Denied
                if def.kind == ObjKind::ExchangePlan && what == "Выбрать"
                    || refused_as_in_1c(def.kind) && matches!(what, "Выбрать" | "НайтиПо") =>
            {
                Err(crate::rights::access_violation())
            }
            crate::rights::DataRead::Denied => Err(HostError::not_implemented(
                "P6",
                &format!(
                    "{}Менеджер.{what}: без права Чтение в сеансе с пользователями",
                    def.kind.name(Lang::Ru)
                ),
            )),
        }
    }
}

impl query_ir::AccessPolicy for InterimSelectionSecurity {
    fn read_policy(
        &self,
        table: &query_ir::SourceTable,
        _: &query_ir::FieldSet,
    ) -> Result<query_ir::Access, query_ir::HostError> {
        if table.object != self.md {
            return Err(query_ir::HostError::new(
                "P6: a selection reads its own object alone",
            ));
        }
        Ok(if self.conditions.is_empty() {
            query_ir::Access::Unrestricted
        } else {
            query_ir::Access::Restricted(self.conditions.clone())
        })
    }
}

impl query_ir::SessionValues for InterimSelectionSecurity {
    fn session_param(&self, name: &str) -> Result<QValue, query_ir::HostError> {
        self.session
            .as_ref()
            .and_then(|(app, view)| view.value(app, name))
            .ok_or_else(|| query_ir::HostError::new(format!("P6: session parameter {name}")))
    }

    fn separators(&self) -> Result<Vec<query_ir::SeparatorFilter>, query_ir::HostError> {
        Ok(Vec::new())
    }

    fn user(&self) -> Option<&query_ir::UserRef> {
        None
    }
}

fn bind(
    app: &Application,
    ctx: &QueryCtx,
    stmt: &query_ir::ir::StmtS,
    security: &InterimSelectionSecurity,
) -> Result<query_ir::StmtL, HostError> {
    let host = CallBindHost::new(app);
    query_ir::bind(
        stmt,
        &BindCtx {
            schema: &ctx.schema,
            storage: &ctx.binding,
            map: &ctx.map,
            params: &NoValues,
            host: &host,
            security: query_ir::host::SecurityCtx {
                access: security,
                session: security,
            },
        },
    )
    .map_err(|e| exec_error(&e))
}

pub(crate) const MAX_LIVE_STREAMS: usize = 64;

struct StreamGuard(Arc<std::sync::atomic::AtomicUsize>);

impl StreamGuard {
    fn take(counter: &Arc<std::sync::atomic::AtomicUsize>) -> Option<StreamGuard> {
        use std::sync::atomic::Ordering::SeqCst;
        if counter.fetch_add(1, SeqCst) >= MAX_LIVE_STREAMS {
            counter.fetch_sub(1, SeqCst);
            return None;
        }
        Some(StreamGuard(counter.clone()))
    }
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

enum Src {
    Pending(Box<(Arc<QueryCtx>, query_ir::ir::StmtS)>),
    Running(RowStream<'static>, #[allow(dead_code)] StreamGuard),
    Rows(std::collections::VecDeque<Vec<QValue>>),
    Empty(bool),
    Done,
}

struct Subtree {
    ids: HashSet<[u8; 16]>,
    root: [u8; 16],
    started: bool,
    ref_col: usize,
    parent_col: usize,
}

enum Verdict {
    Skip,
    Take,
    Stop,
}

impl Subtree {
    fn judge(&mut self, row: &[QValue]) -> Verdict {
        let id = match row.get(self.ref_col) {
            Some(QValue::Ref { id, .. }) => *id,
            _ => return Verdict::Skip,
        };
        if !self.started {
            if id == self.root {
                self.started = true;
                self.ids.insert(id);
            }
            return Verdict::Skip;
        }
        match row.get(self.parent_col) {
            Some(QValue::Ref { id: p, .. }) if self.ids.contains(p) => {
                self.ids.insert(id);
                Verdict::Take
            }
            _ => Verdict::Stop,
        }
    }
}

struct State {
    src: Src,
    current: Option<Vec<QValue>>,
    sub: Option<Subtree>,
    level: i64,
    levels: Option<std::collections::HashMap<[u8; 16], i64>>,
    buffer_bytes: u64,
    memory: Option<MemoryBudget>,
    buffer_paid: Option<Reservation>,
    state_paid: Option<Reservation>,
    current_paid: Option<Reservation>,
}

impl Drop for State {
    fn drop(&mut self) {
        self.current = None;
        self.current_paid = None;
        self.src = Src::Done;
        self.buffer_paid = None;
    }
}

pub(crate) const RECORD_DENIED: &str =
    "У пользователя недостаточно прав на исполнение операции над базой данных.";

pub(crate) fn is_record_denied(e: &HostError) -> bool {
    matches!(&e.msg, bsl_vm::error::MsgRef::Text { ru, .. } if ru == RECORD_DENIED)
}

pub(crate) fn record_denied() -> HostError {
    HostError::text(
        RECORD_DENIED,
        "User does not have sufficient rights to perform the operation on the database.",
    )
}

fn execution_error(ex: &Execution, error: query_ir::ExecError) -> bsl_vm::CallError {
    match error {
        query_ir::ExecError::Memory(_) => ex.out_of_memory().into(),
        query_ir::ExecError::Rights(_) => record_denied().into(),
        _ => exec_error(&error).into(),
    }
}

pub struct SelectionObject {
    app: Arc<Application>,
    obj: ObjId,
    ty: TypeId,
    cols: Vec<Option<usize>>,
    ref_col: Option<usize>,
    parent_col: Option<usize>,
    version_col: Option<usize>,
    state: RefCell<State>,
    failed_in_poison: Cell<bool>,
    rest_after_failure: bool,
}

impl SelectionObject {
    fn overhead(&self, st: &State) -> u64 {
        budget::rc_size::<Self>()
            .saturating_add(budget::slots::<Option<usize>>(self.cols.capacity()))
            .saturating_add(st.sub.as_ref().map_or(0, |s| {
                bsl_vm::retained_hash_bytes::<[u8; 16]>(s.ids.capacity()).unwrap_or(u64::MAX)
            }))
            .saturating_add(st.levels.as_ref().map_or(0, |m| {
                bsl_vm::retained_hash_bytes::<([u8; 16], i64)>(m.capacity()).unwrap_or(u64::MAX)
            }))
    }
    fn bytes(&self, st: &State) -> u64 {
        budget::rc_size::<Self>()
            .saturating_add(budget::slots::<Option<usize>>(self.cols.capacity()))
            .saturating_add(st.buffer_bytes)
            .saturating_add(st.current.as_ref().map_or(0, |r| {
                budget::query_row(r).saturating_add(budget::slots::<QValue>(r.capacity() - r.len()))
            }))
            .saturating_add(st.sub.as_ref().map_or(0, |s| {
                bsl_vm::retained_hash_bytes::<[u8; 16]>(s.ids.capacity()).unwrap_or(u64::MAX)
            }))
            .saturating_add(st.levels.as_ref().map_or(0, |m| {
                bsl_vm::retained_hash_bytes::<([u8; 16], i64)>(m.capacity()).unwrap_or(u64::MAX)
            }))
    }
    pub(crate) fn release(&self) {
        if let Ok(mut st) = self.state.try_borrow_mut() {
            st.current = None;
            st.current_paid = None;
            st.src = Src::Done;
            st.buffer_bytes = 0;
            st.buffer_paid = None;
            st.sub = None;
            st.levels = None;
            st.state_paid = None;
            st.memory = None;
        }
    }

    fn read<T>(&self, operation: impl FnOnce() -> CallResult<T>) -> CallResult<T> {
        let result = operation();
        if matches!(&result, Err(bsl_vm::CallError::Exc(bsl_vm::Exception::Fatal(f))) if f.kind == bsl_vm::FatalKind::Memory)
        {
            self.release();
        }
        result
    }

    fn start(&self, ex: &mut Execution, st: &mut State) -> CallResult<()> {
        let Src::Pending(p) = std::mem::replace(&mut st.src, Src::Done) else {
            return Ok(());
        };
        let (ctx, stmt) = *p;
        let security =
            InterimSelectionSecurity::for_call(ex, &self.app, self.obj, "Выбрать: первое чтение")?;
        let lowered = bind(&self.app, &ctx, &stmt, &security)?;
        let call_txn = CallTxn::of_call(ex);
        let mut view = read_view(ex, call_txn.as_deref(), &self.app)?;
        let limit = self
            .app
            .options()
            .query_mem_limit
            .min(ex.options().memory_limit.unwrap_or(u64::MAX))
            .saturating_sub(ex.retained_workspace_bytes());
        let memory = view
            .read_memory(limit)
            .map_err(|e| store_call_error(ex, e))?;
        st.state_paid = Some(
            memory
                .try_reserve(MemoryCategory::Execution, self.overhead(st))
                .map_err(|_| ex.out_of_memory())?,
        );
        st.memory = Some(memory.clone());
        let guard = if view.is_own() {
            None
        } else {
            StreamGuard::take(self.app.live_streams())
        };
        let Some(guard) = guard else {
            let cancel = AtomicBool::new(false);
            let request = RequestMemory {
                budget: memory.clone(),
                row_limit: limit,
            };
            let paid = memory
                .try_reserve(MemoryCategory::Execution, 0)
                .map_err(|_| ex.out_of_memory())?;
            let env = ExecEnv {
                collation: ctx.collation.as_ref(),
                native: None,
                cancel: &cancel,
                stop: None,
                mem_limit: self
                    .app
                    .options()
                    .query_mem_limit
                    .min(ex.options().memory_limit.unwrap_or(u64::MAX)),
                max_number_limbs: MAX_LIMBS,
                memory: Some(&request),
                lease: Some(&paid),
                evictor: None,
            };
            let res = execute_store(&lowered, &*view.txn(), &ctx.map, &env)
                .map_err(|e| execution_error(ex, e))?;
            drop(view);
            st.buffer_bytes = res
                .rows
                .iter()
                .fold(budget::slots::<Vec<QValue>>(res.rows.capacity()), |n, r| {
                    n.saturating_add(query_exec::ops::row_cap_bytes(r))
                });
            budget::reserve(ex, self.bytes(st))?;
            st.src = Src::Rows(res.rows.into());
            st.buffer_paid = Some(paid);
            return Ok(());
        };
        let env = ExecEnvOwned {
            collation: ctx.collation.clone(),
            native: None,
            cancel: Arc::new(AtomicBool::new(false)),
            mem_limit: self
                .app
                .options()
                .query_mem_limit
                .min(ex.options().memory_limit.unwrap_or(u64::MAX)),
            max_number_limbs: MAX_LIMBS,
        };
        let Some(txn) = view.into_snapshot() else {
            return Err(internal("a stream was admitted over the write transaction").into());
        };
        let rows = query_exec::stream::stream_admitted(
            Arc::new(lowered),
            txn,
            ctx.map.clone(),
            env,
            memory,
        )
        .map_err(|e| execution_error(ex, e))?;
        st.src = Src::Running(rows, guard);
        Ok(())
    }

    fn advance(&self, ex: &mut Execution) -> CallResult<bool> {
        let result = self.advance_inner(ex);
        if result.is_err() {
            self.release();
            if CallTxn::of_call(ex).is_some_and(|t| t.poisoned()) {
                self.failed_in_poison.set(true);
            }
        }
        result
    }

    fn after_failed_next(&self, ex: &Execution, m: MemberId) -> CallResult<()> {
        if !self.failed_in_poison.get() {
            return Ok(());
        }
        if self.rest_after_failure && self.member(ex, m) == Some((true, "Следующий")) {
            return Ok(());
        }
        let name = if (ATTR_BASE..TAB_BASE).contains(&m.0) {
            self.app
                .model()
                .obj(self.obj)
                .fields
                .get((m.0 - ATTR_BASE) as usize)
                .map_or_else(|| m.0.to_string(), |f| f.name.clone())
        } else {
            self.member(ex, m)
                .map_or_else(|| m.0.to_string(), |n| n.1.to_string())
        };
        Err(self
            .not_implemented(&format!("{name}: после ошибки в отравленной транзакции"))
            .into())
    }

    fn reconcile_state(&self, ex: &Execution, st: &State) -> CallResult<()> {
        if let Some(paid) = &st.state_paid {
            let extra = paid.bytes().saturating_sub(self.overhead(st));
            paid.shrink(extra).map_err(|_| ex.out_of_memory())?;
        }
        Ok(())
    }

    fn advance_inner(&self, ex: &mut Execution) -> CallResult<bool> {
        let mut st = self
            .state
            .try_borrow_mut()
            .map_err(|_| internal("selection re-entered"))?;
        if matches!(st.src, Src::Pending(_)) {
            self.start(ex, &mut st)?;
        }
        if let Src::Empty(observed) = st.src {
            st.src = Src::Done;
            if CallTxn::of_call(ex).is_some_and(|t| t.poisoned()) {
                return Err(if observed {
                    poisoned_error(ex, &self.app)
                } else {
                    self.not_implemented("Следующий: пустая выборка в отравленной транзакции")
                        .into()
                });
            }
            return Ok(false);
        }
        loop {
            if st.current.is_some()
                && st.current_paid.is_none()
                && let Src::Running(rows, _) = &mut st.src
            {
                st.current_paid = rows.take_current_payment();
            }
            let item = match &mut st.src {
                Src::Running(rows, _) => rows.next(),
                Src::Rows(rows) => rows.pop_front().map(Ok),
                _ => return Ok(false),
            };
            let row = match item {
                None => {
                    st.src = Src::Done;
                    st.buffer_bytes = 0;
                    return Ok(false);
                }
                Some(Err(e)) => {
                    st.src = Src::Done;
                    st.buffer_bytes = 0;
                    st.buffer_paid = None;
                    return Err(execution_error(ex, e));
                }
                Some(Ok(row)) => row,
            };
            let growth = st
                .sub
                .as_ref()
                .map_or(0, |s| {
                    budget::hash_growth::<[u8; 16]>(s.ids.capacity(), s.ids.len())
                })
                .saturating_add(st.levels.as_ref().map_or(0, |m| {
                    budget::hash_growth::<([u8; 16], i64)>(m.capacity(), m.len())
                }));
            if let Some(paid) = &st.state_paid {
                paid.try_grow(growth).map_err(|_| ex.out_of_memory())?;
            }
            if let Err(error) = budget::reserve(
                ex,
                self.bytes(&st)
                    .saturating_add(budget::query_row(&row))
                    .saturating_add(growth),
            ) {
                st.src = Src::Done;
                st.buffer_bytes = 0;
                st.current = None;
                return Err(error.into());
            }
            if matches!(st.src, Src::Rows(_)) {
                st.buffer_bytes = st.buffer_bytes.saturating_sub(budget::query_row(&row));
            }
            if let Some(verdict) = st.sub.as_mut().map(|sub| sub.judge(&row)) {
                match verdict {
                    Verdict::Skip => {
                        self.reconcile_state(ex, &st)?;
                        continue;
                    }
                    Verdict::Take => {}
                    Verdict::Stop => {
                        st.src = Src::Done;
                        st.buffer_bytes = 0;
                        return Ok(false);
                    }
                }
            }
            st.level = self.level_of(&mut st, &row);
            self.reconcile_state(ex, &st)?;
            st.current = None;
            st.current_paid = None;
            st.current = Some(row);
            return Ok(true);
        }
    }

    fn level_of(&self, st: &mut State, row: &[QValue]) -> i64 {
        let (Some(levels), Some(rc)) = (st.levels.as_mut(), self.ref_col) else {
            return 0;
        };
        let parent = match self.parent_col.and_then(|c| row.get(c)) {
            Some(QValue::Ref { id, .. }) => levels.get(id).map(|l| l + 1),
            _ => None,
        };
        let level = parent.unwrap_or(0);
        if let Some(QValue::Ref { id, .. }) = row.get(rc) {
            levels.insert(*id, level);
        }
        level
    }

    fn current_ref(&self) -> Option<RefValue> {
        let st = self.state.borrow();
        match st.current.as_ref()?.get(self.ref_col?)? {
            QValue::Ref { id, .. } => Some(RefValue {
                obj: self.obj,
                id: RefId(*id),
            }),
            _ => None,
        }
    }

    fn field(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        let def = self.app.model().obj(self.obj);
        let fd = def.fields.get(i);
        let st = self.state.borrow();
        let Some(row) = st.current.as_ref() else {
            return Ok(Value::Undefined);
        };
        match self
            .cols
            .iter()
            .position(|c| *c == Some(i))
            .and_then(|c| row.get(c))
        {
            Some(QValue::Binary(b))
                if !b.is_empty() && fd.is_some_and(|f| f.std == Some(StdAttr::ValueType)) =>
            {
                let peak = self
                    .bytes(&st)
                    .saturating_add(budget::storage_copy(b).saturating_mul(2));
                let stored = ibschema::fields::FieldValue::Binary(b.to_vec());
                drop(st);
                budget::reserve(ex, peak)?;
                let fd = fd.ok_or_else(|| internal("no field"))?;
                crate::values::field::stored_value(ex, &self.app, fd, &stored)
            }
            Some(q) => {
                let conversion = match q {
                    QValue::String(s) => (s.len_utf16() as u64)
                        .saturating_mul(12)
                        .saturating_add(256),
                    QValue::Number(n) => budget::slots::<u32>(n.backing_capacity_limbs()),
                    _ => 256,
                };
                let _converted = st
                    .memory
                    .as_ref()
                    .map(|memory| memory.try_reserve(MemoryCategory::Execution, conversion))
                    .transpose()
                    .map_err(|_| ex.out_of_memory())?;
                budget::reserve(ex, self.bytes(&st).saturating_add(conversion))?;
                if let QValue::PointInTime(m) = q {
                    let m = **m;
                    drop(st);
                    return Ok(crate::queryhost::moment_value(&self.app, ex, &m)?);
                }
                Ok(to_value(&self.app, q, fd)?)
            }
            None => match fd {
                Some(fd) => Ok(default_of(&self.app, fd)?),
                None => Ok(Value::Undefined),
            },
        }
    }

    fn data_version(&self, ex: &mut Execution) -> CallResult<Value> {
        let st = self.state.borrow();
        match st
            .current
            .as_ref()
            .zip(self.version_col)
            .and_then(|(row, c)| row.get(c))
        {
            Some(QValue::String(t)) => {
                let _converted = st
                    .memory
                    .as_ref()
                    .map(|memory| {
                        memory.try_reserve(
                            MemoryCategory::Execution,
                            (t.len_utf16() as u64)
                                .saturating_mul(12)
                                .saturating_add(256),
                        )
                    })
                    .transpose()
                    .map_err(|_| ex.out_of_memory())?;
                budget::reserve(
                    ex,
                    self.bytes(&st)
                        .saturating_add((t.len_utf16() as u64).saturating_mul(12))
                        .saturating_add(256),
                )?;
                Ok(Value::from(t.to_string_lossy().as_str()))
            }
            _ => Ok(Value::Undefined),
        }
    }

    fn member(&self, ex: &Execution, m: MemberId) -> Option<(bool, &'static str)> {
        let t = ex.runtime().types().app_type(self.ty)?.template?;
        member_name(platform_catalog::catalog(), t, m).map(|(method, ru, _)| (method, ru))
    }

    fn not_implemented(&self, member: &str) -> HostError {
        let kind = self.app.model().obj(self.obj).kind.name(Lang::Ru);
        HostError::not_implemented(&format!("{kind}Выборка"), member)
    }
}

impl HostObject for SelectionObject {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::new()))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.after_failed_next(ex, m)?;
        self.read(|| {
            if (ATTR_BASE..TAB_BASE).contains(&m.0) {
                return self.field(ex, (m.0 - ATTR_BASE) as usize);
            }
            if m.0 >= TAB_BASE {
                let tab = (m.0 - TAB_BASE) as usize;
                return match self.current_ref() {
                    Some(r) => tabular_value(ex, &self.app, r, tab),
                    None => Ok(Value::Undefined),
                };
            }
            match self.member(ex, m) {
                Some((false, "ВерсияДанных")) => self.data_version(ex),
                Some((false, ru)) => {
                    let def = self.app.model().obj(self.obj);
                    match field_index(def, ru) {
                        Some(i) => self.field(ex, i),
                        None if ru == "ЭтоГруппа" && def.behavior.hierarchical => {
                            Ok(match self.state.borrow().current {
                                Some(_) => Value::Bool(false),
                                None => Value::Undefined,
                            })
                        }
                        None => Err(self.not_implemented(ru).into()),
                    }
                }
                Some((true, ru)) => Err(self.not_implemented(ru).into()),
                None => Err(self.not_implemented(&m.0.to_string()).into()),
            }
        })
    }

    fn set(&self, ex: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = self.member(ex, m).map_or("", |n| n.1);
        Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
            .with_arg(name)
            .raw()
            .into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        self.after_failed_next(ex, m)?;
        self.read(|| match self.member(ex, m) {
            Some((true, "Следующий")) => Ok(Value::Bool(self.advance(ex)?)),
            Some((true, "ПолучитьОбъект")) => match self.current_ref() {
                Some(r) => crate::objects::get_object(ex, &self.app, r),
                None => Err(crate::objects::not_selected().into()),
            },
            Some((true, "УровеньВВыборке")) => {
                Ok(Value::from(self.state.borrow().level))
            }
            Some((_, ru)) => Err(self.not_implemented(ru).into()),
            None => Err(self.not_implemented(&m.0.to_string()).into()),
        })
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let def = self.app.model().obj(self.obj);
        if let Some(i) = field_index(def, name).and_then(|i| u32::try_from(i).ok()) {
            return Some(MemberId(ATTR_BASE + i));
        }
        tabular_index(def, name)
            .and_then(|i| u32::try_from(i).ok())
            .map(|i| MemberId(TAB_BASE + i))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m.0 >= ATTR_BASE).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
}

fn refused_as_in_1c(kind: ObjKind) -> bool {
    matches!(
        kind,
        ObjKind::Catalog
            | ObjKind::Document
            | ObjKind::ChartOfAccounts
            | ObjKind::ChartOfCharacteristicTypes
    )
}

pub(crate) fn select(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    spec: SelectSpec,
) -> CallResult<Value> {
    let what = if spec.hierarchical {
        "ВыбратьИерархически"
    } else {
        "Выбрать"
    };
    InterimSelectionSecurity::for_call(ex, app, obj, what)?;
    let arc = app
        .arc()
        .ok_or_else(|| internal("the application is gone"))?;
    let p = prepare(app, obj, &spec)?;
    budget::reserve(
        ex,
        budget::rc_size::<SelectionObject>()
            .saturating_add(budget::slots::<Option<usize>>(p.cols.capacity())),
    )?;
    let ty = app
        .types()
        .and_then(|t| t.type_of(obj, Category::Selection))
        .ok_or_else(|| internal("no selection type"))?;
    let sub = p.subtree.and_then(|root| {
        Some(Subtree {
            ids: HashSet::new(),
            root: root.0,
            started: false,
            ref_col: p.ref_col?,
            parent_col: p.parent_col?,
        })
    });
    let src = if p.empty {
        Src::Empty(p.observed_empty)
    } else {
        Src::Pending(Box::new((p.ctx.clone(), p.stmt)))
    };
    let sel = Rc::new(SelectionObject {
        app: arc,
        obj,
        ty,
        cols: p.cols,
        ref_col: p.ref_col,
        parent_col: p.parent_col,
        version_col: p.version_col,
        failed_in_poison: Cell::new(false),
        rest_after_failure: p.empty && p.observed_rest,
        state: RefCell::new(State {
            src,
            current: None,
            sub,
            level: -1,
            levels: (spec.hierarchical && p.parent_col.is_some()).then(Default::default),
            buffer_bytes: 0,
            memory: None,
            buffer_paid: None,
            state_paid: None,
            current_paid: None,
        }),
    });
    if let Some(c) = call_ctx(ex) {
        if c.selections.len() >= 64 {
            c.selections.retain(|w| w.strong_count() > 0);
        }
        c.selections.push(Rc::downgrade(&sel));
    }
    Ok(Value::Object(sel))
}

fn first_row(
    ex: &Execution,
    app: &Application,
    p: &Prepared,
    security: &InterimSelectionSecurity,
    view: &mut crate::txn::View<'_>,
) -> CallResult<(Option<query_exec::Row>, Reservation)> {
    let lowered = bind(app, &p.ctx, &p.stmt, security)?;
    let limit = app
        .options()
        .query_mem_limit
        .min(ex.options().memory_limit.unwrap_or(u64::MAX))
        .saturating_sub(ex.retained_workspace_bytes());
    let memory = view
        .read_memory(limit)
        .map_err(|e| store_call_error(ex, e))?;
    let request = RequestMemory {
        budget: memory.clone(),
        row_limit: limit,
    };
    let paid = memory
        .try_reserve(MemoryCategory::Execution, 0)
        .map_err(|_| ex.out_of_memory())?;
    let cancel = AtomicBool::new(false);
    let env = ExecEnv {
        collation: p.ctx.collation.as_ref(),
        native: None,
        cancel: &cancel,
        stop: None,
        mem_limit: app
            .options()
            .query_mem_limit
            .min(ex.options().memory_limit.unwrap_or(u64::MAX)),
        max_number_limbs: MAX_LIMBS,
        memory: Some(&request),
        lease: Some(&paid),
        evictor: None,
    };
    let res = execute_store(&lowered, &*view.txn(), &p.ctx.map, &env)
        .map_err(|e| execution_error(ex, e))?;
    Ok((res.rows.into_iter().next(), paid))
}

pub(crate) fn find_one(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    mut spec: SelectSpec,
) -> CallResult<Value> {
    let security = InterimSelectionSecurity::for_call(ex, app, obj, "НайтиПо")?;
    spec.top = Some(1);
    let p = prepare(app, obj, &spec)?;
    if p.empty && CallTxn::of_call(ex).is_some_and(|t| t.poisoned()) {
        return Err(HostError::not_implemented(
            &format!("{}Менеджер", app.model().obj(obj).kind.name(Lang::Ru)),
            "поиск без чтения базы: в отравленной транзакции",
        )
        .into());
    }
    let mut _found_payment = None;
    let found = if p.empty {
        None
    } else {
        let call_txn = CallTxn::of_call(ex);
        let mut view = read_view(ex, call_txn.as_deref(), app)?;
        let (row, paid) = first_row(ex, app, &p, &security, &mut view)?;
        drop(view);
        _found_payment = Some(paid);
        row
    };
    let id = found
        .as_ref()
        .and_then(|row| row.get(p.ref_col?))
        .and_then(|q| match q {
            QValue::Ref { id, .. } => Some(RefId(*id)),
            _ => None,
        });
    match id {
        Some(id) => Ok(crate::values::refs::ref_value(app, RefValue { obj, id })?),
        None => Ok(empty_ref(app, obj)?),
    }
}

pub(crate) struct Held {
    statement: Prepared,
    security: InterimSelectionSecurity,
}

impl Held {
    pub(crate) fn of(ex: &mut Execution, app: &Application, r: RefValue) -> CallResult<Held> {
        let security = InterimSelectionSecurity::for_call(ex, app, r.obj, "чтение ссылки")?;
        let spec = SelectSpec {
            exact: Some(("Ссылка".into(), crate::values::refs::ref_value(app, r)?)),
            top: Some(1),
            ..SelectSpec::default()
        };
        let statement = prepare(app, r.obj, &spec)?;
        if statement.empty {
            return Err(HostError::not_implemented(
                "P6",
                "проверка записи без чтения базы при ограничении на уровне записей",
            )
            .into());
        }
        Ok(Held {
            statement,
            security,
        })
    }

    pub(crate) fn admit(
        &self,
        ex: &Execution,
        app: &Application,
        view: &mut crate::txn::View<'_>,
    ) -> CallResult<bool> {
        first_row(ex, app, &self.statement, &self.security, view).map(|(row, _)| row.is_some())
    }
}

pub(crate) fn not_asked() -> HostError {
    HostError::not_implemented("P6", "чтение записи, которую проверка условия не нашла")
}

pub(crate) fn this_node(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Value> {
    let spec = SelectSpec {
        this_node: true,
        ..SelectSpec::default()
    };
    let found = find_one(ex, app, obj, spec)?;
    if as_ref(&found).is_none_or(|r| r.is_empty()) {
        return Err(HostError::not_implemented(
            "ПланОбменаМенеджер",
            "ЭтотУзел: в таблице плана нет строки этого узла",
        )
        .into());
    }
    Ok(found)
}

pub(crate) fn serves(name: &str) -> bool {
    matches!(
        name,
        "Выбрать"
            | "ВыбратьИерархически"
            | "НайтиПоКоду"
            | "НайтиПоНаименованию"
            | "НайтиПоРеквизиту"
            | "НайтиПоНомеру"
    )
}

fn parse_order(
    app: &Application,
    obj: ObjId,
    text: &str,
) -> Result<Vec<(String, bool)>, HostError> {
    let def = app.model().obj(obj);
    let mut out = Vec::new();
    for part in text.split(',') {
        let mut words = part.split_whitespace();
        let Some(name) = words.next() else {
            if part.trim().is_empty() && text.trim().is_empty() {
                break;
            }
            return Err(cant_order());
        };
        let desc = match words.next().map(bsl_prim::fold_name).as_deref() {
            None | Some("возр" | "asc") => false,
            Some("убыв" | "desc") => true,
            Some(_) => return Err(cant_order()),
        };
        if words.next().is_some() {
            return Err(cant_order());
        }
        let ok = field_index(def, name)
            .and_then(|i| def.fields.get(i))
            .is_some_and(|fd| fd.std.is_some() || fd.indexed);
        if !ok {
            return Err(cant_order());
        }
        out.push((name.to_string(), desc));
    }
    Ok(out)
}

fn parse_filter(
    app: &Application,
    obj: ObjId,
    v: &Value,
    number: usize,
) -> Result<Option<(String, Value)>, HostError> {
    let def = app.model().obj(obj);
    let fields = bsl_stdlib::structure_fields(v).ok_or_else(|| type_mismatch(number))?;
    let mut it = fields.into_iter();
    let (Some((key, value)), None) = (it.next(), it.next()) else {
        return if bsl_stdlib::structure_fields(v).is_some_and(|f| f.is_empty()) {
            Ok(None)
        } else {
            Err(value_mismatch(number))
        };
    };
    let ok = field_index(def, &key)
        .and_then(|i| def.fields.get(i))
        .is_some_and(|fd| fd.std.is_some() || fd.indexed);
    if !ok {
        return Err(value_mismatch(number));
    }
    Ok(Some((key, value)))
}

fn rounded_number(v: &Value) -> Option<bsl_prim::Number> {
    let n = match v {
        Value::Number(n) => n.clone(),
        Value::String(s) => bsl_prim::Number::parse(s.to_string_lossy().trim())?,
        _ => return None,
    };
    let r = n.round(0, bsl_prim::RoundMode::HalfAwayFromZero);
    (!r.is_negative()).then_some(r)
}

fn number_sample(v: &Value, length: u32) -> Option<Value> {
    let n = rounded_number(v)?;
    let digits = n.to_xml_string().len();
    if length == 0 || digits <= length as usize {
        return Some(Value::Number(n));
    }
    bsl_prim::Number::parse(&"9".repeat(length as usize)).map(Value::Number)
}

fn text_sample(s: &bsl_prim::Str, length: u32) -> Value {
    let text = s.to_string_lossy();
    let text = match text.char_indices().nth(length as usize) {
        Some((end, _)) if length > 0 => text.get(..end).unwrap_or(&text),
        _ => &text,
    };
    Value::from(text.trim_end_matches(' '))
}

fn digits_of(n: &bsl_prim::Number, length: u32) -> Option<Value> {
    let text = n.is_integer().then(|| n.to_xml_string())?;
    (length == 0 || text.len() <= length as usize).then(|| Value::from(text.as_str()))
}

fn code_value(def: &crate::model::ObjDef, v: &Value) -> Option<Value> {
    match (def.behavior.code_type, v) {
        (CodeType::String, Value::String(s)) => Some(text_sample(s, 0)),
        (CodeType::String, Value::Number(n)) => digits_of(n, def.behavior.code_length),
        (CodeType::Number, v) => number_sample(v, def.behavior.code_length),
        _ => None,
    }
}

fn object_code(
    ex: &mut Execution,
    def: &crate::model::ObjDef,
    code: Value,
    by_full: bool,
) -> CallResult<Value> {
    use crate::users::UserValue;
    if !matches!(code, Value::Object(_)) {
        return Ok(code);
    }
    match crate::users::user_value(&code) {
        Some(UserValue::Anonymous | UserValue::Restored) => Ok(code),
        _ if def.behavior.code_type != CodeType::String && !by_full => {
            Ok(Value::Number(bsl_prim::Number::from(0)))
        }
        _ => Ok(Value::String(
            ex.present(&code).map_err(bsl_vm::CallError::from)?,
        )),
    }
}

fn number_period(d: BslDate, p: NumberPeriodicity) -> Option<(BslDate, BslDate)> {
    let q = d.parts();
    let (y, m) = (q.year, q.month);
    let start = |y, m, d| BslDate::from_parts(y, m, d, 0, 0, 0);
    let (lo, next) = match p {
        NumberPeriodicity::Nonperiodical => return None,
        NumberPeriodicity::Year => (start(y, 1, 1)?, start(y.checked_add(1)?, 1, 1)),
        NumberPeriodicity::Quarter => {
            let m0 = (m - 1) / 3 * 3 + 1;
            let next = if m0 + 3 > 12 {
                start(y.checked_add(1)?, 1, 1)
            } else {
                start(y, m0 + 3, 1)
            };
            (start(y, m0, 1)?, next)
        }
        NumberPeriodicity::Month => (
            start(y, m, 1)?,
            if m == 12 {
                start(y.checked_add(1)?, 1, 1)
            } else {
                start(y, m + 1, 1)
            },
        ),
        NumberPeriodicity::Day => (
            start(y, m, q.day)?,
            BslDate::from_ticks(start(y, m, q.day)?.ticks() + 86_400 * BslDate::TICKS_PER_SECOND),
        ),
    };
    let hi = match next {
        Some(n) => BslDate::from_ticks(n.ticks() - 1)?,
        None => BslDate::MAX,
    };
    Some((lo, hi))
}

pub(crate) fn manager_call(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    name: &str,
    p: &Params,
) -> CallResult<Value> {
    let def = app.model().obj(obj);
    let refuse_poisoned = || -> bsl_vm::CallError {
        HostError::not_implemented(
            &format!("{}Менеджер", def.kind.name(Lang::Ru)),
            &format!("{name}: в отравленной транзакции"),
        )
        .into()
    };
    let poisoned = CallTxn::of_call(ex).is_some_and(|t| t.poisoned());
    let mut spec = SelectSpec {
        parent: p.opt("Родитель").cloned(),
        owner: p.opt("Владелец").cloned(),
        parent_no: p.number("Родитель"),
        owner_no: p.number("Владелец"),
        ..SelectSpec::default()
    };
    let search = match name {
        "НайтиПоНаименованию" | "НайтиПоНомеру" => true,
        "НайтиПоКоду" => field_index(def, "Код").is_some(),
        _ => false,
    };
    if search && refused_as_in_1c(def.kind) && !crate::rights::may_read(ex, app, def.md) {
        return Err(crate::rights::access_violation().into());
    }
    match name {
        "Выбрать" | "ВыбратьИерархически" => {
            spec.hierarchical = name == "ВыбратьИерархически";
            if p.raw("ДатаНачала").is_some() || p.raw("ДатаОкончания").is_some()
            {
                spec.period = Some((
                    p.raw("ДатаНачала").cloned().unwrap_or(Value::Undefined),
                    p.raw("ДатаОкончания").cloned().unwrap_or(Value::Undefined),
                ));
            }
            if let Some(f) = p.opt("Отбор") {
                spec.filter = parse_filter(app, obj, f, p.number("Отбор"))?;
            }
            if let Some(o) = p.opt("Порядок") {
                let Value::String(s) = o else {
                    return Err(wrong_attribute().into());
                };
                spec.order = parse_order(app, obj, &s.to_string_lossy())?;
                if spec.hierarchical && spec.order.len() > 1 {
                    return Err(wrong_attribute().into());
                }
            }
            select(ex, app, obj, spec)
        }
        "НайтиПоКоду" => {
            if field_index(def, "Код").is_none() {
                return Ok(Value::Undefined);
            }
            let by_full = matches!(p.opt("ПоискПоПолномуКоду"), Some(Value::Bool(true)))
                && def.behavior.hierarchical;
            let code = p.raw("Код").cloned().unwrap_or(Value::Undefined);
            let code = object_code(ex, def, code, by_full)?;
            let Some(code) = code_value(def, &code) else {
                if poisoned {
                    return Err(poisoned_error(ex, app));
                }
                return Ok(empty_ref(app, obj)?);
            };
            spec.ref_order = true;
            let (Value::String(text), true) = (&code, by_full) else {
                let code = match (&code, def.behavior.code_length) {
                    (Value::String(t), n) if n > 0 => {
                        let cut: String = t.to_string_lossy().chars().take(n as usize).collect();
                        Value::from(cut.as_str())
                    }
                    _ => code,
                };
                spec.exact = Some(("Код".to_string(), code));
                return find_one(ex, app, obj, spec);
            };
            let text = text.to_string_lossy();
            let text = text.trim_matches('/');
            let mut parent = spec.parent.clone().unwrap_or(empty_ref(app, obj)?);
            let mut last = empty_ref(app, obj)?;
            if text.is_empty() {
                return Ok(last);
            }
            for seg in text.split('/') {
                let step = SelectSpec {
                    parent: Some(parent.clone()),
                    owner: spec.owner.clone(),
                    parent_no: spec.parent_no,
                    owner_no: spec.owner_no,
                    exact: Some(("Код".to_string(), Value::from(seg))),
                    ref_order: true,
                    ..SelectSpec::default()
                };
                last = find_one(ex, app, obj, step)?;
                if as_ref(&last).is_none_or(|r| r.is_empty()) {
                    return Ok(last);
                }
                parent = last.clone();
            }
            Ok(last)
        }
        "НайтиПоНаименованию" => {
            let s = match p.opt("Наименование") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) if small_whole(n) => {
                    bsl_prim::Str::from(n.to_xml_string().as_str())
                }
                _ => {
                    return Err(HostError::not_implemented(
                        &format!("{}Менеджер", def.kind.name(Lang::Ru)),
                        "НайтиПоНаименованию: значение другого типа",
                    )
                    .into());
                }
            };
            let exact = matches!(p.opt("ТочноеСоответствие"), Some(Value::Bool(true)));
            if exact {
                if s.to_string_lossy().is_empty() {
                    if poisoned {
                        return Err(poisoned_error(ex, app));
                    }
                    return Ok(empty_ref(app, obj)?);
                }
                spec.exact = Some(("Наименование".to_string(), Value::String(s.clone())));
                spec.ref_order = true;
            } else {
                spec.starts_with = Some(("Наименование".to_string(), s.to_string_lossy()));
            }
            find_one(ex, app, obj, spec)
        }
        "НайтиПоРеквизиту" => {
            let Some(Value::String(n)) = p.opt("ИмяРеквизита") else {
                return Err(wrong_attribute().into());
            };
            let n = n.to_string_lossy();
            let fd = field_index(def, &n).and_then(|i| def.fields.get(i));
            let ok = fd.is_some_and(|fd| {
                fd.std.is_none()
                    && !(fd.types.atoms.contains(&TypeAtom::String)
                        && fd.types.string.is_none_or(|s| s.length == 0))
            });
            if !ok {
                return Err(wrong_attribute().into());
            }
            spec.exact = Some((
                n,
                p.raw("ЗначениеРеквизита")
                    .cloned()
                    .unwrap_or(Value::Undefined),
            ));
            spec.ref_order = true;
            if poisoned && prepare(app, obj, &spec)?.empty {
                return Err(refuse_poisoned());
            }
            find_one(ex, app, obj, spec)
        }
        "НайтиПоНомеру" => {
            let number = number_value(def, p.raw("НомерДокумента"));
            let Some(number) = number else {
                if poisoned {
                    return Err(refuse_poisoned());
                }
                return Ok(empty_ref(app, obj)?);
            };
            if p.opt("ДатаИнтервала")
                .is_some_and(|d| !matches!(d, Value::Date(_)))
            {
                if poisoned {
                    return Err(refuse_poisoned());
                }
                return Ok(empty_ref(app, obj)?);
            }
            spec.exact = Some(("Номер".to_string(), number));
            spec.ref_order = true;
            if let Some(Value::Date(d)) = p.opt("ДатаИнтервала")
                && let Some((lo, hi)) = number_period(*d, def.behavior.number_periodicity)
            {
                spec.period = Some((Value::Date(lo), Value::Date(hi)));
            }
            find_one(ex, app, obj, spec)
        }
        _ => Err(HostError::not_implemented("Менеджер", name).into()),
    }
}

fn number_value(def: &crate::model::ObjDef, v: Option<&Value>) -> Option<Value> {
    let v = v?;
    match (def.behavior.number_type, v) {
        (CodeType::String, Value::String(s)) => Some(text_sample(s, def.behavior.number_length)),
        (CodeType::String, Value::Number(n)) => digits_of(n, def.behavior.number_length),
        (CodeType::Number, v) => number_sample(v, def.behavior.number_length),
        _ => None,
    }
}

fn small_whole(n: &bsl_prim::Number) -> bool {
    n.is_integer() && n.to_i64().is_some_and(|i| (0..1000).contains(&i))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    String,
    Number,
    Date,
    Bool,
    Null,
    Undefined,
    DocumentRef,
}

fn seen_kind(app: &Application, v: &Value) -> Option<Seen> {
    Some(match v {
        Value::String(_) => Seen::String,
        Value::Number(_) => Seen::Number,
        Value::Date(_) => Seen::Date,
        Value::Bool(_) => Seen::Bool,
        Value::Null => Seen::Null,
        Value::Undefined => Seen::Undefined,
        _ => {
            let r = as_ref(v)?;
            if app.model().obj(r.obj).kind != ObjKind::Document {
                return None;
            }
            Seen::DocumentRef
        }
    })
}

fn observed_string_field(def: &crate::model::ObjDef, fd: &crate::model::FieldDef) -> bool {
    match fd.std {
        Some(StdAttr::Code) => def.behavior.code_type == CodeType::String,
        None => fd.types.atoms == [TypeAtom::String],
        _ => false,
    }
}

fn observed_number_field(fd: &crate::model::FieldDef) -> bool {
    fd.std.is_none()
        && matches!(
            fd.types.atoms.as_slice(),
            [TypeAtom::Date] | [TypeAtom::Uuid]
        )
}

fn poisoned_error(ex: &mut Execution, app: &Application) -> bsl_vm::CallError {
    let txn = CallTxn::of_call(ex);
    match read_view(ex, txn.as_deref(), app) {
        Err(e) => e,
        Ok(_) => internal("the transaction is not poisoned").into(),
    }
}

pub(crate) fn selectable(kind: ObjKind) -> bool {
    kind.is_reference() && kind != ObjKind::Enum
}
