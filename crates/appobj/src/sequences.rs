mod manager;

pub(crate) use manager::manager_call;

use crate::Application;
use crate::meta::{member_name, type_mismatch};
use crate::model::{FieldRole, ObjId, ObjKind, StdAttr};
use crate::objects::ObjectInstance;
use crate::recordset::RecordSet;
use crate::recordset::sequence::{Moment, Tables, write_as};
use crate::session::internal;
use crate::txn::CallTxn;
use crate::values::refs::RefValue;
use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    RetainedMemory, TypeId, Value,
};
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::storage::IndexId;
use ibschema::store::{Direction, ReadTxn, StoreResult};
use ibschema::values::RefId;
use md_model::MdRef;
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ops::Bound;
use std::rc::Rc;
use std::sync::Arc;

const FIELD_BASE: u32 = 1 << 20;
const COLLECTION: &str = "ФиксированнаяКоллекция";

fn of_document(app: &Application, doc: ObjId) -> Vec<ObjId> {
    let model = app.model();
    model
        .obj(doc)
        .behavior
        .sequences
        .iter()
        .filter_map(|md| model.by_uuid(*md))
        .collect()
}

fn takes_part(inst: &ObjectInstance) -> bool {
    !inst.app.model().obj(inst.obj).behavior.sequences.is_empty()
}

pub(crate) struct Membership {
    app: Arc<Application>,
    doc: ObjId,
    r: Cell<Option<RefValue>>,
    ty: TypeIdx,
    sequences: Vec<ObjId>,
    sets: RefCell<Vec<Option<Value>>>,
}

impl Membership {
    fn refusal(&self, member: &str) -> HostError {
        HostError::not_implemented("ПринадлежностьПоследовательностям", member)
    }

    fn recorder(&self) -> Result<Value, HostError> {
        match self.r.get() {
            Some(r) => crate::values::refs::ref_value(&self.app, r),
            None => crate::values::refs::empty_ref(&self.app, self.doc),
        }
    }

    fn set_of(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        if let Some(Some(v)) = self.sets.borrow().get(i) {
            return Ok(v.clone());
        }
        let obj = *self
            .sequences
            .get(i)
            .ok_or_else(|| internal("a sequence of the document"))?;
        let set = crate::recordset::create_set(ex, &self.app, obj)?;
        crate::recordset::fix_recorder(ex, &set, self.recorder()?)?;
        if let Some(slot) = self.sets.borrow_mut().get_mut(i) {
            *slot = Some(set.clone());
        }
        Ok(set)
    }

    fn made(&self, i: usize) -> Option<Rc<RecordSet>> {
        self.sets.borrow().get(i)?.as_ref().and_then(record_set)
    }

    fn position(&self, name: &str) -> Option<usize> {
        let wanted = fold_name(name);
        self.sequences
            .iter()
            .position(|&o| fold_name(&self.app.model().obj(o).name) == wanted)
    }

    fn bind(&self, ex: &mut Execution, r: Option<RefValue>) -> CallResult<()> {
        self.r.set(r);
        let recorder = self.recorder()?;
        let made: Vec<Value> = self.sets.borrow().iter().flatten().cloned().collect();
        for set in &made {
            crate::recordset::fix_recorder(ex, set, recorder.clone())?;
        }
        Ok(())
    }
}

fn record_set(v: &Value) -> Option<Rc<RecordSet>> {
    v.as_object()?
        .as_any()
        .downcast_ref::<RecordSet>()?
        .rc()
        .ok()
}

impl HostObject for Membership {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        visit.bytes(crate::read_budget::slots::<Option<Value>>(
            self.sequences.capacity(),
        ))?;
        for set in self.sets.borrow().iter().flatten() {
            visit.value(set)?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match m.0.checked_sub(FIELD_BASE) {
            Some(i) => self.set_of(ex, i as usize),
            None => {
                let name = member_name(catalog(), self.ty, m)
                    .map_or_else(|| m.0.to_string(), |n| n.1.to_string());
                Err(self.refusal(&name).into())
            }
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name =
            m.0.checked_sub(FIELD_BASE)
                .and_then(|i| self.sequences.get(i as usize))
                .map_or_else(String::new, |o| self.app.model().obj(*o).name.clone());
        Err(crate::objtab::not_writable(&name).into())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let name =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refusal(&name).into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let i = self.position(name)?;
        FIELD_BASE.checked_add(u32::try_from(i).ok()?).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let i = usize::try_from(m.0.checked_sub(FIELD_BASE)?).ok()?;
        (i < self.sequences.len()).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.sequences.len())
    }

    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.set_of(ex, i)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = match key {
            Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating())
                .ok()
                .filter(|i| *i < self.sequences.len())
                .ok_or_else(|| HostError::key(bsl_stdlib::bind::msg::INDEX_OFFBOUND))?,
            Value::String(name) => {
                let name = name.to_string_lossy();
                self.position(&name)
                    .ok_or_else(|| crate::meta::no_field(&name))?
            }
            _ => return Err(type_mismatch(1).into()),
        };
        self.set_of(ex, i)
    }
}

pub(crate) fn membership(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<Value> {
    if let Some(v) = inst.state.borrow().sequences.clone() {
        return Ok(v);
    }
    let ty = catalog()
        .find_type(COLLECTION)
        .ok_or_else(|| internal("no type of the collection in the catalog"))?;
    let sequences = of_document(&inst.app, inst.obj);
    crate::read_budget::reserve(ex, 256u64.saturating_add(32 * sequences.len() as u64))?;
    let r = {
        let st = inst.state.borrow();
        st.r.filter(|_| !st.is_new)
    };
    let v = Value::Object(Rc::new(Membership {
        app: inst.app.clone(),
        doc: inst.obj,
        r: Cell::new(r),
        ty,
        sets: RefCell::new(vec![None; sequences.len()]),
        sequences,
    }));
    inst.state.borrow_mut().sequences = Some(v.clone());
    Ok(v)
}

fn membership_of(v: &Value) -> CallResult<&Membership> {
    v.as_object()
        .and_then(|o| o.as_any().downcast_ref::<Membership>())
        .ok_or_else(|| internal("the sequences of a document").into())
}

pub(crate) fn bind(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<()> {
    let Some(v) = inst.state.borrow().sequences.clone() else {
        return Ok(());
    };
    let r = {
        let st = inst.state.borrow();
        st.r.filter(|_| !st.is_new)
    };
    membership_of(&v)?.bind(ex, r)
}

#[derive(Clone, Copy)]
enum Source {
    Attribute(usize),
    Common(usize),
    Section(usize, usize),
}

fn source_of(app: &Application, doc: ObjId, item: &MdRef) -> Result<Option<Source>, HostError> {
    let def = app.model().obj(doc);
    let id = item.id.or_else(|| {
        let last = item.name.rsplit('/').next()?.strip_prefix("0:")?;
        crate::model::Uuid16::parse(last)
    });
    let mut parts = item.name.split('.');
    let named = id.is_none() && parts.next() == Some("Document") && {
        let name = parts.next().unwrap_or_default();
        fold_name(name) == fold_name(&def.name)
    };
    if let Some(name) = item.name.strip_prefix("CommonAttribute.")
        && let Some(j) = def.common.iter().position(|f| f.name == name)
    {
        return Ok(Some(Source::Common(j)));
    }
    if id.is_none() && !named {
        return Ok(None);
    }
    let path: Vec<&str> = parts.collect();
    let is = |md: Option<crate::model::Uuid16>, name: &str, wanted: &[&str]| match id {
        Some(id) => md == Some(id),
        None => path
            .split_last()
            .is_some_and(|(last, init)| *last == name && init == wanted),
    };
    if let Some(i) = def
        .fields
        .iter()
        .position(|f| f.std.is_none() && is(f.md, &f.name, &["Attribute"]))
    {
        return Ok(Some(Source::Attribute(i)));
    }
    if let Some(i) = def.fields.iter().position(|f| {
        f.std
            .is_some_and(|a| is(None, a.names().1, &["StandardAttribute"]))
    }) {
        return Ok(Some(Source::Attribute(i)));
    }
    if let Some(j) = def.common.iter().position(|f| id.is_some() && f.md == id) {
        return Ok(Some(Source::Common(j)));
    }
    for (t, tab) in def.tabular.iter().enumerate() {
        let column = tab.fields.iter().position(|f| {
            is(
                f.md,
                &f.name,
                &["TabularSection", tab.name.as_str(), "Attribute"],
            )
        });
        if let Some(c) = column {
            return Ok(Some(Source::Section(t, c)));
        }
    }
    if named {
        return Err(HostError::not_implemented(
            "Последовательность",
            &format!("автозаполнение: соответствие {}", item.name),
        ));
    }
    Ok(None)
}

fn sources(
    app: &Application,
    obj: ObjId,
    doc: ObjId,
) -> Result<Vec<(usize, Option<Source>)>, HostError> {
    let model = app.model();
    let def = model.obj(obj);
    let children = model
        .config
        .object(def.md)
        .map_or(&[][..], |o| o.children.as_slice());
    let mut out = Vec::new();
    for (i, f) in def.fields.iter().enumerate() {
        if f.role != FieldRole::Dimension {
            continue;
        }
        let map = children
            .iter()
            .find(|c| f.md == Some(c.id))
            .and_then(|c| match c.prop("DocumentMap") {
                Some(md_model::Value::RefList(items)) => Some(items.as_slice()),
                _ => None,
            })
            .unwrap_or_default();
        let mut found = None;
        for item in map {
            found = source_of(app, doc, item)?;
            if found.is_some() {
                break;
            }
        }
        out.push((i, found));
    }
    Ok(out)
}

pub(crate) fn autofill(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<()> {
    let app = inst.app.clone();
    if !takes_part(inst) || !app.model().obj(inst.obj).behavior.sequence_auto_fill {
        return Ok(());
    }
    let collection = membership(ex, inst)?;
    let m = membership_of(&collection)?;
    for (k, &obj) in m.sequences.iter().enumerate() {
        if left_out(&app, obj) {
            continue;
        }
        let set = record_set(&m.set_of(ex, k)?).ok_or_else(|| internal("a record set"))?;
        set.replace_records(Vec::new());
        set.core.modified.set(true);
        let sources = sources(&app, obj, inst.obj)?;
        let mut sections: Vec<(usize, Vec<Vec<Value>>)> = Vec::new();
        for (_, source) in &sources {
            if let Some(Source::Section(t, _)) = source
                && !sections.iter().any(|(s, _)| s == t)
            {
                let lines = inst
                    .state
                    .borrow()
                    .tabular
                    .get(*t)
                    .map(|tab| tab.lines())
                    .unwrap_or_default();
                sections.push((*t, lines));
            }
        }
        if sections.iter().any(|(_, lines)| lines.is_empty()) {
            continue;
        }
        let date = document_date(ex, inst)?;
        let mut at = vec![0usize; sections.len()];
        loop {
            ex.charge(1)?;
            let mut cells = Vec::with_capacity(sources.len() + 1);
            for (field, source) in &sources {
                let v = match source {
                    None => continue,
                    Some(Source::Attribute(i)) => inst.attr(ex, *i)?,
                    Some(Source::Common(j)) => inst.common_attr(ex, *j)?,
                    Some(Source::Section(t, c)) => sections
                        .iter()
                        .zip(&at)
                        .find(|((s, _), _)| s == t)
                        .and_then(|((_, lines), line)| lines.get(*line)?.get(*c).cloned())
                        .ok_or_else(|| internal("a cell of a tabular section"))?,
                };
                cells.push((*field, v));
            }
            set.add_filled(ex, date.clone(), cells)?;
            let next = at.iter_mut().zip(&sections).rev().any(|(n, (_, lines))| {
                *n += 1;
                if *n < lines.len() {
                    return true;
                }
                *n = 0;
                false
            });
            if !next {
                break;
            }
        }
    }
    Ok(())
}

fn document_date(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<Value> {
    let i = inst
        .app
        .model()
        .obj(inst.obj)
        .fields
        .iter()
        .position(|f| f.std == Some(StdAttr::Date))
        .ok_or_else(|| internal("a document without a date"))?;
    inst.attr(ex, i)
}

pub(crate) fn real_time(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<()> {
    if !takes_part(inst) || !inst.app.model().obj(inst.obj).behavior.sequence_auto_fill {
        return Ok(());
    }
    let Some(v) = inst.state.borrow().sequences.clone() else {
        return Ok(());
    };
    let m = membership_of(&v)?;
    let date = document_date(ex, inst)?;
    for k in 0..m.sequences.len() {
        if let Some(set) = m.made(k) {
            set.set_period(&date)?;
        }
    }
    Ok(())
}

pub(crate) fn finish(
    ex: &mut Execution,
    inst: &ObjectInstance,
    r: RefValue,
    post: bool,
    undoing: bool,
) -> CallResult<()> {
    if !takes_part(inst) {
        return Ok(());
    }
    let mut written: Vec<Rc<RecordSet>> = Vec::new();
    let done = write_sets(ex, inst, r, post, undoing, &mut written);
    if done.is_err() {
        for set in &written {
            set.core.modified.set(true);
        }
    }
    done
}

fn write_sets(
    ex: &mut Execution,
    inst: &ObjectInstance,
    r: RefValue,
    post: bool,
    undoing: bool,
    written: &mut Vec<Rc<RecordSet>>,
) -> CallResult<()> {
    let app = inst.app.clone();
    let model = app.model();
    let behavior = &model.obj(inst.obj).behavior;
    let privileged = !ex.effective_flags().safe_mode
        && if undoing {
            behavior.unpost_in_privileged_mode
        } else {
            behavior.post_in_privileged_mode
        };
    let made = inst.state.borrow().sequences.clone();
    for (k, obj) in of_document(&app, inst.obj).into_iter().enumerate() {
        let set = match &made {
            Some(v) => membership_of(v)?.made(k).filter(|s| s.core.modified.get()),
            None => None,
        };
        let empty = set.as_ref().is_some_and(|s| s.records().is_empty());
        if let Some(set) = set {
            write_as(ex, &set, true, privileged)?;
            written.push(set);
        }
        if post && !empty && model.obj(obj).behavior.move_boundary {
            move_forward(ex, &app, obj, r, privileged)?;
        }
    }
    Ok(())
}

fn move_forward(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    r: RefValue,
    privileged: bool,
) -> CallResult<()> {
    let conditions = if privileged {
        false
    } else {
        let md = app.model().obj(obj).md;
        let (read, conditions) = crate::rights::data_read_conditions(ex, app, md)?;
        if read == crate::rights::DataRead::Denied {
            return Err(crate::select::record_denied().into());
        }
        !conditions.is_empty()
    };
    let tables = Tables::of(app, obj)?;
    let txn = CallTxn::of_call(ex).ok_or_else(|| internal("the write of a document"))?;
    if crate::data_lock::lock_for_write(app, &txn, app.model().obj(obj)).is_err() {
        return Err(crate::data_lock::conflict().into());
    }
    let table = app
        .model()
        .storage_of(r.obj)
        .and_then(|s| s.ref_number)
        .ok_or_else(|| internal("a document without a reference table"))?;
    let recorder = FieldValue::Ref { table, id: r.id };
    if conditions
        && txn
            .with_write(app, |w| -> StoreResult<bool> {
                Ok(tables.recorded(&*w, &recorder)?.next().is_some())
            })
            .map_err(|e| e.call_error(ex))?
    {
        return Err(crate::rights::read_refusal(
            "ограничение на уровне записей: граница последовательности",
        )
        .into());
    }
    txn.with_write(app, |w| -> StoreResult<()> {
        let own = tables
            .recorded(&*w, &recorder)?
            .map(|item| item.map(|(_, row)| row))
            .collect::<StoreResult<Vec<Row>>>()?;
        for row in &own {
            let combination = tables.combination(row);
            let at = tables.moment(row);
            let bound = tables
                .bound_row(&*w, &combination)?
                .map_or(Moment::EMPTY, |(_, b)| tables.bound_moment(&b));
            if bound >= at
                || tables.any_between(&*w, &combination, &bound, &at, |m| posted(app, &*w, m))?
            {
                continue;
            }
            tables.put_bound(w, &combination, &at)?;
        }
        Ok(())
    })
    .map_err(|e| e.call_error(ex))?;
    crate::commit_guard::guard(app, &txn, obj);
    Ok(())
}

pub(crate) fn deleting(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<()> {
    if !takes_part(inst) {
        return Ok(());
    }
    let collection = membership(ex, inst)?;
    let m = membership_of(&collection)?;
    for (k, &obj) in m.sequences.iter().enumerate() {
        if left_out(&inst.app, obj) {
            continue;
        }
        let set = record_set(&m.set_of(ex, k)?).ok_or_else(|| internal("a record set"))?;
        write_as(ex, &set, true, false)?;
    }
    Ok(())
}

fn posted(app: &Application, rd: &dyn ReadTxn, at: &Moment) -> StoreResult<bool> {
    let Some((table, id)) = at.recorder else {
        return Ok(false);
    };
    let model = app.model();
    let found = model.obj_of_ref_number(table).and_then(|obj| {
        let st = model.storage_of(obj)?;
        let ti = app.store().storage().try_table(st.main)?;
        let i = model
            .obj(obj)
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::Posted))?;
        let field = st.fields.get(i).copied().flatten()?;
        let key = crate::delete::id_key(app, ti, table, RefId(id)).ok()?;
        Some((st.main, field, key))
    });
    let Some((main, field, key)) = found else {
        return Ok(false);
    };
    let row = rd
        .range(
            main,
            IndexId::Id,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )?
        .next()
        .transpose()?;
    Ok(row.is_some_and(|(_, row)| {
        matches!(row.get(usize::from(field.0)), Some(FieldValue::Bool(true)))
    }))
}

fn said_first(md: &crate::model::Uuid16) -> bool {
    static SAID: std::sync::Mutex<Vec<crate::model::Uuid16>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut said) = SAID.lock() else {
        return false;
    };
    let first = !said.contains(md);
    if first {
        said.push(*md);
    }
    first
}

fn left_out(app: &Application, obj: ObjId) -> bool {
    let def = app.model().obj(obj);
    let out = crate::recordset::refused_common(app, def);
    if out && said_first(&def.md) {
        eprintln!(
            "yellowcode: the records of the sequence {} are not written: a common attribute without a separation applies to it",
            def.name
        );
    }
    out
}

pub(crate) fn register_written(app: &Application, obj: ObjId) {
    let model = app.model();
    let bound = &model.obj(obj).behavior.bounded_sequences;
    if bound.is_empty() || model.obj(obj).kind == ObjKind::Sequence {
        return;
    }
    for md in bound {
        if !said_first(md) {
            continue;
        }
        let name = model
            .by_uuid(*md)
            .map_or("", |o| model.obj(o).name.as_str());
        eprintln!(
            "yellowcode: the boundary of the sequence {name} is not moved back by the records of the register {}",
            model.obj(obj).name
        );
    }
}
