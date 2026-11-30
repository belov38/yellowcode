use super::call::{self, Reentry};
use super::internal;
use crate::error::info::{CallKind, from_host};
use crate::error::{Exception, HostError};
use crate::host::{ExecFlags, ModuleInstanceRef};
use crate::intercept::{Chain, Layers, Level};
use crate::place::{Arg, Place};
use crate::runtime::Execution;
use crate::value::Value;
use std::rc::Rc;

pub(crate) struct Proceed {
    inst: ModuleInstanceRef,
    method: u32,
    layers: Rc<Layers>,
    chain: Chain,
    rest: usize,
    used: bool,
}

const PROCEED_ONLY_IN_AROUND: (&str, &str) = (
    "Вызов метода разрешен только в методах с аннотацией \"Вместо\"",
    "Method call is allowed only in methods with the \"Around\" annotation",
);

pub(crate) fn is_proceed(folded: &str) -> bool {
    matches!(folded, "продолжитьвызов" | "proceedwithcall")
}

fn run(
    ex: &mut Execution,
    inst: &ModuleInstanceRef,
    method: u32,
    layers: Rc<Layers>,
    chain: Chain,
    args: Vec<Arg>,
) -> Result<Value, Exception> {
    let args = cells(inst, method, args)?;
    let rest = chain.levels.len();
    level(ex, inst, method, &layers, &chain, rest, &args)
}

fn cells(inst: &ModuleInstanceRef, method: u32, args: Vec<Arg>) -> Result<Vec<Arg>, Exception> {
    let module = inst.module().clone();
    let code = module
        .methods
        .get(method as usize)
        .ok_or_else(|| internal("method out of range"))?;
    let n = code.params.len();
    let mut args = args.into_iter();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let place = match args.next() {
            Some(Arg::Place(p)) => p,
            Some(Arg::Val(v)) => Place::temp(v),
            Some(Arg::Omitted) | None => Place::temp(
                code.params
                    .get(i)
                    .and_then(|p| p.default)
                    .and_then(|d| module.consts.get(d as usize))
                    .map_or(Value::Undefined, super::run::const_value),
            ),
        };
        out.push(Arg::Place(place));
    }
    Ok(out)
}

fn level(
    ex: &mut Execution,
    inst: &ModuleInstanceRef,
    method: u32,
    layers: &Rc<Layers>,
    chain: &Chain,
    rest: usize,
    args: &[Arg],
) -> Result<Value, Exception> {
    if rest == 0 {
        return match chain.replace {
            Some((layer, m)) => layer_call(ex, layers, layer, m, args),
            None => {
                let flags = ex.frame_flags();
                call::call_raw(ex, inst, method, args, flags, reentry(ex))
            }
        };
    }
    let at = chain.levels.len() - rest;
    match chain.levels[at] {
        Level::Around { layer, method: m } => {
            ex.exec.proceeds.push(Proceed {
                inst: inst.clone(),
                method,
                layers: layers.clone(),
                chain: chain.clone(),
                rest: rest - 1,
                used: false,
            });
            let depth = ex.exec.proceeds.len();
            let r = layer_call(ex, layers, layer, m, args);
            ex.exec.proceeds.truncate(depth - 1);
            r
        }
        Level::Wrap {
            layer,
            before,
            after,
        } => {
            if let Some(b) = before {
                layer_call(ex, layers, layer, b, args)?;
            }
            let v = level(ex, inst, method, layers, chain, rest - 1, args)?;
            if let Some(a) = after {
                layer_call(ex, layers, layer, a, args)?;
            }
            Ok(v)
        }
    }
}

fn layer_call(
    ex: &mut Execution,
    layers: &Rc<Layers>,
    layer: usize,
    m: u32,
    args: &[Arg],
) -> Result<Value, Exception> {
    let inst = layers
        .insts
        .get(layer)
        .ok_or_else(|| internal("layer out of range"))?
        .clone();
    let takes = inst
        .module()
        .methods
        .get(m as usize)
        .ok_or_else(|| internal("method out of range"))?
        .params
        .len();
    let args = &args[..args.len().min(takes)];
    let flags = ex.frame_flags();
    call::call_raw(ex, &inst, m, args, flags, reentry(ex))
}

fn reentry(ex: &Execution) -> Reentry {
    Reentry::OnTopOfFrame(ex.opts.weights.reentry)
}

pub(crate) fn proceed(ex: &mut Execution, shown: &str, args: Vec<Arg>) -> Result<Value, Exception> {
    let found = ex.exec.proceeds.last_mut().filter(|p| !p.used);
    let Some(p) = found else {
        let (ru, en) = PROCEED_ONLY_IN_AROUND;
        return Err(Exception::Catchable(from_host(
            ex,
            HostError::text(ru, en),
            CallKind::Method,
            shown,
        )));
    };
    p.used = true;
    let (inst, method, layers, chain, rest) = (
        p.inst.clone(),
        p.method,
        p.layers.clone(),
        p.chain.clone(),
        p.rest,
    );
    let args = cells(&inst, method, args)?;
    level(ex, &inst, method, &layers, &chain, rest, &args)
}

pub(crate) fn intercepted(
    ex: &mut Execution,
    inst: &ModuleInstanceRef,
    method: u32,
    args: impl FnOnce(&mut Execution) -> Result<Vec<Arg>, Exception>,
) -> Option<Result<Value, Exception>> {
    let (layers, chain) = inst.chain(method)?;
    Some(args(ex).and_then(|args| run(ex, inst, method, layers, chain, args)))
}

pub(crate) fn call_hooked(
    ex: &mut Execution,
    inst: &ModuleInstanceRef,
    method: u32,
    args: &[Arg],
    flags: ExecFlags,
    reentry: Reentry,
) -> Result<Value, Exception> {
    match inst.chain(method) {
        Some((layers, chain)) => run(ex, inst, method, layers, chain, dup(args)),
        None => call::call_raw(ex, inst, method, args, flags, reentry),
    }
}

fn dup(args: &[Arg]) -> Vec<Arg> {
    args.iter()
        .map(|a| match a {
            Arg::Val(v) => Arg::Val(v.clone()),
            Arg::Place(p) => Arg::Place(p.clone()),
            Arg::Omitted => Arg::Omitted,
        })
        .collect()
}
