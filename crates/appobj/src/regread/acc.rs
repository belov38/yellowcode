use super::{AccumFilter, AccumFilterItem, FIELD_BASE, recorder_of, template_member, type_of};
use crate::Application;
use crate::model::{FieldDef, FieldRole, ObjDef, ObjId, ObjKind, StdAttr};
use crate::predefined::AreaKey;
use crate::read_budget as budget;
use crate::session::internal;
use crate::types::Category;
use crate::values::field::default_of;
use crate::values::refs::{RefValue, as_ref, ref_value};
use bsl_prim::{BslDate, Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    RetainedMemory, TypeId, Value,
};
use md_model::MdKind;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

pub(crate) mod edhash;

const SET: &str = "РегистрБухгалтерииНаборЗаписей";
const RECORD: &str = "РегистрБухгалтерииЗапись";
const EXT_DIMENSIONS: &str = "РегистрБухгалтерииСубконто";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Side {
    Dt,
    Ct,
}

impl Side {
    fn suffix(self) -> &'static str {
        match self {
            Side::Dt => "Дт",
            Side::Ct => "Кт",
        }
    }
}

const COLUMN_WIDTH: i64 = 10;

#[derive(Clone, Debug)]
struct Col {
    field: usize,
    side: Option<Side>,
    name: String,
    flagged: bool,
}

struct Layout {
    cols: Vec<Col>,
    correspondence: bool,
    max_ext: usize,
    kinds: Option<ObjId>,
}

fn refuse_set(member: &str) -> HostError {
    HostError::not_implemented(SET, member)
}

fn md_of<'a>(app: &'a Application, def: &ObjDef) -> Option<&'a md_model::MdObject> {
    app.model().config.object(def.md)
}

fn balance(app: &Application, def: &ObjDef, f: &FieldDef) -> bool {
    let Some(id) = f.md else {
        return false;
    };
    let child = md_of(app, def).and_then(|o| o.children.iter().find(|c| c.id == id));
    match child.and_then(|c| c.prop("Balance")) {
        Some(md_model::Value::Bool(b)) => *b,
        Some(md_model::Value::Text(t)) => t == "true",
        _ => false,
    }
}

fn chart(app: &Application, def: &ObjDef) -> Option<ObjId> {
    let md = md_of(app, def)?;
    let md_model::Value::Ref(r) = md.prop("ChartOfAccounts")? else {
        return None;
    };
    app.model()
        .of_kind(ObjKind::ChartOfAccounts)
        .find(|o| r.id == Some(o.md) || r.name.ends_with(&format!(".{}", o.name)))
        .map(|o| o.id)
}

fn kinds_chart(app: &Application, coa: ObjId) -> Option<ObjId> {
    let md = md_of(app, app.model().obj(coa))?;
    let md_model::Value::Ref(r) = md.prop("ExtDimensionTypes")? else {
        return None;
    };
    app.model()
        .of_kind(ObjKind::ChartOfCharacteristicTypes)
        .find(|o| r.id == Some(o.md) || r.name.ends_with(&format!(".{}", o.name)))
        .map(|o| o.id)
}

fn max_ext(app: &Application, coa: ObjId) -> usize {
    md_of(app, app.model().obj(coa))
        .and_then(|o| match o.prop("MaxExtDimensionCount") {
            Some(md_model::Value::Text(t)) => t.trim().parse().ok(),
            _ => None,
        })
        .unwrap_or(0)
}

fn layout(app: &Application, obj: ObjId) -> Result<Layout, HostError> {
    let def = app.model().obj(obj);
    if app.model().script != md_model::ScriptVariant::Russian {
        return Err(refuse_set("английский вариант встроенного языка"));
    }
    let full = format!("{}.{}", MdKind::AccountingRegister.as_str(), def.name);
    let common = app
        .model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|ca| crate::recordset::applies(ca, &full))
        .any(|ca| {
            crate::recordset::text(ca, "DataSeparation") != Some("Separate")
                || app.options().area().is_none()
        });
    if common {
        return Err(refuse_set("общий реквизит"));
    }
    let correspondence = def.behavior.correspondence;
    let std_order: &[StdAttr] = if correspondence {
        &[
            StdAttr::Period,
            StdAttr::Recorder,
            StdAttr::LineNumber,
            StdAttr::Active,
            StdAttr::AccountDr,
            StdAttr::AccountCr,
        ]
    } else {
        &[
            StdAttr::Period,
            StdAttr::Recorder,
            StdAttr::LineNumber,
            StdAttr::Active,
            StdAttr::RecordType,
            StdAttr::Account,
        ]
    };
    let mut cols = Vec::new();
    for a in std_order {
        let (i, f) = def
            .fields
            .iter()
            .enumerate()
            .find(|(_, f)| f.std == Some(*a))
            .ok_or_else(|| internal("a standard field of an accounting register"))?;
        cols.push(Col {
            field: i,
            side: None,
            name: f.name.clone(),
            flagged: false,
        });
    }
    for role in [
        FieldRole::Dimension,
        FieldRole::Resource,
        FieldRole::Attribute,
    ] {
        for (i, f) in def.fields.iter().enumerate() {
            if f.std.is_some() || f.role != role {
                continue;
            }
            let flagged = (md_of(app, def))
                .and_then(|o| o.children.iter().find(|c| Some(c.id) == f.md))
                .is_some_and(|c| !matches!(flag_reference(c, "AccountingFlag"), Ok(None)));
            let paired = correspondence && role != FieldRole::Attribute && !balance(app, def, f);
            if paired {
                for side in [Side::Dt, Side::Ct] {
                    cols.push(Col {
                        field: i,
                        side: Some(side),
                        name: format!("{}{}", f.name, side.suffix()),
                        flagged,
                    });
                }
            } else {
                cols.push(Col {
                    field: i,
                    side: None,
                    name: f.name.clone(),
                    flagged,
                });
            }
        }
    }
    let coa = chart(app, def);
    Ok(Layout {
        cols,
        correspondence,
        max_ext: coa.map_or(0, |c| max_ext(app, c)),
        kinds: coa.and_then(|c| kinds_chart(app, c)),
    })
}

#[derive(Default)]
pub(crate) struct AccState {
    modified: Cell<bool>,
    selected: Cell<bool>,
    done: Cell<bool>,
    writing: Cell<bool>,
}

pub(crate) struct AccSet {
    app: Arc<Application>,
    pub(super) obj: ObjId,
    ty: TypeId,
    filter: Rc<AccumFilter>,
    layout: Rc<Layout>,
    records: RefCell<Vec<Rc<AccRecord>>>,
    movements: bool,
    posting: Rc<Cell<bool>>,
    document: Cell<Option<RefValue>>,
    state: Rc<AccState>,
    module: RefCell<Option<bsl_vm::ModuleInstanceRef>>,
    extra: RefCell<Option<Value>>,
    exchange: RefCell<Option<Rc<crate::exchange_params::ExchangeParams>>>,
    me: std::rc::Weak<AccSet>,
}

impl AccSet {
    pub(crate) fn create(
        ex: &mut Execution,
        app: &Arc<Application>,
        obj: ObjId,
        recorder: Option<Value>,
        posting: Rc<Cell<bool>>,
    ) -> CallResult<Value> {
        let layout = layout(app, obj)?;
        budget::reserve(ex, 1024)?;
        let catalog = platform_catalog::catalog();
        let (Some(fty), Some(ity)) = (
            catalog.find_type("Отбор"),
            catalog.find_type("ЭлементОтбора"),
        ) else {
            return Err(internal("no type of the filter in the catalog").into());
        };
        let def = app.model().obj(obj);
        let name = def
            .fields
            .iter()
            .find(|f| f.std == Some(StdAttr::Recorder))
            .map(|f| f.name.clone())
            .ok_or_else(|| internal("a register without a recorder"))?;
        let movements = recorder.is_some();
        let item = Rc::new(AccumFilterItem {
            app: app.clone(),
            obj,
            ty: ity,
            name,
            used: Cell::new(true),
            value: RefCell::new(recorder.unwrap_or(Value::Undefined)),
            title: RefCell::new(None),
        });
        let document = as_ref(&item.value.borrow()).filter(|r| !r.is_empty());
        let ty = type_of(app, obj, Category::RecordSet)?;
        let set = Rc::new_cyclic(|me| AccSet {
            app: app.clone(),
            obj,
            ty,
            layout: Rc::new(layout),
            records: RefCell::new(Vec::new()),
            movements,
            document: Cell::new(document),
            posting,
            state: Rc::default(),
            module: RefCell::new(None),
            extra: RefCell::new(None),
            exchange: RefCell::new(None),
            me: me.clone(),
            filter: Rc::new(AccumFilter { ty: fty, item }),
        });
        *set.module.borrow_mut() = super::set_events::instance(ex, app, obj, &set, ty)?;
        Ok(Value::Object(set))
    }

    fn usable(&self, name: &str) -> Result<(), HostError> {
        if self.state.done.get() {
            return Err(refuse_set(&format!(
                "{name}: набор после записи не наблюдён"
            )));
        }
        Ok(())
    }

    fn exchange(&self) -> Result<Rc<crate::exchange_params::ExchangeParams>, HostError> {
        if let Some(e) = self.exchange.borrow().clone() {
            return Ok(e);
        }
        let e = crate::exchange_params::ExchangeParams::new()?;
        *self.exchange.borrow_mut() = Some(e.clone());
        Ok(e)
    }

    fn loading(&self) -> bool {
        self.exchange.borrow().as_ref().is_some_and(|e| e.loading())
    }

    fn recorder(&self) -> Option<RefValue> {
        let v = self.filter.item.value.borrow();
        recorder_of(&self.app, self.obj, &v).filter(|r| !r.is_empty())
    }

    fn add(&self, ex: &mut Execution) -> CallResult<Value> {
        let record = AccRecord::new(ex, self)?;
        self.records.borrow_mut().push(record.clone());
        self.state.modified.set(true);
        let r: Rc<dyn HostObject> = record;
        Ok(Value::Object(r))
    }

    fn add_of_kind(&self, ex: &mut Execution, method: &str) -> CallResult<Value> {
        let def = self.app.model().obj(self.obj);
        let col = self
            .layout
            .cols
            .iter()
            .position(|c| {
                def.fields
                    .get(c.field)
                    .is_some_and(|f| f.std == Some(StdAttr::RecordType))
            })
            .ok_or_else(|| {
                internal("a register without correspondence and without a record type")
            })?;
        let name = if method == "ДобавитьДебет" {
            "Дебет"
        } else {
            "Кредит"
        };
        let kind = bsl_stdlib::api::system_enum_value("ВидДвиженияБухгалтерии", name)
            .ok_or_else(|| internal("ВидДвиженияБухгалтерии"))?;
        let record = AccRecord::new(ex, self)?;
        if let Some(slot) = record.cells.borrow_mut().get_mut(col) {
            *slot = kind;
        }
        self.records.borrow_mut().push(record.clone());
        self.state.modified.set(true);
        let r: Rc<dyn HostObject> = record;
        Ok(Value::Object(r))
    }

    fn columns(&self, ex: &mut Execution, asked: Option<&[String]>) -> CallResult<Value> {
        let left_out = |name: &str| asked.is_some_and(|l| !l.iter().any(|x| x == name));
        let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let list = ex.get_member(&table, "Колонки")?;
        for c in &self.layout.cols {
            if left_out(&c.name) {
                continue;
            }
            let def = self.app.model().obj(self.obj);
            let account = matches!(
                def.fields.get(c.field).and_then(|f| f.std),
                Some(StdAttr::Account | StdAttr::AccountDr | StdAttr::AccountCr)
            );
            let ty = if account {
                let chart = chart(&self.app, def)
                    .ok_or_else(|| refuse_set("Выгрузить: регистр без плана счетов"))?;
                crate::values::typedesc::ref_to(&self.app, ex, chart)?
            } else {
                crate::recordset::field_column_type(&self.app, ex, self.obj, c.field)?
            };
            let field = self
                .app
                .model()
                .obj(self.obj)
                .fields
                .get(c.field)
                .ok_or_else(|| internal("a column without a field"))?;
            let title = match (c.side, field.std) {
                (_, Some(StdAttr::AccountDr)) => "Счет Дт".to_string(),
                (_, Some(StdAttr::AccountCr)) => "Счет Кт".to_string(),
                (Some(side), _) => format!(
                    "{} {}",
                    crate::readtab::set_column_title(field),
                    side.suffix()
                ),
                _ => crate::readtab::set_column_title(field),
            };
            let mut a = [
                Arg::Val(Value::from(c.name.as_str())),
                Arg::Val(ty),
                Arg::Val(Value::from(title.as_str())),
                Arg::Val(Value::from(COLUMN_WIDTH)),
            ];
            ex.call_method(&list, "Добавить", &mut a, true)?;
        }
        if !left_out("МоментВремени") {
            let mut a = [Arg::Val(Value::from("МоментВремени"))];
            let moment = ex.construct_by_name("ОписаниеТипов", &mut a)?;
            let mut a = [
                Arg::Val(Value::from("МоментВремени")),
                Arg::Val(moment),
                Arg::Val(Value::from("Момент времени")),
                Arg::Val(Value::from(COLUMN_WIDTH)),
            ];
            ex.call_method(&list, "Добавить", &mut a, true)?;
        }
        for (_, suffix) in self.ext_sides() {
            for i in 1..=self.layout.max_ext {
                for (word, title) in [("ВидСубконто", "Вид субконто"), ("Субконто", "Субконто")]
                {
                    let name = format!("{word}{suffix}{i}");
                    if left_out(&name) {
                        continue;
                    }
                    let chart = self
                        .layout
                        .kinds
                        .ok_or_else(|| refuse_set("Выгрузить: план счетов без видов субконто"))?;
                    let ty = if word == "ВидСубконто" {
                        crate::values::typedesc::ref_to(&self.app, ex, chart)?
                    } else {
                        let set = crate::objects::chart_type_set(&self.app, chart)
                            .ok_or_else(|| internal("the types of the ext dimensions"))?;
                        crate::values::typedesc::from_standard(&self.app, ex, &set)?
                    };
                    let title = format!("{title}{i} {suffix}");
                    let mut a = [
                        Arg::Val(Value::from(name.as_str())),
                        Arg::Val(ty),
                        Arg::Val(Value::from(title.trim_end())),
                        Arg::Val(Value::from(COLUMN_WIDTH)),
                    ];
                    ex.call_method(&list, "Добавить", &mut a, true)?;
                }
            }
        }
        Ok(table)
    }

    fn ext_sides(&self) -> &'static [(Side, &'static str)] {
        if self.layout.correspondence {
            &[(Side::Dt, "Дт"), (Side::Ct, "Кт")]
        } else {
            &[(Side::Dt, "")]
        }
    }

    fn is_active(&self, col: usize) -> bool {
        let field = self.layout.cols.get(col).map(|c| c.field);
        (field.and_then(|f| self.app.model().obj(self.obj).fields.get(f)))
            .is_some_and(|f| f.std == Some(StdAttr::Active))
    }

    fn load(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let table = crate::meta::arg_value(ex, args, 0)?;
        let is_table = platform_catalog::catalog()
            .find_type("ТаблицаЗначений")
            .is_some_and(|t| table.type_id() == TypeId::of_catalog(t));
        if !is_table {
            return Err(crate::meta::type_mismatch(1).into());
        }
        let records = self.loaded(ex, &table, false)?;
        *self.records.borrow_mut() = records;
        self.state.modified.set(true);
        Ok(Value::Undefined)
    }

    fn loaded(
        &self,
        ex: &mut Execution,
        table: &Value,
        stored: bool,
    ) -> CallResult<Vec<Rc<AccRecord>>> {
        let count = |ex: &mut Execution, v: &Value| -> CallResult<i64> {
            match ex.call_method(v, "Количество", &mut [], true)? {
                Value::Number(n) => Ok(n.trunc_to_i64_saturating()),
                _ => Err(internal("a count that is not a number").into()),
            }
        };
        let at = |ex: &mut Execution, v: &Value, i: i64| {
            ex.call_method(v, "Получить", &mut [Arg::Val(Value::from(i))], true)
        };
        let list = ex.get_member(table, "Колонки")?;
        let mut names = Vec::new();
        for i in 0..count(ex, &list)? {
            let column = at(ex, &list, i)?;
            if let Value::String(name) = ex.get_member(&column, "Имя")? {
                names.push(fold_name(&name.to_string_lossy()));
            }
        }
        let has = |name: &str| names.contains(&fold_name(name));
        let number = |c: &Col| {
            let f = self.app.model().obj(self.obj).fields.get(c.field);
            f.is_some_and(|f| f.std == Some(StdAttr::LineNumber))
        };
        let mut cells = Vec::new();
        for (i, c) in self.layout.cols.iter().enumerate() {
            if has(&c.name) && !number(c) {
                cells.push((i, c.name.as_str()));
            }
        }
        let mut pairs = Vec::new();
        for &(side, suffix) in self.ext_sides() {
            for i in 1..=self.layout.max_ext {
                let (kind, value) = (
                    format!("ВидСубконто{suffix}{i}"),
                    format!("Субконто{suffix}{i}"),
                );
                match (has(&kind), has(&value)) {
                    (true, _) => pairs.push((side, kind, has(&value).then_some(value))),
                    (false, true) => {
                        let suffix = if suffix.is_empty() { "Дт" } else { suffix };
                        return Err(HostError::text(
                            &format!("Требуется колонка вида субконто! (ВидСубконто{suffix}{i})"),
                            &format!(
                                "Extra dimension type column is required! (ВидСубконто{suffix}{i})"
                            ),
                        )
                        .into());
                    }
                    (false, false) => {}
                }
            }
        }
        let mut records = Vec::new();
        for i in 0..count(ex, table)? {
            ex.charge(1)?;
            let row = at(ex, table, i)?;
            let record = AccRecord::new(ex, self)?;
            for (col, name) in &cells {
                let v = ex.get_member(&row, name)?;
                let v = match self.is_active(*col) {
                    true => super::loaded_activity(&v),
                    false => v,
                };
                let flagged = self.layout.cols.get(*col).is_some_and(|c| c.flagged);
                let kept = stored && flagged && matches!(v, Value::Null);
                if kept || !matches!(v, Value::Undefined | Value::Null) {
                    record.assign(ex, *col, v)?;
                }
            }
            for (side, kind, value) in &pairs {
                let key = ex.get_member(&row, kind)?;
                if matches!(key, Value::Undefined | Value::Null) {
                    continue;
                }
                let Some(r) = as_ref(&key).filter(|r| Some(r.obj) == self.layout.kinds) else {
                    return Err(HostError::text(
                        &format!(
                            "В колонке вид субконто содержится значение неверного типа! ({kind})"
                        ),
                        &format!(
                            "Extra dimension type column contains a value of a wrong type! ({kind})"
                        ),
                    )
                    .into());
                };
                if r.id.0 == [0; 16] {
                    continue;
                }
                if let Some(value) = value {
                    let v = ex.get_member(&row, value)?;
                    record.ext(*side).index_set(ex, &key, v)?;
                }
            }
            records.push(record);
        }
        Ok(records)
    }

    fn remove(&self, key: &Value) -> CallResult<()> {
        let mut records = self.records.borrow_mut();
        let at = match key {
            Value::Number(n) => n.to_i64().and_then(|i| usize::try_from(i).ok()),
            v => v
                .as_object()
                .and_then(|o| o.as_any().downcast_ref::<AccRecord>())
                .and_then(|x| records.iter().position(|r| std::ptr::eq(&**r, x))),
        }
        .filter(|&i| i < records.len())
        .ok_or_else(|| crate::select::value_mismatch(1))?;
        records.remove(at);
        self.state.modified.set(true);
        Ok(())
    }

    fn read(&self, ex: &mut Execution) -> CallResult<()> {
        if !self.filter.item.used.get() {
            return Err(refuse_set("Прочитать: отбор не используется").into());
        }
        let mut records = Vec::new();
        if let Some(r) = self.recorder() {
            let recorder = crate::values::refs::ref_value(&self.app, r)?;
            let (table, lines) = super::acc_set_records(ex, &self.app, self.obj, &recorder)?;
            records = self.loaded(ex, &table, true)?;
            for (line, side, kind, value) in self.stored_ext(ex, r)? {
                let at = lines.binary_search(&line).ok();
                if let Some(record) = at.and_then(|i| records.get(i)) {
                    record.ext(side).place(ex, &kind, value)?;
                }
            }
            for (record, line) in records.iter().zip(&lines) {
                record.stamp(usize::try_from(*line).unwrap_or(0), &recorder);
            }
        }
        *self.records.borrow_mut() = records;
        self.state.modified.set(false);
        Ok(())
    }

    fn stored_ext(
        &self,
        ex: &mut Execution,
        r: RefValue,
    ) -> CallResult<Vec<(i64, Side, Value, Value)>> {
        use std::ops::Bound;
        let app = &self.app;
        let def = app.model().obj(self.obj);
        let service = app.model().storage_of(self.obj).map(|s| &s.service);
        let table = (service.into_iter().flatten())
            .find(|(p, _)| p == ibschema::names::role::EXT_DIMENSIONS_VALUES)
            .map(|(_, t)| *t);
        let Some(table) = table else {
            return Ok(Vec::new());
        };
        let recorder_def = (def.fields.iter())
            .find(|f| f.std == Some(StdAttr::Recorder))
            .ok_or_else(|| internal("a register without a recorder"))?;
        let (index, mut key) = ext_by_recorder(app, table)?;
        key.push(crate::values::field::to_field(
            app,
            recorder_def,
            &crate::values::refs::ref_value(app, r)?,
        )?);
        let txn = crate::txn::CallTxn::of_call(ex);
        let found = {
            let mut view = crate::read::read_view(ex, txn.as_deref(), app)?;
            let at = Bound::Included(key.as_slice());
            let forward = ibschema::store::Direction::Forward;
            view.txn()
                .range(table, index, at, at, forward)
                .and_then(|rows| rows.collect::<ibschema::store::StoreResult<Vec<_>>>())
        };
        let rows: Vec<ibschema::Row> = found
            .map_err(|e| crate::read::store_call_error(ex, e))?
            .into_iter()
            .map(|(_, row)| row)
            .collect();
        let mut out = Vec::with_capacity(rows.len());
        for ((line, side), values) in apart(app.store().storage().table(table), rows.iter())? {
            for (kind, value) in values {
                ex.charge(1)?;
                let kind = crate::values::field::from_field(app, recorder_def, kind)?;
                let value = crate::values::field::from_field(app, recorder_def, value)?;
                out.push((line, side.unwrap_or(Side::Dt), kind, value));
            }
        }
        Ok(out)
    }

    fn unload(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let own: Vec<Rc<AccRecord>> = self.records.borrow().clone();
        let records: Vec<(usize, Rc<AccRecord>)> = match crate::meta::arg_value(ex, args, 0)? {
            Value::Undefined => own.into_iter().enumerate().collect(),
            v => {
                let items =
                    bsl_stdlib::array_items(&v).ok_or_else(|| crate::meta::type_mismatch(1))?;
                let mut picked = Vec::with_capacity(items.len());
                for item in &items {
                    let place = item
                        .as_object()
                        .and_then(|o| o.as_any().downcast_ref::<AccRecord>())
                        .and_then(|x| own.iter().position(|r| std::ptr::eq(&**r, x)))
                        .ok_or_else(|| refuse_set("Выгрузить: строка не запись набора"))?;
                    if let Some(record) = own.get(place) {
                        picked.push((place, record.clone()));
                    }
                }
                picked
            }
        };
        let asked = crate::recordset::listed_names(ex, args, 1)?;
        let asked = asked.as_deref();
        let table = self.columns(ex, asked)?;
        let wanted = |name: &str| asked.is_none_or(|l| l.iter().any(|x| x == name));
        let empty_kind = match self.layout.kinds {
            Some(k) => crate::values::refs::empty_ref(&self.app, k)?,
            None => Value::Undefined,
        };
        let number = self
            .app
            .model()
            .obj(self.obj)
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::LineNumber));
        for (place, record) in records {
            ex.charge(1)?;
            let row = ex.call_method(&table, "Добавить", &mut [], true)?;
            let values = record.cells.borrow().clone();
            for (c, mut v) in self.layout.cols.iter().zip(values) {
                if !wanted(&c.name) {
                    continue;
                }
                if number == Some(c.field) {
                    v = crate::recordset::number_or_place(v, place);
                }
                ex.set_member(&row, &c.name, v)?;
            }
            if wanted("МоментВремени") {
                let empty =
                    bsl_stdlib::api::new_point_in_time(ex, BslDate::EMPTY, &Value::Undefined)?;
                ex.set_member(&row, "МоментВремени", empty)?;
            }
            for &(side, suffix) in self.ext_sides() {
                let entries = record.ext(side).entries.borrow().clone();
                for i in 0..self.layout.max_ext {
                    let (kind, value) = entries
                        .get(i)
                        .cloned()
                        .unwrap_or_else(|| (empty_kind.clone(), Value::Undefined));
                    for (word, v) in [("ВидСубконто", kind), ("Субконто", value)]
                    {
                        let name = format!("{word}{suffix}{}", i + 1);
                        if wanted(&name) {
                            ex.set_member(&row, &name, v)?;
                        }
                    }
                }
            }
        }
        Ok(table)
    }
}

impl HostObject for AccSet {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match template_member(ex, self.ty, m) {
            Some((false, "Отбор")) => {
                let f: Rc<dyn HostObject> = self.filter.clone();
                Ok(Value::Object(f))
            }
            Some((false, "ОбменДанными")) => {
                let e: Rc<dyn HostObject> = self.exchange()?;
                Ok(Value::Object(e))
            }
            Some((false, "Записывать")) => {
                self.usable("Записывать")?;
                Ok(Value::Bool(self.state.selected.get()))
            }
            Some((false, "ДополнительныеСвойства")) => {
                if let Some(v) = self.extra.borrow().clone() {
                    return Ok(v);
                }
                let v = bsl_stdlib::new_structure(Vec::new());
                *self.extra.borrow_mut() = Some(v.clone());
                Ok(v)
            }
            Some((_, ru)) => Err(refuse_set(ru).into()),
            None => Err(refuse_set(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        if name == "Записывать" && !self.state.done.get() {
            super::assign_flag(&self.state.selected, &v);
            return Ok(());
        }
        Err(refuse_set(&format!("{name} (запись)")).into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        crate::set_exports::find(self.module.borrow().clone(), name)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        crate::set_exports::kind(self.module.borrow().clone(), m)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if let Some(answer) = crate::set_exports::call(ex, || self.module.borrow().clone(), m, args)
        {
            return answer;
        }
        let member = template_member(ex, self.ty, m);
        let name = member.map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        self.usable(&name)?;
        match member {
            Some((true, "Записать")) => {
                if self.movements {
                    write_own(ex, self, args)?;
                } else {
                    write_manager(ex, self, args)?;
                }
                Ok(Value::Undefined)
            }
            Some((true, "Метаданные")) if args.is_empty() => {
                let cx = self
                    .app
                    .md_ctx()
                    .ok_or_else(|| internal("no Метаданные context"))?;
                Ok(crate::meta::value_of(
                    &cx,
                    ex,
                    crate::meta::MdKey::Path(crate::meta::MdPath::Object(self.obj)),
                ))
            }
            Some((true, "Количество")) if args.is_empty() => Ok(Value::from(
                i64::try_from(self.records.borrow().len()).unwrap_or(i64::MAX),
            )),
            Some((true, "Модифицированность")) if args.is_empty() => {
                Ok(Value::Bool(self.state.modified.get()))
            }
            Some((true, "Добавить")) if args.is_empty() => self.add(ex),
            Some((true, "ДобавитьДебет" | "ДобавитьКредит"))
                if args.is_empty() && self.layout.correspondence =>
            {
                self.add(ex)
            }
            Some((true, kind @ ("ДобавитьДебет" | "ДобавитьКредит"))) if args.is_empty() => {
                self.add_of_kind(ex, kind)
            }
            Some((true, "Очистить")) if args.is_empty() => {
                self.records.borrow_mut().clear();
                self.state.modified.set(true);
                Ok(Value::Undefined)
            }
            Some((true, "Прочитать")) if args.is_empty() => {
                self.read(ex)?;
                Ok(Value::Undefined)
            }
            Some((true, "Удалить")) if args.len() == 1 => {
                let key = crate::meta::arg_value(ex, args, 0)?;
                self.remove(&key)?;
                Ok(Value::Undefined)
            }
            Some((true, "Выгрузить")) => self.unload(ex, args),
            Some((true, "Загрузить")) => self.load(ex, args),
            Some((true, "ВыгрузитьКолонки")) => {
                let asked = crate::recordset::listed_names(ex, args, 0)?;
                self.columns(ex, asked.as_deref())
            }
            _ => Err(refuse_set(&name).into()),
        }
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        if self.usable("Для Каждого").is_err() {
            return None;
        }
        Some(self.records.borrow().len())
    }

    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        let record = self
            .records
            .borrow()
            .get(i)
            .cloned()
            .ok_or_else(|| internal("a record of the set out of its range"))?;
        let record: Rc<dyn HostObject> = record;
        Ok(Value::Object(record))
    }

    fn iter_keys(&self, _: &mut Execution) -> CallResult<Option<Vec<Value>>> {
        self.usable("Для Каждого")?;
        Ok(None)
    }

    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        self.usable("[]")?;
        let Value::Number(n) = key else {
            return Err(refuse_set("[]: индекс не Число").into());
        };
        let record = n
            .to_i64()
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| self.records.borrow().get(i).cloned())
            .ok_or_else(crate::recordset::index_off_bound)?;
        let record: Rc<dyn HostObject> = record;
        Ok(Value::Object(record))
    }

    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        for r in self.records.borrow().iter() {
            let r: Rc<dyn HostObject> = r.clone();
            visit.value(&Value::Object(r))?;
        }
        if let Some(extra) = &*self.extra.borrow() {
            visit.value(extra)?;
        }
        Ok(true)
    }
}

pub(crate) struct AccRecord {
    app: Arc<Application>,
    obj: ObjId,
    ty: TypeId,
    layout: Rc<Layout>,
    cells: RefCell<Vec<Value>>,
    dt: Rc<ExtDims>,
    ct: Rc<ExtDims>,
    state: Rc<AccState>,
}

const EXT_DT: u32 = 0;
const EXT_CT: u32 = 1;

const KIND_BASE: u32 = 1 << 21;

impl AccRecord {
    fn new(ex: &mut Execution, set: &AccSet) -> CallResult<Rc<AccRecord>> {
        let cells = Self::blank(ex, set)?;
        let bytes = budget::rc_size::<AccRecord>()
            .saturating_add(budget::slots::<Value>(cells.len()))
            .saturating_add(budget::rc_size::<ExtDims>().saturating_mul(2));
        budget::reserve(ex, bytes)?;
        let ext_ty = type_of(&set.app, set.obj, Category::ExtDimensions)?;
        let ext = || {
            Rc::new(ExtDims {
                app: set.app.clone(),
                ty: ext_ty,
                kinds: set.layout.kinds,
                entries: RefCell::new(Vec::new()),
                state: set.state.clone(),
            })
        };
        Ok(Rc::new(AccRecord {
            app: set.app.clone(),
            obj: set.obj,
            ty: type_of(&set.app, set.obj, Category::Record)?,
            layout: set.layout.clone(),
            cells: RefCell::new(cells),
            dt: ext(),
            ct: ext(),
            state: set.state.clone(),
        }))
    }

    fn blank(ex: &mut Execution, set: &AccSet) -> CallResult<Vec<Value>> {
        let def = set.app.model().obj(set.obj);
        let coa = chart(&set.app, def);
        let mut out = Vec::with_capacity(set.layout.cols.len());
        for c in &set.layout.cols {
            ex.charge(1)?;
            let f = def
                .fields
                .get(c.field)
                .ok_or_else(|| internal("a field of the register"))?;
            out.push(match f.std {
                Some(StdAttr::Period) => Value::Date(BslDate::EMPTY),
                Some(StdAttr::Active) => Value::Bool(true),
                Some(StdAttr::RecordType) => {
                    bsl_stdlib::api::system_enum_value("ВидДвиженияБухгалтерии", "Дебет")
                        .ok_or_else(|| internal("no kind of a movement"))?
                }
                Some(StdAttr::Recorder) if f.types.single().is_none() => Value::Undefined,
                Some(StdAttr::AccountDr | StdAttr::AccountCr | StdAttr::Account) => match coa {
                    Some(c) => crate::values::refs::empty_ref(&set.app, c)?,
                    None => return Err(refuse_set("регистр без плана счетов").into()),
                },
                _ if c.flagged && f.role == FieldRole::Dimension => Value::Undefined,
                _ => default_of(&set.app, f)?,
            });
        }
        Ok(out)
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(RECORD, member)
    }

    fn ext(&self, side: Side) -> &Rc<ExtDims> {
        match side {
            Side::Dt => &self.dt,
            Side::Ct => &self.ct,
        }
    }

    fn field(&self, col: usize) -> Result<(&FieldDef, &str), HostError> {
        let c = self
            .layout
            .cols
            .get(col)
            .ok_or_else(|| internal("a column of a record"))?;
        let f = self
            .app
            .model()
            .obj(self.obj)
            .fields
            .get(c.field)
            .ok_or_else(|| internal("a field of the register"))?;
        Ok((f, c.name.as_str()))
    }

    fn ext_names(&self) -> &'static [(&'static str, u32)] {
        if self.layout.correspondence {
            &[("СубконтоДт", EXT_DT), ("СубконтоКт", EXT_CT)]
        } else {
            &[("Субконто", EXT_DT)]
        }
    }

    fn member(&self, ex: &Execution, m: MemberId) -> Result<Member, HostError> {
        if m.0 >= FIELD_BASE {
            let i = usize::try_from(m.0 - FIELD_BASE)
                .map_err(|_| internal("unknown member of a record"))?;
            let n = self.layout.cols.len();
            if i < n {
                return Ok(Member::Col(i));
            }
            let k = u32::try_from(i - n).map_err(|_| internal("unknown member of a record"))?;
            return self
                .ext_names()
                .iter()
                .find(|(_, id)| *id == k)
                .map(|(_, id)| Member::Ext(*id))
                .ok_or_else(|| internal("unknown member of a record"));
        }
        let name = template_member(ex, self.ty, m);
        match name {
            Some((false, ru)) => {
                if let Some((_, id)) = self
                    .ext_names()
                    .iter()
                    .find(|(n, _)| fold_name(n) == fold_name(ru))
                {
                    return Ok(Member::Ext(*id));
                }
                self.layout
                    .cols
                    .iter()
                    .position(|c| fold_name(&c.name) == fold_name(ru))
                    .map(Member::Col)
                    .ok_or_else(|| crate::meta::no_field(ru))
            }
            Some((true, ru)) => Err(self.refuse(ru)),
            None => Err(self.refuse(&m.0.to_string())),
        }
    }

    fn stamp(&self, line: usize, recorder: &Value) {
        let def = self.app.model().obj(self.obj);
        for (c, cell) in self
            .layout
            .cols
            .iter()
            .zip(self.cells.borrow_mut().iter_mut())
        {
            match def.fields.get(c.field).and_then(|f| f.std) {
                Some(StdAttr::Recorder) => *cell = recorder.clone(),
                Some(StdAttr::LineNumber) => {
                    *cell = Value::from(i64::try_from(line).unwrap_or(i64::MAX))
                }
                _ => {}
            }
        }
    }

    fn read(&self, col: usize) -> CallResult<Value> {
        self.cells
            .borrow()
            .get(col)
            .cloned()
            .ok_or_else(|| internal("a cell of a record").into())
    }

    fn assign(&self, ex: &mut Execution, col: usize, v: Value) -> CallResult<()> {
        let (f, name) = self.field(col)?;
        let flagged = self.layout.cols.get(col).is_some_and(|c| c.flagged);
        let cast = match f.std {
            _ if flagged && matches!(v, Value::Undefined | Value::Null) => v,
            Some(StdAttr::LineNumber) => {
                return Err(self.refuse(&format!("{name} (запись)")).into());
            }
            Some(StdAttr::RecordType) => {
                let kind = platform_catalog::catalog().find_type("ВидДвиженияБухгалтерии");
                match bsl_stdlib::enums::as_enum_value(&v) {
                    Some(e) if Some(e.type_idx()) == kind => v,
                    _ => bsl_stdlib::api::system_enum_value("ВидДвиженияБухгалтерии", "Дебет")
                        .ok_or_else(|| internal("no kind of a movement"))?,
                }
            }
            Some(StdAttr::Account | StdAttr::AccountDr | StdAttr::AccountCr) => {
                match chart(&self.app, self.app.model().obj(self.obj)) {
                    Some(coa) => {
                        let mut of_chart = f.clone();
                        of_chart.types = crate::model::TypeSet {
                            atoms: [crate::model::TypeAtom::Ref(coa)].into_iter().collect(),
                            ..Default::default()
                        };
                        crate::values::typedesc::cast_to_field(&self.app, ex, &of_chart, v)?
                    }
                    None => crate::values::typedesc::cast_to_field(&self.app, ex, f, v)?,
                }
            }
            _ if flagged => {
                let cast = crate::values::typedesc::cast_to_field(&self.app, ex, f, v.clone())?;
                if fits_flagged(f, &v, &cast) {
                    cast
                } else {
                    Value::Undefined
                }
            }
            _ => crate::values::typedesc::cast_to_field(&self.app, ex, f, v)?,
        };
        budget::reserve(ex, budget::value_heap(&cast))?;
        if let Some(slot) = self.cells.borrow_mut().get_mut(col) {
            *slot = cast;
        }
        self.state.modified.set(true);
        Ok(())
    }
}

fn fits_flagged(f: &FieldDef, v: &Value, cast: &Value) -> bool {
    use crate::model::TypeAtom;
    match f.types.single() {
        Some(TypeAtom::Ref(_)) => match as_ref(cast) {
            Some(cast) => as_ref(v).is_some_and(|v| v.obj == cast.obj),
            None => true,
        },
        Some(TypeAtom::Number) => match v {
            Value::Number(_) | Value::Bool(_) => true,
            Value::String(s) => {
                let s = s.to_string_lossy();
                let digits = |c: char| c.is_ascii_digit() || " \u{a0}+-.,".contains(c);
                !s.is_empty()
                    && s.chars().all(digits)
                    && (s.trim().is_empty() || s.contains(|c: char| c.is_ascii_digit()))
            }
            _ => false,
        },
        _ => true,
    }
}

enum Member {
    Col(usize),
    Ext(u32),
}

impl HostObject for AccRecord {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        let cells = self.cells.borrow();
        visit.bytes(budget::slots::<Value>(cells.capacity()))?;
        for v in cells.iter() {
            visit.value(v)?;
        }
        for ext in [&self.dt, &self.ct] {
            for (k, v) in ext.entries.borrow().iter() {
                visit.value(k)?;
                visit.value(v)?;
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

    fn property_names(&self, ex: &mut Execution, retained: u64) -> CallResult<Option<Vec<Str>>> {
        let cols = &self.layout.cols;
        let bytes = cols.iter().fold(budget::slots::<Str>(cols.len()), |n, c| {
            n.saturating_add((c.name.len() as u64).saturating_mul(2).saturating_add(64))
        });
        budget::reserve(ex, retained.saturating_add(bytes))?;
        let names = cols.iter().map(|c| Str::from(c.name.as_str()));
        Ok(Some(names.collect()))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match self.member(ex, m)? {
            Member::Col(col) => self.read(col),
            Member::Ext(id) => {
                let ext: Rc<dyn HostObject> = if id == EXT_CT {
                    self.ct.clone()
                } else {
                    self.dt.clone()
                };
                Ok(Value::Object(ext))
            }
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match self.member(ex, m)? {
            Member::Col(col) => self.assign(ex, col, v),
            Member::Ext(_) => Err(self.refuse("Субконто (запись)").into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refuse(&name).into())
    }

    fn lacks_property(&self, name: &str) -> bool {
        let names = [
            "ВидДвижения",
            "RecordType",
            "Счет",
            "Account",
            "СчетДт",
            "AccountDr",
            "СчетКт",
            "AccountCr",
            "Субконто",
            "ExtDimensions",
            "СубконтоДт",
            "ExtDimensionsDr",
            "СубконтоКт",
            "ExtDimensionsCr",
            "УточнениеПериода",
            "PeriodAdjustment",
        ];
        self.find_member(name).is_none() && names.iter().any(|n| fold_name(n) == fold_name(name))
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let wanted = fold_name(name);
        let n = self.layout.cols.len();
        let i = match self
            .layout
            .cols
            .iter()
            .position(|c| fold_name(&c.name) == wanted)
        {
            Some(i) => i,
            None => {
                let (_, id) = self
                    .ext_names()
                    .iter()
                    .find(|(e, _)| fold_name(e) == wanted)?;
                n.checked_add(usize::try_from(*id).ok()?)?
            }
        };
        FIELD_BASE.checked_add(u32::try_from(i).ok()?).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let i = usize::try_from(m.0.checked_sub(FIELD_BASE)?).ok()?;
        if i >= self.layout.cols.len() {
            return Some(MemberKind::Property {
                readable: true,
                writable: false,
            });
        }
        let (f, _) = self.field(i).ok()?;
        Some(MemberKind::Property {
            readable: true,
            writable: f.std != Some(StdAttr::LineNumber),
        })
    }
}

pub(crate) struct ExtDims {
    app: Arc<Application>,
    state: Rc<AccState>,
    ty: TypeId,
    kinds: Option<ObjId>,
    entries: RefCell<Vec<(Value, Value)>>,
}

impl ExtDims {
    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(EXT_DIMENSIONS, member)
    }

    fn kind(&self, v: &Value, member: &str) -> Result<RefValue, HostError> {
        let r = as_ref(v).ok_or_else(|| self.refuse(&format!("{member}: вид не ссылка")))?;
        if Some(r.obj) != self.kinds {
            return Err(self.refuse(&format!("{member}: вид не из плана видов субконто")));
        }
        Ok(r)
    }

    fn place(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let r = self.kind(key, "вид")?;
        budget::reserve(ex, budget::value_heap(&v))?;
        match self.find(r) {
            Some(i) => {
                if let Some(e) = self.entries.borrow_mut().get_mut(i) {
                    e.1 = v;
                }
            }
            None => {
                budget::reserve(ex, budget::value_heap(key))?;
                let mut entries = self.entries.borrow_mut();
                let before = |k: &Value| as_ref(k).is_some_and(|k| k.id.0 < r.id.0);
                let at = entries.partition_point(|(k, _)| before(k));
                entries.insert(at, (key.clone(), v));
            }
        }
        self.state.modified.set(true);
        Ok(())
    }

    fn find(&self, kind: RefValue) -> Option<usize> {
        self.entries
            .borrow()
            .iter()
            .position(|(k, _)| as_ref(k) == Some(kind))
    }

    fn value_of(&self, r: RefValue) -> Value {
        self.find(r)
            .and_then(|i| self.entries.borrow().get(i).map(|(_, v)| v.clone()))
            .unwrap_or(Value::Undefined)
    }

    fn named_kind(&self, ex: &mut Execution, m: MemberId) -> CallResult<Option<Value>> {
        let (Some(chart), Some(i)) = (self.kinds, m.0.checked_sub(KIND_BASE)) else {
            return Ok(None);
        };
        let Some(name) = crate::predefined::item_name(&self.app, chart, i as usize) else {
            return Ok(None);
        };
        let own = crate::txn::CallTxn::of_call(ex);
        let r = self.app.predefined().by_name(
            &self.app,
            chart,
            &AreaKey::default(),
            &name,
            own.as_deref(),
        )?;
        Ok(Some(ref_value(&self.app, r)?))
    }

    fn put(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let v = match self
            .kinds
            .and_then(|k| crate::objects::chart_type_set(&self.app, k))
        {
            Some(set) => {
                let types = crate::values::typedesc::description_of(&self.app, ex, &set)?;
                bsl_stdlib::cast_value(ex, &types, v).map_err(CallError::Exc)?
            }
            None => v,
        };
        self.place(ex, key, v)
    }
}

impl HostObject for ExtDims {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(kind) = self.named_kind(ex, m)? {
            return Ok(self.value_of(self.kind(&kind, "Вид")?));
        }
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refuse(&name).into())
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if let Some(kind) = self.named_kind(ex, m)? {
            return self.put(ex, &kind, v);
        }
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refuse(&format!("{name} (запись)")).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let member = if m.0 == FIELD_BASE {
            Some((true, "Получить"))
        } else {
            template_member(ex, self.ty, m)
        };
        match member {
            Some((true, "Количество")) if args.is_empty() => Ok(Value::from(
                i64::try_from(self.entries.borrow().len()).unwrap_or(i64::MAX),
            )),
            Some((true, "Вставить")) if matches!(args.len(), 1 | 2) => {
                let kind = crate::meta::arg_value(ex, args, 0)?;
                let value = match args.len() {
                    1 => Value::Undefined,
                    _ => crate::meta::arg_value(ex, args, 1)?,
                };
                self.kind(&kind, "Вставить")?;
                self.place(ex, &kind, value)?;
                Ok(Value::Undefined)
            }
            Some((true, "Получить")) if args.len() == 1 => {
                let kind = crate::meta::arg_value(ex, args, 0)?;
                Ok(self.value_of(self.kind(&kind, "Получить")?))
            }
            Some((true, "Удалить")) if args.len() == 1 => {
                let kind = crate::meta::arg_value(ex, args, 0)?;
                if let Some(i) = self.find(self.kind(&kind, "Удалить")?) {
                    self.entries.borrow_mut().remove(i);
                    self.state.modified.set(true);
                }
                Ok(Value::Undefined)
            }
            Some((true, "Очистить")) if args.is_empty() => {
                self.entries.borrow_mut().clear();
                self.state.modified.set(true);
                Ok(Value::Undefined)
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        (fold_name(name) == fold_name("Получить") || fold_name(name) == fold_name("Get"))
            .then_some(MemberId(FIELD_BASE))
            .or_else(|| {
                let i = crate::predefined::item_position(&self.app, self.kinds?, name)?;
                KIND_BASE.checked_add(u32::try_from(i).ok()?).map(MemberId)
            })
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m.0 >= KIND_BASE {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        (m.0 == FIELD_BASE).then_some(MemberKind::Method {
            is_function: true,
            min_args: 1,
            max_args: Some(1),
        })
    }

    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        if matches!(key, Value::String(_) | Value::Number(_)) {
            return Ok(Value::Undefined);
        }
        Ok(self.value_of(self.kind(key, "[]")?))
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        if matches!(key, Value::String(_)) {
            return Ok(());
        }
        self.kind(key, "[] (запись)")?;
        self.put(ex, key, v)
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.entries.borrow().len())
    }

    fn iter_keys(&self, ex: &mut Execution) -> CallResult<Option<Vec<Value>>> {
        let entries = self.entries.borrow().clone();
        let mut pairs = Vec::with_capacity(entries.len());
        for pair in entries {
            ex.charge(1)?;
            match bsl_stdlib::new_map_of(ex, vec![pair]) {
                Value::Object(map) => pairs.push(map.iter_get(ex, 0)?),
                _ => return Err(internal("a map is not an object").into()),
            }
        }
        Ok(Some(pairs))
    }

    fn iter_value(&self, _: &mut Execution, pair: &Value) -> CallResult<Option<Value>> {
        Ok(Some(pair.clone()))
    }

    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        for (k, v) in self.entries.borrow().iter() {
            visit.value(k)?;
            visit.value(v)?;
        }
        Ok(true)
    }
}

fn refuse_write(what: &str) -> HostError {
    HostError::not_implemented(SET, &format!("Записать: {what}"))
}

fn invalid(app: &Application, def: &ObjDef, what: &str, line: Option<usize>) -> HostError {
    let reg = crate::types::synonym(&def.synonym, &def.name, &app.model().lang_code);
    let text = match line {
        Some(n) => {
            format!("Запись не верна! {what} (Регистр бухгалтерии: {reg}; Номер строки: {n})")
        }
        None => format!("Запись не верна! {what} (Регистр бухгалтерии: {reg})"),
    };
    HostError::text(&text, &text)
}

struct Rule {
    field: usize,
    balance: bool,
    flag: Option<ibschema::storage::FieldId>,
    ext_flag: Option<ibschema::storage::FieldId>,
}

struct AccountData {
    off_balance: bool,
    flags: Vec<(ibschema::storage::FieldId, bool)>,
    kinds: Vec<(ibschema::fields::FieldValue, bool)>,
    kinds_off: Vec<Vec<ibschema::storage::FieldId>>,
}

impl AccountData {
    fn off(&self, rule: &Rule) -> u64 {
        let Some(flag) = rule.ext_flag else { return 0 };
        let bits = self.kinds_off.iter().zip(0u32..64);
        bits.filter(|(off, _)| off.contains(&flag))
            .fold(0, |mask, (_, i)| mask | 1 << i)
    }
}

struct Chart {
    main: ibschema::storage::TableId,
    number: u32,
    ext: Option<ibschema::storage::TableId>,
    area_main: Vec<ibschema::fields::FieldValue>,
    area_ext: Vec<ibschema::fields::FieldValue>,
}

pub(super) fn area_of(
    app: &Application,
    info: &ibschema::storage::TableInfo,
    what: &str,
) -> Result<Vec<ibschema::fields::FieldValue>, HostError> {
    if info.separators.is_empty() {
        return Ok(Vec::new());
    }
    let area = app.options().area().ok_or_else(|| refuse_write(what))?;
    area.area(info)
        .map_err(|_| internal("invalid bound data area"))
}

fn flag_reference(child: &md_model::Child, name: &str) -> Result<Option<md_model::MdRef>, ()> {
    use md_model::Value;
    match child.prop(name) {
        None => Ok(None),
        Some(Value::Ref(r)) if r.id.is_none() && r.name.is_empty() => Ok(None),
        Some(Value::Ref(r)) => Ok(Some(r.clone())),
        Some(Value::Text(t)) if t.is_empty() => Ok(None),
        Some(Value::RefList(list)) if list.is_empty() => Ok(None),
        Some(_) => Err(()),
    }
}

fn rules(
    app: &Application,
    def: &ObjDef,
    coa: ObjId,
    chart_main: &ibschema::storage::TableInfo,
    chart_ext: Option<&ibschema::storage::TableInfo>,
) -> Result<Vec<Rule>, HostError> {
    let md = md_of(app, def).ok_or_else(|| internal("the metadata of the register"))?;
    let chart_md =
        md_of(app, app.model().obj(coa)).ok_or_else(|| internal("the metadata of the chart"))?;
    let mut out = Vec::new();
    for (i, f) in def.fields.iter().enumerate() {
        let (Some(id), None) = (f.md, f.std) else {
            continue;
        };
        let child = md.children.iter().find(|c| c.id == id);
        let flag_of = |name: &str, tag, table: Option<&ibschema::storage::TableInfo>| {
            let what = if tag == md_model::ChildTag::AccountingFlag {
                "признак учёта"
            } else {
                "признак учёта субконто"
            };
            let reference = child.map_or(Ok(None), |c| flag_reference(c, name));
            let reference =
                reference.map_err(|()| refuse_write(&format!("вид: {what} поля {}", f.name)))?;
            let Some(r) = reference else {
                return Ok(None);
            };
            let flag = chart_md
                .children
                .iter()
                .find(|c| {
                    c.tag == tag
                        && (r.id == Some(c.id) || r.name.ends_with(&format!(".{}", c.name)))
                })
                .ok_or_else(|| refuse_write(&format!("{what} поля {}", f.name)))?;
            table
                .and_then(|t| t.fields.iter().position(|x| x.md == Some(flag.id)))
                .and_then(|p| u16::try_from(p).ok())
                .map(|p| Some(ibschema::storage::FieldId(p)))
                .ok_or_else(|| refuse_write(&format!("{what} поля {} не хранится", f.name)))
        };
        use md_model::ChildTag;
        let flag = flag_of("AccountingFlag", ChildTag::AccountingFlag, Some(chart_main))?;
        let ext_flag = flag_of(
            "ExtDimensionAccountingFlag",
            ChildTag::ExtDimensionAccountingFlag,
            chart_ext,
        )?;
        out.push(Rule {
            field: i,
            balance: balance(app, def, f),
            flag,
            ext_flag,
        });
    }
    Ok(out)
}

fn chart_tables(app: &Application, coa: ObjId) -> Result<Chart, HostError> {
    let model = app.model();
    let st = model
        .storage_of(coa)
        .ok_or_else(|| internal("the chart of accounts has no storage"))?;
    let ext = app
        .store()
        .storage()
        .object(model.obj(coa).md)
        .and_then(|o| o.list(ibschema::storage::StdList::ExtDimensionTypes));
    if ext.is_none() && max_ext(app, coa) != 0 {
        return Err(internal("the kinds of the ext dimensions of a chart"));
    }
    let map = app.store().storage();
    let area_main = area_of(app, map.table(st.main), "разделённый план счетов")?;
    let area_ext = match ext {
        Some(t) => area_of(app, map.table(t), "разделённый план счетов")?,
        None => Vec::new(),
    };
    for (t, area) in [(Some(st.main), &area_main), (ext, &area_ext)] {
        let Some(t) = t else { continue };
        if map
            .table(t)
            .key_index
            .as_ref()
            .is_some_and(|k| k.prefix != area.len())
        {
            return Err(refuse_write("разделённый план счетов"));
        }
    }
    Ok(Chart {
        main: st.main,
        number: st
            .ref_number
            .ok_or_else(|| internal("the chart of accounts without a number"))?,
        ext,
        area_main,
        area_ext,
    })
}

fn read_account(
    rd: &dyn ibschema::store::ReadTxn,
    map: &ibschema::storage::StorageMap,
    chart: &Chart,
    rules: &[Rule],
    id: ibschema::values::RefId,
) -> ibschema::store::StoreResult<Option<AccountData>> {
    use ibschema::fields::FieldValue as FV;
    use ibschema::names::StdField;
    use ibschema::storage::IndexId;
    use ibschema::store::Direction;
    use std::ops::Bound;
    let account = FV::Ref {
        table: chart.number,
        id,
    };
    let mut key = chart.area_main.clone();
    key.push(account.clone());
    let info = map.table(chart.main);
    let Some(item) = rd
        .range(
            chart.main,
            IndexId::Id,
            Bound::Included(&key),
            Bound::Included(&key),
            Direction::Forward,
        )?
        .next()
    else {
        return Ok(None);
    };
    let (_, row) = item?;
    let cell = |f: ibschema::storage::FieldId| row.get(usize::from(f.0));
    let off_balance = info
        .field_by_std(StdField::OffBalance)
        .is_some_and(|f| matches!(cell(f), Some(FV::Bool(true))));
    let mut flags = Vec::new();
    for r in rules {
        if let Some(f) = r.flag
            && !flags.iter().any(|(g, _)| *g == f)
        {
            flags.push((f, matches!(cell(f), Some(FV::Bool(true)))));
        }
    }
    let Some(ext_table) = chart.ext else {
        return Ok(Some(AccountData {
            off_balance,
            flags,
            kinds: Vec::new(),
            kinds_off: Vec::new(),
        }));
    };
    let ext = map.table(ext_table);
    let (Some(line), Some(kind), Some(only)) = (
        ext.field_by_std(StdField::LineNo),
        ext.field_by_std(StdField::DimKind),
        ext.field_by_std(StdField::TurnoverOnly),
    ) else {
        return Ok(Some(AccountData {
            off_balance,
            flags,
            kinds: Vec::new(),
            kinds_off: Vec::new(),
        }));
    };
    let mut kinds = Vec::new();
    let mut key = chart.area_ext.clone();
    key.push(account);
    for item in rd.range(
        ext_table,
        IndexId::Id,
        Bound::Included(&key),
        Bound::Included(&key),
        Direction::Forward,
    )? {
        let (_, r) = item?;
        let n = match r.get(usize::from(line.0)) {
            Some(FV::Number(n)) => query_ir::convert::number_to_q(n).to_i64().unwrap_or(0),
            _ => 0,
        };
        kinds.push((
            n,
            r.get(usize::from(kind.0)).cloned().unwrap_or(FV::Null),
            matches!(r.get(usize::from(only.0)), Some(FV::Bool(true))),
            rules
                .iter()
                .filter_map(|rule| rule.ext_flag)
                .filter(|f| !matches!(r.get(usize::from(f.0)), Some(FV::Bool(true))))
                .collect::<Vec<_>>(),
        ));
    }
    kinds.sort_by_key(|k| k.0);
    Ok(Some(AccountData {
        off_balance,
        flags,
        kinds_off: kinds.iter().map(|(_, _, _, off)| off.clone()).collect(),
        kinds: kinds.into_iter().map(|(_, k, o, _)| (k, o)).collect(),
    }))
}

struct Prepared {
    cells: Vec<Value>,
    filled: Vec<bool>,
    ext: [Vec<(ibschema::fields::FieldValue, Value, String)>; 2],
}

struct EmptyKinds {
    values: Vec<(ibschema::fields::FieldValue, Value)>,
    accounts: Vec<(ibschema::values::RefId, Vec<ibschema::fields::FieldValue>)>,
    scale: usize,
}

fn ext_value(
    app: &Application,
    recorder_def: &FieldDef,
    entries: &[(ibschema::fields::FieldValue, Value, String)],
    kind: &ibschema::fields::FieldValue,
    empty: &EmptyKinds,
) -> Result<ibschema::fields::FieldValue, HostError> {
    let given = entries.iter().find(|(k, _, _)| k == kind);
    let value = given.map(|(_, v, _)| v);
    let value = value.or_else(|| {
        let mut values = empty.values.iter();
        values.find(|(k, _)| k == kind).map(|(_, v)| v)
    });
    let value = value.unwrap_or(&Value::Undefined);
    let stored = crate::values::field::to_field(app, recorder_def, value)?;
    Ok(match stored {
        ibschema::fields::FieldValue::Number(n) => {
            ibschema::fields::FieldValue::Number(with_scale(n, empty.scale))
        }
        other => other,
    })
}

fn with_scale(n: ibschema::Numeric, scale: usize) -> ibschema::Numeric {
    let has = usize::try_from(n.scale()).unwrap_or(usize::MAX);
    if has >= scale {
        return n;
    }
    let digits = n.digits();
    let (int, frac) = digits.split_at(digits.len().saturating_sub(has));
    let text = |d: &[u8]| -> String { d.iter().map(|d| char::from(b'0' + d)).collect() };
    let sign = if n.is_negative() { "-" } else { "" };
    let padded = format!("{sign}{}.{:0<scale$}", text(int), text(frac));
    ibschema::Numeric::parse(&padded).unwrap_or(n)
}

struct KindGone;

fn description_error(e: CallError) -> CallResult<()> {
    match e {
        CallError::Exc(Exception::Fatal(_)) => Err(e),
        CallError::Exc(Exception::Catchable(_)) | CallError::Host(_) => Ok(()),
    }
}

fn empty_kinds(
    ex: &mut Execution,
    set: &AccSet,
    txn: &Rc<crate::txn::CallTxn>,
    chart: &Chart,
    rules: &[Rule],
    prepared: &[Prepared],
    columns: &[Option<usize>; 3],
) -> CallResult<Result<EmptyKinds, KindGone>> {
    use ibschema::fields::FieldValue as FV;
    use ibschema::names::StdField;
    use ibschema::storage::IndexId;
    use ibschema::store::Direction;
    use std::ops::Bound;
    let (app, loading) = (&set.app, set.loading());
    let map = app.store().storage();
    let mut wanted: Vec<(ibschema::values::RefId, Vec<usize>)> = Vec::new();
    for (n, p) in prepared.iter().enumerate() {
        let accounts = columns.iter().flatten().filter_map(|c| p.cells.get(*c));
        for account in accounts.filter_map(as_ref).filter(|r| !r.is_empty()) {
            match wanted.iter_mut().find(|(id, _)| *id == account.id) {
                Some((_, records)) => records.push(n),
                None => wanted.push((account.id, vec![n])),
            }
        }
    }
    let mut view = txn.view(&**app).map_err(|e| e.call_error(ex))?;
    let rd: &dyn ibschema::store::ReadTxn = view.txn();
    let read = || -> ibschema::store::StoreResult<_> {
        let mut kinds: Vec<(FV, bool)> = Vec::new();
        let mut accounts = Vec::with_capacity(wanted.len());
        for (id, records) in &wanted {
            let Some(data) = read_account(rd, map, chart, rules, *id)? else {
                continue;
            };
            accounts.push((*id, data.kinds.iter().map(|(k, _)| k.clone()).collect()));
            for (kind, _) in &data.kinds {
                let missing = records.iter().filter_map(|n| prepared.get(*n)).any(|p| {
                    let sides = columns.iter().enumerate().filter(|(_, c)| {
                        let cell = c.and_then(|c| p.cells.get(c)).and_then(as_ref);
                        cell.is_some_and(|a| a.id == *id)
                    });
                    sides.into_iter().any(|(i, _)| {
                        let of = |s: usize| {
                            p.ext
                                .get(s)
                                .is_some_and(|e| e.iter().any(|(k, _, _)| k == kind))
                        };
                        match i {
                            0 => !of(side_index(Side::Dt)),
                            1 => !of(side_index(Side::Ct)),
                            _ => !of(side_index(Side::Dt)) || !of(side_index(Side::Ct)),
                        }
                    })
                });
                match kinds.iter_mut().find(|(k, _)| k == kind) {
                    Some((_, m)) => *m |= missing,
                    None => kinds.push((kind.clone(), missing)),
                }
            }
        }
        Ok((kinds, accounts))
    };
    let (kinds, accounts) = read().map_err(|e| crate::read::store_call_error(ex, e))?;
    drop(view);
    let mut out = Vec::with_capacity(kinds.len());
    let register = &app.model().obj(set.obj).name;
    for (kind, missing) in kinds {
        let untyped = |why: &str| {
            if missing {
                eprintln!(
                    "yellowcode: {register}: an ext dimension left out is written with Неопределено, the type of its \
                     kind is not known: {why}"
                );
            }
        };
        if loading && !missing {
            continue;
        }
        let FV::Ref { table, .. } = &kind else {
            untyped("not a reference");
            continue;
        };
        let Some(obj) = app.model().obj_of_ref_number(*table) else {
            untyped("its chart is not known");
            continue;
        };
        let Some(main) = app.model().storage_of(obj).map(|s| s.main) else {
            untyped("its chart is not stored");
            continue;
        };
        let info = map.table(main);
        let fields = &app.model().obj(obj).fields;
        let def = fields.iter().find(|f| f.std == Some(StdAttr::ValueType));
        let (Some(column), Some(def)) = (info.field_by_std(StdField::Type), def) else {
            untyped("its chart has no types");
            continue;
        };
        if !info.separators.is_empty() && app.options().area().is_none() {
            untyped("its chart is separated and the area is not set");
            continue;
        }
        let mut key = area_of(app, info, "разделённый план видов характеристик")?;
        key.push(kind.clone());
        let mut view = txn.view(&**app).map_err(|e| e.call_error(ex))?;
        let at = Bound::Included(key.as_slice());
        let row = view
            .txn()
            .range(main, IndexId::Id, at, at, Direction::Forward)
            .and_then(|mut found| found.next().transpose())
            .map_err(|e| crate::read::store_call_error(ex, e))?;
        drop(view);
        let Some((_, row)) = row else {
            if loading {
                untyped("it is not in its chart");
                continue;
            }
            return Ok(Err(KindGone));
        };
        if !missing {
            continue;
        }
        let Some(stored) = row.get(usize::from(column.0)) else {
            untyped("its type is not stored");
            continue;
        };
        let ty = match crate::values::field::stored_value(ex, app, def, stored) {
            Ok(ty) => ty,
            Err(e) => {
                description_error(e)?;
                untyped("its type cannot be read");
                continue;
            }
        };
        if bsl_stdlib::type_description_of(&ty).is_none() {
            untyped("its type is not set");
            continue;
        }
        let mut args = [Arg::Val(Value::Undefined)];
        let value = ex.call_method(&ty, "ПривестиЗначение", &mut args, true)?;
        out.push((kind, value));
    }
    Ok(Ok(EmptyKinds {
        values: out,
        accounts,
        scale: 0,
    }))
}

fn ed_hash_side(name: &str) -> Option<Option<bool>> {
    match name {
        "EDHashDt" => Some(Some(true)),
        "EDHashCt" => Some(Some(false)),
        "EDHash" => Some(None),
        _ => None,
    }
}

struct EdHashKey<'a> {
    info: &'a ibschema::storage::TableInfo,
    def: &'a ObjDef,
    rules: &'a [Rule],
    corr: bool,
    fixed_values: bool,
    loading: bool,
}

impl EdHashKey<'_> {
    fn field(&self, rule: &Rule, side: Side) -> Option<usize> {
        let md = self.def.fields.get(rule.field)?.md;
        let s = match (self.corr && !rule.balance, side) {
            (false, _) => None,
            (true, Side::Dt) => Some(ibschema::names::Side::Dr),
            (true, Side::Ct) => Some(ibschema::names::Side::Cr),
        };
        self.info
            .fields
            .iter()
            .position(|f| md.is_some() && f.md == md && f.std.is_none() && f.side == s)
    }

    fn hash(
        &self,
        row: &ibschema::Row,
        side: Side,
        account: Option<&AccountData>,
        values: &[(&ibschema::fields::FieldValue, ibschema::fields::FieldValue)],
    ) -> Result<i32, HostError> {
        use ibschema::fields::FieldValue as FV;
        let dims: Vec<&Rule> = self
            .rules
            .iter()
            .filter(|r| {
                self.def
                    .fields
                    .get(r.field)
                    .is_some_and(|f| f.role == FieldRole::Dimension)
            })
            .collect();
        let mut plain: Vec<usize> = Vec::new();
        for balance in [true, false] {
            for r in dims
                .iter()
                .filter(|r| r.flag.is_none() && r.balance == balance)
            {
                plain.push(
                    self.field(r, side)
                        .ok_or_else(|| refuse_write("EDHash: поле измерения"))?,
                );
            }
        }
        let mut kinds: Vec<(&[u8; 16], Option<&FV>)> = Vec::new();
        for (kind, value) in values {
            let FV::Ref { id, .. } = kind else {
                return Err(refuse_write("EDHash: вид субконто не ссылка"));
            };
            kinds.push((&id.0, Some(value)));
        }
        let mut flagged: Vec<Option<usize>> = Vec::new();
        for r in dims.iter().filter(|r| r.flag.is_some()) {
            let on = self.loading
                || account.is_some_and(|d| {
                    r.flag
                        .is_some_and(|flag| d.flags.iter().any(|(g, v)| *g == flag && *v))
                });
            flagged.push(if on {
                Some(
                    self.field(r, side)
                        .ok_or_else(|| refuse_write("EDHash: поле измерения"))?,
                )
            } else {
                None
            });
        }
        let places: Vec<Option<usize>> = plain
            .iter()
            .map(|p| Some(*p))
            .chain(flagged.iter().copied())
            .collect();
        for place in places.iter().flatten() {
            let fixed = self.info.fields.get(*place).is_some_and(|f| {
                self.info.columns.get(f.columns.clone()).is_some_and(|c| {
                    c.iter()
                        .any(|c| matches!(c.ty, ibschema::columns::ColType::NC(_)))
                })
            });
            if fixed || self.fixed_values && !kinds.is_empty() {
                return Err(refuse_write("EDHash: строка фиксированной длины"));
            }
        }
        let at = |place: Option<usize>| place.and_then(|i| row.get(i));
        key_hash(
            &plain.into_iter().map(|p| at(Some(p))).collect::<Vec<_>>(),
            kinds,
            &flagged.into_iter().map(at).collect::<Vec<_>>(),
        )
    }
}

fn key_hash(
    plain: &[Option<&ibschema::fields::FieldValue>],
    mut kinds: Vec<(&[u8; 16], Option<&ibschema::fields::FieldValue>)>,
    flagged: &[Option<&ibschema::fields::FieldValue>],
) -> Result<i32, HostError> {
    kinds.sort_by(|a, b| a.0.cmp(b.0));
    let mut values = Vec::with_capacity(plain.len() + kinds.len() + flagged.len());
    let all = plain
        .iter()
        .copied()
        .chain(kinds.iter().map(|(_, v)| *v))
        .chain(flagged.iter().copied());
    for v in all {
        if matches!(v, Some(ibschema::fields::FieldValue::Date(_))) {
            return Err(refuse_write("EDHash: дата"));
        }
        values.push(
            edhash::EdHashValue::stored(v)
                .ok_or_else(|| refuse_write("EDHash: значение другого типа"))?,
        );
    }
    edhash::ed_hash(values).map_err(|e| match e {
        edhash::Unobserved::Fraction => refuse_write("EDHash: число с дробной частью"),
    })
}

fn same_ext<H, T>(old: &[(T, H, ibschema::Row)], new: &[(T, ibschema::Row)]) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let mut pairs = old.iter().zip(new);
    if pairs.all(|((_, _, x), (_, y))| super::accum::same_row(x, y)) {
        return true;
    }
    let mut left: Vec<&ibschema::Row> = old.iter().map(|(_, _, row)| row).collect();
    new.iter().all(|(_, row)| {
        let found = (left.iter()).position(|x| super::accum::same_row(x, row));
        found.map(|i| left.remove(i)).is_some()
    })
}

fn side_index(side: Side) -> usize {
    match side {
        Side::Dt => 0,
        Side::Ct => 1,
    }
}

type Written = (
    Vec<(usize, crate::totals::AccSide)>,
    Vec<ibschema::Row>,
    Vec<(usize, crate::totals::AccSide)>,
    Vec<ibschema::Row>,
);

struct Stored<'a> {
    def: &'a ObjDef,
    info: &'a ibschema::storage::TableInfo,
    rules: &'a [Rule],
    corr: bool,
    apart: Option<Apart<'a>>,
}

type Apart<'a> = std::collections::HashMap<
    (i64, Option<Side>),
    Vec<(
        &'a ibschema::fields::FieldValue,
        &'a ibschema::fields::FieldValue,
    )>,
>;

fn small(v: Option<&ibschema::fields::FieldValue>) -> Option<i64> {
    match v {
        Some(ibschema::fields::FieldValue::Number(n)) => query_ir::convert::number_to_q(n).to_i64(),
        _ => None,
    }
}

fn kinds_changed() -> HostError {
    refuse_write("виды субконто счёта записи, которая снимается, изменились")
}

fn ext_by_recorder(
    app: &Application,
    t: ibschema::storage::TableId,
) -> Result<
    (
        ibschema::storage::IndexId,
        Vec<ibschema::fields::FieldValue>,
    ),
    HostError,
> {
    let info = app.store().storage().table(t);
    let area = area_of(app, info, "разделённые данные")?;
    let f = info
        .field_by_std(ibschema::names::StdField::Recorder)
        .ok_or_else(|| internal("the values of ext dimensions without a recorder"))?;
    let index = (info.indexes.iter())
        .position(|ix| {
            !ix.absent && ix.prefix == area.len() && ix.fields.get(ix.prefix) == Some(&f)
        })
        .and_then(|p| u16::try_from(p).ok())
        .map(ibschema::storage::IndexId::Named)
        .ok_or_else(|| refuse_write("нет индекса регистратора значений субконто"))?;
    Ok((index, area))
}

fn apart<'r>(
    info: &ibschema::storage::TableInfo,
    rows: impl Iterator<Item = &'r ibschema::Row>,
) -> Result<Apart<'r>, HostError> {
    use ibschema::names::StdField;
    let mut out = Apart::new();
    for row in rows {
        let get = |s: StdField| info.field_by_std(s).and_then(|f| row.get(usize::from(f.0)));
        let side = match small(get(StdField::Correspond)) {
            Some(0) => Some(Side::Dt),
            Some(1) => Some(Side::Ct),
            None if info.field_by_std(StdField::Correspond).is_none() => None,
            _ => {
                return Err(refuse_write(
                    "сторона значения субконто записи, которая снимается",
                ));
            }
        };
        let (Some(line), Some(kind), Some(value)) = (
            small(get(StdField::LineNo)),
            get(StdField::Kind),
            get(StdField::Value),
        ) else {
            return Err(refuse_write("значение субконто записи, которая снимается"));
        };
        out.entry((line, side)).or_default().push((kind, value));
    }
    Ok(out)
}

impl Stored<'_> {
    fn get<'r>(
        &self,
        row: &'r ibschema::Row,
        std: ibschema::names::StdField,
    ) -> Option<&'r ibschema::fields::FieldValue> {
        self.info
            .field_by_std(std)
            .and_then(|f| row.get(usize::from(f.0)))
    }

    fn accounts(
        &self,
        row: &ibschema::Row,
    ) -> Result<Vec<(Side, Option<ibschema::fields::FieldValue>)>, HostError> {
        use ibschema::fields::FieldValue as FV;
        use ibschema::names::StdField;
        let account = |s: StdField| match self.get(row, s) {
            Some(FV::Ref { id, .. }) if *id == ibschema::values::RefId::NIL => Ok(None),
            Some(v @ FV::Ref { .. }) => Ok(Some(v.clone())),
            _ => Err(refuse_write("счёт записи, которая снимается")),
        };
        if self.corr {
            return Ok(vec![
                (Side::Dt, account(StdField::AccountDt)?),
                (Side::Ct, account(StdField::AccountCt)?),
            ]);
        }
        let side = match self.get(row, StdField::Correspond) {
            Some(FV::Number(n)) if n.eq_value(&ibschema::Numeric::from_i64(0)) => Side::Dt,
            Some(FV::Number(n)) if n.eq_value(&ibschema::Numeric::from_i64(1)) => Side::Ct,
            _ => return Err(refuse_write("вид движения записи, которая снимается")),
        };
        Ok(vec![(side, account(StdField::Account)?)])
    }

    fn lacks_kind(&self, row: &ibschema::Row, side: Side, d: &AccountData) -> bool {
        let Some(apart) = &self.apart else {
            return false;
        };
        let line = small(self.get(row, ibschema::names::StdField::LineNo));
        let rows = line.and_then(|line| apart.get(&(line, self.corr.then_some(side))));
        let there = |kind| rows.is_some_and(|rows| rows.iter().any(|(k, _)| *k == kind));
        d.kinds.iter().any(|(kind, _)| !there(kind))
    }

    fn of_the_load(
        &self,
        row: &ibschema::Row,
        side: Side,
        d: &AccountData,
        rows: &[(&ibschema::fields::FieldValue, &ibschema::fields::FieldValue)],
    ) -> Result<bool, HostError> {
        let hash = self.info.fields.iter().position(|f| {
            ed_hash_side(&f.name).is_some_and(|dt| dt.is_none_or(|dt| dt == (side == Side::Dt)))
        });
        let Some(ibschema::fields::FieldValue::Number(stored)) = hash.and_then(|i| row.get(i))
        else {
            return Ok(false);
        };
        let values: Vec<_> = rows.iter().map(|(k, v)| (*k, (*v).clone())).collect();
        let key = EdHashKey {
            info: self.info,
            def: self.def,
            rules: self.rules,
            corr: self.corr,
            fixed_values: false,
            loading: true,
        };
        let given = key.hash(row, side, Some(d), &values)?;
        Ok(stored.eq_value(&ibschema::Numeric::from_i64(i64::from(given))))
    }

    fn side(
        &self,
        row: &ibschema::Row,
        side: Side,
        account: ibschema::fields::FieldValue,
        d: &AccountData,
    ) -> Result<(usize, crate::totals::AccSide), HostError> {
        use ibschema::fields::FieldValue as FV;
        use ibschema::names::StdField;
        let column = |md: Option<crate::model::Uuid16>, s: Option<ibschema::names::Side>| {
            self.info
                .fields
                .iter()
                .position(|f| md.is_some() && f.md == md && f.std.is_none() && f.side == s)
                .and_then(|i| row.get(i))
        };
        let mut dims = Vec::new();
        let mut res = Vec::new();
        let mut off = Vec::new();
        for rule in self.rules {
            let Some(f) = self.def.fields.get(rule.field) else {
                continue;
            };
            let s = match (self.corr && !rule.balance, side) {
                (false, _) => None,
                (true, Side::Dt) => Some(ibschema::names::Side::Dr),
                (true, Side::Ct) => Some(ibschema::names::Side::Cr),
            };
            let on = rule
                .flag
                .is_none_or(|flag| d.flags.iter().any(|(g, v)| *g == flag && *v));
            let on = on || !matches!(column(f.md, s), Some(FV::Null));
            if f.role == FieldRole::Resource {
                off.push(d.off(rule));
            }
            match f.role {
                FieldRole::Dimension => dims.push(if on {
                    column(f.md, s)
                        .cloned()
                        .ok_or_else(|| refuse_write(&format!("поле {}", f.name)))?
                } else {
                    FV::Null
                }),
                FieldRole::Resource if !on => res.push(None),
                FieldRole::Resource => match column(f.md, s) {
                    Some(FV::Null) if rule.flag.is_some() => res.push(None),
                    Some(FV::Number(n)) if side == Side::Dt => res.push(Some(n.clone())),
                    Some(FV::Number(n)) => res.push(Some(
                        query_ir::convert::number_from_q(&query_ir::convert::number_to_q(n).neg())
                            .ok_or_else(|| refuse_write(&format!("ресурс {}", f.name)))?,
                    )),
                    _ => {
                        return Err(refuse_write(&format!(
                            "ресурс {} записи, которая снимается",
                            f.name
                        )));
                    }
                },
                _ => {}
            }
        }
        let (vs, ks) = match (self.corr, side) {
            (true, Side::Dt) => (StdField::ValueDt, StdField::KindDt),
            (true, Side::Ct) => (StdField::ValueCt, StdField::KindCt),
            (false, _) => (StdField::Value, StdField::Kind),
        };
        let of = |std: StdField| -> Vec<FV> {
            self.info
                .fields
                .iter()
                .enumerate()
                .filter(|(_, f)| f.std == Some(std))
                .map(|(i, _)| row.get(i).cloned().unwrap_or(FV::Null))
                .collect()
        };
        let changed = kinds_changed;
        let stored: Vec<FV> = match &self.apart {
            Some(apart) => {
                let line = small(self.get(row, StdField::LineNo))
                    .ok_or_else(|| refuse_write("номер строки записи, которая снимается"))?;
                let rows = apart
                    .get(&(line, self.corr.then_some(side)))
                    .map_or(&[][..], Vec::as_slice);
                let there = |kind: &FV| rows.iter().find(|(k, _)| *k == kind);
                if d.kinds.iter().any(|(kind, _)| there(kind).is_none())
                    && !self.of_the_load(row, side, d, rows)?
                {
                    return Err(changed());
                }
                (d.kinds.iter())
                    .map(|(kind, _)| there(kind).map_or(FV::Undefined, |(_, v)| (*v).clone()))
                    .collect()
            }
            None => {
                let (values, kinds) = (of(vs), of(ks));
                if kinds.len() < d.kinds.len()
                    || (d.kinds.iter().zip(&kinds)).any(|((kind, _), stored)| kind != stored)
                    || kinds.iter().skip(d.kinds.len()).any(|k| *k != FV::Null)
                {
                    return Err(changed());
                }
                values
            }
        };
        let mut values = Vec::with_capacity(d.kinds.len());
        let mut turnover_values = Vec::with_capacity(d.kinds.len());
        for (i, (_, only)) in d.kinds.iter().enumerate() {
            let v = stored.get(i).cloned().unwrap_or(FV::Null);
            values.push(if *only { FV::Null } else { v.clone() });
            turnover_values.push(v);
        }
        let period = match self.get(row, StdField::Period) {
            Some(FV::Date(p)) => *p,
            _ => return Err(refuse_write("период записи, которая снимается")),
        };
        Ok((
            d.kinds.len(),
            crate::totals::AccSide {
                account,
                dims,
                values,
                res,
                off,
                period,
                debit: side == Side::Dt,
                turnover_values,
            },
        ))
    }
}

pub(crate) fn store(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<crate::txn::CallTxn>,
    set: &AccSet,
    r: RefValue,
    posting: bool,
) -> CallResult<()> {
    use ibschema::fields::FieldValue as FV;
    use ibschema::names::{StdField, role};
    use ibschema::storage::IndexId;
    use ibschema::store::Direction;
    use std::ops::Bound;
    let model = app.model();
    let def = model.obj(set.obj);
    for (event, _) in set_subscriptions(app, def) {
        if event != "BeforeWrite" && event != "OnWrite" {
            return Err(refuse_write(&format!("подписка на событие набора {event}")).into());
        }
    }
    if let Some(why) = crate::extensions::write_refusal(app, def, "RecordSet") {
        return Err(refuse_write(&why).into());
    }
    if crate::history::kept(app, set.obj) {
        return Err(refuse_write("история данных регистра").into());
    }
    if app.options().read_only_scope.is_some() {
        return Err(refuse_write("приложение только для чтения (read_scope)").into());
    }
    let privileged_posting = posting && model.obj(r.obj).behavior.post_in_privileged_mode;
    let in_call = crate::session::call_ctx(ex).map(|c| c.sess.user().no_users);
    if !(privileged_posting && in_call.is_some()) && in_call != Some(true) {
        return Err(HostError::not_implemented("P6", "application write security provider").into());
    }
    let st = model
        .storage_of(set.obj)
        .ok_or_else(|| internal("the register has no storage"))?;
    let own_exchange = || {
        st.service.iter().any(|(p, _)| p == role::CHANGE_RECORDS)
            && set.exchange.borrow().as_ref().is_some_and(|e| {
                !e.auto_fill() || e.sender_ref().is_some() || e.recipients_cleared()
            })
    };
    let unregistered = || refuse_write("регистрация изменений регистра");
    if own_exchange() {
        return Err(unregistered().into());
    }
    let map = app.store().storage();
    let info = map
        .try_table(st.main)
        .ok_or_else(|| internal("no main table of the register"))?;
    let area = area_of(app, info, "разделённые данные")?;
    let coa = chart(app, def).ok_or_else(|| refuse_write("регистр без плана счетов"))?;
    let chart = chart_tables(app, coa)?;
    let rules = rules(
        app,
        def,
        coa,
        map.table(chart.main),
        chart.ext.map(|t| map.table(t)),
    )?;
    let recorder_def = def
        .fields
        .iter()
        .find(|f| f.std == Some(StdAttr::Recorder))
        .ok_or_else(|| internal("a register without a recorder"))?;
    let recorder_field = info
        .field_by_std(StdField::Recorder)
        .ok_or_else(|| internal("a register without a recorder"))?;
    let by_recorder = info
        .indexes
        .iter()
        .position(|ix| {
            ix.unique
                && ix.prefix == area.len()
                && ix.fields.get(ix.prefix) == Some(&recorder_field)
        })
        .and_then(|p| u16::try_from(p).ok())
        .map(IndexId::Named)
        .ok_or_else(|| refuse_write("нет уникального индекса регистратора"))?;
    let recorder = crate::values::field::to_field(
        app,
        recorder_def,
        &crate::values::refs::ref_value(app, r)?,
    )?;
    let ed = st
        .service
        .iter()
        .find(|(p, _)| p == role::EXT_DIMENSIONS_VALUES)
        .map(|(_, t)| *t);
    let in_main = [StdField::ValueDt, StdField::ValueCt, StdField::Value];
    let given_only = || set.loading() && !in_main.iter().any(|s| info.field_by_std(*s).is_some());
    let ed_by_recorder = match ed {
        None => None,
        Some(t) => {
            let (ix, ed_area) = ext_by_recorder(app, t)?;
            let mut key = ed_area.clone();
            key.push(recorder.clone());
            Some((t, ix, key, ed_area))
        }
    };
    set.events(ex, def, crate::events::Event::BeforeWrite)?;
    if own_exchange() {
        return Err(unregistered().into());
    }
    let records: Vec<Rc<AccRecord>> = set.records.borrow().clone();
    let mut prepared = Vec::with_capacity(records.len());
    for record in &records {
        ex.charge(1)?;
        let mut cells = record.cells.borrow().clone();
        let mut filled = Vec::with_capacity(cells.len());
        for v in &cells {
            filled.push(crate::events::filled(ex, v));
        }
        for (v, c) in cells.iter_mut().zip(&set.layout.cols) {
            if !c.flagged || !matches!(v, Value::Undefined | Value::Null) {
                continue;
            }
            *v = match def.fields.get(c.field) {
                Some(f) if !set.loading() => default_of(app, f)?,
                _ => Value::Null,
            };
        }
        let mut ext: [Vec<(FV, Value, String)>; 2] = [Vec::new(), Vec::new()];
        for side in [Side::Dt, Side::Ct] {
            let entries = record.ext(side).entries.borrow().clone();
            for (k, v) in entries {
                let stored = crate::values::field::to_field(app, recorder_def, &k)?;
                let shown = ex
                    .present(&k)
                    .map_err(bsl_vm::CallError::Exc)?
                    .to_string_lossy();
                if let Some(slot) = ext.get_mut(side_index(side)) {
                    slot.push((stored, v, shown));
                }
            }
        }
        prepared.push(Prepared { cells, filled, ext });
    }
    let col_of = |field: usize, side: Option<Side>| {
        set.layout
            .cols
            .iter()
            .position(|c| c.field == field && (c.side.is_none() || c.side == side))
    };
    let std_col = |a: StdAttr| {
        set.layout
            .cols
            .iter()
            .position(|c| def.fields.get(c.field).is_some_and(|f| f.std == Some(a)))
    };
    let field_name = |rule: &Rule| {
        def.fields
            .get(rule.field)
            .map(|f| crate::types::synonym(&f.synonym, &f.name, &model.lang_code))
            .unwrap_or_default()
    };
    let debit = bsl_stdlib::api::system_enum_value("ВидДвиженияБухгалтерии", "Дебет");
    let credit = bsl_stdlib::api::system_enum_value("ВидДвиженияБухгалтерии", "Кредит");
    let same = |a: &Option<Value>, b: &Value| {
        a.as_ref().is_some_and(|x| {
            matches!(
                (bsl_stdlib::enums::as_enum_value(x), bsl_stdlib::enums::as_enum_value(b)),
                (Some(p), Some(q)) if p.type_idx() == q.type_idx() && p.name_en() == q.name_en()
            )
        })
    };
    if crate::data_lock::lock_for_write(app, txn, def).is_err() {
        return Err(crate::data_lock::conflict().into());
    }
    let registration = crate::changes::of_records(ex, app, set.obj)?;
    let change_key = match &registration {
        Some(g) => g.changes.key_recorder(&recorder)?,
        None => Vec::new(),
    };
    let corr = set.layout.correspondence;
    let loading = set.loading();
    let given_only = given_only();
    if !corr {
        for p in &mut prepared {
            let kind = std_col(StdAttr::RecordType).and_then(|c| p.cells.get(c));
            if kind.is_some_and(|k| same(&credit, k)) {
                p.ext.swap(side_index(Side::Dt), side_index(Side::Ct));
            }
        }
    }
    let account_columns = [StdAttr::AccountDr, StdAttr::AccountCr, StdAttr::Account].map(std_col);
    let scale = ed.map(|t| map.table(t)).and_then(|t| {
        let at = t.field_by_std(StdField::Value)?;
        let field = t.fields.get(usize::from(at.0))?;
        let mut columns = t.columns.get(field.columns.clone())?.iter();
        columns.find_map(|c| match c.ty {
            ibschema::columns::ColType::N(_, scale) => usize::try_from(scale).ok(),
            _ => None,
        })
    });
    let fixed_values = ed.map(|t| map.table(t)).is_some_and(|t| {
        let field = (t.field_by_std(StdField::Value)).and_then(|f| t.fields.get(usize::from(f.0)));
        let columns = field.and_then(|f| t.columns.get(f.columns.clone()));
        columns
            .is_some_and(|c| (c.iter()).any(|c| matches!(c.ty, ibschema::columns::ColType::NC(_))))
    });
    let empty = empty_kinds(ex, set, txn, &chart, &rules, &prepared, &account_columns)?;
    let Ok(mut empty) = empty else {
        let what = "В записях используется счета со ссылками на несуществующие виды субконто";
        return Err(invalid(app, def, what, None).into());
    };
    empty.scale = scale.unwrap_or(0);
    let written = txn.with_write(
        &**app,
        |w| -> ibschema::store::StoreResult<Result<Written, HostError>> {
            let mut key = area.clone();
            key.push(recorder.clone());
            let mut accounts: Vec<(ibschema::values::RefId, Option<AccountData>)> = Vec::new();
            let mut old_main = Vec::new();
            for x in w.range(
                st.main,
                by_recorder,
                Bound::Included(&key),
                Bound::Included(&key),
                Direction::Forward,
            )? {
                old_main.push(x?);
            }
            let mut old_ed = Vec::new();
            if let Some((t, ix, ed_key, _)) = &ed_by_recorder {
                for x in w.range(
                    *t,
                    *ix,
                    Bound::Included(ed_key),
                    Bound::Included(ed_key),
                    Direction::Forward,
                )? {
                    let (h, row) = x?;
                    old_ed.push((*t, h, row));
                }
            }
            if !(old_main.is_empty() && records.is_empty())
                && let Err(e) = crate::totals::check_accounting(app, &*w, def)
            {
                return Ok(Err(e));
            }
            let values_apart = ed.map(|t| map.table(t)).filter(|_| {
                let of = [StdField::ValueDt, StdField::ValueCt, StdField::Value];
                !of.iter().any(|s| info.field_by_std(*s).is_some())
            });
            let stored_apart = match values_apart {
                Some(einfo) => match apart(einfo, old_ed.iter().map(|(_, _, row)| row)) {
                    Ok(a) => Some(a),
                    Err(e) => return Ok(Err(e)),
                },
                None => None,
            };
            let stored = Stored {
                def,
                info,
                rules: &rules,
                corr: set.layout.correspondence,
                apart: stored_apart,
            };
            let mut removed = Vec::new();
            let active = |row: &ibschema::Row| match stored.get(row, StdField::Active) {
                Some(FV::Bool(b)) => Some(*b),
                _ => None,
            };
            let old_active = match old_main.first() {
                Some((_, row)) => active(row),
                None => Some(true),
            };
            if old_active.is_none() || old_main.iter().any(|(_, row)| active(row) != old_active) {
                return Ok(Err(refuse_write(
                    "разная активность записей, которые снимаются",
                )));
            }
            let in_totals = old_active == Some(true);
            for (_, row) in old_main.iter().filter(|_| in_totals) {
                let plan = match stored.accounts(row) {
                    Ok(p) => p,
                    Err(e) => return Ok(Err(e)),
                };
                for (side, a) in plan {
                    let Some(a @ FV::Ref { id, .. }) = a else {
                        continue;
                    };
                    if !accounts.iter().any(|(x, _)| *x == id) {
                        let data = read_account(w, map, &chart, &rules, id)?;
                        accounts.push((id, data));
                    }
                    let Some(d) = accounts
                        .iter()
                        .find(|(x, _)| *x == id)
                        .and_then(|(_, d)| d.as_ref())
                    else {
                        return Ok(Err(refuse_write(
                            "счёт записи, которая снимается, не найден в плане счетов",
                        )));
                    };
                    let s = match stored.side(row, side, a, d) {
                        Ok(s) => s,
                        Err(e) => return Ok(Err(e)),
                    };
                    if stored.lacks_kind(row, side, d) {
                        match crate::totals::has_accounting_rows(app, &*w, def, s.0, &s.1) {
                            Ok(true) => {}
                            Ok(false) => return Ok(Err(kinds_changed())),
                            Err(e) => return Ok(Err(e)),
                        }
                    }
                    removed.push(s);
                }
            }
            let mut main_rows = Vec::new();
            let mut ed_rows = Vec::new();
            let mut sides = Vec::new();
            let mut balance: Vec<(bsl_prim::Number, bsl_prim::Number)> = Vec::new();
            for (n, p) in prepared.iter().enumerate() {
                let line = n + 1;
                let bad = |what: &str| {
                    if loading {
                        Ok(Err(refuse_write(&format!(
                            "проверка записи при загрузке: {what}"
                        ))))
                    } else {
                        Ok(Err(invalid(app, def, what, Some(line))))
                    }
                };
                let account_of = |a: StdAttr| -> Option<RefValue> {
                    std_col(a)
                        .and_then(|c| p.cells.get(c))
                        .and_then(as_ref)
                        .filter(|r| !r.is_empty())
                };
                let mut plan: Vec<(Side, Option<RefValue>)> = Vec::new();
                if corr {
                    plan.push((Side::Dt, account_of(StdAttr::AccountDr)));
                    plan.push((Side::Ct, account_of(StdAttr::AccountCr)));
                } else {
                    let kind = std_col(StdAttr::RecordType)
                        .and_then(|c| p.cells.get(c))
                        .cloned()
                        .unwrap_or(Value::Undefined);
                    let side = if same(&debit, &kind) {
                        Side::Dt
                    } else if same(&credit, &kind) {
                        Side::Ct
                    } else {
                        return Ok(Err(refuse_write("вид движения не задан")));
                    };
                    plan.push((side, account_of(StdAttr::Account)));
                }
                for (_, a) in &plan {
                    if let Some(a) = a
                        && !accounts.iter().any(|(id, _)| *id == a.id)
                    {
                        let data = read_account(w, map, &chart, &rules, a.id)?;
                        accounts.push((a.id, data));
                    }
                }
                let data_of = |a: &Option<RefValue>| -> Option<&AccountData> {
                    a.as_ref()
                        .and_then(|a| accounts.iter().find(|(id, _)| *id == a.id))
                        .and_then(|(_, d)| d.as_ref())
                };
                if plan
                    .iter()
                    .any(|(_, a)| a.is_some() && data_of(a).is_none())
                {
                    return Ok(Err(refuse_write("счёт не найден в плане счетов")));
                }
                let first = plan.first().map(|(s, _)| *s).unwrap_or(Side::Dt);
                if corr {
                    let none = None;
                    let dt = plan.first().map_or(&none, |(_, a)| a);
                    let ct = plan.get(1).map_or(&none, |(_, a)| a);
                    match (data_of(dt), data_of(ct)) {
                        _ if loading => {}
                        (None, None) => return bad("Не заполнены оба счета!"),
                        (Some(d), None) if !d.off_balance => {
                            return bad("Не заполнен счет кредита");
                        }
                        (None, Some(c)) if !c.off_balance => {
                            return bad("Не заполнен счет дебета");
                        }
                        (Some(d), Some(c)) if d.off_balance != c.off_balance => {
                            return bad(
                                "Корреспонденция между балансовыми и забалансовыми счетами",
                            );
                        }
                        _ => {}
                    }
                } else if plan.first().is_none_or(|(_, a)| data_of(a).is_none()) {
                    return Ok(Err(refuse_write("пустой счёт")));
                }
                for (side, a) in &plan {
                    let entries = p
                        .ext
                        .get(side_index(*side))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let kinds = data_of(a).map(|d| d.kinds.as_slice()).unwrap_or(&[]);
                    for (k, _, shown) in entries {
                        if loading || a.is_none() {
                            continue;
                        }
                        if !kinds.iter().any(|(x, _)| x == k) {
                            return bad(&format!(
                                "Вид субконто \"{shown}\" не доступен для данной записи!"
                            ));
                        }
                    }
                }
                for rule in &rules {
                    let Some(flag) = rule.flag else { continue };
                    if loading && !(corr && rule.balance) {
                        continue;
                    }
                    let sides: Vec<Side> = if corr && !rule.balance {
                        vec![Side::Dt, Side::Ct]
                    } else if corr {
                        return Ok(Err(refuse_write("балансовое поле с признаком учёта")));
                    } else {
                        vec![first]
                    };
                    for side in sides {
                        let account = plan
                            .iter()
                            .find(|(s, _)| *s == side)
                            .and_then(|(_, a)| data_of(a));
                        let on =
                            account.is_some_and(|d| d.flags.iter().any(|(f, v)| *f == flag && *v));
                        let col = col_of(rule.field, if corr { Some(side) } else { None });
                        if !on && col.and_then(|c| p.filled.get(c)).copied().unwrap_or(false) {
                            return bad(&format!(
                                "Поле \"{}\" должно быть пустым!",
                                field_name(rule)
                            ));
                        }
                    }
                }
                let mut row = crate::predefined::blank_row(app, info, &[]);
                let mut seen: Vec<(StdField, usize)> = Vec::new();
                for (fi, fld) in info.fields.iter().enumerate() {
                    if let Some(i) = info
                        .separators
                        .iter()
                        .position(|x| usize::from(x.field.0) == fi)
                    {
                        if let (Some(slot), Some(v)) = (row.get_mut(fi), area.get(i)) {
                            *slot = v.clone();
                        }
                        continue;
                    }
                    let v = match (fld.std, fld.md) {
                        (Some(StdField::Period), _) => {
                            match std_col(StdAttr::Period).and_then(|c| p.cells.get(c)) {
                                Some(Value::Date(d)) if *d != BslDate::EMPTY => {
                                    match crate::values::field::to_field(
                                        app,
                                        recorder_def,
                                        &Value::Date(*d),
                                    ) {
                                        Ok(v) => v,
                                        Err(e) => return Ok(Err(e)),
                                    }
                                }
                                _ => return Ok(Err(refuse_write("пустой период записи"))),
                            }
                        }
                        (Some(StdField::PeriodAdjustment), _) => {
                            FV::Number(ibschema::Numeric::from_i64(0))
                        }
                        (Some(StdField::Recorder), _) => recorder.clone(),
                        (Some(StdField::LineNo), _) => FV::Number(ibschema::Numeric::from_i64(
                            i64::try_from(line).unwrap_or(i64::MAX),
                        )),
                        (Some(StdField::Active), _) => {
                            match std_col(StdAttr::Active).and_then(|c| p.cells.get(c)) {
                                Some(Value::Bool(true)) => FV::Bool(true),
                                _ => return Ok(Err(refuse_write("неактивная запись"))),
                            }
                        }
                        (
                            Some(
                                s @ (StdField::AccountDt | StdField::AccountCt | StdField::Account),
                            ),
                            _,
                        ) => {
                            let a = match s {
                                StdField::AccountDt => StdAttr::AccountDr,
                                StdField::AccountCt => StdAttr::AccountCr,
                                _ => StdAttr::Account,
                            };
                            let cell = std_col(a)
                                .and_then(|c| p.cells.get(c))
                                .cloned()
                                .unwrap_or(Value::Undefined);
                            match crate::values::field::to_field(app, recorder_def, &cell) {
                                Ok(v) => v,
                                Err(e) => return Ok(Err(e)),
                            }
                        }
                        (Some(StdField::Correspond), _) if !corr => {
                            FV::Number(ibschema::Numeric::from_i64(i64::from(first == Side::Ct)))
                        }
                        (
                            Some(
                                s @ (StdField::ValueDt
                                | StdField::KindDt
                                | StdField::ValueCt
                                | StdField::KindCt
                                | StdField::Value
                                | StdField::Kind),
                            ),
                            _,
                        ) => {
                            let i = seen.iter().filter(|(x, _)| *x == s).count();
                            seen.push((s, fi));
                            let side = if matches!(s, StdField::ValueCt | StdField::KindCt) {
                                Side::Ct
                            } else if corr {
                                Side::Dt
                            } else {
                                first
                            };
                            let account = plan
                                .iter()
                                .find(|(x, _)| *x == side)
                                .and_then(|(_, a)| data_of(a));
                            match account.and_then(|d| d.kinds.get(i)) {
                                None => FV::Null,
                                Some((kind, _)) => {
                                    if matches!(
                                        s,
                                        StdField::KindDt | StdField::KindCt | StdField::Kind
                                    ) {
                                        kind.clone()
                                    } else {
                                        let entries = p
                                            .ext
                                            .get(side_index(side))
                                            .map(Vec::as_slice)
                                            .unwrap_or(&[]);
                                        match ext_value(app, recorder_def, entries, kind, &empty) {
                                            Ok(v) => v,
                                            Err(e) => return Ok(Err(e)),
                                        }
                                    }
                                }
                            }
                        }
                        (None, Some(md)) => {
                            let Some(rule) = rules.iter().find(|r| {
                                def.fields.get(r.field).is_some_and(|f| f.md == Some(md))
                            }) else {
                                return Ok(Err(refuse_write(&format!("поле {}", fld.name))));
                            };
                            let side = match fld.side {
                                Some(ibschema::names::Side::Dr) => Some(Side::Dt),
                                Some(ibschema::names::Side::Cr) => Some(Side::Ct),
                                None => None,
                            };
                            let off = rule.flag.is_some_and(|flag| {
                                let s = side.unwrap_or(first);
                                let account = plan
                                    .iter()
                                    .find(|(x, _)| *x == s)
                                    .and_then(|(_, a)| data_of(a));
                                !loading
                                    && !account.is_some_and(|d| {
                                        d.flags.iter().any(|(f, v)| *f == flag && *v)
                                    })
                            });
                            if off {
                                FV::Null
                            } else {
                                let cell = col_of(rule.field, side)
                                    .and_then(|c| p.cells.get(c))
                                    .cloned()
                                    .unwrap_or(Value::Undefined);
                                match crate::values::field::to_field(app, recorder_def, &cell) {
                                    Ok(v) => v,
                                    Err(e) => return Ok(Err(e)),
                                }
                            }
                        }
                        (None, None) if ed_hash_side(&fld.name).is_some() => FV::Null,
                        _ => return Ok(Err(refuse_write(&format!("поле {}", fld.name)))),
                    };
                    if let Some(slot) = row.get_mut(fi) {
                        *slot = v;
                    }
                }
                for (fi, fld) in info.fields.iter().enumerate() {
                    let Some(dt) = ed_hash_side(&fld.name) else {
                        continue;
                    };
                    let side = match dt {
                        Some(true) => Side::Dt,
                        Some(false) => Side::Ct,
                        None => first,
                    };
                    let account = plan
                        .iter()
                        .find(|(x, _)| *x == side)
                        .and_then(|(_, a)| data_of(a));
                    let entries = (p.ext.get(side_index(side))).map_or(&[][..], Vec::as_slice);
                    let kinds: Vec<&FV> = if loading {
                        entries.iter().map(|(kind, _, _)| kind).collect()
                    } else {
                        account.map_or_else(Vec::new, |d| d.kinds.iter().map(|(k, _)| k).collect())
                    };
                    let values = (kinds.into_iter())
                        .map(|kind| {
                            let value = ext_value(app, recorder_def, entries, kind, &empty)?;
                            Ok((kind, value))
                        })
                        .collect::<Result<Vec<_>, HostError>>();
                    let hashed = values.and_then(|values| {
                        EdHashKey {
                            info,
                            def,
                            rules: &rules,
                            corr,
                            fixed_values,
                            loading,
                        }
                        .hash(&row, side, account, &values)
                    });
                    match hashed {
                        Ok(h) => {
                            if let Some(slot) = row.get_mut(fi) {
                                *slot = FV::Number(ibschema::Numeric::from_i64(i64::from(h)));
                            }
                        }
                        Err(e) => return Ok(Err(e)),
                    }
                }
                if let Some(t) = ed {
                    let einfo = map.table(t);
                    for (side, a) in &plan {
                        let entries = p
                            .ext
                            .get(side_index(*side))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        let mut kinds: Vec<&FV> = data_of(a)
                            .filter(|_| !given_only)
                            .map_or_else(Vec::new, |d| d.kinds.iter().map(|(k, _)| k).collect());
                        let of_account = kinds.len();
                        if loading {
                            let given = entries.iter().map(|(k, _, _)| k);
                            let others: Vec<&FV> = given.filter(|k| !kinds.contains(k)).collect();
                            kinds.extend(others);
                        }
                        if kinds.len() > of_account {
                            kinds.sort_by_key(|k| match k {
                                FV::Ref { id, .. } => id.0,
                                _ => [0; 16],
                            });
                        }
                        for kind in kinds {
                            let mut er = crate::predefined::blank_row(app, einfo, &[]);
                            let ed_area = ed_by_recorder
                                .as_ref()
                                .map(|(_, _, _, a)| a.as_slice())
                                .unwrap_or(&[]);
                            for (fi, fld) in einfo.fields.iter().enumerate() {
                                if let Some(i) = einfo
                                    .separators
                                    .iter()
                                    .position(|x| usize::from(x.field.0) == fi)
                                {
                                    if let (Some(slot), Some(v)) = (er.get_mut(fi), ed_area.get(i))
                                    {
                                        *slot = v.clone();
                                    }
                                    continue;
                                }
                                let v = match fld.std {
                                    Some(StdField::Period) => row
                                        .get(usize::from(
                                            info.field_by_std(StdField::Period).map_or(0, |f| f.0),
                                        ))
                                        .cloned()
                                        .unwrap_or(FV::Null),
                                    Some(StdField::PeriodAdjustment) => {
                                        FV::Number(ibschema::Numeric::from_i64(0))
                                    }
                                    Some(StdField::Recorder) => recorder.clone(),
                                    Some(StdField::LineNo) => {
                                        FV::Number(ibschema::Numeric::from_i64(
                                            i64::try_from(line).unwrap_or(i64::MAX),
                                        ))
                                    }
                                    Some(StdField::Correspond) => FV::Number(
                                        ibschema::Numeric::from_i64(i64::from(*side == Side::Ct)),
                                    ),
                                    Some(StdField::Kind) => kind.clone(),
                                    Some(StdField::Value) => {
                                        match ext_value(app, recorder_def, entries, kind, &empty) {
                                            Ok(v) => v,
                                            Err(e) => return Ok(Err(e)),
                                        }
                                    }
                                    _ => {
                                        return Ok(Err(refuse_write(&format!(
                                            "поле {} значений субконто",
                                            fld.name
                                        ))));
                                    }
                                };
                                if let Some(slot) = er.get_mut(fi) {
                                    *slot = v;
                                }
                            }
                            ed_rows.push((t, er));
                        }
                    }
                }
                for (side, a) in &plan {
                    let (Some(a), Some(d)) = (a, data_of(a)) else {
                        continue;
                    };
                    let account = match crate::values::refs::ref_value(app, *a)
                        .and_then(|v| crate::values::field::to_field(app, recorder_def, &v))
                    {
                        Ok(v) => v,
                        Err(e) => return Ok(Err(e)),
                    };
                    let mut dims = Vec::new();
                    let mut res = Vec::new();
                    let mut off = Vec::new();
                    for rule in &rules {
                        let Some(f) = def.fields.get(rule.field) else {
                            continue;
                        };
                        if f.role == FieldRole::Attribute {
                            continue;
                        }
                        let col_side = if corr && !rule.balance {
                            Some(*side)
                        } else {
                            None
                        };
                        let on = loading
                            || rule
                                .flag
                                .is_none_or(|flag| d.flags.iter().any(|(g, v)| *g == flag && *v));
                        let cell = col_of(rule.field, col_side)
                            .and_then(|c| p.cells.get(c))
                            .cloned()
                            .unwrap_or(Value::Undefined);
                        match f.role {
                            FieldRole::Dimension => dims.push(if on {
                                match crate::values::field::to_field(app, f, &cell) {
                                    Ok(v) => v,
                                    Err(e) => return Ok(Err(e)),
                                }
                            } else {
                                FV::Null
                            }),
                            FieldRole::Resource => {
                                off.push(d.off(rule));
                                if !on || matches!(cell, Value::Null) {
                                    res.push(None);
                                    continue;
                                }
                                let Value::Number(n) = cell else {
                                    return Ok(Err(refuse_write(&format!(
                                        "ресурс {} не число",
                                        f.name
                                    ))));
                                };
                                if rule.balance && !d.off_balance {
                                    let i = res.len();
                                    if balance.len() <= i {
                                        balance.resize(
                                            i + 1,
                                            (bsl_prim::Number::zero(), bsl_prim::Number::zero()),
                                        );
                                    }
                                    if let Some(b) = balance.get_mut(i) {
                                        if *side == Side::Dt {
                                            b.0 = b.0.add(&n)
                                        } else {
                                            b.1 = b.1.add(&n)
                                        }
                                    }
                                }
                                let signed = if *side == Side::Dt { n } else { n.neg() };
                                match query_ir::convert::number_from_q(&signed) {
                                    Some(v) => res.push(Some(v)),
                                    None => {
                                        return Ok(Err(refuse_write(&format!(
                                            "ресурс {}",
                                            f.name
                                        ))));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    let of_kinds = |all: bool| -> Result<Vec<FV>, HostError> {
                        d.kinds
                            .iter()
                            .map(|(kind, only)| {
                                if *only && !all {
                                    return Ok(FV::Null);
                                }
                                let entries = p
                                    .ext
                                    .get(side_index(*side))
                                    .map(Vec::as_slice)
                                    .unwrap_or(&[]);
                                if given_only && !entries.iter().any(|(k, _, _)| k == kind) {
                                    return Ok(FV::Undefined);
                                }
                                ext_value(app, recorder_def, entries, kind, &empty)
                            })
                            .collect::<Result<_, HostError>>()
                    };
                    let (values, turnover_values) = match (of_kinds(false), of_kinds(true)) {
                        (Ok(v), Ok(t)) => (v, t),
                        (Err(e), _) | (_, Err(e)) => return Ok(Err(e)),
                    };
                    let period = match info
                        .field_by_std(StdField::Period)
                        .and_then(|f| row.get(usize::from(f.0)))
                    {
                        Some(FV::Date(d)) => *d,
                        _ => return Ok(Err(refuse_write("пустой период записи"))),
                    };
                    sides.push((
                        d.kinds.len(),
                        crate::totals::AccSide {
                            account,
                            dims,
                            values,
                            res,
                            off,
                            period,
                            debit: *side == Side::Dt,
                            turnover_values,
                        },
                    ));
                }
                main_rows.push(row);
            }
            if !corr && balance.iter().any(|(d, c)| !d.sub(c).is_zero()) {
                return Ok(Err(if loading {
                    refuse_write("проверка записи при загрузке: Нарушен баланс")
                } else {
                    invalid(app, def, "Нарушен баланс", None)
                }));
            }
            let hashless = |row: &ibschema::Row| -> ibschema::Row {
                (row.iter().zip(&info.fields))
                    .map(|(v, f)| match ed_hash_side(&f.name) {
                        Some(_) => FV::Null,
                        None => v.clone(),
                    })
                    .collect()
            };
            let same = old_main.len() == main_rows.len()
                && old_main
                    .iter()
                    .zip(&main_rows)
                    .all(|((_, a), b)| super::accum::same_row(&hashless(a), &hashless(b)))
                && same_ext(&old_ed, &ed_rows);
            if same {
                if loading {
                    for ((h, old), new) in old_main.iter().zip(&main_rows).skip(1) {
                        if !super::accum::same_row(old, new) {
                            w.update(st.main, *h, new)?;
                        }
                    }
                }
                removed.clear();
                sides.clear();
                main_rows.clear();
                old_main.clear();
            } else {
                for (h, _) in &old_main {
                    w.delete(st.main, *h)?;
                }
                for (t, h, _) in &old_ed {
                    w.delete(*t, *h)?;
                }
                for row in &main_rows {
                    w.insert(st.main, row)?;
                }
                for (t, row) in &ed_rows {
                    w.insert(*t, row)?;
                }
            }
            let removed_rows: Vec<ibschema::Row> = old_main
                .into_iter()
                .filter(|_| in_totals)
                .map(|(_, r)| r)
                .collect();
            if let Some(g) = &registration {
                let nodes = g.nodes(&*w)?;
                g.apply(w, &nodes, &change_key)?;
            }
            Ok(Ok((removed, removed_rows, sides, main_rows)))
        },
    );
    let (removed, removed_rows, sides, main_rows) = written.map_err(|e| e.call_error(ex))??;
    let plan = txn
        .with_write(&**app, |w| {
            Ok(crate::totals::plan_accounting(
                app,
                &*w,
                def,
                st.main,
                crate::totals::AccMovements {
                    sides: &removed,
                    records: &removed_rows,
                },
                crate::totals::AccMovements {
                    sides: &sides,
                    records: &main_rows,
                },
            ))
        })
        .map_err(|e| e.call_error(ex))??;
    crate::totals::apply(txn, app, &plan).map_err(|e| e.call_error(ex))?;
    for (record, p) in records.iter().zip(&prepared) {
        for (column, side) in account_columns.iter().zip([Side::Dt, Side::Ct, Side::Dt]) {
            let Some(account) = column.and_then(|c| p.cells.get(c)).and_then(as_ref) else {
                continue;
            };
            let kind = std_col(StdAttr::RecordType).and_then(|c| p.cells.get(c));
            let side = if !corr && kind.is_some_and(|k| same(&credit, k)) {
                Side::Ct
            } else {
                side
            };
            let of = empty.accounts.iter().find(|(id, _)| *id == account.id);
            let given = p
                .ext
                .get(side_index(side))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            for kind in of.into_iter().flat_map(|(_, kinds)| kinds) {
                if given_only || given.iter().any(|(k, _, _)| k == kind) {
                    continue;
                }
                if let Some((_, value)) = empty.values.iter().find(|(k, _)| k == kind) {
                    let kind = crate::values::field::from_field(app, recorder_def, kind)?;
                    let shown = if corr { side } else { Side::Dt };
                    record.ext(shown).place(ex, &kind, value.clone())?;
                }
            }
        }
    }
    let recorder = crate::values::refs::ref_value(app, r)?;
    for (n, record) in records.iter().enumerate() {
        record.stamp(n + 1, &recorder);
    }
    set.state.modified.set(false);
    set.events(ex, def, crate::events::Event::OnWrite)?;
    crate::commit_guard::guard(app, txn, set.obj);
    Ok(())
}

fn write_manager(ex: &mut Execution, set: &AccSet, args: &[Arg]) -> CallResult<()> {
    if !args.is_empty() {
        return Err(refuse_write("параметр Замещать").into());
    }
    let item = &set.filter.item;
    let Some(r) = set.recorder().filter(|_| item.used.get()) else {
        return Err(refuse_write("нет отбора по регистратору").into());
    };
    let app = set.app.clone();
    let txn = crate::txn::CallTxn::of_call(ex)
        .ok_or_else(|| internal("the write of a record set outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    txn.begin();
    let ended = match store(ex, &app, &txn, set, r, false)
        .and_then(|()| crate::event_log::records_written(ex, &app, set.obj, Some(r)))
    {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    ended.map(|_| ())?;
    set.state.done.set(true);
    Ok(())
}

fn write_own(ex: &mut Execution, set: &AccSet, args: &[Arg]) -> CallResult<()> {
    let replacing = match args.len() {
        0 => true,
        1 => matches!(super::arg_value(ex, args, 0)?, Value::Bool(true)),
        _ => false,
    };
    if !replacing {
        return Err(refuse_write("параметр Замещать").into());
    }
    let Some(r) = set.document.get() else {
        return Err(refuse_write("набор нового документа").into());
    };
    if !set.filter.item.used.get() || set.recorder() != Some(r) {
        return Err(refuse_write("отбор изменён").into());
    }
    let app = set.app.clone();
    let txn = crate::txn::CallTxn::of_call(ex)
        .ok_or_else(|| internal("the write of a record set outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    txn.begin();
    let modified = set.state.modified.get();
    let ended = match store(ex, &app, &txn, set, r, set.posting.get()) {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    if ended.is_err() && !set.posting.get() {
        set.state.modified.set(modified);
    }
    ended?;
    set.state.modified.set(false);
    Ok(())
}

fn set_subscriptions(app: &Application, def: &ObjDef) -> Vec<(String, usize)> {
    let kind = "cfg:AccountingRegisterRecordSet";
    let mut out: Vec<(String, usize)> = Vec::new();
    for s in &app.model().subscriptions {
        let names = s.source.atoms.iter().any(|a| match a {
            crate::model::TypeAtom::Platform(q) => {
                q.as_str() == kind
                    || q.strip_prefix(kind)
                        .and_then(|r| r.strip_prefix('.'))
                        .is_some_and(|n| fold_name(n) == fold_name(&def.name))
            }
            _ => false,
        });
        if !names {
            continue;
        }
        match out.iter_mut().find(|(e, _)| *e == s.event) {
            Some((_, n)) => *n += 1,
            None => out.push((s.event.clone(), 1)),
        }
    }
    out
}

impl AccSet {
    fn events(
        &self,
        ex: &mut Execution,
        def: &ObjDef,
        event: crate::events::Event,
    ) -> CallResult<()> {
        let source = self
            .me
            .upgrade()
            .ok_or_else(|| internal("the record set is gone"))?;
        let owner = crate::events::Owner {
            app: &self.app,
            def,
            module: self.module.borrow().clone(),
            source: Value::Object(source),
            category: "RecordSet",
        };
        let replacing = bsl_vm::Place::temp(Value::Bool(true));
        super::set_events::run(ex, &owner, event, &replacing, &self.state.writing)
    }
}

pub(crate) fn has_records(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<crate::txn::CallTxn>,
    reg: ObjId,
    r: RefValue,
) -> CallResult<bool> {
    use ibschema::names::StdField;
    use ibschema::storage::IndexId;
    use ibschema::store::Direction;
    use std::ops::Bound;
    let model = app.model();
    let def = model.obj(reg);
    let st = model
        .storage_of(reg)
        .ok_or_else(|| internal("the register has no storage"))?;
    let map = app.store().storage();
    let info = map
        .try_table(st.main)
        .ok_or_else(|| internal("no main table of the register"))?;
    let recorder_def = def
        .fields
        .iter()
        .find(|f| f.std == Some(StdAttr::Recorder))
        .ok_or_else(|| internal("a register without a recorder"))?;
    let area = area_of(app, info, "разделённые данные")?;
    let recorder_field = info
        .field_by_std(StdField::Recorder)
        .ok_or_else(|| internal("a register without a recorder"))?;
    let by_recorder = info
        .indexes
        .iter()
        .position(|ix| {
            ix.unique
                && ix.prefix == area.len()
                && ix.fields.get(ix.prefix) == Some(&recorder_field)
        })
        .and_then(|p| u16::try_from(p).ok())
        .map(IndexId::Named)
        .ok_or_else(|| refuse_write("нет уникального индекса регистратора"))?;
    let mut key = area;
    key.push(crate::values::field::to_field(
        app,
        recorder_def,
        &crate::values::refs::ref_value(app, r)?,
    )?);
    let mut view = txn.view(&**app).map_err(|e| e.call_error(ex))?;
    let found = view
        .txn()
        .range(
            st.main,
            by_recorder,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )
        .and_then(|mut rows| rows.next().transpose().map(|r| r.is_some()));
    found.map_err(|e| crate::read::store_error(&e).into())
}

pub(crate) fn remove_records(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<crate::txn::CallTxn>,
    reg: ObjId,
    r: RefValue,
) -> CallResult<()> {
    let handled = super::set_has_handlers(app, reg);
    if !handled && !has_records(ex, app, txn, reg, r)? {
        return register(ex, app, txn, reg, r);
    }
    let recorder = crate::values::refs::ref_value(app, r)?;
    let v = AccSet::create(ex, app, reg, None, Rc::default())?;
    let set = of(&v).ok_or_else(|| internal("an accounting set"))?;
    *set.filter.item.value.borrow_mut() = recorder;
    empty(ex, app, txn, set, r)
}

pub(crate) fn empty(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<crate::txn::CallTxn>,
    set: &AccSet,
    r: RefValue,
) -> CallResult<()> {
    set.records.borrow_mut().clear();
    set.state.modified.set(true);
    store(ex, app, txn, set, r, true)?;
    set.state.modified.set(false);
    Ok(())
}

fn register(
    ex: &mut Execution,
    app: &Arc<Application>,
    txn: &Rc<crate::txn::CallTxn>,
    reg: ObjId,
    r: RefValue,
) -> CallResult<()> {
    let Some(g) = crate::changes::of_records(ex, app, reg)? else {
        return Ok(());
    };
    let recorder_def = app
        .model()
        .obj(reg)
        .fields
        .iter()
        .find(|f| f.std == Some(StdAttr::Recorder))
        .ok_or_else(|| internal("a register without a recorder"))?;
    let key = g.changes.key_recorder(&crate::values::field::to_field(
        app,
        recorder_def,
        &crate::values::refs::ref_value(app, r)?,
    )?)?;
    txn.with_write(&**app, |w| {
        let nodes = g.nodes(&*w)?;
        g.apply(w, &nodes, &key)
    })
    .map_err(|e| e.call_error(ex))
}

pub(crate) fn of(v: &Value) -> Option<&AccSet> {
    v.as_object()?.as_any().downcast_ref::<AccSet>()
}

impl AccSet {
    pub(crate) fn modified(&self) -> bool {
        self.state.modified.get()
    }

    pub(crate) fn selected(&self) -> bool {
        self.state.selected.get()
    }

    pub(crate) fn select(&self, on: bool) {
        self.state.selected.set(on);
    }

    pub(crate) fn wrote(&self) {
        self.state.modified.set(false);
    }

    pub(crate) fn empty(&self) {
        self.records.borrow_mut().clear();
        self.state.modified.set(false);
    }

    pub(crate) fn begin_posting(&self, r: RefValue) -> CallResult<()> {
        if self.state.done.get() {
            return Err(refuse_write("набор после записи не наблюдён").into());
        }
        *self.filter.item.value.borrow_mut() = crate::values::refs::ref_value(&self.app, r)?;
        self.document.set(Some(r));
        Ok(())
    }

    pub(crate) fn close(&self) {
        self.state.selected.set(false);
        self.state.done.set(true);
    }

    pub(super) fn take_copy(&self, ex: &mut Execution, from: &AccSet) -> CallResult<()> {
        let mut records = Vec::new();
        for r in from.records.borrow().iter() {
            let copy = AccRecord::new(ex, self)?;
            copy.cells.replace(r.cells.borrow().clone());
            for (to, from) in [(&copy.dt, &r.dt), (&copy.ct, &r.ct)] {
                to.entries.replace(from.entries.borrow().clone());
            }
            records.push(copy);
        }
        self.records.replace(records);
        self.state.modified.set(from.state.modified.get());
        self.state.selected.set(from.state.selected.get());
        self.state.done.set(from.state.done.get());
        Ok(())
    }
}
