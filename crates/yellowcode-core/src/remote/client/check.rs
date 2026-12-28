use bsl_compiler::ir::GlobalRef;
use bsl_compiler::{CompiledModule, MethodCode, Op};
use bsl_prim::fold_name;
use bsl_vm::Runtime;
use platform_catalog::TypeIdx;

use super::names::{ClientNames, is_this};

fn line_at(m: &MethodCode, pc: usize) -> u32 {
    let pc = u32::try_from(pc).unwrap_or(u32::MAX);
    m.lines
        .iter()
        .take_while(|(p, _)| *p <= pc)
        .last()
        .map_or(0, |(_, l)| *l)
}

fn unsupported(
    rt: &Runtime,
    module: &CompiledModule,
    names: &ClientNames,
    op: &Op,
) -> Option<String> {
    let catalog = platform_catalog::catalog();
    let sym = |i: u32| module.syms.get(i as usize).map(|s| s.name.to_string());
    match *op {
        Op::CallPlatform { method, .. } => {
            let m = catalog.global_methods().get(usize::from(method))?;
            (!rt.has_global_fn(&m.info.name_ru)).then(|| {
                format!(
                    "the client function of the platform {} is not implemented on this client",
                    m.info.name_ru
                )
            })
        }
        Op::LoadGlobal(i) | Op::StoreGlobal(i) => match module.globals.get(i as usize)? {
            GlobalRef::PlatformProperty(p) => {
                let p = catalog.global_properties().get(usize::from(*p))?;
                (!rt.has_global_prop(&p.name_ru)).then(|| {
                    format!(
                        "the global property of the platform {} is not implemented on this client",
                        p.name_ru
                    )
                })
            }
            _ => None,
        },
        Op::New { ty, .. } | Op::NewNoArgs { ty } => {
            let t = TypeIdx(ty);
            (!rt.has_ctor(t)).then(|| {
                format!(
                    "Новый {}: the type is not implemented on this client",
                    catalog.type_info(t).name_ru
                )
            })
        }
        Op::LoadContext(i) | Op::StoreContext(i) | Op::CallContext { name: i, .. } => {
            let name = sym(i)?;
            let n = fold_name(&name);
            let call = matches!(op, Op::CallContext { .. });
            let given = super::windows::is_member(&name)
                || super::items::is_form_member(&n)
                || (call && super::queue::form_method(&name).is_some());
            (!given && (call || !(is_this(&n) || names.is_attribute(&name)))).then(|| {
                if names.is_extension_member(&name) {
                    format!(
                        "{name}: this member of the extension of the form is not supported on this client (not \
                         implemented)"
                    )
                } else {
                    format!(
                        "{name}: this member of the form is not supported on this client (only the attributes of the form)"
                    )
                }
            })
        }
        _ => None,
    }
}

fn is_exported(module: &CompiledModule, i: u32) -> bool {
    module.syms.get(i as usize).is_some_and(|s| {
        module
            .vars
            .iter()
            .any(|v| v.export && v.name.folded == s.folded)
            || module.method(&s.name).is_some_and(|(_, m)| m.export)
    })
}

pub(super) fn first_unsupported(
    rt: &Runtime,
    module: &CompiledModule,
    names: &ClientNames,
    handler: &str,
) -> Option<(String, Option<u32>)> {
    let (start, _) = module.method(handler)?;
    let mut todo = vec![start as usize];
    let mut seen = vec![false; module.methods.len()];
    while let Some(i) = todo.pop() {
        if std::mem::replace(seen.get_mut(i)?, true) {
            continue;
        }
        let Some(m) = module.methods.get(i) else {
            continue;
        };
        let mut after_this = false;
        for (pc, op) in m.code.iter().enumerate() {
            if let Op::RefMember(i) = *op
                && after_this
                && !is_exported(module, i)
                && let Some(t) = unsupported(rt, module, names, &Op::LoadContext(i))
            {
                return Some((t, Some(line_at(m, pc))));
            }
            after_this = matches!(*op, Op::LoadContext(i)
                if module.syms.get(i as usize).is_some_and(|s| is_this(&s.folded)));
            if let Op::CallLocal { method, .. } = op {
                let callee = *method as usize;
                if module.methods.get(callee).is_some_and(|c| !c.callable_only) {
                    todo.push(callee);
                }
                continue;
            }
            if let Some(t) = unsupported(rt, module, names, op) {
                return Some((t, Some(line_at(m, pc))));
            }
        }
    }
    None
}
