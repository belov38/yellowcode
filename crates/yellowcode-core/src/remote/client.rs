mod check;
mod collections;
mod dialogs;
mod event;
mod files;
mod form;
mod host;
mod html_dom;
mod items;
mod names;
mod notify;
mod planner;
mod platform;
mod queue;
mod recipe;
mod sheet;
mod ui;
pub(crate) use ui::client_time_zone;
mod user_message;
mod values;
mod windows;

pub use ui::{Answers, FileDialogs, StartMode, Unanswered};
pub(crate) use ui::{ClientOptions, Coverage, InFormAction, InFormStep};

pub use items::{SelectedRow, Selection};
pub use queue::{IdleMode, IdleOptions};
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopKind {
    Refused,
    Unknown,
    NeedsAnswer,
}

pub(crate) struct Bridge {
    session: Session,
    run: FormRun,
    command: String,
    pending: Vec<(String, Value)>,
    events: Vec<ClientEvent>,
    stop: Option<Stop>,
    members: Vec<(String, Vec<onec_client::Member>)>,
    items: items::ItemsHost,
    ui: ui::Ui,
    main_closed: bool,
    pub(crate) chosen: Option<Value>,
    pub(crate) owner_lost: bool,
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

pub(crate) fn pending_change(
    pending: &[(String, Value)],
    place: onec_client::MethodPlace,
) -> ObjectChange {
    match place {
        onec_client::MethodPlace::Server => ObjectChange {
            set: pending
                .iter()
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
        "ОкноКлиентскогоПриложения",
        "Окно приложения",
        "Application window",
    ),
    (
        "ФормаКлиента",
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
    main: TypeId,
    server: TypeId,
    module: TypeId,
    picture: TypeId,
    app: TypeId,
    dom: TypeId,
    cmd_params: TypeId,
    window: TypeId,
    items: items::ItemTypes,
    coll: collections::CollTypes,
}

pub(crate) struct HostData {
    bridge: Shared,
    instances: Vec<(u32, bsl_vm::ModuleInstanceRef)>,
    forms: Vec<(usize, bsl_vm::ModuleInstanceRef)>,
    ui_forms: Vec<windows::FormVm>,
    main: bsl_vm::Value,
    code: Rc<Code>,
    app: Option<bsl_vm::ModuleInstanceRef>,
    server_reuse: ServerReuse,
    connection: String,
    client_id: [u8; 16],
    app_title: String,
    attr_values: Vec<((usize, usize), String, bsl_vm::Value)>,
    item_values: Vec<((usize, i64), &'static str, bsl_vm::Value)>,
    planners: Vec<((String, usize), String)>,
    field_doms: html_dom::FieldDoms,
    compiled: Vec<(String, Arc<bsl_compiler::CompiledModule>)>,
    types: Types,
    queue: queue::Queue,
    globals: Vec<String>,
    clear_rows: Option<String>,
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
        b.events
            .extend(messages.into_iter().map(|m| ClientEvent::Output {
                kind: "Сообщить".to_string(),
                text: m.text,
            }));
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
    let o = CompileOptions {
        module_name: module,
        kind: ModuleKind::Form,
        context: ExecContext::ThinClient,
        compat: CompatMode::DontUse,
        catalog: platform_catalog::catalog(),
        app: names,
        extension: None,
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

fn with_server_methods(text: &str, methods: &[onec_client::ServerMethod]) -> String {
    let mut out = text.to_string();
    for m in methods {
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
            "\n{directive}\n{open} {}({})\n{close}",
            m.name,
            params.join(", ")
        ));
    }
    out
}

fn registry() -> (Registry, Types) {
    let mut reg = Registry::new(platform_catalog::catalog());
    bsl_stdlib::register(&mut reg);
    bsl_stdlib::values::register_system_info(&mut reg, Some(Arc::new(platform::system_info)));
    bsl_stdlib::enums::register_client(&mut reg);
    platform::register(&mut reg);
    bsl_stdlib::collab::register(&mut reg);
    super::planner::register(&mut reg, || std::rc::Rc::new(planner::ClientLeaves));
    notify::register(&mut reg);
    user_message::register(&mut reg);
    dialogs::register(&mut reg);
    windows::register(&mut reg);
    ui::register(&mut reg);
    files::register(&mut reg);
    queue::register(&mut reg);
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
    let types = Types {
        form: app("ФормаКлиента", "ClientForm"),
        main: app("ДанныеФормыКлиента", "ClientFormData"),
        server: app(values::SERVER_VALUE_RU, values::SERVER_VALUE_EN),
        module: app("ОбщийМодульСервера", "ServerCommonModule"),
        picture: app("КартинкаКлиента", "ClientPicture"),
        app: app("КлиентскоеПриложениеКлиента", "ClientApplicationOfClient"),
        dom: app("ДокументПоляHTMLКлиента", "ClientHTMLFieldDocument"),
        cmd_params: app("ПараметрыВыполненияКоманды", "CommandExecuteParameters"),
        window: app("ОкноКлиентскогоПриложения", "ClientApplicationWindow"),
        items: items::ItemTypes {
            all: app("ЭлементыФормыКлиента", "ClientFormItems"),
            item: app("ЭлементФормыКлиента", "ClientFormItem"),
            list: app("СписокВыбораКлиента", "ClientChoiceList"),
            rows: app("ВыделенныеСтрокиКлиента", "ClientSelectedRows"),
        },
        coll: collections::CollTypes {
            collection: app("КоллекцияДанныхФормыКлиента", "ClientFormDataCollection"),
            row: app("СтрокаДанныхФормыКлиента", "ClientFormDataRow"),
        },
    };
    (reg, types)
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

#[derive(Default)]
pub(crate) struct ClientState {
    pub(crate) text_left: bool,
    start: StartMode,
    code: Option<Rc<Code>>,
    app: Option<bsl_vm::ModuleInstanceRef>,
    reuse: bsl_vm::ReuseStore,
    server_reuse: ServerReuse,
    compiled: Vec<(String, Arc<bsl_compiler::CompiledModule>)>,
    connection: String,
    client_id: [u8; 16],
    app_title: String,
    planners: Vec<((String, usize), String)>,
    field_doms: html_dom::FieldDoms,
    clock: Option<Arc<dyn bsl_vm::SessionEnv>>,
    pub(crate) keep_opened: bool,
    detached: Option<FormRun>,
    pub(crate) kept: Vec<Live>,
    owned: Vec<String>,
    pub(crate) kept_owners: Vec<FormOwner>,
    clear_rows: Option<String>,
    pub(crate) chosen: Option<Value>,
    pub(crate) closed_by_code: bool,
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
    pub(crate) fn set_clock(&mut self, clock: Arc<dyn bsl_vm::SessionEnv>) {
        self.clock = Some(clock);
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
    ErrorDisplay(&'a ErrorShown),
    Command(&'a CommandRun),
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
    bsl_compiler::compile(&SourceText::from_module_str(&c.module, &c.text), &o).map_err(|e| {
        (
            format!(
                "the module of the command does not compile: {}",
                e.render(bsl_compiler::Lang::Ru)
            ),
            Some(e.line),
        )
    })
}

fn run_command(
    ex: &mut Execution,
    compiled: &Arc<bsl_compiler::CompiledModule>,
    c: &CommandRun,
    types: Types,
) -> Result<bsl_vm::Value, Exception> {
    let inst = ex.instantiate(compiled, ModuleContext::None)?;
    let params = inst
        .module()
        .method(&c.handler)
        .map_or(0, |(_, m)| m.params.len());
    let mut args: Vec<Arg> = vec![
        Arg::Val(bsl_vm::Value::Undefined),
        Arg::Val(bsl_vm::Value::Object(Rc::new(CommandParams {
            ty: types.cmd_params,
            window: types.window,
            link: c.link.clone(),
        }))),
    ];
    args.truncate(params);
    let v = ex.call(&inst, &c.handler, &mut args)?;
    queue::drain(ex)?;
    Ok(v)
}

struct CommandParams {
    ty: TypeId,
    window: TypeId,
    link: String,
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
            0 => bsl_vm::Value::Object(Rc::new(MainWindow { ty: self.window })),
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
        Err(stop(
            ex,
            &format!(
                "ОкноКлиентскогоПриложения.{name}: not supported on this client (not implemented)"
            ),
            false,
        ))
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
        _: bsl_vm::MemberId,
        _: &mut [Arg],
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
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
    let (command, handler) = match entry {
        Entry::Handler { command, handler } => (command, handler.to_string()),
        Entry::Event(p) => ("", p.handler.clone()),
        Entry::Open { handler } => ("", handler.to_string()),
        Entry::Item { item, handler, .. } | Entry::Planner { item, handler, .. } => {
            (item, handler.to_string())
        }
        Entry::Start => ("", START_HANDLERS.join(", ")),
        Entry::Close(_) => ("", "ПередЗакрытием".to_string()),
        Entry::ErrorDisplay(_) => ("", ERROR_HANDLER.to_string()),
        Entry::Command(c) => ("", c.handler.clone()),
    };
    let handler = handler.as_str();
    let event = match entry {
        Entry::Event(p) => Some(p.target.clone()),
        _ => None,
    };
    let names = match entry {
        Entry::Handler { .. }
        | Entry::Open { .. }
        | Entry::Event(_)
        | Entry::Item { .. }
        | Entry::Planner { .. }
        | Entry::Close(_) => ClientNames::new(&run, code.exports.clone(), code.app_vars.clone()),
        Entry::Start | Entry::ErrorDisplay(_) | Entry::Command(_) => {
            ClientNames::application(&run, code.exports.clone(), code.app_vars.clone())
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
        (Entry::Start | Entry::ErrorDisplay(_), _, Some(text)) => compile_application(text, &names),
        (Entry::Start | Entry::ErrorDisplay(_), _, None) => {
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
            | Entry::Open { .. }
            | Entry::Event(_)
            | Entry::Item { .. }
            | Entry::Planner { .. }
            | Entry::Close(_),
            Some(text),
            _,
        ) => compile_form(
            &with_server_methods(text, &run.view().methods),
            &module,
            &names,
        ),
        (
            Entry::Handler { .. }
            | Entry::Open { .. }
            | Entry::Event(_)
            | Entry::Item { .. }
            | Entry::Planner { .. }
            | Entry::Close(_),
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
    if matches!(entry, Entry::Open { .. }) && compiled.method(handler).is_none() {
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
    let app_names = ClientNames::application(&run, code.exports.clone(), code.app_vars.clone());
    let (reg, types) = registry();
    let host = Arc::new(host::ClientHost::new(names));
    let rt = Runtime::new(platform_catalog::catalog(), reg, host.clone());
    let checked: Vec<&str> = match entry {
        Entry::Handler { .. } | Entry::Open { .. } | Entry::Event(_) | Entry::Item { .. } => {
            vec![handler]
        }
        Entry::Planner { .. } if handler.is_empty() => Vec::new(),
        Entry::Planner { .. } => vec![handler],
        Entry::Start => START_HANDLERS.to_vec(),
        Entry::Command(c) => vec![c.handler.as_str()],
        Entry::Close(_) => Vec::new(),
        Entry::ErrorDisplay(_) => vec![ERROR_HANDLER],
    };
    for h in checked {
        if let Some((text, line)) = check::first_unsupported(&rt, &compiled, host.names(), h) {
            return (session, run, refused(text, line), initial);
        }
    }
    let owner_lost = state.owned.iter().any(|id| id == run.instance_id());
    let bridge: Shared = Rc::new(RefCell::new(Bridge {
        session,
        run,
        command: command.to_string(),
        pending: initial,
        events: Vec::new(),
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
        chosen: None,
        owner_lost,
    }));
    let own = bsl_testhost::StandEnv::bench_default().with_time_zone(&ui::client_time_zone());
    let env: Arc<dyn bsl_vm::SessionEnv> = match &state.clock {
        Some(clock) => Arc::new(ClientEnv {
            own,
            clock: clock.clone(),
        }),
        None => Arc::new(own),
    };
    let mut windowed: Vec<(bool, bool, Owner)> = Vec::new();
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
        let form = form::form_value(Rc::downgrade(&bridge), types, 0);
        ex.set_host_data(Box::new(HostData {
            bridge: bridge.clone(),
            instances: Vec::new(),
            forms: Vec::new(),
            ui_forms: Vec::new(),
            main: bsl_vm::Value::Object(form.clone()),
            code: code.clone(),
            app: state.app.clone(),
            server_reuse: std::mem::take(&mut state.server_reuse),
            attr_values: Vec::new(),
            item_values: Vec::new(),
            planners: std::mem::take(&mut state.planners),
            field_doms: std::mem::take(&mut state.field_doms),
            connection: state.connection.clone(),
            client_id: state.client_id,
            app_title: std::mem::take(&mut state.app_title),
            compiled: std::mem::take(&mut state.compiled),
            types,
            queue: queue::Queue::new(idle.clone()),
            globals,
            clear_rows: state.clear_rows.take(),
        }));
        let r = match entry {
            Entry::Start => run_start(&mut ex, state, &code, &app_names),
            Entry::Close(all) => ex
                .instantiate(&compiled, ModuleContext::Form(form))
                .and_then(|inst| {
                    if let Some(d) = host_data(&mut ex) {
                        d.forms.push((0, inst.clone()));
                    }
                    let closed = match windows::close_by_user(&mut ex, all) {
                        Ok(c) => c,
                        Err(bsl_vm::CallError::Exc(e)) => return Err(e),
                        Err(bsl_vm::CallError::Host(e)) => return Err(ex.error(e)),
                    };
                    queue::drain(&mut ex)?;
                    Ok(bsl_vm::Value::Bool(closed))
                }),
            Entry::ErrorDisplay(shown) => {
                run_error_display(&mut ex, state, &code, &app_names, shown)
            }
            Entry::Command(c) => run_command(&mut ex, &compiled, c, types),
            Entry::Handler { .. }
            | Entry::Open { .. }
            | Entry::Event(_)
            | Entry::Item { .. }
            | Entry::Planner { .. } => ex
                .instantiate(&compiled, ModuleContext::Form(form))
                .and_then(|inst| {
                    if let Some(d) = host_data(&mut ex) {
                        d.forms.push((0, inst.clone()));
                    }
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
                    let params = inst
                        .module()
                        .method(handler)
                        .map_or(0, |(_, m)| m.params.len());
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
                    let v = ex.call(&inst, handler, &mut args)?;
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
        planner::kept_changes(&mut ex);
        ex.drop_suspended();
        state.reuse = ex.detach_reuse();
        if let Some(d) = ex.take_host_data()
            && let Ok(d) = d.downcast::<HostData>()
        {
            state.server_reuse = d.server_reuse;
            state.compiled = d.compiled;
            state.app_title = d.app_title;
            state.planners = d.planners;
            state.field_doms = d.field_doms;
            let same = |a: &bsl_vm::Value, b: &bsl_vm::Value| match (a, b) {
                (bsl_vm::Value::Object(x), bsl_vm::Value::Object(y)) => Rc::ptr_eq(x, y),
                _ => false,
            };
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
                    } else {
                        Owner::Other
                    };
                    (
                        matches!(f.on_close, bsl_vm::Value::Undefined)
                            && matches!(f.mode, bsl_vm::Value::Undefined),
                        !matches!(f.owner, bsl_vm::Value::Undefined),
                        owner,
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
    dialogs.taken = b.ui.taken;
    let opened = std::mem::take(&mut b.ui.forms);
    let left = |i: usize, f: &ui::Opened| {
        let own_window = windowed.get(i).is_some_and(|w| w.0);
        (f.open && !f.closed, own_window)
    };
    let mut keep = state.keep_opened && result.is_ok() && b.stop.is_none();
    if keep
        && let Some(f) = opened
            .iter()
            .enumerate()
            .find(|(i, f)| left(*i, f) == (true, false))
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
    let base = state.kept.len();
    let mut kept_at: Vec<Option<usize>> = Vec::new();
    for (i, f) in opened.into_iter().enumerate() {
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
            let modified = f.run.view().modified;
            state.kept.push(Live {
                run: f.run,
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
        closing.push(f.run);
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
        .filter(|(n, _)| !own.iter().any(|a| same(a, n)))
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
        .handler_of(onec_client::FormEvent::OnOpen)
        .map(str::to_string)
    {
        session = start_before_handler(session, &mut run, &mut dialogs, &opts.idle, &mut state);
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
                match session.form_method_call(&mut run, &change, &method, &params, command, false)
                {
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
    let (session, run, pending, failed) =
        document_complete(session, run, pending, &mut dialogs, opts, state);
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
    let mut pending = Vec::new();
    let mut shown = true;
    let mut failed = None;
    if let Some(h) = run
        .handler_of(onec_client::FormEvent::OnOpen)
        .map(str::to_string)
    {
        session = start_before_handler(session, &mut run, dialogs, &opts.idle, state);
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
    let view = run.snapshot();
    if run.current().item.is_none()
        && let Some(bar) = onec_client::command_bar_alone(&view.item_states, view.layout.as_ref())
    {
        run.current_mut().item = Some(bar);
    }
    if shown && failed.is_none() {
        (session, run, pending, failed) =
            document_complete(session, run, pending, dialogs, opts, state);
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

pub(crate) fn start_choice_live(
    mut session: Session,
    mut live: Live,
    item: &str,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<(i64, Live), String>) {
    let found = (|| -> Result<(i64, onec_client::Ref), String> {
        let run = &live.run;
        let view = run.snapshot();
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        if !it.visible || !it.enabled || it.read_only {
            return Err(format!("the item {item} is not available"));
        }
        for event in ["НачалоВыбора", "ОбработкаВыбора", "ВыборЗначения"]
        {
            if run
                .view()
                .handlers
                .iter()
                .any(|h| h.item.as_deref() == Some(item) && h.event == Some(event))
            {
                return Err(format!(
                    "the start of the choice of {item} with its handler of {event} is not implemented in the replica"
                ));
            }
        }
        if current_line(run, it).is_some() {
            return Err(format!(
                "the start of the choice of the column {item} of a table is not implemented in the replica"
            ));
        }
        let data = it
            .data_path
            .clone()
            .ok_or_else(|| format!("the item {item} has no data path"))?;
        let ty = run.catalog_ref_type(&data).ok_or_else(|| {
            format!(
                "the start of the choice of {item}, not a field of one reference to a catalog, is not implemented in \
                 the replica"
            )
        })?;
        let path = run.path_of(&data).map_err(|e| e.to_string())?;
        let now = live
            .pending
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, v)| v.clone())
            .or_else(|| run.value_of(&data));
        let current = match now {
            Some(Value::Ref(r)) if r.type_name() == &ty => r,
            _ => onec_client::Ref::new(ty, onec_client::Uuid::from_bytes([0; 16]))
                .map_err(|e| e.to_string())?,
        };
        Ok((it.id, current))
    })();
    let (id, current) = match found {
        Ok(f) => f,
        Err(e) => return (session, live, Err(e)),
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
    if referenced && of_main {
        let untouched = !live.modified
            && live.pending.is_empty()
            && live.run.view().calls.iter().all(|c| c.set.is_empty());
        if !untouched {
            return (
                session,
                live,
                Err(format!(
                    "{item}: the lock of the object of a form changed before the start of the choice is not implemented in the replica"
                )),
            );
        }
        if let Err(e) = session.form_lock(&mut live.run) {
            return (session, live, Err(e.to_string()));
        }
    }
    let mut run = match session.form_open_choice(&live.run, &current) {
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
    (session, live, Ok((id, choice)))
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
    let plan = match run.plan(&onec_client::FormAction::Command(name.to_string()), true) {
        Ok(p) => p,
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
            match session.form_method_call(&mut run, &change, &method, &params, command, false) {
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

pub(crate) fn close_live(
    mut session: Session,
    live: Live,
    all: bool,
    opts: &ClientOptions,
    state: &mut ClientState,
) -> (Session, Live, Result<bool, String>) {
    if live.run.client_module().is_none() {
        let r = if live.modified && !all {
            Err("the question of the platform on the close of a modified form by the user is not implemented in the replica".to_string())
        } else {
            Ok(true)
        };
        return (session, live, r);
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

fn search_text(
    session: &mut Session,
    run: &FormRun,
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
            .choice_by_string(&ty, it.choice_folders, text)
            .map_err(|e| format!("the choice data of {item}: {e}"))?;
        return Ok(Some(match hits.as_slice() {
            [one] => Searched::Taken(one.value.clone()),
            _ => Searched::Left,
        }));
    }
    let Some(ty) = run.catalog_ref_type(&data) else {
        return Ok(None);
    };
    let typed = run.typed(&onec_client::Assign {
        name: data,
        input: onec_client::Input::Text(text.clone()),
    });
    if typed.is_ok() {
        return Ok(None);
    }
    let hits = session
        .choice_by_string(&ty, it.choice_folders, text)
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
    let given = match search_text(&mut session, &run, item, change) {
        Ok(None) => Ok(change),
        Ok(Some(Searched::Taken(v))) => {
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
        Ok(Target::Cell { id, table, edit }) => match run.set_cells_on_client(&[edit]) {
            Err(e) => Err(format!(
                "the change of {item} is not implemented in the replica: {e}"
            )),
            Ok(()) => {
                if marks_modified(&run, &table) {
                    modified = true;
                    run.view_mut().modified = true;
                }
                let r;
                (session, run, pending, r) =
                    on_change_live(session, run, pending, item, id, opts, state);
                r
            }
        },
        Ok(Target::Field(id, path, value)) => {
            if marks_modified(&run, &path) {
                modified = true;
                run.view_mut().modified = true;
            }
            match pending.iter_mut().find(|(p, _)| *p == path) {
                Some(p) => p.1 = value,
                None => pending.push((path, value)),
            }
            if matches!(change, FieldChange::Text(_) | FieldChange::Clear)
                && let Some(next) = next_input_item(&run, id)
            {
                run.current_mut().item = Some(next);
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
    if let Some(next) = next_input_item(&run, id) {
        run.current_mut().item = Some(next);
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
    if let Some(next) = next_input_item(&run, id) {
        run.current_mut().item = Some(next);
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
) -> (Session, Result<(), String>) {
    let handler = match session
        .command_by_url(link)
        .and_then(|id| session.command_handler(&id))
    {
        Ok(h) => h,
        Err(e) => return (session, Err(e.to_string())),
    };
    let Some(run) = state.detached.as_ref().map(FormRun::detached_like) else {
        return (
            session,
            Err("a command run by its link before the start of the client: not implemented".into()),
        );
    };
    let c = CommandRun {
        module: handler.module,
        text: handler.client,
        handler: handler.handler,
        link: link.to_string(),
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
    (session, result)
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
    let result = match page_change(&run, page) {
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
pub enum RowAction {
    Find(Vec<(String, String)>),
    Activate(usize),
    StartEdit,
    EndEdit,
    Choose,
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
        modified,
    } = live;
    let event = match action {
        RowAction::Activate(0) if empty_table(&mut session, &mut run, table) => Ok(None),
        RowAction::Activate(_) | RowAction::Find(_) if list_table(&run, table).is_some() => {
            list_select(&mut session, &mut run, table, &action)
                .map(|()| Some(("ПриАктивизацииСтроки", "OnActivateRow")))
        }
        RowAction::Find(_) => Err(format!(
            "a row of {table} by the texts of its cells (no dynamic list) is not implemented in the replica"
        )),
        RowAction::Activate(n) => items::apply_selection(
            &mut session,
            &mut run,
            &[Selection {
                table: table.to_string(),
                current: true,
                rows: vec![SelectedRow::Number(vec![n + 1])],
            }],
        )
        .map(|()| {
            if let Some(id) = run.find_item(table).map(|i| i.id) {
                run.current_mut().item = Some(id);
            }
            Some(("ПриАктивизацииСтроки", "OnActivateRow"))
        })
        .map_err(|e| e.to_string()),

        RowAction::Choose => {
            let row = run
                .find_item(table)
                .filter(|i| i.tag == "table")
                .map(|i| i.id)
                .and_then(|id| run.current().table(id).and_then(|t| t.row.clone()));
            if row.is_none() && empty_table(&mut session, &mut run, table) {
                Ok(None)
            } else {
                Err(format!(
                    "the choice of a row of {table} is not implemented in the replica"
                ))
            }
        }
        RowAction::StartEdit | RowAction::EndEdit => {
            let row = run
                .find_item(table)
                .filter(|i| i.tag == "table")
                .map(|i| i.id)
                .and_then(|id| run.current().table(id).and_then(|t| t.row.clone()));
            let before_end =
                run.view().handlers.iter().any(|h| {
                    h.item.as_deref() == Some(table) && h.event_en == Some("BeforeEditEnd")
                });
            if row.is_none() {
                Err(format!("the table {table} has no current row"))
            } else if matches!(action, RowAction::StartEdit) {
                Ok(Some(("ПриНачалеРедактирования", "OnStartEdit")))
            } else if before_end {
                Err(format!(
                    "ПередОкончаниемРедактирования of {table} is not implemented in the replica"
                ))
            } else {
                Ok(Some(("ПриОкончанииРедактирования", "OnEditEnd")))
            }
        }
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

fn list_select(
    session: &mut Session,
    run: &mut FormRun,
    table: &str,
    action: &RowAction,
) -> Result<(), String> {
    session.form_items(run).map_err(|e| e.to_string())?;
    let id = list_table(run, table).ok_or_else(|| format!("{table}: no dynamic list"))?;
    let rows = run.list_rows(id).unwrap_or_default();
    let at = match action {
        RowAction::Activate(n) => (*n < rows.len()).then_some(*n).ok_or_else(|| {
            format!(
                "{table}: no row {} in the first portion of the list ({} rows)",
                n + 1,
                rows.len()
            )
        })?,
        RowAction::Find(want) => {
            let mut fields = Vec::with_capacity(want.len());
            for (title, pattern) in want {
                let field = run
                    .items()
                    .iter()
                    .filter(|i| table_of(run, i) == Some(id))
                    .find(|i| i.title.as_deref() == Some(title.as_str()))
                    .and_then(|i| i.data_path.as_deref())
                    .and_then(|p| p.rsplit('.').next())
                    .map(str::to_string)
                    .ok_or_else(|| format!("{table}: no column titled {title}"))?;
                fields.push((field, pattern));
            }
            let mut found = None;
            for (k, r) in rows.iter().enumerate() {
                let mut all = true;
                for (field, pattern) in &fields {
                    let Some((_, _, v)) = r
                        .cells
                        .iter()
                        .find(|(ru, en, _)| same(ru, field) || same(en, field))
                    else {
                        return Err(format!("{table}: no field {field} in the rows of the list"));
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
            found.ok_or_else(|| {
                format!("{table}: no row of the first portion of the list with these texts")
            })?
        }
        _ => return Err(format!("{table}: not a choice of a row")),
    };
    let key = match rows.get(at).and_then(|r| r.key.as_ref()) {
        Some(Value::Ref(r)) => r.clone(),
        other => {
            return Err(format!(
                "{table}: a row of the list without a reference ({other:?})"
            ));
        }
    };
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
                    .and_then(|rows| rows.into_iter().next())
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
                }
                run.current_mut().item = Some(id);
                *out = Some(ListChosen::Done);
                Ok(())
            }),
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
}

impl PageChange {
    fn apply(&self, run: &mut FormRun) {
        let cur = run.current_mut();
        match cur.pages.iter_mut().find(|(g, _)| *g == self.group) {
            Some(e) => e.1 = self.page_name.clone(),
            None => cur.pages.push((self.group, self.page_name.clone())),
        }
        if let Some(first) = self.first {
            cur.item = Some(first);
        }
    }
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
    Ok(Some(PageChange {
        group: group.id,
        group_name: group.name.clone(),
        page_name: it.name.clone(),
        first: first_input_in(run, it.id),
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
                && match i.tag.as_str() {
                    "field" => i.kind.as_deref() != Some("LabelField"),
                    "table" => true,
                    _ => false,
                }
                && inside(i.id)
        })
        .map(|i| i.id)
}

fn next_input_item(run: &FormRun, id: i64) -> Option<i64> {
    let view = run.snapshot();
    let at = view.item_states.iter().position(|i| i.id == id)?;
    view.item_states
        .iter()
        .skip(at + 1)
        .find(|i| {
            i.visible
                && i.enabled
                && !i.predefined
                && match i.tag.as_str() {
                    "field" => i.kind.as_deref() != Some("LabelField"),
                    "table" => true,
                    _ => false,
                }
        })
        .map(|i| i.id)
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
    },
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
    if !it.visible || !it.enabled || it.read_only {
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
        let (table, line, coll, row) = found?;
        let column = data
            .strip_prefix(table.as_str())
            .and_then(|c| c.strip_prefix('.'))
            .unwrap_or_default()
            .to_string();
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
        });
    }
    let input = match change {
        FieldChange::Text(t) => onec_client::Input::Text(t.clone()),
        FieldChange::Clear => onec_client::Input::Text(String::new()),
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

pub(crate) fn write_live(
    mut session: Session,
    live: Live,
    document: bool,
    mode: Option<&'static str>,
) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        mut modified,
    } = live;
    let flag = |name: &str| matches!(run.value_of(name), Some(Value::Bool(true)));
    let mode = document.then(|| {
        mode.unwrap_or_else(|| {
            onec_client::write::default_document_mode(
                flag("Объект.Проведен"),
                flag("Объект.ПометкаУдаления"),
            )
        })
    });
    let change = with_pending(&run, &pending, &ObjectChange::default());
    let result = match session.form_write_call(&mut run, &change, mode) {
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

pub(crate) fn reread_live(mut session: Session, live: Live) -> (Session, Live, Result<(), String>) {
    let Live {
        mut run,
        mut pending,
        shown,
        failed,
        mut modified,
    } = live;
    let change = with_pending(&run, &pending, &ObjectChange::default());
    let result = match session.form_read_call(&mut run, &change) {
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
        let calls_before = run.view().calls.len();
        let (s, r, ran, _) = exec_handler(
            session,
            run,
            Vec::new(),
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
) -> (Session, Result<(), String>) {
    let detached = match session.client_start() {
        Ok(r) => r,
        Err(e) => return (session, Err(e.to_string())),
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
    (session, result)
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
