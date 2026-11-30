use std::collections::{HashMap, HashSet};

use bsl_compiler::{AppGlobal, AppMethodSig, AppNames, ContextValue, ExecContext, ParamSig};
use bsl_prim::fold_name;
use bsl_syntax::{ParseMode, ParseOptions, SourceText, ast::MethodKind};
use onec_client::{FormRun, ModuleId, ModuleKind};

const FORM_MODULE: &str = "Форма";

const FORM_TEMPLATE: &str = "ФормаКлиентскогоПриложения";

#[derive(Debug, Clone)]
pub(crate) struct CommonModule {
    pub(crate) code: String,
    pub(crate) full: String,
    pub(crate) id: ModuleId,
    pub(crate) client: bool,
    pub(crate) global: bool,
}

pub(crate) fn exports_of(module: &str, text: &str) -> Vec<AppMethodSig> {
    let src = SourceText::from_str(module, text);
    let builtins = bsl_compiler::CatalogBuiltins(platform_catalog::catalog());
    let out = bsl_syntax::parse(
        &src,
        &ParseOptions {
            mode: ParseMode::Module,
            context: ExecContext::ThinClient,
            methods_only: true,
            extension: false,
            builtins: &builtins,
        },
    );
    out.module
        .methods
        .iter()
        .filter(|m| m.export && !m.incomplete)
        .map(|m| AppMethodSig {
            module: module.to_string(),
            name: m.name.name.clone(),
            is_function: m.kind == MethodKind::Function,
            params: m
                .params
                .iter()
                .map(|p| ParamSig {
                    by_val: p.by_val,
                    has_default: p.default.is_some(),
                })
                .collect(),
        })
        .collect()
}

pub(crate) struct ClientNames {
    form_module: String,
    attrs: HashSet<String>,
    form_props: HashSet<String>,
    form_methods: HashSet<String>,
    commons: HashMap<String, CommonModule>,
    globals: HashMap<String, AppMethodSig>,
}

fn form_members() -> (HashSet<String>, HashSet<String>) {
    let prefix = format!("{FORM_TEMPLATE}.<");
    let exact = fold_name(FORM_TEMPLATE);
    let (mut props, mut methods) = (HashSet::new(), HashSet::new());
    for t in platform_catalog::catalog()
        .types()
        .iter()
        .filter(|t| t.name_ru.starts_with(&prefix) || fold_name(&t.name_ru) == exact)
    {
        for p in &t.properties {
            props.insert(fold_name(&p.name_ru).to_string());
            props.insert(fold_name(&p.name_en).to_string());
        }
        for m in &t.methods {
            methods.insert(fold_name(&m.name_ru).to_string());
            methods.insert(fold_name(&m.name_en).to_string());
        }
    }
    (props, methods)
}

fn global_code(name: &str) -> Option<String> {
    let rest = name.split_once('.')?.1;
    let (code, _) = rest.rsplit_once('.')?;
    (!code.is_empty()).then(|| code.to_string())
}

pub(crate) fn is_this(folded: &str) -> bool {
    matches!(
        folded,
        "этаформа" | "этотобъект" | "thisform" | "thisobject"
    )
}

impl ClientNames {
    pub(crate) fn new(run: &FormRun, exports: Vec<AppMethodSig>) -> ClientNames {
        let mut attrs = HashSet::new();
        for a in run.attributes() {
            let f = &a.attribute.field;
            for n in [f.name.as_deref(), f.name_ru.as_deref()]
                .into_iter()
                .flatten()
            {
                attrs.insert(fold_name(n).to_string());
            }
        }
        let (form_props, form_methods) = form_members();
        let commons = run
            .modules()
            .iter()
            .filter(|m| {
                matches!(
                    m.kind,
                    ModuleKind::Client | ModuleKind::Server | ModuleKind::Global
                )
            })
            .filter_map(|m| {
                let code = match &m.code {
                    Some(c) => c.clone(),
                    None => global_code(m.name.as_deref()?)?,
                };
                let full = format!("ОбщийМодуль.{code}.Модуль");
                Some((
                    fold_name(&code).to_string(),
                    CommonModule {
                        code,
                        full,
                        id: m.id.clone(),
                        client: m.kind != ModuleKind::Server,
                        global: m.kind == ModuleKind::Global,
                    },
                ))
            })
            .collect();
        let mut globals = HashMap::new();
        for sig in exports {
            globals
                .entry(fold_name(&sig.name).to_string())
                .or_insert(sig);
        }
        ClientNames {
            form_module: run.module_name().unwrap_or(FORM_MODULE).to_string(),
            attrs,
            form_props,
            form_methods,
            commons,
            globals,
        }
    }

    pub(crate) fn form_module(&self) -> &str {
        &self.form_module
    }

    pub(crate) fn is_attribute(&self, name: &str) -> bool {
        self.attrs.contains(&*fold_name(name))
    }

    pub(crate) fn commons(&self) -> impl Iterator<Item = &CommonModule> {
        self.commons.values()
    }

    fn client_common(&self, module: &str) -> Option<&CommonModule> {
        let m = fold_name(module);
        self.commons
            .values()
            .find(|c| c.client && !c.global && fold_name(&c.full) == m)
    }

    fn is_form(&self, module: &str) -> bool {
        fold_name(module) == fold_name(&self.form_module)
    }
}

impl AppNames for ClientNames {
    fn global_value(&self, name: &str, _ctx: ExecContext) -> Option<AppGlobal> {
        self.commons
            .get(&*fold_name(name))
            .filter(|m| !m.global)
            .map(|m| AppGlobal::CommonModule {
                name: m.full.clone(),
            })
    }

    fn global_method(&self, name: &str, _ctx: ExecContext) -> Option<AppMethodSig> {
        self.globals.get(&*fold_name(name)).cloned()
    }

    fn context_value(&self, module: &str, name: &str) -> Option<ContextValue> {
        let n = fold_name(name);
        if !self.is_form(module) {
            return (is_this(&n))
                .then(|| self.client_common(module))
                .flatten()
                .map(|m| {
                    ContextValue::Module(AppGlobal::CommonModule {
                        name: m.full.clone(),
                    })
                });
        }
        if is_this(&n) {
            Some(ContextValue::ThisObject)
        } else if self.attrs.contains(&*n) || self.form_props.contains(&*n) {
            Some(ContextValue::Member)
        } else {
            None
        }
    }

    fn context_method(&self, module: &str, name: &str) -> bool {
        self.is_form(module) && self.form_methods.contains(&*fold_name(name))
    }
}
