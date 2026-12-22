use super::{AccumFilter, AccumFilterItem, FIELD_BASE, recorder_of, template_member, type_of};
use crate::Application;
use crate::model::{FieldDef, FieldRole, ObjDef, ObjId, ObjKind, StdAttr};
use crate::read_budget as budget;
use crate::session::internal;
use crate::types::Category;
use crate::values::field::default_of;
use crate::values::refs::{RefValue, as_ref};
use bsl_prim::{BslDate, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    RetainedMemory, TypeId, Value,
};
use md_model::MdKind;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

mod edhash;

const SET: &str = "РегистрБухгалтерииНаборЗаписей";
const RECORD: &str = "РегистрБухгалтерииЗапись";
const EXT_DIMENSIONS: &str = "РегистрБухгалтерииСубконто";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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

#[derive(Clone, Debug)]
struct Col {
    field: usize,
    side: Option<Side>,
    name: String,
}

struct Layout {
    cols: Vec<Col>,
    correspondence: bool,
    max_ext: usize,
    kinds: Option<ObjId>,
    dimensions: bool,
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
            let paired = correspondence && role != FieldRole::Attribute && !balance(app, def, f);
            if paired {
                for side in [Side::Dt, Side::Ct] {
                    cols.push(Col {
                        field: i,
                        side: Some(side),
                        name: format!("{}{}", f.name, side.suffix()),
                    });
                }
            } else {
                cols.push(Col {
                    field: i,
                    side: None,
                    name: f.name.clone(),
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
        dimensions: def
            .fields
            .iter()
            .any(|f| f.std.is_none() && f.role == FieldRole::Dimension),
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
    obj: ObjId,
    ty: TypeId,
    filter: Rc<AccumFilter>,
    layout: Rc<Layout>,
    records: RefCell<Vec<Rc<AccRecord>>>,
    movements: bool,
    posting: Rc<Cell<bool>>,
    state: Rc<AccState>,
    module: RefCell<Option<bsl_vm::ModuleInstanceRef>>,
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
        });
        let ty = type_of(app, obj, Category::RecordSet)?;
        let set = Rc::new_cyclic(|me| AccSet {
            app: app.clone(),
            obj,
            ty,
            filter: Rc::new(AccumFilter { ty: fty, item }),
            layout: Rc::new(layout),
            records: RefCell::new(Vec::new()),
            movements,
            posting,
            state: Rc::default(),
            module: RefCell::new(None),
            exchange: RefCell::new(None),
            me: me.clone(),
        });
        if let Some(m) = app
            .modules()
            .of_object(obj, md_model::ModuleKind::RecordSetModule)
        {
            let compiled = app
                .modules()
                .compiled_or_fatal(m, ex.lang())
                .map_err(bsl_vm::CallError::Exc)?;
            let ctx: bsl_vm::ObjRef = Rc::new(AccSetCtx {
                set: Rc::downgrade(&set),
                ty,
            });
            let mi = ex
                .instantiate_weighted(
                    &compiled,
                    bsl_vm::ModuleContext::Object(ctx.clone()),
                    crate::objects::BODY_WEIGHT,
                )
                .map_err(bsl_vm::CallError::Exc)?;
            app.modules()
                .attach_layers(ex, m, &mi, &bsl_vm::ModuleContext::Object(ctx))
                .map_err(bsl_vm::CallError::Exc)?;
            *set.module.borrow_mut() = Some(mi);
        }
        Ok(Value::Object(set))
    }

    fn usable(&self, name: &str) -> Result<(), HostError> {
        if self.state.done.get() {
            return Err(refuse_set(&format!(
                "{name}: набор после записи не наблюдён"
            )));
        }
        if self.movements && !self.posting.get() && !self.state.writing.get() {
            return Err(refuse_set(&format!("{name}: набор движений документа")));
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

    fn columns(&self, ex: &mut Execution, member: &str) -> CallResult<Value> {
        if !self.layout.correspondence {
            return Err(refuse_set(&format!("{member}: регистр без корреспонденции")).into());
        }
        if self.layout.dimensions {
            return Err(refuse_set(&format!("{member}: регистр с измерениями")).into());
        }
        let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let list = ex.get_member(&table, "Колонки")?;
        for c in &self.layout.cols {
            let any = ex.construct_by_name("ОписаниеТипов", &mut [])?;
            let mut a = [Arg::Val(Value::from(c.name.as_str())), Arg::Val(any)];
            ex.call_method(&list, "Добавить", &mut a, true)?;
        }
        let mut a = [Arg::Val(Value::from("МоментВремени"))];
        let moment = ex.construct_by_name("ОписаниеТипов", &mut a)?;
        let mut a = [Arg::Val(Value::from("МоментВремени")), Arg::Val(moment)];
        ex.call_method(&list, "Добавить", &mut a, true)?;
        for name in self.ext_columns() {
            let any = ex.construct_by_name("ОписаниеТипов", &mut [])?;
            let mut a = [Arg::Val(Value::from(name.as_str())), Arg::Val(any)];
            ex.call_method(&list, "Добавить", &mut a, true)?;
        }
        Ok(table)
    }

    fn ext_columns(&self) -> Vec<String> {
        let mut out = Vec::new();
        for side in [Side::Dt, Side::Ct] {
            for i in 1..=self.layout.max_ext {
                out.push(format!("ВидСубконто{}{i}", side.suffix()));
                out.push(format!("Субконто{}{i}", side.suffix()));
            }
        }
        out
    }

    fn unload(&self, ex: &mut Execution) -> CallResult<Value> {
        let table = self.columns(ex, "Выгрузить")?;
        let empty_kind = match self.layout.kinds {
            Some(k) => crate::values::refs::empty_ref(&self.app, k)?,
            None => return Err(refuse_set("Выгрузить: план счетов без видов субконто").into()),
        };
        let records: Vec<Rc<AccRecord>> = self.records.borrow().clone();
        for record in records {
            let row = ex.call_method(&table, "Добавить", &mut [], true)?;
            let values = record.cells.borrow().clone();
            for (c, v) in self.layout.cols.iter().zip(values) {
                ex.set_member(&row, &c.name, v)?;
            }
            let empty = bsl_stdlib::api::new_point_in_time(ex, BslDate::EMPTY, &Value::Undefined)?;
            ex.set_member(&row, "МоментВремени", empty)?;
            for side in [Side::Dt, Side::Ct] {
                let entries = record.ext(side).entries.borrow().clone();
                for i in 0..self.layout.max_ext {
                    let (kind, value) = entries
                        .get(i)
                        .cloned()
                        .unwrap_or_else(|| (empty_kind.clone(), Value::Undefined));
                    ex.set_member(
                        &row,
                        &format!("ВидСубконто{}{}", side.suffix(), i + 1),
                        kind,
                    )?;
                    ex.set_member(&row, &format!("Субконто{}{}", side.suffix(), i + 1), value)?;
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
            Some((_, ru)) => Err(refuse_set(ru).into()),
            None => Err(refuse_set(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        if name == "Записывать" && self.movements && self.posting.get() && !self.state.done.get()
        {
            return match v {
                Value::Bool(true) => {
                    self.state.selected.set(true);
                    Ok(())
                }
                _ => Err(refuse_set("Записывать: значение не Истина в ОбработкаПроведения").into()),
            };
        }
        Err(refuse_set(&format!("{name} (запись)")).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let member = template_member(ex, self.ty, m);
        let name = member.map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        self.usable(&name)?;
        match member {
            Some((true, "Записать")) if !self.movements => {
                write_manager(ex, self, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "Количество")) if args.is_empty() => Ok(Value::from(
                i64::try_from(self.records.borrow().len()).unwrap_or(i64::MAX),
            )),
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
            Some((true, "Выгрузить")) if args.is_empty() => self.unload(ex),
            Some((true, "ВыгрузитьКолонки")) if args.is_empty() => {
                self.columns(ex, "ВыгрузитьКолонки")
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
            .ok_or_else(|| refuse_set("[]: индекс вне набора"))?;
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
        Ok(true)
    }
}

pub(crate) struct AccRecord {
    app: Arc<Application>,
    obj: ObjId,
    ty: TypeId,
    layout: Rc<Layout>,
    cells: RefCell<Vec<Value>>,
    recorder: Option<RefValue>,
    dt: Rc<ExtDims>,
    ct: Rc<ExtDims>,
    state: Rc<AccState>,
}

const EXT_DT: u32 = 0;
const EXT_CT: u32 = 1;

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
            recorder: set.recorder(),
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
                Some(StdAttr::RecordType) => Value::Undefined,
                Some(StdAttr::Recorder) if f.types.single().is_none() => Value::Undefined,
                Some(StdAttr::AccountDr | StdAttr::AccountCr | StdAttr::Account) => match coa {
                    Some(c) => crate::values::refs::empty_ref(&set.app, c)?,
                    None => return Err(refuse_set("регистр без плана счетов").into()),
                },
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

    fn read(&self, col: usize) -> CallResult<Value> {
        let (f, name) = self.field(col)?;
        let v = self
            .cells
            .borrow()
            .get(col)
            .cloned()
            .ok_or_else(|| internal("a cell of a record"))?;
        let unread = match f.std {
            Some(StdAttr::Recorder) => f.types.single().is_none(),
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
            Some(StdAttr::Recorder) if self.recorder.is_some() && as_ref(&v) == self.recorder => v,
            Some(StdAttr::Recorder) => {
                return Err(self
                    .refuse(&format!("{name}: значение не регистратор набора"))
                    .into());
            }
            Some(StdAttr::LineNumber) => {
                return Err(self.refuse(&format!("{name} (запись)")).into());
            }
            Some(StdAttr::RecordType) => {
                let kind = platform_catalog::catalog().find_type("ВидДвиженияБухгалтерии");
                match bsl_stdlib::enums::as_enum_value(&v) {
                    Some(e) if Some(e.type_idx()) == kind => v,
                    _ => {
                        return Err(self
                            .refuse(&format!("{name}: значение не ВидДвиженияБухгалтерии"))
                            .into());
                    }
                }
            }
            Some(StdAttr::Period) => match v {
                Value::Date(_) => v,
                _ => return Err(self.refuse(&format!("{name}: значение не Дата")).into()),
            },
            Some(StdAttr::Active) => match v {
                Value::Bool(_) => v,
                _ => return Err(self.refuse(&format!("{name}: значение не Булево")).into()),
            },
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

    fn find(&self, kind: RefValue) -> Option<usize> {
        self.entries
            .borrow()
            .iter()
            .position(|(k, _)| as_ref(k) == Some(kind))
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
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refuse(&name).into())
    }

    fn set(&self, ex: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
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
            Some((true, "Вставить")) if args.len() == 2 => {
                let kind = crate::meta::arg_value(ex, args, 0)?;
                let value = crate::meta::arg_value(ex, args, 1)?;
                let r = self.kind(&kind, "Вставить")?;
                if self.find(r).is_some() {
                    return Err(self.refuse("Вставить: вид уже вставлен").into());
                }
                budget::reserve(
                    ex,
                    budget::value_heap(&kind).saturating_add(budget::value_heap(&value)),
                )?;
                self.entries.borrow_mut().push((kind, value));
                self.state.modified.set(true);
                Ok(Value::Undefined)
            }
            Some((true, "Получить")) if args.len() == 1 => {
                let kind = crate::meta::arg_value(ex, args, 0)?;
                let r = self.kind(&kind, "Получить")?;
                Ok(self
                    .find(r)
                    .and_then(|i| self.entries.borrow().get(i).map(|(_, v)| v.clone()))
                    .unwrap_or(Value::Undefined))
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        (fold_name(name) == fold_name("Получить") || fold_name(name) == fold_name("Get"))
            .then_some(MemberId(FIELD_BASE))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m.0 == FIELD_BASE).then_some(MemberKind::Method {
            is_function: true,
            min_args: 1,
            max_args: Some(1),
        })
    }

    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        let r = self.kind(key, "[]")?;
        self.find(r)
            .and_then(|i| self.entries.borrow().get(i).map(|(_, v)| v.clone()))
            .ok_or_else(|| self.refuse("[]: вид не вставлен").into())
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let r = self.kind(key, "[] (запись)")?;
        budget::reserve(ex, budget::value_heap(&v))?;
        match self.find(r) {
            Some(i) => {
                if let Some(e) = self.entries.borrow_mut().get_mut(i) {
                    e.1 = v;
                }
            }
            None => {
                budget::reserve(ex, budget::value_heap(key))?;
                self.entries.borrow_mut().push((key.clone(), v));
            }
        }
        self.state.modified.set(true);
        Ok(())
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
}

struct AccountData {
    off_balance: bool,
    flags: Vec<(ibschema::storage::FieldId, bool)>,
    kinds: Vec<(ibschema::fields::FieldValue, bool)>,
}

struct Chart {
    main: ibschema::storage::TableId,
    number: u32,
    ext: ibschema::storage::TableId,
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

pub(crate) fn ext_flagged(app: &Application, def: &ObjDef) -> Option<String> {
    let md = md_of(app, def)?;
    def.fields.iter().find_map(|f| {
        let (Some(id), None) = (f.md, f.std) else {
            return None;
        };
        let child = md.children.iter().find(|c| c.id == id)?;
        matches!(child.prop("ExtDimensionAccountingFlag"),
            Some(md_model::Value::Ref(r)) if r.id.is_some() || !r.name.is_empty())
        .then(|| f.name.clone())
    })
}

fn rules(
    app: &Application,
    def: &ObjDef,
    coa: ObjId,
    chart_main: &ibschema::storage::TableInfo,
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
        let reference = |name: &str| match child.and_then(|c| c.prop(name)) {
            Some(md_model::Value::Ref(r)) if r.id.is_some() || !r.name.is_empty() => {
                Some(r.clone())
            }
            _ => None,
        };
        let flag = match reference("AccountingFlag") {
            None => None,
            Some(r) => {
                let flag = chart_md
                    .children
                    .iter()
                    .find(|c| {
                        c.tag == md_model::ChildTag::AccountingFlag
                            && (r.id == Some(c.id) || r.name.ends_with(&format!(".{}", c.name)))
                    })
                    .ok_or_else(|| refuse_write(&format!("признак учёта поля {}", f.name)))?;
                let pos = chart_main
                    .fields
                    .iter()
                    .position(|x| x.md == Some(flag.id))
                    .and_then(|p| u16::try_from(p).ok())
                    .ok_or_else(|| {
                        refuse_write(&format!("признак учёта поля {} не хранится", f.name))
                    })?;
                Some(ibschema::storage::FieldId(pos))
            }
        };
        out.push(Rule {
            field: i,
            balance: balance(app, def, f),
            flag,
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
        .and_then(|o| o.list(ibschema::storage::StdList::ExtDimensionTypes))
        .ok_or_else(|| refuse_write("план счетов без видов субконто"))?;
    let map = app.store().storage();
    let area_main = area_of(app, map.table(st.main), "разделённый план счетов")?;
    let area_ext = area_of(app, map.table(ext), "разделённый план счетов")?;
    for (t, area) in [(st.main, &area_main), (ext, &area_ext)] {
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
    let ext = map.table(chart.ext);
    let (Some(line), Some(kind), Some(only)) = (
        ext.field_by_std(StdField::LineNo),
        ext.field_by_std(StdField::DimKind),
        ext.field_by_std(StdField::TurnoverOnly),
    ) else {
        return Ok(Some(AccountData {
            off_balance,
            flags,
            kinds: Vec::new(),
        }));
    };
    let mut kinds = Vec::new();
    let mut key = chart.area_ext.clone();
    key.push(account);
    for item in rd.range(
        chart.ext,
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
        ));
    }
    kinds.sort_by_key(|k| k.0);
    Ok(Some(AccountData {
        off_balance,
        flags,
        kinds: kinds.into_iter().map(|(_, k, o)| (k, o)).collect(),
    }))
}

struct Prepared {
    cells: Vec<Value>,
    filled: Vec<bool>,
    ext: [Vec<(ibschema::fields::FieldValue, Value, String)>; 2],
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
    ) -> Result<i32, HostError> {
        use ibschema::fields::FieldValue as FV;
        use ibschema::names::StdField;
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
        let value_std = match (self.corr, side) {
            (true, Side::Dt) => StdField::ValueDt,
            (true, Side::Ct) => StdField::ValueCt,
            (false, _) => StdField::Value,
        };
        let value_fields: Vec<usize> = self
            .info
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.std == Some(value_std))
            .map(|(i, _)| i)
            .collect();
        let mut kinds: Vec<(&[u8; 16], usize)> = Vec::new();
        for (i, (kind, _)) in account
            .map(|d| d.kinds.as_slice())
            .unwrap_or(&[])
            .iter()
            .enumerate()
        {
            let FV::Ref { id, .. } = kind else {
                return Err(refuse_write("EDHash: вид субконто не ссылка"));
            };
            let f = value_fields
                .get(i)
                .copied()
                .ok_or_else(|| refuse_write("EDHash: поле значения субконто"))?;
            kinds.push((&id.0, f));
        }
        let mut flagged: Vec<Option<usize>> = Vec::new();
        for r in dims.iter().filter(|r| r.flag.is_some()) {
            let on = account.is_some_and(|d| {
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
            .chain(kinds.iter().map(|(_, f)| Some(*f)))
            .chain(flagged.iter().copied())
            .collect();
        for place in places.iter().flatten() {
            let fixed = self.info.fields.get(*place).is_some_and(|f| {
                self.info.columns.get(f.columns.clone()).is_some_and(|c| {
                    c.iter()
                        .any(|c| matches!(c.ty, ibschema::columns::ColType::NC(_)))
                })
            });
            if fixed {
                return Err(refuse_write("EDHash: строка фиксированной длины"));
            }
        }
        let at = |place: Option<usize>| place.and_then(|i| row.get(i));
        key_hash(
            &plain.into_iter().map(|p| at(Some(p))).collect::<Vec<_>>(),
            kinds.into_iter().map(|(k, f)| (k, at(Some(f)))).collect(),
            &flagged.into_iter().map(at).collect::<Vec<_>>(),
        )
    }
}

fn key_hash(
    plain: &[Option<&ibschema::fields::FieldValue>],
    mut kinds: Vec<(&[u8; 16], Option<&ibschema::fields::FieldValue>)>,
    flagged: &[Option<&ibschema::fields::FieldValue>],
) -> Result<i32, HostError> {
    use edhash::EdHashValue as H;
    use ibschema::fields::FieldValue as FV;
    kinds.sort_by(|a, b| a.0.cmp(b.0));
    let mut values = Vec::with_capacity(plain.len() + kinds.len() + flagged.len());
    let all = plain
        .iter()
        .copied()
        .chain(kinds.iter().map(|(_, v)| *v))
        .chain(flagged.iter().copied());
    for v in all {
        values.push(match v {
            Some(FV::Undefined) => H::Undefined,
            Some(FV::Null) | None => H::Null,
            Some(FV::Bool(b)) => H::Bool(*b),
            Some(FV::Number(n)) => H::Number(n),
            Some(FV::String(s)) => H::Str(s),
            Some(FV::Ref { table, id }) => H::Ref {
                table: *table,
                rrref: &id.0,
            },
            Some(FV::Date(_)) => H::Date,
            Some(_) => return Err(refuse_write("EDHash: значение другого типа")),
        });
    }
    edhash::ed_hash(values).map_err(|e| match e {
        edhash::Unobserved::Date => refuse_write("EDHash: дата"),
        edhash::Unobserved::Fraction => refuse_write("EDHash: число с дробной частью"),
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
        let (stored_values, stored_kinds) = (of(vs), of(ks));
        let changed = stored_kinds.len() < d.kinds.len()
            || d.kinds
                .iter()
                .zip(&stored_kinds)
                .any(|((kind, _), stored)| kind != stored)
            || stored_kinds
                .iter()
                .skip(d.kinds.len())
                .any(|k| *k != FV::Null);
        if changed {
            return Err(refuse_write(
                "виды субконто счёта записи, которая снимается, изменились",
            ));
        }
        let mut values = Vec::with_capacity(d.kinds.len());
        let mut turnover_values = Vec::with_capacity(d.kinds.len());
        for (i, (_, only)) in d.kinds.iter().enumerate() {
            let v = stored_values.get(i).cloned().unwrap_or(FV::Null);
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
    if st.service.iter().any(|(p, _)| p == role::CHANGE_RECORDS) {
        return Err(refuse_write("регистрация изменений регистра").into());
    }
    let map = app.store().storage();
    let info = map
        .try_table(st.main)
        .ok_or_else(|| internal("no main table of the register"))?;
    let area = area_of(app, info, "разделённые данные")?;
    let coa = chart(app, def).ok_or_else(|| refuse_write("регистр без плана счетов"))?;
    let chart = chart_tables(app, coa)?;
    let rules = rules(app, def, coa, map.table(chart.main))?;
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
    let ed_by_recorder = match ed {
        None => None,
        Some(t) => {
            let einfo = map.table(t);
            let ed_area = area_of(app, einfo, "разделённые данные")?;
            let f = einfo
                .field_by_std(StdField::Recorder)
                .ok_or_else(|| internal("the values of ext dimensions without a recorder"))?;
            let ix = einfo
                .indexes
                .iter()
                .position(|ix| {
                    !ix.absent && ix.prefix == ed_area.len() && ix.fields.get(ix.prefix) == Some(&f)
                })
                .and_then(|p| u16::try_from(p).ok())
                .map(IndexId::Named)
                .ok_or_else(|| refuse_write("нет индекса регистратора значений субконто"))?;
            let mut key = ed_area.clone();
            key.push(recorder.clone());
            Some((t, ix, key, ed_area))
        }
    };
    set.events(ex, def, crate::events::Event::BeforeWrite)?;
    let records: Vec<Rc<AccRecord>> = set.records.borrow().clone();
    let mut prepared = Vec::with_capacity(records.len());
    for record in &records {
        ex.charge(1)?;
        let cells = record.cells.borrow().clone();
        let mut filled = Vec::with_capacity(cells.len());
        for v in &cells {
            filled.push(crate::events::filled(ex, v));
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
    let corr = set.layout.correspondence;
    let loading = set.loading();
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
                    old_ed.push((*t, x?.0));
                }
            }
            let stored = Stored {
                def,
                info,
                rules: &rules,
                corr: set.layout.correspondence,
            };
            let mut removed = Vec::new();
            for (_, row) in &old_main {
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
                    match stored.side(row, side, a, d) {
                        Ok(s) => removed.push(s),
                        Err(e) => return Ok(Err(e)),
                    }
                }
            }
            for (h, _) in &old_main {
                w.delete(st.main, *h)?;
            }
            for (t, h) in &old_ed {
                w.delete(*t, *h)?;
            }
            let removed_rows: Vec<ibschema::Row> = old_main.into_iter().map(|(_, r)| r).collect();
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
                        (None, None) => return bad("Не заполнены оба счета!"),
                        (Some(d), None) if !d.off_balance && !loading => {
                            return bad("Не заполнен счет кредита");
                        }
                        (Some(_), None) => {}
                        (None, Some(_)) => return Ok(Err(refuse_write("пустой счёт дебета"))),
                        (Some(d), Some(c)) if d.off_balance != c.off_balance => {
                            return bad(
                                "Корреспонденция между балансовыми и забалансовыми счетами",
                            );
                        }
                        (Some(d), Some(_)) if d.off_balance => {
                            return Ok(Err(refuse_write("два забалансовых счёта")));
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
                        if a.is_none() {
                            return Ok(Err(refuse_write("субконто стороны без счёта")));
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
                                        let value = entries
                                            .iter()
                                            .find(|(k, _, _)| k == kind)
                                            .map(|(_, v, _)| v.clone())
                                            .unwrap_or(Value::Undefined);
                                        match crate::values::field::to_field(
                                            app,
                                            recorder_def,
                                            &value,
                                        ) {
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
                                !account
                                    .is_some_and(|d| d.flags.iter().any(|(f, v)| *f == flag && *v))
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
                    let hashed = EdHashKey {
                        info,
                        def,
                        rules: &rules,
                        corr,
                    }
                    .hash(&row, side, account);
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
                        let Some(d) = data_of(a) else { continue };
                        let entries = p
                            .ext
                            .get(side_index(*side))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        for (kind, _) in &d.kinds {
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
                                        let value = entries
                                            .iter()
                                            .find(|(k, _, _)| k == kind)
                                            .map(|(_, v, _)| v.clone())
                                            .unwrap_or(Value::Undefined);
                                        match crate::values::field::to_field(
                                            app,
                                            recorder_def,
                                            &value,
                                        ) {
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
                        let on = rule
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
                                if !on {
                                    res.push(None);
                                    continue;
                                }
                                let Value::Number(n) = cell else {
                                    return Ok(Err(refuse_write(&format!(
                                        "ресурс {} не число",
                                        f.name
                                    ))));
                                };
                                if rule.balance {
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
                                let value = entries
                                    .iter()
                                    .find(|(k, _, _)| k == kind)
                                    .map(|(_, v, _)| v.clone())
                                    .unwrap_or(Value::Undefined);
                                crate::values::field::to_field(app, recorder_def, &value)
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
            for row in &main_rows {
                w.insert(st.main, row)?;
            }
            for (t, row) in &ed_rows {
                w.insert(*t, row)?;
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
    let ended = match store(ex, &app, &txn, set, r, false) {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    ended.map(|_| ())?;
    set.state.done.set(true);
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

fn cancelled(app: &Application, def: &ObjDef) -> HostError {
    use platform_catalog::messages::Lang;
    let synonym = crate::types::synonym(&def.synonym, &def.name, &app.model().lang_code);
    let text = |lang| {
        format!(
            "{}: \"{synonym}\"!",
            crate::errors::render(crate::errors::keys::INFOREG_CANT_SAVE, &[], lang)
        )
    };
    let mut e = HostError::text(&text(Lang::Ru), &text(Lang::En));
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::StoredDataError,
        bsl_vm::Category::OtherError,
    ]));
    e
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
        let cancel = bsl_vm::Place::temp(Value::Bool(false));
        let replacing = bsl_vm::Place::temp(Value::Bool(true));
        let params = [
            crate::events::Param::Ref(cancel.clone()),
            crate::events::Param::Ref(replacing),
        ];
        self.state.writing.set(true);
        let ran = crate::events::run_for(ex, &owner, event, &params, Some(&cancel));
        self.state.writing.set(false);
        if ran? {
            return Err(cancelled(&self.app, def).into());
        }
        Ok(())
    }
}

struct AccSetCtx {
    set: std::rc::Weak<AccSet>,
    ty: TypeId,
}

impl AccSetCtx {
    fn target(&self) -> Result<Rc<AccSet>, HostError> {
        self.set
            .upgrade()
            .ok_or_else(|| internal("the record set is gone"))
    }
}

impl HostObject for AccSetCtx {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.target()?.get(ex, m)
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        self.target()?.set(ex, m, v)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        self.target()?.call(ex, m, args)
    }

    fn iter_len(&self, ex: &mut Execution) -> Option<usize> {
        self.set.upgrade()?.iter_len(ex)
    }

    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.target()?.iter_get(ex, i)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.target()?.index_get(ex, key)
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let set = self.set.upgrade()?;
        let any = other.as_any();
        Some(
            any.downcast_ref::<AccSet>()
                .is_some_and(|o| std::ptr::eq(o, &*set))
                || any
                    .downcast_ref::<AccSetCtx>()
                    .is_some_and(|o| o.set.as_ptr() == self.set.as_ptr()),
        )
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
    if !has_records(ex, app, txn, reg, r)? {
        return Ok(());
    }
    let recorder = crate::values::refs::ref_value(app, r)?;
    let v = AccSet::create(ex, app, reg, None, Rc::new(Cell::new(false)))?;
    let set = of(&v).ok_or_else(|| internal("an accounting set"))?;
    *set.filter.item.value.borrow_mut() = recorder;
    store(ex, app, txn, set, r, true)
}

pub(crate) fn of(v: &Value) -> Option<&AccSet> {
    v.as_object()?.as_any().downcast_ref::<AccSet>()
}

impl AccSet {
    pub(crate) fn obj(&self) -> ObjId {
        self.obj
    }

    pub(crate) fn modified(&self) -> bool {
        self.state.modified.get()
    }

    pub(crate) fn selected(&self) -> bool {
        self.state.selected.get()
    }

    pub(crate) fn select(&self) {
        self.state.selected.set(true);
    }

    pub(crate) fn begin_posting(&self, r: RefValue) -> CallResult<()> {
        if self.state.done.get() {
            return Err(refuse_write("набор после записи не наблюдён").into());
        }
        *self.filter.item.value.borrow_mut() = crate::values::refs::ref_value(&self.app, r)?;
        self.state.selected.set(false);
        Ok(())
    }

    pub(crate) fn close(&self) {
        self.state.selected.set(false);
        self.state.done.set(true);
    }
}
