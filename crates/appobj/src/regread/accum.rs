use super::{AccumSet, FIELD_BASE, Movements, Reg, template_member, type_of};
use crate::Application;
use crate::events::{self, Event};
use crate::model::{AccumRegType, FieldDef, FieldRole, ObjId, ObjKind, StdAttr};
use crate::objects::ObjectInstance;
use crate::read_budget as budget;
use crate::row_check::{self, RowRights};
use crate::session::{call_ctx, internal};
use crate::totals::TotalsPlan;
use crate::txn::{CallTxn, Commit};
use crate::types::Category;
use crate::values::field::{default_of, to_field};
use crate::values::refs::{RefValue, as_ref};
use bsl_prim::{BslDate, Str, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    RetainedMemory, TypeId, Value,
};
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::storage::{FieldId, IndexId, TableId};
use ibschema::store::{Direction, RowHandle, StoreResult};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ops::Bound;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct SetState {
    pub(super) modified: Cell<bool>,
    pub(super) selected: Cell<bool>,
    pub(super) after_rollback: Cell<AfterRollback>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum AfterRollback {
    #[default]
    No,
    NewWritten,
    Refused,
}

impl SetState {
    pub(super) fn changed(&self) {
        self.modified.set(true);
    }

    pub(super) fn read(&self) {
        self.modified.set(false);
    }
}

pub(crate) struct AccumRecord {
    app: Arc<Application>,
    obj: ObjId,
    ty: TypeId,
    cols: Rc<Vec<(usize, String)>>,
    cells: RefCell<Vec<Value>>,
    new: Cell<bool>,
    state: Rc<SetState>,
}

impl AccumRecord {
    pub(super) fn new(
        ex: &mut Execution,
        set: &AccumSet,
        values: Vec<Value>,
        new: bool,
    ) -> CallResult<Rc<AccumRecord>> {
        let bytes = values.iter().fold(
            budget::rc_size::<AccumRecord>().saturating_add(budget::slots::<Value>(values.len())),
            |n, v| n.saturating_add(budget::value_heap(v)),
        );
        budget::reserve(ex, bytes)?;
        Ok(Rc::new(AccumRecord {
            app: set.app.clone(),
            obj: set.obj,
            ty: type_of(&set.app, set.obj, Category::Record)?,
            cols: set.cols.clone(),
            cells: RefCell::new(values),
            new: Cell::new(new),
            state: set.state.clone(),
        }))
    }

    pub(super) fn blank(ex: &mut Execution, set: &AccumSet) -> CallResult<Vec<Value>> {
        let def = set.app.model().obj(set.obj);
        let mut out = Vec::with_capacity(set.cols.len());
        for (i, _) in set.cols.iter() {
            ex.charge(1)?;
            let f = def
                .fields
                .get(*i)
                .ok_or_else(|| internal("a field of the register"))?;
            out.push(match f.std {
                Some(StdAttr::Period) => Value::Date(BslDate::EMPTY),
                Some(StdAttr::Active) => Value::Bool(true),
                Some(StdAttr::RecordType) => {
                    bsl_stdlib::api::system_enum_value("ВидДвиженияНакопления", "Приход")
                        .unwrap_or(Value::Undefined)
                }
                Some(StdAttr::Recorder) if f.types.single().is_none() => Value::Undefined,
                _ => default_of(&set.app, f)?,
            });
        }
        Ok(out)
    }

    pub(super) fn is_new(&self) -> bool {
        self.new.get()
    }

    fn stamp(
        &self,
        def: &crate::model::ObjDef,
        cols: &[(usize, String)],
        line: usize,
        recorder: &Value,
    ) {
        let mut cells = self.cells.borrow_mut();
        for ((i, _), cell) in cols.iter().zip(cells.iter_mut()) {
            match def.fields.get(*i).and_then(|f| f.std) {
                Some(StdAttr::Recorder) => *cell = recorder.clone(),
                Some(StdAttr::LineNumber) => {
                    *cell = Value::from(i64::try_from(line).unwrap_or(i64::MAX))
                }
                _ => {}
            }
        }
        self.new.set(false);
    }

    pub(super) fn values(&self) -> Vec<Value> {
        self.cells.borrow().clone()
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented("РегистрНакопленияЗапись", member)
    }

    fn field(&self, col: usize) -> Result<(&FieldDef, &str), HostError> {
        let (i, name) = self
            .cols
            .get(col)
            .ok_or_else(|| internal("a column of a record"))?;
        let f = self
            .app
            .model()
            .obj(self.obj)
            .fields
            .get(*i)
            .ok_or_else(|| internal("a field of the register"))?;
        Ok((f, name.as_str()))
    }

    fn column(&self, ex: &Execution, m: MemberId) -> Result<usize, HostError> {
        if m.0 >= FIELD_BASE {
            return usize::try_from(m.0 - FIELD_BASE)
                .ok()
                .filter(|i| *i < self.cols.len())
                .ok_or_else(|| internal("unknown field of a record"));
        }
        let Some((false, ru)) = template_member(ex, self.ty, m) else {
            let name = template_member(ex, self.ty, m)
                .map_or_else(|| m.0.to_string(), |n| n.1.to_string());
            return Err(self.refuse(&name));
        };
        self.cols
            .iter()
            .position(|(_, n)| fold_name(n) == fold_name(ru))
            .ok_or_else(|| crate::meta::no_field(ru))
    }

    fn read(&self, col: usize) -> CallResult<Value> {
        let (f, name) = self.field(col)?;
        let v = self
            .cells
            .borrow()
            .get(col)
            .cloned()
            .ok_or_else(|| internal("a cell of a record"))?;
        let unread = match f.std {
            Some(StdAttr::Recorder) => false,
            Some(StdAttr::RecordType) => matches!(v, Value::Undefined),
            _ => false,
        };
        if unread {
            return Err(self.refuse(&format!("{name}: новая запись")).into());
        }
        Ok(v)
    }

    fn assign(&self, ex: &mut Execution, col: usize, v: Value) -> CallResult<()> {
        let (f, name) = self.field(col)?;
        let cast = match f.std {
            Some(StdAttr::LineNumber) => {
                return Err(self.refuse(&format!("{name} (запись)")).into());
            }
            Some(StdAttr::RecordType) => {
                let kind = platform_catalog::catalog().find_type("ВидДвиженияНакопления");
                match bsl_stdlib::enums::as_enum_value(&v) {
                    Some(e) if Some(e.type_idx()) == kind => v,
                    _ => bsl_stdlib::api::system_enum_value("ВидДвиженияНакопления", "Приход")
                        .ok_or_else(|| internal("no kind of a movement"))?,
                }
            }
            _ => crate::values::typedesc::cast_to_field(&self.app, ex, f, v)?,
        };
        budget::reserve(ex, budget::value_heap(&cast))?;
        if let Some(slot) = self.cells.borrow_mut().get_mut(col) {
            *slot = cast;
        }
        self.state.changed();
        Ok(())
    }
}

impl HostObject for AccumRecord {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        let cells = self.cells.borrow();
        visit.bytes(budget::slots::<Value>(cells.capacity()))?;
        for v in cells.iter() {
            visit.value(v)?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let col = self.column(ex, m)?;
        self.read(col)
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let col = self.column(ex, m)?;
        self.assign(ex, col, v)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if template_member(ex, self.ty, m) == Some((true, "МоментВремени"))
            && args.is_empty()
            && let Some(v) = crate::recordset::record_moment(ex, self)?
        {
            return Ok(v);
        }
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refuse(&name).into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let wanted = fold_name(name);
        let i = self.cols.iter().position(|(_, n)| fold_name(n) == wanted)?;
        FIELD_BASE.checked_add(u32::try_from(i).ok()?).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let i = usize::try_from(m.0.checked_sub(FIELD_BASE)?).ok()?;
        let (f, _) = self.field(i).ok()?;
        Some(MemberKind::Property {
            readable: true,
            writable: f.std != Some(StdAttr::LineNumber),
        })
    }

    fn property_names(&self, ex: &mut Execution, retained: u64) -> CallResult<Option<Vec<Str>>> {
        let bytes = self
            .cols
            .iter()
            .fold(budget::slots::<Str>(self.cols.len()), |n, (_, name)| {
                n.saturating_add((name.len() as u64).saturating_mul(2).saturating_add(64))
            });
        budget::reserve(ex, retained.saturating_add(bytes))?;
        Ok(Some(
            self.cols
                .iter()
                .map(|(_, name)| Str::from(name.as_str()))
                .collect(),
        ))
    }
}

struct Layout<'a> {
    app: &'a Application,
    obj: ObjId,
    table: TableId,
    ti: &'a ibschema::storage::TableInfo,
    fields: &'a [Option<FieldId>],
    by_recorder: IndexId,
    area: Vec<FieldValue>,
    dim_hash: Option<ibschema::storage::FieldId>,
}

impl Layout<'_> {
    fn number_after(
        &self,
        def: &crate::model::ObjDef,
        found: &[(RowHandle, Row)],
        rows: &mut [Row],
    ) -> Result<(), HostError> {
        let at = |std: StdAttr| {
            let i = def.fields.iter().position(|f| f.std == Some(std))?;
            Some(usize::from(self.fields.get(i).copied().flatten()?.0))
        };
        let (Some(line), Some(active)) = (at(StdAttr::LineNumber), at(StdAttr::Active)) else {
            return Err(refuse_write("регистр без номера строки"));
        };
        let Some((_, last)) = found.last() else {
            return Ok(());
        };
        let mut n = match last.get(line) {
            Some(FieldValue::Number(n)) => query_ir::convert::number_to_q(n),
            _ => return Err(refuse_write("номер строки записанного движения")),
        };
        for (i, row) in rows.iter_mut().enumerate() {
            if row.get(active) != last.get(active) {
                return Err(other_activity(self.app, def, i + 1));
            }
            n = n.add(&bsl_prim::Number::one());
            let stored = query_ir::convert::number_from_q(&n)
                .ok_or_else(|| refuse_write("номер строки движения"))?;
            if let Some(slot) = row.get_mut(line) {
                *slot = FieldValue::Number(stored);
            }
        }
        Ok(())
    }
}

fn refuse_write(what: &str) -> HostError {
    HostError::not_implemented(
        "РегистрНакопленияНаборЗаписей",
        &format!("Записать: {what}"),
    )
}

fn layout<'a>(
    ex: &mut Execution,
    app: &'a Arc<Application>,
    obj: ObjId,
    privileged: bool,
) -> CallResult<Layout<'a>> {
    Reg::new(app, obj, "Записать").check_shape_with(true, false)?;
    let def = app.model().obj(obj);
    if def.behavior.register_type == Some(AccumRegType::Turnovers)
        && def
            .fields
            .iter()
            .any(|f| f.std == Some(StdAttr::RecordType))
    {
        return Err(refuse_write("регистр оборотов").into());
    }
    if let Some(why) = crate::extensions::write_refusal(app, def, "RecordSet") {
        return Err(refuse_write(&why).into());
    }
    if crate::history::kept(app, obj) {
        return Err(refuse_write("история данных регистра").into());
    }
    if app.options().read_only_scope.is_some() {
        return Err(refuse_write("приложение только для чтения (read_scope)").into());
    }
    if !past_rights(ex, privileged) {
        match crate::write::data_write_by_rows(ex, app, def.md, &["Update"])? {
            crate::write::DataWrite::NoUsers
            | crate::write::DataWrite::Privileged
            | crate::write::DataWrite::Allowed => {}
            crate::write::DataWrite::Denied => {
                return Err(crate::rights::access_violation().into());
            }
        }
    }
    if !past_rights(ex, privileged) && !ex.effective_flags().privileged {
        crate::write::plans_read(ex, app, obj, true)?;
    }
    let st = app
        .model()
        .storage_of(obj)
        .ok_or_else(|| internal("the register has no storage"))?;
    let ti = app
        .store()
        .storage()
        .try_table(st.main)
        .ok_or_else(|| internal("no main table of the register"))?;
    let area = super::acc::area_of(app, ti, "разделённые данные")?;
    let recorder = def
        .fields
        .iter()
        .position(|f| f.std == Some(StdAttr::Recorder))
        .and_then(|i| st.fields.get(i).copied().flatten())
        .ok_or_else(|| internal("a register without a recorder"))?;
    let pos = ti
        .indexes
        .iter()
        .position(|ix| {
            ix.unique && ix.prefix == area.len() && ix.fields.get(ix.prefix) == Some(&recorder)
        })
        .ok_or_else(|| refuse_write("нет уникального индекса регистратора"))?;
    Ok(Layout {
        app,
        obj,
        table: st.main,
        ti,
        fields: &st.fields,
        by_recorder: IndexId::Named(u16::try_from(pos).map_err(|_| internal("index number"))?),
        area,
        dim_hash: ti.field_by_std(ibschema::names::StdField::DimHash),
    })
}

fn past_rights(ex: &mut Execution, privileged: bool) -> bool {
    privileged && !ex.effective_flags().safe_mode && call_ctx(ex).is_some()
}

fn posts_privileged(app: &Application, posting: bool, r: RefValue) -> bool {
    posting && app.model().obj(r.obj).behavior.post_in_privileged_mode
}

struct SetRights {
    update: Option<RowRights>,
    read: Option<RowRights>,
}

impl SetRights {
    fn of(
        ex: &mut Execution,
        app: &Application,
        obj: ObjId,
        privileged: bool,
    ) -> Result<SetRights, HostError> {
        let past = past_rights(ex, privileged);
        let md = app.model().obj(obj).md;
        let mut asked = |right| {
            if past {
                return Ok(None);
            }
            RowRights::of(ex, app, md, &[right])
        };
        Ok(SetRights {
            update: asked("Update")?,
            read: asked("Read")?,
        })
    }

    fn before(
        &self,
        w: &dyn ibschema::store::ReadTxn,
        table: TableId,
        change: &Rewrite,
        stay: &[Row],
    ) -> Result<(), HostError> {
        row_check::admit(self.update.as_ref(), w, table, &change.removed)?;
        row_check::admit(self.read.as_ref(), w, table, &change.removed)?;
        row_check::admit(self.read.as_ref(), w, table, stay)
    }
}

fn rows_of(
    ex: &mut Execution,
    lay: &Layout<'_>,
    set: &AccumSet,
    r: RefValue,
) -> CallResult<Vec<Row>> {
    let app = lay.app;
    let def = app.model().obj(lay.obj);
    let mut hints: Vec<Option<&FieldDef>> = vec![None; lay.ti.fields.len()];
    for (f, fid) in def.fields.iter().zip(lay.fields) {
        if let Some(slot) = fid.and_then(|fid| hints.get_mut(usize::from(fid.0))) {
            *slot = Some(f);
        }
    }
    let recorder = crate::values::refs::ref_value(app, r)?;
    let receipt = bsl_stdlib::api::system_enum_value("ВидДвиженияНакопления", "Приход");
    let expense = bsl_stdlib::api::system_enum_value("ВидДвиженияНакопления", "Расход");
    let records: Vec<Rc<AccumRecord>> = set.records.borrow().clone();
    let mut hashed = None;
    if !records.is_empty() {
        crate::totals::dim_hash::no_strings(app, def, false)?;
        if let Some(field) = lay.dim_hash {
            let dims = crate::totals::dim_hash::dims(app, def)?
                .ok_or_else(|| refuse_write("хеш измерений в движениях без хеша в итогах"))?;
            hashed = Some((field, dims));
        }
    }
    let mut rows = Vec::with_capacity(records.len());
    let mut active = None;
    for (n, record) in records.iter().enumerate() {
        ex.charge(1)?;
        let values = record.values();
        let mut row = crate::predefined::blank_row(app, lay.ti, &hints);
        for (s, v) in lay.ti.separators.iter().zip(&lay.area) {
            if let Some(slot) = row.get_mut(usize::from(s.field.0)) {
                *slot = v.clone();
            }
        }
        for ((i, name), v) in set.cols.iter().zip(values) {
            let f = def
                .fields
                .get(*i)
                .ok_or_else(|| internal("a field of the register"))?;
            let stored = match f.std {
                Some(StdAttr::Recorder) => to_field(app, f, &recorder)?,
                Some(StdAttr::LineNumber) => {
                    let line = i64::try_from(n + 1).map_err(|_| internal("a line number"))?;
                    to_field(app, f, &Value::from(line))?
                }
                Some(StdAttr::Period) => match v {
                    Value::Date(d) if d != BslDate::EMPTY => to_field(app, f, &v)?,
                    _ => return Err(empty_period(app, def, n + 1).into()),
                },
                Some(StdAttr::Active) => match v {
                    Value::Bool(b) if *active.get_or_insert(b) == b => FieldValue::Bool(b),
                    Value::Bool(_) => return Err(other_activity(app, def, n + 1).into()),
                    _ => return Err(refuse_write("Активность записи не Булево").into()),
                },
                Some(StdAttr::RecordType) => {
                    let kind = if receipt.as_ref().is_some_and(|x| same_enum(x, &v)) {
                        0
                    } else if expense.as_ref().is_some_and(|x| same_enum(x, &v)) {
                        1
                    } else {
                        return Err(refuse_write(&format!("{name}: вид движения не задан")).into());
                    };
                    to_field(app, f, &Value::from(kind))?
                }
                _ => to_field(app, f, &v)?,
            };
            let fid = lay
                .fields
                .get(*i)
                .copied()
                .flatten()
                .ok_or_else(|| refuse_write(&format!("поле {name} не хранится")))?;
            if let Some(slot) = row.get_mut(usize::from(fid.0)) {
                *slot = stored;
            }
        }
        if let Some((field, hashed)) = &hashed {
            let dims: Vec<FieldValue> = def
                .fields
                .iter()
                .zip(lay.fields)
                .filter(|(f, _)| f.role == FieldRole::Dimension && f.md.is_some())
                .map(|(_, fid)| {
                    fid.and_then(|f| row.get(usize::from(f.0)).cloned())
                        .unwrap_or(FieldValue::Null)
                })
                .collect();
            let hash = crate::totals::dim_hash::value(&def.name, hashed, &dims)?;
            if let Some(slot) = row.get_mut(usize::from(field.0)) {
                *slot = hash;
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

fn same_enum(a: &Value, b: &Value) -> bool {
    match (
        bsl_stdlib::enums::as_enum_value(a),
        bsl_stdlib::enums::as_enum_value(b),
    ) {
        (Some(x), Some(y)) => x.type_idx() == y.type_idx() && x.name_en() == y.name_en(),
        _ => false,
    }
}

fn store(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<CallTxn>,
    set: &AccumSet,
    r: RefValue,
    posting: bool,
) -> CallResult<()> {
    let privileged = posts_privileged(app, posting, r);
    store_as(ex, app, txn, set, r, privileged, Kept::Same)
}

fn store_as(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<CallTxn>,
    set: &AccumSet,
    r: RefValue,
    privileged: bool,
    kept: Kept,
) -> CallResult<()> {
    if set.lock_for_change.get() && !crate::data_lock::managed_locks(app, txn) {
        return Err(
            refuse_write("БлокироватьДляИзменения в автоматическом режиме блокировок").into(),
        );
    }
    let has_events = set.has_events();
    let replacing = bsl_vm::Place::temp(Value::Bool(kept != Kept::All));
    if has_events {
        set.events(ex, Event::BeforeWrite, &replacing)?;
    }
    let lay = layout(ex, app, set.obj, privileged)?;
    let rights = SetRights::of(ex, app, set.obj, privileged)?;
    let rows = rows_of(ex, &lay, set, r)?;
    let before = replace(ex, app, txn, &lay, &rights, rows, r, kept)?;
    let def = app.model().obj(set.obj);
    let recorder = crate::values::refs::ref_value(app, r)?;
    for (n, record) in set.records.borrow().iter().enumerate() {
        record.stamp(def, &set.cols, before + n + 1, &recorder);
    }
    if has_events {
        set.state.modified.set(false);
        set.events(ex, Event::OnWrite, &replacing)?;
        set.state.modified.set(false);
    }
    Ok(())
}

fn empty(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<CallTxn>,
    set: &AccumSet,
    r: RefValue,
    privileged: bool,
) -> CallResult<()> {
    set.records.borrow_mut().clear();
    set.state.changed();
    store_as(ex, app, txn, set, r, privileged, Kept::Same)?;
    set.state.modified.set(false);
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kept {
    Nothing,
    All,
    Same,
}

pub(super) fn same_row(a: &Row, b: &Row) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (FieldValue::Number(m), FieldValue::Number(n)) => m.eq_value(n),
            _ => x == y,
        })
}

pub(crate) fn remove_records(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<CallTxn>,
    reg: ObjId,
    r: RefValue,
    privileged: bool,
) -> CallResult<()> {
    if app.model().obj(reg).kind == ObjKind::InformationRegister {
        let recorder = crate::values::refs::ref_value(app, r)?;
        return crate::recordset::remove_by_recorder(ex, app, reg, recorder, privileged);
    }
    if app.model().obj(reg).kind == ObjKind::AccountingRegister {
        return super::acc::remove_records(ex, app, txn, reg, r);
    }
    if set_has_handlers(app, reg) {
        let v = AccumSet::create(ex, app, reg, super::Recorder::Of(r), Rc::default())?;
        let set = set_of(&v).ok_or_else(|| internal("an accumulation set"))?;
        return empty(ex, app, txn, set, r, privileged);
    }
    let lay = layout(ex, app, reg, privileged)?;
    let rights = SetRights::of(ex, app, reg, privileged)?;
    replace(ex, app, txn, &lay, &rights, Vec::new(), r, Kept::Nothing)?;
    Ok(())
}

pub(crate) fn set_has_handlers(app: &Application, reg: ObjId) -> bool {
    app.modules().record_set_module(reg).is_some()
        || events::has_write_subscriptions(app, app.model().obj(reg), "RecordSet")
}

pub(crate) fn remove_own_records(
    ex: &mut Execution,
    inst: &ObjectInstance,
    txn: &Rc<CallTxn>,
    reg: ObjId,
    r: RefValue,
    privileged: bool,
) -> CallResult<()> {
    let app = inst.app.clone();
    let kind = app.model().obj(reg).kind;
    if !matches!(
        kind,
        ObjKind::AccumulationRegister | ObjKind::AccountingRegister
    ) || !set_has_handlers(&app, reg)
    {
        return remove_records(ex, &app, txn, reg, r, privileged);
    }
    let movements = inst.movements_of(ex)?;
    let m = movements_of(&movements)?;
    let i = m
        .registers
        .iter()
        .position(|o| *o == reg)
        .ok_or_else(|| internal("a register out of the movements"))?;
    let v = m.set_of(ex, i)?;
    if let Some(set) = super::acc::of(&v) {
        set.begin_posting(r)?;
        return super::acc::empty(ex, &app, txn, set, r);
    }
    let set = set_of(&v).ok_or_else(|| internal("an accumulation set"))?;
    set.recorder.set(Some(r));
    empty(ex, &app, txn, set, r, privileged)
}

pub(crate) fn undoing_begin(
    ex: &mut Execution,
    inst: &ObjectInstance,
    r: RefValue,
) -> CallResult<Value> {
    let movements = inst.movements_of(ex)?;
    posting_begin(ex, inst, &movements, r, false)?;
    Ok(movements)
}

pub(crate) fn undoing_finish(inst: &ObjectInstance) -> CallResult<()> {
    let Some(movements) = inst.state.borrow().movements.clone() else {
        return Ok(());
    };
    let m = movements_of(&movements)?;
    m.written.borrow_mut().clear();
    empty_in_memory(m);
    Ok(())
}

pub(crate) fn undoing_unselect(inst: &ObjectInstance) -> CallResult<()> {
    let Some(movements) = inst.state.borrow().movements.clone() else {
        return Ok(());
    };
    let m = movements_of(&movements)?;
    if inst
        .app
        .model()
        .obj(inst.obj)
        .behavior
        .register_records_writing
        == crate::model::RecordsWriting::WriteSelected
    {
        unselect(&m.sets.borrow());
    }
    Ok(())
}

pub(crate) fn movements_failed(inst: &ObjectInstance) -> CallResult<()> {
    let Some(movements) = inst.state.borrow().movements.clone() else {
        return Ok(());
    };
    let m = movements_of(&movements)?;
    m.written.borrow_mut().clear();
    empty_in_memory(m);
    if m.app.model().obj(m.doc).behavior.register_records_writing
        != crate::model::RecordsWriting::WriteModified
    {
        unselect(&m.sets.borrow());
    }
    Ok(())
}

fn unselect(sets: &[Option<Value>]) {
    for v in sets.iter().flatten() {
        if let Some(set) = super::acc::of(v) {
            set.select(false);
        } else if let Some(set) = set_of(v) {
            set.state.selected.set(false);
        } else {
            crate::recordset::movements_select(v, false);
        }
    }
}

fn empty_period(app: &Application, def: &crate::model::ObjDef, line: usize) -> HostError {
    let reg = crate::types::synonym(&def.synonym, &def.name, &app.model().lang_code);
    let text = format!(
        "Запись не верна! Период не может быть пустым! (Регистр накопления: {reg}; Номер строки: {line})"
    );
    HostError::text(&text, &text)
}

fn other_activity(app: &Application, def: &crate::model::ObjDef, line: usize) -> HostError {
    let reg = crate::types::synonym(&def.synonym, &def.name, &app.model().lang_code);
    let text = format!(
        "Запись не верна! Не совпадает активность записей (Регистр накопления: {reg}; Номер строки: {line})"
    );
    HostError::text(&text, &text)
}

#[allow(clippy::too_many_arguments)]
fn replace(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<CallTxn>,
    lay: &Layout<'_>,
    rights: &SetRights,
    mut rows: Vec<Row>,
    r: RefValue,
    kept: Kept,
) -> CallResult<usize> {
    let reg = lay.obj;
    let def = app.model().obj(reg);
    let recorder_field = def
        .fields
        .iter()
        .find(|f| f.std == Some(StdAttr::Recorder))
        .ok_or_else(|| internal("a register without a recorder"))?;
    let mut key = lay.area.clone();
    let recorder = to_field(
        app,
        recorder_field,
        &crate::values::refs::ref_value(app, r)?,
    )?;
    key.push(recorder.clone());
    let bytes = rows
        .iter()
        .fold(0u64, |n, row| n.saturating_add(budget::stored_row(row)));
    budget::reserve(ex, bytes.saturating_mul(2))?;
    if crate::data_lock::lock_for_write(app, txn, def).is_err() {
        return Err(crate::data_lock::conflict().into());
    }
    let registration = crate::changes::of_records(ex, app, reg)?;
    let change_key = match &registration {
        Some(g) => g.changes.key_recorder(&recorder)?,
        None => Vec::new(),
    };
    let written = txn.with_write(
        &**app,
        |w| -> StoreResult<Result<(TotalsPlan, usize), HostError>> {
            let found = w
                .range(
                    lay.table,
                    lay.by_recorder,
                    Bound::Included(key.as_slice()),
                    Bound::Included(key.as_slice()),
                    Direction::Forward,
                )?
                .collect::<StoreResult<Vec<(RowHandle, Row)>>>()?;
            let mut before = 0;
            let asked = rights.read.is_some();
            let stay: Vec<Row> = match kept {
                _ if !asked => Vec::new(),
                Kept::Nothing => Vec::new(),
                Kept::All => found.iter().map(|(_, row)| row.clone()).collect(),
                Kept::Same => (found.iter().zip(&rows))
                    .filter(|((_, old), new)| same_row(old, new))
                    .map(|((_, old), _)| old.clone())
                    .collect(),
            };
            let change = match kept {
                Kept::Nothing => Rewrite::of(found, &[]),
                Kept::All => {
                    before = found.len();
                    if let Err(e) = lay.number_after(def, &found, &mut rows) {
                        return Ok(Err(e));
                    }
                    Rewrite {
                        deleted: Vec::new(),
                        removed: Vec::new(),
                        added: std::mem::take(&mut rows),
                        over: false,
                    }
                }
                Kept::Same => Rewrite::of(found, &rows),
            };
            let plan = match totals(app, &*w, reg, &change) {
                Ok(p) => p,
                Err(e) => return Ok(Err(e)),
            };
            if let Err(e) = rights.before(&*w, lay.table, &change, &stay) {
                return Ok(Err(e));
            }
            change.write(w, lay.table)?;
            if let Err(e) = row_check::admit(rights.update.as_ref(), &*w, lay.table, &change.added)
            {
                return Ok(Err(e));
            }
            if let Some(g) = &registration {
                let nodes = g.nodes(&*w)?;
                g.apply(w, &nodes, &change_key)?;
            }
            Ok(Ok((plan, before)))
        },
    );
    let (plan, before) = written.map_err(|e| e.call_error(ex))??;
    crate::totals::apply(txn, app, &plan).map_err(|e| e.call_error(ex))?;
    crate::commit_guard::guard(app, txn, reg);
    Ok(before)
}

struct Rewrite {
    deleted: Vec<RowHandle>,
    removed: Vec<Row>,
    added: Vec<Row>,
    over: bool,
}

impl Rewrite {
    fn of(found: Vec<(RowHandle, Row)>, set: &[Row]) -> Rewrite {
        let mut out = Rewrite {
            deleted: Vec::new(),
            removed: Vec::new(),
            added: Vec::new(),
            over: !found.is_empty() && !set.is_empty(),
        };
        let mut same = Vec::with_capacity(found.len());
        for (i, (h, old)) in found.into_iter().enumerate() {
            let kept = set.get(i).is_some_and(|new| same_row(&old, new));
            same.push(kept);
            if !kept {
                out.deleted.push(h);
                out.removed.push(old);
            }
        }
        for (i, new) in set.iter().enumerate() {
            if !same.get(i).copied().unwrap_or(false) {
                out.added.push(new.clone());
            }
        }
        out
    }

    fn write(&self, w: &mut dyn ibschema::store::WriteTxn, table: TableId) -> StoreResult<()> {
        for h in &self.deleted {
            w.delete(table, *h)?;
        }
        for row in &self.added {
            w.insert(table, row)?;
        }
        Ok(())
    }
}

fn totals(
    app: &Application,
    view: &dyn ibschema::store::ReadTxn,
    reg: ObjId,
    change: &Rewrite,
) -> Result<TotalsPlan, HostError> {
    if change.removed.is_empty() && change.added.is_empty() {
        return Ok(TotalsPlan::default());
    }
    let of = |rows: &[Row]| {
        rows.iter()
            .map(|row| crate::totals::Movement::of_row(app, reg, row))
            .collect::<Result<Vec<_>, HostError>>()
    };
    let (removed, added) = (of(&change.removed)?, of(&change.added)?);
    let ch = crate::totals::Change {
        reg,
        removed: &removed,
        added: &added,
        over: change.over,
    };
    crate::totals::plan(app, view, &ch)
}

fn movements_recorder(set: &AccumSet) -> CallResult<RefValue> {
    let Some(r) = set.recorder.get() else {
        return Err(refuse_write("набор нового документа").into());
    };
    let item = &set.filter.item;
    if !item.used.get() || as_ref(&item.value.borrow()) != Some(r) {
        return Err(refuse_write("отбор изменён").into());
    }
    if set.read.get() && set.read_for.get() != Some(r) {
        return Err(refuse_write("набор прочитан по другому отбору").into());
    }
    Ok(r)
}

fn manager_recorder(set: &AccumSet) -> CallResult<RefValue> {
    let item = &set.filter.item;
    let r = as_ref(&item.value.borrow()).filter(|r| item.used.get() && !r.is_empty());
    r.ok_or_else(|| {
        let app = &set.app;
        let def = app.model().obj(set.obj);
        let reg = crate::types::synonym(&def.synonym, &def.name, &app.model().lang_code);
        let text = format!(
            "Ошибка записи! Не установлен отбор по регистратору (Регистр накопления: {reg})"
        );
        HostError::text(&text, &text).into()
    })
}

pub(super) fn write_set(ex: &mut Execution, set: &AccumSet, args: &[Arg]) -> CallResult<()> {
    let kept = match crate::meta::arg_value(ex, args, 0)? {
        Value::Undefined => Kept::Same,
        v @ (Value::Bool(_) | Value::Number(_) | Value::String(_)) => {
            if bsl_vm::ops::to_bool(ex, &v)? {
                Kept::Same
            } else {
                Kept::All
            }
        }
        _ => return Err(refuse_write("параметр Замещать не Булево").into()),
    };
    let r = if set.doc.is_some() {
        movements_recorder(set)?
    } else {
        manager_recorder(set)?
    };
    let app = set.app.clone();
    let txn =
        CallTxn::of_call(ex).ok_or_else(|| internal("the write of a record set outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    let modified = set.state.modified.get();
    txn.begin();
    let posting = set.doc.is_some() && set.posting.get();
    let privileged = posts_privileged(&app, posting, r);
    let written = store_as(ex, &app, &txn, set, r, privileged, kept).and_then(|()| {
        if posting {
            Ok(())
        } else {
            crate::event_log::records_written(ex, &app, set.obj, Some(r))
        }
    });
    let ended = match written {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    if matches!(ended, Ok(Commit::Committed | Commit::Inner)) {
        set.state.read();
        if kept == Kept::All {
            set.records.borrow_mut().clear();
        }
        if set.doc.is_none() {
            let state = set.state.clone();
            txn.on_rollback(move || state.after_rollback.set(AfterRollback::Refused));
        }
    } else {
        set.state.modified.set(modified);
    }
    ended.map(|_| ())
}

pub(crate) fn movements_unposted(
    ex: &mut Execution,
    inst: &ObjectInstance,
    txn: &CallTxn,
) -> CallResult<()> {
    let movements = inst.movements_of(ex)?;
    let m = movements_of(&movements)?;
    let states: Vec<Rc<SetState>> = m
        .sets
        .borrow()
        .iter()
        .flatten()
        .filter_map(|v| set_of(v).map(|s| s.state.clone()))
        .collect();
    txn.on_rollback(move || {
        for s in states {
            s.after_rollback.set(AfterRollback::Refused);
        }
    });
    Ok(())
}

pub(crate) fn movements_modified(movements: &Value) -> Option<bool> {
    let m = movements
        .as_object()?
        .as_any()
        .downcast_ref::<super::Movements>()?;
    let mut modified = false;
    for v in m.sets.borrow().iter().flatten() {
        modified |= flags(v)?.modified;
    }
    Some(modified)
}

struct Flags {
    selected: bool,
    modified: bool,
}

fn flags(v: &Value) -> Option<Flags> {
    if let Some(s) = set_of(v) {
        return Some(Flags {
            selected: s.state.selected.get(),
            modified: s.state.modified.get(),
        });
    }
    if let Some(s) = super::acc::of(v) {
        return Some(Flags {
            selected: s.selected(),
            modified: s.modified(),
        });
    }
    let (_, selected, modified, _) = crate::recordset::movements_flags(v)?;
    Some(Flags { selected, modified })
}

fn set_of(v: &Value) -> Option<&AccumSet> {
    v.as_object()?.as_any().downcast_ref::<AccumSet>()
}

fn bind(ex: &mut Execution, app: &Application, m: &Movements, r: RefValue) -> CallResult<()> {
    m.r.set(Some(r));
    let value = crate::values::refs::ref_value(app, r)?;
    let sets: Vec<Value> = m.sets.borrow().iter().flatten().cloned().collect();
    for v in &sets {
        if let Some(set) = super::acc::of(v) {
            set.begin_posting(r)?;
        } else if let Some(set) = set_of(v) {
            set.recorder.set(Some(r));
            *set.filter.item.value.borrow_mut() = value.clone();
        } else {
            crate::recordset::fix_recorder(ex, v, value.clone())?;
        }
    }
    Ok(())
}

pub(crate) fn write_movements(
    ex: &mut Execution,
    inst: &ObjectInstance,
    r: RefValue,
) -> CallResult<Vec<Value>> {
    let Some(movements) = inst.state.borrow().movements.clone() else {
        return Ok(Vec::new());
    };
    let m = movements_of(&movements)?;
    bind(ex, &inst.app, m, r)?;
    write_by_rule(ex, m, false, false)?;
    Ok(std::mem::take(&mut *m.written.borrow_mut()))
}

pub(crate) fn movements_written(inst: &ObjectInstance, r: RefValue) -> CallResult<()> {
    let Some(movements) = inst.state.borrow().movements.clone() else {
        return Ok(());
    };
    let Some(m) = movements
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<Movements>())
    else {
        return Err(internal("the movements of a document").into());
    };
    m.r.set(Some(r));
    let value = crate::values::refs::ref_value(&inst.app, r)?;
    for v in m.sets.borrow().iter().flatten() {
        let Some(set) = set_of(v) else { continue };
        set.recorder.set(Some(r));
        *set.filter.item.value.borrow_mut() = value.clone();
    }
    Ok(())
}

pub(crate) fn movements_after_rollback(
    inst: &ObjectInstance,
    txn: &CallTxn,
    sets: &[Value],
    not_write: bool,
) -> CallResult<()> {
    let was_new = inst
        .state
        .borrow()
        .written
        .as_ref()
        .is_some_and(|w| w.was_new);
    let Some(movements) = inst.state.borrow().movements.clone() else {
        return Ok(());
    };
    let m = movements_of(&movements)?;
    let mut states = Vec::new();
    let accounting: Vec<Value> = m
        .sets
        .borrow()
        .iter()
        .flatten()
        .filter(|v| super::acc::of(v).is_some())
        .cloned()
        .collect();
    if !accounting.is_empty() {
        txn.on_rollback(move || {
            for v in &accounting {
                if let Some(s) = super::acc::of(v) {
                    s.close();
                }
            }
        });
    }
    for v in m.sets.borrow().iter().flatten() {
        let Some(set) = set_of(v) else { continue };
        let written = sets
            .iter()
            .any(|w| set_of(w).is_some_and(|s| std::ptr::eq(s, set)));
        let after = if written && !not_write {
            AfterRollback::NewWritten
        } else {
            AfterRollback::Refused
        };
        states.push((set.state.clone(), after));
    }
    let later = was_new.then(|| m.after_rollback.clone());
    txn.on_rollback(move || {
        for (state, after) in states {
            if state.after_rollback.get() != AfterRollback::Refused {
                state.after_rollback.set(after);
            }
        }
        if let Some(later) = later {
            later.set(true);
        }
    });
    Ok(())
}

pub(crate) fn movements_failed_new(inst: &ObjectInstance, txn: &CallTxn) -> CallResult<()> {
    let Some(movements) = inst.state.borrow().movements.clone() else {
        return Ok(());
    };
    let m = movements_of(&movements)?;
    let states: Vec<Rc<SetState>> = m
        .sets
        .borrow()
        .iter()
        .flatten()
        .filter_map(|v| set_of(v).map(|s| s.state.clone()))
        .collect();
    let later = m.after_rollback.clone();
    let accounting: Vec<Value> = m
        .sets
        .borrow()
        .iter()
        .flatten()
        .filter(|v| super::acc::of(v).is_some())
        .cloned()
        .collect();
    txn.on_rollback(move || {
        for state in states {
            state.after_rollback.set(AfterRollback::Refused);
        }
        for v in &accounting {
            if let Some(s) = super::acc::of(v) {
                s.close();
            }
        }
        later.set(true);
    });
    Ok(())
}

pub(crate) fn movements_made(movements: &Value) -> bool {
    movements_of(movements).is_ok_and(|m| m.sets.borrow().iter().any(Option::is_some))
}

pub(crate) fn movements_copy(ex: &mut Execution, from: &Value, to: &Value) -> CallResult<()> {
    let (from, to) = (movements_of(from)?, movements_of(to)?);
    let made = from.sets.borrow().clone();
    for (i, set) in made.iter().enumerate() {
        let Some(set) = set else { continue };
        let copy = to.set_of(ex, i)?;
        if let (Some(set), Some(copy)) = (super::acc::of(set), super::acc::of(&copy)) {
            copy.take_copy(ex, set)?;
        } else if let (Some(set), Some(copy)) = (set_of(set), set_of(&copy)) {
            let mut records = Vec::new();
            for r in set.records.borrow().iter() {
                let cells = r.cells.borrow().clone();
                records.push(AccumRecord::new(ex, copy, cells, r.new.get())?);
            }
            copy.records.replace(records);
            copy.read.set(set.read.get());
            copy.read_for.set(set.read_for.get());
            copy.lock_for_change.set(set.lock_for_change.get());
            copy.state.modified.set(set.state.modified.get());
            copy.state.selected.set(set.state.selected.get());
            copy.state
                .after_rollback
                .set(set.state.after_rollback.get());
        } else if !crate::recordset::movements_copy(ex, set, &copy)? {
            return Err(internal("a set of the movements").into());
        }
    }
    to.after_rollback.set(from.after_rollback.get());
    Ok(())
}

fn movements_of(v: &Value) -> CallResult<&Movements> {
    v.as_object()
        .and_then(|o| o.as_any().downcast_ref::<Movements>())
        .ok_or_else(|| internal("the movements of a document").into())
}

pub(crate) fn posting_begin(
    ex: &mut Execution,
    inst: &ObjectInstance,
    movements: &Value,
    r: RefValue,
    cleared: bool,
) -> CallResult<()> {
    let m = movements_of(movements)?;
    bind(ex, &inst.app, m, r)?;
    if cleared {
        empty_in_memory(m);
    }
    m.posting.set(true);
    Ok(())
}

fn empty_in_memory(m: &Movements) {
    for v in m.sets.borrow().iter().flatten() {
        if let Some(set) = set_of(v) {
            set.records.borrow_mut().clear();
            set.read.set(false);
            set.read_for.set(None);
            set.state.modified.set(false);
        } else if let Some(set) = super::acc::of(v) {
            set.empty();
        } else {
            crate::recordset::movements_emptied(v);
        }
    }
}

pub(crate) fn posting_end(movements: &Value) {
    if let Ok(m) = movements_of(movements) {
        m.posting.set(false);
    }
}

fn write_by_rule(ex: &mut Execution, m: &Movements, posting: bool, log: bool) -> CallResult<()> {
    let Some(r) = m.r.get() else {
        return Err(internal("the posting of a document without its reference").into());
    };
    let txn = CallTxn::of_call(ex).ok_or_else(|| internal("the posting outside a call"))?;
    let by_modified = m.app.model().obj(m.doc).behavior.register_records_writing
        == crate::model::RecordsWriting::WriteModified;
    let sets: Vec<Value> = m.sets.borrow().iter().flatten().cloned().collect();
    for v in &sets {
        let f = flags(v).ok_or_else(|| internal("a set of the movements"))?;
        if !(if by_modified { f.modified } else { f.selected }) {
            continue;
        }
        txn.check().map_err(|e| e.host())?;
        if let Some(set) = super::acc::of(v) {
            super::acc::store(ex, &m.app, &txn, set, r, true)?;
            if log {
                crate::event_log::records_written(ex, &m.app, set.obj, Some(r))?;
            }
            set.wrote();
        } else if let Some(set) = set_of(v) {
            store(ex, &m.app, &txn, set, r, posting)?;
            if log {
                crate::event_log::records_written(ex, &m.app, set.obj, Some(r))?;
            }
            set.state.modified.set(false);
        } else {
            crate::recordset::fix_recorder(ex, v, crate::values::refs::ref_value(&m.app, r)?)?;
            let privileged = posts_privileged(&m.app, posting, r);
            crate::recordset::write_movements(ex, v, privileged, log)?;
            crate::recordset::movements_modified_off(v);
        }
        let known = m.written.borrow().iter().any(|w| match (w, v) {
            (Value::Object(a), Value::Object(b)) => std::rc::Rc::ptr_eq(a, b),
            _ => false,
        });
        if !known {
            m.written.borrow_mut().push(v.clone());
        }
    }
    if !by_modified {
        unselect(&m.sets.borrow());
    }
    Ok(())
}

pub(crate) fn write_collection(ex: &mut Execution, m: &Movements) -> CallResult<()> {
    let posting = m.posting.get();
    if !posting && m.r.get().is_none() {
        return Err(HostError::not_implemented(
            "КоллекцияДвижений",
            "Записать: движения нового документа",
        )
        .into());
    }
    let app = m.app.clone();
    let txn = CallTxn::of_call(ex).ok_or_else(|| internal("the write of the movements"))?;
    txn.check().map_err(|e| e.host())?;
    let wrote = m.written.borrow().len();
    txn.begin();
    let ended = match write_by_rule(ex, m, posting, !posting) {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            m.written.borrow_mut().truncate(wrote);
            txn.note_failure(ex, &e);
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    if !posting {
        m.written.borrow_mut().clear();
    }
    ended.map(|_| ())
}

pub(crate) fn posting_finish(ex: &mut Execution, movements: &Value) -> CallResult<Vec<Value>> {
    let m = movements_of(movements)?;
    write_by_rule(ex, m, true, false)?;
    Ok(std::mem::take(&mut *m.written.borrow_mut()))
}
