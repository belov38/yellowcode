mod check;
mod collections;
mod dialogs;
mod form;
mod host;
mod items;
mod names;
mod notify;
mod platform;
mod queue;
mod recipe;
mod ui;
mod values;
mod windows;

pub use ui::{Answers, Unanswered};
pub(crate) use ui::{ClientOptions, InFormAction, InFormStep};

pub use items::{SelectedRow, Selection};
pub use queue::{IdleMode, IdleOptions};
pub(super) use recipe::find as find_recipe;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use bsl_compiler::{CompatMode, CompileOptions, ExecContext, ModuleKind};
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

#[derive(Clone, Copy)]
pub(crate) struct Types {
    form: TypeId,
    main: TypeId,
    server: TypeId,
    module: TypeId,
    picture: TypeId,
    items: items::ItemTypes,
    coll: collections::CollTypes,
}

pub(crate) struct HostData {
    bridge: Shared,
    instances: Vec<(u32, bsl_vm::ModuleInstanceRef)>,
    forms: Vec<(usize, bsl_vm::ModuleInstanceRef)>,
    ui_forms: Vec<windows::FormVm>,
    main: bsl_vm::Value,
    exports: Vec<bsl_compiler::AppMethodSig>,
    types: Types,
    queue: queue::Queue,
    globals: Vec<String>,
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
    bsl_compiler::compile(&SourceText::from_str(module, src), &o).map_err(|e| {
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
    bsl_stdlib::enums::register_client(&mut reg);
    platform::register(&mut reg);
    notify::register(&mut reg);
    dialogs::register(&mut reg);
    windows::register(&mut reg);
    ui::register(&mut reg);
    queue::register(&mut reg);
    let mut app = |ru: &str, en: &str| {
        reg.register_app_type(bsl_vm::AppTypeInfo {
            name_ru: ru.to_string(),
            name_en: en.to_string(),
            presentation_ru: ru.to_string(),
            presentation_en: en.to_string(),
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
) -> ClientOutcome {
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
            },
        },
        (Err(Exception::Fatal(f)), None) => ClientOutcome::Refused {
            text: f.text.clone(),
            module: f.cause.as_ref().map(|c| c.module_name.to_string_lossy()),
            line: f.cause.as_ref().map(|c| c.line),
        },
    }
}

fn global_exports(session: &mut Session, run: &FormRun) -> Vec<bsl_compiler::AppMethodSig> {
    let mut out = Vec::new();
    for m in run.modules() {
        let (onec_client::ModuleKind::Global, Some(name)) = (m.kind, m.name.as_deref()) else {
            continue;
        };
        if let Ok(s) = session.module_source(&m.id) {
            let text = String::from_utf8_lossy(&s.text);
            out.extend(names::exports_of(
                name,
                text.strip_prefix('\u{feff}').unwrap_or(&text),
            ));
        }
    }
    out
}

type Handled = (Session, FormRun, ClientRun, Vec<(String, Value)>);

pub(crate) struct Dialogs {
    answers: ui::Answers,
    taken: usize,
}

fn exec_handler(
    mut session: Session,
    run: FormRun,
    initial: Vec<(String, Value)>,
    (command, handler): (&str, &str),
    dialogs: &mut Dialogs,
    in_form: Vec<ui::InFormStep>,
    idle: &IdleOptions,
) -> Handled {
    let exports = global_exports(&mut session, &run);
    let names = ClientNames::new(&run, exports.clone());
    let globals: Vec<String> = names
        .commons()
        .filter(|m| m.global)
        .map(|m| m.full.clone())
        .collect();
    let module = names.form_module().to_string();
    let compiled = match run.client_module() {
        Some(text) => compile_form(
            &with_server_methods(text, &run.view().methods),
            &module,
            &names,
        ),
        None => Err((
            "the client module of the form was not read".to_string(),
            None,
        )),
    };
    let refused = |text: String, line: Option<u32>| ClientRun {
        command: command.to_string(),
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
    let (reg, types) = registry();
    let host = Arc::new(host::ClientHost::new(names));
    let rt = Runtime::new(platform_catalog::catalog(), reg, host.clone());
    if let Some((text, line)) = check::first_unsupported(&rt, &compiled, host.names(), handler) {
        return (session, run, refused(text, line), initial);
    }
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
    }));
    let env = bsl_testhost::StandEnv::bench_default().with_time_zone(&ui::client_time_zone());
    let result = {
        let mut ex = rt.execution(Arc::new(env), ExecOptions::default());
        let form = form::form_value(Rc::downgrade(&bridge), types, 0);
        ex.set_host_data(Box::new(HostData {
            bridge: bridge.clone(),
            instances: Vec::new(),
            forms: Vec::new(),
            ui_forms: Vec::new(),
            main: bsl_vm::Value::Object(form.clone()),
            exports,
            types,
            queue: queue::Queue::new(idle.clone()),
            globals,
        }));
        let r = ex
            .instantiate(&compiled, ModuleContext::Form(form))
            .and_then(|inst| {
                if let Some(d) = host_data(&mut ex) {
                    d.forms.push((0, inst.clone()));
                }
                let params = inst
                    .module()
                    .method(handler)
                    .map_or(0, |(_, m)| m.params.len());
                let mut args: Vec<Arg> = (0..params.min(1))
                    .map(|_| Arg::Val(values::server_value(types.server, None, "КомандаФормы")))
                    .collect();
                let v = ex.call(&inst, handler, &mut args)?;
                queue::drain(&mut ex)?;
                Ok(v)
            })
            .and_then(|v| match windows::run_in_form(&mut ex, None) {
                Ok(()) => queue::drain(&mut ex).map(|()| v),
                Err(bsl_vm::CallError::Exc(e)) => Err(e),
                Err(bsl_vm::CallError::Host(e)) => Err(ex.error(e)),
            });
        flush_messages(&mut ex);
        ex.drop_suspended();
        drop(ex.take_host_data());
        r
    };
    drop(rt);
    drop(host);
    let mut b = match Rc::try_unwrap(bridge) {
        Ok(b) => b.into_inner(),
        Err(_) => unreachable_bridge(),
    };
    dialogs.answers = std::mem::take(&mut b.ui.answers);
    dialogs.taken = b.ui.taken;
    let opened = std::mem::take(&mut b.ui.forms);
    for (i, f) in opened.iter().enumerate() {
        if !f.closed {
            b.events.push(ClientEvent::Form {
                what: if f.open { "left open" } else { "not shown" }.to_string(),
                form: i + 1,
                name: f.name.clone(),
                detail: None,
            });
        }
    }
    let views = b
        .session
        .forms_close(opened.into_iter().map(|f| f.run).collect());
    let outcome = outcome_of(result, b.stop.clone(), &b.ui.unsupported);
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

fn initial_of(run: &FormRun, change: &ObjectChange) -> Result<Vec<(String, Value)>, FormError> {
    if !change.tables.is_empty() {
        return Err(FormError::Refused(
            "rows of tables are not changed before a command whose handler runs on the client (not implemented)"
                .to_string(),
        ));
    }
    change.set.iter().map(|a| run.typed(a)).collect()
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
    let mut run = match session.form_open(&req.target, true) {
        Ok(r) => r,
        Err(e) => return (session, Err(e)),
    };
    if let Err(e) = items::apply_selection(&mut session, &mut run, &opts.selections) {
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
        .find(|(at, _)| !matches!(planned.get(*at), Some(Plan::Client { .. })))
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
            Plan::Client { command, handler } => {
                let mut initial = match initial_of(&run, &step.change) {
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
                let (s, r, ran, left) = exec_handler(
                    session,
                    run,
                    carried,
                    (&command, &handler),
                    &mut dialogs,
                    in_form,
                    &opts.idle,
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
                    let e = SessionError::Form(FormError::Refused(format!(
                        "the command {command}: its client handler {handler} is not run: {text}{}",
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
    let view = session.form_close(run);
    (session, Ok(view))
}
