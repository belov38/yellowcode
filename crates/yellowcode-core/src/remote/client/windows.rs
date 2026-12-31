use std::rc::Rc;
use std::sync::Arc;

use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, MemberId, MemberKind,
    ModuleContext, Place, Registry, Value as VmValue,
};
use onec_client::{CallOutcome, ClientEvent, FormAction, FormEvent, Opening, Plan, Value};

use super::ui::{InFormAction, Opened, arg, needs_answer};
use super::{Shared, host_data, stop};

pub(crate) struct FormVm {
    pub(crate) object: VmValue,
    pub(crate) owner: VmValue,
    pub(crate) key: VmValue,
    pub(crate) mode: VmValue,
    pub(crate) on_close: VmValue,
    pub(crate) close_on_choice: bool,
    pub(crate) result: Option<VmValue>,
}

const MEMBERS: &[(&str, &str)] = &[
    ("Закрыть", "Close"),
    ("ОповеститьОВыборе", "NotifyChoice"),
    ("Открыть", "Open"),
    ("ОткрытьМодально", "DoModal"),
    ("Открыта", "IsOpen"),
    ("ВводДоступен", "InputAvailable"),
    ("Активизировать", "Activate"),
    ("ОбновитьОтображениеДанных", "RefreshDataRepresentation"),
    (
        "УстановитьПараметрыФункциональныхОпцийФормы",
        "SetFormFunctionalOptionParameters",
    ),
    ("Записать", "Write"),
    ("ВыбратьИзМенюАсинх", "ChooseFromMenuAsync"),
    ("ОтобразитьИзменениеДанных", "RepresentDataChange"),
    ("ПроверитьЗаполнение", "CheckFilling"),
    ("SaveDocument", "SaveDocument"),
    ("Прочитать", "Read"),
    ("ПолучитьРежимОтображенияРезультата", "GetResultViewMode"),
    ("ВладелецФормы", "FormOwner"),
    ("КлючУникальности", "UniqueKey"),
    ("РежимОткрытияОкна", "WindowOpeningMode"),
    ("ОписаниеОповещенияОЗакрытии", "OnCloseNotifyDescription"),
    ("ЗакрыватьПриВыборе", "CloseOnChoice"),
    ("ИмяФормы", "FormName"),
    ("Параметры", "Parameters"),
    ("Заголовок", "Title"),
    ("УникальныйИдентификатор", "UUID"),
    ("Модифицированность", "Modified"),
    (
        "СохраняемыеВНастройкахДанныеМодифицированы",
        "SavedInSettingsDataModified",
    ),
    ("Окно", "Window"),
    ("КлючТекущегоВарианта", "CurrentVariantKey"),
    ("ВариантМодифицирован", "VariantModified"),
    (
        "ПользовательскиеНастройкиМодифицированы",
        "UserSettingsModified",
    ),
];

const ADD_PROP_VARIANT_MODIFIED: u32 = 14;
const ADD_PROP_USER_SETTINGS_MODIFIED: u32 = 16;

const FIRST_PROPERTY: usize = 16;

pub(super) const MEMBER_BASE: u32 = 1 << 20;

pub(super) fn member(name: &str) -> Option<MemberId> {
    let n = fold_name(name);
    MEMBERS
        .iter()
        .position(|(ru, en)| fold_name(ru) == n || fold_name(en) == n)
        .and_then(|i| u32::try_from(i).ok())
        .map(|i| MemberId(MEMBER_BASE + i))
}

pub(super) fn member_for_form(run: &onec_client::FormRun, name: &str) -> Option<MemberId> {
    let m = member(name)?;
    let class = run.opened_form().class.as_deref();
    match name_of(m) {
        "ВариантМодифицирован" | "ПолучитьРежимОтображенияРезультата"
            if class != Some("report") =>
        {
            None
        }
        "ПользовательскиеНастройкиМодифицированы"
            if !matches!(class, Some("report" | "settingsComposer")) =>
        {
            None
        }
        _ => Some(m),
    }
}

pub(super) fn is_member(name: &str) -> bool {
    member(name).is_some()
}

pub(super) fn member_kind(m: MemberId) -> Option<MemberKind> {
    let i = m.0.checked_sub(MEMBER_BASE)? as usize;
    let (ru, _) = MEMBERS.get(i)?;
    if i >= FIRST_PROPERTY {
        let writable = matches!(
            *ru,
            "КлючУникальности"
                | "ОписаниеОповещенияОЗакрытии"
                | "ЗакрыватьПриВыборе"
                | "Заголовок"
                | "Модифицированность"
                | "СохраняемыеВНастройкахДанныеМодифицированы"
                | "ВариантМодифицирован"
                | "ПользовательскиеНастройкиМодифицированы"
        );
        return Some(MemberKind::Property {
            readable: true,
            writable,
        });
    }
    let (function, min, max) = match *ru {
        "Закрыть" => (true, 0, 1),
        "ОповеститьОВыборе" => (false, 1, 1),
        "ОткрытьМодально" => (true, 0, 1),
        "Открыта" => (true, 0, 0),
        "ВводДоступен" => (true, 0, 0),
        "Активизировать" => (false, 0, 0),
        "ОбновитьОтображениеДанных" => (false, 0, 1),
        "УстановитьПараметрыФункциональныхОпцийФормы" => {
            (false, 0, 2)
        }
        "Записать" => (true, 0, 1),
        "ВыбратьИзМенюАсинх" => (true, 1, 2),
        "ОтобразитьИзменениеДанных" => (false, 1, 2),
        "ПроверитьЗаполнение" => (true, 0, 0),
        "ПолучитьРежимОтображенияРезультата" => (true, 0, 0),
        "SaveDocument" => (true, 0, 1),
        _ => (false, 0, 0),
    };
    Some(MemberKind::Method {
        is_function: function,
        min_args: min,
        max_args: Some(max),
    })
}

pub(super) fn name_of(m: MemberId) -> &'static str {
    m.0.checked_sub(MEMBER_BASE)
        .and_then(|i| MEMBERS.get(i as usize))
        .map_or("", |(ru, _)| ru)
}

pub(super) fn instantiate_host_form(
    ex: &mut Execution,
    k: usize,
) -> Result<bsl_vm::ModuleInstanceRef, bsl_vm::Exception> {
    if let Some(inst) = host_data(ex).and_then(|d| {
        d.forms
            .iter()
            .find(|(j, _)| *j == k)
            .map(|(_, i)| i.clone())
    }) {
        return Ok(inst);
    }
    let b = match bridge(ex) {
        Ok(b) => b,
        Err(bsl_vm::CallError::Exc(e)) => return Err(e),
        Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
    };
    let (module, text, fid, names, ext_compiled) = {
        let bb = b.borrow();
        let run = bb.frm(k);
        let module = run.module_name().unwrap_or("Форма").to_string();
        let text = match run.client_module() {
            Some(t) => Some(super::with_server_methods(t, &run.view().methods)),
            None if !run.has_client_module() => {
                Some(super::with_server_methods("", &run.view().methods))
            }
            None => None,
        };
        let fid = run.instance_id().to_string();
        let (exports, app_vars) = host_data(ex).map_or_else(Default::default, |d| {
            (d.code.exports.clone(), d.code.app_vars.clone())
        });
        let names = super::names::ClientNames::new(run, exports, app_vars);
        let ext_compiled = if run.ext_modules().is_empty() {
            Ok(Vec::new())
        } else {
            super::compile_ext_forms(run, &names)
        };
        (module, text, fid, names, ext_compiled)
    };
    let compiled = match text {
        Some(t) => super::compile_form(&t, &module, &names)
            .map_err(|(t, _)| stop(ex, &format!("{module}: {t}"), false))?,
        None => {
            let t = format!("{module}: the client module of the form was not read");
            return Err(stop(ex, &t, false));
        }
    };
    let ext_compiled = ext_compiled.map_err(|(t, _)| stop(ex, &format!("{module}: {t}"), false))?;
    let (obj, types, kept_vars) = {
        let Some(d) = host_data(ex) else {
            return Err(ex.error(HostError::text(
                "Сеанс клиента закрыт",
                "The client session is closed",
            )));
        };
        let obj = match d.ui_forms.get(k - 1).map(|f| &f.object) {
            Some(VmValue::Object(o)) => o.clone(),
            _ => {
                return Err(ex.error(HostError::text("Нет формы", "No form")));
            }
        };
        let types = d.types;
        let kept_vars = d.host_form_vars.get(&fid).cloned();
        (obj, types, kept_vars)
    };
    let inst = ex.instantiate(&compiled, ModuleContext::Form(obj.clone()))?;
    let body = super::restore_host_form_vars(ex, &inst, kept_vars.as_deref(), types)?;
    if let Some(d) = host_data(ex) {
        d.forms.push((k, inst.clone()));
        d.host_form_body.push((k, body));
    }
    super::instantiate_ext_forms(ex, k, &ext_compiled, obj)?;
    Ok(inst)
}

fn vm(ex: &mut Execution, k: usize) -> Option<&mut FormVm> {
    let d = host_data(ex)?;
    k.checked_sub(1).and_then(|i| d.ui_forms.get_mut(i))
}

fn bridge(ex: &mut Execution) -> CallResult<Shared> {
    host_data(ex).map(|d| d.bridge.clone()).ok_or_else(|| {
        HostError::text("Сеанс клиента закрыт", "The client session is closed").into()
    })
}

fn failed_on_server(ex: &mut Execution, text: &str) -> Exception {
    let other = HostError::text(text, text);
    match host_data(ex).map(|d| d.bridge.clone()) {
        Some(b) => super::host::server_exception(ex, &b, other),
        None => ex.error(other),
    }
}

fn is_open(b: &super::Bridge, k: usize) -> bool {
    match k {
        0 => !b.main_closed,
        _ => b.ui.forms.get(k - 1).is_some_and(|f| f.open && !f.closed),
    }
}

fn shown_name(b: &super::Bridge, k: usize) -> String {
    match k {
        0 => b
            .run
            .view()
            .names
            .last()
            .cloned()
            .unwrap_or_else(|| b.run.form_id().to_string()),
        _ => {
            b.ui.forms
                .get(k - 1)
                .map_or_else(String::new, |f| f.name.clone())
        }
    }
}

fn journal(ex: &mut Execution, what: &str, k: usize, detail: Option<String>) {
    super::flush_messages(ex);
    if let Some(d) = host_data(ex) {
        let mut b = d.bridge.borrow_mut();
        let name = shown_name(&b, k);
        b.events.push(ClientEvent::Form {
            what: what.to_string(),
            form: k,
            name,
            detail,
        });
    }
}

fn event_chain(ex: &mut Execution, k: usize, e: FormEvent) -> Option<onec_client::FormEventChain> {
    let bridge = host_data(ex)?.bridge.clone();
    let mut b = bridge.borrow_mut();
    let b = &mut *b;
    let run = if k == 0 {
        &mut b.run
    } else {
        &mut b.ui.forms.get_mut(k - 1)?.run
    };
    if let Err(err) = b.session.form_events(run) {
        let w = format!("the events of the form were not read: {err}");
        run.view_mut().warnings.push(w);
    }
    if let Some(chain) = run.form_event_chain(e)
        && !chain.is_empty()
    {
        return Some(chain.clone());
    }
    run.handler_of(e).map(|h| onec_client::FormEventChain {
        slots: vec![onec_client::EventHandlerSlot {
            handlers: vec![(h.to_string(), onec_client::HandlerCallType::Before)],
        }],
    })
}

fn handler(ex: &mut Execution, k: usize, e: FormEvent) -> Option<String> {
    event_chain(ex, k, e).and_then(|c| c.first_handler().map(str::to_string))
}

fn run_event(
    ex: &mut Execution,
    k: usize,
    e: FormEvent,
    args: &mut [Arg],
) -> Result<bool, Exception> {
    let Some(chain) = event_chain(ex, k, e) else {
        return Ok(false);
    };
    let has_base = host_data(ex).is_some_and(|d| d.forms.iter().any(|(i, _)| *i == k));
    if !has_base {
        return Ok(false);
    }
    let (cancel_idx, std_idx) = match e {
        FormEvent::OnOpen | FormEvent::BeforeWrite => (Some(0), None),
        FormEvent::BeforeClose => (Some(0), Some(3)),
        FormEvent::ChoiceProcessing => (None, Some(2)),
        FormEvent::OnClose
        | FormEvent::AfterWrite
        | FormEvent::NotificationProcessing
        | FormEvent::OnSettingsChange => (None, None),
    };
    super::call_form_chain(ex, k, &chain, args, cancel_idx, std_idx)?;
    Ok(true)
}

fn flag(v: bool) -> Place {
    Place::temp(VmValue::Bool(v))
}

fn flag_value(p: &Place) -> bool {
    matches!(p.temp_value(), Some(VmValue::Bool(true)))
}

type Params = (Vec<(String, Value)>, Vec<(String, String)>);

fn params_of(ex: &mut Execution, v: &VmValue) -> Result<Params, Exception> {
    if matches!(v, VmValue::Undefined) {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut raw = Vec::new();
    let mut rest = Vec::new();
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        for (k, x) in fields {
            match super::values::record_key_of(&x) {
                Some(key) => match onec_client::dlist::record_key_val_xml(key) {
                    Some(xml) => raw.push((k.to_string(), xml)),
                    None => {
                        return Err(stop(
                            ex,
                            &format!(
                                "ОткрытьФорму: the parameter {k}: a key of a record with parts this client does not write"
                            ),
                            false,
                        ));
                    }
                },
                None => rest.push((k, x)),
            }
        }
    }
    if !raw.is_empty() {
        let mut out = Vec::new();
        for (k, x) in rest {
            match super::values::from_vm(ex, &x) {
                Ok(val) => out.push((k.to_string(), val)),
                Err(e) => {
                    return Err(stop(
                        ex,
                        &format!("ОткрытьФорму: the parameters: {e}"),
                        false,
                    ));
                }
            }
        }
        return Ok((out, raw));
    }
    match super::values::from_vm(ex, v) {
        Ok(Value::Structure(s)) => Ok((s.props().to_vec(), Vec::new())),
        Ok(_) => Err(ex.error(HostError::text(
            "Неверный тип параметра (2)",
            "Invalid parameter type (2)",
        ))),
        Err(e) => Err(stop(
            ex,
            &format!("ОткрытьФорму: the parameters: {e}"),
            false,
        )),
    }
}

fn blocks_owner(mode: &VmValue) -> bool {
    bsl_stdlib::enums::as_enum_value(mode)
        .is_some_and(|e| e.name_ru() == "БлокироватьОкноВладельца")
}

fn same_key(ex: &mut Execution, name: &str, key: &VmValue) -> Option<usize> {
    if matches!(key, VmValue::Undefined | VmValue::Bool(true)) {
        return None;
    }
    let d = host_data(ex)?;
    let b = d.bridge.borrow();
    if !b.main_closed {
        let main_name = b
            .run
            .view()
            .names
            .iter()
            .any(|n| fold_name(n) == fold_name(name));
        let main_id = b.run.instance_id();
        if main_name
            && !main_id.is_empty()
            && d.form_unique_keys
                .get(main_id)
                .is_some_and(|k| same_value(k, key))
        {
            return Some(0);
        }
    }
    d.ui_forms.iter().enumerate().find_map(|(i, f)| {
        let o = b.ui.forms.get(i)?;
        let same = fold_name(&o.name) == fold_name(name)
            && o.open
            && !o.closed
            && !blocks_owner(&f.mode)
            && same_value(&f.key, key);
        same.then_some(i + 1)
    })
}

fn same_value(a: &VmValue, b: &VmValue) -> bool {
    match (a, b) {
        (VmValue::Undefined, VmValue::Undefined) | (VmValue::Null, VmValue::Null) => true,
        (VmValue::Bool(x), VmValue::Bool(y)) => x == y,
        (VmValue::Number(x), VmValue::Number(y)) => x == y,
        (VmValue::String(x), VmValue::String(y)) => x == y,
        (VmValue::Date(x), VmValue::Date(y)) => x == y,
        (VmValue::Type(x), VmValue::Type(y)) => x == y,
        (VmValue::Object(x), VmValue::Object(y)) => {
            Rc::ptr_eq(x, y) || x.equals(&**y) == Some(true)
        }
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Get,
    Show,
    Modal,
}

pub(crate) fn open_form_named(ex: &mut Execution, name: &str) -> CallResult<VmValue> {
    let mut args = [Arg::Val(VmValue::from(name))];
    open_form(ex, &mut args, Open::Show)
}

pub(crate) fn open_platform_dialog(ex: &mut Execution, key: &str) -> CallResult<usize> {
    super::flush_messages(ex);
    let b = bridge(ex)?;
    let opened = {
        let mut bb = b.borrow_mut();
        let bb = &mut *bb;
        bb.session.form_open_with(&bb.run, key, &[])
    };
    let run = match opened {
        Ok(Opening::Opened(run)) => *run,
        Ok(Opening::Refused { text, .. })
        | Err(onec_client::SessionError::Step { message: text, .. }) => {
            return Err(CallError::Exc(ex.error(HostError::text(&text, &text))));
        }
        Err(e) => {
            let t = format!("{key}: the form was not opened: {e}");
            return Err(CallError::Exc(stop(ex, &t, false)));
        }
    };
    let mode = platform_catalog::catalog()
        .find_type("РежимОткрытияОкнаФормы")
        .and_then(|t| {
            bsl_stdlib::enums::enum_value(t, "БлокироватьВесьИнтерфейс")
                .or_else(|| bsl_stdlib::enums::client_enum_value(t, "БлокироватьВесьИнтерфейс"))
        })
        .unwrap_or(VmValue::Undefined);
    let k = instantiate(
        ex,
        &b,
        run,
        key.to_string(),
        VmValue::Undefined,
        VmValue::Undefined,
        mode,
        VmValue::Undefined,
    )?;
    journal(ex, "opened", k, None);
    show(ex, k)?;
    Ok(k)
}

fn open_form(ex: &mut Execution, args: &mut [Arg], how: Open) -> CallResult<VmValue> {
    let name_v = arg(ex, args, 0)?;
    let VmValue::String(name) = &name_v else {
        return Err(
            HostError::text("Неверный тип параметра (1)", "Invalid parameter type (1)").into(),
        );
    };
    let name = name.to_string_lossy();
    let params = arg(ex, args, 1)?;
    let owner = arg(ex, args, 2)?;
    let (key, on_close, mut mode) = match how {
        Open::Modal => (VmValue::Undefined, VmValue::Undefined, VmValue::Undefined),
        Open::Get => (arg(ex, args, 3)?, VmValue::Undefined, VmValue::Undefined),
        Open::Show => (arg(ex, args, 3)?, arg(ex, args, 6)?, arg(ex, args, 7)?),
    };
    if how == Open::Show {
        let target_window = arg(ex, args, 4)?;
        let single = bsl_stdlib::enums::as_enum_value(&target_window)
            .is_some_and(|e| e.name_en() == "SingleWindow");
        if single {
            let compat = bridge(ex)?
                .borrow()
                .session
                .login_info()
                .and_then(|l| l.compatibility_mode);
            if !compat.is_some_and(|c| c >= 80310) {
                return Err(super::stop(
                    ex,
                    "ОткрытьФорму: ВариантОткрытияОкна.ОтдельноеОкно in a compatibility mode below 8.3.10 (a window of \
                     its own) is not observed: not implemented on this client",
                    false,
                )
                .into());
            }
        } else if !matches!(target_window, VmValue::Undefined) {
            let is_win = target_window.as_object().is_some_and(|o| {
                o.as_any().is::<FormWindow>() || o.as_any().is::<super::MainWindow>()
            });
            if !is_win {
                return Err(HostError::text(
                    "Неверный тип параметра (5)",
                    "Invalid parameter type (5)",
                )
                .into());
            }
            mode = platform_catalog::catalog()
                .find_type("РежимОткрытияОкнаФормы")
                .and_then(|t| {
                    bsl_stdlib::enums::enum_value(t, "Независимый")
                        .or_else(|| bsl_stdlib::enums::client_enum_value(t, "Независимый"))
                })
                .unwrap_or(VmValue::Undefined);
        }
    }
    if let Some(k) = same_key(ex, &name, &key) {
        journal(ex, "activated", k, None);
        if k == 0 {
            return Ok(host_data(ex).map_or(VmValue::Undefined, |d| d.main.clone()));
        }
        return Ok(vm(ex, k).map_or(VmValue::Undefined, |f| f.object.clone()));
    }
    let url = match how {
        Open::Modal => None,
        Open::Get | Open::Show => match arg(ex, args, 5)? {
            VmValue::Undefined => None,
            VmValue::String(s) => Some(s.to_string_lossy()),
            _ => {
                return Err(super::stop(
                    ex,
                    "ОткрытьФорму: a navigation link that is not a string is not observed: not implemented on this \
                     client",
                    false,
                )
                .into());
            }
        },
    };
    let (params, raw) = params_of(ex, &params)?;
    super::flush_messages(ex);
    let b = bridge(ex)?;
    let opened = {
        let mut bb = b.borrow_mut();
        let bb = &mut *bb;
        bb.session
            .form_open_with_url(&bb.run, &name, &params, &raw, url.as_deref())
    };
    let run = match opened {
        Ok(Opening::Opened(run)) => *run,
        Ok(Opening::Refused { reason, text }) if reason.as_deref() == Some("-16") => {
            b.borrow_mut().events.push(ClientEvent::Form {
                what: "refused".to_string(),
                form: 0,
                name: name.clone(),
                detail: Some(format!("-16: {text}")),
            });
            return Ok(VmValue::Undefined);
        }
        Ok(Opening::Refused { text, .. })
        | Err(onec_client::SessionError::Step { message: text, .. }) => {
            return Err(CallError::Exc(ex.error(HostError::text(&text, &text))));
        }
        Err(
            e @ (onec_client::SessionError::Transport(_) | onec_client::SessionError::Native(_)),
        ) => {
            let t = format!("{name}: the form was asked and its answer is not known: {e}");
            return Err(CallError::Exc(stop(ex, &t, true)));
        }
        Err(e) => {
            let t = format!("{name}: the form was not opened: {e}");
            return Err(CallError::Exc(stop(ex, &t, false)));
        }
    };
    let k = instantiate(ex, &b, run, name.clone(), owner, key, mode, on_close)?;
    journal(ex, "opened", k, None);
    match how {
        Open::Get => Ok(vm(ex, k).map_or(VmValue::Undefined, |f| f.object.clone())),
        Open::Show => {
            show(ex, k)?;
            Ok(vm(ex, k).map_or(VmValue::Undefined, |f| f.object.clone()))
        }
        Open::Modal => modal(ex, k),
    }
}

fn show_value(ex: &mut Execution, args: &mut [Arg]) -> CallResult<VmValue> {
    const WHAT: &str = "Глобальный контекст";
    if !matches!(arg(ex, args, 0)?, VmValue::Undefined) {
        return Err(super::refused(
            ex,
            WHAT,
            "ПоказатьЗначение (описание оповещения о завершении)",
        )
        .into());
    }
    let v = arg(ex, args, 1)?;
    let Ok(onec_client::Value::Ref(r)) = super::values::from_vm(ex, &v) else {
        return Err(super::refused(ex, WHAT, "ПоказатьЗначение (значение не ссылка)").into());
    };
    super::flush_messages(ex);
    let b = bridge(ex)?;
    let opened = {
        let mut bb = b.borrow_mut();
        let bb = &mut *bb;
        bb.session.form_open_value(&bb.run, &r)
    };
    let run = match opened {
        Ok(Opening::Opened(run)) => *run,
        Ok(Opening::Refused { text, .. })
        | Err(onec_client::SessionError::Step { message: text, .. }) => {
            return Err(CallError::Exc(ex.error(HostError::text(&text, &text))));
        }
        Err(onec_client::SessionError::Form(onec_client::FormError::Refused(t))) => {
            return Err(super::refused(ex, WHAT, &format!("ПоказатьЗначение: {t}")).into());
        }
        Err(
            e @ (onec_client::SessionError::Transport(_) | onec_client::SessionError::Native(_)),
        ) => {
            let t =
                format!("ПоказатьЗначение: the form was asked and its answer is not known: {e}");
            return Err(CallError::Exc(stop(ex, &t, true)));
        }
        Err(e) => {
            let t = format!("ПоказатьЗначение: the form was not opened: {e}");
            return Err(CallError::Exc(stop(ex, &t, false)));
        }
    };
    let name = run.view().names.last().cloned().unwrap_or_default();
    let k = instantiate(
        ex,
        &b,
        run,
        name,
        VmValue::Undefined,
        VmValue::Undefined,
        VmValue::Undefined,
        VmValue::Undefined,
    )?;
    journal(ex, "opened", k, None);
    show(ex, k)?;
    Ok(VmValue::Undefined)
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the state of one form"
)]
fn instantiate(
    ex: &mut Execution,
    b: &Shared,
    run: onec_client::FormRun,
    name: String,
    owner: VmValue,
    key: VmValue,
    mode: VmValue,
    on_close: VmValue,
) -> CallResult<usize> {
    let module = run.module_name().unwrap_or("Форма").to_string();
    let text = match run.client_module() {
        Some(t) => Some(super::with_server_methods(t, &run.view().methods)),
        None if !run.has_client_module() => {
            Some(super::with_server_methods("", &run.view().methods))
        }
        None => None,
    };
    let (exports, app_vars) = host_data(ex).map_or_else(Default::default, |d| {
        (d.code.exports.clone(), d.code.app_vars.clone())
    });
    let names = super::names::ClientNames::new(&run, exports, app_vars);
    let k = {
        let mut bb = b.borrow_mut();
        bb.ui.forms.push(Opened {
            run,
            name,
            pending: Vec::new(),
            open: false,
            closed: false,
        });
        bb.ui.forms.len()
    };
    let Some(types) = host_data(ex).map(|d| d.types) else {
        return Err(HostError::text("Сеанс клиента закрыт", "The client session is closed").into());
    };
    let fid = b.borrow().frm(k).instance_id().to_string();
    let object = VmValue::Object(super::form::form_value(Rc::downgrade(b), types, k, fid));
    if let Some(d) = host_data(ex) {
        d.ui_forms.push(FormVm {
            object: object.clone(),
            owner,
            key,
            mode,
            on_close,
            close_on_choice: true,
            result: None,
        });
    }
    let ext_compiled = {
        let bb = b.borrow();
        let run = bb.frm(k);
        if run.ext_modules().is_empty() {
            Ok(Vec::new())
        } else {
            super::compile_ext_forms(run, &names)
        }
    };
    let compiled = match text {
        Some(t) => super::compile_form(&t, &module, &names)
            .map_err(|(t, _)| CallError::Exc(stop(ex, &format!("{module}: {t}"), false)))?,
        None => {
            let t = format!("{module}: the client module of the form was not read");
            return Err(CallError::Exc(stop(ex, &t, false)));
        }
    };
    let ext_compiled = ext_compiled
        .map_err(|(t, _)| CallError::Exc(stop(ex, &format!("{module}: {t}"), false)))?;
    let VmValue::Object(obj) = object else {
        return Err(HostError::text("Нет формы", "No form").into());
    };
    let inst = ex.instantiate(&compiled, ModuleContext::Form(obj.clone()))?;
    let body = inst.var_values();
    if let Some(d) = host_data(ex) {
        d.forms.push((k, inst));
        d.host_form_body.push((k, body));
    }
    super::instantiate_ext_forms(ex, k, &ext_compiled, obj)?;
    Ok(k)
}

fn show(ex: &mut Execution, k: usize) -> CallResult<()> {
    let b = bridge(ex)?;
    if is_open(&b.borrow(), k) {
        return Ok(());
    }
    if let Some(f) = b.borrow_mut().ui.forms.get_mut(k - 1) {
        f.open = true;
        f.closed = false;
    }
    let cancel = flag(false);
    let mut args = [Arg::Place(cancel.clone())];
    b.borrow_mut().frm_mut(k).view_mut().opening = true;
    let ran = run_event(ex, k, FormEvent::OnOpen, &mut args);
    b.borrow_mut().frm_mut(k).view_mut().opening = false;
    ran?;
    if flag_value(&cancel) {
        if let Some(f) = b.borrow_mut().ui.forms.get_mut(k - 1) {
            f.open = false;
        }
        journal(ex, "not shown", k, Some("Отказ in ПриОткрытии".to_string()));
    } else {
        let mut bb = b.borrow_mut();
        for t in &mut bb.frm_mut(k).current_mut().tables {
            if let Some(ids) = &t.filtered_rows {
                let valid = t
                    .row
                    .as_ref()
                    .and_then(|r| match r {
                        onec_client::Value::Number(n) => n.to_string().parse::<i64>().ok(),
                        _ => None,
                    })
                    .is_some_and(|id| ids.contains(&id));
                if !valid {
                    t.row = None;
                    t.selected.clear();
                }
            }
        }
    }
    Ok(())
}

fn modal(ex: &mut Execution, k: usize) -> CallResult<VmValue> {
    show(ex, k)?;
    run_in_form(ex, Some(k))?;
    let b = bridge(ex)?;
    let open = is_open(&b.borrow(), k);
    if open {
        let name = shown_name(&b.borrow(), k);
        let t = format!(
            "the modal form {name} needs to be closed: --in-form {k} --close [value] or --choose <value>"
        );
        return Err(CallError::Exc(needs_answer(ex, &t)));
    }
    Ok(vm(ex, k)
        .and_then(|f| f.result.clone())
        .unwrap_or(VmValue::Undefined))
}

pub(super) fn close(ex: &mut Execution, k: usize, value: VmValue) -> CallResult<bool> {
    close_as(ex, k, value, false)
}

pub(super) fn close_by_user(ex: &mut Execution, _all: bool) -> CallResult<bool> {
    close_as(ex, 0, VmValue::Undefined, true)
}

pub(super) fn standard_parameters(mode: Option<&'static str>) -> onec_client::Structure {
    let mut out = onec_client::Structure::new();
    if let Some(mode) = mode
        && let Some(ty) = onec_client::write_enum("DocumentWriteMode", mode)
    {
        let _ = out.insert(WRITE_MODE, Value::SysEnum(ty, mode.to_owned()));
    }
    out
}

pub(super) fn before_write(ex: &mut Execution) -> CallResult<bool> {
    let given = host_data(ex).and_then(|d| d.write_params.take());
    let posting = given.as_ref().and_then(|g| g.posting);
    let given = given.map(|g| g.given);
    let ty = super::host::ClientHost::server_type(ex);
    let params = super::values::to_vm(ex, &Value::Structure(given.unwrap_or_default()), ty);
    let cancel = flag(false);
    let mut args = [Arg::Place(cancel.clone()), Arg::Val(params.clone())];
    run_event(ex, 0, FormEvent::BeforeWrite, &mut args)?;
    if flag_value(&cancel) {
        journal(
            ex,
            "not written",
            0,
            Some("Отказ in ПередЗаписью".to_string()),
        );
        return Ok(true);
    }
    if posting.is_some() {
        mode_of(&params)?;
    }
    let given = sent_parameters(ex, &params)?;
    if let Some(d) = host_data(ex) {
        d.write_params = Some(super::WriteParams { given, posting });
    }
    Ok(false)
}

pub(super) fn after_write(ex: &mut Execution) -> CallResult<()> {
    let b = bridge(ex)?;
    let back = {
        let b = b.borrow();
        let last = b.run.view().calls.iter().rev();
        last.into_iter()
            .find(|c| c.method == "controller::write")
            .and_then(|c| {
                let given = c.params.first().cloned().map(onec_client::Cell::Value);
                c.returned.first().cloned().flatten().or(given)
            })
    };
    let params = match back {
        Some(c) => {
            let ty = super::host::ClientHost::server_type(ex);
            super::host::answered(ex, &b, 0, &c, ty)
        }
        None => bsl_stdlib::new_structure(Vec::new()),
    };
    let mut args = [Arg::Val(params)];
    run_event(ex, 0, FormEvent::AfterWrite, &mut args)?;
    Ok(())
}

fn close_as(ex: &mut Execution, k: usize, value: VmValue, user: bool) -> CallResult<bool> {
    let b = bridge(ex)?;
    if !is_open(&b.borrow(), k) {
        return Ok(false);
    }
    let cancel = flag(false);
    let standard = flag(true);
    let mut args = [
        Arg::Place(cancel.clone()),
        Arg::Val(VmValue::Bool(false)),
        Arg::Place(Place::temp(VmValue::from(""))),
        Arg::Place(standard.clone()),
    ];
    run_event(ex, k, FormEvent::BeforeClose, &mut args)?;
    if flag_value(&cancel) {
        journal(
            ex,
            "not closed",
            k,
            Some("Отказ in ПередЗакрытием".to_string()),
        );
        return Ok(false);
    }
    let modified = b.borrow().run_at(k).is_some_and(|r| r.view().modified);
    if user && modified && flag_value(&standard) && !save_on_close(ex, k)? {
        return Ok(false);
    }
    let main_result = (k == 0).then(|| super::CloseResult::of(ex, &value));
    {
        let mut bb = b.borrow_mut();
        if k == 0 {
            bb.main_closed = true;
            bb.main_result = main_result.unwrap_or_default();
        } else if let Some(f) = bb.ui.forms.get_mut(k - 1) {
            f.open = false;
            f.closed = true;
        }
    }
    let detail = match &value {
        VmValue::Undefined => None,
        v => Some(ex.present(v)?.to_string_lossy()),
    };
    journal(ex, "closed", k, detail);
    let mut args = [Arg::Val(VmValue::Bool(false))];
    run_event(ex, k, FormEvent::OnClose, &mut args)?;
    let on_close = vm(ex, k).map(|f| {
        f.result = Some(value.clone());
        f.on_close.clone()
    });
    if let Some(n) = on_close {
        super::queue::notify_now(ex, &n, value)?;
    }
    Ok(true)
}

fn save_on_close(ex: &mut Execution, k: usize) -> CallResult<bool> {
    match super::dialogs::save_changes(ex)? {
        super::dialogs::SaveAnswer::No => return Ok(true),
        super::dialogs::SaveAnswer::Cancel => {
            journal(ex, "not closed", k, Some("Отмена".to_string()));
            return Ok(false);
        }
        super::dialogs::SaveAnswer::Yes => {}
    }
    let written = write_form(ex, k, VmValue::Undefined, true)?;
    if !written {
        journal(ex, "not closed", k, Some("not written".to_string()));
    }
    Ok(written)
}

pub(super) fn context_form(
    ex: &mut Execution,
    b: &Shared,
    run: onec_client::FormRun,
) -> CallResult<VmValue> {
    let name = run.view().names.last().cloned().unwrap_or_default();
    let k = instantiate(
        ex,
        b,
        run,
        name,
        VmValue::Undefined,
        VmValue::Undefined,
        VmValue::Undefined,
        VmValue::Undefined,
    )?;
    {
        let mut bb = b.borrow_mut();
        if let Some(f) = bb.ui.forms.get_mut(k - 1) {
            f.open = false;
            f.closed = true;
        }
        bb.context_forms.push(k);
    }
    Ok(vm(ex, k).map_or(VmValue::Undefined, |f| f.object.clone()))
}

fn choose(ex: &mut Execution, k: usize, value: VmValue) -> CallResult<()> {
    let shown = ex.present(&value)?.to_string_lossy();
    journal(ex, "chosen", k, Some(shown));
    if k == 0 {
        mark_choice(ex, &value)?;
    }
    let (owner, closing, me) = match vm(ex, k) {
        Some(f) => (f.owner.clone(), f.close_on_choice, f.object.clone()),
        None => (VmValue::Undefined, true, VmValue::Undefined),
    };
    if closing {
        close(ex, k, value.clone())?;
    }
    let owner_form = owner.as_object().and_then(|o| {
        o.as_any()
            .downcast_ref::<super::form::FormObject>()
            .map(|f| f.index())
    });
    if let Some(o) = owner_form {
        let mut args = [Arg::Val(value), Arg::Val(me)];
        run_event(ex, o, FormEvent::ChoiceProcessing, &mut args)?;
    }
    Ok(())
}

fn mark_choice(ex: &mut Execution, value: &VmValue) -> CallResult<()> {
    let v = super::values::from_vm(ex, value).map_err(|e| {
        CallError::Exc(stop(
            ex,
            &format!("ОповеститьОВыборе: the value chosen: {e}"),
            false,
        ))
    })?;
    let b = bridge(ex)?;
    b.borrow_mut().chosen = Some(v);
    Ok(())
}

fn notify_forms(ex: &mut Execution, args: &mut [Arg]) -> CallResult<VmValue> {
    let event = arg(ex, args, 0)?;
    let param = arg(ex, args, 1)?;
    let source = arg(ex, args, 2)?;
    let shown = ex.present(&event)?.to_string_lossy();
    journal(ex, "notified", 0, Some(shown));
    let count = bridge(ex)?.borrow().ui.forms.len();
    for k in (0..=count).rev() {
        if !is_open(&bridge(ex)?.borrow(), k) {
            continue;
        }
        let mut a = [
            Arg::Val(event.clone()),
            Arg::Val(param.clone()),
            Arg::Val(source.clone()),
        ];
        run_event(ex, k, FormEvent::NotificationProcessing, &mut a)?;
    }
    super::queue::run_global_notify(ex, [event, param, source])?;
    Ok(VmValue::Undefined)
}

pub(super) fn get(ex: &mut Execution, k: usize, m: MemberId) -> CallResult<VmValue> {
    let name = name_of(m);
    if k == 0 && name == "ВладелецФормы" {
        let exports = bridge(ex)?.borrow().owner_form.clone();
        if let (Some(exports), Some((b, types))) =
            (exports, host_data(ex).map(|d| (d.bridge.clone(), d.types)))
        {
            return Ok(super::owner::value(Rc::downgrade(&b), types, exports));
        }
    }
    if k == 0 && name == "ВладелецФормы" && bridge(ex)?.borrow().owner_lost {
        let t = "ВладелецФормы: the owner of a form the client code of a command opened is not kept after that \
                 command (not observed on 1C)";
        return Err(CallError::Exc(stop(ex, t, false)));
    }
    if name == "КлючУникальности" && k == 0 {
        let fid = bridge(ex)?.borrow().run.instance_id().to_string();
        return Ok(host_data(ex)
            .and_then(|d| d.form_unique_keys.get(&fid).cloned())
            .unwrap_or(VmValue::Undefined));
    }
    if matches!(
        name,
        "ВариантМодифицирован" | "ПользовательскиеНастройкиМодифицированы"
    ) {
        let id = if name == "ВариантМодифицирован" {
            ADD_PROP_VARIANT_MODIFIED
        } else {
            ADD_PROP_USER_SETTINGS_MODIFIED
        };
        let (fid, val) = {
            let b = bridge(ex)?;
            let bb = b.borrow();
            let Some(run) = bb.run_at(k) else {
                return Ok(VmValue::Bool(false));
            };
            (
                run.instance_id().to_string(),
                run.main_add_prop(id).cloned().unwrap_or(Value::Bool(false)),
            )
        };
        if let Some(v) =
            host_data(ex).and_then(|d| d.form_add_props_override.get(&(fid, id)).cloned())
        {
            return Ok(v);
        }
        let ty = host_data(ex).map_or(bsl_vm::TypeId::UNDEFINED, |d| d.types.server);
        return Ok(super::values::to_vm(ex, &val, ty));
    }
    let f = vm(ex, k);
    Ok(match (name, f) {
        ("ВладелецФормы", Some(f)) => f.owner.clone(),
        ("КлючУникальности", Some(f)) => f.key.clone(),
        ("РежимОткрытияОкна", Some(f)) => f.mode.clone(),
        ("ОписаниеОповещенияОЗакрытии", Some(f)) => f.on_close.clone(),
        ("ЗакрыватьПриВыборе", Some(f)) => VmValue::Bool(f.close_on_choice),
        ("ЗакрыватьПриВыборе", None) => VmValue::Bool(true),
        ("Заголовок", _) => {
            let b = bridge(ex)?;
            let bb = b.borrow();
            let title = bb
                .run_at(k)
                .and_then(|r| r.view().title.clone())
                .unwrap_or_default();
            VmValue::from(title.as_str())
        }
        ("Модифицированность", _) => {
            let b = bridge(ex)?;
            let bb = b.borrow();
            VmValue::Bool(bb.run_at(k).is_some_and(|r| r.view().modified))
        }
        ("СохраняемыеВНастройкахДанныеМодифицированы", _) =>
        {
            let b = bridge(ex)?;
            let bb = b.borrow();
            VmValue::Bool(
                bb.run_at(k)
                    .is_some_and(|r| r.view().settings_data_modified),
            )
        }
        ("Окно", _) => {
            let b = bridge(ex)?;
            let bb = b.borrow();
            let Some(run) = bb.run_at(k) else {
                return Ok(VmValue::Undefined);
            };
            if run.view().opening {
                return Ok(VmValue::Undefined);
            }
            let name = run.view().names.last().cloned().unwrap_or_default();
            let fid = run.instance_id().to_string();
            drop(bb);
            let ty = host_data(ex).map_or(bsl_vm::TypeId::UNDEFINED, |d| d.types.window);
            VmValue::Object(Rc::new(FormWindow::of_form(name, ty, fid)))
        }
        ("КлючТекущегоВарианта", _) => {
            let key = {
                let b = bridge(ex)?;
                let bb = b.borrow();
                bb.run_at(k).and_then(|r| r.view().variant_key.clone())
            };
            match key {
                Some(key) => VmValue::from(key.as_str()),
                None => {
                    return Err(CallError::Exc(stop(
                        ex,
                        "КлючТекущегоВарианта: the server did not give the key of the current variant of this form (not implemented)",
                        false,
                    )));
                }
            }
        }
        ("ИмяФормы", _) => {
            let b = bridge(ex)?;
            let bb = b.borrow();
            let name = bb
                .run_at(k)
                .and_then(|r| r.view().names.last().cloned())
                .unwrap_or_default();
            VmValue::from(name.as_str())
        }
        ("УникальныйИдентификатор", _) => {
            let b = bridge(ex)?;
            let bb = b.borrow();
            let id = bb
                .run_at(k)
                .map(|r| r.instance_id().to_string())
                .unwrap_or_default();
            let units: Vec<u16> = id.encode_utf16().collect();
            match bsl_stdlib::values::parse_uuid(&units) {
                Some(u) => bsl_stdlib::values::new_uuid(u),
                None => VmValue::Undefined,
            }
        }
        ("Параметры", _) => {
            let given = {
                let b = bridge(ex)?;
                let bb = b.borrow();
                bb.run_at(k)
                    .map(|r| r.opened_form().parameters())
                    .unwrap_or_default()
            };
            let mut p = onec_client::Structure::new();
            if given.is_empty() {
                let _ = p.insert("КлючНазначенияИспользования", Value::String(String::new()));
            }
            for (name, v) in given {
                if let Some(v) = v {
                    let _ = p.insert(&name, v);
                }
            }
            let ty = host_data(ex).map_or(bsl_vm::TypeId::UNDEFINED, |d| d.types.server);
            super::values::to_vm(ex, &Value::Structure(p), ty)
        }
        _ => VmValue::Undefined,
    })
}

pub(super) fn set(ex: &mut Execution, k: usize, m: MemberId, v: VmValue) -> CallResult<()> {
    let name = name_of(m);
    if name == "Заголовок" {
        let t = ex.present(&v)?.to_string_lossy();
        let b = bridge(ex)?;
        let mut bb = b.borrow_mut();
        let view = bb.frm_mut(k).view_mut();
        view.title = Some(t);
        view.title_by_code = true;
        return Ok(());
    }
    if name == "Модифицированность" {
        let modified = match v {
            VmValue::Bool(b) => b,
            _ => {
                return Err(super::refused(
                    ex,
                    "ФормаКлиентскогоПриложения",
                    "Модифицированность (не Булево)",
                )
                .into());
            }
        };
        let b = bridge(ex)?;
        b.borrow_mut().frm_mut(k).view_mut().modified = modified;
        return Ok(());
    }
    if name == "СохраняемыеВНастройкахДанныеМодифицированы"
    {
        let modified = match v {
            VmValue::Bool(b) => b,
            _ => {
                return Err(super::refused(
                    ex,
                    "ФормаКлиентскогоПриложения",
                    "СохраняемыеВНастройкахДанныеМодифицированы (не Булево)",
                )
                .into());
            }
        };
        let b = bridge(ex)?;
        b.borrow_mut().frm_mut(k).view_mut().settings_data_modified = modified;
        return Ok(());
    }
    if name == "КлючУникальности" {
        if k == 0 {
            let fid = bridge(ex)?.borrow().run.instance_id().to_string();
            if let Some(d) = host_data(ex) {
                d.form_unique_keys.insert(fid, v);
            }
        } else if let Some(f) = vm(ex, k) {
            f.key = v;
        }
        return Ok(());
    }
    if matches!(
        name,
        "ВариантМодифицирован" | "ПользовательскиеНастройкиМодифицированы"
    ) {
        let id = if name == "ВариантМодифицирован" {
            ADD_PROP_VARIANT_MODIFIED
        } else {
            ADD_PROP_USER_SETTINGS_MODIFIED
        };
        let fid = bridge(ex)?
            .borrow()
            .run_at(k)
            .map(|r| r.instance_id().to_string())
            .unwrap_or_default();
        match super::values::from_vm(ex, &v) {
            Ok(val) => {
                if let Some(d) = host_data(ex) {
                    d.form_add_props_override.remove(&(fid, id));
                }
                let b = bridge(ex)?;
                b.borrow_mut().frm_mut(k).set_main_add_prop(id, val);
            }
            Err(_) => {
                if let Some(d) = host_data(ex) {
                    d.form_add_props_override.insert((fid, id), v);
                }
                let b = bridge(ex)?;
                b.borrow_mut()
                    .frm_mut(k)
                    .set_main_add_prop(id, Value::Undefined);
            }
        }
        return Ok(());
    }
    if k == 0 {
        return Ok(());
    }
    if let Some(f) = vm(ex, k) {
        match name {
            "ОписаниеОповещенияОЗакрытии" => f.on_close = v,
            "ЗакрыватьПриВыборе" => {
                f.close_on_choice = matches!(v, VmValue::Bool(true))
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn call(
    ex: &mut Execution,
    k: usize,
    m: MemberId,
    args: &mut [Arg],
) -> CallResult<VmValue> {
    match name_of(m) {
        "Закрыть" => {
            let v = arg(ex, args, 0)?;
            close(ex, k, v)?;
            Ok(VmValue::Undefined)
        }
        "ОповеститьОВыборе" => {
            let v = arg(ex, args, 0)?;
            choose(ex, k, v)?;
            Ok(VmValue::Undefined)
        }
        "Открыть" if k > 0 => {
            show(ex, k)?;
            Ok(VmValue::Undefined)
        }
        "ОткрытьМодально" if k > 0 => modal(ex, k),
        "Открыта" => Ok(VmValue::Bool(is_open(&bridge(ex)?.borrow(), k))),
        "ВводДоступен" => Ok(VmValue::Bool(false)),
        "Активизировать" => {
            activate(ex, k)?;
            Ok(VmValue::Undefined)
        }
        "УстановитьПараметрыФункциональныхОпцийФормы" => {
            set_fo_params(ex, k, args)?;
            Ok(VmValue::Undefined)
        }
        "Записать" => write(ex, k, args),
        "ВыбратьИзМенюАсинх" => Err(stop(
            ex,
            "ВыбратьИзМенюАсинх: the menu of a form is not implemented on this client",
            false,
        )
        .into()),
        "Прочитать" => Err(stop(
            ex,
            "Прочитать: the reread of the object of a form is not implemented on this client",
            false,
        )
        .into()),
        "ОбновитьОтображениеДанных" => Ok(VmValue::Undefined),
        "ОтобразитьИзменениеДанных" => show_data_change(ex, args),
        "ПроверитьЗаполнение" => fill_check(ex, k),
        "ПолучитьРежимОтображенияРезультата" => {
            result_view_mode(ex, k)
        }
        other => {
            let t = format!(
                "{other}: this method of the form of the run is not implemented on this client"
            );
            Err(stop(ex, &t, false).into())
        }
    }
}

fn result_view_mode(ex: &mut Execution, k: usize) -> CallResult<VmValue> {
    let name = {
        let b = bridge(ex)?;
        let bb = b.borrow();
        bb.run_at(k)
            .and_then(|r| r.result_view_mode().map(str::to_string))
    };
    let value = name.and_then(|n| {
        platform_catalog::catalog()
            .find_type("ReportResultViewMode")
            .and_then(|t| bsl_stdlib::enums::enum_value(t, &n))
    });
    match value {
        Some(v) => Ok(v),
        None => Err(stop(
            ex,
            "ПолучитьРежимОтображенияРезультата: the server did not give the result view mode of this form (not implemented)",
            false,
        )
        .into()),
    }
}

pub(super) fn document_mode(run: &onec_client::FormRun) -> Option<&'static str> {
    if run.opened_form().class.as_deref() != Some("docObject") {
        return None;
    }
    let main = run.attributes().iter().find(|a| a.main)?;
    let main = main.attribute.field.display_name();
    let flag = |name: &str| {
        matches!(
            run.value_of(&format!("{main}.{name}")),
            Some(Value::Bool(true))
        )
    };
    Some(onec_client::write::default_document_mode(
        flag("Проведен"),
        flag("ПометкаУдаления"),
    ))
}

pub(super) const WRITE_MODE: &str = "РежимЗаписи";

fn write_parameters(
    ex: &mut Execution,
    given: VmValue,
    document: Option<&'static str>,
) -> CallResult<VmValue> {
    let p = match given {
        VmValue::Undefined => bsl_stdlib::new_structure(Vec::new()),
        v if bsl_stdlib::structure_fields(&v).is_some() && !bsl_stdlib::is_fixed_structure(&v) => v,
        _ => return Err(bsl_stdlib::bind::type_mismatch(1).into()),
    };
    if let Some(mode) = document
        && bsl_stdlib::structure_get(&p, WRITE_MODE).is_none()
        && let Some(mode) = bsl_stdlib::api::system_enum_value("DocumentWriteMode", mode)
    {
        let mut args = [Arg::Val(VmValue::from(WRITE_MODE)), Arg::Val(mode)];
        ex.call_method(&p, "Вставить", &mut args, false)?;
    }
    Ok(p)
}

fn mode_of(p: &VmValue) -> CallResult<&'static str> {
    match bsl_stdlib::structure_get(p, WRITE_MODE)
        .as_ref()
        .and_then(bsl_stdlib::api::system_enum_names)
    {
        Some(("DocumentWriteMode", mode)) => Ok(mode),
        _ => Err(HostError::text(
            "Неправильное значение параметра функции. Функция: \"write\"",
            "Invalid function parameter value. Function: \"write\"",
        )
        .into()),
    }
}

fn sent_parameters(ex: &mut Execution, p: &VmValue) -> CallResult<onec_client::Structure> {
    let mut out = onec_client::Structure::new();
    for (key, v) in bsl_stdlib::structure_fields(p).unwrap_or_default() {
        let value = match bsl_stdlib::api::system_enum_names(&v)
            .and_then(|(ty, name)| Some((onec_client::write_enum(ty, name)?, name)))
        {
            Some((ty, name)) => Ok(Value::SysEnum(ty, name.to_owned())),
            None => super::values::from_vm(ex, &v),
        };
        let put = value.and_then(|v| out.insert(&key, v).map_err(|e| e.to_string()));
        if let Err(e) = put {
            return Err(stop(
                ex,
                &format!("Записать(ПараметрыЗаписи): the key {key}: {e}"),
                false,
            )
            .into());
        }
    }
    Ok(out)
}

fn write(ex: &mut Execution, k: usize, args: &mut [Arg]) -> CallResult<VmValue> {
    let given = arg(ex, args, 0)?;
    write_form(ex, k, given, false).map(VmValue::Bool)
}

fn write_form(ex: &mut Execution, k: usize, given: VmValue, close: bool) -> CallResult<bool> {
    let b = bridge(ex)?;
    if k > 0
        && (handler(ex, k, FormEvent::BeforeWrite).is_some()
            || handler(ex, k, FormEvent::AfterWrite).is_some())
    {
        instantiate_host_form(ex, k)?;
    }
    let document = b
        .borrow_mut()
        .form_parts(k)
        .and_then(|(_, run, _)| document_mode(run));
    let params = write_parameters(ex, given, document)?;
    let posting = document.map(|_| matches!(mode_of(&params), Ok("Posting")));
    let cancel = flag(false);
    let mut before = [Arg::Place(cancel.clone()), Arg::Val(params.clone())];
    run_event(ex, k, FormEvent::BeforeWrite, &mut before)?;
    if flag_value(&cancel) {
        let why = "Отказ in ПередЗаписью".to_string();
        journal(ex, "not written", k, Some(why));
        return Ok(false);
    }
    if document.is_some() {
        mode_of(&params)?;
    }
    let sent = sent_parameters(ex, &params)?;
    let lists = super::listvalue::param_changes(ex, &b, k)?;
    super::form::collection_changes(ex);
    super::form::period_changes(ex);
    super::items::sync_table_periods(ex, &b);
    super::listvalue::sync_list_filters(ex, &b);
    let planners = super::planner::changes(ex, &b, k)?;
    super::collections::keep_rows(&b);
    let mut back = None;
    let outcome = {
        let mut bb = b.borrow_mut();
        let bb = &mut *bb;
        let mut event = None;
        let r = match bb.form_parts(k) {
            Some((session, run, pending)) => {
                let mut change = super::pending_change(pending, onec_client::MethodPlace::Server);
                change.set.extend(planners);
                change.set.extend(lists);
                let r = super::checks_unsent(pending).and_then(|()| {
                    session.form_write_params_call(run, &change, &sent, posting, close)
                });
                if r.is_ok() {
                    pending.clear();
                }
                r.map(|at| {
                    event = Some(at);
                    let call = run.view().calls.get(at);
                    back = call.and_then(|c| c.returned.first().cloned().flatten());
                    let outcome = call
                        .map(|c| c.outcome.clone())
                        .unwrap_or(CallOutcome::Unknown("the call was not kept".to_string()));
                    if super::write_refused(&outcome) {
                        if close && let Some(id) = super::checked_field(run, at) {
                            run.current_mut().item = Some(id);
                        }
                    } else if close && matches!(outcome, CallOutcome::Done { .. }) {
                        run.view_mut().modified = false;
                    }
                    outcome
                })
            }
            None => Err(onec_client::SessionError::Protocol(
                "the form is gone".into(),
            )),
        };
        if let Some(at) = event {
            bb.events.push(match k {
                0 => ClientEvent::Call(at),
                k => ClientEvent::FormCall { form: k, call: at },
            });
        }
        r
    };
    match outcome {
        Ok(CallOutcome::Done { ret, .. }) => {
            let written = matches!(ret, Some(onec_client::Cell::Value(Value::Bool(true))));
            if written {
                let ty = super::host::ClientHost::server_type(ex);
                let after = match back {
                    Some(c) => super::host::answered(ex, &b, k, &c, ty),
                    None => super::values::to_vm(ex, &Value::Structure(sent), ty),
                };
                run_event(ex, k, FormEvent::AfterWrite, &mut [Arg::Val(after)])?;
            }
            Ok(written)
        }
        Ok(CallOutcome::Failed { text, .. }) => Err(failed_on_server(ex, &text).into()),
        Ok(CallOutcome::Unknown(t)) => Err(stop(ex, &t, true).into()),
        Err(e) => Err(stop(ex, &format!("Записать: {e}"), false).into()),
    }
}

const SET_FO_PARAMS: &str = "form::setFuncOptionsParams";

pub(super) fn fo_params(set: &[(String, Value)]) -> Vec<Value> {
    let count = |n: usize| Value::Number(onec_client::Decimal::from_i64(n as i64));
    let mut out = vec![count(set.len())];
    for (name, value) in set {
        out.push(Value::String(name.clone()));
        out.push(value.clone());
    }
    out.push(count(0));
    out
}

fn set_fo_params(ex: &mut Execution, k: usize, args: &mut [Arg]) -> CallResult<()> {
    let method = "УстановитьПараметрыФункциональныхОпцийФормы";
    let reset = match args.get(1) {
        Some(_) => arg(ex, args, 1)?,
        None => VmValue::Undefined,
    };
    if !matches!(&reset, VmValue::Undefined)
        && !matches!(&reset, VmValue::String(s) if s.is_empty())
    {
        return Err(super::refused(ex, method, "параметры для сброса").into());
    }
    let given = arg(ex, args, 0)?;
    let set = match super::values::from_vm(ex, &given) {
        Ok(Value::Structure(s)) => s.props().to_vec(),
        Ok(Value::Undefined) => Vec::new(),
        Ok(_) => {
            return Err(HostError::text("Неверный тип параметра", "Invalid parameter type").into());
        }
        Err(e) => return Err(super::refused(ex, method, &e).into()),
    };
    let params = fo_params(&set);
    let server = onec_client::ServerMethod {
        name: SET_FO_PARAMS.to_string(),
        function: false,
        params: u32::try_from(params.len()).unwrap_or(u32::MAX),
        required: 0,
        place: onec_client::MethodPlace::Server,
        export: false,
    };
    let b = bridge(ex)?;
    super::collections::keep_rows(&b);
    let outcome = {
        let mut bb = b.borrow_mut();
        let bb = &mut *bb;
        let command = Some(bb.command.clone());
        let mut event = None;
        let r = match bb.form_parts(k) {
            Some((session, run, pending)) => {
                let change = super::pending_change(pending, server.place);
                let r = session.form_method_call(run, &change, &server, &params, command, true);
                if r.is_ok() {
                    pending.clear();
                }
                r.map(|at| {
                    event = Some(at);
                    run.view()
                        .calls
                        .get(at)
                        .map(|c| c.outcome.clone())
                        .unwrap_or(CallOutcome::Unknown("the call was not kept".to_string()))
                })
            }
            None => Err(onec_client::SessionError::Protocol(
                "the form is gone".into(),
            )),
        };
        if let Some(at) = event {
            bb.events.push(match k {
                0 => ClientEvent::Call(at),
                k => ClientEvent::FormCall { form: k, call: at },
            });
        }
        r
    };
    match outcome {
        Ok(CallOutcome::Done { .. }) => Ok(()),
        Ok(CallOutcome::Failed { text, .. }) => Err(failed_on_server(ex, &text).into()),
        Ok(CallOutcome::Unknown(t)) => Err(stop(ex, &t, true).into()),
        Err(e) => Err(stop(ex, &format!("{method}: {e}"), false).into()),
    }
}

const FILL_CHECK: &str = "form::fillCheck";

fn fill_check(ex: &mut Execution, k: usize) -> CallResult<VmValue> {
    let server = onec_client::ServerMethod {
        name: FILL_CHECK.to_string(),
        function: true,
        params: 0,
        required: 0,
        place: onec_client::MethodPlace::Server,
        export: false,
    };
    let b = bridge(ex)?;
    super::collections::keep_rows(&b);
    let outcome = {
        let mut bb = b.borrow_mut();
        let bb = &mut *bb;
        let command = Some(bb.command.clone());
        let mut event = None;
        let r = match bb.form_parts(k) {
            Some((session, run, pending)) => {
                let change = super::pending_change(pending, server.place);
                let r = session.form_method_call(run, &change, &server, &[], command, true);
                if r.is_ok() {
                    pending.clear();
                }
                r.map(|at| {
                    event = Some(at);
                    run.view()
                        .calls
                        .get(at)
                        .map(|c| c.outcome.clone())
                        .unwrap_or(CallOutcome::Unknown("the call was not kept".to_string()))
                })
            }
            None => Err(onec_client::SessionError::Protocol(
                "the form is gone".into(),
            )),
        };
        if let Some(at) = event {
            bb.events.push(match k {
                0 => ClientEvent::Call(at),
                k => ClientEvent::FormCall { form: k, call: at },
            });
        }
        r
    };
    match outcome {
        Ok(CallOutcome::Done {
            ret: Some(onec_client::Cell::Value(Value::Bool(b))),
            ..
        }) => Ok(VmValue::Bool(b)),
        Ok(CallOutcome::Done { ret, .. }) => Err(stop(
            ex,
            &format!("ПроверитьЗаполнение: the answer {ret:?} is not a boolean"),
            true,
        )
        .into()),
        Ok(CallOutcome::Failed { text, .. }) => Err(failed_on_server(ex, &text).into()),
        Ok(CallOutcome::Unknown(t)) => Err(stop(ex, &t, true).into()),
        Err(e) => Err(stop(ex, &format!("ПроверитьЗаполнение: {e}"), false).into()),
    }
}

pub(super) fn run_in_form(ex: &mut Execution, only: Option<usize>) -> CallResult<()> {
    loop {
        let b = bridge(ex)?;
        let next = {
            let bb = b.borrow();
            let at = match only {
                None => (!bb.ui.in_form.is_empty()).then_some(0),
                Some(k) => bb
                    .ui
                    .in_form
                    .iter()
                    .position(|s| bb.ui.find(&s.form) == Some(k)),
            };
            let Some((at, step)) = at.and_then(|i| bb.ui.in_form.get(i).map(|s| (i, s))) else {
                return Ok(());
            };
            let form = step.form.clone();
            (at, bb.ui.find(&form), form)
        };
        let (at, k, wanted) = next;
        let step = b.borrow_mut().ui.in_form.remove(at);
        let Some(k) = k else {
            let t = format!("--in-form {wanted}: no open form of this name or number");
            return Err(CallError::Exc(stop(ex, &t, false)));
        };
        let closes = !matches!(step.action, InFormAction::Command(_));
        in_form_step(ex, k, step)?;
        if only.is_some() && closes {
            return Ok(());
        }
    }
}

fn in_form_step(ex: &mut Execution, k: usize, step: super::ui::InFormStep) -> CallResult<()> {
    let b = bridge(ex)?;
    let ty = host_data(ex).map_or(bsl_vm::TypeId::UNDEFINED, |d| d.types.server);
    let typed: Result<Vec<(String, Value)>, String> = {
        let bb = b.borrow();
        match bb.ui.forms.get(k - 1) {
            Some(f) => {
                if !step.change.tables.is_empty() {
                    Err("rows of tables are not changed in a form the code opened (not implemented)".to_string())
                } else {
                    step.change
                        .set
                        .iter()
                        .map(|a| f.run.typed(a).map_err(|e| e.to_string()))
                        .collect()
                }
            }
            None => Ok(Vec::new()),
        }
    };
    let typed = match typed {
        Ok(t) => t,
        Err(e) => {
            return Err(CallError::Exc(stop(
                ex,
                &format!("--in-form {}: {e}", step.form),
                false,
            )));
        }
    };
    if let Some(f) = b.borrow_mut().ui.forms.get_mut(k - 1) {
        for (p, v) in typed {
            f.pending.retain(|(q, _)| fold_name(q) != fold_name(&p));
            f.pending.push((p, v));
        }
    }
    match step.action {
        InFormAction::Close(v) => {
            let v = v.map_or(VmValue::Undefined, |v| super::values::to_vm(ex, &v, ty));
            close(ex, k, v)?;
        }
        InFormAction::Choose(v) => choose(ex, k, super::values::to_vm(ex, &v, ty))?,
        InFormAction::Command(c) => command(ex, k, &c)?,
    }
    Ok(())
}

fn command(ex: &mut Execution, k: usize, c: &str) -> CallResult<()> {
    let b = bridge(ex)?;
    let outer = std::mem::replace(&mut b.borrow_mut().command, c.to_string());
    let r = run_command(ex, &b, k, c);
    b.borrow_mut().command = outer;
    r
}

fn run_command(ex: &mut Execution, b: &Shared, k: usize, c: &str) -> CallResult<()> {
    let plan = b
        .borrow()
        .ui
        .forms
        .get(k - 1)
        .map(|f| f.run.plan(&FormAction::Command(c.to_string()), true));
    match plan {
        Some(Ok(Plan::Client { handler, .. })) => {
            let inst = host_data(ex).and_then(|d| {
                d.forms
                    .iter()
                    .find(|(i, _)| *i == k)
                    .map(|(_, x)| x.clone())
            });
            let Some(inst) = inst else { return Ok(()) };
            let ty = host_data(ex).map_or(bsl_vm::TypeId::UNDEFINED, |d| d.types.server);
            let params = inst
                .module()
                .method(&handler)
                .map_or(0, |(_, m)| m.params.len());
            let mut args: Vec<Arg> = (0..params.min(1))
                .map(|_| Arg::Val(super::values::server_value(ty, None, "КомандаФормы")))
                .collect();
            ex.call(&inst, &handler, &mut args)?;
            Ok(())
        }
        Some(Ok(Plan::Server {
            method,
            params,
            command,
        })) => {
            super::flush_messages(ex);
            let planners = match method.place {
                onec_client::MethodPlace::Server => super::planner::changes(ex, b, k)?,
                onec_client::MethodPlace::ServerWithoutContext => Vec::new(),
            };
            let lists = match method.place {
                onec_client::MethodPlace::Server => super::listvalue::param_changes(ex, b, k)?,
                onec_client::MethodPlace::ServerWithoutContext => Vec::new(),
            };
            if method.place == onec_client::MethodPlace::Server {
                super::collections::keep_rows(b);
            }
            let at = {
                let mut bb = b.borrow_mut();
                let bb = &mut *bb;
                let Some(f) = bb.ui.forms.get_mut(k - 1) else {
                    return Ok(());
                };
                let mut change = super::pending_change(&f.pending, method.place);
                change.set.extend(planners);
                change.set.extend(lists);
                let r = bb
                    .session
                    .form_method_call(&mut f.run, &change, &method, &params, command, true);
                if r.is_ok() && method.place == onec_client::MethodPlace::Server {
                    f.pending.clear();
                }
                r.map(|at| (at, f.run.view().calls.get(at).map(|c| c.outcome.clone())))
            };
            match at {
                Ok((at, outcome)) => {
                    b.borrow_mut()
                        .events
                        .push(ClientEvent::FormCall { form: k, call: at });
                    match outcome {
                        Some(CallOutcome::Failed { text, .. }) => {
                            Err(CallError::Exc(failed_on_server(ex, &text)))
                        }
                        Some(CallOutcome::Unknown(t)) => Err(CallError::Exc(stop(ex, &t, true))),
                        _ => Ok(()),
                    }
                }
                Err(e) => Err(CallError::Exc(stop(
                    ex,
                    &format!("--in-form command {c}: {e}"),
                    false,
                ))),
            }
        }
        Some(Err(e)) => Err(CallError::Exc(stop(
            ex,
            &format!("--in-form command {c}: {e}"),
            false,
        ))),
        Some(Ok(Plan::Event(_))) => Ok(()),
        None => Ok(()),
    }
}

fn window_form(ex: &mut Execution, fid: &str) -> CallResult<Option<usize>> {
    let b = bridge(ex)?;
    let bb = b.borrow();
    Ok((0..=bb.ui.forms.len()).find(|k| is_open(&bb, *k) && bb.frm(*k).instance_id() == fid))
}

pub(super) fn activate(ex: &mut Execution, k: usize) -> CallResult<()> {
    let b = bridge(ex)?;
    let mut bb = b.borrow_mut();
    if is_open(&bb, k) {
        let count = bb.ui.forms.len();
        bb.ui.activated = Some((k, count));
    }
    Ok(())
}

fn active(ex: &mut Execution) -> CallResult<VmValue> {
    let b = bridge(ex)?;
    let activated = {
        let bb = b.borrow();
        bb.ui
            .activated
            .filter(|(k, n)| *n == bb.ui.forms.len() && is_open(&bb, *k))
            .map(|(k, _)| k)
    };
    let count = b.borrow().ui.forms.len();
    let k = activated.unwrap_or_else(|| {
        (1..=count)
            .rev()
            .find(|k| is_open(&b.borrow(), *k))
            .unwrap_or(0)
    });
    let form = if k == 0 {
        host_data(ex).map(|d| d.main.clone())
    } else {
        vm(ex, k).map(|f| f.object.clone())
    };
    let Some(form) = form.filter(|f| !matches!(f, VmValue::Undefined)) else {
        return Ok(VmValue::Undefined);
    };
    let (name, title, fid) = {
        let bb = b.borrow();
        let run = bb.frm(k);
        let v = run.view();
        (
            v.names.last().cloned().unwrap_or_default(),
            v.title.clone(),
            run.instance_id().to_string(),
        )
    };
    let ty = host_data(ex).map_or(bsl_vm::TypeId::UNDEFINED, |d| d.types.window);
    Ok(VmValue::Object(Rc::new(FormWindow {
        title,
        content: Some(vec![form]),
        ..FormWindow::of_form(name, ty, fid)
    })))
}

fn add(reg: &mut Registry, ru: &'static str, f: bsl_vm::GlobalFn) {
    let c = platform_catalog::catalog();
    let taken = reg.global_fn_names().contains(&fold_name(ru).to_string());
    if let (Some(m), false) = (c.find_global_method(ru), taken) {
        let en = m.info.name_en.clone();
        reg.global_fn(ru, &en, f);
    }
}

pub(super) fn register(reg: &mut Registry) {
    add(
        reg,
        "ОткрытьФорму",
        Arc::new(|ex, args| open_form(ex, args, Open::Show)),
    );
    add(
        reg,
        "ПолучитьФорму",
        Arc::new(|ex, args| open_form(ex, args, Open::Get)),
    );
    add(
        reg,
        "ОткрытьФормуМодально",
        Arc::new(|ex, args| open_form(ex, args, Open::Modal)),
    );
    add(reg, "Оповестить", Arc::new(notify_forms));
    add(reg, "ПоказатьЗначение", Arc::new(show_value));
    add(
        reg,
        "ОповеститьОбИзменении",
        Arc::new(|ex, args| {
            let v = arg(ex, args, 0)?;
            let shown = ex.present(&v)?.to_string_lossy();
            journal(ex, "changed", 0, Some(shown));
            Ok(VmValue::Undefined)
        }),
    );
    add(reg, "АктивноеОкно", Arc::new(|ex, _args| active(ex)));
}

fn show_data_change(ex: &mut Execution, args: &mut [Arg]) -> CallResult<VmValue> {
    let v = arg(ex, args, 0)?;
    let b = bridge(ex)?;
    let listed = {
        let bb = b.borrow();
        (0..=bb.ui.forms.len())
            .filter(|k| is_open(&bb, *k))
            .filter_map(|k| bb.run_at(k))
            .any(|run| {
                run.items()
                    .iter()
                    .filter(|i| i.tag == "table")
                    .any(|i| run.list_rows(i.id).is_some())
            })
    };
    if listed {
        let t = "ОтобразитьИзменениеДанных with a form of the code showing a dynamic list: its refresh is not done on \
                 this client (not implemented)";
        return Err(CallError::Exc(stop(ex, t, false)));
    }
    let shown = ex.present(&v)?.to_string_lossy();
    journal(ex, "data changed", 0, Some(shown));
    Ok(VmValue::Undefined)
}

pub(super) struct FormWindow {
    pub(super) name: String,
    pub(super) ty: bsl_vm::TypeId,
    pub(super) title: Option<String>,
    pub(super) main: bool,
    pub(super) home: bool,
    pub(super) link: Option<Option<String>>,
    pub(super) content: Option<Vec<VmValue>>,
    pub(super) fid: Option<String>,
}

impl FormWindow {
    pub(super) fn of_form(name: String, ty: bsl_vm::TypeId, fid: String) -> FormWindow {
        FormWindow {
            name,
            ty,
            title: None,
            main: false,
            home: false,
            link: None,
            content: None,
            fid: Some(fid).filter(|f| !f.is_empty()),
        }
    }

    fn link(&self) -> Option<String> {
        match &self.link {
            Some(l) => l.clone(),
            None => window_link(&self.name),
        }
    }
}

pub(super) fn window_link(name: &str) -> Option<String> {
    match name.split('.').collect::<Vec<_>>().as_slice() {
        ["Отчет", report, "Форма"] | ["Отчет", report, "Форма", _] => {
            Some(format!("e1cib/app/Отчет.{report}"))
        }
        ["Обработка", _, "Форма"] | ["Обработка", _, "Форма", _] => {
            Some(String::new())
        }
        _ => None,
    }
}

const WINDOW_LINK: MemberId = MemberId(0);
const WINDOW_TITLE: MemberId = MemberId(1);
const WINDOW_MAIN: MemberId = MemberId(2);
const WINDOW_HOME: MemberId = MemberId(3);
const WINDOW_CONTENT: MemberId = MemberId(4);
const WINDOW_GET_CONTENT: MemberId = MemberId(5);
const WINDOW_ACTIVATE: MemberId = MemberId(6);

fn window_refused(ex: &mut Execution, what: &str) -> bsl_vm::CallError {
    bsl_vm::CallError::Exc(super::stop(
        ex,
        &format!(
            "ОкноКлиентскогоПриложения.{what}: not supported on this client (not implemented)"
        ),
        false,
    ))
}

impl bsl_vm::HostObject for FormWindow {
    fn type_id(&self) -> bsl_vm::TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn equals(&self, other: &dyn bsl_vm::HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<FormWindow>()?;
        Some(self.fid.as_deref()? == other.fid.as_deref()?)
    }
    fn boost_hash(&self) -> Option<i32> {
        let fid = self.fid.as_deref()?;
        Some(
            fid.bytes()
                .fold(0i32, |h, b| h.wrapping_mul(31).wrapping_add(i32::from(b))),
        )
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match bsl_prim::fold_name(name).as_ref() {
            "получитьнавигационнуюссылку" | "getnavigationlink" => {
                Ok(Some(WINDOW_LINK))
            }
            "заголовок" | "caption" => Ok(Some(WINDOW_TITLE)),
            "основное" | "ismain" => Ok(Some(WINDOW_MAIN)),
            "начальнаястраница" | "homepage" => Ok(Some(WINDOW_HOME)),
            "содержимое" | "content" => Ok(Some(WINDOW_CONTENT)),
            "получитьсодержимое" | "getcontent" => Ok(Some(WINDOW_GET_CONTENT)),
            "активизировать" | "activate" => Ok(Some(WINDOW_ACTIVATE)),
            _ => Err(super::stop(
                ex,
                &format!(
                    "ОкноКлиентскогоПриложения.{name}: not supported on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<bsl_vm::MemberKind> {
        if m == WINDOW_ACTIVATE {
            return Some(bsl_vm::MemberKind::Method {
                is_function: false,
                min_args: 0,
                max_args: Some(0),
            });
        }
        Some(if m == WINDOW_LINK || m == WINDOW_GET_CONTENT {
            bsl_vm::MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }
        } else {
            bsl_vm::MemberKind::Property {
                readable: true,
                writable: false,
            }
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        match m {
            WINDOW_TITLE => match &self.title {
                Some(t) => Ok(VmValue::from(t.as_str())),
                None => Err(window_refused(ex, "Заголовок")),
            },
            WINDOW_MAIN => Ok(VmValue::Bool(self.main)),
            WINDOW_HOME => Ok(VmValue::Bool(self.home)),
            WINDOW_CONTENT => match &self.content {
                Some(c) => Ok(bsl_stdlib::new_fixed_array_of(c.clone())),
                None => Err(window_refused(ex, "Содержимое")),
            },
            _ => Err(bsl_vm::HostError::text("Нет свойства", "No property").into()),
        }
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(bsl_vm::HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        if m == WINDOW_ACTIVATE {
            if self.main || self.home {
                return Ok(VmValue::Undefined);
            }
            let Some(fid) = self.fid.as_deref() else {
                return Err(window_refused(ex, "Активизировать"));
            };
            if let Some(k) = window_form(ex, fid)? {
                activate(ex, k)?;
            }
            return Ok(VmValue::Undefined);
        }
        if m == WINDOW_GET_CONTENT {
            return match &self.content {
                Some(c) => Ok(c.first().cloned().unwrap_or(VmValue::Undefined)),
                None => Err(window_refused(ex, "ПолучитьСодержимое")),
            };
        }
        match self.link() {
            Some(l) => Ok(VmValue::from(l.as_str())),
            None => Err(bsl_vm::CallError::Exc(super::stop(
                ex,
                &format!(
                    "ОкноКлиентскогоПриложения.ПолучитьНавигационнуюСсылку of the window of {}: not observed (not implemented)",
                    self.name
                ),
                false,
            ))),
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from("Окно приложения")))
    }
}

pub(super) struct FormStub {
    pub(super) name: String,
    pub(super) key: Option<VmValue>,
    pub(super) ty: bsl_vm::TypeId,
}

const STUB_NAME: MemberId = MemberId(0);
const STUB_KEY: MemberId = MemberId(1);

impl bsl_vm::HostObject for FormStub {
    fn type_id(&self) -> bsl_vm::TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match bsl_prim::fold_name(name).as_ref() {
            "имяформы" | "formname" => Ok(Some(STUB_NAME)),
            "ключуникальности" | "uniquekey" => Ok(Some(STUB_KEY)),
            _ => Err(super::stop(
                ex,
                &format!(
                    "{}.{name}: a member of a form of another window is not supported on this client (not implemented)",
                    self.name
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<bsl_vm::MemberKind> {
        Some(bsl_vm::MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        match m {
            STUB_NAME => Ok(VmValue::from(self.name.as_str())),
            STUB_KEY => match &self.key {
                Some(k) => Ok(k.clone()),
                None => Err(bsl_vm::CallError::Exc(super::stop(
                    ex,
                    &format!(
                        "{}.КлючУникальности: the key of this form of another window was not observed (not implemented)",
                        self.name
                    ),
                    false,
                ))),
            },
            _ => Err(bsl_vm::HostError::text("Нет свойства", "No property").into()),
        }
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(bsl_vm::HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(bsl_vm::HostError::text("Метод не найден", "No method").into())
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from(self.name.as_str())))
    }
}

pub(super) struct WindowsObject {
    pub(super) items: Vec<VmValue>,
    pub(super) ty: bsl_vm::TypeId,
}

const WINDOWS_COUNT: MemberId = MemberId(0);

impl bsl_vm::HostObject for WindowsObject {
    fn type_id(&self) -> bsl_vm::TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match bsl_prim::fold_name(name).as_ref() {
            "количество" | "count" => Ok(Some(WINDOWS_COUNT)),
            _ => Err(super::stop(
                ex,
                &format!(
                    "ОкнаКлиентскогоПриложения.{name}: not supported on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<bsl_vm::MemberKind> {
        Some(bsl_vm::MemberKind::Method {
            is_function: true,
            min_args: 0,
            max_args: Some(0),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(bsl_vm::HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(bsl_vm::HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Ok(VmValue::Number(bsl_prim::Number::from_i64(
            i64::try_from(self.items.len()).unwrap_or(i64::MAX),
        )))
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.items.len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        self.items.get(i).cloned().ok_or_else(|| {
            bsl_vm::HostError::text(
                "Индекс находится за границами диапазона",
                "Index out of range",
            )
            .into()
        })
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from("Окна приложения")))
    }
}

pub(super) fn windows_value(ex: &mut Execution, app_title: String) -> CallResult<VmValue> {
    let (home, windows, types) = match host_data(ex) {
        Some(d) => (d.home_forms.clone(), d.windows.clone(), d.types),
        None => return Err(HostError::text("Нет данных клиента", "No client data").into()),
    };
    let Some(home) = home else {
        return Err(CallError::Exc(stop(
            ex,
            "ПолучитьОкна: the home page of this client is not known (not implemented)",
            false,
        )));
    };
    let window = |name: String,
                  title: Option<String>,
                  main: bool,
                  home: bool,
                  link: Option<Option<String>>,
                  content| {
        VmValue::Object(Rc::new(FormWindow {
            name,
            ty: types.window,
            title,
            main,
            home,
            link,
            content,
            fid: None,
        }))
    };
    let stub = |name: &str, key: Option<VmValue>| {
        VmValue::Object(Rc::new(FormStub {
            name: name.to_string(),
            key,
            ty: types.form,
        }))
    };
    let mut items = vec![window(
        String::new(),
        Some(app_title),
        true,
        false,
        Some(Some(String::new())),
        Some(Vec::new()),
    )];
    let one = home.first().filter(|_| home.len() == 1).cloned();
    let content = home
        .iter()
        .map(|h| {
            let key = one
                .as_ref()
                .map(|o| VmValue::from(format!("Home-0-0:{}", o.id).as_str()));
            stub(&h.name, key)
        })
        .collect();
    items.push(window(
        one.as_ref().map(|o| o.name.clone()).unwrap_or_default(),
        one.as_ref().and_then(|o| o.title.clone()),
        false,
        true,
        one.is_none().then_some(None),
        Some(content),
    ));
    let (has_form_window, opening, title, name) = {
        let b = bridge(ex)?;
        let bb = b.borrow();
        let run = bb.frm(0);
        let v = run.view();
        (
            !run.instance_id().is_empty() && !bb.main_closed,
            v.opening,
            v.title.clone().unwrap_or_default(),
            v.names.last().cloned().unwrap_or_default(),
        )
    };
    let current = |stub_of: &dyn Fn(&str, Option<VmValue>) -> VmValue| {
        if opening {
            window(
                name.clone(),
                Some(String::new()),
                false,
                false,
                None,
                Some(Vec::new()),
            )
        } else {
            window(
                name.clone(),
                Some(title.clone()),
                false,
                false,
                None,
                Some(vec![stub_of(&name, Some(VmValue::Undefined))]),
            )
        }
    };
    let mut placed = false;
    for w in &windows {
        if w.current {
            items.push(current(&stub));
            placed = true;
        } else {
            items.push(window(
                w.name.clone(),
                Some(w.title.clone()),
                false,
                false,
                None,
                Some(vec![stub(&w.name, None)]),
            ));
        }
    }
    if !placed && has_form_window {
        items.push(current(&stub));
    }
    Ok(VmValue::Object(Rc::new(WindowsObject {
        items,
        ty: types.windows,
    })))
}
