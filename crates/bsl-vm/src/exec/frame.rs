use crate::error::ErrorInfo;
use crate::host::{ExecFlags, ModuleInstanceRef};
use bsl_compiler::{CompiledModule, MethodCode};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(crate) enum MethodRef {
    Body,
    Method(u32),
    Fragment,
}

pub(crate) struct Frame {
    pub reuse: Option<crate::reuse::Pending>,
    pub method: MethodRef,
    pub module: Arc<CompiledModule>,
    pub inst: Option<ModuleInstanceRef>,
    pub home: Arc<CompiledModule>,
    pub base: usize,
    pub sp_base: usize,
    pub pc: u32,
    pub handler_exc: Option<Rc<ErrorInfo>>,
    pub handlers: Vec<Rc<ErrorInfo>>,
    pub flags: ExecFlags,
    pub safe_depth: u64,
    pub privileged_depth: u64,
    pub separation_safe: Vec<(Box<str>, u64)>,
    pub outer: Option<usize>,
    pub used: u64,
    pub promise: Option<Rc<crate::promise::Promise>>,
}

impl Frame {
    pub fn mode_flags(&self) -> ExecFlags {
        ExecFlags {
            safe_mode: self.flags.safe_mode || self.safe_depth != 0,
            privileged: self.flags.privileged || self.privileged_depth != 0,
        }
    }

    pub fn code(&self) -> Option<&MethodCode> {
        code_of(&self.module, self.method)
    }
}

pub(crate) fn code_of(module: &CompiledModule, m: MethodRef) -> Option<&MethodCode> {
    match m {
        MethodRef::Body | MethodRef::Fragment => module.body.as_ref(),
        MethodRef::Method(i) => module.methods.get(usize::try_from(i).ok()?),
    }
}

pub(crate) fn line_at(code: &MethodCode, pc: u32) -> u32 {
    let i = code.lines.partition_point(|&(p, _)| p <= pc);
    i.checked_sub(1).map_or(0, |i| code.lines[i].1)
}
