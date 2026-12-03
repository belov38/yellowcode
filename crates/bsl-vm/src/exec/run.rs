use super::call::{self, is_omitted};
use super::frame::{Frame, MethodRef, code_of};
use super::{ExecState, fatal, handler, internal, iter, member};
use crate::error::info::CallKind;
use crate::error::{Exception, FatalKind, HostError};
use crate::host::{ExecFlags, ModuleInstanceRef};
use crate::object::CallError;
use crate::ops::{self, BinOp, CmpOp};
use crate::runtime::Execution;
use crate::value::Value;
use bsl_compiler::AppGlobal;
use bsl_compiler::ir::{Const, GlobalRef};
use bsl_compiler::{CompiledModule, Op};
use bsl_prim::Str;
use platform_catalog::messages::Lang;
use std::sync::Arc;
use std::sync::atomic::Ordering;

const BUDGET_TEXT: &str = "<instruction budget exhausted>";

const CANCEL_POLL_UNITS: u64 = 1024;

impl Execution {
    pub fn remaining_budget(&self) -> Option<u64> {
        self.opts
            .budget
            .map(|budget| budget.saturating_sub(self.exec.steps))
    }

    pub fn cancellation_error(&self) -> Exception {
        fatal(
            FatalKind::Cancelled,
            match self.lang() {
                Lang::Ru => "Выполнение прервано",
                Lang::En => "Execution interrupted",
            }
            .into(),
        )
    }

    pub fn charge(&mut self, units: u64) -> Result<(), Exception> {
        self.check_charge(units)?;
        self.exec.steps = self.exec.steps.saturating_add(units);
        Ok(())
    }

    pub(crate) fn check_charge(&self, units: u64) -> Result<(), Exception> {
        let total = self.exec.steps.saturating_add(units);
        if let Some(flag) = &self.opts.cancel
            && (self.exec.steps == 0
                || self.exec.steps / CANCEL_POLL_UNITS != total / CANCEL_POLL_UNITS)
            && flag.load(Ordering::Relaxed)
        {
            return Err(self.cancellation_error());
        }
        if self.opts.budget.is_some_and(|b| total > b) {
            return Err(fatal(FatalKind::Budget, BUDGET_TEXT.into()));
        }
        Ok(())
    }
}

pub(super) fn const_value(c: &Const) -> Value {
    match c {
        Const::Number(n) => Value::Number(n.clone()),
        Const::String(s) => Value::String(Str::from_units(s)),
        Const::Date(d) => Value::Date(*d),
        Const::Bool(b) => Value::Bool(*b),
        Const::Undefined => Value::Undefined,
        Const::Null => Value::Null,
    }
}

pub(crate) fn pop(st: &mut ExecState, sp_base: usize) -> Result<Value, Exception> {
    if st.stack.len() > sp_base
        && let Some(v) = st.stack.pop()
    {
        return Ok(v);
    }
    Err(internal("operand stack underflow"))
}

pub(super) fn drop_slots(ex: &mut Execution, base: usize) {
    crate::teardown(|| {
        let len = ex.exec.stack.len();
        for i in base..len {
            if ex
                .exec
                .stack
                .get(i)
                .is_some_and(|v| call::arg_ref(v).is_some())
                && let Some(slot) = ex.exec.stack.get_mut(i)
            {
                let r = std::mem::replace(slot, Value::Undefined);
                crate::with_drop_form(crate::DropForm::Unobserved, || drop(r));
            }
        }
        ex.exec.stack.truncate(base);
    });
}

fn store_assigned(ex: &mut Execution, abs: usize, v: Value) -> Result<(), Exception> {
    let by_ref = ex
        .exec
        .stack
        .get(abs)
        .is_some_and(|slot| call::arg_ref(slot).is_some());
    if by_ref {
        return crate::with_drop_form(crate::DropForm::Unobserved, || call::store_slot(ex, abs, v));
    }
    let slot = ex
        .exec
        .stack
        .get_mut(abs)
        .ok_or_else(|| internal("slot out of range"))?;
    let old = std::mem::replace(slot, v);
    crate::drop_assigned(old);
    Ok(())
}

fn store_global(
    ex: &mut Execution,
    module: &CompiledModule,
    sp_base: usize,
    i: u32,
) -> Result<(), Exception> {
    let v = pop(&mut ex.exec, sp_base)?;
    let g = module
        .globals
        .get(i as usize)
        .ok_or_else(|| internal("global out of range"))?;
    if let GlobalRef::ApplicationVariable(var) = g {
        return application_variable_place(ex, var)?.set(ex, v);
    }
    drop(v);
    let catalog = ex.runtime().registry().catalog;
    let name: String = match g {
        GlobalRef::PlatformProperty(p) => catalog
            .global_properties()
            .get(usize::from(*p))
            .map(|p| p.name_ru.to_string()),
        GlobalRef::SystemEnum(t) => catalog
            .types()
            .get(usize::from(t.0))
            .map(|t| t.name_ru.to_string()),
        GlobalRef::App(AppGlobal::CommonModule { name }) => Some(name.clone()),
        GlobalRef::ApplicationVariable(_) => return Err(application_variable_later()),
    }
    .ok_or_else(|| internal("global out of range"))?;
    Err(ex.vm_error("bsl:IDS_RTE_PROP_NONWRITABLE", Some(&name)))
}

fn application_variable_place(
    ex: &mut Execution,
    var: &bsl_compiler::ApplicationVariable,
) -> Result<crate::place::Place, Exception> {
    let app = ex.runtime().app().clone();
    app.application_variable(ex, var)?
        .ok_or_else(application_variable_later)
}

fn application_variable_later() -> Exception {
    fatal(
        FatalKind::Later {
            what: "application variable state",
            stage: "client application runtime",
        },
        "Application variable state requires the client application runtime".into(),
    )
}

fn handler_op(ex: &mut Execution, name: &str) -> Exception {
    let found = ex.runtime().registry().catalog.find_global_method(name);
    let builtin = found.is_some_and(|m| m.builtin);
    let shown = found
        .map(|m| match ex.script_variant() {
            platform_catalog::messages::Lang::Ru => m.info.name_ru.clone(),
            platform_catalog::messages::Lang::En => m.info.name_en.clone(),
        })
        .unwrap_or_else(|| name.to_owned());
    let r = Err(CallError::Host(HostError::not_implemented(
        "Глобальный контекст",
        name,
    )));
    match ex.finish(r, CallKind::Global { builtin }, &shown) {
        Err(e) => e,
        Ok(_) => internal("handler op"),
    }
}

pub(crate) fn push_frame(
    ex: &mut Execution,
    module: Arc<CompiledModule>,
    inst: Option<ModuleInstanceRef>,
    method: MethodRef,
    argc: usize,
    flags: ExecFlags,
) -> Result<(), Exception> {
    let flags = ExecFlags {
        privileged: flags.privileged
            || matches!(module.kind, bsl_compiler::ModuleKind::Common(f) if f.privileged),
        ..flags
    };
    let weight = ex.opts.weights.call;
    push_frame_weighted(ex, module, inst, method, argc, flags, weight)
}

fn push_frame_weighted(
    ex: &mut Execution,
    module: Arc<CompiledModule>,
    inst: Option<ModuleInstanceRef>,
    method: MethodRef,
    argc: usize,
    flags: ExecFlags,
    weight: u32,
) -> Result<(), Exception> {
    let entry = std::mem::take(&mut ex.exec.entry_weight);
    let own = ex.exec.frame_weight.take().unwrap_or(u64::from(weight));
    let used = ex.exec.frames.last().map_or(0, |f| f.used) + entry + own;
    if used > ex.opts.stack_limit || ex.exec.frames.len() >= ex.opts.max_depth as usize {
        return Err(ex.stack_overflow());
    }
    let code = code_of(&module, method).ok_or_else(|| internal("no such method"))?;
    if code.code.is_empty() {
        return Err(internal("method has no code"));
    }
    let nslots = code.slot_names.len();
    let nparams = code.params.len();
    let is_async = code.is_async;
    if argc > nparams || nparams > nslots {
        return Err(internal("wrong argument count"));
    }
    let base = ex
        .exec
        .stack
        .len()
        .checked_sub(argc)
        .ok_or_else(|| internal("operand stack underflow"))?;
    let sp_base = base + nslots;
    ex.exec.stack.resize(sp_base, Value::Undefined);
    for (i, p) in code.params.iter().enumerate() {
        let slot = &mut ex.exec.stack[base + i];
        if i >= argc || is_omitted(slot) {
            *slot = p
                .default
                .and_then(|d| module.consts.get(d as usize))
                .map_or(Value::Undefined, const_value);
        } else if (p.by_val || is_async)
            && let Some(r) = call::arg_ref(slot)
        {
            *slot = r.init.clone();
        }
    }
    let promise = is_async.then(|| crate::promise::for_frame(ex));
    ex.exec.frames.push(Frame {
        reuse: None,
        method,
        home: module.clone(),
        module,
        inst,
        base,
        sp_base,
        pc: 0,
        handler_exc: None,
        handlers: Vec::new(),
        flags,
        safe_depth: 0,
        privileged_depth: 0,
        separation_safe: Vec::new(),
        outer: None,
        used,
        promise,
    });
    Ok(())
}

pub(crate) fn refers_to_slot(v: &Value) -> bool {
    call::arg_ref(v).is_some_and(|r| r.place.is_local())
}

pub(crate) fn push_fragment(
    ex: &mut Execution,
    module: Arc<CompiledModule>,
    inst: Option<ModuleInstanceRef>,
    home: Arc<CompiledModule>,
    flags: ExecFlags,
    caller: Option<usize>,
    expression: bool,
) -> Result<(), Exception> {
    let w = &ex.opts.weights;
    let weight = if expression { w.eval } else { w.execute };
    push_frame_weighted(ex, module, inst, MethodRef::Fragment, 0, flags, weight)?;
    if let Some(f) = ex.exec.frames.last_mut() {
        f.outer = caller;
        f.home = home;
    }
    Ok(())
}

pub(crate) fn run_until_return(ex: &mut Execution, floor: usize) -> Result<Value, Exception> {
    run_frames(ex, floor, false).map(|(v, _)| v)
}

pub(crate) fn run_frames(
    ex: &mut Execution,
    floor: usize,
    snapshot: bool,
) -> Result<(Value, Vec<Value>), Exception> {
    let r = if ex.exec.nesting >= ex.opts.max_native_depth {
        Err(ex.stack_overflow())
    } else {
        ex.exec.nesting += 1;
        let r = crate::running(|| run_loop(ex, floor, snapshot));
        ex.exec.nesting -= 1;
        r
    };
    if r.is_err() {
        if let Some(f) = ex.exec.frames.get(floor) {
            let base = f.base;
            drop_slots(ex, base);
        }
        ex.exec.frames.truncate(floor);
    }
    r
}

fn run_loop(
    ex: &mut Execution,
    floor: usize,
    snapshot: bool,
) -> Result<(Value, Vec<Value>), Exception> {
    loop {
        let result = run_ops(ex, floor, snapshot);
        if result.is_err() {
            crate::reuse::reconcile(ex)?;
        }
        match result {
            Err(Exception::Catchable(info)) => match handler::catch_from(ex, floor, &info) {
                handler::Caught::Handler => {}
                handler::Caught::Returned(v) => return Ok((v, Vec::new())),
                handler::Caught::No => return Err(Exception::Catchable(info)),
            },
            r => return r,
        }
    }
}

pub(crate) fn runs_host_code(op: Op) -> bool {
    match op {
        Op::Const(_)
        | Op::Undef
        | Op::Null
        | Op::True
        | Op::False
        | Op::Pop
        | Op::Dup
        | Op::LoadLocal(_)
        | Op::StoreLocal(_)
        | Op::LoadModVar(_)
        | Op::StoreModVar(_)
        | Op::CallLocal { .. }
        | Op::Neg
        | Op::Pos
        | Op::Not
        | Op::ForBound
        | Op::Add
        | Op::Sub
        | Op::Mul
        | Op::Div
        | Op::Mod
        | Op::Eq
        | Op::Ne
        | Op::Lt
        | Op::Le
        | Op::Gt
        | Op::Ge
        | Op::ToBool
        | Op::Jump(_)
        | Op::JumpIfFalse(_)
        | Op::JumpIfTrue(_) => false,
        Op::LoadOuter(_)
        | Op::StoreOuter(_)
        | Op::LoadGlobal(_)
        | Op::StoreGlobal(_)
        | Op::LoadContext(_)
        | Op::StoreContext(_)
        | Op::GetMember(_)
        | Op::SetMember(_)
        | Op::CheckMember(_)
        | Op::GetIndex
        | Op::SetIndex
        | Op::CheckIndex
        | Op::RefLocal(_)
        | Op::RefModVar(_)
        | Op::RefOuter(_)
        | Op::RefMember(_)
        | Op::RefIndex
        | Op::Omitted
        | Op::CallApp { .. }
        | Op::CallPlatform { .. }
        | Op::CallContext { .. }
        | Op::CallMember { .. }
        | Op::New { .. }
        | Op::NewNoArgs { .. }
        | Op::NewDynamic { .. }
        | Op::Return
        | Op::ReturnValue
        | Op::IterStart(_)
        | Op::IterNext { .. }
        | Op::Raise
        | Op::RaiseExt(_)
        | Op::Reraise
        | Op::EnterHandler
        | Op::LeaveHandler(_)
        | Op::Execute
        | Op::Evaluate
        | Op::Await
        | Op::AddHandler
        | Op::RemoveHandler => true,
    }
}

fn run_ops(
    ex: &mut Execution,
    floor: usize,
    snapshot: bool,
) -> Result<(Value, Vec<Value>), Exception> {
    let mut after_host_code = true;
    'frame: loop {
        if ex.exec.frames.len() <= floor {
            return Err(internal("no frame to run"));
        }
        let fi = ex.exec.frames.len() - 1;
        let (module, inst, method, base, sp_base, mut pc) = {
            let f = &ex.exec.frames[fi];
            (
                f.module.clone(),
                f.inst.clone(),
                f.method,
                f.base,
                f.sp_base,
                f.pc,
            )
        };
        let code = code_of(&module, method).ok_or_else(|| internal("no such method"))?;
        let coverage = ex.opts.coverage.clone().filter(|_| !module.name.is_empty());
        loop {
            if let Some(sink) = &coverage
                && let Ok(i) = code.lines.binary_search_by_key(&pc, |&(p, _)| p)
            {
                sink.hit(&module.name, module.context, code.lines[i].1);
            }
            crate::reuse::census_before_instruction(ex, after_host_code)?;
            let Some(&op) = code.code.get(pc as usize) else {
                return Err(internal("jump or flow out of the code"));
            };
            after_host_code = runs_host_code(op);
            ex.charge(1)?;
            ex.exec.frames[fi].pc = pc;
            pc += 1;
            macro_rules! pop {
                () => {
                    pop(&mut ex.exec, sp_base)?
                };
            }
            macro_rules! push {
                ($v:expr) => {{
                    let v = $v;
                    ex.exec.stack.push(v);
                }};
            }
            macro_rules! slot {
                ($i:expr) => {{
                    let abs = base + $i as usize;
                    if abs >= sp_base {
                        return Err(internal("slot out of range"));
                    }
                    abs
                }};
            }
            macro_rules! binary {
                ($op:expr) => {{
                    let b = pop!();
                    let a = pop!();
                    let r = ops::binary(ex, $op, &a, &b)?;
                    push!(r);
                }};
            }
            macro_rules! compare {
                ($op:expr) => {{
                    let b = pop!();
                    let a = pop!();
                    let r = ops::compare(ex, $op, &a, &b)?;
                    push!(Value::Bool(r));
                }};
            }
            match op {
                Op::Const(i) => {
                    let c = module
                        .consts
                        .get(i as usize)
                        .ok_or_else(|| internal("constant out of range"))?;
                    push!(const_value(c));
                }
                Op::Undef => push!(Value::Undefined),
                Op::Null => push!(Value::Null),
                Op::True => push!(Value::Bool(true)),
                Op::False => push!(Value::Bool(false)),
                Op::Omitted => push!(call::omitted()),
                Op::Pop => {
                    pop!();
                }
                Op::Dup => {
                    let v = match ex.exec.stack.last() {
                        Some(v) if ex.exec.stack.len() > sp_base => v.clone(),
                        _ => return Err(internal("operand stack underflow")),
                    };
                    push!(v);
                }
                Op::LoadLocal(i) => {
                    let abs = slot!(i);
                    let v = call::load_slot(ex, abs)?;
                    push!(v);
                }
                Op::RefLocal(i) => {
                    let abs = slot!(i);
                    let v = call::ref_slot(ex, abs)?;
                    push!(v);
                }
                Op::StoreLocal(i) => {
                    let v = pop!();
                    let abs = slot!(i);
                    store_assigned(ex, abs, v)?;
                }
                Op::RefModVar(i) => member::ref_mod_var(ex, inst.as_ref(), i)?,
                Op::LoadModVar(i) => {
                    let inst = inst
                        .as_ref()
                        .ok_or_else(|| internal("no module instance"))?;
                    let v = inst
                        .0
                        .vars
                        .borrow()
                        .get(i as usize)
                        .cloned()
                        .ok_or_else(|| internal("module variable out of range"))?;
                    push!(v);
                }
                Op::StoreModVar(i) => {
                    let v = pop!();
                    let inst = inst
                        .as_ref()
                        .ok_or_else(|| internal("no module instance"))?;
                    let old = {
                        let mut vars = inst.0.vars.borrow_mut();
                        let slot = vars
                            .get_mut(i as usize)
                            .ok_or_else(|| internal("module variable out of range"))?;
                        std::mem::replace(slot, v)
                    };
                    crate::drop_assigned(old);
                }
                Op::LoadGlobal(i) => {
                    let g = module
                        .globals
                        .get(i as usize)
                        .ok_or_else(|| internal("global out of range"))?;
                    let v = match g {
                        GlobalRef::PlatformProperty(p) => {
                            let name = ex
                                .runtime()
                                .registry()
                                .catalog
                                .global_properties()
                                .get(usize::from(*p))
                                .map(|p| p.name_ru.clone())
                                .ok_or_else(|| internal("global property out of range"))?;
                            ex.global_property(&name)?
                        }
                        GlobalRef::SystemEnum(t) => ex.system_enum(*t)?,
                        GlobalRef::App(g) => ex.app_global(g)?,
                        GlobalRef::ApplicationVariable(var) => {
                            application_variable_place(ex, var)?.get(ex)?
                        }
                    };
                    push!(v);
                }
                Op::Neg => {
                    let a = pop!();
                    let r = ops::neg(ex, &a)?;
                    push!(r);
                }
                Op::Pos => {
                    let a = pop!();
                    let n = ops::to_number(ex, &a)?;
                    push!(Value::Number(n));
                }
                Op::Not => {
                    let a = pop!();
                    let b = ops::to_bool(ex, &a)?;
                    push!(Value::Bool(!b));
                }
                Op::ForBound => {
                    let v = pop!();
                    if matches!(v, Value::String(_)) {
                        return Err(ex.error(HostError::key("IDS_RTE_CMPTYPES")));
                    }
                    push!(v);
                }
                Op::ToBool => {
                    let a = pop!();
                    let b = ops::to_bool(ex, &a)?;
                    push!(Value::Bool(b));
                }
                Op::Add => binary!(BinOp::Add),
                Op::Sub => binary!(BinOp::Sub),
                Op::Mul => binary!(BinOp::Mul),
                Op::Div => binary!(BinOp::Div),
                Op::Mod => binary!(BinOp::Mod),
                Op::Eq | Op::Ne => {
                    let b = pop!();
                    let a = pop!();
                    ops::charge_equal(ex, &a, &b)?;
                    let eq = ops::equal(&a, &b);
                    push!(Value::Bool(eq == matches!(op, Op::Eq)));
                }
                Op::Lt => compare!(CmpOp::Lt),
                Op::Le => compare!(CmpOp::Le),
                Op::Gt => compare!(CmpOp::Gt),
                Op::Ge => compare!(CmpOp::Ge),
                Op::Jump(t) => pc = t,
                Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => {
                    let v = pop!();
                    if ops::to_bool(ex, &v)? == matches!(op, Op::JumpIfTrue(_)) {
                        pc = t;
                    }
                }
                Op::CallLocal { method, argc, .. } => {
                    let argc = argc as usize;
                    if ex.exec.stack.len() < sp_base + argc {
                        return Err(internal("operand stack underflow"));
                    }
                    let target = ex.exec.frames[fi].home.clone();
                    if let Some(callee) = target
                        .methods
                        .get(method as usize)
                        .filter(|c| c.callable_only)
                    {
                        let name = callee.name.name.to_string();
                        let mut args = call::pop_args(ex, sp_base, argc)?;
                        let app = ex.runtime().app().clone();
                        let v = app.call_other_part(ex, inst.as_ref(), &name, &mut args)?;
                        push!(v);
                        continue;
                    }
                    if let Some(i) = &inst
                        && let Some(v) = super::chain::intercepted(ex, i, method, |ex| {
                            call::pop_args(ex, sp_base, argc)
                        })
                    {
                        push!(v?);
                        continue;
                    }
                    let flags = ex.frame_flags();
                    push_frame(
                        ex,
                        target,
                        inst.clone(),
                        MethodRef::Method(method),
                        argc,
                        flags,
                    )?;
                    continue 'frame;
                }
                Op::Return | Op::ReturnValue => {
                    let v = if matches!(op, Op::ReturnValue) {
                        pop!()
                    } else {
                        Value::Undefined
                    };
                    let slots = if snapshot && fi == floor {
                        ex.exec.stack[base..sp_base].to_vec()
                    } else {
                        Vec::new()
                    };
                    drop_slots(ex, base);
                    let (pending, promise) = ex
                        .exec
                        .frames
                        .pop()
                        .map_or((None, None), |f| (f.reuse, f.promise));
                    let v = match promise {
                        Some(p) => crate::promise::settled_value(ex, p, Ok(v)),
                        None => v,
                    };
                    if let Some(pending) = pending {
                        crate::reuse::publish(ex, pending, &v)?;
                    }
                    crate::reuse::reconcile(ex)?;
                    after_host_code = false;
                    if fi == floor {
                        return Ok((v, slots));
                    }
                    let executed = matches!(method, MethodRef::Fragment) && {
                        let c = &ex.exec.frames[fi - 1];
                        code_of(&c.module, c.method)
                            .and_then(|k| k.code.get(c.pc as usize))
                            .is_some_and(|o| matches!(o, Op::Execute))
                    };
                    if !executed {
                        push!(v);
                    }
                    ex.exec.frames[fi - 1].pc += 1;
                    continue 'frame;
                }
                Op::CallApp { method, argc, .. } => {
                    let flags = ex.frame_flags();
                    if call::call_app(ex, &module, sp_base, method, argc, flags)? {
                        continue 'frame;
                    }
                }
                Op::CallPlatform { method, argc, .. } => {
                    member::call_platform(ex, sp_base, method, argc)?;
                }
                Op::CallContext { name, argc, want } => {
                    member::call_context(ex, &module, inst.as_ref(), sp_base, name, argc, want)?;
                }
                Op::CallMember { name, argc, want } => {
                    let flags = ex.frame_flags();
                    if member::call_member(ex, &module, sp_base, name, argc, want, flags)? {
                        continue 'frame;
                    }
                }
                Op::New { ty, argc } => member::new_object(ex, sp_base, ty, argc)?,
                Op::NewNoArgs { ty } => member::new_object(ex, sp_base, ty, 0)?,
                Op::NewDynamic { argc } => member::new_dynamic(ex, sp_base, argc)?,
                Op::GetMember(i) => member::get_member(ex, &module, sp_base, i)?,
                Op::SetMember(i) => member::set_member(ex, &module, sp_base, i)?,
                Op::CheckMember(i) => member::check_member(ex, &module, sp_base, i)?,
                Op::CheckIndex => member::check_index(ex, sp_base)?,
                Op::GetIndex => member::get_index(ex, sp_base)?,
                Op::SetIndex => member::set_index(ex, sp_base)?,
                Op::RefMember(i) => member::ref_member(ex, &module, sp_base, i)?,
                Op::RefIndex => member::ref_index(ex, sp_base)?,
                Op::LoadContext(i) => member::load_context(ex, &module, inst.as_ref(), i)?,
                Op::StoreContext(i) => {
                    member::store_context(ex, &module, inst.as_ref(), sp_base, i)?;
                }
                Op::StoreGlobal(i) => store_global(ex, &module, sp_base, i)?,
                Op::IterStart(slot) => iter::start(ex, base, sp_base, slot)?,
                Op::IterNext { slot, end } => {
                    if !iter::next(ex, base, sp_base, slot)? {
                        pc = end;
                    }
                }
                Op::Raise => return Err(handler::raise(ex, sp_base)),
                Op::RaiseExt(n) => return Err(handler::raise_ext(ex, sp_base, n)),
                Op::Reraise => return Err(handler::reraise(ex)),
                Op::EnterHandler => handler::enter(ex)?,
                Op::LeaveHandler(n) => handler::leave(ex, n),
                Op::Execute | Op::Evaluate => {
                    crate::fragment::start(ex, sp_base, matches!(op, Op::Evaluate))?;
                    continue 'frame;
                }
                Op::LoadOuter(i) => {
                    let abs = crate::fragment::outer_slot(ex, fi, i as usize)?;
                    let v = call::load_slot(ex, abs)?;
                    push!(v);
                }
                Op::StoreOuter(i) => {
                    let v = pop!();
                    let abs = crate::fragment::outer_slot(ex, fi, i as usize)?;
                    store_assigned(ex, abs, v)?;
                }
                Op::RefOuter(i) => {
                    let abs = crate::fragment::outer_slot(ex, fi, i as usize)?;
                    let v = call::ref_slot(ex, abs)?;
                    push!(v);
                }
                Op::AddHandler => return Err(handler_op(ex, "ДобавитьОбработчик")),
                Op::RemoveHandler => return Err(handler_op(ex, "УдалитьОбработчик")),
                Op::Await => {
                    let v = pop!();
                    match crate::promise::await_value(v) {
                        crate::promise::Awaited::Value(x) => push!(x),
                        crate::promise::Awaited::Suspend(waits) => {
                            let own = crate::promise::suspend(ex, waits)?;
                            if fi == floor {
                                return Ok((own, Vec::new()));
                            }
                            push!(own);
                            ex.exec.frames[fi - 1].pc += 1;
                            continue 'frame;
                        }
                    }
                }
            }
        }
    }
}
