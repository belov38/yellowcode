use crate::Application;
use crate::events::{Event, Owner, Param};
use crate::model::{ObjDef, ObjId, ObjKind, StdAttr};
use crate::objects::ObjectInstance;
use crate::read::{ReadRow, field_index, read_object_row};
use crate::session::call_ctx;
use crate::values::refs::RefValue;
use crate::values::text::broken_ref_text;
use bsl_prim::Str;
use bsl_vm::{Arg, CallError, CallResult, Execution, ModuleInstanceRef, Place, Value};
use ibschema::values::RefId;
use query_exec::MissingPresentation;
use query_ir::QStr;
use std::collections::HashMap;
use std::rc::Rc;

const PRESENT_HANDLER: &str = "ОбработкаПолученияПредставления";
const FIELDS_HANDLER: &str = "ОбработкаПолученияПолейПредставления";
const PRESENT_HANDLER_EN: &str = "PresentationGetProcessing";
const FIELDS_HANDLER_EN: &str = "PresentationFieldsGetProcessing";

pub const HANDLER_WEIGHT: u32 = 208;

#[derive(Default)]
pub(crate) struct PresentationCache {
    done: HashMap<RefValue, Kept>,
    fields: HashMap<ObjId, FieldsInfo>,
    subscribed: HashMap<ObjId, (bool, bool)>,
}

const KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(20);

struct Kept {
    text: Vec<u16>,
    txn: Option<u64>,
    made: std::time::Instant,
}

impl Kept {
    fn holds(&self, txn: Option<u64>, now: std::time::Instant) -> bool {
        (self.txn.is_none() || self.txn == txn)
            && now.saturating_duration_since(self.made) < KEPT_FOR
    }
}

#[derive(Clone)]
struct FieldsInfo {
    names: Vec<String>,
    standard: bool,
}

impl PresentationCache {
    pub(crate) fn forget(&mut self, r: RefValue) {
        self.done.remove(&r);
    }

    pub(crate) fn forget_texts(&mut self) {
        self.done.clear();
    }
}

fn cache(ex: &mut Execution) -> Option<&mut PresentationCache> {
    call_ctx(ex).map(|c| &mut c.sess.presentations)
}

pub fn forget(ex: &mut Execution, r: RefValue) {
    if let Some(c) = cache(ex) {
        c.forget(r);
    }
}

pub fn forget_value(ex: &mut Execution, v: &Value) {
    if let Some(r) = crate::values::refs::as_ref(v) {
        forget(ex, r);
    }
}

pub fn forget_texts(ex: &mut Execution) {
    if let Some(c) = cache(ex) {
        c.forget_texts();
    }
}

pub fn ref_presentation(ex: &mut Execution, app: &Application, r: RefValue) -> CallResult<Str> {
    if r.is_empty() {
        return Ok(Str::new());
    }
    let def = app.model().obj(r.obj);
    if def.kind == ObjKind::Enum {
        let found = def
            .enum_values
            .iter()
            .find(|v| RefId::from_uuid(v.md) == r.id);
        return Ok(match found {
            Some(v) => {
                Str::from(strict_synonym(&v.synonym, &v.name, &app.model().lang_code).as_str())
            }
            None => broken(app, r),
        });
    }
    if crate::rights::reads_under_rights(ex)
        && let Ok((crate::rights::DataRead::Denied, _)) = crate::rights::of_presentation(ex, |ex| {
            crate::rights::data_read_conditions(ex, app, def.md)
        })
    {
        return Ok(broken(app, r));
    }
    let row = match crate::rights::of_presentation(ex, |ex| read_object_row(ex, app, r)) {
        Err(CallError::Host(e)) if crate::select::is_record_denied(&e) => {
            return Ok(broken(app, r));
        }
        row => row?,
    };
    if !row.found {
        return Ok(broken(app, r));
    }
    present_of(ex, app, r.obj, Some(r), &Of::Row(row))
}

pub(crate) fn query_presentation(
    ex: &mut Execution,
    app: &Application,
    r: RefValue,
) -> CallResult<Str> {
    let row = read_object_row(ex, app, r)?;
    if !row.found {
        return Ok(broken(app, r));
    }
    present_of(ex, app, r.obj, None, &Of::Row(row))
}

pub fn object_presentation(
    ex: &mut Execution,
    app: &Application,
    o: &ObjectInstance,
) -> CallResult<Str> {
    let obj = o.obj;
    let def = app.model().obj(obj);
    if matches!(def.kind, ObjKind::DataProcessor | ObjKind::Report) {
        let lang = ex.script_variant();
        let object = if lang == bsl_vm::Lang::Ru {
            "Объект"
        } else {
            "Object"
        };
        return Ok(Str::from(
            format!("{}{object}.{}", def.kind.name(lang), def.name).as_str(),
        ));
    }
    present_of(ex, app, obj, None, &Of::Object(o))
}

fn broken(app: &Application, r: RefValue) -> Str {
    let no = app
        .model()
        .storage_of(r.obj)
        .and_then(|s| s.ref_number)
        .unwrap_or(0);
    Str::from(broken_ref_text(no, &r.id).as_str())
}

pub fn hidden_in_a_list(ex: &mut Execution, v: &Value) -> Option<Str> {
    use crate::rights::{DataRead, data_read_conditions, of_presentation};
    if !crate::rights::reads_under_rights(ex) {
        return None;
    }
    let r = crate::values::refs::as_ref(v).filter(|r| !r.is_empty())?;
    let app = crate::values::refs::app_of(v)?;
    let def = app.model().obj(r.obj);
    if def.kind == ObjKind::Enum {
        return None;
    }
    let hidden = match of_presentation(ex, |ex| data_read_conditions(ex, &app, def.md)) {
        Ok((DataRead::Denied, _)) => true,
        Ok((DataRead::Allowed, conditions)) => {
            !conditions.is_empty()
                && matches!(
                    of_presentation(ex, |ex| read_object_row(ex, &app, r)),
                    Err(CallError::Host(e)) if crate::select::is_record_denied(&e)
                )
        }
        Err(_) => false,
    };
    hidden.then(|| broken(&app, r))
}

pub enum ForClient {
    Object(Str),
    Missing(Str),
}

pub fn for_client(ex: &mut Execution, v: &Value) -> Result<ForClient, bsl_vm::Exception> {
    match missing(ex, v).map_err(|e| ex.call_error(e)) {
        Ok(Some(text)) => return Ok(ForClient::Missing(text)),
        Ok(None) => {}
        Err(e) if stops(&e) => return Err(e),
        Err(e) => {
            log_refusal(v, "the rights are not known, told as a missing object", &e);
            let text = crate::values::refs::as_ref(v)
                .zip(crate::values::refs::app_of(v))
                .map_or_else(Str::new, |(r, app)| broken(&app, r));
            return Ok(ForClient::Missing(text));
        }
    }
    forget_value(ex, v);
    match ex.present(v) {
        Ok(text) => Ok(ForClient::Object(text)),
        Err(e) if stops(&e) => Err(e),
        Err(e) => {
            log_refusal(v, "no presentation", &e);
            Ok(ForClient::Object(Str::new()))
        }
    }
}

fn log_refusal(v: &Value, what: &str, e: &bsl_vm::Exception) {
    let of = crate::values::refs::as_ref(v)
        .zip(crate::values::refs::app_of(v))
        .map(|(r, app)| {
            let def = app.model().obj(r.obj);
            format!("{}.{}", def.kind.name(bsl_vm::Lang::Ru), def.name)
        })
        .unwrap_or_default();
    eprintln!("yellowcode: misc?cmd=refs: {of}: {what}: {}", refusal_of(e));
}

fn refusal_of(e: &bsl_vm::Exception) -> String {
    let bsl_vm::Exception::Catchable(info) = e else {
        return "the call ended".into();
    };
    let mut at = Some(info);
    while let Some(i) = at {
        let text = i.description.to_string_lossy();
        if let Some(from) = text.find("Не реализовано в реплике") {
            let mut why = text[from..].lines().next().unwrap_or_default();
            if let Some(cut) = why.find("ошибка условия") {
                why = &why[..cut + "ошибка условия".len()];
            }
            return why.to_string();
        }
        at = i.cause.as_ref();
    }
    "an internal error".into()
}

fn missing(ex: &mut Execution, v: &Value) -> CallResult<Option<Str>> {
    use crate::rights::{DataRead, data_read_conditions, of_presentation, reads_under_rights};
    let (Some(r), Some(app)) = (
        crate::values::refs::as_ref(v),
        crate::values::refs::app_of(v),
    ) else {
        return Ok(Some(Str::new()));
    };
    let def = app.model().obj(r.obj);
    if def.kind == ObjKind::Enum {
        return Ok(Some(Str::new()));
    }
    if reads_under_rights(ex)
        && let (DataRead::Denied, _) =
            of_presentation(ex, |ex| data_read_conditions(ex, &app, def.md))?
    {
        return Ok(Some(broken(&app, r)));
    }
    if r.is_empty() {
        return Ok(Some(Str::new()));
    }
    let found = match of_presentation(ex, |ex| read_object_row(ex, &app, r)) {
        Err(CallError::Host(e)) if crate::select::is_record_denied(&e) => false,
        row => row?.found,
    };
    Ok((!found).then(|| broken(&app, r)))
}

pub fn stops(e: &bsl_vm::Exception) -> bool {
    use bsl_vm::FatalKind as K;
    let info = match e {
        bsl_vm::Exception::Catchable(info) => info,
        bsl_vm::Exception::Fatal(f) => {
            return match f.kind {
                K::Cancelled | K::Budget | K::Memory | K::StackOverflow => true,
                K::ModuleInit | K::Internal | K::Later { .. } => false,
            };
        }
    };
    let mut at = Some(info);
    while let Some(i) = at {
        let text = i.description.to_string_lossy();
        if text.contains("Не реализовано в реплике")
            || text.contains("Not implemented in the replica")
            || text.starts_with("internal:")
        {
            return false;
        }
        at = i.cause.as_ref();
    }
    true
}

pub(crate) fn of_event(ex: &mut Execution, v: &Value) -> CallResult<String> {
    match ex.present(v) {
        Ok(s) => Ok(s.to_string_lossy()),
        Err(e) if stops(&e) => Err(CallError::Exc(e)),
        Err(_) => Ok(String::new()),
    }
}

fn present_of(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    key: Option<RefValue>,
    of: &Of<'_>,
) -> CallResult<Str> {
    let Some(handler) = handler_of(ex, app, obj)? else {
        return standard(ex, app, obj, of);
    };
    let txn = |ex: &mut Execution| crate::txn::CallTxn::of_call(ex).and_then(|t| t.id());
    if let Some(k) = key {
        let now = txn(ex);
        if let Some(c) = cache(ex)
            && let Some(kept) = c.done.get(&k)
            && kept.holds(now, std::time::Instant::now())
        {
            return Ok(Str::from_units(&kept.text));
        }
    }
    let r = run_handler(ex, app, obj, of, &handler);
    if let Some(k) = key
        && let Ok(s) = &r
    {
        let txn = txn(ex);
        if let Some(c) = cache(ex) {
            let text = s.units().to_vec();
            let made = std::time::Instant::now();
            c.done.insert(k, Kept { text, txn, made });
        }
    }
    r
}

struct Handler {
    module: Option<bsl_vm::ModuleRef>,
    present: Option<String>,
    fields: Option<String>,
    subscribed_present: bool,
    subscribed_fields: bool,
}

impl Handler {
    fn presents(&self) -> bool {
        self.present.is_some() || self.subscribed_present
    }
}

fn subscribed(ex: &mut Execution, app: &Application, obj: ObjId) -> (bool, bool) {
    if let Some(found) = cache(ex).and_then(|c| c.subscribed.get(&obj).copied()) {
        return found;
    }
    let def = app.model().obj(obj);
    let to = |event| crate::events::has_subscription(app, def, "Manager", event);
    let found = (
        to(Event::PresentationGetProcessing),
        to(Event::PresentationFieldsGetProcessing),
    );
    if let Some(c) = cache(ex) {
        c.subscribed.insert(obj, found);
    }
    found
}

fn run_subscriptions(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    event: Event,
    params: &[Param],
) -> CallResult<()> {
    let shared = app.arc().ok_or_else(|| {
        bsl_vm::HostError::text("internal: the application", "internal: the application")
    })?;
    let owner = Owner {
        app,
        def: app.model().obj(obj),
        module: None,
        source: crate::managers::of_object(&shared, ex, obj).map_err(CallError::Exc)?,
        category: "Manager",
    };
    crate::events::run_for(ex, &owner, event, params, None).map(|_| ())
}

pub(crate) fn has_handler(ex: &mut Execution, app: &Application, obj: ObjId) -> bool {
    match handler_of(ex, app, obj) {
        Ok(handler) => handler.is_some(),
        Err(_) => true,
    }
}

fn handler_of(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Option<Handler>> {
    if let Err(why) = extension_handler(app, obj) {
        let type_name = format!("{}Ссылка", app.model().obj(obj).kind.name(bsl_vm::Lang::Ru));
        return Err(bsl_vm::HostError::not_implemented(
            &type_name,
            &format!("представление: {why}"),
        )
        .into());
    }
    let (subscribed_present, subscribed_fields) = subscribed(ex, app, obj);
    let module = app
        .modules()
        .of_object(obj, md_model::ModuleKind::ManagerModule);
    let (mut present, mut fields) = (None, None);
    if let Some(module) = module {
        let compiled = app
            .modules()
            .compiled_or_fatal(module, ex.lang())
            .map_err(CallError::Exc)?;
        let find = |names: [&str; 2]| {
            names
                .iter()
                .find_map(|n| compiled.method(n).map(|(_, m)| m.name.name.to_string()))
        };
        present = find([PRESENT_HANDLER, PRESENT_HANDLER_EN]);
        fields = find([FIELDS_HANDLER, FIELDS_HANDLER_EN]);
    }
    let any = present.is_some() || fields.is_some() || subscribed_present || subscribed_fields;
    Ok(any.then_some(Handler {
        module,
        present,
        fields,
        subscribed_present,
        subscribed_fields,
    }))
}

fn extension_handler(app: &Application, obj: ObjId) -> std::result::Result<(), String> {
    let mods = app.modules();
    let handlers = [
        PRESENT_HANDLER,
        PRESENT_HANDLER_EN,
        FIELDS_HANDLER,
        FIELDS_HANDLER_EN,
    ]
    .map(bsl_prim::fold_name);
    let def = app.model().obj(obj);
    let module = bsl_prim::fold_name(&format!(
        "{}.{}.ManagerModule",
        def.kind.md_kind().as_str(),
        def.name
    ));
    for e in &app.options().extensions {
        if let Some(x) = e.intercepts.iter().find(|x| {
            bsl_prim::fold_name(&x.module) == module
                && handlers.contains(&bsl_prim::fold_name(&x.target))
        }) {
            return Err(format!(
                "расширение «{}» перехватывает обработчик представления ({})",
                e.name, x.annotation
            ));
        }
    }
    for &m in mods.extension_managers(obj) {
        let methods = mods.extension_methods(m)?;
        if methods.iter().any(|x| handlers.contains(&x.folded)) {
            let extension = mods.extension_of(m).map_or("", |(_, n)| n);
            return Err(format!(
                "обработчик представления в модуле менеджера расширения «{extension}»"
            ));
        }
    }
    Ok(())
}

pub(crate) fn query_presentation_missing(
    ex: &mut Execution,
    app: &Application,
    r: RefValue,
) -> CallResult<Option<MissingPresentation>> {
    let Some(handler) = handler_of(ex, app, r.obj)? else {
        return Ok(None);
    };
    let inst = handler
        .module
        .map(|m| app.instance_in_call(ex, m).map_err(CallError::Exc))
        .transpose()?;
    if handler.fields.is_some() || handler.subscribed_fields {
        let names = data_fields(ex, app, r.obj, inst.as_ref(), &handler)?.names;
        let def = app.model().obj(r.obj);
        let reference = |n: &String| {
            (field_index(def, n).and_then(|i| def.fields.get(i)))
                .is_some_and(|f| f.std == Some(StdAttr::Ref))
        };
        if names.first().is_some_and(|n| !reference(n)) {
            return Ok(Some(match names.iter().any(reference) {
                true => MissingPresentation::NullBesideReference {
                    is_null: app.modules().compat() >= bsl_prim::CompatMode::Version(8, 3, 13),
                },
                false => MissingPresentation::Null,
            }));
        }
    }
    if !handler.presents() {
        return Ok(None);
    }
    Ok(run_present(ex, app, r.obj, &Of::Missing(r), &handler)?
        .map(|s| MissingPresentation::Text(QStr::from_str(&s.to_string_lossy()))))
}

fn run_handler(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    of: &Of<'_>,
    h: &Handler,
) -> CallResult<Str> {
    match run_present(ex, app, obj, of, h)? {
        Some(s) => Ok(s),
        None => standard(ex, app, obj, of),
    }
}

enum Of<'a> {
    Row(Rc<ReadRow>),
    Object(&'a ObjectInstance),
    Missing(RefValue),
}

fn is_ref(app: &Application, obj: ObjId, i: usize) -> bool {
    app.model().obj(obj).fields.get(i).and_then(|f| f.std) == Some(StdAttr::Ref)
}

impl Of<'_> {
    fn value(
        &self,
        ex: &mut Execution,
        app: &Application,
        obj: ObjId,
        i: usize,
    ) -> CallResult<Value> {
        match self {
            Of::Row(row) => row.value(ex, app, obj, i),
            Of::Object(o) if is_ref(app, obj, i) && o.state.borrow().r.is_none() => {
                Ok(Value::Undefined)
            }
            Of::Object(o) => o.attr(ex, i),
            Of::Missing(r) if is_ref(app, obj, i) => Ok(crate::values::refs::ref_value(app, *r)?),
            Of::Missing(_) => Ok(Value::Null),
        }
    }
}

fn run_present(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    of: &Of<'_>,
    h: &Handler,
) -> CallResult<Option<Str>> {
    let inst = h
        .module
        .map(|m| app.instance_in_call(ex, m).map_err(CallError::Exc))
        .transpose()?;
    let info = data_fields(ex, app, obj, inst.as_ref(), h)?;
    let def = app.model().obj(obj);
    if !h.presents() {
        if info.standard {
            return Ok(None);
        }
        if !matches!(def.kind, ObjKind::Document) {
            return Ok(Some(Str::from("<>")));
        }
        return match of {
            Of::Row(_) | Of::Object(_) => {
                document_of_fields(ex, app, obj, of, &info.names).map(Some)
            }
            Of::Missing(_) => Ok(None),
        };
    }
    let names = info.names;
    let mut data: Vec<(&str, Value)> = Vec::with_capacity(names.len());
    for n in &names {
        if let Some(i) = field_index(def, n) {
            let value = of.value(ex, app, obj, i)?;
            data.push((n.as_str(), value));
        }
    }
    let presentation = Place::temp(Value::from(""));
    let standard = Place::temp(Value::Bool(true));
    let mut args = [
        Arg::Val(bsl_stdlib::new_structure(data)),
        Arg::Place(presentation.clone()),
        Arg::Place(standard.clone()),
    ];
    let shown = args.first().and_then(|a| match a {
        Arg::Val(v) => Some(v.clone()),
        Arg::Place(_) | Arg::Omitted => None,
    });
    if let (Some(inst), Some(present)) = (&inst, &h.present) {
        ex.call_weighted(inst, present, &mut args, HANDLER_WEIGHT)
            .map_err(CallError::Exc)?;
    }
    if h.subscribed_present {
        let params = [
            Param::Val(shown.unwrap_or(Value::Undefined)),
            Param::Ref(presentation.clone()),
            Param::Ref(standard.clone()),
        ];
        run_subscriptions(ex, app, obj, Event::PresentationGetProcessing, &params)?;
    }
    if matches!(standard.temp_value(), Some(Value::Bool(false))) {
        return match presentation.temp_value() {
            Some(Value::String(s)) => Ok(Some(s)),
            Some(v) => ex.present(&v).map(Some).map_err(CallError::Exc),
            None => Ok(Some(Str::new())),
        };
    }
    Ok(None)
}

fn document_of_fields(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    of: &Of<'_>,
    names: &[String],
) -> CallResult<Str> {
    let def = app.model().obj(obj);
    let mut read = |a: StdAttr| -> CallResult<String> {
        let at = names
            .iter()
            .filter_map(|n| field_index(def, n))
            .find(|i| def.fields.get(*i).and_then(|f| f.std) == Some(a));
        let Some(i) = at else {
            return Ok(String::new());
        };
        let v = of.value(ex, app, obj, i)?;
        let text = match a {
            StdAttr::Date => date_text(ex, app, obj, &v)?,
            _ => ex.present(&v).map_err(CallError::Exc)?,
        };
        Ok(text.to_string_lossy())
    };
    let number = if numbered(def) {
        Some(read(StdAttr::Number)?)
    } else {
        None
    };
    let date = read(StdAttr::Date)?;
    let text = numbered_text(&title(app, obj), number.as_deref(), &date);
    Ok(Str::from(text.as_str()))
}

fn data_fields(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    inst: Option<&ModuleInstanceRef>,
    h: &Handler,
) -> CallResult<FieldsInfo> {
    let default = FieldsInfo {
        names: std::iter::once("Ссылка".to_string())
            .chain(standard_fields(app.model().obj(obj)))
            .collect(),
        standard: true,
    };
    if h.fields.is_none() && !h.subscribed_fields {
        return Ok(default);
    }
    if let Some(f) = cache(ex).and_then(|c| c.fields.get(&obj).cloned()) {
        return Ok(f);
    }
    if let Some(c) = cache(ex) {
        c.fields.insert(obj, default.clone());
    }
    let fields = Place::temp(bsl_stdlib::new_array(Vec::new()));
    let standard = Place::temp(Value::Bool(true));
    let mut ran = Ok(());
    if let (Some(inst), Some(name)) = (inst, &h.fields) {
        let mut args = [Arg::Place(fields.clone()), Arg::Place(standard.clone())];
        ran = ex
            .call_weighted(inst, name, &mut args, HANDLER_WEIGHT)
            .map(|_| ());
    }
    if ran.is_ok() && h.subscribed_fields {
        let params = [Param::Ref(fields.clone()), Param::Ref(standard.clone())];
        ran = match run_subscriptions(
            ex,
            app,
            obj,
            Event::PresentationFieldsGetProcessing,
            &params,
        ) {
            Ok(()) => Ok(()),
            Err(CallError::Exc(e)) => Err(e),
            Err(CallError::Host(e)) => Err(ex.error(e)),
        };
    }
    match ran {
        Ok(()) => {}
        Err(bsl_vm::Exception::Catchable(_)) => return Ok(default),
        Err(e) => {
            if let Some(c) = cache(ex) {
                c.fields.remove(&obj);
            }
            return Err(CallError::Exc(e));
        }
    }
    let named: Vec<String> = fields
        .temp_value()
        .and_then(|v| bsl_stdlib::array_items(&v))
        .unwrap_or_default()
        .iter()
        .filter_map(|v| match v {
            Value::String(s) => Some(s.to_string_lossy().trim().to_string()),
            _ => None,
        })
        .filter(|s| !s.is_empty())
        .collect();
    let keep_standard = matches!(standard.temp_value(), Some(Value::Bool(true)));
    let out = if keep_standard {
        default
    } else {
        FieldsInfo {
            names: named,
            standard: false,
        }
    };
    if let Some(c) = cache(ex) {
        c.fields.insert(obj, out.clone());
    }
    Ok(out)
}

fn standard_fields(def: &ObjDef) -> Vec<String> {
    let has = |a: StdAttr| {
        def.fields.iter().any(|f| f.std == Some(a))
            && (a != StdAttr::Number || numbered(def))
            && (a != StdAttr::Description || named(def))
    };
    let mut out = Vec::new();
    if has(StdAttr::Date) {
        out.extend([StdAttr::Number, StdAttr::Date]);
        out.extend((def.kind == ObjKind::Task).then_some(StdAttr::Description));
    } else {
        out.push(coded_attr(def));
    }
    out.into_iter()
        .filter(|a| has(*a))
        .map(|a| a.names().0.to_string())
        .collect()
}

pub(crate) fn coded_attr(def: &ObjDef) -> StdAttr {
    if def.behavior.present_by_code {
        StdAttr::Code
    } else {
        StdAttr::Description
    }
}

pub(crate) fn coded_text(text: Str) -> Str {
    if text.to_string_lossy().trim().is_empty() {
        Str::from("<>")
    } else {
        text
    }
}

pub(crate) fn numbered(def: &ObjDef) -> bool {
    def.behavior.number_length > 0
}

fn named(def: &ObjDef) -> bool {
    def.behavior.description_length > 0
}

pub(crate) fn numbered_text(head: &str, number: Option<&str>, date: &str) -> String {
    match number {
        Some(n) => format!("{head} {} от {date}", n.trim()),
        None => format!("{head} от {date}"),
    }
}

pub(crate) fn title(app: &Application, obj: ObjId) -> String {
    let def = app.model().obj(obj);
    let lang = &app.model().lang_code;
    crate::types::localized(&def.object_presentation, lang).map_or_else(
        || strict_synonym(&def.synonym, &def.name, lang),
        str::to_string,
    )
}

fn standard(ex: &mut Execution, app: &Application, obj: ObjId, of: &Of<'_>) -> CallResult<Str> {
    let def = app.model().obj(obj);
    let field = |ex: &mut Execution, a: StdAttr| -> CallResult<Option<Value>> {
        match def.fields.iter().position(|f| f.std == Some(a)) {
            Some(i) => of.value(ex, app, obj, i).map(Some),
            None => Ok(None),
        }
    };
    let text = |ex: &mut Execution, a: StdAttr| -> CallResult<Option<Str>> {
        match field(ex, a)? {
            Some(v) => ex.present(&v).map(Some).map_err(CallError::Exc),
            None => Ok(None),
        }
    };
    if let Some(date) = field(ex, StdAttr::Date)? {
        let date = date_text(ex, app, obj, &date)?.to_string_lossy();
        let number = text(ex, StdAttr::Number)?
            .filter(|_| numbered(def))
            .map(|s| s.to_string_lossy());
        let name = match def.kind {
            ObjKind::Task if named(def) => {
                text(ex, StdAttr::Description)?.map(|s| s.to_string_lossy())
            }
            _ => None,
        };
        let head = name.unwrap_or_else(|| title(app, obj));
        return Ok(Str::from(
            numbered_text(&head, number.as_deref(), &date).as_str(),
        ));
    }
    Ok(coded_text(text(ex, coded_attr(def))?.unwrap_or_default()))
}

pub(crate) fn date_text(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    date: &Value,
) -> CallResult<Str> {
    match date_format(app, obj) {
        Some(f) => match ex
            .call_global(
                "Формат",
                &mut [Arg::Val(date.clone()), Arg::Val(Value::from(f))],
            )
            .map_err(CallError::Exc)?
        {
            Value::String(s) => Ok(s),
            other => ex.present(&other).map_err(CallError::Exc),
        },
        None => ex.present(date).map_err(CallError::Exc),
    }
}

fn date_format(app: &Application, obj: ObjId) -> Option<&str> {
    let model = app.model();
    let md = model.config.object(model.obj(obj).md)?;
    let (_, en) = StdAttr::Date.names();
    let attr = md.standard_attributes().iter().find(|s| s.name == en)?;
    match &attr.props.iter().find(|p| p.name == "Format")?.value {
        md_model::Value::LStr(l) => crate::types::localized(l, &model.lang_code),
        _ => None,
    }
}

fn strict_synonym(s: &md_model::LocalString, name: &str, code: &str) -> String {
    crate::types::synonym(s, name, code)
}
