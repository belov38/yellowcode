use super::{Column, FIELD_BASE, SetCore, Source, member, refusal, type_of};
use crate::model::{StdAttr, TypeAtom};
use crate::read_budget;
use crate::session::internal;
use crate::types::Category;
use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    RetainedMemory, TypeId, Value,
};
use ibschema::fields::FieldValue;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) enum Slot {
    Value(Value),
    Stored(Option<FieldValue>),
}

pub(crate) fn opaque(core: &SetCore, col: &Column) -> bool {
    core.field(col).is_some_and(|f| {
        f.types
            .atoms
            .iter()
            .any(|a| matches!(a, TypeAtom::ValueStorage | TypeAtom::Binary))
    })
}

pub(crate) struct Record {
    core: Rc<SetCore>,
    ty: TypeId,
    pub(crate) cols: Rc<Vec<Column>>,
    cells: RefCell<Vec<Slot>>,
    pub(crate) read: std::cell::Cell<bool>,
    active: RefCell<Value>,
}

impl Record {
    pub(crate) fn new(
        ex: &mut Execution,
        core: &Rc<SetCore>,
        cols: Rc<Vec<Column>>,
        cells: Vec<Slot>,
    ) -> CallResult<Rc<Record>> {
        let ty = type_of(&core.app, core.obj, Category::Record)?;
        let bytes = cells.iter().fold(
            read_budget::rc_size::<Record>()
                .saturating_add(read_budget::slots::<Slot>(cells.capacity())),
            |n, c| n.saturating_add(slot_heap(c)),
        );
        read_budget::reserve(ex, bytes)?;
        Ok(Rc::new(Record {
            core: core.clone(),
            ty,
            cols,
            cells: RefCell::new(cells),
            read: std::cell::Cell::new(false),
            active: RefCell::new(Value::Bool(true)),
        }))
    }

    pub(crate) fn copy(&self, ex: &mut Execution, core: &Rc<SetCore>) -> CallResult<Rc<Record>> {
        let cells = self.cells.borrow().clone();
        let copy = Record::new(ex, core, self.cols.clone(), cells)?;
        copy.read.set(self.read.get());
        copy.active.replace(self.active.borrow().clone());
        Ok(copy)
    }

    pub(crate) fn blank(
        ex: &mut Execution,
        core: &Rc<SetCore>,
        cols: Rc<Vec<Column>>,
    ) -> CallResult<Rc<Record>> {
        let mut cells = Vec::with_capacity(cols.len());
        for col in cols.iter() {
            cells.push(if opaque(core, col) {
                Slot::Stored(None)
            } else {
                match core.field(col) {
                    Some(f) if f.std == Some(StdAttr::Active) => Slot::Value(Value::Bool(true)),
                    Some(f) => Slot::Value(crate::values::field::default_of(&core.app, f)?),
                    None => Slot::Value(Value::Undefined),
                }
            });
        }
        Record::new(ex, core, cols, cells)
    }

    pub(crate) fn put(&self, i: usize, v: Value) {
        if let Some(slot) = self.cells.borrow_mut().get_mut(i) {
            *slot = Slot::Value(v);
        }
    }

    fn refusal(&self, member: &str) -> HostError {
        refusal(self.core.def(), "Запись", member)
    }

    fn column(&self, ex: &Execution, m: MemberId) -> Result<usize, HostError> {
        if m.0 >= FIELD_BASE {
            return usize::try_from(m.0 - FIELD_BASE)
                .ok()
                .filter(|i| *i < self.cols.len())
                .ok_or_else(|| internal("unknown field of a record"));
        }
        let Some((false, ru, en)) = member(ex, self.ty, m) else {
            return Err(internal("unknown member of a record"));
        };
        let std = crate::read::std_attr_named(ru).or_else(|| crate::read::std_attr_named(en));
        self.cols
            .iter()
            .position(|c| c.std.is_some() && c.std == std)
            .ok_or_else(|| crate::meta::no_field(ru))
    }

    pub(crate) fn value(&self, i: usize) -> Result<Value, HostError> {
        let storage = self
            .cols
            .get(i)
            .and_then(|c| self.core.field(c))
            .is_some_and(|f| matches!(f.types.single(), Some(TypeAtom::ValueStorage)));
        match self.cells.borrow().get(i) {
            Some(Slot::Value(v)) => Ok(v.clone()),
            Some(Slot::Stored(None)) if storage => Ok(crate::values::field::empty_storage()),
            Some(Slot::Stored(Some(FieldValue::Storage(b)))) if storage => {
                crate::values::field::storage_of(&self.core.app, b)
            }
            Some(Slot::Stored(_)) => Err(self.opaque_refusal(i)),
            None => Err(internal("no such column of a record")),
        }
    }

    pub(crate) fn stored(&self, i: usize) -> Option<Option<FieldValue>> {
        match self.cells.borrow().get(i) {
            Some(Slot::Stored(v)) => Some(v.clone()),
            _ => None,
        }
    }

    fn opaque_refusal(&self, i: usize) -> HostError {
        let name = self.cols.get(i).map_or("", |c| c.name.as_str());
        self.refusal(&format!(
            "{name}: значение типа ХранилищеЗначения или ДвоичныеДанные"
        ))
    }

    pub(crate) fn assign(&self, ex: &mut Execution, i: usize, v: Value) -> CallResult<()> {
        let col = self
            .cols
            .get(i)
            .ok_or_else(|| internal("no such column of a record"))?;
        let storage_field = self
            .core
            .field(col)
            .is_some_and(|f| matches!(f.types.single(), Some(TypeAtom::ValueStorage)));
        let storage = storage_field && bsl_stdlib::value_storage_bytes(&v).is_some();
        let undefined = storage_field && matches!(v, Value::Undefined);
        if opaque(&self.core, col) && !storage && !undefined {
            return Err(self.opaque_refusal(i).into());
        }
        let separator = matches!(col.source, Source::Separator(_));
        let f = match self.core.field(col) {
            Some(f) if !separator || self.core.app.options().read_only_scope.is_none() => f,
            _ => return Err(self.refusal(&format!("{}: разделитель", col.name)).into()),
        };
        if f.std == Some(StdAttr::LineNumber) {
            return Err(crate::objtab::not_writable(&col.name).into());
        }
        let cast = if storage {
            v
        } else {
            let cast = crate::values::typedesc::cast_to_field(&self.core.app, ex, f, v)?;
            super::record_period(self.core.def(), f, cast)
        };
        let bytes = self.bytes().saturating_add(read_budget::value_heap(&cast));
        read_budget::reserve(ex, bytes)?;
        if let Some(slot) = self.cells.borrow_mut().get_mut(i) {
            *slot = Slot::Value(cast);
        }
        self.core.modified.set(true);
        Ok(())
    }

    fn bytes(&self) -> u64 {
        let cells = self.cells.borrow();
        cells.iter().fold(
            read_budget::rc_size::<Record>()
                .saturating_add(read_budget::slots::<Slot>(cells.capacity())),
            |n, c| n.saturating_add(slot_heap(c)),
        )
    }
}

fn slot_heap(s: &Slot) -> u64 {
    match s {
        Slot::Value(v) => read_budget::value_heap(v),
        Slot::Stored(Some(v)) => read_budget::field_heap(v),
        Slot::Stored(None) => 0,
    }
}

pub(crate) fn indexed_member(
    obj: &dyn HostObject,
    ex: &Execution,
    key: &Value,
) -> Result<MemberId, HostError> {
    let Value::String(s) = key else {
        return Err(HostError::key("bsl:IDS_RTE_NOTINDEXED").raw());
    };
    let name = s.to_string_lossy();
    if let Some(m) = obj.find_member(&name) {
        return Ok(m);
    }
    match ex.runtime().types().member(HostObject::type_id(obj), &name) {
        Some((m, MemberKind::Property { .. })) => Ok(m),
        _ => Err(crate::meta::no_field(&name)),
    }
}

impl HostObject for Record {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        let cells = self.cells.borrow();
        visit.bytes(read_budget::slots::<Slot>(cells.capacity()))?;
        for c in cells.iter() {
            match c {
                Slot::Value(v) => visit.value(v)?,
                Slot::Stored(Some(v)) => visit.bytes(read_budget::field_heap(v))?,
                Slot::Stored(None) => {}
            }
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
        let i = match self.column(ex, m) {
            Ok(i) => i,
            Err(e) => {
                let name = member(ex, self.ty, m).map(|n| n.1);
                let info = self.core.def().kind == crate::model::ObjKind::InformationRegister;
                return match name.filter(|_| info).and_then(super::unstored_std) {
                    Some(_) if name == Some("Активность") => {
                        Ok(self.active.borrow().clone())
                    }
                    Some(v) => Ok(v),
                    None => Err(e.into()),
                };
            }
        };
        let v = self.value(i)?;
        read_budget::reserve(ex, self.bytes().saturating_add(read_budget::value_heap(&v)))?;
        Ok(v)
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let column = self.column(ex, m);
        let info = self.core.def().kind == crate::model::ObjKind::InformationRegister;
        if info && column.is_err() && member(ex, self.ty, m).is_some_and(|n| n.1 == "Активность")
        {
            *self.active.borrow_mut() = super::as_boolean(&self.core.app, ex, v)?;
            return Ok(());
        }
        let i = column?;
        self.assign(ex, i, v)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if member(ex, self.ty, m).is_some_and(|n| n.0 && n.1 == "МоментВремени")
            && args.is_empty()
            && let Some(v) = super::record_moment(ex, self)?
        {
            return Ok(v);
        }
        let name = member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refusal(&name).into())
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let m = indexed_member(self, ex, key)?;
        self.get(ex, m)
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let m = indexed_member(self, ex, key)?;
        self.set(ex, m, v)
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let wanted = fold_name(name);
        let i = self
            .cols
            .iter()
            .position(|c| fold_name(&c.name) == wanted)?;
        FIELD_BASE.checked_add(u32::try_from(i).ok()?).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let i = usize::try_from(m.0.checked_sub(FIELD_BASE)?).ok()?;
        (i < self.cols.len()).then_some(MemberKind::Property {
            readable: true,
            writable: true,
        })
    }

    fn property_names(&self, ex: &mut Execution, retained: u64) -> CallResult<Option<Vec<Str>>> {
        let bytes = self
            .cols
            .iter()
            .fold(read_budget::slots::<Str>(self.cols.len()), |n, c| {
                n.saturating_add((c.name.len() as u64).saturating_mul(2).saturating_add(64))
            });
        read_budget::reserve(ex, retained.saturating_add(bytes))?;
        Ok(Some(
            self.cols
                .iter()
                .map(|c| Str::from(c.name.as_str()))
                .collect(),
        ))
    }
}
