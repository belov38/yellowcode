use bsl_syntax::ast::MethodKind;
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, MemberId, MemberKind, ModuleInstanceRef,
    Value,
};

const METHOD_BASE: u32 = 1 << 23;
const LAYER_BASE: u32 = 1 << 24;

pub(crate) fn find(module: Option<ModuleInstanceRef>, name: &str) -> Option<MemberId> {
    let module = module?;
    if let Some((i, _)) = module.module().method(name).filter(|(_, code)| code.export) {
        return Some(MemberId(METHOD_BASE + i));
    }
    let (k, i, safe) = module.layer_export_at(name)?;
    let k = u32::try_from(k).ok().filter(|k| *k < 0x80)?;
    (!safe && i < 0x1_0000).then(|| MemberId(LAYER_BASE + (k << 16) + i))
}

fn place(module: Option<ModuleInstanceRef>, m: MemberId) -> Option<(ModuleInstanceRef, usize)> {
    let module = module?;
    if m.0 >= LAYER_BASE {
        let layer = module.layer_at(((m.0 - LAYER_BASE) >> 16) as usize)?;
        return Some((layer, ((m.0 - LAYER_BASE) & 0xFFFF) as usize));
    }
    Some((module, m.0.checked_sub(METHOD_BASE)? as usize))
}

pub(crate) fn kind(module: Option<ModuleInstanceRef>, m: MemberId) -> Option<MemberKind> {
    let (module, i) = place(module, m)?;
    let code = module.module().methods.get(i)?;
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

pub(crate) fn call(
    ex: &mut Execution,
    module: impl FnOnce() -> Option<ModuleInstanceRef>,
    m: MemberId,
    args: &mut [Arg],
) -> Option<CallResult<Value>> {
    if m.0 < METHOD_BASE {
        return None;
    }
    let found = place(module(), m).and_then(|(module, i)| {
        let name = module.module().methods.get(i)?.name.name.to_string();
        Some((module, name))
    });
    let Some((module, name)) = found else {
        let text = "internal: no such method of the module of the set";
        return Some(Err(HostError::text(text, text).into()));
    };
    Some(
        ex.call_weighted(&module, &name, args, crate::objects::EXPORT_CALL_WEIGHT)
            .map_err(CallError::Exc),
    )
}
