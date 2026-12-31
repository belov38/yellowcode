use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

use bsl_compiler::{
    AppGlobal, AppNames, CommonFlags, CompatMode, CompileOptions, CompiledModule, ExecContext,
    ModuleKind,
};
use bsl_prim::{Str, fold_name};
use bsl_syntax::SourceText;
use bsl_vm::{
    AppHost, Arg, CallError, CallResult, Exception, Execution, GuardedOp, HostError, HostObject,
    MemberId, MemberKind, ModuleContext, ModuleInstanceRef, ModuleRef, TypeId, Value as VmValue,
};
use onec_client::{
    CallOutcome, Cell, ClientEvent, MemberKind as Kind, MethodPlace, SessionError, Value,
};

use super::names::{ClientNames, CommonModule};
use super::values::{arg_value, from_vm, raw_to_vm, to_vm};
use super::{Shared, flush_messages, host_data, stop};

fn command_method(
    ex: &mut Execution,
    bridge: &super::Shared,
    id: &str,
    name: &str,
    args: &mut [Arg],
    params: &[Value],
) -> Result<VmValue, Exception> {
    let ty = ClientHost::server_type(ex);
    let r = bridge
        .borrow_mut()
        .session
        .command_module_call(id, name, params);
    let event = |ret: Option<Value>, failed: Option<String>| ClientEvent::Module {
        module: id.to_string(),
        method: name.to_string(),
        ret,
        failed,
    };
    match r {
        Ok((values, messages)) => {
            {
                let mut b = bridge.borrow_mut();
                b.events.push(event(values.ret.clone(), None));
                b.events
                    .extend(messages.into_iter().map(|m| ClientEvent::Output {
                        kind: "Сообщить".to_string(),
                        text: m.text,
                    }));
            }
            for (i, (a, v)) in args.iter().zip(&values.params).enumerate() {
                if values.not_returned.contains(&i) {
                    continue;
                }
                if let Arg::Place(p) = a {
                    p.set(ex, to_vm(ex, v, ty))?;
                }
            }
            if let Some(raw) = &values.raw_ret {
                return Ok(raw_to_vm(ex, raw, ty));
            }
            Ok(values
                .ret
                .as_ref()
                .map_or(VmValue::Undefined, |v| to_vm(ex, v, ty)))
        }
        Err(SessionError::Sent { error, .. }) => Err(stop(ex, &format!("{name}: {error}"), true)),
        Err(SessionError::Step {
            message, causes, ..
        }) => {
            bridge
                .borrow_mut()
                .events
                .push(event(None, Some(message.clone())));
            let other = with_causes(HostError::text(&message, &message), &causes);
            Err(server_exception(ex, bridge, other))
        }
        Err(e) => Err(stop(
            ex,
            &format!("{name}: refused before the call: {e}"),
            false,
        )),
    }
}

pub(crate) struct ClientHost {
    names: ClientNames,
    clients: Vec<CommonModule>,
    servers: Vec<CommonModule>,
}

impl ClientHost {
    pub(crate) fn new(names: ClientNames) -> ClientHost {
        let mut clients: Vec<CommonModule> =
            names.commons().filter(|m| m.client).cloned().collect();
        let mut servers: Vec<CommonModule> =
            names.commons().filter(|m| !m.client).cloned().collect();
        clients.sort_by(|a, b| a.code.cmp(&b.code));
        servers.sort_by(|a, b| a.code.cmp(&b.code));
        ClientHost {
            names,
            clients,
            servers,
        }
    }

    pub(crate) fn names(&self) -> &ClientNames {
        &self.names
    }

    pub(crate) fn module_ref_by_code(&self, code: &str) -> Option<u32> {
        self.clients
            .iter()
            .position(|m| fold_name(&m.code) == fold_name(code))
            .and_then(|i| u32::try_from(i).ok())
    }

    fn bridge(ex: &mut Execution) -> Option<Shared> {
        host_data(ex).map(|d| d.bridge.clone())
    }

    pub(super) fn server_type(ex: &mut Execution) -> TypeId {
        host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.server)
    }

    fn compile_client(
        &self,
        ex: &mut Execution,
        m: &CommonModule,
    ) -> Result<Arc<CompiledModule>, Exception> {
        let known = host_data(ex).and_then(|d| {
            d.compiled
                .iter()
                .find(|(c, _)| fold_name(c) == fold_name(&m.code))
                .map(|(_, c)| c.clone())
        });
        if let Some(c) = known {
            return Ok(c);
        }
        let compiled = self.compile_text(ex, m)?;
        if let Some(d) = host_data(ex) {
            d.compiled.push((m.code.clone(), compiled.clone()));
        }
        Ok(compiled)
    }

    fn compile_text(
        &self,
        ex: &mut Execution,
        m: &CommonModule,
    ) -> Result<Arc<CompiledModule>, Exception> {
        let Some(bridge) = Self::bridge(ex) else {
            return Err(stop(ex, "the client code runs without its session", false));
        };
        let source = bridge.borrow_mut().session.module_source(&m.id);
        let source = match source {
            Ok(s) => s,
            Err(e) => {
                let t = format!("the client common module {} was not read: {e}", m.code);
                return Err(stop(ex, &t, false));
            }
        };
        let text = String::from_utf8_lossy(&source.text).into_owned();
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let o = CompileOptions {
            module_name: &m.full,
            kind: ModuleKind::Common(CommonFlags {
                client_managed: true,
                global: m.global,
                reuse: m.reuse,
                ..CommonFlags::default()
            }),
            context: ExecContext::ThinClient,
            compat: CompatMode::DontUse,
            catalog: platform_catalog::catalog(),
            app: &self.names,
            extension: None,
        };
        bsl_compiler::compile(&SourceText::from_module_str(&m.full, text), &o).map_err(|e| {
            let t = format!(
                "the client common module {} does not compile: {} (line {})",
                m.code,
                e.render(bsl_compiler::Lang::Ru),
                e.line
            );
            stop(ex, &t, false)
        })
    }
}

fn params_of(ex: &mut Execution, args: &[Arg], what: &str) -> Result<Vec<Value>, Exception> {
    let mut out = Vec::with_capacity(args.len());
    for (i, a) in args.iter().enumerate() {
        if matches!(a, Arg::Omitted) {
            out.push(Value::Omitted);
            continue;
        }
        let v = arg_value(ex, a)?;
        match from_vm(ex, &v) {
            Ok(v) => out.push(v),
            Err(e) => {
                let t = format!("{what}: the parameter {}: {e}", i + 1);
                return Err(stop(ex, &t, false));
            }
        }
    }
    Ok(out)
}

fn write_back(
    ex: &mut Execution,
    place: &bsl_vm::Place,
    v: VmValue,
    sent: Option<&VmValue>,
) -> Result<(), Exception> {
    let same = |a: &VmValue, b: &VmValue| a.type_id() == b.type_id() && bsl_vm::ops::equal(a, b);
    let stopped =
        |ex: &mut Execution| super::host_data(ex).is_some_and(|d| d.bridge.borrow().stop.is_some());
    let before = stopped(ex);
    let now = match place.get(ex) {
        Ok(now) => now,
        Err(e) if !before && sent.is_some_and(|s| same(s, &v)) => {
            drop(e);
            if let Some(d) = super::host_data(ex) {
                d.bridge.borrow_mut().stop = None;
            }
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let list = matches!(&v, VmValue::Object(o) if super::value_list::list_of(o.as_ref()).is_some());
    if !list && same(&now, &v) {
        return Ok(());
    }
    place.set(ex, v)
}

pub(super) fn answered(
    ex: &mut Execution,
    bridge: &Shared,
    k: usize,
    c: &Cell,
    ty: TypeId,
) -> VmValue {
    let raw = match c {
        Cell::Value(v) => return to_vm(ex, v, ty),
        Cell::Raw(raw) => raw,
    };
    let read = bridge.borrow().run_at(k).and_then(|r| r.raw_value(raw));
    match read {
        Some(
            r @ (onec_client::RawValue::Structure { .. }
            | onec_client::RawValue::Array { .. }
            | onec_client::RawValue::Map { .. }),
        ) => raw_to_vm(ex, &r, ty),
        _ => super::values::server_value(ty, None, "значение"),
    }
}

impl AppHost for ClientHost {
    fn names(&self) -> &dyn AppNames {
        &self.names
    }

    fn check(&self, ex: &Execution, op: GuardedOp) -> Result<(), HostError> {
        match op {
            GuardedOp::File => Err(super::ui::files_refused(ex)),
            _ => Ok(()),
        }
    }

    fn application_variable(
        &self,
        ex: &mut Execution,
        var: &bsl_compiler::ApplicationVariable,
    ) -> Result<Option<bsl_vm::Place>, Exception> {
        Ok(host_data(ex)
            .and_then(|d| d.app.as_ref())
            .and_then(|i| i.export_var(&var.name)))
    }

    fn global_value(&self, ex: &mut Execution, g: &AppGlobal) -> Result<VmValue, Exception> {
        let AppGlobal::CommonModule { name } = g;
        if name == super::dialogs::ERROR_PROCESSING[0] {
            return super::dialogs::error_processing(ex);
        }
        let Some(m) = self
            .servers
            .iter()
            .find(|m| fold_name(&m.full) == fold_name(name))
        else {
            return Err(ex.error(HostError::text(
                &format!("Нет значения {name}"),
                &format!("No value {name}"),
            )));
        };
        let Some(bridge) = Self::bridge(ex) else {
            return Err(stop(ex, "the client code runs without its session", false));
        };
        let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.module);
        Ok(VmValue::Object(Rc::new(ServerModuleValue {
            bridge: Rc::downgrade(&bridge),
            module: m.clone(),
            ty,
        })))
    }

    fn module(&self, ex: &mut Execution, m: ModuleRef) -> Result<ModuleInstanceRef, Exception> {
        let cached = host_data(ex).and_then(|d| {
            d.instances
                .iter()
                .find(|(i, _)| *i == m.0)
                .map(|(_, inst)| inst.clone())
        });
        if let Some(i) = cached {
            return Ok(i);
        }
        let Some(module) = self.clients.get(m.0 as usize).cloned() else {
            return Err(ex.error(HostError::text("Модуль не найден", "Module not found")));
        };
        let persisted = host_data(ex).and_then(|d| {
            d.common_instances
                .iter()
                .find(|(c, _)| fold_name(c) == fold_name(&module.code))
                .map(|(_, inst)| inst.clone())
        });
        let inst = if let Some(inst) = persisted {
            inst
        } else {
            let compiled = self.compile_client(ex, &module)?;
            let inst = ex.instantiate(&compiled, ModuleContext::None)?;
            if let Some(d) = host_data(ex) {
                d.common_instances.push((module.code.clone(), inst.clone()));
            }
            inst
        };
        if let Some(d) = host_data(ex) {
            d.instances.push((m.0, inst.clone()));
        }
        Ok(inst)
    }

    fn module_ref(&self, name: &str) -> Option<ModuleRef> {
        self.clients
            .iter()
            .position(|m| fold_name(&m.full) == fold_name(name))
            .and_then(|i| u32::try_from(i).ok())
            .map(ModuleRef)
    }

    fn call_other_part(
        &self,
        ex: &mut Execution,
        inst: Option<&ModuleInstanceRef>,
        name: &str,
        args: &mut [Arg],
    ) -> Result<VmValue, Exception> {
        let params = params_of(ex, args, name)?;
        flush_messages(ex);
        let Some(bridge) = Self::bridge(ex) else {
            return Err(stop(ex, "the client code runs without its session", false));
        };
        let form_k = inst.and_then(|i| {
            host_data(ex)?
                .forms
                .iter()
                .find(|(_, f)| Arc::ptr_eq(f.module(), i.module()))
                .map(|(k, _)| *k)
        });
        let command_id = bridge.borrow().command_id.clone();
        if form_k.is_none()
            && let Some(id) = command_id
        {
            return command_method(ex, &bridge, &id, name, args, &params);
        }
        let k = form_k.unwrap_or(0);
        let method = bridge
            .borrow()
            .run_at(k)
            .and_then(|r| r.method(name).cloned());
        let Some(method) = method else {
            let t = format!("{name} is not a server method of the form");
            return Err(stop(ex, &t, false));
        };
        let lists = match method.place {
            MethodPlace::Server => super::listvalue::param_changes(ex, &bridge, k)?,
            MethodPlace::ServerWithoutContext => Vec::new(),
        };
        if method.place == MethodPlace::Server {
            super::form::collection_changes(ex);
            super::form::period_changes(ex);
            super::items::sync_table_periods(ex, &bridge);
            super::listvalue::sync_list_filters(ex, &bridge);
        }
        let planners = match method.place {
            MethodPlace::Server => super::planner::changes(ex, &bridge, k)?,
            MethodPlace::ServerWithoutContext => Vec::new(),
        };
        if method.place == MethodPlace::Server {
            super::collections::keep_rows(&bridge);
        }
        let called = {
            let mut b = bridge.borrow_mut();
            let b = &mut *b;
            let command = Some(b.command.clone());
            let mut event = None;
            let r = match b.form_parts(k) {
                Some((session, run, pending)) => {
                    let mut change = super::pending_change(pending, method.place);
                    change.set.extend(planners);
                    change.set.extend(lists);
                    let lock = run.view().modified
                        && run.main_reference().is_some_and(|r| !r.is_empty())
                        && !super::form_locked(run);
                    let sent = match method.place {
                        MethodPlace::Server => super::checks_unsent(pending),
                        MethodPlace::ServerWithoutContext => Ok(()),
                    };
                    let locked =
                        sent.and_then(|()| if lock { session.form_lock(run) } else { Ok(()) });
                    let r = locked.and_then(|()| {
                        session.form_method_call(run, &change, &method, &params, command, true)
                    });
                    if r.is_ok() && method.place == MethodPlace::Server {
                        pending.clear();
                    }
                    r.map(|at| {
                        event = Some(at);
                        run.view()
                            .calls
                            .get(at)
                            .map(|c| (c.outcome.clone(), c.returned.clone()))
                            .unwrap_or((
                                CallOutcome::Unknown("the call was not kept".to_string()),
                                Vec::new(),
                            ))
                    })
                }
                None => Err(SessionError::Protocol("the form is gone".into())),
            };
            if let Some(at) = event {
                b.events.push(match k {
                    0 => ClientEvent::Call(at),
                    k => ClientEvent::FormCall { form: k, call: at },
                });
            }
            r
        };
        let ty = Self::server_type(ex);
        match called {
            Err(e) => {
                let t = match e {
                    SessionError::Form(onec_client::FormError::Refused(m)) => m,
                    e => e.to_string(),
                };
                Err(stop(
                    ex,
                    &format!("{name}: refused before the call: {t}"),
                    false,
                ))
            }
            Ok((CallOutcome::Done { ret, .. }, returned)) => {
                for (i, (a, v)) in args.iter().zip(&returned).enumerate() {
                    if let (Arg::Place(p), Some(v)) = (a, v) {
                        let v = answered(ex, &bridge, k, v, ty);
                        let sent = params.get(i).map(|s| to_vm(ex, s, ty));
                        write_back(ex, p, v, sent.as_ref())?;
                    }
                }
                Ok(match ret {
                    Some(c) => answered(ex, &bridge, k, &c, ty),
                    None => VmValue::Undefined,
                })
            }
            Ok((CallOutcome::Failed { text, causes, .. }, _)) => {
                let other = with_causes(HostError::text(&text, &text), &causes);
                Err(server_exception(ex, &bridge, other))
            }
            Ok((CallOutcome::Unknown(t), _)) => Err(stop(ex, &t, true)),
        }
    }
}

fn with_causes(e: HostError, causes: &[String]) -> HostError {
    let Some((first, rest)) = causes.split_first() else {
        return e;
    };
    let cause = with_causes(HostError::text(first, first), rest);
    e.caused_by(bsl_vm::Cause::Host(Box::new(cause)))
}

pub(super) fn server_exception(ex: &mut Execution, bridge: &Shared, other: HostError) -> Exception {
    let error = bridge.borrow().session.last_error().cloned();
    let raised = ex.error(other);
    let (Some(error), Exception::Catchable(here)) = (error, &raised) else {
        return raised;
    };
    Exception::Catchable(Rc::new(error_info(&error, &here.stack)))
}

pub(super) fn error_info_of_server(ex: &Execution, exception: &str) -> Option<VmValue> {
    let kept = &host_data_ref(ex)?.server_errors;
    if let Some((info, _)) = kept.borrow().iter().find(|(_, t)| t == exception) {
        return Some(bsl_vm::error_info_value(info.clone()));
    }
    let error = onec_client::xml::error_info_error(exception)?;
    let info = Rc::new(error_info(&error, &[]));
    let mut kept = kept.borrow_mut();
    if kept.len() >= super::SERVER_ERRORS_KEPT {
        kept.pop_front();
    }
    kept.push_back((info.clone(), exception.to_string()));
    Some(bsl_vm::error_info_value(info))
}

pub(super) fn server_text_of(ex: &Execution, v: &VmValue) -> Option<String> {
    let info = bsl_vm::error_info_of(v)?;
    let kept = host_data_ref(ex)?.server_errors.borrow();
    kept.iter()
        .find(|(i, _)| Rc::ptr_eq(i, &info))
        .map(|(_, t)| t.clone())
}

fn host_data_ref(ex: &Execution) -> Option<&super::HostData> {
    ex.host_data_ref()?.downcast_ref()
}

const MAX_CAUSES: usize = 400;

fn error_info(
    error: &onec_client::ServerError,
    client: &[bsl_vm::StackEntry],
) -> bsl_vm::ErrorInfo {
    let mut chain = Vec::new();
    let mut at = Some(error);
    while let Some(e) = at.filter(|_| chain.len() < MAX_CAUSES) {
        chain.push(e);
        at = e.cause.as_deref();
    }
    let mut cause: Option<Rc<bsl_vm::ErrorInfo>> = None;
    for e in chain.iter().skip(1).rev() {
        let mut info = one_info(e);
        info.cause = cause.take();
        cause = Some(Rc::new(info));
    }
    let mut info = one_info(error);
    info.cause = cause;
    info.stack.extend_from_slice(client);
    info
}

fn one_info(e: &onec_client::ServerError) -> bsl_vm::ErrorInfo {
    let categories = bsl_vm::Category::all()
        .iter()
        .filter(|c| {
            onec_client::error_category(c.name_en()).is_some_and(|n| e.categories.contains(&n))
        })
        .fold(
            bsl_vm::CategorySet::of(&[bsl_vm::Category::AllErrors]),
            |set, c| set.with(*c),
        );
    let text = |s: &str| bsl_prim::Str::from(s);
    let mut info = bsl_vm::ErrorInfo::new(text(&e.description), categories);
    info.module_name = text(&e.module);
    info.line = e.line;
    info.source_line = text(&e.source);
    info.code = text(&e.code);
    if !e.additional.is_empty() {
        info.additional = VmValue::from(e.additional.as_str());
    }
    info.stack = e
        .stack
        .iter()
        .map(|(module, line, source)| bsl_vm::StackEntry {
            module_name: text(module),
            line: *line,
            source_line: text(source),
        })
        .collect();
    info
}

fn reused(
    ex: &mut Execution,
    module: &str,
    method: &str,
    params: &[Value],
) -> Option<Option<Value>> {
    let d = host_data(ex)?;
    d.server_reuse
        .iter()
        .find(|(m, f, p, _)| {
            fold_name(m) == fold_name(module) && fold_name(f) == fold_name(method) && p == params
        })
        .map(|(_, _, _, r)| r.clone())
}

pub(super) fn is_server_module(obj: &dyn HostObject) -> bool {
    obj.as_any().is::<ServerModuleValue>()
}

struct ServerModuleValue {
    bridge: super::WeakShared,
    module: CommonModule,
    ty: TypeId,
}

impl ServerModuleValue {
    fn members(&self) -> Result<Vec<onec_client::Member>, String> {
        let bridge = self.shared()?;
        let key = fold_name(&self.module.code).to_string();
        if let Some((_, m)) = bridge.borrow().members.iter().find(|(k, _)| *k == key) {
            return Ok(m.clone());
        }
        let got = bridge
            .borrow_mut()
            .session
            .server_module_members(&self.module.id)
            .map_err(|e| e.to_string())?;
        bridge.borrow_mut().members.push((key, got.clone()));
        Ok(got)
    }

    fn shared(&self) -> Result<Shared, String> {
        self.bridge
            .upgrade()
            .ok_or_else(|| "the client session is closed".to_string())
    }
}

impl HostObject for ServerModuleValue {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let members = match self.members() {
            Ok(m) => m,
            Err(e) => {
                let t = format!(
                    "the methods of the server module {} were not read: {e}",
                    self.module.code
                );
                return Err(stop(ex, &t, false));
            }
        };
        Ok(members
            .iter()
            .position(|m| fold_name(&m.name) == fold_name(name))
            .and_then(|i| u32::try_from(i).ok())
            .map(MemberId))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let members = self.members().ok()?;
        let x = members.get(m.0 as usize)?;
        let clamp = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        Some(MemberKind::Method {
            is_function: x.kind == Kind::Func,
            min_args: clamp((x.params as usize).saturating_sub(x.defaults.len())),
            max_args: Some(clamp(x.params as usize)),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let Some((name, declared)) = self
            .members()
            .ok()
            .and_then(|x| x.get(m.0 as usize).map(|x| (x.name.clone(), x.params)))
        else {
            return Err(HostError::text("Метод не найден", "No method").into());
        };
        let what = format!("{}.{name}", self.module.code);
        let mut params = params_of(ex, args, &what)?;
        let declared = usize::try_from(declared).unwrap_or(0);
        if params.len() < declared {
            params.resize(declared, Value::Omitted);
        }
        flush_messages(ex);
        let ty = ClientHost::server_type(ex);
        let session_reuse = self.module.reuse == bsl_compiler::Reuse::DuringSession;
        if session_reuse && let Some(ret) = reused(ex, &self.module.code, &name, &params) {
            return Ok(ret
                .as_ref()
                .map_or(VmValue::Undefined, |v| to_vm(ex, v, ty)));
        }
        let bridge = self.shared().map_err(|e| HostError::text(&e, &e))?;
        let r = bridge
            .borrow_mut()
            .session
            .server_module_call_with_messages(&self.module.id, &name, &params);
        let event = |ret: Option<Value>, failed: Option<String>| ClientEvent::Module {
            module: self.module.code.clone(),
            method: name.clone(),
            ret,
            failed,
        };
        match r {
            Ok((values, messages)) => {
                {
                    let mut b = bridge.borrow_mut();
                    b.events.push(event(values.ret.clone(), None));
                    b.events
                        .extend(messages.into_iter().map(|m| ClientEvent::Output {
                            kind: "Сообщить".to_string(),
                            text: m.text,
                        }));
                }
                if session_reuse
                    && values.raw_ret.is_none()
                    && let Some(d) = host_data(ex)
                {
                    d.server_reuse.push((
                        self.module.code.clone(),
                        name.clone(),
                        params.clone(),
                        values.ret.clone(),
                    ));
                }
                for (i, (a, v)) in args.iter().zip(&values.params).enumerate() {
                    if values.not_returned.contains(&i) {
                        continue;
                    }
                    if let Arg::Place(p) = a {
                        let v = to_vm(ex, v, ty);
                        let sent = params.get(i).map(|s| to_vm(ex, s, ty));
                        write_back(ex, p, v, sent.as_ref())?;
                    }
                }
                if let Some(raw) = &values.raw_ret {
                    return Ok(raw_to_vm(ex, raw, ty));
                }
                Ok(values
                    .ret
                    .as_ref()
                    .map_or(VmValue::Undefined, |v| to_vm(ex, v, ty)))
            }
            Err(SessionError::Sent { error, .. }) => {
                Err(CallError::Exc(stop(ex, &format!("{what}: {error}"), true)))
            }
            Err(SessionError::Step { message, .. }) => {
                bridge
                    .borrow_mut()
                    .events
                    .push(event(None, Some(message.clone())));
                let other = HostError::text(&message, &message);
                Err(CallError::Exc(server_exception(ex, &bridge, other)))
            }
            Err(e) => {
                let t = format!("{what}: refused before the call: {e}");
                Err(CallError::Exc(stop(ex, &t, false)))
            }
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("ОбщийМодуль")))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<ServerModuleValue>()?;
        Some(fold_name(&self.module.code) == fold_name(&other.module.code))
    }
}
