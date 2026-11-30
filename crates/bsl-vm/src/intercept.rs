use crate::host::ModuleInstanceRef;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterceptKind {
    Before,
    After,
    Around,
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interceptor {
    pub layer: usize,
    pub kind: InterceptKind,
    pub method: u32,
}

#[derive(Clone)]
pub struct Layer {
    pub inst: ModuleInstanceRef,
    pub safe: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Level {
    Around {
        layer: usize,
        method: u32,
    },
    Wrap {
        layer: usize,
        before: Option<u32>,
        after: Option<u32>,
    },
}

pub(crate) struct Layers {
    pub(crate) insts: Vec<ModuleInstanceRef>,
    pub(crate) safe: Vec<bool>,
    hidden: Vec<bool>,
    chains: HashMap<u32, Chain>,
}

#[derive(Clone)]
pub(crate) struct Chain {
    pub(crate) levels: Rc<[Level]>,
    pub(crate) replace: Option<(usize, u32)>,
}

impl Layers {
    pub(crate) fn chain(&self, method: u32) -> Option<&Chain> {
        self.chains.get(&method)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerError {
    Attached,
    OutOfRange,
    Shared,
    Conflict { method: u32, layer: usize },
    TwoReplacements { method: u32 },
}

impl std::fmt::Display for LayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayerError::Attached => write!(f, "the module already has layers"),
            LayerError::OutOfRange => write!(f, "a layer or a method out of range"),
            LayerError::Shared => write!(f, "a layer module belongs to another module"),
            LayerError::Conflict { method, layer } => {
                write!(
                    f,
                    "conflicting interceptors of method {method} in layer {layer}"
                )
            }
            LayerError::TwoReplacements { method } => {
                write!(f, "two replacements of method {method}")
            }
        }
    }
}

impl std::error::Error for LayerError {}

impl ModuleInstanceRef {
    pub fn attach_layers(
        &self,
        layers: Vec<Layer>,
        interceptors: &[(u32, Interceptor)],
    ) -> Result<(), LayerError> {
        if self.0.layers.borrow().is_some() {
            return Err(LayerError::Attached);
        }
        if layers.iter().any(|l| l.inst.0.base.borrow().is_some()) {
            return Err(LayerError::Shared);
        }
        let own = self.module().methods.len();
        let is_function =
            |m: &bsl_compiler::MethodCode| m.kind == bsl_syntax::ast::MethodKind::Function;
        let broken: Vec<bool> = (0..layers.len())
            .map(|l| {
                interceptors.iter().any(|&(_, x)| {
                    x.layer == l
                        && matches!(x.kind, InterceptKind::Before | InterceptKind::After)
                        && layers[l]
                            .inst
                            .module()
                            .methods
                            .get(x.method as usize)
                            .is_some_and(is_function)
                })
            })
            .collect();
        type Slots = (Option<u32>, Option<u32>, Option<u32>);
        let mut per: HashMap<u32, Vec<Slots>> = HashMap::new();
        let mut replace: HashMap<u32, (usize, u32)> = HashMap::new();
        for &(m, x) in interceptors {
            let layer = layers.get(x.layer).ok_or(LayerError::OutOfRange)?;
            if m as usize >= own || x.method as usize >= layer.inst.module().methods.len() {
                return Err(LayerError::OutOfRange);
            }
            if layer.safe || broken[x.layer] {
                continue;
            }
            let target = is_function(&self.module().methods[m as usize]);
            let own_kind = is_function(&layer.inst.module().methods[x.method as usize]);
            let applies = match x.kind {
                InterceptKind::Before | InterceptKind::After => !target,
                InterceptKind::Around => target == own_kind,
                InterceptKind::Replace => true,
            };
            if !applies {
                continue;
            }
            if x.kind == InterceptKind::Replace {
                if replace.insert(m, (x.layer, x.method)).is_some() {
                    return Err(LayerError::TwoReplacements { method: m });
                }
                continue;
            }
            let slots = per
                .entry(m)
                .or_insert_with(|| vec![(None, None, None); layers.len()]);
            let s = &mut slots[x.layer];
            let slot = match x.kind {
                InterceptKind::Around => &mut s.0,
                InterceptKind::Before => &mut s.1,
                InterceptKind::After => &mut s.2,
                InterceptKind::Replace => continue,
            };
            if slot.replace(x.method).is_some() {
                return Err(LayerError::Conflict {
                    method: m,
                    layer: x.layer,
                });
            }
            if s.0.is_some() && (s.1.is_some() || s.2.is_some()) {
                return Err(LayerError::Conflict {
                    method: m,
                    layer: x.layer,
                });
            }
        }
        let mut chains = HashMap::new();
        let methods: std::collections::BTreeSet<u32> =
            per.keys().chain(replace.keys()).copied().collect();
        for m in methods {
            let levels: Vec<Level> = per
                .get(&m)
                .map(|slots| {
                    slots
                        .iter()
                        .enumerate()
                        .rev()
                        .filter_map(|(layer, s)| match *s {
                            (Some(method), _, _) => Some(Level::Around { layer, method }),
                            (None, None, None) => None,
                            (None, before, after) => Some(Level::Wrap {
                                layer,
                                before,
                                after,
                            }),
                        })
                        .collect()
                })
                .unwrap_or_default();
            chains.insert(
                m,
                Chain {
                    levels: levels.into(),
                    replace: replace.get(&m).copied(),
                },
            );
        }
        for (l, &broken) in layers.iter().zip(&broken) {
            if !broken {
                *l.inst.0.base.borrow_mut() = Some(Rc::downgrade(&self.0));
            }
        }
        let safe = layers.iter().map(|l| l.safe).collect();
        *self.0.layers.borrow_mut() = Some(Rc::new(Layers {
            insts: layers.into_iter().map(|l| l.inst).collect(),
            safe,
            hidden: broken,
            chains,
        }));
        Ok(())
    }

    pub(crate) fn chain(&self, method: u32) -> Option<(Rc<Layers>, Chain)> {
        let layers = self.0.layers.borrow().clone()?;
        let chain = layers.chain(method)?.clone();
        Some((layers, chain))
    }

    pub(crate) fn base(&self) -> Option<ModuleInstanceRef> {
        self.0
            .base
            .borrow()
            .as_ref()
            .and_then(std::rc::Weak::upgrade)
            .map(ModuleInstanceRef)
    }

    pub(crate) fn layer_export(&self, name: &str) -> Option<(ModuleInstanceRef, u32, bool)> {
        let layers = self.0.layers.borrow().clone()?;
        layers
            .insts
            .iter()
            .zip(&layers.safe)
            .zip(&layers.hidden)
            .filter(|(_, hidden)| !**hidden)
            .find_map(|((l, &safe), _)| {
                crate::module::exported(l.module(), name).map(|(i, _)| (l.clone(), i, safe))
            })
    }

    pub fn find_export(
        &self,
        name: &str,
        flags: crate::host::ExecFlags,
    ) -> Option<(ModuleInstanceRef, u32, crate::host::ExecFlags)> {
        if let Some((i, _)) = crate::module::exported(self.module(), name) {
            return Some((self.clone(), i, flags));
        }
        let (inst, i, safe) = self.layer_export(name)?;
        Some((
            inst,
            i,
            crate::host::ExecFlags {
                safe_mode: flags.safe_mode || safe,
                ..flags
            },
        ))
    }

    pub fn layer_export_at(&self, name: &str) -> Option<(usize, u32, bool)> {
        let layers = self.0.layers.borrow().clone()?;
        (0..layers.insts.len()).find_map(|k| {
            if layers.hidden[k] {
                return None;
            }
            crate::module::exported(layers.insts[k].module(), name)
                .map(|(i, _)| (k, i, layers.safe[k]))
        })
    }

    pub fn layer_at(&self, k: usize) -> Option<ModuleInstanceRef> {
        let layers = self.0.layers.borrow().clone()?;
        (!*layers.hidden.get(k)?).then(|| layers.insts[k].clone())
    }
}
