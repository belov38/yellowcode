pub(crate) mod fill;
mod fill_names;

use crate::Application;
use crate::errors::{self, keys};
use crate::exchange_params::ExchangeParams;
use crate::history_params::HistoryParams;
use crate::meta::{arg_value, member_name, type_mismatch};
use crate::model::{ObjId, ObjKind, StdAttr, TypeAtom, Usage};
use crate::objtab::{ObjTab, TabState, not_writable};
use crate::read::{
    ReadRow, common_index, field_index, is_std_name, read_fresh, read_tabular, tabular_index,
};
use crate::txn::CallTxn;
use crate::types::Category;
use crate::values::refs::{RefValue, as_ref, empty_ref, ref_value};
use bsl_prim::fold_name;
use bsl_syntax::ast::MethodKind;
use bsl_vm::{
    Arg, CallError, CallResult, Category as ErrCat, CategorySet, Exception, Execution, HostError,
    HostObject, MemberId, MemberKind, ModuleContext, ModuleInstanceRef, ObjRef, RetainedMemory,
    TypeId, Value,
};
use ibschema::values::RefId;
use platform_catalog::messages::Lang;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

const ATTR_BASE: u32 = 1 << 20;
const COMMON_BASE: u32 = ATTR_BASE + (1 << 19);
const TAB_BASE: u32 = 1 << 21;
const VAR_BASE: u32 = 1 << 22;
const METHOD_BASE: u32 = 1 << 23;
const LAYER_BASE: u32 = 1 << 24;

pub(crate) const EXPORT_CALL_WEIGHT: u32 = 120;

pub(crate) const BODY_WEIGHT: u32 = 516;

const NEW_VERSION: &str = "            ";

#[derive(Clone)]
pub(crate) struct WriteStamp {
    pub(crate) txn: Weak<CallTxn>,
    pub(crate) id: u64,
    pub(crate) was_new: bool,
}

pub(crate) struct State {
    pub(crate) r: Option<RefValue>,
    pub(crate) row: Rc<ReadRow>,
    pub(crate) tabular: Vec<Rc<ObjTab>>,
    pub(crate) is_new: bool,
    pub(crate) modified: Rc<Cell<bool>>,
    pub(crate) data_version: String,
    pub(crate) extra: Option<Value>,
    pub(crate) exchange: Option<Rc<ExchangeParams>>,
    pub(crate) history: Option<Rc<HistoryParams>>,
    pub(crate) movements: Option<Value>,
    pub(crate) sequences: Option<Value>,
    pub(crate) not_taken: Vec<String>,
    pub(crate) module: Option<ModuleInstanceRef>,
    pub(crate) attributes: Vec<Option<Value>>,
    pub(crate) common: Vec<Option<Value>>,
    pub(crate) new_ref: Option<RefValue>,
    pub(crate) dead: bool,
    pub(crate) written: Option<WriteStamp>,
    pub(crate) group_without_hierarchy: bool,
    pub(crate) issued: Option<crate::codes::IssuedInTxn>,
    pub(crate) created_in: Option<(std::rc::Weak<crate::txn::CallTxn>, u64)>,
    pub(crate) number_taken: bool,
    pub(crate) failed_new_write: Option<WriteStamp>,
    pub(crate) document_write: Option<(WriteStamp, bool)>,
    pub(crate) composer: Option<Value>,
    pub(crate) schema: Option<Value>,
}

impl State {
    fn new_write_rolled_back(&self) -> bool {
        self.written.as_ref().is_some_and(|w| {
            w.was_new && w.txn.upgrade().is_some_and(|txn| txn.was_rolled_back(w.id))
        })
    }
}

pub(crate) struct Snapshot {
    r: Option<RefValue>,
    row: Rc<ReadRow>,
    is_new: bool,
    modified: bool,
    data_version: String,
    attributes: Vec<Option<Value>>,
    common: Vec<Option<Value>>,
    new_ref: Option<RefValue>,
    written: Option<WriteStamp>,
    pub(crate) issued: Option<crate::codes::IssuedInTxn>,
    tabs: Vec<TabState>,
}

pub struct ObjectInstance {
    pub(crate) app: Arc<Application>,
    pub(crate) obj: ObjId,
    ty: TypeId,
    me: Weak<ObjectInstance>,
    pub(crate) state: RefCell<State>,
    pub(crate) code_holder: Arc<crate::numerator::HolderMark>,
    lock: Rc<ObjectLock>,
}

struct ObjectLock {
    app: Arc<Application>,
    id: u64,
}

impl ObjectLock {
    fn new(app: &Arc<Application>) -> Rc<ObjectLock> {
        Rc::new(ObjectLock {
            app: app.clone(),
            id: app.edit_locks().object_id(),
        })
    }
}

impl Drop for ObjectLock {
    fn drop(&mut self) {
        self.app.edit_locks().object_ends(self.id);
    }
}

pub(crate) fn not_selected() -> HostError {
    not_selected_as(keys::ELEMENT_NOT_SELECTED)
}

fn not_selected_as(key: &'static str) -> HostError {
    let mut e = match errors::msg(key) {
        Some(m) => HostError::text(m.ru, m.en),
        None => internal(key),
    };
    e.categories = Some(CategorySet::of(&[
        ErrCat::AllErrors,
        ErrCat::ScriptRuntimeError,
        ErrCat::ScriptUseError,
    ]));
    e
}

fn document_not_selected() -> HostError {
    let mut e = match errors::msg(keys::DOCUMENT_NOT_SELECTED) {
        Some(m) => HostError::text(m.ru, m.en),
        None => internal(keys::DOCUMENT_NOT_SELECTED),
    };
    e.categories = not_selected().categories;
    e
}

fn internal(text: &str) -> HostError {
    HostError::text(&format!("internal: {text}"), &format!("internal: {text}"))
}

pub fn is_reference_object(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|o| o.as_any().is::<ObjectInstance>())
}

pub fn note_not_taken(v: &Value, fields: &[String]) -> bool {
    let Some(o) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ObjectInstance>())
    else {
        return false;
    };
    o.state.borrow_mut().not_taken = fields.to_vec();
    true
}

pub fn not_taken_of(v: &Value) -> Vec<String> {
    v.as_object()
        .and_then(|o| o.as_any().downcast_ref::<ObjectInstance>())
        .map(|o| o.state.borrow().not_taken.clone())
        .unwrap_or_default()
}

pub fn not_taken_error(field: &str) -> HostError {
    HostError::not_implemented(
        "ЗаписьИзФормы",
        &format!("поле {field}: изменённое значение не сохраняется, запись отменена"),
    )
}

pub fn without_attribute(v: &Value, name: &str) -> bool {
    let Some(o) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ObjectInstance>())
    else {
        return false;
    };
    let name = bsl_prim::fold_name(name);
    let fields = &o.app.model().obj(o.obj).fields;
    (fields
        .iter()
        .position(|f| bsl_prim::fold_name(&f.name) == name))
    .is_some_and(|i| o.hidden(i))
}

pub fn fresh_movements(v: &Value) {
    if let Some(o) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ObjectInstance>())
    {
        let mut st = o.state.borrow_mut();
        st.movements = None;
        st.sequences = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportEvent {
    OnComposeResult,
    ResultCompositionProcessing,
}

impl ReportEvent {
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            ReportEvent::OnComposeResult => ("ПриКомпоновкеРезультата", "OnComposeResult"),
            ReportEvent::ResultCompositionProcessing => (
                "ОбработкаКомпоновкиРезультата",
                "ResultCompositionProcessing",
            ),
        }
    }
}

const REPORT_EVENT_WEIGHT: u32 = 991;

fn report_handler(
    report: &Value,
    event: ReportEvent,
) -> Option<(ModuleInstanceRef, &'static str, usize)> {
    let o = report
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ObjectInstance>())?;
    if o.app.model().obj(o.obj).kind != ObjKind::Report {
        return None;
    }
    let module = o.module()?;
    let (ru, en) = event.names();
    let (name, declared) = [ru, en]
        .into_iter()
        .find_map(|n| module.module().method(n).map(|(_, m)| (n, m.params.len())))?;
    Some((module, name, declared))
}

pub fn instance_value(v: &Value) -> Value {
    if let Value::Object(o) = v
        && let Some(c) = o.as_any().downcast_ref::<ObjectCtx>()
        && let Some(inst) = c.inst.upgrade()
    {
        return Value::Object(inst);
    }
    v.clone()
}

pub fn report_handles(report: &Value, event: ReportEvent) -> bool {
    report_handler(report, event).is_some()
}

pub fn report_event(
    ex: &mut Execution,
    report: &Value,
    event: ReportEvent,
    args: &[bsl_vm::Place],
) -> CallResult<bool> {
    let Some((module, name, declared)) = report_handler(report, event) else {
        return Ok(false);
    };
    let mut call_args: Vec<Arg> = (0..declared)
        .map(|i| match args.get(i) {
            Some(p) => Arg::Place(p.clone()),
            None => Arg::Val(Value::Undefined),
        })
        .collect();
    ex.call_weighted(&module, name, &mut call_args, REPORT_EVENT_WEIGHT)
        .map_err(CallError::Exc)?;
    Ok(true)
}

pub fn get_object(ex: &mut Execution, app: &Application, r: RefValue) -> CallResult<Value> {
    if r.is_empty() {
        if app.model().obj(r.obj).kind == ObjKind::ExchangePlan {
            return Err(not_selected_as(keys::OBJECT_NOT_CHOSEN).into());
        }
        return Err(not_selected().into());
    }
    Ok(match stored_instance(ex, app, r)? {
        Some(inst) => Value::Object(inst),
        None => Value::Undefined,
    })
}

pub(crate) fn stored_instance(
    ex: &mut Execution,
    app: &Application,
    r: RefValue,
) -> CallResult<Option<Rc<ObjectInstance>>> {
    let row = read_fresh(ex, app, r)?;
    if !row.found {
        return Ok(None);
    }
    instance(ex, app, r, row, false, false).map(Some)
}

pub(crate) fn create_document(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
) -> CallResult<Value> {
    Ok(Value::Object(new_instance(ex, app, obj, false)?))
}

pub(crate) fn create_processor(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
) -> CallResult<Value> {
    Ok(Value::Object(new_instance(ex, app, obj, false)?))
}

pub fn processor_of_form(ex: &mut Execution, manager: &Value) -> Option<CallResult<Value>> {
    let Value::Object(o) = manager else {
        return None;
    };
    let (app, obj) = o
        .as_any()
        .downcast_ref::<crate::managers::object::ObjMgr>()?
        .processor()?;
    Some(create_processor(ex, &app, obj))
}

pub fn ask_use(ex: &mut Execution, value: &Value) -> CallResult<()> {
    if let Value::Object(o) = value
        && let Some(inst) = o.as_any().downcast_ref::<ObjectInstance>()
        && matches!(
            inst.app.model().obj(inst.obj).kind,
            ObjKind::DataProcessor | ObjKind::Report
        )
    {
        let app = inst.app.clone();
        if !crate::rights::usable(ex, &app, inst.obj) {
            return Err(crate::rights::access_violation().into());
        }
    }
    Ok(())
}

pub(crate) fn create_task(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Value> {
    Ok(Value::Object(new_instance(ex, app, obj, false)?))
}

pub(crate) fn create_item(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Value> {
    Ok(Value::Object(new_instance(ex, app, obj, false)?))
}

pub(crate) fn create_node(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Value> {
    Ok(Value::Object(new_instance(ex, app, obj, false)?))
}

pub(crate) fn create_group(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Value> {
    let def = app.model().obj(obj);
    let folders = def.behavior.hierarchy_folders
        && def.fields.iter().any(|f| f.std == Some(StdAttr::IsFolder));
    if def.behavior.hierarchical && !folders {
        return Err(crate::write::use_error(keys::CATALOG_HAS_NO_FOLDERS).into());
    }
    Ok(Value::Object(new_instance(ex, app, obj, true)?))
}

fn new_instance(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    folder: bool,
) -> CallResult<Rc<ObjectInstance>> {
    let r = RefValue {
        obj,
        id: RefId::NIL,
    };
    let row = read_fresh(ex, app, r)?;
    let inst = instance(ex, app, r, row, true, folder)?;
    if let Some((i, blank)) = crate::codes::empty_fixed_number(app, obj) {
        let mut st = inst.state.borrow_mut();
        if let Some(slot) = st.attributes.get_mut(i) {
            *slot = Some(Value::from(blank.as_str()));
        }
    }
    let def = app.model().obj(obj);
    if def.kind == ObjKind::ChartOfCharacteristicTypes
        && let Some(i) = def
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::ValueType))
        && let Some(v) = chart_default_value_type(ex, app, obj, folder)?
    {
        let mut st = inst.state.borrow_mut();
        if st.attributes.len() < def.fields.len() {
            st.attributes.resize(def.fields.len(), None);
        }
        if let Some(slot) = st.attributes.get_mut(i) {
            *slot = Some(v);
        }
    }
    if !folder
        && let Some(txn) = crate::txn::CallTxn::of_call(ex)
        && let Some(id) = txn.id()
    {
        inst.state.borrow_mut().created_in = Some((Rc::downgrade(&txn), id));
    }
    Ok(inst)
}

fn chart_md(app: &Application, obj: ObjId) -> Option<&md_model::MdObject> {
    let model = app.model();
    let def = model.obj(obj);
    model
        .config
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::ChartOfCharacteristicTypes && o.name == def.name)
}

pub(crate) fn chart_type_set(app: &Application, obj: ObjId) -> Option<crate::model::TypeSet> {
    let model = app.model();
    let Some(md_model::Value::Type(td)) = chart_md(app, obj)?.prop("Type") else {
        return None;
    };
    let by_type_id = |id| {
        model.objects.iter().find_map(|o| {
            o.generated
                .iter()
                .any(|g| g.category == "Ref" && g.type_id == id)
                .then_some(o.id)
        })
    };
    Some(crate::model::TypeSet::of(&model.config, td, &by_type_id))
}

fn chart_ext_values(app: &Application, obj: ObjId) -> Option<ObjId> {
    let model = app.model();
    let md_model::Value::Ref(r) = chart_md(app, obj)?.prop("CharacteristicExtValues")? else {
        return None;
    };
    if let Some(id) = r.id {
        return model.by_uuid(id);
    }
    let mut parts = r.name.split('.');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(word), Some(name), None) => {
            ObjKind::from_word(word).and_then(|k| model.find(k, name))
        }
        _ => None,
    }
}

fn chart_default_value_type(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    folder: bool,
) -> CallResult<Option<Value>> {
    let set = if folder {
        crate::model::TypeSet::default()
    } else if let Some(cat) = chart_ext_values(app, obj) {
        crate::model::TypeSet::of_atom(TypeAtom::Ref(cat))
    } else {
        match chart_type_set(app, obj) {
            Some(set) => set,
            None => return Ok(None),
        }
    };
    let td = crate::values::typedesc::description_of(app, ex, &set)?;
    Ok(Some(bsl_stdlib::typedesc::new_type_description(td)))
}

fn instance(
    ex: &mut Execution,
    app: &Application,
    r: RefValue,
    row: ReadRow,
    is_new: bool,
    folder: bool,
) -> CallResult<Rc<ObjectInstance>> {
    let arc = app
        .arc()
        .ok_or_else(|| internal("the application is gone"))?;
    let def = app.model().obj(r.obj);
    let mut live = row
        .bytes()
        .saturating_add(crate::read_budget::rc_size::<ObjectInstance>())
        .saturating_add(crate::read_budget::slots::<Option<Value>>(
            def.tabular
                .len()
                .saturating_add(if is_new { def.fields.len() } else { 0 }),
        ))
        .saturating_add(row.version.len() as u64);
    crate::read_budget::reserve(ex, live)?;
    let modified = Rc::new(Cell::new(false));
    let mut tabular = Vec::with_capacity(def.tabular.len());
    for i in 0..def.tabular.len() {
        let rows = if is_new {
            Vec::new()
        } else {
            read_tabular(ex, &arc, r, i, live)?
        };
        let tab = ObjTab::new(&arc, r.obj, i, rows, modified.clone())?;
        live = live.saturating_add(tab.bytes());
        crate::read_budget::reserve(ex, live)?;
        tabular.push(tab);
    }
    let ty = app
        .types()
        .and_then(|t| t.type_of(r.obj, Category::Object))
        .ok_or_else(|| internal("no object type"))?;
    let data_version = if is_new {
        NEW_VERSION.to_string()
    } else {
        row.version.clone()
    };
    let mut attributes = if is_new {
        vec![None; def.fields.len()]
    } else {
        Vec::new()
    };
    if matches!(def.kind, ObjKind::DataProcessor | ObjKind::Report) {
        for (slot, f) in attributes.iter_mut().zip(&def.fields) {
            if let Some(TypeAtom::AnyRef(Some(kind))) = f.types.single() {
                let mut of_kind = app.model().of_kind(*kind);
                if let (Some(only), None) = (of_kind.next(), of_kind.next()) {
                    *slot = Some(
                        crate::values::refs::empty_ref(app, only.id).map_err(CallError::Host)?,
                    );
                }
                continue;
            }
            let made = match f.types.single() {
                Some(TypeAtom::Platform(q)) if q == "v8:ValueListType" => "СписокЗначений",
                Some(TypeAtom::Platform(q)) if q == "v8:ValueTable" => "ТаблицаЗначений",
                Some(TypeAtom::Platform(q)) if q == "v8:ValueTree" => "ДеревоЗначений",
                Some(TypeAtom::Platform(q)) if q == "dcsset:SettingsComposer" => {
                    "КомпоновщикНастроекКомпоновкиДанных"
                }
                _ => continue,
            };
            *slot = Some(ex.construct_by_name(made, &mut [])?);
        }
    }
    let folder_field = def
        .fields
        .iter()
        .position(|f| f.std == Some(StdAttr::IsFolder));
    if folder && let Some(slot) = folder_field.and_then(|i| attributes.get_mut(i)) {
        *slot = Some(Value::Bool(true));
    }
    let lock = ObjectLock::new(&arc);
    let inst = Rc::new_cyclic(|me| ObjectInstance {
        lock,
        app: arc,
        obj: r.obj,
        ty,
        me: me.clone(),
        code_holder: crate::numerator::HolderMark::new(),
        state: RefCell::new(State {
            r: (!is_new).then_some(r),
            row: Rc::new(row),
            tabular,
            is_new,
            modified,
            data_version,
            extra: None,
            exchange: None,
            history: None,
            movements: None,
            sequences: None,
            not_taken: Vec::new(),
            module: None,
            attributes,
            common: Vec::new(),
            new_ref: None,
            dead: false,
            written: None,
            group_without_hierarchy: folder && folder_field.is_none(),
            issued: None,
            created_in: None,
            failed_new_write: None,
            number_taken: false,
            document_write: None,
            composer: None,
            schema: None,
        }),
    });
    run_module(ex, app, &inst)?;
    Ok(inst)
}

fn run_module(ex: &mut Execution, app: &Application, inst: &Rc<ObjectInstance>) -> CallResult<()> {
    if let Some(m) = app
        .modules()
        .of_object(inst.obj, md_model::ModuleKind::ObjectModule)
    {
        let compiled = app
            .modules()
            .compiled_or_fatal(m, ex.lang())
            .map_err(CallError::Exc)?;
        let ctx: ObjRef = Rc::new(ObjectCtx {
            inst: Rc::downgrade(inst),
            ty: inst.ty,
        });
        let mi = ex
            .instantiate_weighted(&compiled, ModuleContext::Object(ctx.clone()), BODY_WEIGHT)
            .map_err(CallError::Exc)?;
        app.modules()
            .attach_layers(ex, m, &mi, &ModuleContext::Object(ctx))
            .map_err(CallError::Exc)?;
        inst.state.borrow_mut().module = Some(mi);
    }
    Ok(())
}

pub fn own_for_write(ex: &mut Execution, v: &Value) -> CallResult<Option<Value>> {
    let Some(from) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ObjectInstance>())
    else {
        return Ok(None);
    };
    let app = from.app.clone();
    let modified = Rc::new(Cell::new(from.state.borrow().modified.get()));
    let mut tabular = Vec::new();
    let sections = from.state.borrow().tabular.clone();
    let live = sections
        .iter()
        .map(|t| t.bytes())
        .fold(0, u64::saturating_add);
    crate::read_budget::reserve(ex, live)?;
    for (i, t) in sections.iter().enumerate() {
        let tab = ObjTab::new(&app, from.obj, i, Vec::new(), modified.clone())?;
        tab.set_state(t.state());
        tabular.push(tab);
    }
    let state = {
        let st = from.state.borrow();
        State {
            r: st.r,
            row: st.row.clone(),
            tabular,
            is_new: st.is_new,
            modified,
            data_version: st.data_version.clone(),
            extra: None,
            exchange: None,
            history: None,
            movements: None,
            sequences: None,
            not_taken: st.not_taken.clone(),
            module: None,
            attributes: st.attributes.clone(),
            common: st.common.clone(),
            new_ref: st.new_ref,
            dead: st.dead,
            written: st.written.clone(),
            group_without_hierarchy: st.group_without_hierarchy,
            issued: st.issued.clone(),
            created_in: st.created_in.clone(),
            number_taken: st.number_taken,
            failed_new_write: st.failed_new_write.clone(),
            document_write: st.document_write.clone(),
            composer: st.composer.clone(),
            schema: st.schema.clone(),
        }
    };
    let code_holder = match state.issued {
        Some(_) => from.code_holder.clone(),
        None => crate::numerator::HolderMark::new(),
    };
    let inst = Rc::new_cyclic(|me| ObjectInstance {
        lock: from.lock.clone(),
        app: app.clone(),
        obj: from.obj,
        ty: from.ty,
        me: me.clone(),
        code_holder,
        state: RefCell::new(state),
    });
    run_module(ex, &app, &inst)?;
    let made = (from.state.borrow().movements.clone()).filter(crate::regread::movements_made);
    if let Some(made) = made {
        let own = inst.movements_of(ex)?;
        crate::regread::movements_copy(ex, &made, &own)?;
    }
    Ok(Some(Value::Object(inst)))
}

thread_local! {
    static FILLING_TEXT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub fn fill_with_text(
    ex: &mut Execution,
    object: &Value,
    data: Value,
    text: &str,
) -> Result<Value, bsl_vm::Exception> {
    FILLING_TEXT.with(|t| *t.borrow_mut() = Some(text.to_string()));
    let r = ex.call_method(object, "Заполнить", &mut [Arg::Val(data)], false);
    FILLING_TEXT.with(|t| t.borrow_mut().take());
    r
}

fn not_of(usage: Usage, folder: bool) -> bool {
    match usage {
        Usage::ForItem => folder,
        Usage::ForFolder => !folder,
        Usage::ForFolderAndItem => false,
    }
}

impl ObjectInstance {
    pub(crate) fn module(&self) -> Option<ModuleInstanceRef> {
        self.state.borrow().module.clone()
    }

    fn layer_method(&self, m: MemberId) -> Option<(ModuleInstanceRef, String)> {
        let k = ((m.0 - LAYER_BASE) >> 16) as usize;
        let layer = self.module()?.layer_at(k)?;
        let name = layer
            .module()
            .methods
            .get(((m.0 - LAYER_BASE) & 0xFFFF) as usize)?
            .name
            .name
            .to_string();
        Some((layer, name))
    }

    pub(crate) fn rc(&self) -> Result<Rc<ObjectInstance>, HostError> {
        self.me
            .upgrade()
            .ok_or_else(|| internal("the object instance is gone"))
    }

    fn report_composer(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(v) = self.state.borrow().composer.clone() {
            return Ok(v);
        }
        let v = ex
            .construct_by_name("КомпоновщикНастроекКомпоновкиДанных", &mut [])
            .map_err(CallError::Exc)?;
        let assigned = self.state.borrow().schema.clone();
        let schema = match assigned {
            Some(s) => Some(s),
            None if self.report_prop_ref("MainDataCompositionSchema").is_some() => {
                Some(self.report_schema(ex)?)
            }
            None => None,
        };
        if let Some(schema) = schema.filter(|s| !matches!(s, Value::Undefined)) {
            let source = ex
                .construct_by_name(
                    "ИсточникДоступныхНастроекКомпоновкиДанных",
                    &mut [Arg::Val(schema.clone())],
                )
                .map_err(CallError::Exc)?;
            ex.call_method(&v, "Инициализировать", &mut [Arg::Val(source)], false)?;
            let variants = ex.get_member(&schema, "ВариантыНастроек")?;
            let count = ex.call_method(&variants, "Количество", &mut [], true)?;
            if !bsl_vm::ops::equal(&count, &Value::from(0)) {
                let first = ex
                    .index_get(&variants, &Value::from(0))
                    .map_err(CallError::Exc)?;
                let settings = ex.get_member(&first, "Настройки")?;
                ex.call_method(&v, "ЗагрузитьНастройки", &mut [Arg::Val(settings)], false)?;
            }
        }
        self.state.borrow_mut().composer = Some(v.clone());
        Ok(v)
    }

    fn set_report_schema(&self, ex: &mut Execution, v: Value) -> CallResult<()> {
        let schema_type = platform_catalog::catalog()
            .find_type("DataCompositionSchema")
            .map(TypeId::of_catalog);
        let is_schema = v
            .as_object()
            .is_some_and(|o| Some(HostObject::type_id(o.as_ref())) == schema_type);
        if !is_schema && !matches!(v, Value::Undefined) {
            return Err(HostError::key(keys::TYPE_MISMATCH).into());
        }
        let composer = self.state.borrow().composer.clone();
        if let Some(composer) = composer {
            if !is_schema {
                return Err(self
                    .not_implemented(
                        "СхемаКомпоновкиДанных = Неопределено после чтения КомпоновщикНастроек",
                    )
                    .into());
            }
            let source = ex
                .construct_by_name(
                    "ИсточникДоступныхНастроекКомпоновкиДанных",
                    &mut [Arg::Val(v.clone())],
                )
                .map_err(CallError::Exc)?;
            ex.call_method(
                &composer,
                "Инициализировать",
                &mut [Arg::Val(source)],
                false,
            )?;
        }
        self.state.borrow_mut().schema = Some(v);
        Ok(())
    }

    fn report_prop_ref(&self, name: &str) -> Option<md_model::MdRef> {
        let md = self.app.model().obj(self.obj).md;
        self.app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.id == md)
            .and_then(|o| o.props.iter().find(|p| p.name == name))
            .and_then(|p| match &p.value {
                md_model::Value::Ref(r) if r.id.is_some() || !r.name.is_empty() => Some(r.clone()),
                _ => None,
            })
    }

    fn report_schema(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(v) = self.state.borrow().schema.clone() {
            return Ok(v);
        }
        let md = self.app.model().obj(self.obj).md;
        let id = self
            .app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.id == md)
            .and_then(|o| {
                o.props
                    .iter()
                    .find(|p| p.name == "MainDataCompositionSchema")
            })
            .and_then(|p| match &p.value {
                md_model::Value::Ref(r) => r.id,
                _ => None,
            });
        let Some(id) = id else {
            self.state.borrow_mut().schema = Some(Value::Undefined);
            return Ok(Value::Undefined);
        };
        let v = crate::templates::body(ex, &self.app, id, false, "СхемаКомпоновкиДанных")?;
        self.state.borrow_mut().schema = Some(v.clone());
        Ok(v)
    }

    fn compose_result(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<()> {
        if matches!(args.first(), None | Some(Arg::Omitted)) {
            return Err(self
                .not_implemented("СкомпоноватьРезультат без параметров")
                .into());
        }
        let document = arg_value(ex, args, 0)?;
        let wants_details = matches!(args.get(1), Some(Arg::Place(_) | Arg::Val(_)));
        let places = [
            bsl_vm::Place::temp(document.clone()),
            bsl_vm::Place::temp(if wants_details {
                Value::Undefined
            } else {
                Value::Null
            }),
            bsl_vm::Place::temp(Value::Bool(true)),
        ];
        let me = self.this()?;
        let read = |p: &bsl_vm::Place| p.temp_value().unwrap_or_default();
        let standard = |p: &[bsl_vm::Place; 3]| !matches!(read(&p[2]), Value::Bool(false));
        report_event(ex, &me, ReportEvent::OnComposeResult, &places)?;
        if standard(&places) {
            report_event(ex, &me, ReportEvent::ResultCompositionProcessing, &places)?;
        }
        let details_type = platform_catalog::catalog()
            .find_type("DataCompositionDetailsData")
            .map(TypeId::of_catalog);
        let out_details = |ex: &mut Execution, args: &mut [Arg], v: Value| -> CallResult<()> {
            if Some(v.type_id()) != details_type {
                return Ok(());
            }
            if let Some(Arg::Place(p)) = args.get(1) {
                p.set(ex, v).map_err(CallError::Exc)?;
            }
            Ok(())
        };
        if !standard(&places) {
            return out_details(ex, args, read(&places[1]));
        }
        let sheet = platform_catalog::catalog()
            .find_type("SpreadsheetDocument")
            .map(TypeId::of_catalog);
        if Some(document.type_id()) != sheet {
            return Err(self
                .not_implemented("СкомпоноватьРезультат не в табличный документ")
                .into());
        }
        let schema = self.report_schema(ex)?;
        if matches!(schema, Value::Undefined) {
            return Err(HostError::text(
                "Не установлена схема компоновки данных",
                "Data composition schema is not set",
            )
            .into());
        }
        let composer = self.report_composer(ex)?;
        let settings = ex.call_method(&composer, "ПолучитьНастройки", &mut [], true)?;
        let details = if wants_details {
            ex.construct_by_name("ДанныеРасшифровкиКомпоновкиДанных", &mut [])
                .map_err(CallError::Exc)?
        } else {
            Value::Undefined
        };
        let template_composer = ex
            .construct_by_name("КомпоновщикМакетаКомпоновкиДанных", &mut [])
            .map_err(CallError::Exc)?;
        let mut template_args = vec![Arg::Val(schema), Arg::Val(settings)];
        if wants_details {
            template_args.push(Arg::Val(details.clone()));
        }
        let template = ex.call_method(&template_composer, "Выполнить", &mut template_args, true)?;
        let processor = ex
            .construct_by_name("ПроцессорКомпоновкиДанных", &mut [])
            .map_err(CallError::Exc)?;
        let mut init_args = vec![Arg::Val(template)];
        if wants_details {
            init_args.push(Arg::Val(Value::Undefined));
            init_args.push(Arg::Val(details.clone()));
            init_args.push(Arg::Val(Value::Bool(true)));
        }
        ex.call_method(&processor, "Инициализировать", &mut init_args, false)?;
        let output = ex
            .construct_by_name(
                "ПроцессорВыводаРезультатаКомпоновкиДанныхВТабличныйДокумент",
                &mut [],
            )
            .map_err(CallError::Exc)?;
        ex.call_method(
            &output,
            "УстановитьДокумент",
            &mut [Arg::Val(document)],
            false,
        )?;
        ex.call_method(&output, "Вывести", &mut [Arg::Val(processor)], false)?;
        out_details(ex, args, details)
    }

    pub(crate) fn type_name(&self) -> String {
        format!(
            "{}Объект",
            self.app.model().obj(self.obj).kind.name(Lang::Ru)
        )
    }

    fn not_implemented(&self, member: &str) -> HostError {
        HostError::not_implemented(&self.type_name(), member)
    }

    pub(crate) fn live(&self) -> Result<(), HostError> {
        let mut st = self.state.borrow_mut();
        if st.dead {
            return Err(not_selected());
        }
        if st.new_write_rolled_back() {
            st.dead = true;
            return Err(not_selected());
        }
        Ok(())
    }

    fn document_after_rollback(&self, method: &str) -> Option<HostError> {
        let st = self.state.borrow();
        let failed = st
            .failed_new_write
            .as_ref()
            .is_some_and(|w| w.txn.upgrade().is_some_and(|txn| txn.was_rolled_back(w.id)));
        if failed {
            return Some(self.not_implemented(&format!(
                "{method}: после отката транзакции с несостоявшейся записью нового документа не наблюдено"
            )));
        }
        if !st.new_write_rolled_back() {
            return None;
        }
        let set_04 = st.document_write.as_ref().is_some_and(|(w, single)| {
            *single && w.txn.upgrade().is_some_and(|txn| txn.was_rolled_back(w.id))
        });
        if method == "ЭтоНовый" && set_04 {
            return Some(document_not_selected());
        }
        Some(self.not_implemented(&format!(
            "{method}: после отката записи нового документа не наблюдено"
        )))
    }

    fn document_property_after_rollback(
        &self,
        ex: &mut Execution,
        m: MemberId,
    ) -> Option<HostError> {
        let def = self.app.model().obj(self.obj);
        if def.kind != ObjKind::Document {
            return None;
        }
        self.document_after_rollback("")?;
        let name = if (ATTR_BASE..COMMON_BASE).contains(&m.0) {
            def.fields.get((m.0 - ATTR_BASE) as usize)?.name.clone()
        } else if (COMMON_BASE..TAB_BASE).contains(&m.0) {
            def.common.get((m.0 - COMMON_BASE) as usize)?.name.clone()
        } else if (TAB_BASE..VAR_BASE).contains(&m.0) {
            def.tabular.get((m.0 - TAB_BASE) as usize)?.name.clone()
        } else if (VAR_BASE..METHOD_BASE).contains(&m.0) {
            "переменная модуля".to_string()
        } else {
            match self.member(ex, m) {
                Some((false, "Движения")) => return None,
                Some((_, ru)) => ru.to_string(),
                None => m.0.to_string(),
            }
        };
        self.document_after_rollback(&name)
    }

    pub(crate) fn note_document_write(&self, txn: &Rc<CallTxn>, plain: bool) {
        let Some(id) = txn.id() else { return };
        let mut st = self.state.borrow_mut();
        let first = !st
            .document_write
            .as_ref()
            .is_some_and(|(w, _)| w.id == id && std::ptr::eq(w.txn.as_ptr(), Rc::as_ptr(txn)));
        st.document_write = Some((
            WriteStamp {
                txn: Rc::downgrade(txn),
                id,
                was_new: true,
            },
            first && plain,
        ));
    }

    pub(crate) fn note_failed_new_write(&self, txn: &Rc<CallTxn>) {
        self.state.borrow_mut().failed_new_write = Some(WriteStamp {
            txn: Rc::downgrade(txn),
            id: txn.id().unwrap_or(0),
            was_new: true,
        });
    }

    pub(crate) fn refuse_group_without_hierarchy(&self, method: &str) -> Result<(), HostError> {
        if self.state.borrow().group_without_hierarchy {
            return Err(self.not_implemented(&format!("{method}: группа справочника без иерархии")));
        }
        Ok(())
    }

    pub(crate) fn take_ref(&self, txn: &Rc<CallTxn>, id: RefId) {
        let mut st = self.state.borrow_mut();
        st.r = Some(RefValue { obj: self.obj, id });
        st.is_new = false;
        st.new_ref = None;
        st.written = Some(WriteStamp {
            txn: Rc::downgrade(txn),
            id: txn.id().unwrap_or(0),
            was_new: true,
        });
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let st = self.state.borrow();
        Snapshot {
            r: st.r,
            row: st.row.clone(),
            is_new: st.is_new,
            modified: st.modified.get(),
            data_version: st.data_version.clone(),
            attributes: st.attributes.clone(),
            common: st.common.clone(),
            new_ref: st.new_ref,
            written: st.written.clone(),
            issued: st.issued.clone(),
            tabs: st.tabular.iter().map(|t| t.state()).collect(),
        }
    }

    pub(crate) fn forget(&self, blank: ReadRow) {
        let mut st = self.state.borrow_mut();
        st.dead = true;
        st.r = None;
        st.new_ref = None;
        st.row = Rc::new(blank);
        let st = &mut *st;
        for slot in st.attributes.iter_mut().chain(st.common.iter_mut()) {
            *slot = None;
        }
        for tab in &st.tabular {
            tab.replace(Vec::new());
        }
        st.modified.set(false);
    }

    pub(crate) fn restore(&self, s: Snapshot) {
        let mut st = self.state.borrow_mut();
        st.r = s.r;
        st.row = s.row;
        st.is_new = s.is_new;
        st.modified.set(s.modified);
        st.data_version = s.data_version;
        st.attributes = s.attributes;
        st.common = s.common;
        st.new_ref = s.new_ref;
        st.written = s.written;
        st.issued = s.issued;
        for (tab, state) in st.tabular.iter().zip(s.tabs) {
            tab.set_state(state);
        }
    }

    fn member(&self, ex: &Execution, m: MemberId) -> Option<(bool, &'static str)> {
        let t = ex.runtime().types().app_type(self.ty)?.template?;
        member_name(platform_catalog::catalog(), t, m).map(|(method, ru, _)| (method, ru))
    }

    pub(crate) fn folder_flag(&self) -> Option<bool> {
        let def = self.app.model().obj(self.obj);
        let i = def
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::IsFolder))?;
        let st = self.state.borrow();
        Some(match st.attributes.get(i) {
            Some(Some(Value::Bool(b))) => *b,
            _ => matches!(st.row.fields.get(i), Some(Value::Bool(true))),
        })
    }

    pub(crate) fn hidden(&self, i: usize) -> bool {
        let def = self.app.model().obj(self.obj);
        if !def.behavior.hierarchy_folders {
            return false;
        }
        let Some(f) = def.fields.get(i).filter(|f| f.std.is_none()) else {
            return false;
        };
        let Some(folder) = self.folder_flag() else {
            return false;
        };
        not_of(f.usage, folder)
    }

    pub(crate) fn section_hidden(&self, t: usize) -> bool {
        let def = self.app.model().obj(self.obj);
        def.behavior.hierarchy_folders
            && matches!((def.tabular.get(t), self.folder_flag()), (Some(tab), Some(folder)) if not_of(tab.usage, folder))
    }

    pub(crate) fn taken_whole(&self) -> Result<(), HostError> {
        match self.state.borrow().not_taken.first() {
            Some(field) => Err(not_taken_error(field)),
            None => Ok(()),
        }
    }

    fn not_taken_member(&self, ex: &mut Execution, m: MemberId) -> Option<String> {
        if self.state.borrow().not_taken.is_empty() {
            return None;
        }
        let def = self.app.model().obj(self.obj);
        let name = if (ATTR_BASE..COMMON_BASE).contains(&m.0) {
            &def.fields.get((m.0 - ATTR_BASE) as usize)?.name
        } else if (TAB_BASE..VAR_BASE).contains(&m.0) {
            &def.tabular.get((m.0 - TAB_BASE) as usize)?.name
        } else if (COMMON_BASE..TAB_BASE).contains(&m.0) {
            &def.common.get((m.0 - COMMON_BASE) as usize)?.name
        } else {
            match self.member(ex, m) {
                Some((false, name)) => name,
                _ => return None,
            }
        };
        let name = bsl_prim::fold_name(name);
        let st = self.state.borrow();
        (st.not_taken.iter())
            .find(|f| bsl_prim::fold_name(f.split('.').next().unwrap_or(f)) == name)
            .cloned()
    }

    pub(crate) fn attr(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        if self.hidden(i) {
            return Ok(Value::Null);
        }
        if let Some(v) = self.chart_predefined(i) {
            return Ok(v);
        }
        {
            let state = self.state.borrow();
            if let Some(Some(value)) = state.attributes.get(i) {
                crate::read_budget::reserve(
                    ex,
                    state
                        .row
                        .bytes()
                        .saturating_add(crate::read_budget::slots::<Option<Value>>(
                            state.attributes.capacity(),
                        ))
                        .saturating_add(crate::read_budget::value_heap(value)),
                )?;
                return Ok(value.clone());
            }
        }
        let row = self.state.borrow().row.clone();
        row.value(ex, &self.app, self.obj, i)
    }

    pub(crate) fn assigned_and_stored(
        &self,
        ex: &mut Execution,
        i: usize,
    ) -> CallResult<Option<(Value, Value)>> {
        let row = {
            let state = self.state.borrow();
            if !matches!(state.attributes.get(i), Some(Some(_))) {
                return Ok(None);
            }
            state.row.clone()
        };
        let stored = row.value(ex, &self.app, self.obj, i)?;
        Ok(Some((self.attr(ex, i)?, stored)))
    }

    pub(crate) fn common_attr(&self, ex: &mut Execution, j: usize) -> CallResult<Value> {
        let state = self.state.borrow();
        let value = match state.common.get(j) {
            Some(Some(v)) => Some(v),
            _ => state.row.common.get(j).and_then(Option::as_ref),
        };
        let Some(value) = value else {
            let def = self.app.model().obj(self.obj);
            let name = def.common.get(j).map_or("", |f| f.name.as_str());
            return Err(self
                .not_implemented(&format!("ОбщийРеквизит.{name}"))
                .into());
        };
        crate::read_budget::reserve(
            ex,
            state
                .row
                .bytes()
                .saturating_add(crate::read_budget::value_heap(value)),
        )?;
        Ok(value.clone())
    }

    fn assign_common(&self, ex: &mut Execution, j: usize, v: Value) -> CallResult<()> {
        let def = self.app.model().obj(self.obj);
        let field = def
            .common
            .get(j)
            .ok_or_else(|| internal("no such common attribute"))?;
        let column = self
            .app
            .model()
            .storage_of(self.obj)
            .and_then(|st| st.common.get(j).copied().flatten());
        if !matches!(
            def.kind,
            ObjKind::Catalog | ObjKind::Document | ObjKind::ChartOfCharacteristicTypes
        ) || column.is_none()
        {
            return Err(self
                .not_implemented(&format!("ОбщийРеквизит.{}", field.name))
                .into());
        }
        let cast = crate::values::typedesc::cast_to_field(&self.app, ex, field, v)?;
        let bytes = {
            let state = self.state.borrow();
            state
                .common
                .iter()
                .flatten()
                .fold(state.row.bytes(), |sum, value| {
                    sum.saturating_add(crate::read_budget::value_heap(value))
                })
                .saturating_add(crate::read_budget::value_heap(&cast))
                .saturating_add(crate::read_budget::slots::<Option<Value>>(def.common.len()))
        };
        crate::read_budget::reserve(ex, bytes)?;
        let mut state = self.state.borrow_mut();
        if state.common.len() < def.common.len() {
            state.common.resize(def.common.len(), None);
        }
        if let Some(slot) = state.common.get_mut(j) {
            *slot = Some(cast);
        }
        state.modified.set(true);
        Ok(())
    }

    fn chart_predefined(&self, i: usize) -> Option<Value> {
        let def = self.app.model().obj(self.obj);
        if def.kind != ObjKind::ChartOfCharacteristicTypes
            || def.fields.get(i)?.std != Some(StdAttr::Predefined)
        {
            return None;
        }
        let name = def
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::PredefinedDataName))?;
        let state = self.state.borrow();
        match state.attributes.get(name)? {
            Some(Value::String(s)) => Some(Value::Bool(!s.is_empty())),
            _ => None,
        }
    }

    fn section(&self, i: usize) -> CallResult<Value> {
        match self.state.borrow().tabular.get(i) {
            Some(tab) => {
                let tab: ObjRef = tab.clone();
                Ok(Value::Object(tab))
            }
            None => Err(internal("no such tabular section").into()),
        }
    }

    fn this(&self) -> CallResult<Value> {
        match self.me.upgrade() {
            Some(o) => Ok(Value::Object(o)),
            None => Err(internal("the object instance is gone").into()),
        }
    }

    fn no_field(name: &str) -> HostError {
        HostError::key("bsl:IDS_RTE_VALPROP_NOTFOUND")
            .with_arg(name)
            .raw()
    }

    fn std_without_field(&self, ru: &str) -> CallResult<Value> {
        let Some(attr) = crate::read::std_attr_named(ru) else {
            return Err(self.not_implemented(ru).into());
        };
        if attr == StdAttr::IsFolder {
            self.refuse_group_without_hierarchy(ru)?;
        }
        match crate::read::catalog_std_default(&self.app, self.obj, attr)? {
            Some(v) => Ok(v),
            None => Err(Self::no_field(ru).into()),
        }
    }

    fn indexed(&self, ex: &Execution, key: &Value) -> Result<(MemberId, bool, String), HostError> {
        if !matches!(
            self.app.model().obj(self.obj).kind,
            ObjKind::Catalog
                | ObjKind::Document
                | ObjKind::DataProcessor
                | ObjKind::ChartOfCharacteristicTypes
        ) {
            return Err(self.not_implemented("[индекс]"));
        }
        let Value::String(name) = key else {
            return Err(HostError::key("bsl:IDS_RTE_NOTINDEXED").raw());
        };
        let name = name.to_string_lossy();
        if let Some((m, MemberKind::Property { writable, .. })) =
            ex.runtime().types().member(self.ty, &name)
        {
            return Ok((m, writable, name));
        }
        match self.find_member(&name) {
            Some(m) if (ATTR_BASE..TAB_BASE).contains(&m.0) => Ok((m, true, name)),
            Some(m) if (TAB_BASE..VAR_BASE).contains(&m.0) => Ok((m, false, name)),
            Some(m) if (VAR_BASE..METHOD_BASE).contains(&m.0) => {
                Err(self.not_implemented(&format!("[{name}]")))
            }
            _ => Err(Self::no_field(&name)),
        }
    }

    fn var_place(&self, i: u32) -> Result<bsl_vm::Place, HostError> {
        let module = self
            .module()
            .ok_or_else(|| internal("the object has no module"))?;
        let name = module
            .module()
            .vars
            .get(i.saturating_sub(VAR_BASE) as usize)
            .map(|v| v.name.name.to_string())
            .ok_or_else(|| internal("no such module variable"))?;
        module
            .export_var(&name)
            .ok_or_else(|| internal("the variable is not exported"))
    }

    fn exported_var(module: &ModuleInstanceRef, name: &str) -> Option<usize> {
        let n = fold_name(name);
        module
            .module()
            .vars
            .iter()
            .position(|v| v.export && *v.name.folded == *n)
    }

    fn extra(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(v) = self.state.borrow().extra.clone() {
            return Ok(v);
        }
        crate::read_budget::reserve(ex, 512)?;
        let v = bsl_stdlib::new_structure(Vec::new());
        self.state.borrow_mut().extra = Some(v.clone());
        Ok(v)
    }

    pub(crate) fn set_posted(&self, posted: bool) -> Result<(), HostError> {
        let def = self.app.model().obj(self.obj);
        let i = def
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::Posted))
            .ok_or_else(|| internal("a document without Проведен"))?;
        let mut st = self.state.borrow_mut();
        if st.attributes.len() < def.fields.len() {
            st.attributes.resize(def.fields.len(), None);
        }
        let slot = st
            .attributes
            .get_mut(i)
            .ok_or_else(|| internal("no such object attribute"))?;
        *slot = Some(Value::Bool(posted));
        Ok(())
    }

    pub(crate) fn written_in(&self, txn: &CallTxn) -> bool {
        let id = txn.id();
        self.state
            .borrow()
            .written
            .as_ref()
            .is_some_and(|w| id == Some(w.id))
    }

    pub(crate) fn movements_of(&self, ex: &mut Execution) -> CallResult<Value> {
        self.movements(ex)
    }

    fn movements(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(v) = self.state.borrow().movements.clone() {
            return Ok(v);
        }
        if let Some(e) = self.document_after_rollback("Движения")
            && self.app.model().obj(self.obj).kind == ObjKind::Document
        {
            return Err(e.into());
        }
        let r = {
            let st = self.state.borrow();
            st.r.filter(|_| !st.is_new && !st.new_write_rolled_back())
        };
        let v = crate::regread::Movements::create(ex, &self.app, self.obj, r)?;
        self.state.borrow_mut().movements = Some(v.clone());
        Ok(v)
    }

    pub(crate) fn exchange(&self) -> Result<Rc<ExchangeParams>, HostError> {
        if let Some(e) = self.state.borrow().exchange.clone() {
            return Ok(e);
        }
        let e = ExchangeParams::new()?;
        self.state.borrow_mut().exchange = Some(e.clone());
        Ok(e)
    }

    fn history_params(&self) -> Result<Rc<HistoryParams>, HostError> {
        if let Some(h) = self.state.borrow().history.clone() {
            return Ok(h);
        }
        let h = HistoryParams::new("СправочникОбъект")?;
        self.state.borrow_mut().history = Some(h.clone());
        Ok(h)
    }

    fn refuse_changed_history_params(&self) -> Result<(), HostError> {
        let changed = self
            .state
            .borrow()
            .history
            .as_ref()
            .is_some_and(|h| h.changed());
        if changed && crate::history::kept(&self.app, self.obj) {
            return Err(
                self.not_implemented("ЗаписьИсторииДанных: изменённые параметры при записи")
            );
        }
        Ok(())
    }

    pub(crate) fn loading(&self) -> bool {
        self.state
            .borrow()
            .exchange
            .as_ref()
            .is_some_and(|e| e.loading())
    }

    pub(crate) fn assign(&self, ex: &mut Execution, index: usize, v: Value) -> CallResult<()> {
        let def = self.app.model().obj(self.obj);
        let field = def
            .fields
            .get(index)
            .ok_or_else(|| internal("no such object field"))?;
        if matches!(
            field.std,
            Some(StdAttr::Ref | StdAttr::Predefined | StdAttr::IsFolder)
        ) {
            return Err(not_writable(&field.name).into());
        }
        if self.hidden(index) {
            return Err(if self.folder_flag() == Some(true) {
                crate::write::use_error(keys::ATTRIBUTE_NOT_FOR_FOLDER)
            } else {
                self.not_implemented(&format!("{}: реквизит группы у элемента", field.name))
            }
            .into());
        }
        if field.std == Some(StdAttr::Posted) && def.behavior.posting == crate::model::Posting::Deny
        {
            return Ok(());
        }
        let storage = def.kind == crate::model::ObjKind::Catalog
            && matches!(field.types.single(), Some(TypeAtom::ValueStorage))
            && bsl_stdlib::value_storage_bytes(&v).is_some();
        let cast = if storage {
            v
        } else {
            crate::values::typedesc::cast_to_field(&self.app, ex, field, v)?
        };
        if field.std == Some(StdAttr::PredefinedDataName) {
            self.check_predefined_name(&cast)?;
        }
        let bytes = {
            let state = self.state.borrow();
            state
                .attributes
                .iter()
                .flatten()
                .fold(state.row.bytes(), |sum, value| {
                    sum.saturating_add(crate::read_budget::value_heap(value))
                })
                .saturating_add(crate::read_budget::value_heap(&cast))
                .saturating_add(crate::read_budget::slots::<Option<Value>>(
                    def.fields.len().max(state.attributes.capacity()),
                ))
        };
        crate::read_budget::reserve(ex, bytes)?;
        crate::codes::manual_code(ex, self, index, &cast)?;
        let mut state = self.state.borrow_mut();
        if state.attributes.len() < def.fields.len() {
            state.attributes.resize(def.fields.len(), None);
        }
        let slot = state
            .attributes
            .get_mut(index)
            .ok_or_else(|| internal("no such object attribute"))?;
        *slot = Some(cast);
        state.modified.set(true);
        Ok(())
    }

    fn assign_chart(&self, ex: &mut Execution, index: usize, v: Value) -> CallResult<()> {
        let def = self.app.model().obj(self.obj);
        let field = def
            .fields
            .get(index)
            .ok_or_else(|| internal("no such object field"))?;
        match field.std {
            None
            | Some(
                StdAttr::Description
                | StdAttr::PredefinedDataName
                | StdAttr::Code
                | StdAttr::Parent
                | StdAttr::DeletionMark,
            ) => self.assign(ex, index, v),
            Some(StdAttr::ValueType) => self.assign_value_type(ex, index, v),
            Some(StdAttr::Ref | StdAttr::Predefined | StdAttr::IsFolder) => {
                Err(not_writable(&field.name).into())
            }
            Some(_) => Err(self.not_implemented(&field.name).into()),
        }
    }

    fn assign_value_type(&self, ex: &mut Execution, index: usize, v: Value) -> CallResult<()> {
        let Some(td) = bsl_stdlib::type_description_of(&v) else {
            return Ok(());
        };
        let chart = self.chart_value_types(ex)?;
        if !td.types().iter().all(|t| chart.contains(*t)) {
            return Err(crate::write::use_error(keys::CHART_TYPE_NOT_SUBSET).into());
        }
        crate::read_budget::reserve(ex, crate::read_budget::value_heap(&v))?;
        let def = self.app.model().obj(self.obj);
        let mut state = self.state.borrow_mut();
        if state.attributes.len() < def.fields.len() {
            state.attributes.resize(def.fields.len(), None);
        }
        let slot = state
            .attributes
            .get_mut(index)
            .ok_or_else(|| internal("no such object attribute"))?;
        *slot = Some(v);
        state.modified.set(true);
        Ok(())
    }

    fn chart_value_types(&self, ex: &mut Execution) -> CallResult<bsl_stdlib::TypeDescription> {
        let set = chart_type_set(&self.app, self.obj).ok_or_else(|| {
            self.not_implemented("ТипЗначения: типы значений плана видов характеристик")
        })?;
        crate::values::typedesc::description_of(&self.app, ex, &set)
    }

    fn assign_node(&self, ex: &mut Execution, index: usize, v: Value) -> CallResult<()> {
        let def = self.app.model().obj(self.obj);
        let field = def
            .fields
            .get(index)
            .ok_or_else(|| internal("no such object field"))?;
        match field.std {
            Some(StdAttr::Code | StdAttr::Description | StdAttr::SentNo | StdAttr::ReceivedNo) => {
                self.assign(ex, index, v)
            }
            Some(StdAttr::DeletionMark) if matches!(v, Value::Bool(false)) => {
                self.assign(ex, index, v)
            }
            Some(StdAttr::DeletionMark) => {
                Err(self.not_implemented("ПометкаУдаления: Истина").into())
            }
            Some(StdAttr::Ref | StdAttr::ThisNode) => Err(not_writable(&field.name).into()),
            Some(_) => Err(self.not_implemented(&field.name).into()),
            None if crate::write::node_type_observed(field) => self.assign(ex, index, v),
            None => Err(self
                .not_implemented(&format!("{}: реквизит плана обмена", field.name))
                .into()),
        }
    }

    fn check_predefined_name(&self, v: &Value) -> Result<(), HostError> {
        let name = match v {
            Value::String(s) => s.to_string_lossy(),
            _ => return Ok(()),
        };
        if name.is_empty() {
            return Ok(());
        }
        let folded = fold_name(&name);
        let known = self
            .app
            .predefined()
            .names(&self.app, self.obj)
            .iter()
            .any(|(_, n)| fold_name(n) == folded);
        if known {
            Ok(())
        } else {
            Err(crate::write::use_error(keys::PREDEFINED_ITEM_NOT_EXISTS))
        }
    }

    fn point_in_time(&self, ex: &mut Execution) -> CallResult<Value> {
        let at = self
            .find_member("Дата")
            .ok_or_else(|| internal("a document without a date"))?;
        let date = match self.get(ex, at)? {
            Value::Date(d) => d,
            _ => bsl_prim::BslDate::EMPTY,
        };
        let r = self.state.borrow().r.unwrap_or(RefValue {
            obj: self.obj,
            id: RefId::NIL,
        });
        let me = ref_value(&self.app, r)?;
        Ok(bsl_stdlib::api::new_point_in_time(ex, date, &me)?)
    }

    fn set_new_ref(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        if !self.state.borrow().is_new {
            return Err(crate::write::use_error(keys::CANT_SET_NEW_REF).into());
        }
        let v = arg_value(ex, args, 0)?;
        let r = as_ref(&v)
            .filter(|r| r.obj == self.obj)
            .ok_or_else(|| type_mismatch(1))?;
        if !r.is_empty() {
            self.state.borrow_mut().new_ref = Some(r);
        }
        Ok(Value::Undefined)
    }

    fn get_new_ref(&self) -> CallResult<Value> {
        let (is_new, set) = {
            let st = self.state.borrow();
            (st.is_new, st.new_ref)
        };
        if !is_new {
            return Err(crate::write::use_error(keys::CANT_GET_NEW_REF).into());
        }
        match set {
            Some(r) => Ok(ref_value(&self.app, r)?),
            None => Ok(empty_ref(&self.app, self.obj)?),
        }
    }

    fn read_again(&self, ex: &mut Execution) -> CallResult<Value> {
        let (r, is_new) = {
            let st = self.state.borrow();
            (st.r, st.is_new)
        };
        let Some(r) = r.filter(|_| !is_new) else {
            return self.read_new();
        };
        let row = read_fresh(ex, &self.app, r)?;
        if !row.found {
            return Err(not_selected().into());
        }
        let tabs: Vec<Rc<ObjTab>> = self.state.borrow().tabular.clone();
        let mut live = row.bytes();
        let mut fresh = Vec::with_capacity(tabs.len());
        for i in 0..tabs.len() {
            let rows = read_tabular(ex, &self.app, r, i, live)?;
            live = live.saturating_add(crate::read_budget::rows(&rows, rows.capacity()));
            crate::read_budget::reserve(ex, live)?;
            fresh.push(rows);
        }
        let version = row.version.clone();
        let mut st = self.state.borrow_mut();
        st.row = Rc::new(row);
        let st = &mut *st;
        for slot in st.attributes.iter_mut().chain(st.common.iter_mut()) {
            *slot = None;
        }
        st.data_version = version;
        st.modified.set(false);
        for (tab, rows) in tabs.iter().zip(fresh) {
            tab.replace(rows);
        }
        Ok(Value::Undefined)
    }

    fn read_new(&self) -> CallResult<Value> {
        self.refuse_group_without_hierarchy("Прочитать")?;
        let unknown = {
            let st = self.state.borrow();
            if self.folder_flag() == Some(true) {
                Some("новая группа")
            } else if st.tabular.iter().any(|t| !t.is_empty()) {
                Some("новый объект со строками табличной части")
            } else if st.new_ref.is_some() {
                Some("новый объект со ссылкой УстановитьСсылкуНового")
            } else {
                None
            }
        };
        if let Some(what) = unknown {
            return Err(self.not_implemented(&format!("Прочитать: {what}")).into());
        }
        let mut st = self.state.borrow_mut();
        let st = &mut *st;
        for slot in st.attributes.iter_mut().chain(st.common.iter_mut()) {
            *slot = None;
        }
        st.modified.set(false);
        Ok(Value::Undefined)
    }

    fn copy(&self, ex: &mut Execution) -> CallResult<Value> {
        self.taken_whole()?;
        self.refuse_group_without_hierarchy("Скопировать")?;
        let new = new_instance(ex, &self.app, self.obj, self.folder_flag().unwrap_or(false))?;
        let def = self.app.model().obj(self.obj);
        let code_copied = def.kind == crate::model::ObjKind::Catalog && !def.behavior.autonumbering;
        let mut values: Vec<(usize, Value)> = Vec::with_capacity(def.fields.len());
        for (i, f) in def.fields.iter().enumerate() {
            if code_copied && f.std == Some(StdAttr::Code) {
                values.push((i, self.attr(ex, i)?));
                continue;
            }
            if matches!(
                f.std,
                Some(
                    StdAttr::Ref
                        | StdAttr::Predefined
                        | StdAttr::PredefinedDataName
                        | StdAttr::DeletionMark
                        | StdAttr::Code
                        | StdAttr::IsFolder
                        | StdAttr::Date
                        | StdAttr::Number
                        | StdAttr::Posted
                )
            ) || self.hidden(i)
            {
                continue;
            }
            let v = self.attr(ex, i)?;
            if (matches!(v, Value::Undefined) || crate::values::field::is_empty_storage(&v))
                && f.types
                    .atoms
                    .iter()
                    .any(|a| matches!(a, TypeAtom::ValueStorage | TypeAtom::Binary))
            {
                continue;
            }
            if def.kind != crate::model::ObjKind::Catalog
                && bsl_stdlib::value_storage_bytes(&v).is_some()
            {
                return Err(self
                    .not_implemented(&format!("Скопировать: {} со значением", f.name))
                    .into());
            }
            values.push((i, v));
        }
        let mut common = Vec::with_capacity(def.common.len());
        for j in 0..def.common.len() {
            common.push(self.common_attr(ex, j)?);
        }
        let heap = values
            .iter()
            .map(|(_, v)| v)
            .chain(&common)
            .fold(0u64, |n, v| {
                n.saturating_add(crate::read_budget::value_heap(v))
            });
        crate::read_budget::reserve(ex, heap.saturating_add(new.state.borrow().row.bytes()))?;
        {
            let mut st = new.state.borrow_mut();
            for (i, v) in values {
                if let Some(slot) = st.attributes.get_mut(i) {
                    *slot = Some(v);
                }
            }
            st.common = common.into_iter().map(Some).collect();
            let sources: Vec<Vec<Vec<Value>>> = self
                .state
                .borrow()
                .tabular
                .iter()
                .map(|t| t.lines())
                .collect();
            for (tab, lines) in st.tabular.iter().zip(sources) {
                tab.fill_from(lines);
            }
            st.modified.set(true);
        }
        crate::write_hooks::after_copy(ex, &new, self)?;
        new.state.borrow().modified.set(false);
        Ok(Value::Object(new))
    }

    fn level(&self, ex: &mut Execution) -> CallResult<Value> {
        let stored = {
            let st = self.state.borrow();
            if st.is_new { None } else { st.r }
        };
        if let Some(r) = stored {
            return crate::hierarchy::call(ex, &self.app, r, "Уровень", &[]);
        }
        let parent = match crate::hierarchy::parent_field(&self.app, self.obj) {
            Some(i) => as_ref(&self.attr(ex, i)?).filter(|p| !p.is_empty()),
            None => None,
        };
        let Some(parent) = parent else {
            return Err(self.not_implemented("Уровень: новый объект").into());
        };
        let up = crate::hierarchy::call(ex, &self.app, parent, "Уровень", &[])?;
        match &up {
            Value::Number(n) => match n.to_i64().and_then(|n| n.checked_add(1)) {
                Some(level) => Ok(Value::from(level)),
                None => Err(self.not_implemented("Уровень: новый объект").into()),
            },
            _ => Err(self.not_implemented("Уровень: новый объект").into()),
        }
    }

    fn fill(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let data = arg_value(ex, args, 0)?;
        let data = if !bsl_stdlib::is_fixed_structure(&data)
            && bsl_stdlib::structure_fields(&data).is_some_and(|f| f.is_empty())
        {
            Value::Undefined
        } else {
            data
        };
        let filling = FILLING_TEXT.with(|t| t.borrow_mut().take());
        let filling = filling.as_deref();
        let def = self.app.model().obj(self.obj);
        if def.kind != ObjKind::Catalog {
            if !self.state.borrow().is_new {
                return Err(self.not_implemented("Заполнить").into());
            }
            let document_data = def.kind == ObjKind::Document
                && (as_ref(&data).is_some() || bsl_stdlib::structure_fields(&data).is_some());
            if !matches!(data, Value::Undefined) && !document_data {
                return Err(self.not_implemented("Заполнить: данные заполнения").into());
            }
        }
        if filling.is_some() && def.kind != ObjKind::Catalog {
            return Err(self
                .not_implemented("Заполнить: текст заполнения не справочника")
                .into());
        }
        let text = bsl_vm::Place::temp(match filling {
            Some(t) => Value::String(bsl_prim::Str::from(t)),
            None => Value::Undefined,
        });
        let standard = bsl_vm::Place::temp(Value::Bool(true));
        crate::events::filling(ex, &self.rc()?, data.clone(), &text, &standard)?;
        if def.kind == ObjKind::Catalog {
            let on = !matches!(standard.temp_value(), Some(Value::Bool(false)));
            if on {
                if let Some(r) = as_ref(&data)
                    && let Some(name) = self.ref_fill_target(r)
                {
                    return Err(self
                        .not_implemented(&format!(
                            "Заполнить: ссылка как данные заполнения ({name})"
                        ))
                        .into());
                }
                self.fill_fields(ex, &data)?;
                if let Some(t) = filling {
                    self.fill_description(ex, t)?;
                }
            }
            self.state.borrow().modified.set(true);
        } else if def.kind == ObjKind::Document {
            let on = !matches!(standard.temp_value(), Some(Value::Bool(false)));
            if on {
                if let Some(r) = as_ref(&data) {
                    self.document_ref_fill(ex, r)?;
                }
                self.fill_fields(ex, &data)?;
            }
            self.state.borrow().modified.set(true);
        }
        Ok(Value::Undefined)
    }

    fn fill_description(&self, ex: &mut Execution, text: &str) -> CallResult<()> {
        let model = self.app.model();
        let def = model.obj(self.obj);
        let first = model
            .config
            .objects
            .iter()
            .find(|o| o.id == def.md)
            .and_then(|md| match md.prop("InputByString") {
                Some(md_model::Value::FieldList(l)) => l.first().cloned(),
                _ => None,
            });
        let description = format!("Catalog.{}.StandardAttribute.Description", def.name);
        let length = def.behavior.description_length as usize;
        if first.as_deref() != Some(description.as_str()) || length == 0 {
            return Err(self
                .not_implemented(
                    "Заполнить: текст заполнения без наименования первым полем ввода по строке",
                )
                .into());
        }
        let cut: String = text.chars().take(length).collect();
        let me = Value::Object(self.rc()?);
        ex.set_member(
            &me,
            "Наименование",
            Value::String(bsl_prim::Str::from(cut.as_str())),
        )?;
        Ok(())
    }

    fn document_ref_fill(&self, ex: &mut Execution, r: RefValue) -> CallResult<()> {
        for i in self.ref_fill_fields(r) {
            if as_ref(&self.attr(ex, i)?) != Some(r) {
                if self.chooses_items_only(i) && self.ref_is_folder(ex, r)? {
                    continue;
                }
                let model = self.app.model();
                let name = model
                    .obj(self.obj)
                    .fields
                    .get(i)
                    .map_or("", |f| f.name.as_str());
                return Err(self
                    .not_implemented(&format!("Заполнить: ссылка как данные заполнения ({name})"))
                    .into());
            }
        }
        Ok(())
    }

    fn chooses_items_only(&self, i: usize) -> bool {
        let model = self.app.model();
        let def = model.obj(self.obj);
        let Some(id) = def.fields.get(i).and_then(|f| f.md) else {
            return false;
        };
        model
            .config
            .object(def.md)
            .and_then(|md| md.children.iter().find(|c| c.id == id))
            .and_then(|c| c.props.iter().find(|p| p.name == "ChoiceFoldersAndItems"))
            .is_some_and(|p| matches!(&p.value, md_model::Value::Text(t) if t == "Items"))
    }

    fn ref_is_folder(&self, ex: &mut Execution, r: RefValue) -> CallResult<bool> {
        let model = self.app.model();
        let def = model.obj(r.obj);
        if !def.behavior.hierarchy_folders {
            return Ok(false);
        }
        let Some(i) = def
            .fields
            .iter()
            .position(|f| f.std == Some(StdAttr::IsFolder))
        else {
            return Ok(false);
        };
        let row = crate::read::read_object_row(ex, &self.app, r)?;
        Ok(matches!(
            row.value(ex, &self.app, r.obj, i)?,
            Value::Bool(true)
        ))
    }

    fn ref_fill_target(&self, r: RefValue) -> Option<String> {
        let first = *self.ref_fill_fields(r).first()?;
        Some(
            self.app
                .model()
                .obj(self.obj)
                .fields
                .get(first)?
                .name
                .clone(),
        )
    }

    fn ref_fill_fields(&self, r: RefValue) -> Vec<usize> {
        let model = self.app.model();
        let def = model.obj(self.obj);
        let kind = model.obj(r.obj).kind;
        let md = model.config.object(def.md);
        def.fields
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                let candidate = match (f.std, f.md) {
                    (Some(StdAttr::Parent | StdAttr::Owner), _) => true,
                    (_, Some(id)) => md
                        .and_then(|md| md.children.iter().find(|c| c.id == id))
                        .and_then(|c| c.props.iter().find(|p| p.name == "FillFromFillingValue"))
                        .is_some_and(|p| match &p.value {
                            md_model::Value::Bool(b) => *b,
                            md_model::Value::Text(t) => t == "true",
                            _ => false,
                        }),
                    _ => false,
                };
                candidate
                    && f.types.atoms.iter().any(|a| match a {
                        TypeAtom::Ref(o) => *o == r.obj,
                        TypeAtom::AnyRef(k) => k.is_none_or(|k| k == kind),
                        TypeAtom::Platform(_) => true,
                        _ => false,
                    })
            })
            .map(|(i, _)| i)
            .collect()
    }
}

fn task_std_assigned(std: Option<StdAttr>) -> bool {
    matches!(
        std,
        Some(StdAttr::Date | StdAttr::Description | StdAttr::Executed)
    )
}

impl HostObject for ObjectInstance {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        let st = self.state.borrow();
        visit.allocation(Rc::as_ptr(&st.row) as usize, st.row.bytes())?;
        if st.attributes.capacity() != 0
            && visit.allocation(
                st.attributes.as_ptr() as usize,
                crate::read_budget::slots::<Option<Value>>(st.attributes.capacity()),
            )?
        {
            for value in st.attributes.iter().flatten() {
                visit.value(value)?;
            }
        }
        if st.common.capacity() != 0
            && visit.allocation(
                st.common.as_ptr() as usize,
                crate::read_budget::slots::<Option<Value>>(st.common.capacity()),
            )?
        {
            for value in st.common.iter().flatten() {
                visit.value(value)?;
            }
        }
        for tab in &st.tabular {
            let tab: ObjRef = tab.clone();
            visit.value(&Value::Object(tab))?;
        }
        if let Some(extra) = &st.extra {
            visit.value(extra)?;
        }
        if let Some(exchange) = &st.exchange {
            let exchange: ObjRef = exchange.clone();
            visit.value(&Value::Object(exchange))?;
        }
        if let Some(history) = &st.history {
            let history: ObjRef = history.clone();
            visit.value(&Value::Object(history))?;
        }
        if let Some(sequences) = &st.sequences {
            visit.value(sequences)?;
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
        if let Some(e) = self.document_property_after_rollback(ex, m) {
            return Err(e.into());
        }
        if let Some(field) = self.not_taken_member(ex, m) {
            return Err(not_taken_error(&field).into());
        }
        if (ATTR_BASE..COMMON_BASE).contains(&m.0) {
            return self.attr(ex, (m.0 - ATTR_BASE) as usize);
        }
        if (COMMON_BASE..TAB_BASE).contains(&m.0) {
            return self.common_attr(ex, (m.0 - COMMON_BASE) as usize);
        }
        if (TAB_BASE..VAR_BASE).contains(&m.0) {
            return self.section((m.0 - TAB_BASE) as usize);
        }
        if (VAR_BASE..METHOD_BASE).contains(&m.0) {
            let place = self.var_place(m.0)?;
            return place.get(ex).map_err(CallError::Exc);
        }
        match self.member(ex, m) {
            Some((false, "Ссылка")) => {
                let r = {
                    let st = self.state.borrow();
                    st.r.filter(|_| !st.new_write_rolled_back())
                };
                match r {
                    Some(r) => Ok(ref_value(&self.app, r)?),
                    None => Ok(empty_ref(&self.app, self.obj)?),
                }
            }
            Some((false, "ВерсияДанных")) => {
                Ok(Value::from(self.state.borrow().data_version.as_str()))
            }
            Some((false, "ЭтотОбъект")) => self.this(),
            Some((false, "Движения"))
                if self.app.model().obj(self.obj).kind == ObjKind::Document =>
            {
                self.movements(ex)
            }
            Some((false, "ПринадлежностьПоследовательностям"))
                if self.app.model().obj(self.obj).kind == ObjKind::Document =>
            {
                if let Some(e) = self.document_after_rollback("ПринадлежностьПоследовательностям")
                {
                    return Err(e.into());
                }
                crate::sequences::membership(ex, self)
            }
            Some((false, "КомпоновщикНастроек"))
                if self.app.model().obj(self.obj).kind == ObjKind::Report =>
            {
                self.report_composer(ex)
            }
            Some((false, "СхемаКомпоновкиДанных"))
                if self.app.model().obj(self.obj).kind == ObjKind::Report =>
            {
                self.report_schema(ex)
            }
            Some((false, "ДополнительныеСвойства")) => self.extra(ex),
            Some((false, "ОбменДанными")) => {
                let e: ObjRef = self.exchange()?;
                Ok(Value::Object(e))
            }
            Some((false, "ЗаписьИсторииДанных"))
                if self.app.model().obj(self.obj).kind == ObjKind::Catalog =>
            {
                let h: ObjRef = self.history_params()?;
                Ok(Value::Object(h))
            }
            Some((false, ru)) => {
                let def = self.app.model().obj(self.obj);
                if let Some(i) = tabular_index(def, ru) {
                    return self.section(i);
                }
                match field_index(def, ru) {
                    Some(i) => self.attr(ex, i),
                    None if def.kind == ObjKind::Catalog => self.std_without_field(ru),
                    None if is_std_name(ru) => Err(Self::no_field(ru).into()),
                    None => Err(self.not_implemented(ru).into()),
                }
            }
            Some((true, ru)) => Err(self.not_implemented(ru).into()),
            None => Err(self.not_implemented(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if (VAR_BASE..METHOD_BASE).contains(&m.0) {
            let place = self.var_place(m.0)?;
            return place.set(ex, v).map_err(CallError::Exc);
        }
        let def = self.app.model().obj(self.obj);
        if (COMMON_BASE..TAB_BASE).contains(&m.0) {
            return self.assign_common(ex, (m.0 - COMMON_BASE) as usize, v);
        }
        if (ATTR_BASE..COMMON_BASE).contains(&m.0) {
            let index = (m.0 - ATTR_BASE) as usize;
            let field = def
                .fields
                .get(index)
                .ok_or_else(|| internal("no such object field"))?;
            let document_attr = def.kind == ObjKind::Document
                && matches!(
                    field.std,
                    None | Some(
                        StdAttr::Date | StdAttr::Number | StdAttr::Posted | StdAttr::DeletionMark
                    )
                );
            if def.kind == ObjKind::ExchangePlan {
                return self.assign_node(ex, index, v);
            }
            let processor_attr = matches!(def.kind, ObjKind::DataProcessor | ObjKind::Report);
            if def.kind == ObjKind::ChartOfCharacteristicTypes {
                return self.assign_chart(ex, index, v);
            }
            let process_attr = (matches!(def.kind, ObjKind::BusinessProcess | ObjKind::Task)
                && field.std.is_none())
                || (def.kind == ObjKind::Task && task_std_assigned(field.std));
            if def.kind != ObjKind::Catalog && !document_attr && !processor_attr && !process_attr {
                return Err(self.not_implemented(&field.name).into());
            }
            return self.assign(ex, index, v);
        }
        if (TAB_BASE..VAR_BASE).contains(&m.0) {
            let name = def
                .tabular
                .get((m.0 - TAB_BASE) as usize)
                .map(|t| t.name.clone())
                .unwrap_or_default();
            return Err(not_writable(&name).into());
        }
        match self.member(ex, m) {
            Some((false, ru)) if def.kind == ObjKind::Catalog => match field_index(def, ru) {
                Some(i) => self.assign(ex, i, v),
                None => match crate::read::std_attr_named(ru) {
                    Some(StdAttr::Owner) => {
                        Err(crate::write::use_error(keys::CATALOG_HAS_NO_OWNER).into())
                    }
                    Some(StdAttr::Parent) => {
                        Err(crate::write::use_error(keys::CATALOG_NOT_MULTILEVEL).into())
                    }
                    Some(attr)
                        if !matches!(
                            attr,
                            StdAttr::Ref | StdAttr::Predefined | StdAttr::IsFolder
                        ) =>
                    {
                        Err(self
                            .not_implemented(&format!("{ru}: реквизит нулевой длины"))
                            .into())
                    }
                    _ => Err(not_writable(ru).into()),
                },
            },
            Some((false, ru)) if def.kind == ObjKind::ExchangePlan => match field_index(def, ru) {
                Some(i) => self.assign_node(ex, i, v),
                None => Err(not_writable(ru).into()),
            },
            Some((false, ru)) if def.kind == ObjKind::ChartOfCharacteristicTypes => {
                match field_index(def, ru) {
                    Some(i) => self.assign_chart(ex, i, v),
                    None => match crate::read::std_attr_named(ru) {
                        Some(StdAttr::Parent) => {
                            Err(crate::write::use_error(keys::CHART_NOT_MULTILEVEL).into())
                        }
                        Some(StdAttr::Code) => Err(self
                            .not_implemented(&format!("{ru}: реквизит нулевой длины"))
                            .into()),
                        _ => Err(self.not_implemented(ru).into()),
                    },
                }
            }
            Some((false, ru)) if def.kind == ObjKind::Task => match field_index(def, ru) {
                Some(i) if task_std_assigned(def.fields.get(i).and_then(|f| f.std)) => {
                    self.assign(ex, i, v)
                }
                _ => Err(self.not_implemented(ru).into()),
            },
            Some((false, ru)) if def.kind == ObjKind::Document => match field_index(def, ru) {
                Some(i)
                    if matches!(
                        def.fields.get(i).and_then(|f| f.std),
                        None | Some(
                            StdAttr::Date
                                | StdAttr::Number
                                | StdAttr::Posted
                                | StdAttr::DeletionMark
                        )
                    ) =>
                {
                    self.assign(ex, i, v)
                }
                _ => Err(self.not_implemented(ru).into()),
            },
            Some((false, "СхемаКомпоновкиДанных")) if def.kind == ObjKind::Report => {
                self.set_report_schema(ex, v)
            }
            Some((_, ru)) => Err(self.not_implemented(ru).into()),
            None => Err(self.not_implemented(&m.0.to_string()).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m.0 >= LAYER_BASE {
            let (layer, name) = self
                .layer_method(m)
                .ok_or_else(|| internal("no such method of an extension"))?;
            return ex
                .call_weighted(&layer, &name, args, EXPORT_CALL_WEIGHT)
                .map_err(CallError::Exc);
        }
        if m.0 >= METHOD_BASE {
            let module = self
                .module()
                .ok_or_else(|| internal("the object has no module"))?;
            let name = module
                .module()
                .methods
                .get((m.0 - METHOD_BASE) as usize)
                .map(|c| c.name.name.to_string())
                .ok_or_else(|| internal("no such module method"))?;
            return ex
                .call_weighted(&module, &name, args, EXPORT_CALL_WEIGHT)
                .map_err(CallError::Exc);
        }
        let member = self.member(ex, m);
        let kind = self.app.model().obj(self.obj).kind;
        if kind == ObjKind::Document
            && let Some((true, method)) = member
            && let Some(e) = self.document_after_rollback(method)
        {
            return Err(e.into());
        }
        if kind == ObjKind::Document
            && matches!(member, Some((true, "МоментВремени")))
            && self.state.borrow().dead
        {
            return Err(crate::codes::document_not_selected().into());
        }
        if member.is_some_and(|(method, _)| method) {
            self.live()?;
        }
        let catalog = kind == ObjKind::Catalog;
        let document = kind == ObjKind::Document;
        let node = kind == ObjKind::ExchangePlan;
        let chart = kind == ObjKind::ChartOfCharacteristicTypes;
        let process = kind == ObjKind::BusinessProcess;
        let task = kind == ObjKind::Task;
        let report = kind == ObjKind::Report;
        let data_processor = kind == ObjKind::DataProcessor;
        match member {
            Some((true, "Записать")) if document => {
                crate::write::write_document(ex, &self.rc()?, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "УстановитьНовыйНомер")) if document => {
                crate::codes::set_new_number_method(ex, &self.rc()?, args)
            }
            Some((true, "МоментВремени")) if document => self.point_in_time(ex),
            Some((true, "Удалить")) if document => crate::delete::delete_document(ex, self),
            Some((true, "УстановитьПометкуУдаления")) if document => {
                crate::delete::set_mark_document(ex, self, args)
            }
            Some((true, "СкомпоноватьРезультат")) if kind == ObjKind::Report =>
            {
                self.compose_result(ex, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "ПолучитьМакет"))
                if matches!(
                    self.app.model().obj(self.obj).kind,
                    ObjKind::DataProcessor | ObjKind::Report
                ) =>
            {
                crate::templates::get(ex, &self.app, self.obj, args)
            }
            Some((true, "Заполнить")) => self.fill(ex, args),
            Some((true, "ЭтоНовый")) => Ok(Value::Bool(self.state.borrow().is_new)),
            Some((true, "Заблокировать")) if (catalog || document) && args.is_empty() =>
            {
                let r = self.state.borrow().r;
                crate::object_locks::lock_object(ex, &self.app, r, self.lock.id)
            }
            Some((true, "Заблокирован")) if (catalog || document) && args.is_empty() => {
                let r = self.state.borrow().r;
                crate::object_locks::object_locked(ex, &self.app, r, self.lock.id)
            }
            Some((true, "Разблокировать")) if (catalog || document) && args.is_empty() =>
            {
                let r = self.state.borrow().r;
                crate::object_locks::unlock_object(ex, &self.app, r, self.lock.id)
            }
            Some((true, "Модифицированность")) => {
                Ok(Value::Bool(self.state.borrow().modified.get()))
            }
            Some((true, "Метаданные")) => {
                use crate::meta::{MdKey, MdPath, value_of};
                let cx = self
                    .app
                    .md_ctx()
                    .ok_or_else(|| internal("no Метаданные context"))?;
                Ok(value_of(&cx, ex, MdKey::Path(MdPath::Object(self.obj))))
            }
            Some((true, "Записать")) if catalog || node || chart || process || task => {
                self.refuse_changed_history_params()?;
                crate::write::write(ex, &self.rc()?)?;
                Ok(Value::Undefined)
            }
            Some((true, "Прочитать")) if catalog => self.read_again(ex),
            Some((true, "Уровень")) if catalog => self.level(ex),
            Some((true, "ПроверитьЗаполнение"))
                if catalog
                    || document
                    || chart
                    || process
                    || task
                    || node
                    || report
                    || data_processor =>
            {
                Ok(Value::Bool(crate::events::check_filling(ex, &self.rc()?)?))
            }
            Some((true, "Скопировать")) if catalog || document || chart || process => {
                self.copy(ex)
            }
            Some((true, "УстановитьНовыйКод")) if catalog || node => {
                crate::codes::set_new_code_method(ex, &self.rc()?, args)
            }
            Some((true, "УстановитьСсылкуНового")) if catalog || chart || document => {
                self.set_new_ref(ex, args)
            }
            Some((true, "ПолучитьСсылкуНового")) if catalog || chart || document => {
                self.get_new_ref()
            }
            Some((true, ru @ ("Удалить" | "УстановитьПометкуУдаления"))) if catalog || chart => {
                crate::write_hooks::delete(ex, self, ru, args)
            }
            Some((true, ru @ "УстановитьПометкуУдаления")) if process || task => {
                crate::write_hooks::delete(ex, self, ru, args)
            }
            Some((_, ru)) => Err(self.not_implemented(ru).into()),
            None => Err(self.not_implemented(&m.0.to_string()).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let def = self.app.model().obj(self.obj);
        if def.kind == ObjKind::Enum {
            return None;
        }
        if let Some(i) = field_index(def, name).and_then(|i| u32::try_from(i).ok()) {
            return Some(MemberId(ATTR_BASE + i));
        }
        if let Some(i) = tabular_index(def, name).and_then(|i| u32::try_from(i).ok()) {
            return Some(MemberId(TAB_BASE + i));
        }
        if let Some(i) = common_index(def, name).and_then(|i| u32::try_from(i).ok()) {
            return Some(MemberId(COMMON_BASE + i));
        }
        let module = self.module()?;
        if let Some(i) = Self::exported_var(&module, name).and_then(|i| u32::try_from(i).ok()) {
            return Some(MemberId(VAR_BASE + i));
        }
        if let Some(m) = module
            .module()
            .method(name)
            .filter(|(_, code)| code.export)
            .map(|(i, _)| MemberId(METHOD_BASE + i))
        {
            return Some(m);
        }
        let (k, i, safe) = module.layer_export_at(name)?;
        let k = u32::try_from(k).ok().filter(|k| *k < 0x80)?;
        (!safe && i < 0x1_0000).then(|| MemberId(LAYER_BASE + (k << 16) + i))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if (ATTR_BASE..METHOD_BASE).contains(&m.0) {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        if m.0 < METHOD_BASE {
            return None;
        }
        let module = self.module()?;
        let layer;
        let (module, idx) = if m.0 >= LAYER_BASE {
            layer = module.layer_at(((m.0 - LAYER_BASE) >> 16) as usize)?;
            (&layer, (m.0 - LAYER_BASE) & 0xFFFF)
        } else {
            (&module, m.0 - METHOD_BASE)
        };
        let code = module.module().methods.get(idx as usize)?;
        let clamp = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        let required = code
            .params
            .iter()
            .rposition(|p| p.default.is_none())
            .map_or(0, |i| i + 1);
        Some(MemberKind::Method {
            is_function: code.kind == MethodKind::Function,
            min_args: clamp(required),
            max_args: Some(clamp(code.params.len())),
        })
    }

    fn property_names(
        &self,
        ex: &mut Execution,
        retained: u64,
    ) -> CallResult<Option<Vec<bsl_prim::Str>>> {
        fill_names::names(self, ex, retained)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let (m, _, _) = self.indexed(ex, key)?;
        self.get(ex, m)
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let (m, writable, name) = self.indexed(ex, key)?;
        if (TAB_BASE..VAR_BASE).contains(&m.0) {
            return Err(self.not_implemented(&format!("[{name}] = ")).into());
        }
        let def = self.app.model().obj(self.obj);
        let zero_length = field_index(def, &name).is_none()
            && matches!(
                crate::read::std_attr_named(&name),
                Some(StdAttr::Code | StdAttr::Description)
            );
        if !writable || zero_length {
            return Err(not_writable(&name).into());
        }
        let me = self.this()?;
        ex.set_member(&me, &name, v).map_err(CallError::Exc)
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        crate::present::object_presentation(ex, &self.app, self).map(Some)
    }

    fn filled_check(&self) -> Option<HostError> {
        if matches!(
            self.app.model().obj(self.obj).kind,
            ObjKind::DataProcessor | ObjKind::Report
        ) {
            let ru = "Проверка мутабельных значений на заполненность не поддерживается";
            return Some(HostError::text(ru, ru).raw());
        }
        None
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let any = other.as_any();
        if let Some(o) = any.downcast_ref::<ObjectInstance>() {
            return Some(std::ptr::eq(self, o));
        }
        if let Some(c) = any.downcast_ref::<ObjectCtx>() {
            return Some(std::ptr::eq(self, c.inst.as_ptr()));
        }
        Some(false)
    }
}

struct ObjectCtx {
    inst: Weak<ObjectInstance>,
    ty: TypeId,
}

impl ObjectCtx {
    fn target(&self) -> Result<Rc<ObjectInstance>, HostError> {
        self.inst
            .upgrade()
            .ok_or_else(|| internal("the object instance is gone"))
    }
}

impl HostObject for ObjectCtx {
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

    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.inst.upgrade()?.find_member(name)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        self.inst.upgrade()?.member_kind(m)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.target()?.index_get(ex, key)
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        self.target()?.index_set(ex, key, v)
    }

    fn property_names(
        &self,
        ex: &mut Execution,
        retained: u64,
    ) -> CallResult<Option<Vec<bsl_prim::Str>>> {
        self.target()?.property_names(ex, retained)
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        self.target()?.presentation(ex)
    }

    fn filled_check(&self) -> Option<HostError> {
        self.inst.upgrade()?.filled_check()
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let t = self.inst.upgrade()?;
        t.equals(other)
    }
}
