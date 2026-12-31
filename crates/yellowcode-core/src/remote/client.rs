mod check;
mod clipboard;
mod collab;
mod collections;
mod composer;
mod dialogs;
mod event;
mod field_type;
mod files;
mod form;
mod gsearch;
mod help;
mod host;
mod html_dom;
mod items;
mod listvalue;
mod names;
mod netinfo;
pub(crate) mod notify;
mod owner;
mod planner;
mod platform;
mod queue;
mod recipe;
mod sheet;
mod sheet_show;
mod site;
mod ui;
mod value_list;
pub(crate) use ui::client_time_zone;
mod user_message;
mod values;
mod windows;

pub use ui::{Answers, ClientMachine, FileDialogs, StartMode, Unanswered};
pub(crate) use ui::{ClientOptions, Coverage, InFormAction, InFormStep};

pub use items::{SelectedRow, Selection};
pub(crate) use queue::IdleOwner;
pub use queue::{IdleMode, IdleOptions, NotificationError, StepClock};
pub(super) use recipe::find as find_recipe;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use bsl_compiler::{CompatMode, CompileOptions, ExecContext, ModuleKind};
use bsl_prim::fold_name;
use bsl_syntax::SourceText;
use bsl_vm::{
    Arg, Exception, ExecOptions, Execution, FatalError, FatalKind, HostError, ModuleContext,
    Registry, Runtime, TypeId,
};
use onec_client::{
    Assign, CallOutcome, ClientEvent, ClientOutcome, ClientRun, FormError, FormRequest, FormRun,
    FormView, Input, ObjectChange, Plan, Ran, Session, SessionError, SetValue, Value,
};

use names::ClientNames;

#[derive(Debug, Clone, PartialEq)]
enum Stop {
    Refused {
        text: String,
        module: Option<String>,
        line: Option<u32>,
    },
    Unknown(String),
    NeedsAnswer {
        text: String,
        module: Option<String>,
        line: Option<u32>,
    },
    Waits,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopKind {
    Refused,
    Unknown,
    NeedsAnswer,
    Waits,
}

pub(crate) struct Bridge {
    session: Session,
    run: FormRun,
    command: String,
    command_id: Option<String>,
    pending: Vec<(String, Value)>,
    events: Vec<ClientEvent>,
    pub(crate) running: Vec<usize>,
    pub(crate) form_outputs: Vec<(usize, usize)>,
    stop: Option<Stop>,
    members: Vec<(String, Vec<onec_client::Member>)>,
    items: items::ItemsHost,
    ui: ui::Ui,
    main_closed: bool,
    choice_cancelled: bool,
    edit_end_refused: bool,
    drag_standard: Option<bool>,
    pub(crate) file_dialog: Option<bool>,
    pub(crate) main_result: CloseResult,
    pub(crate) context_forms: Vec<usize>,
    pub(crate) host_forms: Vec<(usize, usize, String)>,
    pub(crate) chosen: Option<Value>,
    pub(crate) owner_lost: bool,
    pub(crate) owner_form: Option<Vec<bsl_compiler::AppMethodSig>>,
    pub(crate) owner_calls: Vec<(String, Vec<Value>)>,
}

pub(crate) type Pending = Vec<(String, Value)>;

impl Bridge {
    pub(crate) fn form_parts(
        &mut self,
        k: usize,
    ) -> Option<(&mut Session, &mut FormRun, &mut Pending)> {
        if k == 0 {
            return Some((&mut self.session, &mut self.run, &mut self.pending));
        }
        let f = self.ui.forms.get_mut(k - 1)?;
        Some((&mut self.session, &mut f.run, &mut f.pending))
    }

    pub(crate) fn frm(&self, k: usize) -> &FormRun {
        self.run_at(k).unwrap_or(&self.run)
    }

    pub(crate) fn form_id_at(&self, k: usize) -> Option<String> {
        let id = &self.frm(k).view().form_id;
        (!id.is_empty()).then(|| id.clone())
    }

    pub(crate) fn frm_mut(&mut self, k: usize) -> &mut FormRun {
        match k {
            0 => &mut self.run,
            _ => match self.ui.forms.get_mut(k - 1) {
                Some(f) => &mut f.run,
                None => &mut self.run,
            },
        }
    }

    pub(crate) fn run_at(&self, k: usize) -> Option<&FormRun> {
        match k {
            0 => Some(&self.run),
            _ => self.ui.forms.get(k - 1).map(|f| &f.run),
        }
    }

    pub(crate) fn pending_at(&mut self, k: usize) -> Option<&mut Vec<(String, Value)>> {
        match k {
            0 => Some(&mut self.pending),
            _ => self.ui.forms.get_mut(k - 1).map(|f| &mut f.pending),
        }
    }
}

pub(crate) const CHECK_MARK: &str = "\u{1}check:";

fn is_check_mark(name: &str) -> bool {
    name.starts_with(CHECK_MARK)
}

pub(crate) fn checks_unsent(pending: &[(String, Value)]) -> Result<(), onec_client::SessionError> {
    match pending.iter().find(|(n, _)| is_check_mark(n)) {
        Some((n, _)) => Err(onec_client::SessionError::Form(FormError::Refused(
            format!(
                "{}: a value list with Пометка of an item changed on the client sent to the server (the check of an item in \
             the request was not observed): not implemented on this client",
                &n[CHECK_MARK.len()..]
            ),
        ))),
        None => Ok(()),
    }
}

pub(crate) fn pending_change(
    pending: &[(String, Value)],
    place: onec_client::MethodPlace,
) -> ObjectChange {
    match place {
        onec_client::MethodPlace::Server => ObjectChange {
            set: pending
                .iter()
                .filter(|(n, _)| !is_check_mark(n))
                .map(|(n, v)| Assign {
                    name: n.clone(),
                    input: Input::Value(v.clone()),
                })
                .collect(),
            tables: Vec::new(),
        },
        onec_client::MethodPlace::ServerWithoutContext => ObjectChange::default(),
    }
}

pub(crate) type Shared = Rc<RefCell<Bridge>>;

pub(crate) type WeakShared = std::rc::Weak<RefCell<Bridge>>;

const SHOWN_TYPES: &[(&str, &str, &str)] = &[
    (
        "ПараметрыВыполненияКоманды",
        "Менеджер параметров выполнения команды",
        "Command run option manager",
    ),
    (
        "КомандаКомандногоИнтерфейса",
        "КомандаКомандногоИнтерфейса",
        "CommandInterfaceCommand",
    ),
    (
        "ОкноКлиентскогоПриложения",
        "Окно приложения",
        "Application window",
    ),
    (
        "ОкнаКлиентскогоПриложения",
        "Окна приложения",
        "ClientApplicationWindows",
    ),
    (
        "ФормаКлиентскогоПриложения",
        "Форма клиентского приложения",
        "Client application form",
    ),
    ("ОбщийМодульСервера", "Общий Модуль", "Common module"),
    ("КартинкаКлиента", "Картинка", "Picture"),
    (
        "ЭлементыФормыКлиента",
        "Все элементы формы",
        "All form items",
    ),
    ("СписокВыбораКлиента", "Список значений", "Value list"),
];

#[derive(Clone, Copy)]
pub(crate) struct Types {
    form: TypeId,
    server: TypeId,
    module: TypeId,
    picture: TypeId,
    app: TypeId,
    dom: TypeId,
    help_ext: TypeId,
    cmd_params: TypeId,
    cmd_object: TypeId,
    window: TypeId,
    windows: TypeId,
    items: items::ItemTypes,
    coll: collections::CollTypes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeForm {
    pub name: String,
    pub id: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowInfo {
    pub(crate) title: String,
    pub(crate) name: String,
    pub(crate) current: bool,
}

type ServerErrors = std::collections::VecDeque<(std::rc::Rc<bsl_vm::ErrorInfo>, String)>;

const SERVER_ERRORS_KEPT: usize = 256;

pub(crate) struct WriteParams {
    pub(crate) given: onec_client::Structure,
    pub(crate) posting: Option<bool>,
}

pub(crate) struct HostData {
    bridge: Shared,
    home_forms: Option<Vec<HomeForm>>,
    windows: Vec<WindowInfo>,
    module_body: Vec<bsl_vm::Value>,
    vars_restored: bool,
    instances: Vec<(u32, bsl_vm::ModuleInstanceRef)>,
    common_instances: Vec<(String, bsl_vm::ModuleInstanceRef)>,
    forms: Vec<(usize, bsl_vm::ModuleInstanceRef)>,
    form_ext_instances: Vec<(usize, Vec<bsl_vm::ModuleInstanceRef>)>,
    ui_forms: Vec<windows::FormVm>,
    main: bsl_vm::Value,
    code: Rc<Code>,
    app: Option<bsl_vm::ModuleInstanceRef>,
    server_reuse: ServerReuse,
    connection: String,
    client_id: [u8; 16],
    app_title: Option<String>,
    pub(crate) short_title: String,
    pub(crate) interface_refreshed: bool,
    attr_values: Vec<((usize, usize), String, bsl_vm::Value)>,
    server_errors: std::cell::RefCell<ServerErrors>,
    write_params: Option<WriteParams>,
    item_values: Vec<((usize, i64), &'static str, bsl_vm::Value)>,
    planners: Vec<((String, usize), String)>,
    form_unique_keys: std::collections::HashMap<String, bsl_vm::Value>,
    pub(crate) lists_changed: Vec<(String, String)>,
    form_add_props_override: std::collections::HashMap<(String, u32), bsl_vm::Value>,
    pub(super) notification_handlers: Vec<NotificationHandler>,
    pub(super) global_notify: Vec<String>,
    pub(super) global_search_plan: Option<bsl_vm::Value>,
    field_doms: html_dom::FieldDoms,
    help_topics: std::collections::HashMap<String, String>,
    compiled: Vec<(String, Arc<bsl_compiler::CompiledModule>)>,
    types: Types,
    queue: queue::Queue,
    globals: Vec<String>,
    clear_rows: Option<String>,
    ref_types: Vec<(String, TypeId)>,
    pub(super) open_fids: Vec<String>,
    pub(super) host_form_vars: std::collections::HashMap<String, Vec<ModuleVar>>,
    pub(super) host_form_body: Vec<(usize, Vec<bsl_vm::Value>)>,
}

pub(crate) fn running_form(ex: &mut Execution) -> usize {
    host_data(ex)
        .and_then(|d| d.bridge.borrow().running.last().copied())
        .unwrap_or(0)
}

pub(crate) fn running_as<T>(
    ex: &mut Execution,
    k: usize,
    f: impl FnOnce(&mut Execution) -> Result<T, bsl_vm::Exception>,
) -> Result<T, bsl_vm::Exception> {
    flush_messages(ex);
    if let Some(d) = host_data(ex) {
        d.bridge.borrow_mut().running.push(k);
    }
    let r = f(ex);
    flush_messages(ex);
    if let Some(d) = host_data(ex) {
        d.bridge.borrow_mut().running.pop();
    }
    r
}

pub(crate) fn host_data(ex: &mut Execution) -> Option<&mut HostData> {
    ex.host_data().and_then(|d| d.downcast_mut::<HostData>())
}

pub(crate) fn flush_messages(ex: &mut Execution) {
    let (messages, _) = ex.take_messages();
    if messages.is_empty() {
        return;
    }
    if let Some(d) = host_data(ex) {
        let mut b = d.bridge.borrow_mut();
        let k = b.running.last().copied().unwrap_or(0);
        for m in messages {
            if k > 0 {
                let at = b.events.len();
                b.form_outputs.push((at, k));
            }
            b.events.push(ClientEvent::Output {
                kind: "Сообщить".to_string(),
                text: m.text,
            });
        }
    }
}

pub(crate) fn refused(ex: &mut Execution, type_name: &str, member: &str) -> HostError {
    if let Some(d) = host_data(ex) {
        d.bridge
            .borrow_mut()
            .ui
            .refused
            .push(format!("Не реализовано в реплике ({type_name}.{member})"));
    }
    HostError::not_implemented(type_name, member)
}

pub(crate) fn stop(ex: &mut Execution, text: &str, unknown: bool) -> Exception {
    let kind = if unknown {
        StopKind::Unknown
    } else {
        StopKind::Refused
    };
    stop_with(ex, text, kind)
}

pub(crate) fn stop_with(ex: &mut Execution, text: &str, kind: StopKind) -> Exception {
    let at = ex.error(HostError::text(text, text));
    let (module, line, cause) = match &at {
        Exception::Catchable(i) => (
            Some(i.module_name.to_string_lossy()),
            Some(i.line),
            Some(i.clone()),
        ),
        Exception::Fatal(_) => (None, None, None),
    };
    if let Some(d) = host_data(ex) {
        let mut b = d.bridge.borrow_mut();
        if b.stop.is_none() {
            let text = text.to_string();
            b.stop = Some(match kind {
                StopKind::Unknown => Stop::Unknown(text),
                StopKind::Refused => Stop::Refused { text, module, line },
                StopKind::NeedsAnswer => Stop::NeedsAnswer { text, module, line },
                StopKind::Waits => Stop::Waits,
            });
        }
    }
    Exception::Fatal(Rc::new(FatalError {
        kind: FatalKind::Later {
            what: "client code",
            stage: "remote form",
        },
        text: text.to_string(),
        cause,
    }))
}

fn compile_form(
    text: &str,
    module: &str,
    names: &ClientNames,
) -> Result<Arc<bsl_compiler::CompiledModule>, (String, Option<u32>)> {
    compile_form_with_ext(text, module, None, names)
}

fn compile_form_with_ext(
    text: &str,
    module: &str,
    extension: Option<&str>,
    names: &ClientNames,
) -> Result<Arc<bsl_compiler::CompiledModule>, (String, Option<u32>)> {
    let o = CompileOptions {
        module_name: module,
        kind: ModuleKind::Form,
        context: ExecContext::ThinClient,
        compat: CompatMode::DontUse,
        catalog: platform_catalog::catalog(),
        app: names,
        extension,
    };
    let src = text.strip_prefix('\u{feff}').unwrap_or(text);
    bsl_compiler::compile(&SourceText::from_module_str(module, src), &o).map_err(|e| {
        (
            format!(
                "the client module of the form does not compile: {}",
                e.render(bsl_compiler::Lang::Ru)
            ),
            Some(e.line),
        )
    })
}

pub(super) fn compile_ext_forms(
    run: &FormRun,
    names: &ClientNames,
) -> Result<Vec<Arc<bsl_compiler::CompiledModule>>, (String, Option<u32>)> {
    let mut out = Vec::with_capacity(run.ext_modules().len());
    for ext in run.ext_modules() {
        let src = with_server_methods(&ext.text, &run.view().methods);
        let c = compile_form_with_ext(&src, &ext.module_name, Some(&ext.extension), names)?;
        out.push(c);
    }
    Ok(out)
}

pub(super) fn instantiate_ext_forms(
    ex: &mut Execution,
    k: usize,
    ext_compiled: &[Arc<bsl_compiler::CompiledModule>],
    form_obj: Rc<dyn bsl_vm::HostObject>,
) -> Result<(), Exception> {
    if ext_compiled.is_empty() {
        return Ok(());
    }
    let mut insts = Vec::with_capacity(ext_compiled.len());
    for c in ext_compiled {
        insts.push(ex.instantiate(c, ModuleContext::Form(form_obj.clone()))?);
    }
    if let Some(d) = host_data(ex) {
        if let Some((_, slot)) = d.form_ext_instances.iter_mut().find(|(j, _)| *j == k) {
            *slot = insts;
        } else {
            d.form_ext_instances.push((k, insts));
        }
    }
    Ok(())
}

pub(super) fn resolve_form_handler(
    ex: &mut Execution,
    k: usize,
    name: &str,
) -> Option<bsl_vm::ModuleInstanceRef> {
    let d = host_data(ex)?;
    if let Some((_, ext_insts)) = d.form_ext_instances.iter().find(|(j, _)| *j == k) {
        for inst in ext_insts.iter().rev() {
            if inst.module().method(name).is_some() {
                return Some(inst.clone());
            }
        }
    }
    d.forms
        .iter()
        .find(|(j, _)| *j == k)
        .filter(|(_, inst)| inst.module().method(name).is_some())
        .map(|(_, inst)| inst.clone())
}

pub(super) fn call_form_chain(
    ex: &mut Execution,
    k: usize,
    chain: &onec_client::FormEventChain,
    args: &mut [Arg],
    cancel_idx: Option<usize>,
    std_idx: Option<usize>,
) -> Result<bsl_vm::Value, Exception> {
    use onec_client::HandlerCallType;

    fn is_stopped(args: &[Arg], cancel_idx: Option<usize>, std_idx: Option<usize>) -> bool {
        let cancelled = cancel_idx.is_some_and(|i| {
            matches!(
                args.get(i),
                Some(Arg::Place(p)) if matches!(p.temp_value(), Some(bsl_vm::Value::Bool(true)))
            )
        });
        let std_off = std_idx.is_some_and(|i| {
            matches!(
                args.get(i),
                Some(Arg::Place(p)) if matches!(p.temp_value(), Some(bsl_vm::Value::Bool(false)))
            )
        });
        cancelled || std_off
    }

    fn invoke_one(
        ex: &mut Execution,
        k: usize,
        handler: &str,
        args: &mut [Arg],
    ) -> Result<bsl_vm::Value, Exception> {
        let Some(inst) = resolve_form_handler(ex, k, handler) else {
            return Ok(bsl_vm::Value::Undefined);
        };
        let params = inst
            .module()
            .method(handler)
            .map_or(args.len(), |(_, m)| m.params.len());
        let (given, _) = args.split_at_mut(params.min(args.len()));
        running_as(ex, k, |ex| ex.call(&inst, handler, given))
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_layer(
        ex: &mut Execution,
        k: usize,
        slots: &[onec_client::EventHandlerSlot],
        idx: usize,
        args: &mut [Arg],
        cancel_idx: Option<usize>,
        std_idx: Option<usize>,
        stopped: &mut bool,
    ) -> Result<bsl_vm::Value, Exception> {
        let Some(slot) = slots.get(idx) else {
            return Ok(bsl_vm::Value::Undefined);
        };
        if idx == 0 {
            let mut last = bsl_vm::Value::Undefined;
            for (name, _) in &slot.handlers {
                if *stopped {
                    break;
                }
                last = invoke_one(ex, k, name, args)?;
                if is_stopped(args, cancel_idx, std_idx) {
                    *stopped = true;
                    break;
                }
            }
            return Ok(last);
        }
        for (name, ct) in &slot.handlers {
            if *ct != HandlerCallType::Before {
                continue;
            }
            if *stopped {
                break;
            }
            invoke_one(ex, k, name, args)?;
            if is_stopped(args, cancel_idx, std_idx) {
                *stopped = true;
                break;
            }
        }
        let mut last = bsl_vm::Value::Undefined;
        if !*stopped {
            let override_h = slot
                .handlers
                .iter()
                .rev()
                .find(|(_, ct)| *ct == HandlerCallType::Override)
                .map(|(n, _)| n.as_str());
            last = match override_h {
                Some(name) => invoke_one(ex, k, name, args)?,
                None => exec_layer(ex, k, slots, idx - 1, args, cancel_idx, std_idx, stopped)?,
            };
            if is_stopped(args, cancel_idx, std_idx) {
                *stopped = true;
            }
        }
        for (name, ct) in &slot.handlers {
            if *ct != HandlerCallType::After {
                continue;
            }
            invoke_one(ex, k, name, args)?;
        }
        Ok(last)
    }

    if chain.slots.is_empty() {
        return Ok(bsl_vm::Value::Undefined);
    }
    let mut stopped = false;
    exec_layer(
        ex,
        k,
        &chain.slots,
        chain.slots.len() - 1,
        args,
        cancel_idx,
        std_idx,
        &mut stopped,
    )
}

fn with_server_methods(text: &str, methods: &[onec_client::ServerMethod]) -> String {
    let mut out = text.to_string();
    let mut seen: Vec<String> = Vec::new();
    let mut unique: Vec<&onec_client::ServerMethod> = Vec::new();
    for m in methods.iter().rev() {
        let key = fold_name(&m.name);
        if !seen.contains(&key) {
            seen.push(key);
            unique.push(m);
        }
    }
    unique.reverse();
    for m in unique {
        let directive = match m.place {
            onec_client::MethodPlace::Server => "&НаСервере",
            onec_client::MethodPlace::ServerWithoutContext => "&НаСервереБезКонтекста",
        };
        let params: Vec<String> = (0..m.params)
            .map(|i| {
                if i < m.required {
                    format!("П{}", i + 1)
                } else {
                    format!("П{} = Неопределено", i + 1)
                }
            })
            .collect();
        let (open, close) = if m.function {
            ("Функция", "КонецФункции")
        } else {
            ("Процедура", "КонецПроцедуры")
        };
        out.push_str(&format!(
            "\n{directive}\n{open} {}({}){}\n{close}",
            m.name,
            params.join(", "),
            if m.export { " Экспорт" } else { "" }
        ));
    }
    out
}

fn registry(ref_names: &[(String, String)]) -> (Registry, Types, Vec<(String, TypeId)>) {
    let mut reg = Registry::new(platform_catalog::catalog());
    bsl_stdlib::register(&mut reg);
    bsl_stdlib::values::register_system_info(&mut reg, Some(Arc::new(platform::system_info)));
    bsl_stdlib::enums::register_client(&mut reg);
    platform::register(&mut reg);
    code_console::register_xml_strings(&mut reg);
    collab::register(&mut reg);
    super::planner::register(&mut reg, || std::rc::Rc::new(planner::ClientLeaves));
    notify::register(&mut reg);
    user_message::register(&mut reg);
    gsearch::register(&mut reg);
    dialogs::register(&mut reg);
    windows::register(&mut reg);
    ui::register(&mut reg);
    files::register(&mut reg);
    queue::register(&mut reg);
    listvalue::register(&mut reg);
    netinfo::register(&mut reg);
    site::register(&mut reg);
    let mut app = |ru: &str, en: &str| {
        let (shown, shown_en) = SHOWN_TYPES
            .iter()
            .find(|(n, _, _)| *n == ru)
            .map_or((ru, en), |(_, p, e)| (*p, *e));
        reg.register_app_type(bsl_vm::AppTypeInfo {
            name_ru: ru.to_string(),
            name_en: en.to_string(),
            presentation_ru: shown.to_string(),
            presentation_en: shown_en.to_string(),
            guid: [0; 16],
            xdto: None,
            template: None,
            default_value: None,
        })
    };
    let form = app("ФормаКлиентскогоПриложения", "ClientApplicationForm");
    let types = Types {
        form,
        server: app(values::SERVER_VALUE_RU, values::SERVER_VALUE_EN),
        module: platform_catalog::catalog()
            .find_type("ОбщийМодуль")
            .map_or(TypeId::UNDEFINED, TypeId::of_catalog),
        picture: app("КартинкаКлиента", "ClientPicture"),
        app: app("КлиентскоеПриложениеКлиента", "ClientApplicationOfClient"),
        dom: app("ДокументПоляHTMLКлиента", "ClientHTMLFieldDocument"),
        help_ext: app("ОбъектРасширенияСправкиКлиента", "ClientHelpExtObject"),
        cmd_params: app("ПараметрыВыполненияКоманды", "CommandExecuteParameters"),
        cmd_object: app("КомандаКомандногоИнтерфейса", "CommandInterfaceCommand"),
        window: app("ОкноКлиентскогоПриложения", "ClientApplicationWindow"),
        windows: app("ОкнаКлиентскогоПриложения", "ClientApplicationWindows"),
        items: items::ItemTypes {
            all: app("ЭлементыФормыКлиента", "ClientFormItems"),
            item: app("ЭлементФормыКлиента", "ClientFormItem"),
            group: app("ГруппаФормы", "FormGroup"),
            field: app("ПолеФормы", "FormField"),
            button: app("КнопкаФормы", "FormButton"),
            table: app("ТаблицаФормы", "FormTable"),
            decoration: app("ДекорацияФормы", "FormDecoration"),
            state: app("ОтображениеСостояния", "StatePresentation"),
            list: app("СписокВыбораКлиента", "ClientChoiceList"),
            rows: app("ВыделенныеСтрокиКлиента", "ClientSelectedRows"),
        },
        coll: collections::CollTypes::of_platform(),
    };
    reg.register_type_alias("УправляемаяФорма", types.form);
    reg.register_type_alias("ManagedForm", types.form);
    let refs = ref_names
        .iter()
        .map(|(ru, en)| {
            let ty = reg.register_app_type(bsl_vm::AppTypeInfo {
                name_ru: ru.clone(),
                name_en: en.clone(),
                presentation_ru: ru.clone(),
                presentation_en: en.clone(),
                guid: [0; 16],
                xdto: None,
                template: None,
                default_value: None,
            });
            (en.clone(), ty)
        })
        .collect();
    (reg, types, refs)
}

fn outcome_of(
    r: Result<bsl_vm::Value, Exception>,
    stop: Option<Stop>,
    unsupported: &[String],
    refused: &[String],
) -> ClientOutcome {
    let lost = |r: &Result<bsl_vm::Value, Exception>| -> Option<ClientOutcome> {
        let caught = match r {
            Ok(_) => true,
            Err(Exception::Catchable(i)) => {
                ui::unsupported_of(unsupported, i).is_none()
                    && ui::unsupported_of(refused, i).is_none()
            }
            Err(Exception::Fatal(_)) => false,
        };
        if !caught {
            return None;
        }
        if let Some(text) = refused.first() {
            return Some(ClientOutcome::Refused {
                text: text.clone(),
                module: None,
                line: None,
            });
        }
        unsupported.first().map(|text| ClientOutcome::Unsupported {
            text: text.clone(),
            module: String::new(),
            line: 0,
        })
    };
    if stop.is_none()
        && let Some(o) = lost(&r)
    {
        return o;
    }
    match (r, stop) {
        (_, Some(Stop::Unknown(t))) => ClientOutcome::Unknown(t),
        (_, Some(Stop::Refused { text, module, line })) => {
            ClientOutcome::Refused { text, module, line }
        }
        (_, Some(Stop::NeedsAnswer { text, module, line })) => {
            ClientOutcome::NeedsAnswer { text, module, line }
        }
        (_, Some(Stop::Waits)) => ClientOutcome::Done,
        (Ok(_), None) => ClientOutcome::Done,
        (Err(Exception::Catchable(i)), None) => match ui::unsupported_of(unsupported, &i) {
            Some(text) => ClientOutcome::Unsupported {
                text,
                module: i.module_name.to_string_lossy(),
                line: i.line,
            },
            None => ClientOutcome::Failed {
                text: i.description.to_string_lossy(),
                module: i.module_name.to_string_lossy(),
                line: i.line,
                cause: i.cause.as_ref().map(|c| c.description.to_string_lossy()),
            },
        },
        (Err(Exception::Fatal(f)), None) => ClientOutcome::Refused {
            text: f.text.clone(),
            module: f.cause.as_ref().map(|c| c.module_name.to_string_lossy()),
            line: f.cause.as_ref().map(|c| c.line),
        },
    }
}

#[derive(Default)]
pub(crate) struct Code {
    exports: Vec<bsl_compiler::AppMethodSig>,
    app_vars: std::collections::HashSet<String>,
    app_text: Option<String>,
    warnings: Vec<String>,
}

fn client_code(session: &mut Session, run: &FormRun, with_app: bool) -> Code {
    let mut code = Code::default();
    for m in run.modules() {
        let (kind, name) = (m.kind, m.name.as_deref());
        let wanted = match kind {
            onec_client::ModuleKind::Global => true,
            onec_client::ModuleKind::Main => with_app,
            _ => false,
        };
        if !wanted {
            continue;
        }
        let text = match session.module_source(&m.id) {
            Ok(s) => String::from_utf8_lossy(&s.text).into_owned(),
            Err(e) if kind == onec_client::ModuleKind::Main => {
                code.warnings
                    .push(format!("the application module was not read: {e}"));
                continue;
            }
            Err(_) => continue,
        };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
        match (kind, name) {
            (onec_client::ModuleKind::Global, Some(name)) => {
                code.exports.extend(names::exports_of(name, &text));
            }
            (onec_client::ModuleKind::Main, _) => {
                code.app_vars = names::application_vars(&text);
                code.app_text = Some(text);
            }
            _ => {}
        }
    }
    code
}

pub(crate) type ServerReuse = Vec<(String, String, Vec<Value>, Option<Value>)>;

#[derive(Clone)]
pub(crate) struct NotificationHandler {
    pub(crate) key: Option<String>,
    pub(crate) notify: bsl_vm::Value,
    pub(crate) module: Option<u32>,
}

#[derive(Default)]
pub(crate) struct ClientState {
    pub(crate) text_left: bool,
    pub(crate) home_forms: Option<Vec<HomeForm>>,
    pub(crate) windows: Vec<WindowInfo>,
    start: StartMode,
    code: Option<Rc<Code>>,
    app: Option<bsl_vm::ModuleInstanceRef>,
    reuse: bsl_vm::ReuseStore,
    server_reuse: ServerReuse,
    compiled: Vec<(String, Arc<bsl_compiler::CompiledModule>)>,
    common_instances: Vec<(String, bsl_vm::ModuleInstanceRef)>,
    connection: String,
    client_id: [u8; 16],
    pub(crate) app_title: Option<String>,
    pub(crate) short_title: String,
    pub(crate) interface_refreshed: bool,
    server_errors: ServerErrors,
    write_params: Option<WriteParams>,
    planners: Vec<((String, usize), String)>,
    pub(crate) notification_handlers: Vec<NotificationHandler>,
    pub(crate) late_notifications: queue::LateNotifications,
    pub(crate) notification_errors: Vec<NotificationError>,
    global_notify: Vec<String>,
    global_search_plan: Option<bsl_vm::Value>,
    field_doms: html_dom::FieldDoms,
    help_topics: std::collections::HashMap<String, String>,
    clock: Option<Arc<dyn bsl_vm::SessionEnv>>,
    input_filter: Option<super::live::InputFilter>,
    pub(crate) keep_opened: bool,
    detached: Option<FormRun>,
    pub(crate) kept: Vec<Live>,
    owned: Vec<String>,
    pub(crate) kept_owners: Vec<FormOwner>,
    clear_rows: Option<String>,
    pub(crate) chosen: Option<Value>,
    pub(crate) choice_by_field: bool,
    pub(crate) choice_cancelled: bool,
    pub(crate) file_dialog: Option<bool>,
    pub(crate) new_row: bool,
    pub(crate) edit_cancel: bool,
    pub(crate) edit_end_refused: bool,
    pub(crate) edit_new_rows: Vec<(String, String, i64, Option<Value>)>,
    pub(crate) searched_into: Vec<String>,
    pub(crate) drop: Option<Vec<String>>,
    pub(crate) drag_standard: Option<bool>,
    pub(crate) expanded: Vec<(String, String, i64)>,
    pub(crate) closed_by_code: bool,
    pub(crate) kept_notify: Vec<Option<CloseNotify>>,
    pub(crate) kept_mode: Vec<CodeWindowMode>,
    pub(crate) closed_result: CloseResult,
    pub(crate) notify_context: Option<FormRun>,
    pub(crate) run_owner: Option<Vec<bsl_compiler::AppMethodSig>>,
    pub(crate) owner_calls: Vec<(String, Vec<Value>)>,
    pub(crate) form_exports: std::collections::HashMap<String, Vec<bsl_compiler::AppMethodSig>>,
    pub(crate) form_vars: std::collections::HashMap<String, Vec<ModuleVar>>,
    pub(crate) form_unique_keys: std::collections::HashMap<String, bsl_vm::Value>,
    pub(crate) lists_changed: Vec<(String, String)>,
    pub(crate) form_add_props_override: std::collections::HashMap<(String, u32), bsl_vm::Value>,
    pub(crate) persist_idle: bool,
    pub(crate) idle_handlers: Vec<queue::PersistedIdle>,
    pub(crate) idle_seq: u64,
    pub(crate) open_fids: Vec<String>,
    pub(crate) host_open_forms: Vec<(usize, Live)>,
    pub(crate) host_closed_indices: Vec<usize>,
}

#[derive(Debug, Clone)]
pub(crate) enum ModuleVar {
    Value(Value),
    Lost(String),
    Body,
    Dom(bsl_vm::Value),
    HelpExt,
    Client(String, Carried),
}

#[derive(Debug, Clone)]
pub(crate) enum Carried {
    Value(Value),
    Structure {
        fixed: bool,
        fields: Vec<(String, Carried)>,
    },
    Array {
        fixed: bool,
        items: Vec<Carried>,
    },
    Form(String),
    Window(bsl_vm::Value),
}

fn carried(ex: &mut bsl_vm::Execution, v: &bsl_vm::Value, depth: usize) -> Option<Carried> {
    if depth > 64 {
        return None;
    }
    if let bsl_vm::Value::Object(o) = v {
        if let Some(f) = o.as_any().downcast_ref::<form::FormObject>() {
            return (!f.fid().is_empty()).then(|| Carried::Form(f.fid().to_string()));
        }
        if let Some(w) = o.as_any().downcast_ref::<windows::FormWindow>() {
            return w.content.is_none().then(|| Carried::Window(v.clone()));
        }
        if o.as_any().downcast_ref::<MainWindow>().is_some() {
            return Some(Carried::Window(v.clone()));
        }
        if let Some(items) = bsl_stdlib::array_items(v) {
            let items = items
                .iter()
                .map(|x| carried(ex, x, depth + 1))
                .collect::<Option<Vec<_>>>()?;
            return Some(Carried::Array {
                fixed: bsl_stdlib::is_fixed_array(v),
                items,
            });
        }
        if let Some(fields) = bsl_stdlib::structure_fields(v) {
            let fields = fields
                .into_iter()
                .map(|(k, x)| carried(ex, &x, depth + 1).map(|c| (k.to_string(), c)))
                .collect::<Option<Vec<_>>>()?;
            return Some(Carried::Structure {
                fixed: bsl_stdlib::is_fixed_structure(v),
                fields,
            });
        }
    }
    values::from_vm(ex, v).ok().map(Carried::Value)
}

fn remade(ex: &mut bsl_vm::Execution, c: &Carried, types: Types) -> Option<bsl_vm::Value> {
    Some(match c {
        Carried::Value(v) => values::to_vm(ex, v, types.server),
        Carried::Window(w) => w.clone(),
        Carried::Form(fid) => {
            let k = host_form_index_by_fid(ex, fid)?;
            let bridge = host_data(ex).map(|d| Rc::downgrade(&d.bridge))?;
            bsl_vm::Value::Object(form::form_value(bridge, types, k, fid.clone()))
        }
        Carried::Array { fixed, items } => {
            let items = items
                .iter()
                .map(|x| remade(ex, x, types))
                .collect::<Option<Vec<_>>>()?;
            if *fixed {
                bsl_stdlib::new_fixed_array_of(items)
            } else {
                bsl_stdlib::new_array(items)
            }
        }
        Carried::Structure { fixed, fields } => {
            let made = fields
                .iter()
                .map(|(k, x)| remade(ex, x, types).map(|v| (k.as_str(), v)))
                .collect::<Option<Vec<_>>>()?;
            if *fixed {
                bsl_stdlib::new_fixed_structure_of(made)
            } else {
                bsl_stdlib::new_structure(made)
            }
        }
    })
}

struct LostVar {
    name: String,
    ty: bsl_vm::TypeId,
}

impl LostVar {
    fn refused(&self, ex: &mut bsl_vm::Execution) -> bsl_vm::CallError {
        let t = format!(
            "{}: the value of this variable of the client module of the form is not carried between its handlers on \
             this client",
            self.name
        );
        bsl_vm::CallError::Exc(stop(ex, &t, false))
    }
}

impl bsl_vm::HostObject for LostVar {
    fn type_id(&self) -> bsl_vm::TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut bsl_vm::Execution,
        _name: &str,
    ) -> Result<Option<bsl_vm::MemberId>, bsl_vm::Exception> {
        match self.refused(ex) {
            bsl_vm::CallError::Exc(e) => Err(e),
            bsl_vm::CallError::Host(e) => Err(ex.error(e)),
        }
    }
    fn get(
        &self,
        ex: &mut bsl_vm::Execution,
        _m: bsl_vm::MemberId,
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
        Err(self.refused(ex))
    }
    fn set(
        &self,
        ex: &mut bsl_vm::Execution,
        _m: bsl_vm::MemberId,
        _v: bsl_vm::Value,
    ) -> bsl_vm::CallResult<()> {
        Err(self.refused(ex))
    }
    fn call(
        &self,
        ex: &mut bsl_vm::Execution,
        _m: bsl_vm::MemberId,
        _args: &mut [Arg],
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
        Err(self.refused(ex))
    }
    fn presentation(
        &self,
        ex: &mut bsl_vm::Execution,
    ) -> bsl_vm::CallResult<Option<bsl_prim::Str>> {
        Err(self.refused(ex))
    }
    fn index_get(
        &self,
        ex: &mut bsl_vm::Execution,
        _key: &bsl_vm::Value,
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
        Err(self.refused(ex))
    }
    fn index_set(
        &self,
        ex: &mut bsl_vm::Execution,
        _key: &bsl_vm::Value,
        _v: bsl_vm::Value,
    ) -> bsl_vm::CallResult<()> {
        Err(self.refused(ex))
    }
    fn iter_get(&self, ex: &mut bsl_vm::Execution, _i: usize) -> bsl_vm::CallResult<bsl_vm::Value> {
        Err(self.refused(ex))
    }
}

pub(super) fn restore_host_form_vars(
    ex: &mut bsl_vm::Execution,
    inst: &bsl_vm::ModuleInstanceRef,
    kept: Option<&[ModuleVar]>,
    types: Types,
) -> Result<Vec<bsl_vm::Value>, bsl_vm::Exception> {
    let body = inst.var_values();
    let Some(kept) = kept else {
        return Ok(body);
    };
    let weak_bridge = host_data(ex).map(|d| Rc::downgrade(&d.bridge));
    let values = kept
        .iter()
        .enumerate()
        .map(|(i, v)| match v {
            ModuleVar::Value(v) => values::to_vm(ex, v, types.server),
            ModuleVar::Lost(name) => bsl_vm::Value::Object(Rc::new(LostVar {
                name: name.clone(),
                ty: types.form,
            })),
            ModuleVar::Body => body.get(i).cloned().unwrap_or(bsl_vm::Value::Undefined),
            ModuleVar::Dom(v) => v.clone(),
            ModuleVar::HelpExt => weak_bridge
                .as_ref()
                .map(|w| help::value(w, types.help_ext))
                .unwrap_or(bsl_vm::Value::Undefined),
            ModuleVar::Client(name, c) => remade(ex, c, types).unwrap_or_else(|| {
                bsl_vm::Value::Object(Rc::new(LostVar {
                    name: name.clone(),
                    ty: types.form,
                }))
            }),
        })
        .collect();
    inst.set_var_values(values).map_err(|(has, kept)| {
        let t = format!(
            "the client module of the form has {has} variables, its previous run left {kept}: they are not carried on \
             this client"
        );
        stop(ex, &t, false)
    })?;
    Ok(body)
}

pub(super) fn host_form_index_by_fid(ex: &mut Execution, fid: &str) -> Option<usize> {
    if fid.is_empty() {
        return None;
    }
    let b = host_data(ex)?.bridge.clone();
    let bb = b.borrow();
    if !bb.main_closed && bb.run.instance_id() == fid {
        return Some(0);
    }
    bb.ui
        .forms
        .iter()
        .enumerate()
        .find(|(_, f)| !f.closed && f.run.instance_id() == fid)
        .map(|(i, _)| i + 1)
}

pub(super) fn resolve_host_form_instance(
    ex: &mut Execution,
    fid: &str,
) -> Result<Option<(usize, bsl_vm::ModuleInstanceRef)>, Exception> {
    let Some(k) = host_form_index_by_fid(ex, fid) else {
        return Ok(None);
    };
    if k == 0 {
        let inst = host_data(ex).and_then(|d| {
            d.forms
                .iter()
                .find(|(j, _)| *j == 0)
                .map(|(_, i)| i.clone())
        });
        return Ok(inst.map(|i| (0, i)));
    }
    let inst = windows::instantiate_host_form(ex, k)?;
    Ok(Some((k, inst)))
}

fn restore_module_vars(
    ex: &mut bsl_vm::Execution,
    inst: &bsl_vm::ModuleInstanceRef,
    kept: Option<&[ModuleVar]>,
    types: Types,
) -> Result<(), bsl_vm::Exception> {
    let body = inst.var_values();
    if let Some(d) = host_data(ex) {
        d.module_body = body.clone();
    }
    let Some(kept) = kept else {
        return Ok(());
    };
    let weak_bridge = host_data(ex).map(|d| Rc::downgrade(&d.bridge));
    let values = kept
        .iter()
        .enumerate()
        .map(|(i, v)| match v {
            ModuleVar::Value(v) => values::to_vm(ex, v, types.server),
            ModuleVar::Lost(name) => bsl_vm::Value::Object(Rc::new(LostVar {
                name: name.clone(),
                ty: types.form,
            })),
            ModuleVar::Body => body.get(i).cloned().unwrap_or(bsl_vm::Value::Undefined),
            ModuleVar::Dom(v) => v.clone(),
            ModuleVar::HelpExt => weak_bridge
                .as_ref()
                .map(|w| help::value(w, types.help_ext))
                .unwrap_or(bsl_vm::Value::Undefined),
            ModuleVar::Client(name, c) => remade(ex, c, types).unwrap_or_else(|| {
                bsl_vm::Value::Object(Rc::new(LostVar {
                    name: name.clone(),
                    ty: types.form,
                }))
            }),
        })
        .collect();
    inst.set_var_values(values).map_err(|(has, kept)| {
        if let Some(d) = host_data(ex) {
            d.vars_restored = false;
        }
        let t = format!(
            "the client module of the form has {has} variables, its previous run left {kept}: they are not carried on \
             this client"
        );
        stop(ex, &t, false)
    })
}

fn keep_module_vars(
    ex: &mut bsl_vm::Execution,
    inst: &bsl_vm::ModuleInstanceRef,
    body: &[bsl_vm::Value],
    dom: bsl_vm::TypeId,
    help_ext: bsl_vm::TypeId,
) -> Vec<ModuleVar> {
    let names: Vec<String> = inst
        .module()
        .vars
        .iter()
        .map(|v| v.name.name.to_string())
        .collect();
    let now = inst.var_values();
    let same = |a: &bsl_vm::Value, b: &bsl_vm::Value| match (a, b) {
        (bsl_vm::Value::Object(x), bsl_vm::Value::Object(y)) => Rc::ptr_eq(x, y),
        _ => false,
    };
    now.iter()
        .enumerate()
        .map(|(i, v)| {
            let lost = || ModuleVar::Lost(names.get(i).cloned().unwrap_or_default());
            if let bsl_vm::Value::Object(o) = v {
                let tid = bsl_vm::HostObject::type_id(&**o);
                if tid == dom {
                    return ModuleVar::Dom(v.clone());
                }
                if tid == help_ext {
                    return ModuleVar::HelpExt;
                }
            }
            let shared = now.iter().enumerate().any(|(j, w)| j != i && same(v, w));
            match values::from_vm(ex, v) {
                Ok(_) if shared => lost(),
                Ok(v) => ModuleVar::Value(v),
                Err(_) if body.get(i).is_some_and(|b| same(b, v)) => ModuleVar::Body,
                Err(_) if !shared => match carried(ex, v, 0) {
                    Some(c) => ModuleVar::Client(names.get(i).cloned().unwrap_or_default(), c),
                    None => lost(),
                },
                Err(_) => lost(),
            }
        })
        .collect()
}

fn exports_of_compiled(m: &bsl_compiler::CompiledModule) -> Vec<bsl_compiler::AppMethodSig> {
    m.methods
        .iter()
        .filter(|c| c.export)
        .map(|c| bsl_compiler::AppMethodSig {
            module: String::new(),
            name: c.name.name.to_string(),
            is_function: c.kind == bsl_syntax::ast::MethodKind::Function,
            params: c
                .params
                .iter()
                .map(|p| bsl_compiler::ParamSig {
                    by_val: p.by_val,
                    has_default: p.default.is_some(),
                })
                .collect(),
        })
        .collect()
}

#[derive(Debug, Clone, Default)]
pub(crate) enum CloseResult {
    #[default]
    Undefined,
    Value(Value),
    SystemEnum(platform_catalog::TypeIdx, &'static str),
    Unsupported(String),
}

impl CloseResult {
    pub(crate) fn of(ex: &mut bsl_vm::Execution, v: &bsl_vm::Value) -> CloseResult {
        if matches!(v, bsl_vm::Value::Undefined) {
            return CloseResult::Undefined;
        }
        if let Some(e) = bsl_stdlib::enums::as_enum_value(v) {
            return CloseResult::SystemEnum(e.type_idx(), e.name_ru());
        }
        values::from_vm(ex, v).map_or_else(CloseResult::Unsupported, CloseResult::Value)
    }

    fn to_vm(&self, ex: &bsl_vm::Execution, server: TypeId) -> bsl_vm::Value {
        match self {
            CloseResult::Undefined | CloseResult::Unsupported(_) => bsl_vm::Value::Undefined,
            CloseResult::Value(v) => values::to_vm(ex, v, server),
            CloseResult::SystemEnum(t, name) => bsl_stdlib::enums::enum_value(*t, name)
                .or_else(|| bsl_stdlib::enums::client_enum_value(*t, name))
                .unwrap_or(bsl_vm::Value::Undefined),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum CloseNotifyTarget {
    RunForm,
    FormFid(String),
    Module(bsl_vm::Value),
}

#[derive(Debug, Clone)]
pub(crate) struct CloseNotify {
    pub(crate) procedure: String,
    pub(crate) target: CloseNotifyTarget,
    pub(crate) extra: NotifyExtra,
}

#[derive(Debug, Clone)]
pub(crate) enum NotifyExtra {
    Form,
    Vm(bsl_vm::Value),
}

pub(crate) struct NotifyCall {
    pub(crate) notify: CloseNotify,
    pub(crate) result: CloseResult,
    pub(crate) args: Option<Vec<Value>>,
    pub(crate) owner_closed: bool,
}

struct ClientEnv {
    own: bsl_testhost::StandEnv,
    clock: Arc<dyn bsl_vm::SessionEnv>,
}

impl bsl_vm::SessionEnv for ClientEnv {
    fn locale(&self) -> &str {
        self.own.locale()
    }
    fn ib_locale(&self) -> &str {
        self.own.ib_locale()
    }
    fn collation(&self) -> &dyn bsl_prim::Collation {
        self.own.collation()
    }
    fn interface_language(&self) -> bsl_vm::Lang {
        self.own.interface_language()
    }
    fn presentation_language(&self) -> bsl_vm::Lang {
        self.own.presentation_language()
    }
    fn config_language(&self) -> &str {
        self.own.config_language()
    }
    fn ib_regional_settings(&self) -> Option<Arc<bsl_vm::IbRegionalSettings>> {
        self.own.ib_regional_settings()
    }
    fn time_zone(&self) -> &str {
        self.own.time_zone()
    }
    fn now_utc(&self) -> bsl_prim::BslDate {
        self.clock.now_utc()
    }
    fn compat(&self) -> bsl_prim::CompatMode {
        self.own.compat()
    }
    fn code_pages(&self) -> [&str; 3] {
        self.own.code_pages()
    }
}

impl ClientState {
    pub(crate) fn give_write_params(&mut self, params: Option<WriteParams>) {
        self.write_params = params;
    }

    pub(crate) fn write_params(&mut self) -> Option<WriteParams> {
        self.write_params.take()
    }

    pub(crate) fn set_clock(&mut self, clock: Arc<dyn bsl_vm::SessionEnv>) {
        self.clock = Some(clock);
    }

    pub(crate) fn set_input_filter(&mut self, filter: super::live::InputFilter) {
        self.input_filter = Some(filter);
    }

    pub(crate) fn take_input_filter(&mut self) -> Option<super::live::InputFilter> {
        self.input_filter.take()
    }

    pub(crate) fn set_connection(&mut self, connection: String) {
        self.connection = connection;
    }

    pub(crate) fn take_clock(&mut self) -> Option<Arc<dyn bsl_vm::SessionEnv>> {
        self.clock.take()
    }

    pub(crate) fn new(start: StartMode, connection: String) -> ClientState {
        ClientState {
            start,
            connection,
            client_id: new_client_id(),
            ..ClientState::default()
        }
    }
}

fn new_client_id() -> [u8; 16] {
    let text: Vec<u16> = onec_client::session::new_cln_id().encode_utf16().collect();
    bsl_stdlib::values::parse_uuid(&text).unwrap_or([0; 16])
}

pub(crate) fn connection_of(url: &str) -> String {
    format!("ws=\"{}\";", url.trim_end_matches('/'))
}

impl ClientState {
    fn code(&mut self, session: &mut Session, run: &FormRun) -> Rc<Code> {
        let with_app = self.start != StartMode::Off;
        self.code
            .get_or_insert_with(|| Rc::new(client_code(session, run, with_app)))
            .clone()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Entry<'a> {
    Handler {
        command: &'a str,
        handler: &'a str,
    },
    Event(&'a onec_client::EventPlan),
    Open {
        handler: &'a str,
    },
    Item {
        item: &'a str,
        id: i64,
        handler: &'a str,
        click: Option<usize>,
    },
    Planner {
        item: &'a str,
        id: i64,
        attr: &'a str,
        handler: &'a str,
        command: planner::StandardCommand,
    },
    Start,
    Close(bool),
    BeforeWrite {
        handler: &'a str,
    },
    AfterWrite {
        handler: &'a str,
    },
    ErrorDisplay(&'a ErrorShown),
    Command(&'a CommandRun),
    Notify(&'a NotifyCall),
    NotifyModule(&'a NotifyCall),
    GlobalSearch(&'a str),
    HelpInit,
    HelpRefresh,
    IdleForm {
        handler: &'a str,
    },
    IdleGlobal {
        handler: &'a str,
    },
}

pub(crate) struct ErrorShown {
    pub(crate) description: String,
    pub(crate) module: String,
    pub(crate) line: u32,
}

pub(crate) struct CommandRun {
    pub(crate) module: String,
    pub(crate) text: String,
    pub(crate) handler: String,
    pub(crate) link: String,
    pub(crate) id: String,
    pub(crate) server: Vec<onec_client::ServerMethod>,
    pub(crate) param: Option<Value>,
}

const ERROR_HANDLER: &str = "ОбработкаОтображенияОшибки";

const START_HANDLERS: [&str; 2] = ["ПередНачаломРаботыСистемы", "ПриНачалеРаботыСистемы"];

fn compile_command(
    c: &CommandRun,
    names: &ClientNames,
) -> Result<Arc<bsl_compiler::CompiledModule>, (String, Option<u32>)> {
    let o = CompileOptions {
        module_name: &c.module,
        kind: ModuleKind::Command,
        context: ExecContext::ThinClient,
        compat: CompatMode::DontUse,
        catalog: platform_catalog::catalog(),
        app: names,
        extension: None,
    };
    let text = with_server_methods(&c.text, &c.server);
    bsl_compiler::compile(&SourceText::from_module_str(&c.module, &text), &o).map_err(|e| {
        (
            format!(
                "the module of the command does not compile: {}",
                e.render(bsl_compiler::Lang::Ru)
            ),
            Some(e.line),
        )
    })
}

pub(super) struct CommandObject {
    ty: TypeId,
    inst: Rc<RefCell<Option<bsl_vm::ModuleInstanceRef>>>,
}

impl CommandObject {
    pub(super) fn instance(&self) -> Option<bsl_vm::ModuleInstanceRef> {
        self.inst.borrow().clone()
    }
}

impl bsl_vm::HostObject for CommandObject {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn equals(&self, other: &dyn bsl_vm::HostObject) -> Option<bool> {
        other
            .as_any()
            .downcast_ref::<CommandObject>()
            .map(|o| Rc::ptr_eq(&self.inst, &o.inst))
    }
    fn presentation(&self, _ex: &mut Execution) -> bsl_vm::CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from("КомандаКомандногоИнтерфейса")))
    }
    fn find_member(&self, name: &str) -> Option<bsl_vm::MemberId> {
        let n = fold_name(name);
        if matches!(&*n, "этотобъект" | "thisobject") {
            return Some(bsl_vm::MemberId(0));
        }
        let guard = self.inst.borrow();
        let inst = guard.as_ref()?;
        let (idx, m) = inst.module().method(name)?;
        m.export.then(|| bsl_vm::MemberId(idx + 1))
    }
    fn member_kind(&self, m: bsl_vm::MemberId) -> Option<bsl_vm::MemberKind> {
        if m.0 == 0 {
            return Some(bsl_vm::MemberKind::Property {
                readable: true,
                writable: false,
            });
        }
        let guard = self.inst.borrow();
        let inst = guard.as_ref()?;
        let method = inst.module().methods.get((m.0 - 1) as usize)?;
        let min_args = u16::try_from(
            method
                .params
                .iter()
                .take_while(|p| p.default.is_none())
                .count(),
        )
        .unwrap_or(u16::MAX);
        let max_args = u16::try_from(method.params.len()).unwrap_or(u16::MAX);
        Some(bsl_vm::MemberKind::Method {
            is_function: method.kind == bsl_syntax::ast::MethodKind::Function,
            min_args,
            max_args: Some(max_args),
        })
    }
    fn get(&self, _ex: &mut Execution, m: bsl_vm::MemberId) -> bsl_vm::CallResult<bsl_vm::Value> {
        if m.0 == 0 {
            return Ok(bsl_vm::Value::Object(Rc::new(CommandObject {
                ty: self.ty,
                inst: Rc::clone(&self.inst),
            })));
        }
        Err(bsl_vm::HostError::text("Поле объекта не обнаружено", "Object field not found").into())
    }
    fn set(
        &self,
        _ex: &mut Execution,
        m: bsl_vm::MemberId,
        _v: bsl_vm::Value,
    ) -> bsl_vm::CallResult<()> {
        if m.0 == 0 {
            return Err(bsl_vm::HostError::text(
                "Поле объекта недоступно для записи",
                "Object field is read-only",
            )
            .into());
        }
        Err(bsl_vm::HostError::text("Поле объекта не обнаружено", "Object field not found").into())
    }
    fn call(
        &self,
        ex: &mut Execution,
        m: bsl_vm::MemberId,
        args: &mut [Arg],
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
        if m.0 == 0 {
            return Err(bsl_vm::HostError::text(
                "Метод объекта не обнаружен",
                "Object method not found",
            )
            .into());
        }
        let (inst, name) = {
            let guard = self.inst.borrow();
            let Some(inst) = guard.as_ref() else {
                return Err(bsl_vm::HostError::text(
                    "Метод объекта не обнаружен",
                    "Object method not found",
                )
                .into());
            };
            let Some(method) = inst.module().methods.get((m.0 - 1) as usize) else {
                return Err(bsl_vm::HostError::text(
                    "Метод объекта не обнаружен",
                    "Object method not found",
                )
                .into());
            };
            (inst.clone(), method.name.name.to_string())
        };
        ex.call(&inst, &name, args).map_err(bsl_vm::CallError::Exc)
    }
}

fn run_command(
    ex: &mut Execution,
    compiled: &Arc<bsl_compiler::CompiledModule>,
    c: &CommandRun,
    types: Types,
    form: &bsl_vm::ObjRef,
) -> Result<bsl_vm::Value, Exception> {
    let inst_slot: Rc<RefCell<Option<bsl_vm::ModuleInstanceRef>>> = Rc::new(RefCell::new(None));
    let cmd_obj: bsl_vm::ObjRef = Rc::new(CommandObject {
        ty: types.cmd_object,
        inst: Rc::clone(&inst_slot),
    });
    let inst = ex.instantiate(compiled, ModuleContext::Object(cmd_obj))?;
    *inst_slot.borrow_mut() = Some(inst.clone());
    let params = inst
        .module()
        .method(&c.handler)
        .map_or(0, |(_, m)| m.params.len());
    let param = c.param.as_ref().map_or(bsl_vm::Value::Undefined, |v| {
        values::to_vm(ex, v, types.server)
    });
    let mut args: Vec<Arg> = vec![
        Arg::Val(param),
        Arg::Val(bsl_vm::Value::Object(Rc::new(CommandParams {
            ty: types.cmd_params,
            window: types.window,
            link: c.link.clone(),
            source: c.param.is_some().then(|| form.clone()),
        }))),
    ];
    args.truncate(params);
    let r = ex.call(&inst, &c.handler, &mut args).and_then(|v| {
        queue::drain(ex)?;
        Ok(v)
    });
    *inst_slot.borrow_mut() = None;
    r
}

struct CommandParams {
    ty: TypeId,
    window: TypeId,
    link: String,
    source: Option<bsl_vm::ObjRef>,
}

const COMMAND_PARAMS: &[(&str, &str)] = &[
    ("Источник", "Source"),
    ("Уникальность", "Uniqueness"),
    ("Окно", "Window"),
    ("НавигационнаяСсылка", "URL"),
];

impl bsl_vm::HostObject for CommandParams {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<bsl_vm::MemberId>, Exception> {
        if self.source.is_some()
            && matches!(fold_name(name).as_str(), "навигационнаяссылка" | "url")
        {
            return Err(stop(
                ex,
                &format!(
                    "ПараметрыВыполненияКоманды.{name} of a command run from a form: not implemented (not observed)"
                ),
                false,
            ));
        }
        let n = fold_name(name);
        match COMMAND_PARAMS
            .iter()
            .position(|(ru, en)| fold_name(ru) == n || fold_name(en) == n)
        {
            Some(i) => Ok(Some(bsl_vm::MemberId(u32::try_from(i).unwrap_or(u32::MAX)))),
            None => Err(stop(
                ex,
                &format!(
                    "ПараметрыВыполненияКоманды.{name}: not supported on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, _: bsl_vm::MemberId) -> Option<bsl_vm::MemberKind> {
        Some(bsl_vm::MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _: &mut Execution, m: bsl_vm::MemberId) -> bsl_vm::CallResult<bsl_vm::Value> {
        Ok(match m.0 {
            0 => match &self.source {
                Some(form) => bsl_vm::Value::Object(form.clone()),
                None => bsl_vm::Value::Object(Rc::new(MainWindow { ty: self.window })),
            },
            1 => bsl_vm::Value::Bool(false),
            3 => bsl_vm::Value::from(self.link.as_str()),
            _ => bsl_vm::Value::Undefined,
        })
    }
    fn set(
        &self,
        ex: &mut Execution,
        _: bsl_vm::MemberId,
        _: bsl_vm::Value,
    ) -> bsl_vm::CallResult<()> {
        Err(bsl_vm::CallError::Exc(stop(
            ex,
            "ПараметрыВыполненияКоманды written: not implemented",
            false,
        )))
    }
    fn call(
        &self,
        ex: &mut Execution,
        _: bsl_vm::MemberId,
        _: &mut [Arg],
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
        Err(bsl_vm::CallError::Exc(stop(
            ex,
            "a method of ПараметрыВыполненияКоманды: not implemented",
            false,
        )))
    }
}

struct MainWindow {
    ty: TypeId,
}

const MAIN_WINDOW_ACTIVATE: bsl_vm::MemberId = bsl_vm::MemberId(0);

impl bsl_vm::HostObject for MainWindow {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<bsl_vm::MemberId>, Exception> {
        if matches!(
            bsl_prim::fold_name(name).as_ref(),
            "активизировать" | "activate"
        ) {
            return Ok(Some(MAIN_WINDOW_ACTIVATE));
        }
        Err(stop(
            ex,
            &format!(
                "ОкноКлиентскогоПриложения.{name}: not supported on this client (not implemented)"
            ),
            false,
        ))
    }
    fn member_kind(&self, m: bsl_vm::MemberId) -> Option<bsl_vm::MemberKind> {
        (m == MAIN_WINDOW_ACTIVATE).then_some(bsl_vm::MemberKind::Method {
            is_function: false,
            min_args: 0,
            max_args: Some(0),
        })
    }
    fn get(&self, ex: &mut Execution, _: bsl_vm::MemberId) -> bsl_vm::CallResult<bsl_vm::Value> {
        Err(bsl_vm::CallError::Exc(stop(
            ex,
            "a property of ОкноКлиентскогоПриложения: not implemented",
            false,
        )))
    }
    fn set(
        &self,
        ex: &mut Execution,
        _: bsl_vm::MemberId,
        _: bsl_vm::Value,
    ) -> bsl_vm::CallResult<()> {
        Err(bsl_vm::CallError::Exc(stop(
            ex,
            "ОкноКлиентскогоПриложения written: not implemented",
            false,
        )))
    }
    fn call(
        &self,
        ex: &mut Execution,
        m: bsl_vm::MemberId,
        _: &mut [Arg],
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
        if m == MAIN_WINDOW_ACTIVATE {
            return Ok(bsl_vm::Value::Undefined);
        }
        Err(bsl_vm::CallError::Exc(stop(
            ex,
            "a method of ОкноКлиентскогоПриложения: not implemented",
            false,
        )))
    }
}

fn compile_application(
    text: &str,
    names: &ClientNames,
) -> Result<Arc<bsl_compiler::CompiledModule>, (String, Option<u32>)> {
    let o = CompileOptions {
        module_name: names::APPLICATION_MODULE,
        kind: ModuleKind::ManagedApplication,
        context: ExecContext::ThinClient,
        compat: CompatMode::DontUse,
        catalog: platform_catalog::catalog(),
        app: names,
        extension: None,
    };
    bsl_compiler::compile(
        &SourceText::from_module_str(names::APPLICATION_MODULE, text),
        &o,
    )
    .map_err(|e| {
        (
            format!(
                "the application module does not compile: {}",
                e.render(bsl_compiler::Lang::Ru)
            ),
            Some(e.line),
        )
    })
}

fn application_instance(
    ex: &mut Execution,
    state: &mut ClientState,
    code: &Code,
    names: &ClientNames,
) -> Result<Option<bsl_vm::ModuleInstanceRef>, Exception> {
    if let Some(i) = &state.app {
        return Ok(Some(i.clone()));
    }
    let Some(text) = &code.app_text else {
        return Ok(None);
    };
    let compiled = match compile_application(text, names) {
        Ok(c) => c,
        Err((t, _)) => return Err(stop(ex, &t, false)),
    };
    let inst = ex.instantiate(&compiled, ModuleContext::None)?;
    state.app = Some(inst.clone());
    if let Some(d) = host_data(ex) {
        d.app = Some(inst.clone());
    }
    Ok(Some(inst))
}

fn run_start(
    ex: &mut Execution,
    state: &mut ClientState,
    code: &Code,
    names: &ClientNames,
) -> Result<bsl_vm::Value, Exception> {
    let Some(inst) = application_instance(ex, state, code, names)? else {
        return Ok(bsl_vm::Value::Undefined);
    };
    for handler in START_HANDLERS {
        let Some((_, m)) = inst.module().method(handler) else {
            continue;
        };
        let refuse = bsl_vm::Place::temp(bsl_vm::Value::Bool(false));
        let mut args: Vec<Arg> = (0..m.params.len().min(1))
            .map(|_| Arg::Place(refuse.clone()))
            .collect();
        ex.call(&inst, handler, &mut args)?;
        queue::drain(ex)?;
        if matches!(refuse.get(ex)?, bsl_vm::Value::Bool(true)) {
            let t = format!(
                "{handler}: Отказ = Истина (the configuration refused the start of the client)"
            );
            return Err(stop(ex, &t, false));
        }
    }
    Ok(bsl_vm::Value::Undefined)
}

fn run_error_display(
    ex: &mut Execution,
    state: &mut ClientState,
    code: &Code,
    names: &ClientNames,
    shown: &ErrorShown,
) -> Result<bsl_vm::Value, Exception> {
    let Some(inst) = application_instance(ex, state, code, names)? else {
        return Ok(bsl_vm::Value::Undefined);
    };
    let Some((_, m)) = inst.module().method(ERROR_HANDLER) else {
        return Ok(bsl_vm::Value::Undefined);
    };
    let mut info = bsl_vm::ErrorInfo::new(
        bsl_vm::Str::from(shown.description.as_str()),
        bsl_vm::CategorySet::of(&[bsl_vm::Category::AllErrors]),
    );
    info.module_name = bsl_vm::Str::from(shown.module.as_str());
    info.line = shown.line;
    let end = bsl_vm::Place::temp(bsl_vm::Value::Bool(false));
    let standard = bsl_vm::Place::temp(bsl_vm::Value::Bool(true));
    let mut args: Vec<Arg> = vec![
        Arg::Val(bsl_vm::error_info_value(Rc::new(info))),
        Arg::Place(end.clone()),
        Arg::Place(standard.clone()),
    ];
    args.truncate(m.params.len());
    ex.call(&inst, ERROR_HANDLER, &mut args)?;
    queue::drain(ex)?;
    if matches!(end.get(ex)?, bsl_vm::Value::Bool(true)) {
        let t = format!(
            "{ERROR_HANDLER}: ТребуетсяЗавершениеСеанса = Истина is not implemented in the replica"
        );
        return Err(stop(ex, &t, false));
    }
    if matches!(standard.get(ex)?, bsl_vm::Value::Bool(false)) {
        let t = format!(
            "{ERROR_HANDLER}: СтандартнаяОбработка = Ложь is not implemented in the replica"
        );
        return Err(stop(ex, &t, false));
    }
    Ok(bsl_vm::Value::Undefined)
}

fn run_global_search(
    ex: &mut Execution,
    state: &mut ClientState,
    code: &Code,
    names: &ClientNames,
    bridge: &Rc<RefCell<Bridge>>,
    text: &str,
    server: TypeId,
) -> Result<bsl_vm::Value, Exception> {
    let refuse = |ex: &mut Execution, what: &str| {
        let t = format!("the global search: {what} is not implemented in the replica");
        stop(ex, &t, false)
    };
    let Some(inst) = application_instance(ex, state, code, names)? else {
        return Err(refuse(ex, "a configuration without an application module"));
    };
    for h in [gsearch::ON_SEARCH, gsearch::ON_CHOICE] {
        if inst.module().method(h).is_none() {
            return Err(refuse(ex, &format!("an application module without {h}")));
        }
    }
    let plan = bsl_vm::Place::temp(bsl_vm::Value::Object(gsearch::kept_plan_copy(ex)));
    let params = inst
        .module()
        .method(gsearch::ON_SEARCH)
        .map_or(0, |(_, m)| m.params.len());
    let mut args: Vec<Arg> = vec![
        Arg::Val(bsl_vm::Value::from(text)),
        Arg::Place(plan.clone()),
    ];
    args.truncate(params);
    ex.call(&inst, gsearch::ON_SEARCH, &mut args)?;
    queue::drain(ex)?;
    let plan = plan.get(ex)?;
    let Some(plan) = gsearch::plan_of(&plan) else {
        return Err(refuse(ex, "a plan that is not ПланГлобальногоПоиска"));
    };
    let items = match gsearch::plan_items(plan, text) {
        Ok(items) => items,
        Err(why) => return Err(refuse(ex, why)),
    };
    let found = {
        let mut b = bridge.borrow_mut();
        b.session.global_search(text, &items)
    };
    let found = match found {
        Ok(f) => f,
        Err(onec_client::SessionError::Form(onec_client::FormError::Refused(t))) => {
            return Err(refuse(ex, &t));
        }
        Err(e) => {
            let t = format!("the global search: {e}");
            return Err(stop(ex, &t, true));
        }
    };
    let first = match gsearch::chosen(&found) {
        Ok(f) => f.clone(),
        Err(why) => return Err(refuse(ex, why)),
    };
    let item = gsearch::result_item(values::to_vm(ex, &first.value, server));
    let standard = bsl_vm::Place::temp(bsl_vm::Value::Bool(true));
    let params = inst
        .module()
        .method(gsearch::ON_CHOICE)
        .map_or(0, |(_, m)| m.params.len());
    let mut args: Vec<Arg> = vec![Arg::Val(item), Arg::Place(standard.clone())];
    args.truncate(params);
    ex.call(&inst, gsearch::ON_CHOICE, &mut args)?;
    queue::drain(ex)?;
    if !matches!(standard.get(ex)?, bsl_vm::Value::Bool(false)) {
        return Err(refuse(ex, "the standard processing of the chosen result"));
    }
    Ok(bsl_vm::Value::Undefined)
}

pub(crate) fn global_search_live(
    session: Session,
    text: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Result<(), String>) {
    let Some(run) = state.detached.as_ref().map(FormRun::detached_like) else {
        return (
            session,
            Err("a global search before the start of the client: not implemented".into()),
        );
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, _, ran, _) = exec_handler(
        session,
        run,
        Vec::new(),
        Entry::GlobalSearch(text),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    let result = match &ran.outcome {
        ClientOutcome::Done => Ok(()),
        other => Err(outcome_text(other)),
    };
    (session, result)
}

type Handled = (Session, FormRun, ClientRun, Vec<(String, Value)>);

pub(crate) struct Dialogs {
    answers: ui::Answers,
    taken: usize,
}

#[allow(clippy::too_many_arguments)]
fn exec_handler(
    mut session: Session,
    run: FormRun,
    initial: Vec<(String, Value)>,
    entry: Entry,
    dialogs: &mut Dialogs,
    in_form: Vec<ui::InFormStep>,
    idle: &IdleOptions,
    state: &mut ClientState,
    coverage: Option<Arc<bsl_vm::CoverageSink>>,
) -> Handled {
    let code = state.code(&mut session, &run);
    let new_row = std::mem::take(&mut state.new_row);
    let edit_cancel = std::mem::take(&mut state.edit_cancel);
    let dropped = state.drop.take();
    let unreached = match entry {
        Entry::Event(p) if p.event_en == Some("Selection") => state
            .input_filter
            .as_ref()
            .map(|f| f(&run.snapshot()))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    state.drag_standard = None;
    let mut notify_context = match entry {
        Entry::Notify(_) | Entry::NotifyModule(_) => state.notify_context.take(),
        _ => None,
    };
    let (command, handler) = match entry {
        Entry::Handler { command, handler } => (command, handler.to_string()),
        Entry::Notify(n) | Entry::NotifyModule(n) => ("", n.notify.procedure.clone()),
        Entry::Event(p) => ("", p.handler.clone()),
        Entry::Open { handler } => ("", handler.to_string()),
        Entry::Item { item, handler, .. } | Entry::Planner { item, handler, .. } => {
            (item, handler.to_string())
        }
        Entry::Start => ("", START_HANDLERS.join(", ")),
        Entry::Close(_) => ("", "ПередЗакрытием".to_string()),
        Entry::BeforeWrite { handler } | Entry::AfterWrite { handler } => ("", handler.to_string()),
        Entry::ErrorDisplay(_) => ("", ERROR_HANDLER.to_string()),
        Entry::GlobalSearch(_) => ("", gsearch::ON_SEARCH.to_string()),
        Entry::Command(c) => ("", c.handler.clone()),
        Entry::HelpInit => ("", "Init".to_string()),
        Entry::HelpRefresh => ("", "Refresh".to_string()),
        Entry::IdleForm { handler } | Entry::IdleGlobal { handler } => ("", handler.to_string()),
    };
    let handler = handler.as_str();
    let event = match entry {
        Entry::Event(p) => Some(p.target.clone()),
        _ => None,
    };
    let names = match entry {
        Entry::Handler { .. }
        | Entry::Notify(_)
        | Entry::Open { .. }
        | Entry::Event(_)
        | Entry::Item { .. }
        | Entry::Planner { .. }
        | Entry::Close(_)
        | Entry::BeforeWrite { .. }
        | Entry::AfterWrite { .. }
        | Entry::HelpInit
        | Entry::HelpRefresh
        | Entry::IdleForm { .. } => {
            ClientNames::new(&run, code.exports.clone(), code.app_vars.clone())
        }
        Entry::Start
        | Entry::ErrorDisplay(_)
        | Entry::GlobalSearch(_)
        | Entry::IdleGlobal { .. }
        | Entry::NotifyModule(_) => {
            ClientNames::application(&run, code.exports.clone(), code.app_vars.clone())
        }
        Entry::Command(c) => {
            ClientNames::command(&run, &c.module, code.exports.clone(), code.app_vars.clone())
        }
    };
    let globals: Vec<String> = names
        .commons()
        .filter(|m| m.global)
        .map(|m| m.full.clone())
        .collect();
    let module = names.form_module().to_string();
    let compiled = match (entry, run.client_module(), &code.app_text) {
        (Entry::Command(c), _, _) => compile_command(c, &names),
        (
            Entry::Start
            | Entry::ErrorDisplay(_)
            | Entry::GlobalSearch(_)
            | Entry::IdleGlobal { .. }
            | Entry::NotifyModule(_),
            _,
            Some(text),
        ) => compile_application(text, &names),
        (Entry::IdleGlobal { .. } | Entry::NotifyModule(_), _, None) => {
            compile_application("", &names)
        }
        (Entry::Start | Entry::ErrorDisplay(_) | Entry::GlobalSearch(_), _, None) => {
            let done = ClientRun {
                command: String::new(),
                event: None,
                handler: handler.to_string(),
                events: Vec::new(),
                pending: Vec::new(),
                outcome: ClientOutcome::Done,
                forms: Vec::new(),
            };
            return (session, run, done, initial);
        }
        (
            Entry::Handler { .. }
            | Entry::Notify(_)
            | Entry::Open { .. }
            | Entry::Event(_)
            | Entry::Item { .. }
            | Entry::Planner { .. }
            | Entry::Close(_)
            | Entry::BeforeWrite { .. }
            | Entry::AfterWrite { .. }
            | Entry::HelpInit
            | Entry::HelpRefresh
            | Entry::IdleForm { .. },
            Some(text),
            _,
        ) => compile_form(
            &with_server_methods(text, &run.view().methods),
            &module,
            &names,
        ),
        (Entry::Close(_), None, _) => compile_form(
            &with_server_methods("", &run.view().methods),
            &module,
            &names,
        ),
        (
            Entry::Handler { .. }
            | Entry::Notify(_)
            | Entry::Open { .. }
            | Entry::Event(_)
            | Entry::Item { .. }
            | Entry::Planner { .. }
            | Entry::BeforeWrite { .. }
            | Entry::AfterWrite { .. }
            | Entry::HelpInit
            | Entry::HelpRefresh
            | Entry::IdleForm { .. },
            None,
            _,
        ) => Err((
            "the client module of the form was not read".to_string(),
            None,
        )),
    };
    let refused = |text: String, line: Option<u32>| ClientRun {
        command: command.to_string(),
        event: event.clone(),
        handler: handler.to_string(),
        events: Vec::new(),
        pending: Vec::new(),
        outcome: ClientOutcome::Refused {
            text,
            module: Some(module.clone()),
            line,
        },
        forms: Vec::new(),
    };
    let compiled = match compiled {
        Ok(c) => c,
        Err((text, line)) => return (session, run, refused(text, line), initial),
    };
    let is_form_entry = !matches!(
        entry,
        Entry::Start
            | Entry::ErrorDisplay(_)
            | Entry::GlobalSearch(_)
            | Entry::Command(_)
            | Entry::IdleGlobal { .. }
            | Entry::NotifyModule(_)
    );
    let ext_compiled = if is_form_entry && !run.ext_modules().is_empty() {
        match compile_ext_forms(&run, &names) {
            Ok(v) => v,
            Err((text, line)) => return (session, run, refused(text, line), initial),
        }
    } else {
        Vec::new()
    };
    let find_compiled = |name: &str| -> Option<&Arc<bsl_compiler::CompiledModule>> {
        ext_compiled
            .iter()
            .rev()
            .find(|c| c.method(name).is_some())
            .or_else(|| compiled.method(name).map(|_| &compiled))
    };
    if is_form_entry {
        state.form_exports.insert(
            run.instance_id().to_string(),
            exports_of_compiled(&compiled),
        );
    }
    let open_chain = matches!(entry, Entry::Open { .. })
        .then(|| {
            run.form_event_chain(onec_client::FormEvent::OnOpen)
                .cloned()
        })
        .flatten();
    if matches!(entry, Entry::Open { .. }) {
        let any_defined = match &open_chain {
            Some(chain) => chain
                .handler_names()
                .into_iter()
                .any(|h| find_compiled(h).is_some()),
            None => find_compiled(handler).is_some(),
        };
        if !any_defined {
            let done = ClientRun {
                command: command.to_string(),
                event: event.clone(),
                handler: handler.to_string(),
                events: Vec::new(),
                pending: Vec::new(),
                outcome: ClientOutcome::Done,
                forms: Vec::new(),
            };
            return (session, run, done, initial);
        }
    }
    let app_names = ClientNames::application(&run, code.exports.clone(), code.app_vars.clone());
    let (reg, types, ref_types) = registry(&run.ref_type_names());
    let host = Arc::new(host::ClientHost::new(names));
    let rt = Runtime::new(platform_catalog::catalog(), reg, host.clone());
    let command_chain = match entry {
        Entry::Handler { command: cmd, .. } => run.command_chain(cmd).cloned(),
        _ => None,
    };
    let checked: Vec<&str> = match entry {
        Entry::Handler { .. } => match &command_chain {
            Some(c) if !c.is_empty() => c.handler_names(),
            _ => vec![handler],
        },
        Entry::Open { .. } => match &open_chain {
            Some(c) if !c.is_empty() => c.handler_names(),
            _ => vec![handler],
        },
        Entry::Event(p) if !p.chain.is_empty() => p.chain.handler_names(),
        Entry::Notify(_)
        | Entry::Event(_)
        | Entry::Item { .. }
        | Entry::BeforeWrite { .. }
        | Entry::AfterWrite { .. }
        | Entry::HelpInit
        | Entry::HelpRefresh
        | Entry::IdleForm { .. } => vec![handler],
        Entry::Planner { .. } if handler.is_empty() => Vec::new(),
        Entry::Planner { .. } => vec![handler],
        Entry::Start => START_HANDLERS.to_vec(),
        Entry::Command(c) => vec![c.handler.as_str()],
        Entry::Close(_) | Entry::IdleGlobal { .. } | Entry::NotifyModule(_) => Vec::new(),
        Entry::ErrorDisplay(_) => vec![ERROR_HANDLER],
        Entry::GlobalSearch(_) => vec![gsearch::ON_SEARCH, gsearch::ON_CHOICE],
    };
    for h in checked {
        let target_mod = find_compiled(h).unwrap_or(&compiled);
        if let Some((text, line)) = check::first_unsupported(&rt, target_mod, host.names(), h) {
            return (session, run, refused(text, line), initial);
        }
    }
    let owned = state.owned.iter().any(|id| id == run.instance_id());
    let opening_id = run.instance_id().to_string();
    let kept_vars = state.form_vars.get(&opening_id).cloned();
    let owner_lost = owned && state.run_owner.is_none();
    let owner_form = state.run_owner.clone().filter(|_| owned);
    let command_id = match entry {
        Entry::Command(c) => Some(c.id.clone()),
        _ => None,
    };
    let bridge: Shared = Rc::new(RefCell::new(Bridge {
        session,
        run,
        command: command.to_string(),
        command_id,
        pending: initial,
        events: Vec::new(),
        running: Vec::new(),
        form_outputs: Vec::new(),
        stop: None,
        members: Vec::new(),
        items: items::ItemsHost::default(),
        ui: ui::Ui {
            answers: std::mem::take(&mut dialogs.answers),
            taken: dialogs.taken,
            in_form,
            ..ui::Ui::default()
        },
        main_closed: false,
        choice_cancelled: false,
        edit_end_refused: false,
        drag_standard: None,
        file_dialog: None,
        main_result: CloseResult::Undefined,
        context_forms: Vec::new(),
        host_forms: Vec::new(),
        chosen: None,
        owner_lost,
        owner_form,
        owner_calls: Vec::new(),
    }));
    let own = bsl_testhost::StandEnv::bench_default().with_time_zone(&ui::client_time_zone());
    let env: Arc<dyn bsl_vm::SessionEnv> = match &state.clock {
        Some(clock) => Arc::new(ClientEnv {
            own,
            clock: clock.clone(),
        }),
        None => Arc::new(own),
    };
    let mut windowed: Vec<(bool, bool, Owner, Option<CloseNotify>, CodeWindowMode)> = Vec::new();
    let mut host_meta: Vec<(usize, usize, bool, Option<ClientOutcome>)> = Vec::new();
    let result = {
        let mut ex = rt.execution(
            env,
            ExecOptions {
                coverage,
                ..ExecOptions::default()
            },
        );
        ex.set_client_reuse(true);
        ex.attach_reuse(std::mem::take(&mut state.reuse));
        let form = form::form_value(Rc::downgrade(&bridge), types, 0, opening_id.clone());
        let queue = if state.persist_idle {
            let mut queue = queue::Queue::new_persisted(
                idle.clone(),
                std::mem::take(&mut state.idle_handlers),
                state.idle_seq,
            );
            queue.keep_late(std::mem::take(&mut state.late_notifications));
            queue
        } else {
            queue::Queue::new(idle.clone())
        };
        let host_form_vars = if matches!(entry, Entry::IdleGlobal { .. }) {
            state.form_vars.clone()
        } else {
            Default::default()
        };
        let common_instances = std::mem::take(&mut state.common_instances);
        let instances: Vec<(u32, bsl_vm::ModuleInstanceRef)> = common_instances
            .iter()
            .filter_map(|(code, inst)| host.module_ref_by_code(code).map(|idx| (idx, inst.clone())))
            .collect();
        ex.set_host_data(Box::new(HostData {
            bridge: bridge.clone(),
            home_forms: state.home_forms.clone(),
            windows: state.windows.clone(),
            instances,
            common_instances,
            forms: Vec::new(),
            form_ext_instances: Vec::new(),
            ui_forms: Vec::new(),
            main: bsl_vm::Value::Object(form.clone()),
            code: code.clone(),
            app: state.app.clone(),
            server_reuse: std::mem::take(&mut state.server_reuse),
            attr_values: Vec::new(),
            server_errors: std::cell::RefCell::new(std::mem::take(&mut state.server_errors)),
            write_params: state.write_params.take(),
            item_values: Vec::new(),
            planners: std::mem::take(&mut state.planners),
            form_unique_keys: std::mem::take(&mut state.form_unique_keys),
            lists_changed: std::mem::take(&mut state.lists_changed),
            form_add_props_override: std::mem::take(&mut state.form_add_props_override),
            notification_handlers: std::mem::take(&mut state.notification_handlers),
            global_notify: std::mem::take(&mut state.global_notify),
            global_search_plan: state.global_search_plan.take(),
            field_doms: std::mem::take(&mut state.field_doms),
            help_topics: std::mem::take(&mut state.help_topics),
            connection: state.connection.clone(),
            client_id: state.client_id,
            app_title: std::mem::take(&mut state.app_title),
            short_title: std::mem::take(&mut state.short_title),
            interface_refreshed: false,
            compiled: std::mem::take(&mut state.compiled),
            types,
            queue,
            globals,
            clear_rows: state.clear_rows.take(),
            ref_types,
            open_fids: state.open_fids.clone(),
            host_form_vars,
            host_form_body: Vec::new(),
            module_body: Vec::new(),
            vars_restored: true,
        }));
        let r = match entry {
            Entry::Start => run_start(&mut ex, state, &code, &app_names),
            Entry::IdleGlobal { handler } => {
                for (live_k, live) in std::mem::take(&mut state.host_open_forms) {
                    let fid = live.run.instance_id().to_string();
                    let name = live
                        .run
                        .view()
                        .names
                        .last()
                        .cloned()
                        .unwrap_or_else(|| live.run.form_id().to_string());
                    let bk = {
                        let mut bb = bridge.borrow_mut();
                        bb.ui.forms.push(ui::Opened {
                            run: live.run,
                            name,
                            pending: live.pending,
                            open: live.shown,
                            closed: false,
                        });
                        let bk = bb.ui.forms.len();
                        bb.host_forms.push((bk, live_k, fid.clone()));
                        bk
                    };
                    host_meta.push((bk, live_k, live.shown, live.failed));
                    let obj = bsl_vm::Value::Object(form::form_value(
                        Rc::downgrade(&bridge),
                        types,
                        bk,
                        fid,
                    ));
                    if let Some(d) = host_data(&mut ex) {
                        d.ui_forms.push(windows::FormVm {
                            object: obj,
                            owner: bsl_vm::Value::Undefined,
                            key: bsl_vm::Value::Undefined,
                            mode: bsl_vm::Value::Undefined,
                            on_close: bsl_vm::Value::Undefined,
                            close_on_choice: true,
                            result: None,
                        });
                    }
                }
                application_instance(&mut ex, state, &code, &app_names).and_then(|_| {
                    if !handler.is_empty() {
                        queue::run_global_procedure(&mut ex, handler)?;
                    }
                    queue::drain(&mut ex)?;
                    Ok(bsl_vm::Value::Undefined)
                })
            }
            Entry::Close(all) => ex
                .instantiate(&compiled, ModuleContext::Form(form.clone()))
                .and_then(|inst| {
                    if let Some(d) = host_data(&mut ex) {
                        d.forms.push((0, inst.clone()));
                    }
                    instantiate_ext_forms(&mut ex, 0, &ext_compiled, form)?;
                    restore_module_vars(&mut ex, &inst, kept_vars.as_deref(), types)?;
                    let closed = match windows::close_by_user(&mut ex, all) {
                        Ok(c) => c,
                        Err(bsl_vm::CallError::Exc(e)) => return Err(e),
                        Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
                    };
                    queue::drain(&mut ex)?;
                    Ok(bsl_vm::Value::Bool(closed))
                }),
            Entry::BeforeWrite { .. } => ex
                .instantiate(&compiled, ModuleContext::Form(form.clone()))
                .and_then(|inst| {
                    if let Some(d) = host_data(&mut ex) {
                        d.forms.push((0, inst.clone()));
                    }
                    instantiate_ext_forms(&mut ex, 0, &ext_compiled, form)?;
                    restore_module_vars(&mut ex, &inst, kept_vars.as_deref(), types)?;
                    let refused = match windows::before_write(&mut ex) {
                        Ok(c) => c,
                        Err(bsl_vm::CallError::Exc(e)) => return Err(e),
                        Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
                    };
                    queue::drain(&mut ex)?;
                    Ok(bsl_vm::Value::Bool(refused))
                }),
            Entry::AfterWrite { .. } => ex
                .instantiate(&compiled, ModuleContext::Form(form.clone()))
                .and_then(|inst| {
                    if let Some(d) = host_data(&mut ex) {
                        d.forms.push((0, inst.clone()));
                    }
                    instantiate_ext_forms(&mut ex, 0, &ext_compiled, form)?;
                    restore_module_vars(&mut ex, &inst, kept_vars.as_deref(), types)?;
                    match windows::after_write(&mut ex) {
                        Ok(()) => {}
                        Err(bsl_vm::CallError::Exc(e)) => return Err(e),
                        Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
                    }
                    queue::drain(&mut ex)?;
                    Ok(bsl_vm::Value::Undefined)
                }),
            Entry::ErrorDisplay(shown) => {
                run_error_display(&mut ex, state, &code, &app_names, shown)
            }
            Entry::GlobalSearch(text) => {
                run_global_search(&mut ex, state, &code, &app_names, &bridge, text, types.server)
            }
            Entry::Command(c) => run_command(&mut ex, &compiled, c, types, &form),
            Entry::Notify(n) => ex
                .instantiate(&compiled, ModuleContext::Form(form))
                .and_then(|inst| {
                    if let Some(d) = host_data(&mut ex) {
                        d.forms.push((0, inst.clone()));
                    }
                    restore_module_vars(&mut ex, &inst, kept_vars.as_deref(), types)?;
                    if n.owner_closed {
                        bridge.borrow_mut().main_closed = true;
                    }
                    let result = n.result.to_vm(&ex, types.server);
                    let extra = match (&n.notify.extra, notify_context.take()) {
                        (NotifyExtra::Form, Some(closed)) => {
                            match windows::context_form(&mut ex, &bridge, closed) {
                                Ok(v) => v,
                                Err(bsl_vm::CallError::Exc(e)) => return Err(e),
                                Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
                            }
                        }
                        (NotifyExtra::Form, None) => bsl_vm::Value::Undefined,
                        (NotifyExtra::Vm(v), _) => v.clone(),
                    };
                    if let Some(given) = &n.args {
                        if !inst.module().method(handler).is_some_and(|(_, m)| m.export) {
                            let t = format!(
                                "ВладелецФормы.{handler}: not an exported procedure of the form of the owner"
                            );
                            return Err(ex.error(bsl_vm::HostError::text(&t, &t)));
                        }
                        let mut args: Vec<Arg> = given
                            .iter()
                            .map(|v| Arg::Val(values::to_vm(&ex, v, types.server)))
                            .collect();
                        let v = ex.call(&inst, handler, &mut args)?;
                        queue::drain(&mut ex)?;
                        return Ok(v);
                    }
                    let params = inst
                        .module()
                        .method(handler)
                        .map_or(0, |(_, m)| m.params.len());
                    let mut args: Vec<Arg> =
                        [result, extra].into_iter().take(params).map(Arg::Val).collect();
                    let v = ex.call(&inst, handler, &mut args)?;
                    queue::drain(&mut ex)?;
                    Ok(v)
                }),
            Entry::NotifyModule(n) => {
                application_instance(&mut ex, state, &code, &app_names).and_then(|_| {
                    let result = n.result.to_vm(&ex, types.server);
                    let extra = match (&n.notify.extra, notify_context.take()) {
                        (NotifyExtra::Form, Some(closed)) => {
                            match windows::context_form(&mut ex, &bridge, closed) {
                                Ok(v) => v,
                                Err(bsl_vm::CallError::Exc(e)) => return Err(e),
                                Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
                            }
                        }
                        (NotifyExtra::Form, None) => bsl_vm::Value::Undefined,
                        (NotifyExtra::Vm(v), _) => v.clone(),
                    };
                    let CloseNotifyTarget::Module(module) = &n.notify.target else {
                        return Ok(bsl_vm::Value::Undefined);
                    };
                    let inst = notify::instance_of(&mut ex, module);
                    let params = inst.as_ref().map_or(2, |i| {
                        i.module()
                            .method(handler)
                            .map_or(2, |(_, m)| m.params.len())
                    });
                    let mut args: Vec<Arg> =
                        [result, extra].into_iter().take(params).map(Arg::Val).collect();
                    let v = match inst {
                        Some(i) => ex.call(&i, handler, &mut args)?,
                        None => ex.call_method(module, handler, &mut args, false)?,
                    };
                    queue::drain(&mut ex)?;
                    Ok(v)
                })
            }
            Entry::Handler { .. }
            | Entry::Open { .. }
            | Entry::Event(_)
            | Entry::Item { .. }
            | Entry::Planner { .. }
            | Entry::HelpInit
            | Entry::HelpRefresh
            | Entry::IdleForm { .. } => ex
                .instantiate(&compiled, ModuleContext::Form(form.clone()))
                .and_then(|inst| {
                    if let Some(d) = host_data(&mut ex) {
                        d.forms.push((0, inst.clone()));
                    }
                    instantiate_ext_forms(&mut ex, 0, &ext_compiled, form)?;
                    restore_module_vars(&mut ex, &inst, kept_vars.as_deref(), types)?;
                    if let Entry::Planner {
                        id, attr, command, ..
                    } = entry
                    {
                        let item = items::item_value(&Rc::downgrade(&bridge), 0, types, id);
                        let main =
                            host_data(&mut ex).map_or(bsl_vm::Value::Undefined, |d| d.main.clone());
                        let v = planner::standard_command(
                            &mut ex, &inst, &main, attr, item, handler, command,
                        )?;
                        queue::drain(&mut ex)?;
                        return Ok(v);
                    }
                    let active_chain: Option<onec_client::FormEventChain> = match entry {
                        Entry::Open { .. } => open_chain.clone(),
                        Entry::Handler { .. } => command_chain.clone(),
                        Entry::Event(p) if !p.chain.is_empty() => Some(p.chain.clone()),
                        _ => None,
                    };
                    let params = match &active_chain {
                        Some(chain) if !chain.is_empty() => chain
                            .handler_names()
                            .into_iter()
                            .filter_map(|h| {
                                resolve_form_handler(&mut ex, 0, h)
                                    .and_then(|i| i.module().method(h).map(|(_, m)| m.params.len()))
                            })
                            .max()
                            .unwrap_or(0),
                        _ => resolve_form_handler(&mut ex, 0, handler)
                            .and_then(|i| i.module().method(handler).map(|(_, m)| m.params.len()))
                            .unwrap_or(0),
                    };
                    let cancel = bsl_vm::Place::temp(bsl_vm::Value::Bool(false));
                    let standard = bsl_vm::Place::temp(bsl_vm::Value::Bool(true));
                    let opening = matches!(entry, Entry::Open { .. });
                    let mut args: Vec<Arg> = if let Entry::Event(p) = entry {
                        let weak = Rc::downgrade(&bridge);
                        let of =
                            |page: Option<i64>| match page.or(p.item.as_ref().map(|(id, _)| *id)) {
                                Some(id) => items::item_value(&weak, 0, types, id),
                                None => bsl_vm::Value::Undefined,
                            };
                        let page = p.page.as_ref().map(|(id, _)| *id);
                        let row = p
                            .item
                            .as_ref()
                            .and_then(|(id, _)| {
                                bridge.borrow().run.current().table(*id).and_then(|t| t.row.clone())
                            })
                            .map_or(bsl_vm::Value::Undefined, |v| {
                                values::to_vm(&ex, &v, types.server)
                            });
                        match event::args_of(p.event_en, params, &of, page, p.text.as_deref(), &row) {
                            Ok(mut a) if p.event_en == Some("OnStartEdit") && new_row => {
                                if let Some(x) = a.get_mut(1) {
                                    *x = Arg::Place(bsl_vm::Place::temp(bsl_vm::Value::Bool(true)));
                                }
                                a
                            }
                            Ok(mut a)
                                if matches!(p.event_en, Some("BeforeEditEnd" | "OnEditEnd"))
                                    && (new_row || edit_cancel) =>
                            {
                                if new_row && let Some(x) = a.get_mut(1) {
                                    *x = Arg::Place(bsl_vm::Place::temp(bsl_vm::Value::Bool(true)));
                                }
                                if edit_cancel && let Some(x) = a.get_mut(2) {
                                    *x = Arg::Place(bsl_vm::Place::temp(bsl_vm::Value::Bool(true)));
                                }
                                a
                            }
                            Ok(mut a) if p.event_en == Some("Selection") => {
                                let table = p.item.as_ref().map(|(id, _)| *id);
                                let field = table
                                    .map(|t| selection_field(&bridge.borrow().run, t, &unreached));
                                match field {
                                    Some(Err(t)) => {
                                        return Err(stop_with(
                                            &mut ex,
                                            &format!("{handler}: {t}"),
                                            StopKind::Refused,
                                        ));
                                    }
                                    Some(Ok(Some(id))) => {
                                        if let Some(x) = a.get_mut(2) {
                                            *x = Arg::Place(bsl_vm::Place::temp(of(Some(id))));
                                        }
                                    }
                                    _ => {}
                                }
                                a
                            }
                            Ok(mut a) if matches!(p.event_en, Some("DragCheck" | "Drag")) => {
                                let Some(paths) = dropped.as_deref() else {
                                    return Err(stop_with(
                                        &mut ex,
                                        &format!("{handler}: a drag of other than files of the client is not implemented"),
                                        StopKind::Refused,
                                    ));
                                };
                                let drag = match files::drag_params(&mut ex, paths) {
                                    Ok(v) => v,
                                    Err(bsl_vm::CallError::Exc(e)) => return Err(e),
                                    Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
                                };
                                if let Some(x) = a.get_mut(1) {
                                    *x = Arg::Place(bsl_vm::Place::temp(drag));
                                }
                                a
                            }
                            Ok(a) => a,
                            Err(t) => {
                                return Err(stop_with(
                                    &mut ex,
                                    &format!("{handler}: {t}"),
                                    StopKind::Refused,
                                ));
                            }
                        }
                    } else if opening {
                        (0..params.min(1))
                            .map(|_| Arg::Place(cancel.clone()))
                            .collect()
                    } else if let Entry::Item { id, click, .. } = entry {
                        let item = items::item_value(&Rc::downgrade(&bridge), 0, types, id);
                        match click {
                            None => (0..params.min(1)).map(|_| Arg::Val(item.clone())).collect(),
                            Some(anchor) => {
                                let data = items::click_data(&mut ex, &bridge, types, id, anchor)?;
                                vec![
                                    Arg::Val(item.clone()),
                                    Arg::Val(data),
                                    Arg::Place(standard.clone()),
                                ]
                                .into_iter()
                                .take(params)
                                .collect()
                            }
                        }
                    } else if matches!(entry, Entry::HelpInit) {
                        vec![Arg::Val(help::value(&Rc::downgrade(&bridge), types.help_ext))]
                    } else if matches!(entry, Entry::HelpRefresh | Entry::IdleForm { .. }) {
                        Vec::new()
                    } else {
                        (0..params.min(1))
                            .map(|_| {
                                Arg::Val(values::server_value(types.server, None, "КомандаФормы"))
                            })
                            .collect()
                    };
                    if let Entry::Item { .. } = entry {
                        clear_rows(&mut ex)?;
                    }
                    let v = match &active_chain {
                        Some(chain) if !chain.is_empty() => {
                            let cancel_idx = if opening {
                                Some(0)
                            } else if let Entry::Event(p) = entry {
                                match p.event_en {
                                    Some("BeforeAddRow") => Some(1),
                                    Some("BeforeEditEnd") => Some(3),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                            let std_idx = if let Entry::Event(p) = entry {
                                match p.event_en {
                                    Some("StartChoice" | "DragCheck" | "Drag") => Some(2),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                            call_form_chain(&mut ex, 0, chain, &mut args, cancel_idx, std_idx)?
                        }
                        _ => match resolve_form_handler(&mut ex, 0, handler) {
                            Some(target) => ex.call(&target, handler, &mut args)?,
                            None => ex.call(&inst, handler, &mut args)?,
                        },
                    };
                    if opening {
                        bridge.borrow_mut().run.view_mut().opening = false;
                    }
                    if let Entry::Item { click: Some(_), .. } = entry
                        && matches!(standard.temp_value(), Some(bsl_vm::Value::Bool(true)))
                    {
                        return Err(stop_with(
                            &mut ex,
                            &format!("{handler}: СтандартнаяОбработка = Истина (the field follows the link): not implemented"),
                            StopKind::Refused,
                        ));
                    }
                    if let Entry::Event(p) = entry
                        && p.event_en == Some("MultipleValuesAdd")
                    {
                        add_multiple_values(&mut ex, &bridge, p, &args)?;
                    }
                    if let Entry::Event(p) = entry
                        && p.event_en == Some("BeforeAddRow")
                        && !matches!(
                            args.get(1),
                            Some(Arg::Place(c)) if matches!(c.temp_value(), Some(bsl_vm::Value::Bool(true)))
                        )
                    {
                        return Err(stop_with(
                            &mut ex,
                            &format!("{handler}: ПередНачаломДобавления without Отказ adds the row: not implemented"),
                            StopKind::Refused,
                        ));
                    }
                    if let Entry::Event(p) = entry
                        && matches!(p.event_en, Some("DragCheck" | "Drag"))
                        && let Some(d) = host_data(&mut ex)
                    {
                        d.bridge.borrow_mut().drag_standard = Some(!matches!(
                            args.get(2),
                            Some(Arg::Place(c)) if matches!(c.temp_value(), Some(bsl_vm::Value::Bool(false)))
                        ));
                    }
                    if let Entry::Event(p) = entry
                        && p.event_en == Some("BeforeEditEnd")
                        && matches!(
                            args.get(3),
                            Some(Arg::Place(c)) if matches!(c.temp_value(), Some(bsl_vm::Value::Bool(true)))
                        )
                        && let Some(d) = host_data(&mut ex)
                    {
                        d.bridge.borrow_mut().edit_end_refused = true;
                    }
                    if let Entry::Event(p) = entry
                        && p.event_en == Some("StartChoice")
                        && matches!(
                            args.get(2),
                            Some(Arg::Place(c)) if matches!(c.temp_value(), Some(bsl_vm::Value::Bool(false)))
                        )
                        && let Some(d) = host_data(&mut ex)
                    {
                        d.bridge.borrow_mut().choice_cancelled = true;
                    }
                    if opening
                        && matches!(cancel.temp_value(), Some(bsl_vm::Value::Bool(true)))
                        && let Some(d) = host_data(&mut ex)
                    {
                        let mut b = d.bridge.borrow_mut();
                        b.main_closed = true;
                        let name = b.run.view().names.last().cloned().unwrap_or_default();
                        b.events.push(ClientEvent::Form {
                            what: "not shown".to_string(),
                            form: 0,
                            name,
                            detail: Some("Отказ in ПриОткрытии".to_string()),
                        });
                    }
                    queue::drain(&mut ex)?;
                    Ok(v)
                }),
        }
        .and_then(|v| match windows::run_in_form(&mut ex, None) {
            Ok(()) => queue::drain(&mut ex).map(|()| v),
            Err(bsl_vm::CallError::Exc(e)) => Err(e),
            Err(bsl_vm::CallError::Host(e)) => Err(ex.error(e)),
        });
        flush_messages(&mut ex);
        if matches!(entry, Entry::Open { .. }) && matches!(bridge.borrow().stop, Some(Stop::Waits))
        {
            let mut b = bridge.borrow_mut();
            let already = b.events.iter().any(
                |e| matches!(e, ClientEvent::Form { form: 0, what, .. } if what == "not shown"),
            );
            if !already {
                b.main_closed = true;
                let name = b.run.view().names.last().cloned().unwrap_or_default();
                b.events.push(ClientEvent::Form {
                    what: "not shown".to_string(),
                    form: 0,
                    name,
                    detail: Some("waits in ПриОткрытии".to_string()),
                });
            }
        }
        planner::kept_changes(&mut ex);
        form::collection_changes(&mut ex);
        form::period_changes(&mut ex);
        listvalue::sync_list_filters(&mut ex, &bridge);
        ex.drop_suspended();
        state.reuse = ex.detach_reuse();
        if let Some(d) = ex.take_host_data()
            && let Ok(mut d) = d.downcast::<HostData>()
        {
            let closed = bridge.borrow().main_closed
                || (matches!(entry, Entry::Close(_))
                    && matches!(&r, Ok(bsl_vm::Value::Bool(true))));
            if closed || opening_id.is_empty() {
                state.form_vars.remove(&opening_id);
            } else if d.vars_restored
                && let Some((_, inst)) = d.forms.iter().find(|(k, _)| *k == 0)
            {
                let vars =
                    keep_module_vars(&mut ex, inst, &d.module_body, d.types.dom, d.types.help_ext);
                state.form_vars.insert(opening_id.clone(), vars);
            }
            if state.persist_idle {
                state.notification_errors.extend(d.queue.take_failed());
                state.late_notifications = d.queue.take_late();
                let (kept_idle, next_seq) = d.queue.take_persisted();
                state.idle_handlers = kept_idle;
                state.idle_seq = next_seq;
            }
            {
                let bb = bridge.borrow();
                for (bk, body) in &d.host_form_body {
                    let fid = bb
                        .host_forms
                        .iter()
                        .find(|(k, _, _)| k == bk)
                        .map(|(_, _, fid)| fid.as_str())
                        .or_else(|| bb.ui.forms.get(bk - 1).map(|f| f.run.instance_id()));
                    if let Some(fid) = fid {
                        let fid = fid.to_string();
                        let fid = &fid;
                        let is_closed = bb.ui.forms.get(bk - 1).is_some_and(|f| f.closed);
                        if is_closed || fid.is_empty() {
                            state.form_vars.remove(fid);
                        } else if let Some((_, inst)) = d.forms.iter().find(|(k, _)| k == bk) {
                            let vars = keep_module_vars(
                                &mut ex,
                                inst,
                                body,
                                d.types.dom,
                                d.types.help_ext,
                            );
                            state.form_vars.insert(fid.clone(), vars);
                        }
                    }
                }
            }
            state.server_reuse = d.server_reuse;
            state.compiled = d.compiled;
            state.common_instances = d.common_instances;
            state.app_title = d.app_title;
            state.short_title = d.short_title;
            state.interface_refreshed |= d.interface_refreshed;
            state.planners = d.planners;
            state.server_errors = d.server_errors.into_inner();
            state.write_params = d.write_params;
            state.form_unique_keys = d.form_unique_keys;
            state.lists_changed = d.lists_changed;
            state.form_add_props_override = d.form_add_props_override;
            if closed || opening_id.is_empty() {
                state.form_unique_keys.remove(&opening_id);
                state
                    .form_add_props_override
                    .retain(|(fid, _), _| fid != &opening_id);
            }
            {
                let bb = bridge.borrow();
                for (i, f) in d.ui_forms.iter().enumerate() {
                    if let Some(opened) = bb.ui.forms.get(i)
                        && !matches!(f.key, bsl_vm::Value::Undefined)
                    {
                        let fid = opened.run.instance_id();
                        if !fid.is_empty() {
                            state
                                .form_unique_keys
                                .insert(fid.to_string(), f.key.clone());
                        }
                    }
                }
            }
            state.notification_handlers = d.notification_handlers;
            state.global_notify = d.global_notify;
            state.global_search_plan = d.global_search_plan;
            state.field_doms = d.field_doms;
            state.help_topics = d.help_topics;
            let same = |a: &bsl_vm::Value, b: &bsl_vm::Value| match (a, b) {
                (bsl_vm::Value::Object(x), bsl_vm::Value::Object(y)) => Rc::ptr_eq(x, y),
                _ => false,
            };
            let detached_main = matches!(
                entry,
                Entry::Start
                    | Entry::ErrorDisplay(_)
                    | Entry::GlobalSearch(_)
                    | Entry::Command(_)
                    | Entry::IdleGlobal { .. }
                    | Entry::NotifyModule(_)
            );
            windowed = d
                .ui_forms
                .iter()
                .map(|f| {
                    let owner = if matches!(f.owner, bsl_vm::Value::Undefined) {
                        Owner::Absent
                    } else if same(&f.owner, &d.main) {
                        Owner::Run
                    } else if let Some(j) =
                        d.ui_forms.iter().position(|o| same(&f.owner, &o.object))
                    {
                        Owner::Code(j)
                    } else if let Some(item) = f
                        .owner
                        .as_object()
                        .and_then(|o| o.as_any().downcast_ref::<items::ItemObject>())
                    {
                        match item.form_index() {
                            0 => Owner::Run,
                            k => Owner::Code(k - 1),
                        }
                    } else if f.owner.as_object().is_some_and(|o| {
                        o.as_any().is::<CommandObject>() || o.as_any().is::<MainWindow>()
                    }) {
                        Owner::Absent
                    } else {
                        Owner::Other
                    };
                    let notify =
                        close_notify(&mut ex, &f.on_close, &f.object, &d.main, detached_main);
                    let mode = code_window_mode(&f.mode);
                    (
                        (matches!(f.mode, bsl_vm::Value::Undefined)
                            || mode != CodeWindowMode::Default)
                            && notify.as_ref().is_none_or(Result::is_ok),
                        !matches!(owner, Owner::Absent | Owner::Other),
                        owner,
                        notify.and_then(Result::ok),
                        mode,
                    )
                })
                .collect();
        }
        r
    };
    drop(rt);
    drop(host);
    let mut b = match Rc::try_unwrap(bridge) {
        Ok(b) => b.into_inner(),
        Err(_) => unreachable_bridge(),
    };
    dialogs.answers = std::mem::take(&mut b.ui.answers);
    if let Some(v) = b.chosen.take() {
        state.chosen = Some(v);
    }
    state.closed_by_code = b.main_closed;
    state.choice_cancelled = b.choice_cancelled;
    state.edit_end_refused = b.edit_end_refused;
    state.drag_standard = b.drag_standard;
    state.file_dialog = b.file_dialog;
    state.closed_result = std::mem::take(&mut b.main_result);
    state.owner_calls.append(&mut b.owner_calls);
    dialogs.taken = b.ui.taken;
    let opened = std::mem::take(&mut b.ui.forms);
    let context_at = std::mem::take(&mut b.context_forms);
    let host_forms = std::mem::take(&mut b.host_forms);
    let is_host_or_ctx = |i: usize| {
        let bk = i + 1;
        context_at.contains(&bk) || host_forms.iter().any(|(k, _, _)| *k == bk)
    };
    let left = |i: usize, f: &ui::Opened| {
        let own_window = windowed.get(i).is_some_and(|w| w.0);
        (f.open && !f.closed, own_window)
    };
    let mut keep = state.keep_opened && result.is_ok() && b.stop.is_none();
    if keep
        && let Some(f) = opened
            .iter()
            .enumerate()
            .find(|(i, f)| !is_host_or_ctx(*i) && left(*i, f) == (true, false))
            .map(|(_, f)| f)
    {
        b.stop = Some(Stop::Refused {
            text: format!(
                "{}: a form the code opened with a callback of its close or a mode of its window and left open is \
                 not kept as a window (not observed on 1C)",
                f.name
            ),
            module: None,
            line: None,
        });
        keep = false;
    }
    let mut closing = Vec::new();
    let outputs = std::mem::take(&mut b.form_outputs);
    let mut taken: Vec<usize> = Vec::new();
    let base = state.kept.len();
    let mut kept_at: Vec<Option<usize>> = Vec::new();
    for (i, f) in opened.into_iter().enumerate() {
        if context_at.contains(&(i + 1)) {
            state.notify_context = Some(f.run);
            continue;
        }
        if let Some(&(_, live_k, _)) = host_forms.iter().find(|(bk, _, _)| *bk == i + 1) {
            let mut run = f.run;
            let own: Vec<usize> = outputs
                .iter()
                .filter(|(_, k)| *k == i + 1)
                .map(|(at, _)| *at)
                .collect();
            if !own.is_empty() {
                let events: Vec<ClientEvent> = own
                    .iter()
                    .filter_map(|at| b.events.get(*at).cloned())
                    .collect();
                taken.extend(own);
                let v = run.view_mut();
                v.clients.push(ClientRun {
                    command: String::new(),
                    event: None,
                    handler: String::new(),
                    events,
                    pending: Vec::new(),
                    outcome: ClientOutcome::Done,
                    forms: Vec::new(),
                });
                let at = v.clients.len() - 1;
                v.runs.push(Ran::Client(at));
            }
            let (shown, failed) = host_meta
                .iter_mut()
                .find(|(bk, _, _, _)| *bk == i + 1)
                .map(|(_, _, s, fl)| (*s, fl.take()))
                .unwrap_or((f.open, None));
            let modified = run.view().modified;
            state.host_open_forms.push((
                live_k,
                Live {
                    run,
                    pending: f.pending,
                    shown,
                    failed,
                    modified,
                },
            ));
            if f.closed {
                state.host_closed_indices.push(live_k);
            }
            continue;
        }
        if keep && left(i, &f) == (true, true) {
            if windowed.get(i).is_some_and(|w| w.1) {
                state.owned.push(f.run.instance_id().to_string());
            }
            let owner = match windowed.get(i).map(|w| w.2) {
                Some(Owner::Run) => FormOwner::Run,
                Some(Owner::Code(j)) => match kept_at.get(j).copied().flatten() {
                    Some(at) => FormOwner::Kept(at),
                    None => FormOwner::Other,
                },
                Some(Owner::Absent) => FormOwner::Absent,
                Some(Owner::Other) | None => FormOwner::Other,
            };
            kept_at.resize(i, None);
            kept_at.push(Some(state.kept.len() - base));
            state.kept_owners.push(owner);
            state
                .kept_notify
                .push(windowed.get(i).and_then(|w| w.3.clone()));
            state
                .kept_mode
                .push(windowed.get(i).map_or(CodeWindowMode::Default, |w| w.4));
            let modified = f.run.view().modified;
            let mut run = f.run;
            resolve_initial_current(&mut run, b.session.is_interface_85());
            let own: Vec<usize> = outputs
                .iter()
                .filter(|(_, k)| *k == i + 1)
                .map(|(at, _)| *at)
                .collect();
            if !own.is_empty() {
                let events: Vec<ClientEvent> = own
                    .iter()
                    .filter_map(|at| b.events.get(*at).cloned())
                    .collect();
                taken.extend(own);
                let v = run.view_mut();
                v.clients.push(ClientRun {
                    command: String::new(),
                    event: None,
                    handler: String::new(),
                    events,
                    pending: Vec::new(),
                    outcome: ClientOutcome::Done,
                    forms: Vec::new(),
                });
                let at = v.clients.len() - 1;
                v.runs.push(Ran::Client(at));
            }
            state.kept.push(Live {
                run,
                pending: f.pending,
                shown: true,
                failed: None,
                modified,
            });
            continue;
        }
        if !f.closed {
            b.events.push(ClientEvent::Form {
                what: if f.open { "left open" } else { "not shown" }.to_string(),
                form: i + 1,
                name: f.name.clone(),
                detail: None,
            });
        }
        closing.push(run_for_close(f.run, &f.pending));
    }
    taken.sort_unstable();
    for at in taken.into_iter().rev() {
        if at < b.events.len() {
            b.events.remove(at);
        }
    }
    let views = b.session.forms_close(closing);
    let outcome = outcome_of(result, b.stop.clone(), &b.ui.unsupported, &b.ui.refused);
    let mut pending_set: Vec<SetValue> = b
        .pending
        .iter()
        .map(|(path, v)| SetValue {
            path: path.clone(),
            old: form::value_now(&b.run, path),
            new: Some(onec_client::FormValue::Cell(onec_client::Cell::Value(
                v.clone(),
            ))),
        })
        .collect();
    pending_set.extend(b.run.coll_unsent());
    let ran = ClientRun {
        command: command.to_string(),
        event,
        handler: handler.to_string(),
        events: b.events,
        pending: pending_set,
        outcome,
        forms: views,
    };
    (b.session, b.run, ran, b.pending)
}

fn close_notify(
    ex: &mut bsl_vm::Execution,
    on_close: &bsl_vm::Value,
    object: &bsl_vm::Value,
    main: &bsl_vm::Value,
    detached_main: bool,
) -> Option<Result<CloseNotify, String>> {
    if matches!(on_close, bsl_vm::Value::Undefined) {
        return None;
    }
    let same = |a: &bsl_vm::Value, b: &bsl_vm::Value| match (a, b) {
        (bsl_vm::Value::Object(x), bsl_vm::Value::Object(y)) => Rc::ptr_eq(x, y),
        _ => false,
    };
    let bsl_vm::Value::Object(o) = on_close else {
        return Some(Err("the callback of the close is not a description".into()));
    };
    if !notify::is_notify(on_close) {
        return Some(Err("the callback of the close is not a description".into()));
    }
    if notify::is_empty(on_close) {
        return None;
    }
    let mut field = |name: &str| {
        let m = o.find_member(name)?;
        o.get(ex, m).ok()
    };
    let (Some(bsl_vm::Value::String(procedure)), Some(module)) =
        (field("ИмяПроцедуры"), field("Модуль"))
    else {
        return Some(Err("the callback of the close is not a description".into()));
    };
    let target = if !detached_main && same(&module, main) {
        CloseNotifyTarget::RunForm
    } else if let Some(f) = module
        .as_object()
        .and_then(|m| m.as_any().downcast_ref::<form::FormObject>())
        && !f.fid().is_empty()
    {
        CloseNotifyTarget::FormFid(f.fid().to_string())
    } else if module
        .as_object()
        .is_some_and(|m| m.as_any().is::<CommandObject>())
        || notify::is_client_common_module(&module)
    {
        CloseNotifyTarget::Module(module)
    } else {
        return Some(Err("the callback of the close in another module".into()));
    };
    let extra = notify::extra(on_close);
    let extra = if same(&extra, object) {
        NotifyExtra::Form
    } else {
        NotifyExtra::Vm(extra)
    };
    Some(Ok(CloseNotify {
        procedure: procedure.to_string_lossy(),
        target,
        extra,
    }))
}

#[allow(
    clippy::panic,
    reason = "every VM value is dropped with the execution before"
)]
fn unreachable_bridge() -> ! {
    panic!("a VM value outlived the execution of the client code")
}

fn initial_of(run: &mut FormRun, change: &ObjectChange) -> Result<Vec<(String, Value)>, FormError> {
    let set = change
        .set
        .iter()
        .map(|a| run.typed(a))
        .collect::<Result<Vec<_>, _>>()?;
    run.set_cells_on_client(&change.tables)?;
    Ok(set)
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub(crate) fn run_for_close(mut run: FormRun, pending: &[(String, Value)]) -> FormRun {
    if !pending.is_empty() {
        let change = with_pending(&run, pending, &ObjectChange::default());
        run.set_close_change(change);
    }
    run
}

fn with_pending(run: &FormRun, pending: &[(String, Value)], change: &ObjectChange) -> ObjectChange {
    let own: Vec<String> = change
        .set
        .iter()
        .map(|a| run.path_of(&a.name).unwrap_or_else(|_| a.name.clone()))
        .collect();
    merge_pending(&own, pending, change)
}

fn merge_pending(
    own: &[String],
    pending: &[(String, Value)],
    change: &ObjectChange,
) -> ObjectChange {
    let mut out = change.clone();
    let mut set: Vec<Assign> = pending
        .iter()
        .filter(|(n, _)| !own.iter().any(|a| same(a, n)) && !is_check_mark(n))
        .map(|(n, v)| Assign {
            name: n.clone(),
            input: Input::Value(v.clone()),
        })
        .collect();
    set.append(&mut out.set);
    out.set = set;
    out
}

fn place_text(module: &Option<String>, line: &Option<u32>) -> String {
    match (module, line) {
        (Some(m), Some(l)) => format!(" ({m}, line {l})"),
        (Some(m), None) => format!(" ({m})"),
        _ => String::new(),
    }
}

pub(super) fn run_form(
    mut session: Session,
    req: &FormRequest,
    opts: &ClientOptions,
) -> (Session, Result<FormView, SessionError>) {
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let mut state = ClientState {
        start: opts.start,
        connection: opts.connection.clone(),
        client_id: new_client_id(),
        ..ClientState::default()
    };
    let mut started: Option<ClientRun> = None;
    if opts.start == StartMode::On {
        let detached = match session.client_start() {
            Ok(r) => r,
            Err(e) => return (session, Err(e)),
        };
        let (s, ran) = start_client(session, detached, &mut dialogs, &opts.idle, &mut state);
        session = s;
        if ran.outcome != ClientOutcome::Done {
            let e = SessionError::Form(FormError::Refused(format!(
                "the start of the client did not finish: {}",
                outcome_text(&ran.outcome)
            )));
            return (session, Err(e));
        }
        started = Some(ran);
    }
    let mut run = match session.form_open(&req.target, true) {
        Ok(r) => r,
        Err(e) => return (session, Err(e)),
    };
    if let Some(ran) = started.take() {
        push_start(&mut run, ran);
    }
    if req
        .steps
        .iter()
        .any(|s| matches!(s.action, onec_client::FormAction::Event { .. }))
        && let Err(e) = session.form_events(&mut run)
    {
        let e = session.form_abort(run, e);
        return (session, Err(e));
    }
    let planned = req
        .steps
        .iter()
        .map(|s| run.plan(&s.action, true))
        .collect::<Result<Vec<_>, _>>();
    let planned = match planned {
        Ok(p) => p,
        Err(e) => {
            let e = session.form_abort(run, e.into());
            return (session, Err(e));
        }
    };
    if let Some((at, s)) = opts
        .in_form
        .iter()
        .find(|(at, _)| !matches!(planned.get(*at), Some(Plan::Client { .. } | Plan::Event(_))))
    {
        let what = match req.steps.get(*at) {
            Some(step) => onec_client::formcall::steps_text(std::slice::from_ref(step)).join(""),
            None => "no command".to_string(),
        };
        let e = SessionError::Form(FormError::Refused(format!(
            "--in-form {}: it follows {what}, whose handler does not run on the client (no form is opened by it)",
            s.form
        )));
        let e = session.form_abort(run, e);
        return (session, Err(e));
    }
    session.form_opening_messages(&mut run);
    let mut pending: Vec<(String, Value)> = Vec::new();
    if let Err(e) = session.form_events(&mut run) {
        let w = format!("the events of the form were not read: {e}");
        run.view_mut().warnings.push(w);
    }
    if let Some(h) = run
        .form_event_chain(onec_client::FormEvent::OnOpen)
        .and_then(onec_client::FormEventChain::first_handler)
        .or_else(|| run.handler_of(onec_client::FormEvent::OnOpen))
        .map(str::to_string)
    {
        session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, &mut state);
        run.view_mut().opening = true;
        let (s, r, ran, left) = exec_handler(
            session,
            run,
            Vec::new(),
            Entry::Open { handler: &h },
            &mut dialogs,
            Vec::new(),
            &opts.idle,
            &mut state,
            opts.coverage.0.clone(),
        );
        (session, run) = (s, r);
        run.view_mut().opening = false;
        pending = left;
        let shown = ran.outcome == ClientOutcome::Done
            && !ran.events.iter().any(
                |e| matches!(e, ClientEvent::Form { form: 0, what, .. } if what == "not shown"),
            );
        let v = run.view_mut();
        v.clients.push(ran);
        let i = v.clients.len() - 1;
        v.runs.push(Ran::Client(i));
        if !shown {
            v.not_run = onec_client::formcall::steps_text(&req.steps);
            observe_items(&mut session, &mut run, opts.observe);
            let view = session.form_close(run);
            return (session, Ok(view));
        }
    }
    if let Err(e) = items::apply_selection(&mut session, &mut run, &opts.selections) {
        let e = session.form_abort(run, e);
        return (session, Err(e));
    }
    for (k, (step, plan)) in req.steps.iter().zip(planned).enumerate() {
        let rest = req.steps.get(k + 1..).unwrap_or_default();
        match plan {
            Plan::Server {
                method,
                params,
                command,
            } => {
                let change = match method.place {
                    onec_client::MethodPlace::Server => with_pending(&run, &pending, &step.change),
                    onec_client::MethodPlace::ServerWithoutContext => step.change.clone(),
                };
                let sent = match method.place {
                    onec_client::MethodPlace::Server => checks_unsent(&pending),
                    onec_client::MethodPlace::ServerWithoutContext => Ok(()),
                };
                match sent.and_then(|()| {
                    session.form_method_call(&mut run, &change, &method, &params, command, false)
                }) {
                    Ok(at) => {
                        if method.place == onec_client::MethodPlace::Server {
                            pending.clear();
                        }
                        run.view_mut().runs.push(Ran::Call(at));
                        let done = run
                            .view()
                            .calls
                            .get(at)
                            .is_some_and(|c| matches!(c.outcome, CallOutcome::Done { .. }));
                        if !done {
                            run.view_mut().not_run = onec_client::formcall::steps_text(rest);
                            break;
                        }
                    }
                    Err(e) if k == 0 => {
                        let e = session.form_abort(run, e);
                        return (session, Err(e));
                    }
                    Err(e) => {
                        run.refuse(req.steps.get(k..).unwrap_or_default(), e);
                        break;
                    }
                }
            }
            plan @ (Plan::Client { .. } | Plan::Event(_)) => {
                let (command, handler, event) = match plan {
                    Plan::Client { command, handler } => (command, handler, None),
                    Plan::Event(p) => (String::new(), p.handler.clone(), Some(p)),
                    Plan::Server { .. } => continue,
                };
                if opts.start == StartMode::Auto && state.app.is_none() && !started_here(&run) {
                    let detached = run.detached_like();
                    let (s, ran) =
                        start_client(session, detached, &mut dialogs, &opts.idle, &mut state);
                    session = s;
                    if ran.outcome != ClientOutcome::Done {
                        let w = format!(
                            "the start of the client did not finish ({}): the client handlers run without it \
                             (--client-start off skips it)",
                            outcome_text(&ran.outcome)
                        );
                        run.view_mut().warnings.push(w);
                    }
                    push_start(&mut run, ran);
                }
                let mut initial = match initial_of(&mut run, &step.change) {
                    Ok(i) => i,
                    Err(e) if k == 0 => {
                        let e = session.form_abort(run, e.into());
                        return (session, Err(e));
                    }
                    Err(e) => {
                        run.refuse(req.steps.get(k..).unwrap_or_default(), e.into());
                        break;
                    }
                };
                let mut carried = std::mem::take(&mut pending);
                carried.retain(|(n, _)| !initial.iter().any(|(m, _)| same(m, n)));
                carried.append(&mut initial);
                let calls_before = run.view().calls.len();
                let in_form = opts
                    .in_form
                    .iter()
                    .filter(|(at, _)| *at == k)
                    .map(|(_, s)| s.clone())
                    .collect();
                if let Some(p) = &event {
                    event::set_state(&mut run, p);
                }
                let entry = match &event {
                    Some(p) => Entry::Event(p),
                    None => Entry::Handler {
                        command: &command,
                        handler: &handler,
                    },
                };
                let (s, r, ran, left) = exec_handler(
                    session,
                    run,
                    carried,
                    entry,
                    &mut dialogs,
                    in_form,
                    &opts.idle,
                    &mut state,
                    opts.coverage.0.clone(),
                );
                (session, run) = (s, r);
                pending = left;
                if let ClientOutcome::Refused { text, module, line } = &ran.outcome
                    && module.is_some()
                    && k == 0
                    && run.view().calls.len() == calls_before
                    && !ran
                        .events
                        .iter()
                        .any(|e| matches!(e, ClientEvent::Module { .. } | ClientEvent::Form { .. }))
                {
                    let what = match &event {
                        Some(p) => format!("the event {}", p.target),
                        None => format!("the command {command}"),
                    };
                    let e = SessionError::Form(FormError::Refused(format!(
                        "{what}: its client handler {handler} is not run: {text}{}",
                        place_text(module, line)
                    )));
                    let e = session.form_abort(run, e);
                    return (session, Err(e));
                }
                let done = ran.outcome == ClientOutcome::Done;
                let v = run.view_mut();
                v.clients.push(ran);
                let i = v.clients.len() - 1;
                v.runs.push(Ran::Client(i));
                if !done {
                    v.not_run = onec_client::formcall::steps_text(rest);
                    break;
                }
            }
        }
    }
    if let Some(code) = &state.code {
        run.view_mut()
            .warnings
            .extend(code.warnings.iter().cloned());
    }
    observe_items(&mut session, &mut run, opts.observe);
    if opts.documents {
        session.form_documents(&mut run, onec_client::spreadsheet::DEFAULT_LIMITS);
    }
    let view = session.form_close(run);
    (session, Ok(view))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CodeWindowMode {
    #[default]
    Default,
    Independent,
    LockOwner,
    LockWholeInterface,
}

fn code_window_mode(v: &bsl_vm::Value) -> CodeWindowMode {
    let is_enum = platform_catalog::catalog()
        .find_type("РежимОткрытияОкнаФормы")
        .is_some_and(|t| v.type_id() == bsl_vm::TypeId::of_catalog(t));
    if !is_enum {
        return CodeWindowMode::Default;
    }
    let Some(e) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>())
    else {
        return CodeWindowMode::Default;
    };
    match e.name_en() {
        "Independent" => CodeWindowMode::Independent,
        "LockOwnerWindow" => CodeWindowMode::LockOwner,
        "LockWholeInterface" => CodeWindowMode::LockWholeInterface,
        _ => CodeWindowMode::Default,
    }
}

pub(crate) struct Live {
    pub(crate) run: FormRun,
    pub(crate) pending: Vec<(String, Value)>,
    pub(crate) shown: bool,
    pub(crate) failed: Option<ClientOutcome>,
    pub(crate) modified: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormOwner {
    #[default]
    Scenario,
    Run,
    Kept(usize),
    Form(usize),
    Absent,
    Other,
    Item {
        form: usize,
        item: i64,
    },
}

#[derive(Debug, Clone, Copy)]
enum Owner {
    Run,
    Code(usize),
    Absent,
    Other,
}

fn outcome_refusal(o: &ClientOutcome) -> Option<String> {
    match o {
        ClientOutcome::Done => None,
        o => Some(format!("{o:?}")),
    }
}

fn document_complete(
    mut session: Session,
    mut run: FormRun,
    mut pending: Vec<(String, Value)>,
    dialogs: &mut Dialogs,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (
    Session,
    FormRun,
    Vec<(String, Value)>,
    Option<ClientOutcome>,
) {
    let mut failed = None;
    let fields: Vec<(String, i64, String)> = run
        .items()
        .iter()
        .filter(|i| i.kind.as_deref() == Some("HTMLDocumentField"))
        .filter_map(|i| {
            let h = run.view().handlers.iter().find(|h| {
                h.item.as_deref() == Some(i.name.as_str())
                    && h.event == Some("ДокументСформирован")
                    && h.place == onec_client::HandlerPlace::Client
            })?;
            Some((i.name.clone(), i.id, h.handler.clone()))
        })
        .collect();
    for (item, id, handler) in fields {
        let carried = std::mem::take(&mut pending);
        session = start_before_handler(session, &mut run, dialogs, &opts.idle, state);
        let (s, r, ran, left) = exec_handler(
            session,
            run,
            carried,
            Entry::Item {
                item: &item,
                id,
                handler: &handler,
                click: None,
            },
            dialogs,
            Vec::new(),
            &opts.idle,
            state,
            opts.coverage.0.clone(),
        );
        (session, run) = (s, r);
        pending = left;
        failed = (ran.outcome != ClientOutcome::Done).then(|| ran.outcome.clone());
        push_start(&mut run, ran);
        if failed.is_some() {
            break;
        }
    }
    (session, run, pending, failed)
}

fn spreadsheet_control_built(
    items: &[onec_client::FormItem],
    layout: Option<&onec_client::FormLayout>,
    item: &onec_client::FormItem,
) -> bool {
    let mut cur = Some(item);
    for _ in 0..=items.len() {
        let Some(it) = cur else { break };
        if !it.visible || it.user_visible == Some(false) {
            return false;
        }
        if layout.is_some_and(|l| !l.shows(&it.name)) {
            return false;
        }
        cur = it.parent.and_then(|pid| items.iter().find(|p| p.id == pid));
    }
    true
}

fn spreadsheet_activate_area(
    mut session: Session,
    mut run: FormRun,
    mut pending: Vec<(String, Value)>,
    dialogs: &mut Dialogs,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (
    Session,
    FormRun,
    Vec<(String, Value)>,
    Option<ClientOutcome>,
) {
    const ON_ACTIVATE_AREA_ID: &str = "2042ec93-3108-4190-b767-ec6c10dd9ff4";
    let mut failed = None;
    let items = run.items();
    let layout = run.view().layout.as_ref();
    let fields: Vec<(String, i64, String)> = items
        .iter()
        .filter(|i| {
            matches!(
                i.kind.as_deref(),
                Some("SpreadsheetDocumentField" | "SpreadSheetDocumentField")
            ) && i.data_path.is_some()
                && spreadsheet_control_built(items, layout, i)
        })
        .filter_map(|i| {
            let h = run.view().handlers.iter().find(|h| {
                h.item.as_deref() == Some(i.name.as_str())
                    && h.event_id == ON_ACTIVATE_AREA_ID
                    && h.place == onec_client::HandlerPlace::Client
            })?;
            Some((i.name.clone(), i.id, h.handler.clone()))
        })
        .collect();
    for (item, id, handler) in fields {
        let carried = std::mem::take(&mut pending);
        session = start_before_handler(session, &mut run, dialogs, &opts.idle, state);
        let (s, r, ran, left) = exec_handler(
            session,
            run,
            carried,
            Entry::Item {
                item: &item,
                id,
                handler: &handler,
                click: None,
            },
            dialogs,
            Vec::new(),
            &opts.idle,
            state,
            opts.coverage.0.clone(),
        );
        (session, run) = (s, r);
        pending = left;
        failed = (ran.outcome != ClientOutcome::Done).then(|| ran.outcome.clone());
        push_start(&mut run, ran);
        if failed.is_some() {
            break;
        }
    }
    (session, run, pending, failed)
}

pub(crate) fn document_complete_live(
    session: Session,
    live: Live,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live) {
    if !live.shown || live.failed.is_some() {
        return (session, live);
    }
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let Live {
        run,
        pending,
        shown,
        failed: _,
        modified,
    } = live;
    let (mut session, mut run, mut pending, mut failed) =
        document_complete(session, run, pending, &mut dialogs, opts, state);
    if failed.is_none() {
        (session, run, pending, failed) =
            spreadsheet_activate_area(session, run, pending, &mut dialogs, opts, state);
    }
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
    )
}

pub(crate) fn open_live(
    mut session: Session,
    target: &onec_client::FormTarget,
    params: &[(String, Value)],
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Result<Live, SessionError>) {
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let mut run = match session.form_open_params(target, params, true) {
        Ok(r) => r,
        Err(e) => return (session, Err(e)),
    };
    session.form_opening_messages(&mut run);
    if let Err(e) = session.form_events(&mut run) {
        let w = format!("the events of the form were not read: {e}");
        run.view_mut().warnings.push(w);
    }
    let (session, live) = opened_live(session, run, &mut dialogs, opts, state);
    (session, Ok(live))
}

fn opened_live(
    mut session: Session,
    mut run: FormRun,
    dialogs: &mut Dialogs,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live) {
    let opening_id = run.instance_id().to_string();
    state.form_vars.remove(&opening_id);
    state.form_unique_keys.remove(&opening_id);
    state
        .form_add_props_override
        .retain(|(fid, _), _| fid != &opening_id);
    let mut pending = Vec::new();
    let mut shown = true;
    let mut failed = None;
    if let Some(h) = run
        .form_event_chain(onec_client::FormEvent::OnOpen)
        .and_then(onec_client::FormEventChain::first_handler)
        .or_else(|| run.handler_of(onec_client::FormEvent::OnOpen))
        .map(str::to_string)
    {
        session = start_before_handler(session, &mut run, dialogs, &opts.idle, state);
        run.view_mut().opening = true;
        let (s, r, ran, left) = exec_handler(
            session,
            run,
            Vec::new(),
            Entry::Open { handler: &h },
            dialogs,
            Vec::new(),
            &opts.idle,
            state,
            opts.coverage.0.clone(),
        );
        (session, run) = (s, r);
        run.view_mut().opening = false;
        pending = left;
        shown = !ran
            .events
            .iter()
            .any(|e| matches!(e, ClientEvent::Form { form: 0, what, .. } if what == "not shown"));
        failed = (ran.outcome != ClientOutcome::Done).then(|| ran.outcome.clone());
        let v = run.view_mut();
        v.clients.push(ran);
        let i = v.clients.len() - 1;
        v.runs.push(Ran::Client(i));
    }
    observe_items(&mut session, &mut run, true);
    resolve_initial_current(&mut run, session.is_interface_85());
    if shown && failed.is_none() {
        (session, run, pending, failed) =
            document_complete(session, run, pending, dialogs, opts, state);
    }
    if shown && failed.is_none() {
        (session, run, pending, failed) =
            spreadsheet_activate_area(session, run, pending, dialogs, opts, state);
    }
    let modified = run.view().modified;
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
    )
}

type ColumnChoice = (i64, onec_client::Ref, Option<String>, Vec<(String, Value)>);

fn column_choice_start(
    run: &FormRun,
    pending: &[(String, Value)],
    it: &onec_client::FormItem,
    found: (String, usize, onec_client::Coll, i64),
) -> Result<ColumnChoice, String> {
    let item = &it.name;
    let (table, _, coll, row) = found;
    let form = run.choice_form(item).map(str::to_string);
    let column = it
        .data_path
        .as_deref()
        .and_then(|d| d.strip_prefix(table.as_str()))
        .and_then(|c| c.strip_prefix('.'))
        .unwrap_or_default()
        .to_string();
    let ty = run.coll_catalog_ref_type(coll, &column).ok_or_else(|| {
        format!(
            "the start of the choice of the column {item}, not of one reference to a catalog, is not implemented in the \
             replica"
        )
    })?;
    let at = run.coll_columns(coll).iter().position(|f| {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|x| fold_name(x) == fold_name(&column))
    });
    let current = match at.map(|c| run.coll_cell(coll, row, c)) {
        Some(Ok(onec_client::Cell::Value(Value::Ref(r)))) if r.type_name() == &ty => r,
        _ => onec_client::Ref::new(ty, onec_client::Uuid::from_bytes([0; 16]))
            .map_err(|e| e.to_string())?,
    };
    let links = run
        .choice_links()
        .iter()
        .find(|(n, _)| n == item)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    let mut extra = Vec::new();
    let mut filter = onec_client::Structure::default();
    for (name, value) in run.choice_params(item) {
        if let Some(field) = name.strip_prefix("Отбор.") {
            let _ = filter.insert(field, value.clone());
        } else {
            extra.push((name.clone(), value.clone()));
        }
    }
    for l in &links {
        let path = run.path_of(&l.path).map_err(|e| e.to_string())?;
        let value = pending
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, v)| v.clone())
            .or_else(|| run.value_of(&l.path))
            .ok_or_else(|| {
                format!(
                    "{item}: the value of {} of the link {} is not known",
                    l.path, l.name
                )
            })?;
        if let Some(field) = l.name.strip_prefix("Отбор.") {
            let _ = filter.insert(field, value);
        } else {
            extra.push((l.name.clone(), value));
        }
    }
    if !filter.is_empty() || !links.is_empty() {
        extra.push(("Отбор".to_string(), Value::Structure(filter)));
    }
    Ok((it.id, current, form, extra))
}

fn multiple_choice_start(
    mut session: Session,
    live: Live,
    item: &str,
    id: i64,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let handler = live
        .run
        .view()
        .handlers
        .iter()
        .find(|h| h.item.as_deref() == Some(item) && h.event_en == Some("AutoComplete"))
        .cloned();
    let refuse = |what: String| {
        Err(format!(
            "the start of the choice of {item}, a field of several values{what}, is not implemented in the replica"
        ))
    };
    let Some(h) = handler else {
        return (
            session,
            live,
            refuse(" without a handler of АвтоПодбор".into()),
        );
    };
    if h.place != onec_client::HandlerPlace::Client {
        return (
            session,
            live,
            refuse(format!(
                " with its handler of АвтоПодбор not on the client ({:?})",
                h.place
            )),
        );
    }
    let action = onec_client::FormAction::Event {
        target: format!("{item}.АвтоПодбор"),
        page: None,
        text: Some(String::new()),
    };
    let plan = match live.run.plan(&action, true) {
        Ok(Plan::Event(p)) => p,
        Ok(_) => return (session, live, Err(format!("{item}.АвтоПодбор is no event"))),
        Err(e) => return (session, live, Err(e.to_string())),
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let Live {
        mut run,
        pending,
        shown,
        failed,
        modified,
    } = live;
    session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (s, mut run, ran, pending) = exec_handler(
        session,
        run,
        pending,
        Entry::Event(&plan),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    session = s;
    let out = outcome_refusal(&ran.outcome);
    push_start(&mut run, ran);
    let mut live = Live {
        modified,
        run,
        pending,
        shown,
        failed,
    };
    if let Some(t) = out {
        return (session, live, Err(t));
    }
    let referenced = live.run.main_reference().is_some_and(|r| !r.is_empty());
    if referenced && !form_locked(&live.run) {
        if live.run.view().calls.iter().any(|c| !c.set.is_empty()) {
            return (
                session,
                live,
                Err(format!(
                    "{item}: the lock of the object of a form whose changes went to the server without a lock is not implemented in the replica"
                )),
            );
        }
        if let Err(e) = session.form_lock(&mut live.run) {
            return (session, live, Err(e.to_string()));
        }
    }
    live.run.current_mut().item = Some(id);
    (session, live, Ok(()))
}

#[allow(clippy::too_many_arguments)]
fn column_choice_open(
    mut session: Session,
    mut live: Live,
    id: i64,
    current: &onec_client::Ref,
    form: Option<&str>,
    extra: &[(String, Value)],
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<Option<ChoiceOpened>, String>) {
    let opened = match form {
        Some(f) => session.form_open_choice_form(&live.run, f, current, extra),
        None => session.form_open_choice_with(&live.run, current, extra),
    };
    let mut run = match opened {
        Ok(onec_client::Opening::Opened(run)) => *run,
        Ok(onec_client::Opening::Refused { text, .. }) => return (session, live, Err(text)),
        Err(e) => return (session, live, Err(e.to_string())),
    };
    session.form_opening_messages(&mut run);
    live.run.current_mut().item = None;
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, choice) = opened_live(session, run, &mut dialogs, opts, state);
    (session, live, Ok(Some((id, choice))))
}

pub(crate) type ChoiceOpened = (i64, Live);

pub(crate) fn start_choice_live(
    mut session: Session,
    mut live: Live,
    item: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<Option<ChoiceOpened>, String>) {
    let handler_of = |run: &FormRun, event: &str| {
        run.view()
            .handlers
            .iter()
            .find(|h| h.item.as_deref() == Some(item) && h.event == Some(event))
            .cloned()
    };
    enum Field {
        Reference(i64, onec_client::Ref),
        DropList(i64),
        Column(i64, onec_client::Ref, Option<String>, Vec<(String, Value)>),
        Handled(i64),
        Multiple(i64),
    }
    let read_only = live
        .run
        .snapshot()
        .item_states
        .iter()
        .find(|i| i.name == item && i.visible && i.enabled && i.read_only)
        .map(|i| i.id);
    if let Some(id) = read_only {
        live.run.current_mut().item = Some(id);
        return (
            session,
            live,
            Err(format!("the item {item} is not available")),
        );
    }
    let found = (|| -> Result<Field, String> {
        let run = &live.run;
        let view = run.snapshot();
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        if !it.visible || !it.enabled || it.read_only || closed_by_form(run, item) {
            return Err(format!("the item {item} is not available"));
        }
        if handler_of(run, "ВыборЗначения").is_some() {
            return Err(format!(
                "the start of the choice of {item} with its handler of ВыборЗначения is not implemented in the replica"
            ));
        }
        if let Some(found) = current_line(run, it) {
            let (id, current, form, extra) = column_choice_start(run, &live.pending, it, found?)?;
            return Ok(Field::Column(id, current, form, extra));
        }
        if run.multiple_values(item).is_some() {
            return Ok(Field::Multiple(it.id));
        }
        let data = it
            .data_path
            .clone()
            .ok_or_else(|| format!("the item {item} has no data path"))?;
        let path = run.path_of(&data).map_err(|e| e.to_string())?;
        let now = live
            .pending
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, v)| v.clone())
            .or_else(|| run.value_of(&data));
        let Some(ty) = run.catalog_ref_type(&data) else {
            if matches!(now, Some(Value::Date(_)))
                && !it.choice.items().is_empty()
                && handler_of(run, "НачалоВыбора").is_none()
            {
                return Ok(Field::DropList(it.id));
            }
            if handler_of(run, "НачалоВыбора").is_some() {
                return Ok(Field::Handled(it.id));
            }
            return Err(format!(
                "the start of the choice of {item}, not a field of one reference to a catalog, is not implemented in \
                 the replica"
            ));
        };
        if handler_of(run, "ОбработкаВыбора").is_some() {
            return Err(format!(
                "the start of the choice of {item} with its handler of ОбработкаВыбора is not implemented in the replica"
            ));
        }
        let current = match now {
            Some(Value::Ref(r)) if r.type_name() == &ty => r,
            _ => onec_client::Ref::new(ty, onec_client::Uuid::from_bytes([0; 16]))
                .map_err(|e| e.to_string())?,
        };
        Ok(Field::Reference(it.id, current))
    })();
    let (id, current) = match found {
        Ok(Field::Column(id, current, form, extra)) => {
            return column_choice_open(
                session,
                live,
                id,
                &current,
                form.as_deref(),
                &extra,
                opts,
                state,
            );
        }
        Ok(Field::Reference(id, current)) => (id, Some(current)),
        Ok(Field::Handled(id)) => (id, None),
        Ok(Field::DropList(id)) => {
            live.run.current_mut().item = Some(id);
            return (session, live, Ok(None));
        }
        Ok(Field::Multiple(id)) => {
            let (session, live, r) = multiple_choice_start(session, live, item, id, opts, state);
            return (session, live, r.map(|()| None));
        }
        Err(e) => return (session, live, Err(e)),
    };
    if let Some(h) = handler_of(&live.run, "НачалоВыбора") {
        if h.place != onec_client::HandlerPlace::Client {
            let e = format!(
                "the handler {} of НачалоВыбора of {item} is not run here ({:?})",
                h.handler, h.place
            );
            return (session, live, Err(e));
        }
        let action = onec_client::FormAction::Event {
            target: format!("{item}.НачалоВыбора"),
            page: None,
            text: None,
        };
        let plan = match live.run.plan(&action, true) {
            Ok(Plan::Event(p)) => p,
            Ok(_) => {
                return (
                    session,
                    live,
                    Err(format!("{item}.НачалоВыбора is no event")),
                );
            }
            Err(e) => return (session, live, Err(e.to_string())),
        };
        let mut dialogs = Dialogs {
            answers: opts.answers.clone(),
            taken: 0,
        };
        let Live {
            mut run,
            pending,
            shown,
            failed,
            modified,
        } = live;
        session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
        let (s, mut run, ran, pending) = exec_handler(
            session,
            run,
            pending,
            Entry::Event(&plan),
            &mut dialogs,
            Vec::new(),
            &opts.idle,
            state,
            opts.coverage.0.clone(),
        );
        session = s;
        let out = outcome_refusal(&ran.outcome);
        let cancelled = std::mem::take(&mut state.choice_cancelled);
        let file_dialog = state.file_dialog.take();
        let asked = ran.events.iter().any(|e| {
            matches!(e, onec_client::ClientEvent::Dialog { buttons, .. } if !buttons.is_empty())
        });
        push_start(&mut run, ran);
        live = Live {
            modified: modified || run.view().modified,
            run,
            pending,
            shown,
            failed,
        };
        if let Some(t) = out {
            return (session, live, Err(t));
        }
        if cancelled && asked {
            live.run.current_mut().item = None;
            return (session, live, Ok(None));
        }
        if cancelled && file_dialog == Some(false) {
            return (session, live, Ok(None));
        }
        if cancelled && file_dialog == Some(true) {
            return (
                session,
                live,
                Err(format!(
                    "{item}: the start of the choice whose handler chose files in a file dialog is not implemented in \
                     the replica"
                )),
            );
        }
        if cancelled {
            let h = handler_of(&live.run, "НачалоВыбора")
                .map(|h| h.handler)
                .unwrap_or_default();
            return (
                session,
                live,
                Err(format!(
                    "{h}: НачалоВыбора with СтандартнаяОбработка = Ложь is not implemented in the replica"
                )),
            );
        }
    }
    let Some(current) = current else {
        return (
            session,
            live,
            Err(format!(
                "the start of the choice of {item}, not a field of one reference to a catalog, is not implemented in \
                 the replica"
            )),
        );
    };
    let path = live
        .run
        .snapshot()
        .item_states
        .iter()
        .find(|i| i.id == id)
        .and_then(|i| i.data_path.clone())
        .and_then(|d| live.run.path_of(&d).ok())
        .unwrap_or_default();
    let head = fold_name(path.split('.').next().unwrap_or_default());
    let of_main = live.run.attributes().iter().any(|a| {
        a.main
            && [
                a.attribute.field.name.as_deref(),
                a.attribute.field.name_ru.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|n| fold_name(n) == head)
    });
    let referenced = live.run.main_reference().is_some_and(|r| !r.is_empty());
    if referenced && !of_main && marks_modified(&live.run, &path) {
        return (
            session,
            live,
            Err(format!(
                "{item}: the start of the choice of a field of the saved data besides the main attribute of the form of an object is not implemented in the replica"
            )),
        );
    }
    if referenced && of_main && !form_locked(&live.run) {
        if live.run.view().calls.iter().any(|c| !c.set.is_empty()) {
            return (
                session,
                live,
                Err(format!(
                    "{item}: the lock of the object of a form whose changes went to the server without a lock is not implemented in the replica"
                )),
            );
        }
        if let Err(e) = session.form_lock(&mut live.run) {
            return (session, live, Err(e.to_string()));
        }
    }
    if live.run.choice_form(item).is_none()
        && live
            .run
            .view()
            .layout
            .as_ref()
            .is_some_and(|l| l.is_quick_choice(item))
    {
        let (choice_params, _) = field_search_params(&live.run, &live.pending, item);
        if let Err(e) = session.quick_choice_values(current.type_name(), &choice_params) {
            return (session, live, Err(e.to_string()));
        }
        live.run.current_mut().item = Some(id);
        return (session, live, Ok(None));
    }
    let folders = live.run.choice_form(item).is_none()
        && live
            .run
            .view()
            .layout
            .as_ref()
            .is_some_and(|l| l.is_folder_choice(item));
    let opened = if folders {
        session.form_open_folder_choice(&live.run, &current)
    } else {
        session.form_open_choice(&live.run, &current)
    };
    let mut run = match opened {
        Ok(onec_client::Opening::Opened(run)) => *run,
        Ok(onec_client::Opening::Refused { text, .. }) => return (session, live, Err(text)),
        Err(e) => return (session, live, Err(e.to_string())),
    };
    session.form_opening_messages(&mut run);
    live.run.current_mut().item = None;
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, choice) = opened_live(session, run, &mut dialogs, opts, state);
    (session, live, Ok(Some((id, choice))))
}

pub(crate) fn quick_select_live(
    mut session: Session,
    mut live: Live,
    item: &str,
) -> (Session, Live, Result<(), String>) {
    let info = (|| -> Result<(i64, onec_client::TypeName, String), String> {
        let view = live.run.snapshot();
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        let data = it
            .data_path
            .clone()
            .ok_or_else(|| format!("the item {item} has no data path"))?;
        let ty = live.run.catalog_ref_type(&data).ok_or_else(|| {
            format!("quick_select on {item}: not a catalog reference (not implemented)")
        })?;
        let path = live.run.path_of(&data).map_err(|e| e.to_string())?;
        Ok((it.id, ty, path))
    })();
    let (id, ty, path) = match info {
        Ok(v) => v,
        Err(e) => return (session, live, Err(e)),
    };
    let (choice_params, _) = field_search_params(&live.run, &live.pending, item);
    if let Err(e) = session.quick_choice_values(&ty, &choice_params) {
        return (session, live, Err(e.to_string()));
    }
    let head = fold_name(path.split('.').next().unwrap_or_default());
    let of_main = live.run.attributes().iter().any(|a| {
        a.main
            && [
                a.attribute.field.name.as_deref(),
                a.attribute.field.name_ru.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|n| fold_name(n) == head)
    });
    let referenced = live.run.main_reference().is_some_and(|r| !r.is_empty());
    if referenced
        && of_main
        && !form_locked(&live.run)
        && !live.run.view().calls.iter().any(|c| !c.set.is_empty())
        && let Err(e) = session.form_lock(&mut live.run)
    {
        return (session, live, Err(e.to_string()));
    }
    live.run.current_mut().item = Some(id);
    (session, live, Ok(()))
}

pub(crate) fn create_value_live(
    mut session: Session,
    mut live: Live,
    item: &str,
    text: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(i64, Live), String>) {
    let found = (|| -> Result<(i64, onec_client::Ref, String), String> {
        let run = &live.run;
        let it = run
            .snapshot()
            .item_states
            .iter()
            .find(|i| i.name == item)
            .cloned()
            .ok_or_else(|| format!("no item {item}"))?;
        if !it.visible || !it.enabled || it.read_only || closed_by_form(run, item) {
            return Err(format!("the item {item} is not available"));
        }
        for event in [
            "НачалоВыбора",
            "ОбработкаВыбора",
            "ВыборЗначения",
            "Создание",
        ] {
            if run
                .view()
                .handlers
                .iter()
                .any(|h| h.item.as_deref() == Some(item) && h.event == Some(event))
            {
                return Err(format!(
                    "the creation of a value of {item} with its handler of {event} is not implemented in the replica"
                ));
            }
        }
        if current_line(run, &it).is_some() {
            return Err(format!(
                "the creation of a value of the column {item} of a table is not implemented in the replica"
            ));
        }
        let data = it
            .data_path
            .clone()
            .ok_or_else(|| format!("the item {item} has no data path"))?;
        let ty = run.catalog_ref_type(&data).ok_or_else(|| {
            format!(
                "the creation of a value of {item}, not a field of one reference to a catalog, is not implemented in \
                 the replica"
            )
        })?;
        let empty = onec_client::Ref::new(ty, onec_client::Uuid::from_bytes([0; 16]))
            .map_err(|e| e.to_string())?;
        let path = run.path_of(&data).map_err(|e| e.to_string())?;
        Ok((it.id, empty, path))
    })();
    let (id, empty, path) = match found {
        Ok(f) => f,
        Err(e) => return (session, live, Err(e)),
    };
    let head = fold_name(path.split('.').next().unwrap_or_default());
    let of_main = live.run.attributes().iter().any(|a| {
        a.main
            && [
                a.attribute.field.name.as_deref(),
                a.attribute.field.name_ru.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|n| fold_name(n) == head)
    });
    let referenced = live.run.main_reference().is_some_and(|r| !r.is_empty());
    if referenced && !of_main {
        return (
            session,
            live,
            Err(format!(
                "{item}: the creation of a value of a field besides the main attribute of the form of an object is not implemented in the replica"
            )),
        );
    }
    if referenced && !form_locked(&live.run) {
        if live.run.view().calls.iter().any(|c| !c.set.is_empty()) {
            return (
                session,
                live,
                Err(format!(
                    "{item}: the lock of the object of a form whose changes went to the server without a lock is not implemented in the replica"
                )),
            );
        }
        if let Err(e) = session.form_lock(&mut live.run) {
            return (session, live, Err(e.to_string()));
        }
    }
    let mut run = match session.form_open_create(&live.run, &empty, text) {
        Ok(onec_client::Opening::Opened(run)) => *run,
        Ok(onec_client::Opening::Refused { text, .. }) => return (session, live, Err(text)),
        Err(e) => return (session, live, Err(e.to_string())),
    };
    session.form_opening_messages(&mut run);
    live.run.current_mut().item = Some(id);
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, created) = opened_live(session, run, &mut dialogs, opts, state);
    (session, live, Ok((id, created)))
}

pub(crate) fn show_in_list_live(
    mut session: Session,
    live: Live,
    object: Option<&str>,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<Live, String>) {
    let Some(reference) = live.run.main_reference().filter(|r| !r.is_empty()) else {
        return (
            session,
            live,
            Err(
                "ПоказатьВСписке of a form without the reference of its object: not observed"
                    .into(),
            ),
        );
    };
    let mut run = match session.form_open_in_list(&live.run, &reference, object) {
        Ok(onec_client::Opening::Opened(run)) => *run,
        Ok(onec_client::Opening::Refused { text, .. }) => return (session, live, Err(text)),
        Err(e) => return (session, live, Err(e.to_string())),
    };
    session.form_opening_messages(&mut run);
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, list) = opened_live(session, run, &mut dialogs, opts, state);
    (session, live, Ok(list))
}

pub(crate) fn list_settings_live(
    mut session: Session,
    live: Live,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (
    Session,
    Live,
    Result<(Live, onec_client::ListSettingsEdit), String>,
) {
    let lists: Vec<String> = live
        .run
        .attributes()
        .iter()
        .filter_map(|a| match &a.value {
            onec_client::AttrValue::Other(raw) if listvalue::is_dynamic_list(raw) => {
                Some(raw.clone())
            }
            _ => None,
        })
        .collect();
    let [raw] = lists.as_slice() else {
        return (
            session,
            live,
            Err(format!(
                "the settings of the list of a form with {} dynamic lists: not observed",
                lists.len()
            )),
        );
    };
    let (mut run, composer) = match session.form_open_list_settings(&live.run, raw) {
        Ok((onec_client::Opening::Opened(run), composer)) => (*run, composer),
        Ok((onec_client::Opening::Refused { text, .. }, _)) => return (session, live, Err(text)),
        Err(e) => return (session, live, Err(e.to_string())),
    };
    session.form_opening_messages(&mut run);
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (mut session, settings) = opened_live(session, run, &mut dialogs, opts, state);
    let has_avail_tables = settings
        .run
        .items()
        .iter()
        .any(|i| i.tag == "table" && i.name.ends_with("ДоступныеПоляТаблица"));
    let field_uses = if has_avail_tables {
        composer.field_uses()
    } else {
        Vec::new()
    };
    let fields = match session.list_settings_fields(&composer.source, &field_uses) {
        Ok(f) => f,
        Err(e) => return (session, live, Err(e.to_string())),
    };
    let user_settings = match onec_client::user_settings_of(raw) {
        Ok(u) => u,
        Err(e) => return (session, live, Err(e)),
    };
    let edit = onec_client::ListSettingsEdit::new(&composer, user_settings, fields);
    (session, live, Ok((settings, edit)))
}

pub(crate) fn list_raw(run: &onec_client::FormRun) -> Result<&str, String> {
    let lists: Vec<&str> = run
        .attributes()
        .iter()
        .filter_map(|a| match &a.value {
            onec_client::AttrValue::Other(raw) if listvalue::is_dynamic_list(raw) => {
                Some(raw.as_str())
            }
            _ => None,
        })
        .collect();
    match lists.as_slice() {
        [raw] => Ok(raw),
        _ => Err(format!(
            "the settings of the list of a form with {} dynamic lists: not observed",
            lists.len()
        )),
    }
}

pub(crate) fn list_user_settings(run: &onec_client::FormRun) -> Result<String, String> {
    let lists: Vec<&str> = run
        .attributes()
        .iter()
        .filter_map(|a| match &a.value {
            onec_client::AttrValue::Other(raw) if listvalue::is_dynamic_list(raw) => {
                Some(raw.as_str())
            }
            _ => None,
        })
        .collect();
    let [raw] = lists.as_slice() else {
        return Err(format!(
            "the settings of the list of a form with {} dynamic lists: not observed",
            lists.len()
        ));
    };
    onec_client::user_settings_of(raw)
}

fn resolve_help_links(
    session: &mut Session,
    opened: &onec_client::OpenedForm,
) -> Result<onec_client::ValueList, String> {
    let mut candidates: Vec<&str> = Vec::new();
    if let Some(name) = opened.names.last().filter(|s| !s.is_empty()) {
        candidates.push(name.as_str());
    }
    if let Some(obj) = opened.obj_names.last().filter(|s| !s.is_empty())
        && !candidates.contains(&obj.as_str())
    {
        candidates.push(obj.as_str());
    }
    let mut resolved = Vec::new();
    for cand in candidates {
        if let Some(topic) = session.help_object_url(cand).map_err(|e| e.to_string())?
            && !resolved.contains(&topic)
        {
            resolved.push(topic);
        }
    }
    let fallback = help::FALLBACK_TOPIC.to_string();
    if !resolved.contains(&fallback) {
        resolved.push(fallback);
    }
    let mut list = onec_client::ValueList::default();
    for topic in resolved {
        list.push(onec_client::ListItem::new(Value::String(topic)))
            .map_err(|e| e.to_string())?;
    }
    Ok(list)
}

pub(crate) fn open_help_live(
    mut session: Session,
    source: Live,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<Live, String>) {
    let hlinks = match resolve_help_links(&mut session, source.run.opened_form()) {
        Ok(l) => l,
        Err(e) => return (session, source, Err(e)),
    };
    let mut run = match session.form_open_params(
        &onec_client::FormTarget::Form("sysForm:Help".into()),
        &[],
        true,
    ) {
        Ok(r) => r,
        Err(e) => return (session, source, Err(e.to_string())),
    };
    session.form_opening_messages(&mut run);
    if let Err(e) = session.form_events(&mut run) {
        let w = format!("the events of the form were not read: {e}");
        run.view_mut().warnings.push(w);
    }
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let opening_id = run.instance_id().to_string();
    state.form_vars.remove(&opening_id);
    state.form_unique_keys.remove(&opening_id);
    state
        .form_add_props_override
        .retain(|(fid, _), _| fid != &opening_id);
    session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (s, r, ran_init, mut pending) = exec_handler(
        session,
        run,
        vec![("HLinks".to_string(), Value::ValueList(hlinks))],
        Entry::HelpInit,
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    (session, run) = (s, r);
    let mut failed = (ran_init.outcome != ClientOutcome::Done).then(|| ran_init.outcome.clone());
    push_start(&mut run, ran_init);
    let mut shown = true;
    if failed.is_none()
        && let Some(h) = run
            .form_event_chain(onec_client::FormEvent::OnOpen)
            .and_then(onec_client::FormEventChain::first_handler)
            .or_else(|| run.handler_of(onec_client::FormEvent::OnOpen))
            .map(str::to_string)
    {
        run.view_mut().opening = true;
        let carried = std::mem::take(&mut pending);
        let (s, r, ran, left) = exec_handler(
            session,
            run,
            carried,
            Entry::Open { handler: &h },
            &mut dialogs,
            Vec::new(),
            &opts.idle,
            state,
            opts.coverage.0.clone(),
        );
        (session, run) = (s, r);
        run.view_mut().opening = false;
        pending = left;
        shown = !ran
            .events
            .iter()
            .any(|e| matches!(e, ClientEvent::Form { form: 0, what, .. } if what == "not shown"));
        failed = (ran.outcome != ClientOutcome::Done).then(|| ran.outcome.clone());
        let v = run.view_mut();
        v.clients.push(ran);
        let i = v.clients.len() - 1;
        v.runs.push(Ran::Client(i));
    }
    observe_items(&mut session, &mut run, true);
    resolve_initial_current(&mut run, session.is_interface_85());
    if shown && failed.is_none() {
        (session, run, pending, failed) =
            document_complete(session, run, pending, &mut dialogs, opts, state);
    }
    let modified = run.view().modified;
    let help_live = Live {
        run,
        pending,
        shown,
        failed,
        modified,
    };
    (session, source, Ok(help_live))
}

fn resolve_initial_current(run: &mut onec_client::FormRun, is_v85: bool) {
    let view = run.snapshot();
    let cur = run.current().item;
    let invalid_ce = cur.is_some_and(|id| {
        !onec_client::current_item_valid(&view.item_states, view.layout.as_ref(), id)
    });
    if invalid_ce || (cur.is_none() && !is_v85) {
        let pages = run.current().pages;
        run.current_mut().item =
            onec_client::initial_current(&view.item_states, view.layout.as_ref(), &pages);
    }
}

pub(crate) fn refresh_help_live(
    mut session: Session,
    source: &onec_client::OpenedForm,
    help: Live,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let hlinks = match resolve_help_links(&mut session, source) {
        Ok(l) => l,
        Err(e) => return (session, help, Err(e)),
    };
    let Live {
        mut run,
        mut pending,
        shown,
        failed: _,
        modified: _,
    } = help;
    pending.retain(|(k, _)| fold_name(k) != "hlinks");
    pending.push(("HLinks".to_string(), Value::ValueList(hlinks)));
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let carried = std::mem::take(&mut pending);
    let (s, r, ran, left) = exec_handler(
        session,
        run,
        carried,
        Entry::HelpRefresh,
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    (session, run) = (s, r);
    pending = left;
    let mut failed = (ran.outcome != ClientOutcome::Done).then(|| ran.outcome.clone());
    push_start(&mut run, ran);
    if shown && failed.is_none() {
        (session, run, pending, failed) =
            document_complete(session, run, pending, &mut dialogs, opts, state);
    }
    let modified = run.view().modified;
    let err = failed.as_ref().map(|o| format!("{o:?}"));
    let help = Live {
        run,
        pending,
        shown,
        failed,
        modified,
    };
    (session, help, err.map_or(Ok(()), Err))
}

pub(crate) fn write_choice_live(
    mut session: Session,
    live: Live,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        mut modified,
    } = live;
    let change = with_pending(&run, &pending, &ObjectChange::default());
    let result = match checks_unsent(&pending)
        .and_then(|()| session.form_write_choice_call(&mut run, &change))
    {
        Ok(at) => {
            pending.clear();
            run.view_mut().runs.push(Ran::Call(at));
            match run.view().calls.get(at).map(|c| &c.outcome) {
                Some(o @ CallOutcome::Done { .. }) => {
                    if !write_refused(o) {
                        modified = false;
                        run.view_mut().modified = false;
                    }
                    Ok(())
                }
                Some(CallOutcome::Failed { text, .. }) => Err(text.clone()),
                Some(CallOutcome::Unknown(t)) => Err(t.clone()),
                None => Err("the call is not recorded".into()),
            }
        }
        Err(e) => Err(e.to_string()),
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

pub(crate) fn form_locked(run: &onec_client::FormRun) -> bool {
    run.locked()
}

pub(crate) fn command_live(
    mut session: Session,
    live: Live,
    name: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let plan = if run.view().read_only && run.modifies_data(name) {
        Err(format!(
            "the command {name} is not available: the form is read only"
        ))
    } else {
        run.plan(&onec_client::FormAction::Command(name.to_string()), true)
            .map_err(|e| e.to_string())
    };
    let plan = match plan {
        Ok(p) => p,
        Err(e) => {
            let live = Live {
                run,
                pending,
                shown,
                failed,
                modified,
            };
            return (session, live, Err(e));
        }
    };
    if run.modifies_data(name) {
        let referenced = run.main_reference().is_some_and(|r| !r.is_empty());
        let untouched =
            !modified && pending.is_empty() && run.view().calls.iter().all(|c| c.set.is_empty());
        let locked = if !referenced {
            Ok(())
        } else if untouched {
            session.form_lock(&mut run).map_err(|e| e.to_string())
        } else {
            Err(format!(
                "{name}: the lock of the object of a form changed before a command that modifies its data is not implemented in the replica"
            ))
        };
        if let Err(e) = locked {
            let live = Live {
                run,
                pending,
                shown,
                failed,
                modified,
            };
            return (session, live, Err(e));
        }
        run.view_mut().modified = true;
    }
    let result = match plan {
        Plan::Server {
            method,
            params,
            command,
        } => {
            let change = match method.place {
                onec_client::MethodPlace::Server => {
                    with_pending(&run, &pending, &ObjectChange::default())
                }
                onec_client::MethodPlace::ServerWithoutContext => ObjectChange::default(),
            };
            let sent = match method.place {
                onec_client::MethodPlace::Server => checks_unsent(&pending),
                onec_client::MethodPlace::ServerWithoutContext => Ok(()),
            };
            match sent.and_then(|()| {
                session.form_method_call(&mut run, &change, &method, &params, command, false)
            }) {
                Ok(at) => {
                    if method.place == onec_client::MethodPlace::Server {
                        pending.clear();
                    }
                    run.view_mut().runs.push(Ran::Call(at));
                    match run.view().calls.get(at).map(|c| &c.outcome) {
                        Some(CallOutcome::Done { .. }) => Ok(()),
                        Some(CallOutcome::Failed { text, .. }) => Err(text.clone()),
                        Some(CallOutcome::Unknown(t)) => Err(t.clone()),
                        None => Err("the call is not recorded".into()),
                    }
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Plan::Event(_) => Ok(()),
        Plan::Client { command, handler } => {
            let mut dialogs = Dialogs {
                answers: opts.answers.clone(),
                taken: 0,
            };
            let carried = std::mem::take(&mut pending);
            session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
            let (s, r, ran, left) = exec_handler(
                session,
                run,
                carried,
                Entry::Handler {
                    command: &command,
                    handler: &handler,
                },
                &mut dialogs,
                Vec::new(),
                &opts.idle,
                state,
                opts.coverage.0.clone(),
            );
            (session, run) = (s, r);
            pending = left;
            for kept in &mut state.kept {
                observe_items(&mut session, &mut kept.run, opts.observe);
            }
            let out = outcome_refusal(&ran.outcome);
            let v = run.view_mut();
            v.clients.push(ran);
            let i = v.clients.len() - 1;
            v.runs.push(Ran::Client(i));
            match out {
                None => Ok(()),
                Some(t) => Err(t),
            }
        }
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

pub(crate) fn notify_live(
    mut session: Session,
    live: Live,
    call: &NotifyCall,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    if let CloseResult::Unsupported(t) = &call.result {
        let e = format!(
            "{}: the value the form was closed with is not carried to the callback of its close: {t}",
            call.notify.procedure
        );
        return (session, live, Err(e));
    }
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let carried = std::mem::take(&mut pending);
    session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (s, r, ran, left) = exec_handler(
        session,
        run,
        carried,
        Entry::Notify(call),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    (session, run) = (s, r);
    pending = left;
    for kept in &mut state.kept {
        observe_items(&mut session, &mut kept.run, opts.observe);
    }
    let out = outcome_refusal(&ran.outcome);
    if out.is_none()
        && state.kept.is_empty()
        && run.current().item.is_none()
        && let Some(bar) = visible_command_bar(run.items())
    {
        run.current_mut().item = Some(bar);
    }
    let v = run.view_mut();
    v.clients.push(ran);
    let i = v.clients.len() - 1;
    v.runs.push(Ran::Client(i));
    let live = Live {
        run,
        pending,
        shown,
        failed,
        modified,
    };
    (session, live, out.map_or(Ok(()), Err))
}

pub(crate) fn close_live(
    mut session: Session,
    live: Live,
    all: bool,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<bool, String>) {
    if live.run.client_module().is_none() && (!live.modified || all) {
        return (session, live, Ok(true));
    }
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let carried = std::mem::take(&mut pending);
    session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (s, r, ran, left) = exec_handler(
        session,
        run,
        carried,
        Entry::Close(all),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    (session, run) = (s, r);
    pending = left;
    let closed = ran
        .events
        .iter()
        .any(|e| matches!(e, ClientEvent::Form { what, form: 0, .. } if what == "closed"));
    let out = outcome_refusal(&ran.outcome);
    let v = run.view_mut();
    v.clients.push(ran);
    let i = v.clients.len() - 1;
    v.runs.push(Ran::Client(i));
    let result = match out {
        None => Ok(closed),
        Some(t) => Err(t),
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldChange {
    Text(String),
    Clear,
    Toggle,
    Value(onec_client::Value),
}

enum Searched {
    Taken(onec_client::Value),
    Left,
}

type SearchParams = (Vec<(String, Value)>, Vec<(String, Value)>);

fn field_search_params(run: &FormRun, pending: &[(String, Value)], item: &str) -> SearchParams {
    let mut choice_params = Vec::new();
    let mut add_params = Vec::new();
    let push = |name: &str,
                val: Value,
                choice_params: &mut Vec<(String, Value)>,
                add_params: &mut Vec<(String, Value)>| {
        if let Some(field) = name.strip_prefix("Отбор.") {
            choice_params.push((field.to_string(), val));
        } else {
            add_params.push((name.to_string(), val));
        }
    };
    for (name, val) in run.choice_params(item) {
        push(name, val.clone(), &mut choice_params, &mut add_params);
    }
    if let Some((_, links)) = run.choice_links().iter().find(|(n, _)| n == item) {
        for l in links {
            let value = run
                .path_of(&l.path)
                .ok()
                .and_then(|p| {
                    pending
                        .iter()
                        .find(|(k, _)| *k == p)
                        .map(|(_, v)| v.clone())
                })
                .or_else(|| run.value_of(&l.path));
            let Some(val) = value else {
                continue;
            };
            if matches!(&val, Value::Undefined) || matches!(&val, Value::Ref(r) if r.is_empty()) {
                continue;
            }
            push(&l.name, val, &mut choice_params, &mut add_params);
        }
    }
    (choice_params, add_params)
}

fn search_text(
    session: &mut Session,
    run: &FormRun,
    pending: &[(String, Value)],
    item: &str,
    change: &FieldChange,
) -> Result<Option<Searched>, String> {
    let FieldChange::Text(text) = change else {
        return Ok(None);
    };
    let view = run.snapshot();
    let Some(it) = view.item_states.iter().find(|i| i.name == item) else {
        return Ok(None);
    };
    let Some(data) = it.data_path.clone() else {
        return Ok(None);
    };
    let (choice_params, add_params) = field_search_params(run, pending, item);
    if let Some(found) = current_line(run, it) {
        let (table, _, coll, _) = found?;
        let column = data
            .strip_prefix(table.as_str())
            .and_then(|c| c.strip_prefix('.'))
            .unwrap_or_default();
        let Some(ty) = run.coll_catalog_ref_type(coll, column) else {
            return Ok(None);
        };
        if onec_client::object::parse_ref(text).is_ok() {
            return Ok(None);
        }
        let hits = session
            .choice_by_string_with(&ty, it.choice_folders, &choice_params, &add_params, text)
            .map_err(|e| format!("the choice data of {item}: {e}"))?;
        return Ok(Some(match hits.as_slice() {
            [one] => Searched::Taken(one.value.clone()),
            _ => Searched::Left,
        }));
    }
    if let Some(ty) = run.enum_ref_type(&data) {
        let found = session
            .enum_search(&ty, text)
            .map_err(|e| format!("the search of {item}: {e}"))?;
        return Ok(found.is_empty().then_some(Searched::Left));
    }
    let Some(ty) = run.catalog_ref_type(&data) else {
        return Ok(None);
    };
    if text.is_empty() {
        return Ok(None);
    }
    let typed = run.typed(&onec_client::Assign {
        name: data,
        input: onec_client::Input::Text(text.clone()),
    });
    if typed.is_ok() {
        return Ok(None);
    }
    let hits = session
        .choice_by_string_with(&ty, it.choice_folders, &choice_params, &add_params, text)
        .map_err(|e| format!("the choice data of {item}: {e}"))?;
    Ok(Some(match hits.as_slice() {
        [one] => Searched::Taken(one.value.clone()),
        _ => Searched::Left,
    }))
}

pub(crate) fn pick_live(
    mut session: Session,
    mut live: Live,
    item: &str,
    text: &str,
    choice: &str,
    left: &mut bool,
) -> (Session, Live, Result<(), String>) {
    let id = live
        .run
        .snapshot()
        .item_states
        .iter()
        .find(|i| i.name == item)
        .map(|i| i.id);
    if let Some(id) = id {
        live.run.current_mut().item = Some(id);
    }
    let r = (|| {
        let view = live.run.snapshot();
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        let ty = it
            .data_path
            .as_deref()
            .and_then(|d| live.run.catalog_ref_type(d))
            .ok_or_else(|| {
                format!(
                    "pick in {item}: not a field of one reference to a catalog (not implemented)"
                )
            })?;
        let hits = session
            .choice_by_string(&ty, it.choice_folders, text)
            .map_err(|e| format!("the choice data of {item}: {e}"))?;
        *left = hits.len() != 1;
        if hits
            .iter()
            .any(|h| onec_client::choice::plain(&h.markup) == choice)
        {
            Err(format!(
                "pick in {item}: the choice of a value of the list is not implemented in the replica"
            ))
        } else {
            Err("В элементе управления отсутствует указанное значение.".to_string())
        }
    })();
    (session, live, r)
}

pub(crate) fn change_live(
    mut session: Session,
    live: Live,
    item: &str,
    change: &FieldChange,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        mut modified,
    } = live;
    if matches!(
        change,
        FieldChange::Text(_) | FieldChange::Value(_) | FieldChange::Clear
    ) && edit_of(&run, item)
        .and_then(|(_, at)| run.view().editing.get(at))
        .is_some_and(|(_, column, _)| column.is_empty())
    {
        if let Some(t) = run.find_item(item).and_then(|i| table_of(&run, i)) {
            run.current_mut().item = Some(t);
        }
        return (
            session,
            Live {
                run,
                pending,
                shown,
                failed,
                modified,
            },
            Err(format!("the row of the column {item} is not in edit")),
        );
    }
    let multiple = run.multiple_values(item).and_then(|_| {
        run.snapshot()
            .item_states
            .iter()
            .find(|i| i.name == item)
            .map(|i| (i.id, i.data_path.clone().unwrap_or_default()))
    });
    if let (Some((id, path)), FieldChange::Text(_) | FieldChange::Clear) = (multiple, change) {
        let result;
        (session, run, pending, result) = match change {
            FieldChange::Text(text) => {
                multiple_values_live(session, run, pending, item, id, &path, text, opts, state)
            }
            _ => multiple_values_clear(session, run, pending, item, id, &path, opts, state),
        };
        if result.is_ok() && marks_modified(&run, &path) {
            modified = true;
            run.view_mut().modified = true;
        }
        return (
            session,
            Live {
                run,
                pending,
                shown,
                failed,
                modified,
            },
            result,
        );
    }
    let found;
    let mut searched = false;
    let given = match search_text(&mut session, &run, &pending, item, change) {
        Ok(None) => Ok(change),
        Ok(Some(Searched::Taken(v))) => {
            searched = true;
            found = FieldChange::Value(v);
            Ok(&found)
        }
        Ok(Some(Searched::Left)) => Err(None),
        Err(e) => Err(Some(e)),
    };
    let left = matches!(given, Err(None));
    let target = match given {
        Ok(c) => field_target(&run, &pending, item, c),
        Err(e) => Err(e.unwrap_or_default()),
    };
    let result = match target {
        Err(_) if left => {
            state.text_left = true;
            if let FieldChange::Text(text) = change {
                editor_typed(&mut run, item, Some(text.clone()));
            }
            let id = run
                .snapshot()
                .item_states
                .iter()
                .find(|i| i.name == item)
                .map(|i| table_of(&run, i).unwrap_or(i.id));
            if let Some(id) = id {
                run.current_mut().item = Some(id);
            }
            Ok(())
        }
        Err(e) => Err(e),
        Ok(Target::Cell {
            id,
            table,
            edit,
            node,
        }) => match match node {
            Some(n) => run.set_node_on_client(&edit, n),
            None => run.set_cells_on_client(std::slice::from_ref(&edit)),
        } {
            Err(e) => Err(format!(
                "the change of {item} is not implemented in the replica: {e}"
            )),
            Ok(()) => {
                if marks_modified(&run, &table) {
                    modified = true;
                    run.view_mut().modified = true;
                }
                if cell_is_number(&run, item) || matches!(change, FieldChange::Text(_)) {
                    end_edit(&mut run, state, item);
                }
                if let Some(t) = run
                    .find_item(item)
                    .and_then(|i| table_of(&run, i))
                    .and_then(|t| run.item(t))
                    .map(|t| t.name.clone())
                {
                    if searched {
                        if !state.searched_into.contains(&t) {
                            state.searched_into.push(t);
                        }
                    } else {
                        state.searched_into.retain(|x| x != &t);
                    }
                }
                if matches!(
                    change,
                    FieldChange::Text(_) | FieldChange::Value(_) | FieldChange::Toggle
                ) && let Some(t) = run.find_item(item).and_then(|i| table_of(&run, i))
                {
                    let keep_table = matches!(change, FieldChange::Toggle | FieldChange::Value(_))
                        || run.items().iter().any(|i| {
                            i.tag == "field" && i.default_item && table_of(&run, i) == Some(t)
                        });
                    run.current_mut().table_mut(t).column = Some(item.to_string());
                    run.current_mut().item = keep_table.then_some(t);
                }
                let r;
                (session, run, pending, r) =
                    on_change_live(session, run, pending, item, id, opts, state);
                r
            }
        },
        Ok(Target::Untaken(id, cell)) => {
            if cell {
                end_edit(&mut run, state, item);
                if let Some(t) = run.find_item(item).and_then(|i| table_of(&run, i)) {
                    if let Some(name) = run.item(t).map(|it| it.name.clone()) {
                        state.searched_into.retain(|x| x != &name);
                    }
                    let keep_table = run.items().iter().any(|i| {
                        i.tag == "field" && i.default_item && table_of(&run, i) == Some(t)
                    });
                    run.current_mut().item = keep_table.then_some(t);
                }
            } else if let Some(next) = next_input_item(&run, id, state) {
                run.current_mut().item = next;
            }
            Ok(())
        }
        Ok(Target::Field(id, path, value)) => {
            if marks_modified(&run, &path) {
                modified = true;
                run.view_mut().modified = true;
            }
            if saved_in_settings(&run, &path) {
                run.view_mut().settings_data_modified = true;
            }
            match pending.iter_mut().find(|(p, _)| *p == path) {
                Some(p) => p.1 = value,
                None => pending.push((path, value)),
            }
            if let Err(e) = clear_linked(&run, &mut pending, item) {
                return (
                    session,
                    Live {
                        run,
                        pending,
                        shown,
                        failed,
                        modified,
                    },
                    Err(e),
                );
            }
            if matches!(change, FieldChange::Text(_) | FieldChange::Clear) {
                if in_popup_group(&run, id) {
                    run.current_mut().item = None;
                } else if let Some(next) = next_input_item(&run, id, state) {
                    run.current_mut().item = next;
                    if let Some(next_id) = next
                        && let Some(tbl) = run
                            .item(next_id)
                            .filter(|i| i.tag == "table" && inserts_on_entry(&run, &i.name))
                        && let Some(tpath) = tbl.data_path.clone()
                    {
                        let tname = tbl.name.clone();
                        if let Some(c) = items::collection_of_path(&run, &tpath)
                            && !run.coll_is_tree(c)
                            && run.coll_rows(c, None).is_ok_and(|rs| rs.is_empty())
                        {
                            if let Err(e) = entry_add_allowed(&run, &tname) {
                                return (
                                    session,
                                    Live {
                                        run,
                                        pending,
                                        shown,
                                        failed,
                                        modified,
                                    },
                                    Err(e),
                                );
                            }
                            if add_row(&mut run, &tname, c).is_ok() {
                                start_edit_new(&mut run, &tname);
                            }
                        }
                    }
                }
            }
            let r;
            (session, run, pending, r) =
                on_change_live(session, run, pending, item, id, opts, state);
            r
        }
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

fn clear_linked(
    run: &FormRun,
    pending: &mut Vec<(String, Value)>,
    item: &str,
) -> Result<(), String> {
    let Some(changed) = run.find_item(item).and_then(|i| i.data_path.clone()) else {
        return Ok(());
    };
    let linked: Vec<(String, String)> = run
        .choice_links()
        .iter()
        .filter(|(name, links)| {
            *name != item
                && links
                    .iter()
                    .any(|l| l.mode == "Clear" && fold_name(&l.web_path) == fold_name(&changed))
        })
        .filter_map(|(name, _)| Some((name.clone(), run.find_item(name)?.data_path.clone()?)))
        .collect();
    for (name, data) in linked {
        if run.catalog_ref_type(&data).is_none() {
            return Err(format!(
                "the clearing of the field {name} linked to {item} (a type other than one reference to a catalog) is \
not implemented in the replica"
            ));
        }
        let (path, value) = run
            .typed(&onec_client::Assign {
                name: data,
                input: onec_client::Input::Text(String::new()),
            })
            .map_err(|e| format!("the clearing of the field {name} linked to {item}: {e}"))?;
        match pending.iter_mut().find(|(p, _)| *p == path) {
            Some(p) => p.1 = value,
            None => pending.push((path, value)),
        }
    }
    Ok(())
}

fn add_multiple_values(
    ex: &mut Execution,
    bridge: &Shared,
    p: &onec_client::EventPlan,
    args: &[Arg],
) -> Result<(), Exception> {
    let flag = |a: Option<&Arg>| match a {
        Some(Arg::Place(pl)) => pl.temp_value(),
        _ => None,
    };
    if !matches!(flag(args.get(2)), Some(bsl_vm::Value::Bool(true))) {
        return Ok(());
    }
    let values = flag(args.get(1))
        .and_then(|v| bsl_stdlib::array_items(&v))
        .unwrap_or_default();
    let target = p.item.as_ref().and_then(|(id, _)| {
        let b = bridge.borrow();
        let it = b.run.item(*id)?;
        let column = b.run.multiple_values(&it.name)?.to_string();
        Some((it.data_path.clone()?, column))
    });
    let Some((path, column)) = target else {
        return Err(ex.error(HostError::text(
            "the field of several values has no data path",
            "the field of several values has no data path",
        )));
    };
    let Some(mut rows) = host_data(ex).map(|d| d.main.clone()) else {
        return Ok(());
    };
    for step in path.split('.') {
        rows = ex.get_member(&rows, step)?;
    }
    for v in values {
        let row = ex.call_method(&rows, "Добавить", &mut [], true)?;
        ex.set_member(&row, &column, v)?;
    }
    Ok(())
}

fn clear_rows(ex: &mut Execution) -> Result<(), Exception> {
    let Some((path, mut rows)) =
        host_data(ex).and_then(|d| Some((d.clear_rows.take()?, d.main.clone())))
    else {
        return Ok(());
    };
    for step in path.split('.') {
        rows = ex.get_member(&rows, step)?;
    }
    ex.call_method(&rows, "Очистить", &mut [], false)?;
    Ok(())
}

type Changed = (Session, FormRun, Vec<(String, Value)>, Result<(), String>);

fn on_change_live(
    mut session: Session,
    mut run: FormRun,
    mut pending: Vec<(String, Value)>,
    item: &str,
    id: i64,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> Changed {
    let handler = run
        .view()
        .handlers
        .iter()
        .find(|h| h.item.as_deref() == Some(item) && h.event == Some("ПриИзменении"))
        .cloned();
    let result = match handler {
        None => Ok(()),
        Some(h) if h.place != onec_client::HandlerPlace::Client => Err(format!(
            "the handler {} of ПриИзменении of {item} is not run here ({:?})",
            h.handler, h.place
        )),
        Some(h) => {
            let mut dialogs = Dialogs {
                answers: opts.answers.clone(),
                taken: 0,
            };
            let carried = std::mem::take(&mut pending);
            session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
            let (s, r, ran, left) = exec_handler(
                session,
                run,
                carried,
                Entry::Item {
                    item,
                    id,
                    handler: &h.handler,
                    click: None,
                },
                &mut dialogs,
                Vec::new(),
                &opts.idle,
                state,
                opts.coverage.0.clone(),
            );
            (session, run) = (s, r);
            pending = left;
            let out = outcome_refusal(&ran.outcome);
            push_start(&mut run, ran);
            out.map_or(Ok(()), Err)
        }
    };
    (session, run, pending, result)
}

#[allow(clippy::too_many_arguments)]
fn multiple_values_live(
    session: Session,
    mut run: FormRun,
    pending: Vec<(String, Value)>,
    item: &str,
    id: i64,
    path: &str,
    text: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> Changed {
    let event = "ДобавлениеМножественныхЗначений";
    let handler = run
        .view()
        .handlers
        .iter()
        .find(|h| h.item.as_deref() == Some(item) && h.event == Some(event))
        .cloned();
    let refused = |t: String| -> Result<(), String> { Err(t) };
    match handler {
        None => {
            let r = refused(format!(
                "the input of several values into {item} without a handler of {event} is not implemented in the replica"
            ));
            return (session, run, pending, r);
        }
        Some(h) if h.place != onec_client::HandlerPlace::Client => {
            let r = refused(format!(
                "the handler {} of {event} of {item} is not run here ({:?})",
                h.handler, h.place
            ));
            return (session, run, pending, r);
        }
        Some(_) => {}
    }
    if path.is_empty() {
        let r = refused(format!(
            "{item}: the field of several values has no data path"
        ));
        return (session, run, pending, r);
    }
    let action = onec_client::FormAction::Event {
        target: format!("{item}.{event}"),
        page: None,
        text: None,
    };
    let plan = match run.plan(&action, true) {
        Ok(Plan::Event(mut p)) => {
            p.text = Some(text.to_string());
            p
        }
        Ok(_) => {
            let r = refused(format!("{item}.{event} is no event"));
            return (session, run, pending, r);
        }
        Err(e) => {
            let r = refused(e.to_string());
            return (session, run, pending, r);
        }
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (session, mut run, ran, pending) = exec_handler(
        session,
        run,
        pending,
        Entry::Event(&plan),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    let out = outcome_refusal(&ran.outcome);
    push_start(&mut run, ran);
    if let Some(t) = out {
        return (session, run, pending, Err(t));
    }
    if let Some(next) = next_input_item(&run, id, state) {
        run.current_mut().item = next;
    }
    on_change_live(session, run, pending, item, id, opts, state)
}

#[allow(clippy::too_many_arguments)]
fn multiple_values_clear(
    session: Session,
    mut run: FormRun,
    pending: Vec<(String, Value)>,
    item: &str,
    id: i64,
    path: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> Changed {
    let client = run.view().handlers.iter().any(|h| {
        h.item.as_deref() == Some(item)
            && h.event == Some("ПриИзменении")
            && h.place == onec_client::HandlerPlace::Client
    });
    if !client {
        let r = Err(format!(
            "the clear of the field of several values {item} without a client handler of ПриИзменении is not \
             implemented in the replica"
        ));
        return (session, run, pending, r);
    }
    if path.is_empty() {
        let r = Err(format!(
            "{item}: the field of several values has no data path"
        ));
        return (session, run, pending, r);
    }
    if let Some(next) = next_input_item(&run, id, state) {
        run.current_mut().item = next;
    }
    state.clear_rows = Some(path.to_string());
    let changed = on_change_live(session, run, pending, item, id, opts, state);
    state.clear_rows = None;
    changed
}

pub(crate) fn html_click_live(
    mut session: Session,
    live: Live,
    item: &str,
    link: Option<&str>,
    index: Option<u32>,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let result = (|| {
        let (id, links) = items::field_links(&state.field_doms, &run, item)?;
        let anchor = match (link, index) {
            (Some(t), _) => links.iter().find(|(_, x)| x == t).map(|(n, _)| *n),
            (None, Some(i)) => links.get(i as usize).map(|(n, _)| *n),
            (None, None) => return Err("html_click without link or index".to_string()),
        }
        .ok_or_else(|| {
            let known: Vec<&str> = links.iter().map(|(_, t)| t.as_str()).collect();
            format!("no link {link:?} / {index:?} in the field {item} (links: {known:?})")
        })?;
        let h = run
            .view()
            .handlers
            .iter()
            .find(|h| h.item.as_deref() == Some(item) && h.event == Some("ПриНажатии"))
            .cloned()
            .ok_or_else(|| format!("the field {item} has no handler of ПриНажатии: the click follows the link (not implemented)"))?;
        if h.place != onec_client::HandlerPlace::Client {
            return Err(format!(
                "the handler {} of ПриНажатии is not run here ({:?})",
                h.handler, h.place
            ));
        }
        Ok((id, anchor, h.handler))
    })();
    let result = match result {
        Err(e) => Err(e),
        Ok((id, anchor, handler)) => {
            let mut dialogs = Dialogs {
                answers: opts.answers.clone(),
                taken: 0,
            };
            let carried = std::mem::take(&mut pending);
            session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
            let (s, r, ran, left) = exec_handler(
                session,
                run,
                carried,
                Entry::Item {
                    item,
                    id,
                    handler: &handler,
                    click: Some(anchor),
                },
                &mut dialogs,
                Vec::new(),
                &opts.idle,
                state,
                opts.coverage.0.clone(),
            );
            (session, run) = (s, r);
            pending = left;
            let out = outcome_refusal(&ran.outcome);
            push_start(&mut run, ran);
            match out {
                None => Ok(()),
                Some(t) => Err(t),
            }
        }
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

pub(crate) fn command_link_live(
    mut session: Session,
    link: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (
    Session,
    Vec<ClientEvent>,
    Option<ClientOutcome>,
    Result<(), String>,
) {
    let command = match session.command_by_url(link) {
        Ok(c) => c,
        Err(e) => return (session, Vec::new(), None, Err(e.to_string())),
    };
    if !command.param.is_empty() {
        return (
            session,
            Vec::new(),
            None,
            Err(format!(
                "the command {link} takes a parameter ({}): its run by a link, without a value of it, is not \
                 implemented (not observed)",
                command.param.join(", ")
            )),
        );
    }
    let handler = match session.command_handler(&command.id) {
        Ok(h) => h,
        Err(e) => return (session, Vec::new(), None, Err(e.to_string())),
    };
    let Some(run) = state.detached.as_ref().map(FormRun::detached_like) else {
        return (
            session,
            Vec::new(),
            None,
            Err("a command run by its link before the start of the client: not implemented".into()),
        );
    };
    let c = CommandRun {
        module: handler.module,
        text: handler.client,
        handler: handler.handler,
        link: link.to_string(),
        id: handler.id,
        server: handler.server,
        param: None,
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, _, ran, _) = exec_handler(
        session,
        run,
        Vec::new(),
        Entry::Command(&c),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    let result = match &ran.outcome {
        ClientOutcome::Done => Ok(()),
        other => Err(outcome_text(other)),
    };
    (session, ran.events, Some(ran.outcome), result)
}

pub(crate) fn object_command_live(
    mut session: Session,
    live: Live,
    id: &str,
    param: Value,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        run,
        pending,
        shown,
        failed,
        modified,
    } = live;
    let handler = match session.command_handler(id) {
        Ok(h) => h,
        Err(e) => {
            let live = Live {
                run,
                pending,
                shown,
                failed,
                modified,
            };
            return (session, live, Err(e.to_string()));
        }
    };
    let c = CommandRun {
        module: handler.module,
        text: handler.client,
        handler: handler.handler,
        link: String::new(),
        id: handler.id,
        server: handler.server,
        param: Some(param),
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, mut run, ran, pending) = exec_handler(
        session,
        run,
        pending,
        Entry::Command(&c),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    let result = match &ran.outcome {
        ClientOutcome::Done => Ok(()),
        other => Err(outcome_text(other)),
    };
    push_start(&mut run, ran);
    let live = Live {
        run,
        pending,
        shown,
        failed,
        modified,
    };
    (session, live, result)
}

pub(crate) fn planner_command(name: &str) -> Option<planner::StandardCommand> {
    planner::StandardCommand::of(name)
}

pub(crate) fn planner_live(
    mut session: Session,
    live: Live,
    item: &str,
    command: planner::StandardCommand,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let field = run
        .snapshot()
        .item_states
        .iter()
        .find(|i| i.name == item)
        .map(|i| (i.id, i.data_path.clone()));
    let result = match field {
        None => Err(format!("no item {item}")),
        Some((_, None)) => Err(format!("the planner field {item} shows no attribute")),
        Some((id, Some(attr))) => {
            let handler = run
                .view()
                .handlers
                .iter()
                .find(|h| {
                    h.item.as_deref() == Some(item)
                        && h.event == Some("ПриСменеТекущегоПериодаОтображения")
                })
                .cloned();
            match handler {
                Some(h) if h.place != onec_client::HandlerPlace::Client => Err(format!(
                    "the handler {} of ПриСменеТекущегоПериодаОтображения of {item} is not run here ({:?})",
                    h.handler, h.place
                )),
                h => {
                    let handler = h.map(|h| h.handler).unwrap_or_default();
                    let mut dialogs = Dialogs {
                        answers: opts.answers.clone(),
                        taken: 0,
                    };
                    let carried = std::mem::take(&mut pending);
                    session =
                        start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
                    let (s, r, ran, left) = exec_handler(
                        session,
                        run,
                        carried,
                        Entry::Planner {
                            item,
                            id,
                            attr: &attr,
                            handler: &handler,
                            command,
                        },
                        &mut dialogs,
                        Vec::new(),
                        &opts.idle,
                        state,
                        opts.coverage.0.clone(),
                    );
                    (session, run) = (s, r);
                    pending = left;
                    let out = outcome_refusal(&ran.outcome);
                    push_start(&mut run, ran);
                    match out {
                        None => Ok(()),
                        Some(t) => Err(t),
                    }
                }
            }
        }
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

pub(crate) fn page_live(
    mut session: Session,
    live: Live,
    page: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let column = column_activation(&run, page);
    let shown_page = if column.is_some() {
        None
    } else {
        run.find_item(page).map(|i| i.id)
    };
    let result = match column {
        Some(set) => {
            if let Some((table, name)) = set {
                run.current_mut().table_mut(table).column = Some(name);
            }
            Ok(())
        }
        None => match page_change(&run, page) {
            Err(e) => Err(e),
            Ok(None) => Ok(()),
            Ok(Some(change)) => {
                let handler = run
                    .view()
                    .handlers
                    .iter()
                    .find(|h| {
                        h.item.as_deref() == Some(change.group_name.as_str())
                            && h.event_en == Some("OnCurrentPageChange")
                    })
                    .cloned();
                match handler {
                    None => {
                        change.apply(&mut run);
                        Ok(())
                    }
                    Some(h) if h.place != onec_client::HandlerPlace::Client => Err(format!(
                        "the handler {} of ПриСменеСтраницы of {} is not run here ({:?})",
                        h.handler, change.group_name, h.place
                    )),
                    Some(_) => {
                        let action = onec_client::FormAction::Event {
                            target: format!("{}.ПриСменеСтраницы", change.group_name),
                            page: Some(change.page_name.clone()),
                            text: None,
                        };
                        match run.plan(&action, true) {
                            Ok(Plan::Event(p)) => {
                                change.apply(&mut run);
                                let mut dialogs = Dialogs {
                                    answers: opts.answers.clone(),
                                    taken: 0,
                                };
                                let carried = std::mem::take(&mut pending);
                                session = start_before_handler(
                                    session,
                                    &mut run,
                                    &mut dialogs,
                                    &opts.idle,
                                    state,
                                );
                                let (s, r, ran, left) = exec_handler(
                                    session,
                                    run,
                                    carried,
                                    Entry::Event(&p),
                                    &mut dialogs,
                                    Vec::new(),
                                    &opts.idle,
                                    state,
                                    opts.coverage.0.clone(),
                                );
                                (session, run) = (s, r);
                                pending = left;
                                let out = outcome_refusal(&ran.outcome);
                                push_start(&mut run, ran);
                                out.map_or(Ok(()), Err)
                            }
                            Ok(_) => Err(format!(
                                "the page change of {} is no event",
                                change.group_name
                            )),
                            Err(e) => Err(e.to_string()),
                        }
                    }
                }
            }
        },
    };
    let result = match (result, shown_page) {
        (Ok(()), Some(p)) => shown_lists(&mut session, &mut run, p),
        (r, _) => r,
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

fn shown_lists(session: &mut Session, run: &mut FormRun, page: i64) -> Result<(), String> {
    let under = |id: i64| {
        let mut at = run.item(id);
        for _ in 0..=run.items().len() {
            let Some(i) = at else { return false };
            if i.id == page {
                return true;
            }
            at = i.parent.and_then(|p| run.item(p));
        }
        false
    };
    let tables: Vec<i64> = run
        .items()
        .iter()
        .filter(|i| i.tag == "table" && under(i.id))
        .map(|i| i.id)
        .collect();
    for t in tables {
        session
            .form_list_shown(run, t)
            .map_err(|e| format!("the first portion of the list of the table {t}: {e}"))?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowAction {
    Find(Vec<(String, String)>),
    Activate(usize),
    Last,
    Expand,
    StartEdit,
    EndEdit { cancel: bool },
    Sort { asc: bool },
    Choose,
    Copy,
    Delete,
    Add,
    MoveUp,
    MoveDown,
}

fn tree_of(run: &FormRun, table: &str) -> Option<onec_client::Coll> {
    run.find_item(table)
        .filter(|i| i.tag == "table")
        .and_then(|i| i.data_path.clone())
        .and_then(|p| items::collection_of_path(run, &p))
        .filter(|c| run.coll_is_tree(*c))
}

fn walked_path(run: &FormRun, c: onec_client::Coll, open: &[i64], n: usize) -> Option<Vec<usize>> {
    let mut level = run.coll_rows(c, None).ok()?;
    level.first()?;
    let mut at = 0usize;
    let mut parent: Vec<usize> = Vec::new();
    for _ in 0..n {
        if at + 1 < level.len() {
            at += 1;
            continue;
        }
        let id = level.get(at).copied()?;
        let children = if open.contains(&id) {
            run.coll_rows(c, Some(id)).ok()?
        } else {
            Vec::new()
        };
        if children.is_empty() {
            break;
        }
        parent.push(at + 1);
        level = children;
        at = 0;
    }
    parent.push(at + 1);
    Some(parent)
}

pub(crate) fn row_live(
    mut session: Session,
    live: Live,
    table: &str,
    action: RowAction,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        mut modified,
    } = live;
    if matches!(
        action,
        RowAction::Add
            | RowAction::Copy
            | RowAction::Delete
            | RowAction::MoveUp
            | RowAction::MoveDown
            | RowAction::StartEdit
            | RowAction::Sort { .. }
    ) && closed_by_form(&run, table)
    {
        let live = Live {
            run,
            pending,
            shown,
            failed,
            modified,
        };
        return (
            session,
            live,
            Err(format!(
                "the table {table} is not available: the form is read only"
            )),
        );
    }
    let mut fail_after: Option<String> = None;
    let mut auto_edit = false;
    let before = run.current().item;
    if matches!(
        action,
        RowAction::Activate(_) | RowAction::Find(_) | RowAction::Last
    ) && let Err(e) = reread_changed_list(&mut session, &mut run, table, state)
    {
        return (
            session,
            Live {
                run,
                pending,
                shown,
                failed,
                modified,
            },
            Err(e),
        );
    }
    let tree = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .map(|i| i.id)
        .filter(|id| run.tree_root(*id).is_some());
    let event = match action {
        RowAction::Activate(n) if let Some(id) = tree => {
            let t = run.current_mut().table_mut(id);
            t.row = Some(Value::Undefined);
            t.selected = vec![Value::Undefined];
            table_activate_current(&mut run, state, table, before);
            if n > 0 {
                fail_after =
                    Some("В элементе управления отсутствует указанное значение.".to_string());
            }
            Ok(Some(("ПриАктивизацииСтроки", "OnActivateRow")))
        }
        RowAction::Activate(0) if empty_table(&mut session, &mut run, table) => {
            table_activate_current(&mut run, state, table, before);
            Ok(None)
        }
        RowAction::Activate(n)
            if n > 0
                && run
                    .find_item(table)
                    .filter(|i| i.tag == "table")
                    .is_some_and(|i| run.shown_list_without_rows(i.id)) =>
        {
            table_activate_current(&mut run, state, table, before);
            Err("В элементе управления отсутствует указанное значение.".to_string())
        }
        RowAction::Activate(_) | RowAction::Find(_) | RowAction::Last
            if list_table(&run, table).is_some() =>
        {
            list_select(&mut session, &mut run, table, &action)
                .map(|()| Some(("ПриАктивизацииСтроки", "OnActivateRow")))
        }
        RowAction::Find(_) => Err(format!(
            "a row of {table} by the texts of its cells (no dynamic list) is not implemented in the replica"
        )),
        RowAction::Last => Err(format!(
            "the last row of {table} (no dynamic list) is not implemented in the replica"
        )),
        RowAction::Copy if list_table(&run, table).is_some() => Ok(None),
        RowAction::Copy | RowAction::Delete => {
            copy_or_delete_row(&mut session, &mut run, table, action == RowAction::Copy).map(
                |copied| {
                    table_activate_current(&mut run, state, table, before);
                    if let Some((new_id, prev_id)) = copied {
                        let fid = run.instance_id().to_string();
                        state
                            .edit_new_rows
                            .retain(|(f, t, _, _)| f != &fid || t != table);
                        state.edit_new_rows.push((
                            fid,
                            table.to_string(),
                            new_id,
                            Some(Value::Number(onec_client::Decimal::from_i64(prev_id))),
                        ));
                    }
                    None
                },
            )
        }
        RowAction::MoveUp | RowAction::MoveDown => move_row(
            &mut session,
            &mut run,
            table,
            if action == RowAction::MoveUp { -1 } else { 1 },
        )
        .map(|()| None),
        RowAction::Sort { asc } => {
            let sorted = sort_rows(&mut session, &mut run, &mut pending, table, asc);
            let result = match sorted {
                Err(e) => Err(e),
                Ok(None) => Ok(()),
                Ok(Some(saved_data)) => {
                    let r;
                    (session, run, pending, r) = table_event_live(
                        session,
                        run,
                        pending,
                        table,
                        ("ПриИзменении", "OnChange"),
                        opts,
                        state,
                    );
                    if r.is_ok() && saved_data {
                        modified = true;
                        run.view_mut().modified = true;
                    }
                    r
                }
            };
            return (
                session,
                Live {
                    run,
                    pending,
                    shown,
                    failed,
                    modified,
                },
                result,
            );
        }
        RowAction::Add => {
            let handled =
                run.view().handlers.iter().any(|h| {
                    h.item.as_deref() == Some(table) && h.event_en == Some("BeforeAddRow")
                });
            let coll = run
                .find_item(table)
                .and_then(|i| i.data_path.clone())
                .and_then(|p| items::collection_of_path(&run, &p));
            if handled {
                if let Some(id) = run.find_item(table).map(|i| i.id) {
                    run.current_mut().item = Some(id);
                }
                Ok(Some(("ПередНачаломДобавления", "BeforeAddRow")))
            } else if let Some(c) = coll {
                let tid = run.find_item(table).map(|i| i.id);
                if let Some(tid) = tid
                    && inserts_on_entry(&run, table)
                    && !run.coll_is_tree(c)
                    && run.current().item != Some(tid)
                    && run.coll_rows(c, None).is_ok_and(|rs| rs.is_empty())
                {
                    let _ = add_row(&mut run, table, c);
                }
                let prev_row =
                    tid.and_then(|id| run.current().table(id).and_then(|t| t.row.clone()));
                let record_set = run.coll_is_record_set(c);
                let mut locked = Ok(());
                if record_set
                    && run.main_reference().is_some_and(|r| !r.is_empty())
                    && !form_locked(&run)
                {
                    locked = if run.view().calls.iter().any(|c| !c.set.is_empty()) {
                        Err(format!(
                            "{table}: the lock of the object of a form whose changes went to the server without a lock is not implemented in the replica"
                        ))
                    } else {
                        session.form_lock(&mut run).map_err(|e| e.to_string())
                    };
                }
                locked
                    .and_then(|()| add_row(&mut run, table, c))
                    .map(|new_id| {
                        let path = run.find_item(table).and_then(|i| i.data_path.clone());
                        if path.is_some_and(|p| marks_modified(&run, &p)) {
                            run.view_mut().modified = true;
                        }
                        start_edit_new(&mut run, table);
                        table_activate_current(&mut run, state, table, before);
                        let fid = run.instance_id().to_string();
                        state
                            .edit_new_rows
                            .retain(|(f, t, _, _)| f != &fid || t != table);
                        state
                            .edit_new_rows
                            .push((fid, table.to_string(), new_id, prev_row));
                        state.new_row = true;
                        Some(("ПриНачалеРедактирования", "OnStartEdit"))
                    })
            } else {
                Err(format!(
                    "the addition of a row to {table} without ПередНачаломДобавления is not implemented in the replica"
                ))
            }
        }
        RowAction::Expand => {
            let table_id = run
                .find_item(table)
                .filter(|i| i.tag == "table")
                .map(|i| i.id);
            let row = table_id.and_then(|id| run.current().table(id).and_then(|t| t.row.clone()));
            let group =
                table_id.and_then(|id| run.current().table(id).and_then(|t| t.group.clone()));
            let before_expand =
                run.view().handlers.iter().any(|h| {
                    h.item.as_deref() == Some(table) && h.event_en == Some("BeforeExpand")
                });
            match (tree_of(&run, table), row, group) {
                (Some(_), _, _) if before_expand => Err(format!(
                    "the expansion of a row of {table} with its handler of ПередРазвертыванием is not implemented in the replica"
                )),
                (Some(c), Some(Value::Number(n)), _) => match n.to_string().parse::<i64>() {
                    Ok(id) if run.coll_rows(c, Some(id)).is_ok_and(|r| !r.is_empty()) => {
                        let key = (run.instance_id().to_string(), table.to_string(), id);
                        if !state.expanded.contains(&key) {
                            state.expanded.push(key);
                        }
                        Ok(None)
                    }
                    _ => Err(format!(
                        "the expansion of a row of {table} without nested rows is not implemented in the replica"
                    )),
                },
                (Some(_), _, _) => Err(format!("the table {table} has no current row")),
                (None, _, Some(g))
                    if !before_expand
                        && let Some(tid) = table_id
                        && run.list_rows(tid).is_some() =>
                {
                    match session.form_list_expand_group(&mut run, tid, &g) {
                        Ok(()) => {
                            run.current_mut().item = Some(tid);
                            Ok(None)
                        }
                        Err(e) => Err(e.to_string()),
                    }
                }
                (None, _, _) => Err(format!(
                    "the expansion of a row of {table} (no value tree of the form data) is not implemented in the replica"
                )),
            }
        }
        RowAction::Activate(n) => {
            let v85 = session.is_interface_85();
            if let Err(e) = walk_rows_to(&mut session, &mut run, table, n) {
                return (
                    session,
                    Live {
                        run,
                        pending,
                        shown,
                        failed,
                        modified,
                    },
                    Err(e),
                );
            }
            let path = match tree_of(&run, table) {
                Some(c) => {
                    let open: Vec<i64> = state
                        .expanded
                        .iter()
                        .filter(|(f, t, _)| f == run.instance_id() && t == table)
                        .map(|(_, _, id)| *id)
                        .collect();
                    walked_path(&run, c, &open, n)
                }
                None => Some(vec![n + 1]),
            };
            match path {
                Some(path) => items::apply_selection(
                    &mut session,
                    &mut run,
                    &[Selection {
                        table: table.to_string(),
                        current: true,
                        rows: vec![SelectedRow::Number(path)],
                    }],
                )
                .map(|()| {
                    table_activate_current(&mut run, state, table, before);
                    if auto_edit_on_navigation(&mut run, table, v85) {
                        let fid = run.instance_id().to_string();
                        state
                            .edit_new_rows
                            .retain(|(f, t, _, _)| f != &fid || t != table);
                        auto_edit = true;
                    }
                    Some(("ПриАктивизацииСтроки", "OnActivateRow"))
                })
                .map_err(|e| e.to_string()),
                None => Err(format!("{table}: no row {} as shown", n + 1)),
            }
        }

        RowAction::Choose => {
            let row = run
                .find_item(table)
                .filter(|i| i.tag == "table")
                .map(|i| i.id)
                .and_then(|id| run.current().table(id).and_then(|t| t.row.clone()));
            let handled = run
                .view()
                .handlers
                .iter()
                .any(|h| h.item.as_deref() == Some(table) && h.event_en == Some("Selection"));
            let read_only = run
                .snapshot()
                .item_states
                .iter()
                .any(|i| i.name == table && i.read_only);
            if row.is_none() && empty_table(&mut session, &mut run, table) {
                Ok(None)
            } else if row.is_some()
                && handled
                && (read_only
                    || tree_of(&run, table).is_some()
                    || items::value_list_of_table(&run, table).is_some())
            {
                Ok(Some(("Выбор", "Selection")))
            } else {
                Err(format!(
                    "the choice of a row of {table} is not implemented in the replica"
                ))
            }
        }
        RowAction::StartEdit | RowAction::EndEdit { .. } => {
            let table_id = run
                .find_item(table)
                .filter(|i| i.tag == "table")
                .map(|i| i.id);
            table_activate_current(&mut run, state, table, before);
            let row = table_id.and_then(|id| run.current().table(id).and_then(|t| t.row.clone()));
            if row.is_none() {
                Err(format!("the table {table} has no current row"))
            } else if matches!(action, RowAction::StartEdit)
                && run
                    .view()
                    .editing
                    .iter()
                    .any(|(t, c, _)| t == table && !c.is_empty())
            {
                Err(
                    "Неподходящее состояние элемента управления для вызванного действия."
                        .to_string(),
                )
            } else if matches!(action, RowAction::StartEdit) {
                let fid = run.instance_id().to_string();
                state
                    .edit_new_rows
                    .retain(|(f, t, _, _)| f != &fid || t != table);
                start_edit(&mut run, table);
                Ok(Some(("ПриНачалеРедактирования", "OnStartEdit")))
            } else if !run
                .view()
                .editing
                .iter()
                .any(|(t, c, _)| t == table && !c.is_empty())
            {
                Err(format!("the table {table} has no row in edit"))
            } else {
                let cancel = matches!(action, RowAction::EndEdit { cancel: true });
                let result;
                (session, run, pending, result) = end_edit_row_live(
                    session, run, pending, table, table_id, row, cancel, opts, state,
                );
                return (
                    session,
                    Live {
                        run,
                        pending,
                        shown,
                        failed,
                        modified,
                    },
                    result,
                );
            }
        }
    };
    let event = match event {
        Ok(Some(ev)) if auto_edit => {
            let r;
            (session, run, pending, r) = table_event_live(
                session,
                run,
                pending,
                table,
                ("ПриНачалеРедактирования", "OnStartEdit"),
                opts,
                state,
            );
            r.map(|()| Some(ev))
        }
        other => other,
    };
    let result = match event {
        Err(e) => Err(e),
        Ok(None) => Ok(()),
        Ok(Some((ru, en))) => {
            let r;
            (session, run, pending, r) =
                table_event_live(session, run, pending, table, (ru, en), opts, state);
            r
        }
    };
    let result = match (result, fail_after) {
        (Ok(()), Some(e)) => Err(e),
        (r, _) => r,
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

fn copy_or_delete_row(
    session: &mut Session,
    run: &mut FormRun,
    table: &str,
    copy: bool,
) -> Result<Option<(i64, i64)>, String> {
    let what = if copy { "copy" } else { "deletion" };
    let tid = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .map(|i| i.id)
        .ok_or_else(|| format!("no table {table}"))?;
    let path = run
        .find_item(table)
        .and_then(|i| i.data_path.clone())
        .unwrap_or_default();
    let c = items::collection_of_path(run, &path).ok_or_else(|| {
        format!("the {what} of a row of {table} (no collection of the form data) is not implemented in the replica")
    })?;
    if run.coll_is_tree(c) {
        return Err(format!(
            "the {what} of a row of the tree {table} is not implemented in the replica"
        ));
    }
    let handled = ["BeforeDeleteRow", "AfterDeleteRow", "BeforeAddRow"]
        .iter()
        .find(|e| {
            run.view()
                .handlers
                .iter()
                .any(|h| h.item.as_deref() == Some(table) && h.event_en == Some(**e))
        });
    if let Some(e) = handled {
        return Err(format!(
            "the {what} of a row of {table} with its handler of {e} is not implemented in the replica"
        ));
    }
    let rows = run.coll_rows(c, None)?;
    let row = run
        .current()
        .table(tid)
        .and_then(|t| t.row.clone())
        .and_then(|v| match v {
            Value::Number(n) => n.to_string().parse::<i64>().ok(),
            _ => None,
        });
    let Some((at, current)) = row.and_then(|r| rows.iter().position(|x| *x == r).map(|at| (at, r)))
    else {
        run.current_mut().item = Some(tid);
        return Err(if rows.is_empty() {
            format!(
                "{table}: no row to {}, the table shows no rows",
                if copy { "copy" } else { "delete" }
            )
        } else {
            format!("the table {table} has no current row")
        });
    };
    let referenced = run.main_reference().is_some_and(|r| !r.is_empty());
    if referenced && !form_locked(run) {
        if run.view().calls.iter().any(|c| !c.set.is_empty()) {
            return Err(format!(
                "{table}: the lock of the object of a form whose changes went to the server without a lock is not implemented in the replica"
            ));
        }
        session.form_lock(run).map_err(|e| e.to_string())?;
    }
    let copied = if copy {
        let new = run.coll_insert(c, None, Some(at + 1))?;
        for (k, col) in run.coll_columns(c).iter().enumerate() {
            if col.read_only {
                continue;
            }
            if let onec_client::Cell::Value(v) = run.coll_cell(c, current, k)? {
                run.coll_set(c, new, k, v)?;
            }
        }
        run.current_mut().table_mut(tid).row =
            Some(Value::Number(onec_client::Decimal::from_i64(new)));
        start_edit(run, table);
        Some((new, current))
    } else {
        run.coll_remove(c, None, at)?;
        let rem = run.coll_rows(c, None)?;
        run.current_mut().table_mut(tid).row = rem
            .get(at)
            .or_else(|| rem.last())
            .map(|&id| Value::Number(onec_client::Decimal::from_i64(id)));
        None
    };
    if marks_modified(run, &path) {
        run.view_mut().modified = true;
    }
    Ok(copied)
}

fn add_row(run: &mut FormRun, table: &str, c: onec_client::Coll) -> Result<i64, String> {
    let tid = run
        .find_item(table)
        .map(|i| i.id)
        .ok_or_else(|| format!("no table {table}"))?;
    let id = run.coll_add_by_user(c, tid)?;
    run.current_mut().table_mut(tid).row = Some(Value::Number(onec_client::Decimal::from_i64(id)));
    run.current_mut().item = Some(tid);
    Ok(id)
}

fn move_row(
    session: &mut Session,
    run: &mut FormRun,
    table: &str,
    delta: i64,
) -> Result<(), String> {
    let tid = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .map(|i| i.id)
        .ok_or_else(|| format!("no table {table}"))?;
    let path = run
        .find_item(table)
        .and_then(|i| i.data_path.clone())
        .unwrap_or_default();
    let c = items::collection_of_path(run, &path).ok_or_else(|| {
        format!("moving a row of {table} (no collection of the form data) is not implemented in the replica")
    })?;
    if run.coll_is_tree(c) {
        return Err(format!(
            "moving a row of the tree {table} is not implemented in the replica"
        ));
    }
    let rows = run.coll_rows(c, None)?;
    let row = run
        .current()
        .table(tid)
        .and_then(|t| t.row.clone())
        .and_then(|v| match v {
            Value::Number(n) => n.to_string().parse::<i64>().ok(),
            _ => None,
        });
    let Some((at, _)) = row.and_then(|r| rows.iter().position(|x| *x == r).map(|at| (at, r)))
    else {
        return Err(if rows.is_empty() {
            format!("{table}: no row to move, the table shows no rows")
        } else {
            format!("the table {table} has no current row")
        });
    };
    if (delta < 0 && at == 0) || (delta > 0 && at + 1 >= rows.len()) {
        return Ok(());
    }
    let referenced = run.main_reference().is_some_and(|r| !r.is_empty());
    if referenced && !form_locked(run) {
        if run.view().calls.iter().any(|c| !c.set.is_empty()) {
            return Err(format!(
                "{table}: the lock of the object of a form whose changes went to the server without a lock is not implemented in the replica"
            ));
        }
        session.form_lock(run).map_err(|e| e.to_string())?;
    }
    run.coll_move(c, at, delta)?;
    if marks_modified(run, &path) {
        run.view_mut().modified = true;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn end_edit_row_live(
    mut session: Session,
    mut run: FormRun,
    mut pending: Vec<(String, Value)>,
    table: &str,
    table_id: Option<i64>,
    row: Option<Value>,
    cancel: bool,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> Changed {
    let fid = run.instance_id().to_string();
    let cur_row_id = row.as_ref().and_then(|v| match v {
        Value::Number(n) => n.to_string().parse::<i64>().ok(),
        _ => None,
    });
    let new_entry = state
        .edit_new_rows
        .iter()
        .position(|(f, t, id, _)| f == &fid && t == table && cur_row_id == Some(*id));
    let is_new_row = new_entry.is_some();

    let before_end = run
        .view()
        .handlers
        .iter()
        .any(|h| h.item.as_deref() == Some(table) && h.event_en == Some("BeforeEditEnd"));
    if before_end {
        state.new_row = is_new_row;
        state.edit_cancel = cancel;
        state.edit_end_refused = false;
        let r;
        (session, run, pending, r) = table_event_live_outcome(
            session,
            run,
            pending,
            table,
            ("ПередОкончаниемРедактирования", "BeforeEditEnd"),
            opts,
            state,
        );
        match r {
            Err(e) => return (session, run, pending, Err(e)),
            Ok(threw) if threw || state.edit_end_refused => {
                return (session, run, pending, Ok(()));
            }
            Ok(_) => {}
        }
    }

    if !cancel {
        run.view_mut()
            .editing
            .retain(|(t, _, typed)| t != table || typed.is_some());
        let still_editing = run
            .view()
            .editing
            .iter()
            .any(|(t, c, _)| t == table && !c.is_empty());
        if !still_editing {
            state
                .edit_new_rows
                .retain(|(f, t, _, _)| f != &fid || t != table);
        }
        state.new_row = is_new_row;
        state.edit_cancel = false;
        return table_event_live(
            session,
            run,
            pending,
            table,
            ("ПриОкончанииРедактирования", "OnEditEnd"),
            opts,
            state,
        );
    }

    run.view_mut().editing.retain(|(t, _, _)| t != table);
    let removed_new = if let Some(pos) = new_entry {
        let (_, _, new_id, saved_prev) = state.edit_new_rows.remove(pos);
        if let Some(tid) = table_id
            && let Some(path) = run.item(tid).and_then(|i| i.data_path.clone())
            && let Some(c) = items::collection_of_path(&run, &path)
        {
            let next_row = if run.coll_is_tree(c) {
                match remove_tree_row(&mut run, c, new_id, saved_prev) {
                    Ok(next) => next,
                    Err(e) => return (session, run, pending, Err(e)),
                }
            } else {
                let rows = match run.coll_rows(c, None) {
                    Ok(r) => r,
                    Err(e) => return (session, run, pending, Err(e)),
                };
                let view_before = run
                    .current()
                    .table(tid)
                    .and_then(|t| t.filtered_rows.clone())
                    .unwrap_or_else(|| rows.clone());
                let view_idx = view_before.iter().position(|&id| id == new_id);
                if let Some(idx) = rows.iter().position(|&id| id == new_id)
                    && let Err(e) = run.coll_remove(c, None, idx)
                {
                    return (session, run, pending, Err(e));
                }
                let rem = match run.coll_rows(c, None) {
                    Ok(r) => r,
                    Err(e) => return (session, run, pending, Err(e)),
                };
                let view_after =
                    if let Some(flt) = run.current_mut().table_mut(tid).filtered_rows.as_mut() {
                        flt.retain(|&id| id != new_id && rem.contains(&id));
                        flt.clone()
                    } else {
                        rem
                    };
                let saved_ok = saved_prev
                    .as_ref()
                    .and_then(|v| match v {
                        Value::Number(n) => n.to_string().parse::<i64>().ok(),
                        _ => None,
                    })
                    .filter(|id| view_after.contains(id));
                let chosen = saved_ok
                    .or_else(|| view_idx.and_then(|i| view_after.get(i).copied()))
                    .or_else(|| {
                        view_idx
                            .and_then(|i| i.checked_sub(1))
                            .and_then(|i| view_after.get(i).copied())
                    });
                chosen.map(|id| Value::Number(onec_client::Decimal::from_i64(id)))
            };
            let t = run.current_mut().table_mut(tid);
            t.row = next_row.clone();
            t.selected = next_row.into_iter().collect();
            run.current_mut().item = Some(tid);
            true
        } else {
            false
        }
    } else {
        false
    };

    if removed_new {
        let r;
        (session, run, pending, r) = table_event_live(
            session,
            run,
            pending,
            table,
            ("ПриАктивизацииСтроки", "OnActivateRow"),
            opts,
            state,
        );
        if let Err(e) = r {
            return (session, run, pending, Err(e));
        }
    }

    state.new_row = is_new_row;
    state.edit_cancel = true;
    table_event_live(
        session,
        run,
        pending,
        table,
        ("ПриОкончанииРедактирования", "OnEditEnd"),
        opts,
        state,
    )
}

fn find_tree_node(
    run: &FormRun,
    c: onec_client::Coll,
    parent: Option<i64>,
    target: i64,
) -> Result<Option<(Option<i64>, usize)>, String> {
    let rows = run.coll_rows(c, parent)?;
    for (idx, id) in rows.into_iter().enumerate() {
        if id == target {
            return Ok(Some((parent, idx)));
        }
        if let Some(found) = find_tree_node(run, c, Some(id), target)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn remove_tree_row(
    run: &mut FormRun,
    c: onec_client::Coll,
    new_id: i64,
    saved_prev: Option<Value>,
) -> Result<Option<Value>, String> {
    let found = find_tree_node(run, c, None, new_id)?;
    let Some((parent, idx)) = found else {
        return Ok(saved_prev);
    };
    run.coll_remove(c, parent, idx)?;
    if let Some(prev) = saved_prev
        && let Value::Number(ref n) = prev
        && let Ok(pid) = n.to_string().parse::<i64>()
        && find_tree_node(run, c, None, pid)?.is_some()
    {
        return Ok(Some(prev));
    }
    let siblings = run.coll_rows(c, parent)?;
    let chosen = siblings
        .get(idx)
        .copied()
        .or_else(|| idx.checked_sub(1).and_then(|i| siblings.get(i).copied()))
        .or(parent);
    Ok(chosen.map(|id| Value::Number(onec_client::Decimal::from_i64(id))))
}

fn sort_column_item<'a>(
    run: &'a FormRun,
    tid: i64,
    col_name: &str,
) -> Option<&'a onec_client::FormItem> {
    let cf = run.find_item(col_name)?;
    if cf.id == tid {
        return None;
    }
    let mut in_cell_group = (cf.kind.as_deref() == Some("ColumnGroup")
        && cf.grouping.as_deref() == Some("InCell"))
    .then_some(cf.id);
    let mut cur = cf.parent;
    let mut under_table = false;
    while let Some(pid) = cur {
        if pid == tid {
            under_table = true;
            break;
        }
        let parent = run.item(pid)?;
        if parent.kind.as_deref() == Some("ColumnGroup")
            && parent.grouping.as_deref() == Some("InCell")
        {
            in_cell_group = Some(parent.id);
        }
        cur = parent.parent;
    }
    if !under_table {
        return None;
    }
    if let Some(gid) = in_cell_group {
        let mut checkbox: Option<&onec_client::FormItem> = None;
        for item in run.items() {
            if item.tag != "field" {
                continue;
            }
            let mut p = item.parent;
            let mut in_group = false;
            while let Some(pid) = p {
                if pid == gid {
                    in_group = true;
                    break;
                }
                if pid == tid {
                    break;
                }
                p = run.item(pid).and_then(|x| x.parent);
            }
            if !in_group {
                continue;
            }
            match item.kind.as_deref() {
                Some("LabelField" | "InputField") => return Some(item),
                Some("CheckBoxField") if checkbox.is_none() => checkbox = Some(item),
                _ => {}
            }
        }
        return checkbox;
    }
    (cf.tag == "field"
        && matches!(
            cf.kind.as_deref(),
            Some("LabelField" | "InputField" | "CheckBoxField")
        ))
    .then_some(cf)
}

pub(crate) fn sort_available(run: &FormRun, table: &str) -> bool {
    let Some(tbl) = run.find_item(table).filter(|i| i.tag == "table") else {
        return true;
    };
    if list_table(run, table).is_some() {
        return true;
    }
    let read_only = tbl.read_only
        || run
            .snapshot()
            .item_states
            .iter()
            .any(|i| i.name == table && i.read_only)
        || closed_by_form(run, table);
    if read_only || !tbl.change_row_order {
        return false;
    }
    let tid = tbl.id;
    let current = run.current();
    let Some(cur) = current.table(tid) else {
        return false;
    };
    let Some(field) = cur
        .column
        .as_deref()
        .and_then(|c| sort_column_item(run, tid, c))
    else {
        return false;
    };
    let prefix = format!(
        "{}.",
        tbl.data_path.as_deref().unwrap_or_default().to_lowercase()
    );
    let direct = field.data_path.as_deref().is_some_and(|p| {
        let p = p.to_lowercase();
        p.strip_prefix(&prefix)
            .is_some_and(|rel| !rel.is_empty() && !rel.contains('.'))
    });
    if !direct {
        return false;
    }
    let multiple = run
        .view()
        .layout
        .as_ref()
        .is_some_and(|l| l.table_multiple_choice(table));
    if multiple {
        !cur.selected.is_empty()
    } else {
        cur.row.is_some()
    }
}

fn sort_rows(
    session: &mut Session,
    run: &mut FormRun,
    pending: &mut Vec<(String, Value)>,
    table: &str,
    asc: bool,
) -> Result<Option<bool>, String> {
    let tbl = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .cloned()
        .ok_or_else(|| format!("no table {table}"))?;
    let tid = tbl.id;
    if list_table(run, table).is_some() {
        return Ok(None);
    }
    let read_only = tbl.read_only
        || run
            .snapshot()
            .item_states
            .iter()
            .any(|i| i.name == table && i.read_only)
        || closed_by_form(run, table);
    if read_only || !tbl.change_row_order {
        return Ok(None);
    }
    let path = tbl.data_path.clone().unwrap_or_default();
    let c = items::collection_of_path(run, &path).ok_or_else(|| {
        format!(
            "sorting {table} (no collection of the form data) is not implemented in the replica"
        )
    })?;
    if run.coll_is_tree(c) {
        return Err(format!(
            "sorting the tree {table} is not implemented in the replica"
        ));
    }
    let saved_data = marks_modified(run, &path);
    let referenced = run.main_reference().is_some_and(|r| !r.is_empty());
    if saved_data && referenced && !form_locked(run) {
        if run.view().calls.iter().any(|call| !call.set.is_empty()) {
            return Err(format!(
                "{table}: the lock of the object of a form whose changes went to the server without a lock is not implemented in the replica"
            ));
        }
        session.form_lock(run).map_err(|e| e.to_string())?;
    }
    let Some(col_name) = run.current().table(tid).and_then(|t| t.column.clone()) else {
        return Ok(None);
    };
    let Some(field_item) = sort_column_item(run, tid, &col_name) else {
        return Ok(None);
    };
    let Some(col_path) = field_item.data_path.as_deref() else {
        return Ok(None);
    };
    let tbl_prefix = format!("{}.", path.to_lowercase());
    let col_lower = col_path.to_lowercase();
    let Some(rel) = col_lower.strip_prefix(&tbl_prefix) else {
        return Ok(None);
    };
    if rel.is_empty() || rel.contains('.') {
        return Ok(None);
    }
    let Some(field_id) = run
        .coll_columns(c)
        .into_iter()
        .find(|f| {
            f.name.as_deref().is_some_and(|n| n.to_lowercase() == rel)
                || f.name_ru
                    .as_deref()
                    .is_some_and(|n| n.to_lowercase() == rel)
        })
        .map(|f| f.id)
    else {
        return Ok(None);
    };
    session
        .sort_collection(run, c, &[(field_id, asc)], pending)
        .map_err(|e| e.to_string())?;
    pending.clear();
    if run
        .current()
        .table(tid)
        .and_then(|t| t.filtered_rows.as_ref())
        .is_some()
        && let Ok(rows) = run.coll_rows(c, None)
        && let Some(flt) = run.current_mut().table_mut(tid).filtered_rows.as_mut()
    {
        let kept: Vec<i64> = rows.into_iter().filter(|id| flt.contains(id)).collect();
        *flt = kept;
    }
    Ok(Some(saved_data))
}

fn list_table(run: &FormRun, table: &str) -> Option<i64> {
    let id = run.find_item(table).filter(|i| i.tag == "table")?.id;
    run.list_rows(id).map(|_| id)
}

fn list_cell_text(run: &FormRun, v: &Value) -> Option<String> {
    Some(match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "Да" } else { "Нет" }.to_string(),
        Value::Ref(r) if r.is_empty() => String::new(),
        Value::Ref(r) => run.presentation_of(r)?,
        Value::Undefined | Value::Null => String::new(),
        _ => return None,
    })
}

fn text_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while let Some(c) = t.get(j) {
        match p.get(i) {
            Some(x) if *x == '?' || x == c => {
                i += 1;
                j += 1;
            }
            Some('*') => {
                star = Some(i);
                mark = j;
                i += 1;
            }
            _ => match star {
                Some(s) => {
                    i = s + 1;
                    mark += 1;
                    j = mark;
                }
                None => return false,
            },
        }
    }
    p.iter().skip(i).all(|c| *c == '*')
}

fn walk_rows_to(
    session: &mut Session,
    run: &mut FormRun,
    table: &str,
    n: usize,
) -> Result<(), String> {
    let Some(c) = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .and_then(|i| i.data_path.clone())
        .and_then(|p| items::collection_of_path(run, &p))
        .filter(|c| !run.coll_is_tree(*c))
    else {
        return Ok(());
    };
    let Ok(ids) = run.coll_rows(c, None) else {
        return Ok(());
    };
    for id in ids.into_iter().take(n.saturating_add(1)) {
        session
            .coll_receive(run, c, id)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn reread_changed_list(
    session: &mut Session,
    run: &mut FormRun,
    table: &str,
    state: &mut ClientState,
) -> Result<(), String> {
    let Some(item) = run.find_item(table).filter(|i| i.tag == "table").cloned() else {
        return Ok(());
    };
    if !run.has_dynamic_list(item.id) {
        return Ok(());
    }
    let fid = run.instance_id().to_string();
    let attr = item.data_path.as_deref().map(fold_name);
    let marked = state
        .lists_changed
        .iter()
        .position(|(f, n)| *f == fid && Some(fold_name(n)) == attr);
    if marked.is_none() && !run.list_order_unread(item.id) {
        return Ok(());
    }
    if let Some(at) = marked {
        state.lists_changed.remove(at);
    }
    session
        .form_list_reread(run, item.id)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn list_select(
    session: &mut Session,
    run: &mut FormRun,
    table: &str,
    action: &RowAction,
) -> Result<(), String> {
    session.form_items(run).map_err(|e| e.to_string())?;
    let id = list_table(run, table).ok_or_else(|| format!("{table}: no dynamic list"))?;
    if run.list_order_unread(id) {
        return Err(format!(
            "{table}: the rows of a list ordered with no current row are not read again in the replica (not observed)"
        ));
    }
    if matches!(action, RowAction::Activate(_)) && !run.list_at_start(id) {
        session
            .form_list_first(run, id)
            .map_err(|e| e.to_string())?;
    }
    if *action == RowAction::Last {
        session.form_list_last(run, id).map_err(|e| e.to_string())?;
    }
    let mut rows = run.list_rows(id).unwrap_or_default();
    let activate_row = |session: &mut Session,
                        run: &mut FormRun,
                        row: &onec_client::formcall::ListRow|
     -> Result<(), String> {
        if let Some(record) = row.key.is_none().then(|| row.record.clone()).flatten() {
            let t = run.current_mut().table_mut(id);
            t.row = None;
            t.selected = Vec::new();
            t.record = Some(record);
            t.group = None;
            run.current_mut().item = Some(id);
            return Ok(());
        }
        if let Some(group) = row.key.is_none().then(|| row.group.clone()).flatten() {
            let t = run.current_mut().table_mut(id);
            t.row = None;
            t.selected = Vec::new();
            t.record = None;
            t.group = Some(group);
            run.current_mut().item = Some(id);
            return Ok(());
        }
        if matches!(row.key, Some(Value::Undefined)) {
            let t = run.current_mut().table_mut(id);
            t.row = Some(Value::Undefined);
            t.selected = Vec::new();
            t.record = None;
            t.group = None;
            run.current_mut().item = Some(id);
            return Ok(());
        }
        let key = match row.key.as_ref() {
            Some(Value::Ref(r)) => r.clone(),
            other => {
                return Err(format!(
                    "{table}: a row of the list without a reference ({other:?})"
                ));
            }
        };
        run.current_mut().table_mut(id).group = None;
        items::apply_selection(
            session,
            run,
            &[Selection {
                table: table.to_string(),
                current: true,
                rows: vec![SelectedRow::Ref(key)],
            }],
        )
        .map_err(|e| e.to_string())?;
        run.current_mut().item = Some(id);
        Ok(())
    };
    let at = match action {
        RowAction::Activate(n) => {
            const MAX_PAGES: usize = 25;
            for _ in 0..MAX_PAGES {
                if *n < rows.len() {
                    break;
                }
                match session.form_list_more(run, id) {
                    Ok(true) => rows = run.list_rows(id).unwrap_or_default(),
                    Ok(false) => break,
                    Err(e) => return Err(e.to_string()),
                }
            }
            if *n < rows.len() {
                *n
            } else {
                if let Some(last) = rows.last() {
                    let _ = activate_row(session, run, last);
                } else {
                    run.current_mut().item = Some(id);
                }
                return Err(format!(
                    "{table}: no row {} in the list ({} rows)",
                    n + 1,
                    rows.len()
                ));
            }
        }
        RowAction::Find(want) => {
            if run
                .items()
                .iter()
                .any(|i| table_of(run, i) == Some(id) && i.title.is_none())
            {
                session.form_layout(run);
            }
            let layout = run.view().layout.as_ref();
            let title_of = |i: &&onec_client::FormItem| {
                i.title
                    .clone()
                    .or_else(|| layout.and_then(|l| l.titles.get(&i.name).cloned()))
            };
            let mut fields = Vec::with_capacity(want.len());
            for (title, pattern) in want {
                let field = run
                    .items()
                    .iter()
                    .filter(|i| table_of(run, i) == Some(id))
                    .find(|i| title_of(i).as_deref() == Some(title.as_str()))
                    .and_then(|i| i.data_path.as_deref())
                    .and_then(|p| p.rsplit('.').next())
                    .map(str::to_string)
                    .ok_or_else(|| format!("{table}: no column titled {title}"))?;
                fields.push((field, pattern));
            }
            const MAX_PAGES: usize = 25;
            let mut found = None;
            let mut checked = 0usize;
            for _ in 0..=MAX_PAGES {
                for (k, r) in rows.iter().enumerate().skip(checked) {
                    let mut all = true;
                    for (field, pattern) in &fields {
                        let Some((_, _, v)) = r
                            .cells
                            .iter()
                            .find(|(ru, en, _)| same(ru, field) || same(en, field))
                        else {
                            return Err(format!(
                                "{table}: no field {field} in the rows of the list"
                            ));
                        };
                        let text = match v {
                            Some(v) => list_cell_text(run, v).ok_or_else(|| {
                                format!(
                                    "{table}: the text of the field {field} is not made by the replica"
                                )
                            })?,
                            None => {
                                return Err(format!(
                                    "{table}: the field {field} is not read by the replica"
                                ));
                            }
                        };
                        if !text_matches(pattern, &text) {
                            all = false;
                            break;
                        }
                    }
                    if all {
                        found = Some(k);
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
                checked = rows.len();
                match session.form_list_more(run, id) {
                    Ok(true) => rows = run.list_rows(id).unwrap_or_default(),
                    Ok(false) => break,
                    Err(e) => return Err(e.to_string()),
                }
            }
            match found {
                Some(k) => k,
                None => {
                    if let Some(last) = rows.last() {
                        let _ = activate_row(session, run, last);
                    }
                    return Err(format!(
                        "{table}: no row of the first portion of the list with these texts"
                    ));
                }
            }
        }
        RowAction::Last => match rows.len() {
            0 => {
                run.current_mut().item = Some(id);
                return Ok(());
            }
            n => n - 1,
        },
        _ => return Err(format!("{table}: not a choice of a row")),
    };
    let row = rows
        .get(at)
        .ok_or_else(|| format!("{table}: row {} disappeared", at + 1))?;
    activate_row(session, run, row)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListChosen {
    NotList,
    Open(onec_client::Ref),
    Done,
}

enum ListAct {
    NotList,
    Enter(i64, onec_client::Ref, u32, bool),
    Up(i64),
    Value,
    Open(onec_client::Ref),
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn list_choose_live(
    mut session: Session,
    live: Live,
    table: &str,
    for_choice: bool,
    opts: &ClientOptions,
    state: &mut ClientState,
    out: &mut Option<ListChosen>,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let act = match list_table(&run, table) {
        None => Ok(ListAct::NotList),
        Some(id) => match run.current().table(id).and_then(|t| t.row.clone()) {
            Some(Value::Ref(r)) => {
                let rows = run.list_rows(id).unwrap_or_default();
                let choice = for_choice || run.table_choice_mode(id);
                match rows
                    .iter()
                    .find(|x| matches!(&x.key, Some(Value::Ref(k)) if *k == r))
                {
                    None => Err(format!(
                        "{table}: the current row is not in the portion of the list"
                    )),
                    Some(row) if row.up => Ok(ListAct::Up(id)),
                    Some(row) if row.folder => {
                        Ok(ListAct::Enter(id, r, run.list_level(id), choice))
                    }
                    Some(_) if choice => Ok(ListAct::Value),
                    Some(_) => Ok(ListAct::Open(r)),
                }
            }
            _ => Err(format!("{table}: the list has no current row")),
        },
    };
    let result = match act {
        Err(e) => Err(e),
        Ok(ListAct::NotList) => {
            *out = Some(ListChosen::NotList);
            Ok(())
        }
        Ok(ListAct::Open(r)) => {
            *out = Some(ListChosen::Open(r));
            Ok(())
        }
        Ok(ListAct::Enter(id, group, level, choice)) => session
            .form_list_enter(&mut run, id, &group, level, choice)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                let first = run
                    .list_rows(id)
                    .and_then(|rows| rows.into_iter().find(|r| !r.up))
                    .and_then(|r| r.key);
                if let Some(Value::Ref(f)) = first {
                    items::apply_selection(
                        &mut session,
                        &mut run,
                        &[Selection {
                            table: table.to_string(),
                            current: true,
                            rows: vec![SelectedRow::Ref(f)],
                        }],
                    )
                    .map_err(|e| e.to_string())?;
                } else {
                    let t = run.current_mut().table_mut(id);
                    t.row = None;
                    t.selected.clear();
                    t.record = None;
                    t.group = None;
                }
                run.current_mut().item = Some(id);
                *out = Some(ListChosen::Done);
                Ok(())
            }),
        Ok(ListAct::Up(id)) => {
            let result = match run.list_up(id) {
                Some(group) => items::apply_selection(
                    &mut session,
                    &mut run,
                    &[Selection {
                        table: table.to_string(),
                        current: true,
                        rows: vec![SelectedRow::Ref(group)],
                    }],
                )
                .map_err(|e| e.to_string()),
                None => Err(format!("{table}: the list stands in no group")),
            };
            result.map(|()| {
                run.current_mut().item = Some(id);
                *out = Some(ListChosen::Done);
            })
        }
        Ok(ListAct::Value) => {
            let handled = run.view().handlers.iter().any(|h| {
                h.item.as_deref() == Some(table)
                    && h.event_en == Some("ValueChoice")
                    && h.place == onec_client::HandlerPlace::Client
            });
            if handled {
                let r;
                (session, run, pending, r) = table_event_live(
                    session,
                    run,
                    pending,
                    table,
                    ("ВыборЗначения", "ValueChoice"),
                    opts,
                    state,
                );
                r.map(|()| *out = Some(ListChosen::Done))
            } else if state.choice_by_field {
                match list_table(&run, table)
                    .and_then(|id| run.current().table(id).and_then(|t| t.row.clone()))
                {
                    Some(v @ Value::Ref(_)) => {
                        state.chosen = Some(v);
                        *out = Some(ListChosen::Done);
                        Ok(())
                    }
                    _ => Err(format!("{table}: the list has no current row")),
                }
            } else {
                Err(format!(
                    "the choice of a row of {table} in a form opened for choice is not implemented in the replica"
                ))
            }
        }
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

fn table_current(run: &mut FormRun, table: &str) {
    let items = run.snapshot().item_states;
    let Some(it) = items.iter().find(|i| i.name == table && i.tag == "table") else {
        return;
    };
    let mut pages = Vec::new();
    let mut at = it.parent;
    for _ in 0..=items.len() {
        let Some(p) = at.and_then(|id| items.iter().find(|i| i.id == id)) else {
            break;
        };
        if p.kind.as_deref() == Some("Page")
            && let Some(group) = p.parent
        {
            pages.push((group, p.name.clone()));
        }
        at = p.parent;
    }
    let cur = run.current_mut();
    cur.item = Some(it.id);
    for (group, page) in pages {
        cur.set_page(group, page);
    }
}

fn empty_table(session: &mut Session, run: &mut FormRun, table: &str) -> bool {
    if session.form_items(run).is_err() {
        return false;
    }
    let Some(path) = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .and_then(|i| i.data_path.clone())
    else {
        return false;
    };
    items::collection_of_path(run, &path)
        .and_then(|c| run.coll_rows(c, None).ok())
        .is_some_and(|rows| rows.is_empty())
}

fn selection_field(run: &FormRun, table: i64, unreached: &[i64]) -> Result<Option<i64>, String> {
    let under = |mut id: Option<i64>| {
        while let Some(x) = id {
            if x == table {
                return true;
            }
            id = run.item(x).and_then(|i| i.parent);
        }
        false
    };
    let current = run
        .current()
        .table(table)
        .and_then(|t| t.column.clone())
        .and_then(|name| run.find_item(&name));
    let column = current.or_else(|| {
        run.items()
            .iter()
            .find(|i| i.tag == "field" && i.id != table && under(i.parent))
    });
    match column {
        None => Ok(None),
        Some(i) if !unreached.contains(&i.id) => Ok(Some(i.id)),
        Some(i) => Err(format!(
            "Поле of Выбор: the column {} of the table is hidden or disabled (not observed)",
            i.name
        )),
    }
}

pub(crate) fn drop_live(
    mut session: Session,
    live: Live,
    table: &str,
    paths: &[String],
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let handled = |run: &FormRun, en: &str| {
        run.view()
            .handlers
            .iter()
            .any(|h| h.item.as_deref() == Some(table) && h.event_en == Some(en))
    };
    let mut result = if run.find_item(table).is_none_or(|i| i.tag != "table") {
        Err(format!(
            "a drop of files on {table} (not a table) is not implemented in the replica"
        ))
    } else if !handled(&run, "DragCheck") || !handled(&run, "Drag") {
        Err(format!(
            "a drop of files on {table} without its handlers of ПроверкаПеретаскивания and Перетаскивание is not implemented in the replica"
        ))
    } else {
        Ok(())
    };
    for (ru, en) in [
        ("ПроверкаПеретаскивания", "DragCheck"),
        ("Перетаскивание", "Drag"),
    ] {
        if result.is_err() {
            break;
        }
        state.drop = Some(paths.to_vec());
        let r;
        (session, run, pending, r) =
            table_event_live(session, run, pending, table, (ru, en), opts, state);
        state.drop = None;
        result = r.and_then(|()| match state.drag_standard.take() {
            Some(false) => Ok(()),
            _ => Err(format!(
                "{ru} of {table} that leaves СтандартнаяОбработка = Истина (the standard processing of the platform) is not implemented in the replica"
            )),
        });
    }
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

type ChangedFlag = (Session, FormRun, Vec<(String, Value)>, Result<bool, String>);

fn table_event_live_outcome(
    mut session: Session,
    mut run: FormRun,
    mut pending: Vec<(String, Value)>,
    table: &str,
    (ru, en): (&str, &'static str),
    opts: &ClientOptions,
    state: &mut ClientState,
) -> ChangedFlag {
    let handler = run
        .view()
        .handlers
        .iter()
        .find(|h| h.item.as_deref() == Some(table) && h.event_en == Some(en))
        .cloned();
    let result = match handler {
        None => Ok(false),
        Some(h) if h.place != onec_client::HandlerPlace::Client => Err(format!(
            "the handler {} of {ru} of {table} is not run here ({:?})",
            h.handler, h.place
        )),
        Some(_) => {
            let action = onec_client::FormAction::Event {
                target: format!("{table}.{ru}"),
                page: None,
                text: None,
            };
            match run.plan(&action, true) {
                Ok(Plan::Event(p)) => {
                    let mut dialogs = Dialogs {
                        answers: opts.answers.clone(),
                        taken: 0,
                    };
                    let carried = std::mem::take(&mut pending);
                    session =
                        start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
                    let (s, r, ran, left) = exec_handler(
                        session,
                        run,
                        carried,
                        Entry::Event(&p),
                        &mut dialogs,
                        Vec::new(),
                        &opts.idle,
                        state,
                        opts.coverage.0.clone(),
                    );
                    (session, run) = (s, r);
                    pending = left;
                    let res = match &ran.outcome {
                        onec_client::ClientOutcome::Done => Ok(false),
                        onec_client::ClientOutcome::Failed { .. } => Ok(true),
                        other => Err(format!("{other:?}")),
                    };
                    push_start(&mut run, ran);
                    res
                }
                Ok(_) => Err(format!("{ru} of {table} is no event")),
                Err(e) => Err(e.to_string()),
            }
        }
    };
    (session, run, pending, result)
}

fn table_event_live(
    mut session: Session,
    mut run: FormRun,
    mut pending: Vec<(String, Value)>,
    table: &str,
    (ru, en): (&str, &'static str),
    opts: &ClientOptions,
    state: &mut ClientState,
) -> Changed {
    let handler = run
        .view()
        .handlers
        .iter()
        .find(|h| h.item.as_deref() == Some(table) && h.event_en == Some(en))
        .cloned();
    let result = match handler {
        None => Ok(()),
        Some(h) if h.place != onec_client::HandlerPlace::Client => Err(format!(
            "the handler {} of {ru} of {table} is not run here ({:?})",
            h.handler, h.place
        )),
        Some(_) => {
            let action = onec_client::FormAction::Event {
                target: format!("{table}.{ru}"),
                page: None,
                text: None,
            };
            match run.plan(&action, true) {
                Ok(Plan::Event(p)) => {
                    let mut dialogs = Dialogs {
                        answers: opts.answers.clone(),
                        taken: 0,
                    };
                    let carried = std::mem::take(&mut pending);
                    session =
                        start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
                    let (s, r, ran, left) = exec_handler(
                        session,
                        run,
                        carried,
                        Entry::Event(&p),
                        &mut dialogs,
                        Vec::new(),
                        &opts.idle,
                        state,
                        opts.coverage.0.clone(),
                    );
                    (session, run) = (s, r);
                    pending = left;
                    let out = outcome_refusal(&ran.outcome);
                    push_start(&mut run, ran);
                    out.map_or(Ok(()), Err)
                }
                Ok(_) => Err(format!("{ru} of {table} is no event")),
                Err(e) => Err(e.to_string()),
            }
        }
    };
    (session, run, pending, result)
}

struct PageChange {
    group: i64,
    group_name: String,
    page_name: String,
    first: Option<i64>,
    move_focus: bool,
}

impl PageChange {
    fn apply(&self, run: &mut FormRun) {
        let cur = run.current_mut();
        match cur.pages.iter_mut().find(|(g, _)| *g == self.group) {
            Some(e) => e.1 = self.page_name.clone(),
            None => cur.pages.push((self.group, self.page_name.clone())),
        }
        if self.move_focus
            && let Some(first) = self.first
        {
            cur.item = Some(first);
        }
    }
}

fn column_activation(run: &FormRun, name: &str) -> Option<Option<(i64, String)>> {
    let it = run.find_item(name)?;
    if it.tag != "field" {
        return None;
    }
    let mut parent = it.parent;
    let table = loop {
        let p = run.item(parent?)?;
        if p.tag == "table" {
            break p.id;
        }
        parent = p.parent;
    };
    if it.user_visible != Some(false) {
        return Some(Some((table, it.name.clone())));
    }
    if run
        .current()
        .table(table)
        .and_then(|c| c.column.as_ref())
        .is_some()
    {
        return Some(None);
    }
    let first = run
        .items()
        .iter()
        .find(|i| i.parent == Some(table) && i.tag == "field")
        .map(|i| i.name.clone());
    Some(first.map(|f| (table, f)))
}

fn page_change(run: &FormRun, page: &str) -> Result<Option<PageChange>, String> {
    let it = run
        .find_item(page)
        .ok_or_else(|| format!("no item {page}"))?;
    if it.kind.as_deref() != Some("Page") {
        return Err(format!(
            "the activation of the item {page} that is no page is not implemented in the replica"
        ));
    }
    let group = it
        .parent
        .and_then(|g| run.item(g))
        .ok_or_else(|| format!("the page {page} has no group"))?;
    let shown = run
        .current()
        .page(group.id)
        .map(str::to_string)
        .or_else(|| {
            run.items()
                .iter()
                .find(|i| i.parent == Some(group.id) && i.kind.as_deref() == Some("Page"))
                .map(|i| i.name.clone())
        });
    if shown.as_deref() == Some(it.name.as_str()) {
        return Ok(None);
    }
    let move_focus = match run.current().item {
        None => true,
        Some(mut cur_id) => {
            let mut inside = cur_id == group.id;
            while !inside {
                match run.item(cur_id).and_then(|i| i.parent) {
                    Some(p) if p == group.id => inside = true,
                    Some(p) => cur_id = p,
                    None => break,
                }
            }
            inside
        }
    };
    Ok(Some(PageChange {
        group: group.id,
        group_name: group.name.clone(),
        page_name: it.name.clone(),
        first: first_input_in(run, it.id),
        move_focus,
    }))
}

fn first_input_in(run: &FormRun, of: i64) -> Option<i64> {
    let inside = |id: i64| {
        let mut up = run.item(id).and_then(|i| i.parent);
        while let Some(p) = up {
            if p == of {
                return true;
            }
            up = run.item(p).and_then(|i| i.parent);
        }
        false
    };
    run.snapshot()
        .item_states
        .iter()
        .find(|i| {
            i.visible
                && i.enabled
                && !i.predefined
                && takes_input_on_page(&i.tag, i.kind.as_deref())
                && inside(i.id)
        })
        .map(|i| i.id)
}

fn takes_input_on_page(tag: &str, kind: Option<&str>) -> bool {
    match tag {
        "field" => kind != Some("LabelField"),
        "table" => true,
        "addition" => kind == Some("SearchStringRepresentation"),
        _ => false,
    }
}

fn in_popup_group(run: &FormRun, id: i64) -> bool {
    let mut up = run.item(id).and_then(|i| i.parent);
    while let Some(p) = up {
        let Some(item) = run.item(p) else {
            break;
        };
        if item.behavior.as_deref() == Some("PopUp") {
            return true;
        }
        up = item.parent;
    }
    false
}

fn inserts_on_entry(run: &FormRun, table: &str) -> bool {
    run.view()
        .layout
        .as_ref()
        .and_then(|l| l.table_inserts_on_entry(table))
        .unwrap_or_else(|| run.find_item(table).is_some_and(|i| i.auto_insert))
}

fn entry_add_allowed(run: &FormRun, table: &str) -> Result<(), String> {
    if run
        .view()
        .handlers
        .iter()
        .any(|h| h.item.as_deref() == Some(table) && h.event_en == Some("BeforeAddRow"))
    {
        return Err(format!(
            "{table}: the row added on the entry into the empty table with ПередНачаломДобавления is not implemented in the replica"
        ));
    }
    Ok(())
}

fn next_input_item(run: &FormRun, id: i64, state: &ClientState) -> Option<Option<i64>> {
    let view = run.snapshot();
    let at = view.item_states.iter().position(|i| i.id == id)?;
    let unreached = state
        .input_filter
        .as_ref()
        .map(|f| f(&view))
        .unwrap_or_default();
    let takes = |i: &&onec_client::FormItem| {
        !i.predefined
            && !i.skip_on_input
            && match i.tag.as_str() {
                "field" => i.kind.as_deref() != Some("LabelField"),
                "table" => true,
                "button" => i.kind.as_deref() == Some("UsualButton"),
                _ => false,
            }
            && i.visible
            && i.enabled
            && !unreached.contains(&i.id)
    };
    if let Some(next) = view.item_states.iter().skip(at + 1).find(takes) {
        return Some(Some(next.id));
    }
    if command_bar_has_visible_button(&view.item_states) {
        return Some(None);
    }
    Some(view.item_states.iter().find(takes).map(|i| i.id))
}

fn visible_command_bar(items: &[onec_client::FormItem]) -> Option<i64> {
    items
        .iter()
        .find(|i| i.tag == "autoCommandBar" && i.parent.is_none() && !i.placed_nowhere)
        .filter(|bar| onec_client::bar_shows_button(items, bar))
        .map(|bar| bar.id)
}

fn command_bar_has_visible_button(items: &[onec_client::FormItem]) -> bool {
    visible_command_bar(items).is_some()
}

fn saved_in_settings(run: &FormRun, path: &str) -> bool {
    run.saves_in_settings(path)
}

pub(crate) fn closed_by_form(run: &FormRun, name: &str) -> bool {
    run.view().read_only
        && run
            .find_item(name)
            .and_then(|i| i.data_path.as_deref())
            .is_some_and(|path| marks_modified(run, path))
}

fn marks_modified(run: &FormRun, path: &str) -> bool {
    let head = fold_name(path.split('.').next().unwrap_or(path));
    let named = |f: &onec_client::FormField, n: &str| {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|x| fold_name(x) == n)
    };
    run.attributes()
        .iter()
        .any(|a| named(&a.attribute.field, &head) && run.stored_data(&a.attribute.field.id))
}

enum Target {
    Field(i64, String, Value),
    Cell {
        id: i64,
        table: String,
        edit: onec_client::TableEdit,
        node: Option<i64>,
    },
    Untaken(i64, bool),
}

fn edit_of(run: &FormRun, item: &str) -> Option<(String, usize)> {
    let it = run.find_item(item)?;
    let table = run.item(table_of(run, it)?)?.name.clone();
    let at = run
        .view()
        .editing
        .iter()
        .position(|(t, _, _)| *t == table)?;
    Some((table, at))
}

fn table_activate_current(
    run: &mut FormRun,
    state: &mut ClientState,
    table: &str,
    before: Option<i64>,
) {
    if before.is_none() && state.searched_into.iter().any(|t| t == table) {
        run.current_mut().item = None;
    } else {
        state.searched_into.retain(|t| t != table);
        table_current(run, table);
    }
}

fn start_edit(run: &mut FormRun, table: &str) {
    start_edit_kind(run, table, false);
}

fn auto_edit_on_navigation(run: &mut FormRun, table: &str, v85: bool) -> bool {
    let Some(t) = run.find_item(table).filter(|i| i.tag == "table") else {
        return false;
    };
    let (tid, read_only) = (t.id, t.read_only || closed_by_form(run, table));
    if read_only || run.view().editing.iter().any(|(x, _, _)| x == table) {
        return false;
    }
    if run
        .current()
        .table(tid)
        .and_then(|c| c.row.as_ref())
        .is_none()
    {
        return false;
    }
    let columns: Vec<&onec_client::FormItem> = run
        .items()
        .iter()
        .filter(|i| i.tag == "field" && i.visible && table_of(run, i) == Some(tid))
        .collect();
    let current = run
        .current()
        .table(tid)
        .and_then(|c| c.column.clone())
        .and_then(|c| columns.iter().copied().find(|i| i.name == c))
        .or_else(|| columns.iter().copied().find(|i| i.default_item))
        .or_else(|| columns.first().copied());
    let Some(col) = current else {
        return false;
    };
    if col.kind.as_deref() != Some("InputField") || col.read_only || col.data_path.is_none() {
        return false;
    }
    let mode = run
        .view()
        .layout
        .as_ref()
        .and_then(|l| l.column_edit_mode(&col.name));
    let v85 = v85 || run.view().layout.as_ref().is_some_and(|l| l.v85);
    let on_entry = match mode {
        Some("Directly") => true,
        Some("Auto") => v85,
        _ => false,
    };
    if !on_entry {
        return false;
    }
    start_edit(run, table);
    run.view()
        .editing
        .iter()
        .any(|(x, c, _)| x == table && !c.is_empty())
}

fn start_edit_new(run: &mut FormRun, table: &str) {
    start_edit_kind(run, table, true);
}

fn start_edit_kind(run: &mut FormRun, table: &str, new_row: bool) {
    let Some(t) = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .map(|i| i.id)
    else {
        return;
    };
    let columns: Vec<(String, Option<String>, bool)> = run
        .items()
        .iter()
        .filter(|i| i.tag == "field" && i.visible && table_of(run, i) == Some(t))
        .map(|i| (i.name.clone(), i.kind.clone(), i.default_item))
        .collect();
    let current = run
        .current()
        .table(t)
        .and_then(|c| c.column.clone())
        .and_then(|c| columns.iter().find(|(n, _, _)| *n == c))
        .or_else(|| columns.iter().find(|(_, _, d)| *d))
        .or_else(|| {
            if new_row {
                columns
                    .iter()
                    .find(|(_, k, _)| k.as_deref() == Some("InputField"))
            } else {
                None
            }
        })
        .or_else(|| columns.first());
    let Some((column, kind, _)) = current.cloned() else {
        return;
    };
    let editor = match kind.as_deref() {
        Some("InputField") => column,
        Some("CheckBoxField") => return,
        _ => String::new(),
    };
    let editing = &mut run.view_mut().editing;
    editing.retain(|(x, _, _)| x != table);
    editing.push((table.to_string(), editor, None));
}

fn editor_typed(run: &mut FormRun, item: &str, text: Option<String>) {
    if let Some((_, at)) = edit_of(run, item)
        && let Some(e) = run.view_mut().editing.get_mut(at)
    {
        e.1 = item.to_string();
        e.2 = text;
    }
}

fn end_edit(run: &mut FormRun, state: &mut ClientState, item: &str) {
    if let Some((table, at)) = edit_of(run, item) {
        let fid = run.instance_id();
        state
            .edit_new_rows
            .retain(|(f, t, _, _)| f != fid || t != &table);
        run.view_mut().editing.remove(at);
    }
}

fn no_digits(t: &str) -> bool {
    !t.trim().is_empty() && !t.chars().any(|c| c.is_ascii_digit())
}

fn cell_is_number(run: &FormRun, item: &str) -> bool {
    let Some(it) = run.find_item(item) else {
        return false;
    };
    let Some(table) = table_of(run, it) else {
        return false;
    };
    let Some(row) = run.current().table(table).and_then(|t| t.row.clone()) else {
        return false;
    };
    let field = it
        .data_path
        .as_deref()
        .map(|p| p.rsplit('.').next().unwrap_or(p).to_string());
    run.row_cells(table, &row).is_some_and(|cells| {
        cells.iter().any(|c| {
            field.as_deref().is_some_and(|f| {
                let f = f.to_lowercase();
                c.ru.to_lowercase() == f || c.en.to_lowercase() == f
            }) && matches!(c.value, Some(Value::Number(_)))
        })
    })
}

fn table_of(run: &FormRun, it: &onec_client::FormItem) -> Option<i64> {
    let mut up = it.parent;
    loop {
        let a = run.item(up?)?;
        if a.tag == "table" {
            return Some(a.id);
        }
        up = a.parent;
    }
}

fn current_line(
    run: &FormRun,
    it: &onec_client::FormItem,
) -> Option<Result<(String, usize, onec_client::Coll, i64), String>> {
    let data = it.data_path.as_deref()?;
    let mut up = it.parent;
    let table = loop {
        let a = run.item(up?)?;
        if a.tag == "table" {
            break a;
        }
        up = a.parent;
    };
    let path = table.data_path.clone()?;
    data.strip_prefix(path.as_str())?.strip_prefix('.')?;
    let coll = items::collection_of_path(run, &path)?;
    let line = match run.current().table(table.id).and_then(|t| t.row.clone()) {
        Some(Value::Number(n)) => {
            let rows = match run.coll_rows(coll, None) {
                Ok(r) => r,
                Err(e) => return Some(Err(e)),
            };
            n.as_str()
                .parse::<i64>()
                .ok()
                .and_then(|id| Some((rows.iter().position(|r| *r == id)? + 1, id)))
                .ok_or_else(|| {
                    format!(
                        "the current row of {} is not a row of its first level",
                        table.name
                    )
                })
        }
        _ => Err(format!("the table {} has no current row", table.name)),
    };
    Some(line.map(|(l, id)| (path, l, coll, id)))
}

fn tree_node(
    run: &FormRun,
    it: &onec_client::FormItem,
) -> Option<(String, usize, onec_client::Coll, i64)> {
    let t = run.item(table_of(run, it)?)?;
    let path = t.data_path.clone()?;
    let coll = items::collection_of_path(run, &path)?;
    let Some(Value::Number(n)) = run.current().table(t.id).and_then(|c| c.row.clone()) else {
        return None;
    };
    let id = n.as_str().parse::<i64>().ok()?;
    run.coll_contains(coll, id).then_some((path, 0, coll, id))
}

fn field_target(
    run: &FormRun,
    pending: &[(String, Value)],
    item: &str,
    change: &FieldChange,
) -> Result<Target, String> {
    let view = run.snapshot();
    let it = view
        .item_states
        .iter()
        .find(|i| i.name == item)
        .ok_or_else(|| format!("no item {item}"))?;
    if !it.visible || !it.enabled || it.read_only || closed_by_form(run, item) {
        return Err(format!("the item {item} is not available"));
    }
    let data = it
        .data_path
        .clone()
        .ok_or_else(|| format!("the item {item} has no data path"))?;
    let not_boolean = |other: &dyn std::fmt::Debug| {
        format!("the item {item} is not a check box of a boolean ({other:?})")
    };
    if let Some(found) = current_line(run, it) {
        let (found, node) = match found {
            Err(e) => match tree_node(run, it) {
                Some(n) => (Ok(n), true),
                None => (Err(e), false),
            },
            ok => (ok, false),
        };
        let (table, line, coll, row) = found?;
        let column = data
            .strip_prefix(table.as_str())
            .and_then(|c| c.strip_prefix('.'))
            .unwrap_or_default()
            .to_string();
        if let FieldChange::Text(t) = change
            && run.coll_number_column(coll, &column)
            && no_digits(t)
        {
            return Ok(Target::Untaken(it.id, true));
        }
        let input = match change {
            FieldChange::Text(t) => onec_client::Input::Text(t.clone()),
            FieldChange::Clear => onec_client::Input::Text(String::new()),
            FieldChange::Value(v) => onec_client::Input::Value(v.clone()),
            FieldChange::Toggle => {
                let at = run.coll_columns(coll).iter().position(|f| {
                    [f.name.as_deref(), f.name_ru.as_deref()]
                        .into_iter()
                        .flatten()
                        .any(|x| fold_name(x) == fold_name(&column))
                });
                match at.map(|c| run.coll_cell(coll, row, c)) {
                    Some(Ok(onec_client::Cell::Value(Value::Bool(b)))) => {
                        onec_client::Input::Value(Value::Bool(!b))
                    }
                    other => return Err(not_boolean(&other)),
                }
            }
        };
        let edit = onec_client::TableEdit {
            name: table.clone(),
            clear: false,
            rows: vec![onec_client::RowEdit::Set {
                line,
                cells: vec![onec_client::Assign {
                    name: column,
                    input,
                }],
            }],
        };
        return Ok(Target::Cell {
            id: it.id,
            table,
            edit,
            node: node.then_some(row),
        });
    }
    if let FieldChange::Text(t) = change
        && ((run.number_field(&data) && no_digits(t))
            || (t.is_empty() && run.catalog_ref_type(&data).is_some()))
    {
        return Ok(Target::Untaken(it.id, false));
    }
    let input = match change {
        FieldChange::Text(t) => onec_client::Input::Text(t.clone()),
        FieldChange::Clear => match &it.min_value {
            Some(m @ Value::Number(_)) => onec_client::Input::Value(m.clone()),
            _ => onec_client::Input::Text(String::new()),
        },
        FieldChange::Value(v) => onec_client::Input::Value(v.clone()),
        FieldChange::Toggle => {
            let path = run.path_of(&data).map_err(|e| e.to_string())?;
            let now = pending
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, v)| v.clone())
                .or_else(|| run.value_of(&data));
            match now {
                Some(Value::Bool(b)) => onec_client::Input::Value(Value::Bool(!b)),
                other => return Err(not_boolean(&other)),
            }
        }
    };
    let (path, value) = run
        .typed(&onec_client::Assign { name: data, input })
        .map_err(|e| format!("the change of {item} is not implemented in the replica: {e}"))?;
    Ok(Target::Field(it.id, path, value))
}

pub(crate) fn before_write_live(
    mut session: Session,
    live: Live,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<bool, String>) {
    let handler = live
        .run
        .form_event_chain(onec_client::FormEvent::BeforeWrite)
        .and_then(onec_client::FormEventChain::first_handler)
        .or_else(|| live.run.handler_of(onec_client::FormEvent::BeforeWrite))
        .map(str::to_string);
    let (Some(h), Some(_)) = (handler, live.run.client_module()) else {
        return (session, live, Ok(false));
    };
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let carried = std::mem::take(&mut pending);
    session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (s, r, ran, left) = exec_handler(
        session,
        run,
        carried,
        Entry::BeforeWrite { handler: &h },
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    (session, run) = (s, r);
    pending = left;
    let refused = ran
        .events
        .iter()
        .any(|e| matches!(e, ClientEvent::Form { what, form: 0, .. } if what == "not written"));
    let out = outcome_refusal(&ran.outcome);
    let v = run.view_mut();
    v.clients.push(ran);
    let i = v.clients.len() - 1;
    v.runs.push(Ran::Client(i));
    let result = match out {
        None => Ok(refused),
        Some(t) => Err(t),
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

pub(crate) fn after_write_live(
    mut session: Session,
    live: Live,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(), String>) {
    let handler = live
        .run
        .form_event_chain(onec_client::FormEvent::AfterWrite)
        .and_then(onec_client::FormEventChain::first_handler)
        .or_else(|| live.run.handler_of(onec_client::FormEvent::AfterWrite))
        .map(str::to_string);
    let (Some(h), Some(_)) = (handler, live.run.client_module()) else {
        return (session, live, Ok(()));
    };
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        modified,
    } = live;
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let carried = std::mem::take(&mut pending);
    session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (s, r, ran, left) = exec_handler(
        session,
        run,
        carried,
        Entry::AfterWrite { handler: &h },
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    (session, run) = (s, r);
    pending = left;
    for kept in &mut state.kept {
        observe_items(&mut session, &mut kept.run, opts.observe);
    }
    let out = outcome_refusal(&ran.outcome);
    let v = run.view_mut();
    v.clients.push(ran);
    let i = v.clients.len() - 1;
    v.runs.push(Ran::Client(i));
    let result = match out {
        None => Ok(()),
        Some(t) => Err(t),
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

pub(crate) fn write_refused(o: &CallOutcome) -> bool {
    matches!(
        o,
        CallOutcome::Done {
            ret: Some(onec_client::Cell::Value(Value::Bool(false))),
            ..
        }
    )
}

fn mode_of_document(run: &FormRun, asked: Option<&'static str>) -> &'static str {
    let flag = |name: &str| matches!(run.value_of(name), Some(Value::Bool(true)));
    asked
        .or_else(|| windows::document_mode(run))
        .unwrap_or_else(|| {
            onec_client::write::default_document_mode(
                flag("Объект.Проведен"),
                flag("Объект.ПометкаУдаления"),
            )
        })
}

pub(crate) fn write_params_of(
    live: &Live,
    document: bool,
    mode: Option<&'static str>,
) -> WriteParams {
    let mode = document.then(|| mode_of_document(&live.run, mode));
    WriteParams {
        given: windows::standard_parameters(mode),
        posting: mode.map(|m| m == "Posting"),
    }
}

pub(crate) fn write_live(
    mut session: Session,
    live: Live,
    document: bool,
    mode: Option<&'static str>,
    params: Option<WriteParams>,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        mut modified,
    } = live;
    let standard = document;
    let mode = document.then(|| mode_of_document(&run, mode));
    let change = with_pending(&run, &pending, &ObjectChange::default());
    let result = match checks_unsent(&pending).and_then(|()| match &params {
        Some(p) => session.form_write_params_call(&mut run, &change, &p.given, p.posting, standard),
        None if standard => session.form_write_close_call(&mut run, &change, mode),
        None => session.form_write_call(&mut run, &change, mode),
    }) {
        Ok(at) => {
            pending.clear();
            run.view_mut().runs.push(Ran::Call(at));
            match run.view().calls.get(at).map(|c| &c.outcome) {
                Some(o @ CallOutcome::Done { .. }) => {
                    let v85 = session.is_interface_85();
                    if !write_refused(o) {
                        modified = false;
                        run.view_mut().modified = false;
                        if v85 {
                            if let Some(cur) = run.current().item
                                && in_popup_group(&run, cur)
                            {
                                let view = run.snapshot();
                                run.current_mut().item = onec_client::first_input(
                                    &view.item_states,
                                    view.layout.as_ref(),
                                );
                            }
                        } else if run
                            .current()
                            .item
                            .is_none_or(|cur| in_popup_group(&run, cur))
                            && let Some(bar) = visible_command_bar(run.items())
                        {
                            run.current_mut().item = Some(bar);
                        }
                    } else if !v85 && let Some(id) = checked_field(&run, at) {
                        run.current_mut().item = Some(id);
                    }
                    Ok(())
                }
                Some(CallOutcome::Failed { text, .. }) => Err(text.clone()),
                Some(CallOutcome::Unknown(t)) => Err(t.clone()),
                None => Err("the call is not recorded".into()),
            }
        }
        Err(e) => Err(e.to_string()),
    };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

fn checked_field(run: &FormRun, at: usize) -> Option<i64> {
    let call = run.view().calls.get(at)?;
    let main = run.attributes().iter().find(|a| a.main)?;
    let onec_client::AttrValue::Object { fields, .. } = &main.value else {
        return None;
    };
    let names = |f: &onec_client::FormField| -> Vec<String> {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .map(|n| fold_name(n).to_string())
            .collect()
    };
    let heads = names(&main.attribute.field);
    let wanted: Vec<String> = call
        .messages
        .iter()
        .filter(|m| {
            m.form_attribute
                .as_deref()
                .is_some_and(|a| heads.contains(&fold_name(a).to_string()))
        })
        .filter_map(|m| m.field.as_deref())
        .filter(|f| !f.contains(['.', '[']))
        .filter_map(|f| {
            let f = fold_name(f).to_string();
            fields.iter().find(|(x, _)| names(x).contains(&f))
        })
        .flat_map(|(x, _)| names(x))
        .collect();
    if wanted.is_empty() {
        return None;
    }
    let items = run.items();
    let available = |id: i64| {
        let mut x = run.item(id);
        for _ in 0..=items.len() {
            let Some(i) = x else { return true };
            if !i.visible || !i.enabled {
                return false;
            }
            x = i.parent.and_then(|p| run.item(p));
        }
        false
    };
    first_checked(
        items.iter().map(|i| {
            (
                i.id,
                i.tag.as_str(),
                i.data_path.as_deref(),
                available(i.id),
            )
        }),
        &heads,
        &wanted,
    )
}

fn first_checked<'a>(
    items: impl Iterator<Item = (i64, &'a str, Option<&'a str>, bool)>,
    heads: &[String],
    wanted: &[String],
) -> Option<i64> {
    items
        .filter(|(_, tag, _, available)| *tag == "field" && *available)
        .find(|(_, _, path, _)| {
            let Some((head, tail)) = path.and_then(|p| p.split_once('.')) else {
                return false;
            };
            heads.contains(&fold_name(head).to_string())
                && wanted.contains(&fold_name(tail).to_string())
        })
        .map(|(id, _, _, _)| id)
}

pub(crate) fn reread_live(mut session: Session, live: Live) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        mut modified,
    } = live;
    let change = with_pending(&run, &pending, &ObjectChange::default());
    let result =
        match checks_unsent(&pending).and_then(|()| session.form_read_call(&mut run, &change)) {
            Ok(at) => {
                pending.clear();
                run.view_mut().runs.push(Ran::Call(at));
                match run.view().calls.get(at).map(|c| &c.outcome) {
                    Some(CallOutcome::Done { .. }) => {
                        modified = false;
                        run.view_mut().modified = false;
                        Ok(())
                    }
                    Some(CallOutcome::Failed { text, .. }) => Err(text.clone()),
                    Some(CallOutcome::Unknown(t)) => Err(t.clone()),
                    None => Err("the call is not recorded".into()),
                }
            }
            Err(e) => Err(e.to_string()),
        };
    (
        session,
        Live {
            run,
            pending,
            shown,
            failed,
            modified,
        },
        result,
    )
}

pub(crate) fn mark_now_live(
    mut session: Session,
    live: Live,
    out: &mut Option<(bool, String)>,
) -> (Session, Live, Result<(), String>) {
    let Some(r) = live.run.main_reference().filter(|r| !r.is_empty()) else {
        return (
            session,
            live,
            Err("the form has no reference of an object (a new object is not marked)".into()),
        );
    };
    let result = session
        .deletion_mark(&r)
        .and_then(|m| Ok((m, session.presentations(std::slice::from_ref(&r))?)))
        .map_err(|e| e.to_string())
        .and_then(|(m, p)| match p.get(&r) {
            Some(onec_client::refs::Presentation::Valid(t)) => {
                *out = Some((m, t.clone()));
                Ok(())
            }
            other => Err(format!(
                "no presentation of the object of the form: {other:?}"
            )),
        });
    (session, live, result)
}

pub(crate) fn set_mark_live(
    mut session: Session,
    live: Live,
    new: bool,
) -> (Session, Live, Result<(), String>) {
    let Some(r) = live.run.main_reference().filter(|r| !r.is_empty()) else {
        return (
            session,
            live,
            Err("the form has no reference of an object (a new object is not marked)".into()),
        );
    };
    match session.set_deletion_mark(&r, new) {
        Ok(Ok(_link)) => reread_live(session, live),
        Ok(Err(text)) => (session, live, Err(text)),
        Err(e) => (session, live, Err(e.to_string())),
    }
}

pub(crate) fn post_list_live(
    mut session: Session,
    mut live: Live,
    post: bool,
) -> (Session, Live, Result<(), String>) {
    let table = live
        .run
        .current()
        .item
        .filter(|t| {
            live.run.item(*t).is_some_and(|i| i.tag == "table") && live.run.list_rows(*t).is_some()
        })
        .or_else(|| {
            live.run
                .view()
                .item_states
                .iter()
                .find(|i| i.tag == "table" && live.run.list_rows(i.id).is_some())
                .map(|i| i.id)
        });
    let Some(table) = table else {
        return (
            session,
            live,
            Err("post in a list form: the form has no dynamic list table".into()),
        );
    };
    let current = match live.run.current().table(table).and_then(|c| c.row.clone()) {
        Some(onec_client::Value::Ref(r)) if r.type_name().local().starts_with("DocumentRef.") => r,
        _ => {
            return (
                session,
                live,
                Err("post in a list form: the list has no current document row".into()),
            );
        }
    };
    let result = match session.post_document(&current, post, false) {
        Ok(Ok(_link)) => session
            .form_list_refresh(&mut live.run, table, &current)
            .map_err(|e| e.to_string()),
        Ok(Err(text)) => Err(text),
        Err(e) => Err(e.to_string()),
    };
    (session, live, result)
}

pub(crate) fn mark_list_now_live(
    mut session: Session,
    live: Live,
    table: &str,
    out: &mut Option<(onec_client::Ref, bool, String)>,
) -> (Session, Live, Result<(), String>) {
    let Some(tid) = list_table(&live.run, table) else {
        return (session, live, Err(format!("{table}: no dynamic list")));
    };
    let Some(onec_client::Value::Ref(r)) =
        live.run.current().table(tid).and_then(|c| c.row.clone())
    else {
        return (
            session,
            live,
            Err(format!("{table}: the list has no current reference row")),
        );
    };
    let result = session
        .deletion_mark(&r)
        .and_then(|m| Ok((m, session.presentations(std::slice::from_ref(&r))?)))
        .map_err(|e| e.to_string())
        .and_then(|(m, p)| match p.get(&r) {
            Some(onec_client::refs::Presentation::Valid(t)) => {
                *out = Some((r, m, t.clone()));
                Ok(())
            }
            other => Err(format!("no presentation of the row of {table}: {other:?}")),
        });
    (session, live, result)
}

pub(crate) fn set_list_mark_live(
    mut session: Session,
    mut live: Live,
    table: &str,
    r: &onec_client::Ref,
    new: bool,
) -> (Session, Live, Result<(), String>) {
    let Some(tid) = list_table(&live.run, table) else {
        return (session, live, Err(format!("{table}: no dynamic list")));
    };
    let result = match session.set_deletion_mark(r, new) {
        Ok(Ok(_link)) => session
            .form_list_refresh(&mut live.run, tid, r)
            .map_err(|e| e.to_string()),
        Ok(Err(text)) => Err(text),
        Err(e) => Err(e.to_string()),
    };
    (session, live, result)
}

pub(crate) fn compose_report_live(
    mut session: Session,
    mut live: Live,
) -> (Session, Live, Result<(), String>) {
    let change = with_pending(&live.run, &live.pending, &ObjectChange::default());
    let result = match checks_unsent(&live.pending)
        .and_then(|()| session.form_compose_call(&mut live.run, &change))
    {
        Ok(at) => {
            live.pending.clear();
            live.run.view_mut().runs.push(Ran::Call(at));
            match live.run.view().calls.get(at).map(|c| &c.outcome) {
                Some(CallOutcome::Done { .. }) => Ok(()),
                Some(CallOutcome::Failed { text, .. }) => Err(text.clone()),
                Some(CallOutcome::Unknown(t)) => Err(t.clone()),
                None => Err("the call is not recorded".into()),
            }
        }
        Err(e) => Err(e.to_string()),
    };
    (session, live, result)
}

fn observe_items(session: &mut Session, run: &mut onec_client::FormRun, observe: bool) {
    if !observe {
        return;
    }
    if let Err(e) = session.form_items(run) {
        run.view_mut()
            .warnings
            .push(format!("the items of the form were not read: {e}"));
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ClientReport {
    pub(crate) view: FormView,
    pub(crate) recipe_instead: Option<String>,
}

pub(crate) struct ReportClient {
    state: ClientState,
    dialogs: Dialogs,
    started: Option<ClientRun>,
}

impl ReportClient {
    pub(crate) fn new(
        session: Session,
        (start, url): (StartMode, &str),
        idle: &IdleOptions,
    ) -> (Session, Result<ReportClient, SessionError>) {
        let mut c = ReportClient {
            state: ClientState {
                start,
                connection: connection_of(url),
                client_id: new_client_id(),
                ..ClientState::default()
            },
            dialogs: Dialogs {
                answers: ui::Answers::default(),
                taken: 0,
            },
            started: None,
        };
        if start != StartMode::On {
            return (session, Ok(c));
        }
        let mut session = session;
        let detached = match session.client_start() {
            Ok(r) => r,
            Err(e) => return (session, Err(e)),
        };
        let (s, ran) = start_client(session, detached, &mut c.dialogs, idle, &mut c.state);
        if ran.outcome != ClientOutcome::Done {
            let e = SessionError::Form(FormError::Refused(format!(
                "the start of the client did not finish: {}",
                outcome_text(&ran.outcome)
            )));
            return (s, Err(e));
        }
        c.started = Some(ran);
        (s, Ok(c))
    }

    pub(crate) fn generate(
        mut self,
        session: Session,
        view: onec_client::ReportView,
        idle: &IdleOptions,
    ) -> (
        Session,
        Result<onec_client::ReportView, SessionError>,
        Option<ClientReport>,
    ) {
        let (s, r, report) = self.run_generation(session, view, idle);
        let r = r.map(|mut v| {
            if let Some(code) = &self.state.code {
                v.warnings.extend(code.warnings.iter().cloned());
            }
            v
        });
        (s, r, report)
    }

    fn run_generation(
        &mut self,
        session: Session,
        mut view: onec_client::ReportView,
        idle: &IdleOptions,
    ) -> (
        Session,
        Result<onec_client::ReportView, SessionError>,
        Option<ClientReport>,
    ) {
        let mut session = session;
        let Some(mut pending) = view.pending.take().and_then(|p| p.take()) else {
            return (session, Ok(view), None);
        };
        let mut report = ClientReport::default();
        let placeholder = pending.run.detached_like();
        let mut run = std::mem::replace(&mut pending.run, placeholder);
        let plan = run.plan(
            &onec_client::FormAction::Command(pending.recipe.command.clone()),
            true,
        );
        let (command, handler) = match plan {
            Ok(Plan::Client { command, handler }) => (command, handler),
            other => {
                let why = match other {
                    Err(e) => e.to_string(),
                    Ok(_) => "the command has no client handler".to_string(),
                };
                pending.run = run;
                report.recipe_instead = Some(why);
                let r = session.finish_report_by_recipe(view, pending);
                return (session, r, Some(report));
            }
        };
        if let Some(ran) = self.started.take() {
            push_start(&mut run, ran);
        } else if self.state.start == StartMode::Auto {
            let detached = run.detached_like();
            let (s, ran) =
                start_client(session, detached, &mut self.dialogs, idle, &mut self.state);
            session = s;
            if ran.outcome != ClientOutcome::Done {
                run.view_mut().warnings.push(format!(
                    "the start of the client did not finish ({}): the client handlers run without it \
                     (--client-start off skips it)",
                    outcome_text(&ran.outcome)
                ));
            }
            push_start(&mut run, ran);
        }
        if let Err(e) = session.form_events(&mut run) {
            let w = format!("the events of the form were not read: {e}");
            run.view_mut().warnings.push(w);
        }
        let mut carried = Vec::new();
        if let Some(h) = run
            .form_event_chain(onec_client::FormEvent::OnOpen)
            .and_then(onec_client::FormEventChain::first_handler)
            .or_else(|| run.handler_of(onec_client::FormEvent::OnOpen))
            .map(str::to_string)
        {
            run.view_mut().opening = true;
            let (s, r, ran, left) = exec_handler(
                session,
                run,
                Vec::new(),
                Entry::Open { handler: &h },
                &mut self.dialogs,
                Vec::new(),
                idle,
                &mut self.state,
                None,
            );
            session = s;
            run = r;
            run.view_mut().opening = false;
            carried = left;
            let opened = ran.outcome.clone();
            let shown = !ran.events.iter().any(
                |e| matches!(e, ClientEvent::Form { form: 0, what, .. } if what == "not shown"),
            );
            {
                let v = run.view_mut();
                v.clients.push(ran);
                let i = v.clients.len() - 1;
                v.runs.push(Ran::Client(i));
            }
            if opened != ClientOutcome::Done || !shown {
                report.view = run.view().clone();
                let why = if shown {
                    outcome_text(&opened)
                } else {
                    "the form was not shown (Отказ)".to_string()
                };
                let e = SessionError::Form(FormError::Refused(format!(
                    "the client handler {h} of the opening of the form: {why}"
                )));
                let e = session.form_abort(run, e);
                return (session, Err(e), Some(report));
            }
        }
        let calls_before = run.view().calls.len();
        let (s, r, ran, _) = exec_handler(
            session,
            run,
            carried,
            Entry::Handler {
                command: &command,
                handler: &handler,
            },
            &mut self.dialogs,
            Vec::new(),
            idle,
            &mut self.state,
            None,
        );
        session = s;
        let mut run = r;
        if let ClientOutcome::Refused { text, module, line } = &ran.outcome
            && module.is_some()
            && run.view().calls.len() == calls_before
            && !ran
                .events
                .iter()
                .any(|e| matches!(e, ClientEvent::Module { .. } | ClientEvent::Form { .. }))
        {
            report.recipe_instead = Some(format!(
                "its client handler {handler} is not run: {text}{}",
                place_text(module, line)
            ));
            let v = run.view_mut();
            v.clients.push(ran);
            report.view = v.clone();
            pending.run = run;
            let r = session.finish_report_by_recipe(view, pending);
            return (session, r, Some(report));
        }
        let done = ran.outcome.clone();
        {
            let v = run.view_mut();
            v.clients.push(ran);
            let i = v.clients.len() - 1;
            v.runs.push(Ran::Client(i));
        }
        let finished = session.finish_report_by_client(view, pending, &run);
        report.view = run.view().clone();
        let finished = match (finished, &done) {
            (Ok(v), ClientOutcome::Done) => Ok(v),
            (Ok(_), ClientOutcome::Unknown(t)) | (Err(_), ClientOutcome::Unknown(t)) => {
                Err(SessionError::Sent {
                    step: "logForm/call",
                    error: t.clone(),
                })
            }
            (Ok(_), o) | (Err(_), o) if *o != ClientOutcome::Done => {
                Err(SessionError::Form(FormError::Refused(format!(
                    "the client handler {handler} of the command {command}: {}",
                    outcome_text(o)
                ))))
            }
            (Err(e), _) => Err(e),
            (Ok(v), _) => Ok(v),
        };
        (session, finished, Some(report))
    }
}

fn start_client(
    session: Session,
    detached: FormRun,
    dialogs: &mut Dialogs,
    idle: &IdleOptions,
    state: &mut ClientState,
) -> (Session, ClientRun) {
    start_counted(session, detached, dialogs, idle, state, None)
}

fn start_counted(
    session: Session,
    detached: FormRun,
    dialogs: &mut Dialogs,
    idle: &IdleOptions,
    state: &mut ClientState,
    coverage: Option<Arc<bsl_vm::CoverageSink>>,
) -> (Session, ClientRun) {
    let (s, r, ran, _) = exec_handler(
        session,
        detached,
        Vec::new(),
        Entry::Start,
        dialogs,
        Vec::new(),
        idle,
        state,
        coverage,
    );
    drop(r);
    (s, ran)
}

pub(crate) fn start_live(
    mut session: Session,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Vec<ClientEvent>, Result<(), String>) {
    let detached = match session.client_start() {
        Ok(r) => r,
        Err(e) => return (session, Vec::new(), Err(e.to_string())),
    };
    state.detached = Some(detached.detached_like());
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, ran) = start_counted(
        session,
        detached,
        &mut dialogs,
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    let result = match &ran.outcome {
        ClientOutcome::Done => Ok(()),
        other => Err(outcome_text(other)),
    };
    (session, ran.events, result)
}

pub(crate) fn error_display_live(
    session: Session,
    opts: &ClientOptions,
    state: &mut ClientState,
    shown: &ErrorShown,
) -> (Session, Result<(), String>) {
    let Some(run) = state.detached.as_ref().map(FormRun::detached_like) else {
        return (session, Ok(()));
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, _, ran, _) = exec_handler(
        session,
        run,
        Vec::new(),
        Entry::ErrorDisplay(shown),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    let result = match &ran.outcome {
        ClientOutcome::Done => Ok(()),
        other => Err(outcome_text(other)),
    };
    (session, result)
}

pub(crate) fn idle_form_live(
    mut session: Session,
    live: Live,
    handler: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, ClientOutcome) {
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let Live {
        mut run,
        pending,
        shown,
        failed,
        modified,
    } = live;
    session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, state);
    let (s, mut run, ran, pending) = exec_handler(
        session,
        run,
        pending,
        Entry::IdleForm { handler },
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    let outcome = ran.outcome.clone();
    let events = ran.events.clone();
    let _ = events;
    push_start(&mut run, ran);
    let live = Live {
        modified: run.view().modified || modified,
        run,
        pending,
        shown,
        failed,
    };
    (s, live, outcome)
}

pub(crate) fn notify_module_live(
    mut session: Session,
    call: &NotifyCall,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Vec<ClientEvent>, ClientOutcome) {
    if let CloseResult::Unsupported(t) = &call.result {
        let text = format!(
            "{}: the value the form was closed with is not carried to the callback of its close: {t}",
            call.notify.procedure
        );
        return (
            session,
            Vec::new(),
            ClientOutcome::Refused {
                text,
                module: None,
                line: None,
            },
        );
    }
    let detached = match state.detached.as_ref().map(FormRun::detached_like) {
        Some(r) => r,
        None => match session.client_start() {
            Ok(r) => {
                state.detached = Some(r.detached_like());
                r
            }
            Err(e) => {
                return (
                    session,
                    Vec::new(),
                    ClientOutcome::Refused {
                        text: e.to_string(),
                        module: None,
                        line: None,
                    },
                );
            }
        },
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (mut session, _, ran, _) = exec_handler(
        session,
        detached,
        Vec::new(),
        Entry::NotifyModule(call),
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    for kept in &mut state.kept {
        observe_items(&mut session, &mut kept.run, opts.observe);
    }
    (session, ran.events, ran.outcome)
}

pub(crate) fn idle_global_live(
    mut session: Session,
    handler: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, ClientOutcome, Vec<ClientEvent>) {
    let detached = match state.detached.as_ref().map(FormRun::detached_like) {
        Some(r) => r,
        None => match session.client_start() {
            Ok(r) => {
                state.detached = Some(r.detached_like());
                r
            }
            Err(e) => {
                return (
                    session,
                    ClientOutcome::Refused {
                        text: e.to_string(),
                        module: None,
                        line: None,
                    },
                    Vec::new(),
                );
            }
        },
    };
    let mut dialogs = Dialogs {
        answers: opts.answers.clone(),
        taken: 0,
    };
    let (session, _, ran, _) = exec_handler(
        session,
        detached,
        Vec::new(),
        Entry::IdleGlobal { handler },
        &mut dialogs,
        Vec::new(),
        &opts.idle,
        state,
        opts.coverage.0.clone(),
    );
    (session, ran.outcome, ran.events)
}

fn started_here(run: &FormRun) -> bool {
    run.view()
        .clients
        .iter()
        .any(|c| c.command.is_empty() && is_start_handler(&c.handler))
}

pub(crate) fn is_start_handler(handler: &str) -> bool {
    !handler.is_empty() && handler.split(", ").all(|h| START_HANDLERS.contains(&h))
}

fn start_before_handler(
    session: Session,
    run: &mut FormRun,
    dialogs: &mut Dialogs,
    idle: &IdleOptions,
    state: &mut ClientState,
) -> Session {
    if state.start != StartMode::Auto || state.app.is_some() || started_here(run) {
        return session;
    }
    let detached = run.detached_like();
    let (session, ran) = start_client(session, detached, dialogs, idle, state);
    if ran.outcome != ClientOutcome::Done {
        let w = format!(
            "the start of the client did not finish ({}): the client handlers run without it \
             (--client-start off skips it)",
            outcome_text(&ran.outcome)
        );
        run.view_mut().warnings.push(w);
    }
    push_start(run, ran);
    session
}

fn push_start(run: &mut FormRun, ran: ClientRun) {
    let v = run.view_mut();
    v.clients.push(ran);
    let i = v.clients.len() - 1;
    v.runs.push(Ran::Client(i));
}

fn outcome_text(o: &ClientOutcome) -> String {
    match o {
        ClientOutcome::Done => "done".to_string(),
        ClientOutcome::Unknown(t) => format!("unknown: {t}"),
        ClientOutcome::Refused { text, module, line } => {
            format!("refused: {text}{}", place_text(module, line))
        }
        ClientOutcome::NeedsAnswer { text, module, line } => {
            format!("needs an answer: {text}{}", place_text(module, line))
        }
        ClientOutcome::Failed {
            text, module, line, ..
        } => format!(
            "failed: {text}{}",
            place_text(&Some(module.clone()), &Some(*line))
        ),
        ClientOutcome::Unsupported { text, module, line } => format!(
            "unsupported: {text}{}",
            place_text(&Some(module.clone()), &Some(*line))
        ),
    }
}
