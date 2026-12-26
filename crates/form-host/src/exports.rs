use bsl_compiler::ir::Directive;
use bsl_compiler::{CompiledModule, MethodCode};
use bsl_prim::fold_name;
use bsl_syntax::ast::MethodKind;
use bsl_vm::{
    Arg, CallError, CallResult, Execution, MemberId, MemberKind, ModuleInstanceRef, Place, Value,
};

const VAR_BASE: u32 = 1 << 29;
const METHOD_BASE: u32 = 1 << 30;
const END: u32 = 1 << 31;

pub(crate) struct Exports(pub(crate) Vec<ModuleInstanceRef>);

fn offered(m: &MethodCode) -> bool {
    m.export && matches!(m.directive, None | Some(Directive::AtServer))
}

fn split(m: MemberId) -> Option<(bool, usize, usize)> {
    if !(VAR_BASE..END).contains(&m.0) {
        return None;
    }
    let method = m.0 >= METHOD_BASE;
    let k = m.0 - if method { METHOD_BASE } else { VAR_BASE };
    Some((method, (k >> 16) as usize, (k & 0xFFFF) as usize))
}

fn id(base: u32, layer: usize, i: usize) -> Option<MemberId> {
    let layer = u32::try_from(layer).ok().filter(|l| *l < 0x1000)?;
    let i = u32::try_from(i).ok().filter(|i| *i < 0x1_0000)?;
    Some(MemberId(base + (layer << 16) + i))
}

pub(crate) fn is(m: MemberId) -> bool {
    split(m).is_some()
}

impl Exports {
    pub(crate) fn find(&self, name: &str) -> Option<MemberId> {
        let folded = fold_name(name);
        self.0.iter().enumerate().rev().find_map(|(k, inst)| {
            let module: &CompiledModule = inst.module();
            let var = module
                .vars
                .iter()
                .position(|v| v.export && *v.name.folded == *folded)
                .and_then(|i| id(VAR_BASE, k, i));
            var.or_else(|| {
                module
                    .method(name)
                    .filter(|(_, m)| offered(m))
                    .and_then(|(i, _)| id(METHOD_BASE, k, i as usize))
            })
        })
    }

    pub(crate) fn kind(&self, m: MemberId) -> Option<MemberKind> {
        let (method, k, i) = split(m)?;
        if !method {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        let code = self.0.get(k)?.module().methods.get(i)?;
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

    pub(crate) fn var(&self, m: MemberId) -> Option<Place> {
        let (method, k, i) = split(m)?;
        let inst = self.0.get(k).filter(|_| !method)?;
        inst.export_var(&inst.module().vars.get(i)?.name.name)
    }

    pub(crate) fn call(
        &self,
        ex: &mut Execution,
        m: MemberId,
        args: &mut [Arg],
    ) -> Option<CallResult<Value>> {
        let (method, k, i) = split(m)?;
        let inst = self.0.get(k).filter(|_| method)?;
        let name = inst.module().methods.get(i)?.name.name.to_string();
        Some(ex.call(inst, &name, args).map_err(CallError::Exc))
    }
}
