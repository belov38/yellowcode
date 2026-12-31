use std::collections::{HashMap, HashSet};

use bsl_compiler::{
    AppGlobal, AppMethodSig, AppNames, ApplicationModule, ApplicationVariable, ContextValue,
    ExecContext, ParamSig,
};
use bsl_prim::fold_name;
use bsl_syntax::{ParseMode, ParseOptions, SourceText, ast::MethodKind};
use onec_client::{AttrValue, FormRun, ModuleId, ModuleKind};

const FORM_MODULE: &str = "Форма";

const FORM_TEMPLATE: &str = "ФормаКлиентскогоПриложения";

const REPORT_EXTENSION: &str = "Extension for reports";

const COMPOSER_EXTENSION: &str = "Extension for settings composer";

const REPORT_TYPE_ID: &str = "ReportObjectTypeID";

const CLASS_EXTENSIONS: [(&str, &str); 13] = [
    ("constObject", "Extension for constants"),
    ("report", REPORT_EXTENSION),
    ("settingsComposer", COMPOSER_EXTENSION),
    ("refObject", "Extension for catalogs"),
    ("docObject", "Extension for documents"),
    ("charObject", "Extension for chart of characteristics types"),
    ("bptaskObject", "Extension for tasks"),
    ("bpprocessObject", "Extension for business processes"),
    ("endpointObject", "Extension for objects"),
    ("object", "Extension for objects"),
    (
        "infoRecordManager",
        "Extension for information register records",
    ),
    ("recordset", "Extension for record set"),
    ("list", "Extension for dynamic lists"),
];

const COMPOSER_TYPE: &str = "DataCompositionSettingsComposer";

pub(crate) const APPLICATION_MODULE: &str = "МодульУправляемогоПриложения";

#[derive(Debug, Clone)]
pub(crate) struct CommonModule {
    pub(crate) code: String,
    pub(crate) full: String,
    pub(crate) id: ModuleId,
    pub(crate) client: bool,
    pub(crate) global: bool,
    pub(crate) reuse: bsl_compiler::Reuse,
}

pub(crate) fn reuse_of(cached: Option<u8>) -> bsl_compiler::Reuse {
    match cached {
        Some(1) => bsl_compiler::Reuse::DuringRequest,
        Some(2) => bsl_compiler::Reuse::DuringSession,
        _ => bsl_compiler::Reuse::DontUse,
    }
}

pub(crate) fn exports_of(module: &str, text: &str) -> Vec<AppMethodSig> {
    let src = SourceText::from_module_str(module, text);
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum NamesKind {
    Form,
    Application,
    Command,
}

pub(crate) struct ClientNames {
    form_module: String,
    ext_form_modules: HashSet<String>,
    kind: NamesKind,
    attrs: HashSet<String>,
    form_props: HashSet<String>,
    form_methods: HashSet<String>,
    commons: HashMap<String, CommonModule>,
    globals: HashMap<String, AppMethodSig>,
    app_vars: HashSet<String>,
    extension: HashSet<String>,
}

const SPREADSHEET_FORM_MODULES: [&str; 2] = [
    "mngbase/spreadsheetdocument.lf",
    "mngbase/spreadsheetdocument85.lf",
];

pub(crate) fn form_members(
    extensions: &[&str],
) -> (HashSet<String>, HashSet<String>, HashSet<String>) {
    let prefix = format!("{FORM_TEMPLATE}.<");
    let exact = fold_name(FORM_TEMPLATE);
    let (mut props, mut methods, mut ext) = (HashSet::new(), HashSet::new(), HashSet::new());
    for t in platform_catalog::catalog().types().iter() {
        let extension = extensions.contains(&t.name_en.as_str());
        if !(extension || t.name_ru.starts_with(&prefix) || fold_name(&t.name_ru) == exact) {
            continue;
        }
        if extension {
            for n in t
                .properties
                .iter()
                .map(|p| (&p.name_ru, &p.name_en))
                .chain(t.methods.iter().map(|m| (&m.name_ru, &m.name_en)))
            {
                ext.insert(fold_name(n.0).to_string());
                ext.insert(fold_name(n.1).to_string());
            }
        }
        for p in &t.properties {
            props.insert(fold_name(&p.name_ru).to_string());
            props.insert(fold_name(&p.name_en).to_string());
        }
        for m in &t.methods {
            methods.insert(fold_name(&m.name_ru).to_string());
            methods.insert(fold_name(&m.name_en).to_string());
        }
    }
    (props, methods, ext)
}

fn guid_text(g: &[u8; 16]) -> String {
    let h: String = g.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

pub(crate) fn extensions_of(run: &FormRun) -> Vec<&'static str> {
    let class = run.opened_form().class.as_deref();
    let mut out: Vec<&'static str> = CLASS_EXTENSIONS
        .iter()
        .filter(|(c, _)| Some(*c) == class)
        .map(|(_, e)| *e)
        .collect();
    let Some(main) = run.attributes().iter().find(|a| a.main) else {
        return out;
    };
    if let AttrValue::Object { fields, .. } = &main.value
        && fields
            .iter()
            .any(|(f, _)| f.name.as_deref() == Some(REPORT_TYPE_ID))
        && !out.contains(&REPORT_EXTENSION)
    {
        out.push(REPORT_EXTENSION);
    }
    let composer = platform_catalog::catalog()
        .types()
        .iter()
        .find(|t| t.name_en == COMPOSER_TYPE)
        .and_then(|t| t.guid.as_ref())
        .map(guid_text);
    if let Some(c) = composer
        && main
            .attribute
            .field
            .ty
            .ids
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&c))
        && !out.contains(&COMPOSER_EXTENSION)
    {
        out.push(COMPOSER_EXTENSION);
    }
    out
}

pub(crate) fn application_vars(text: &str) -> HashSet<String> {
    let src = SourceText::from_module_str(APPLICATION_MODULE, text);
    bsl_compiler::application_variables(&src, ApplicationModule::Managed, ExecContext::ThinClient)
        .into_iter()
        .map(|v| fold_name(&v.name).to_string())
        .collect()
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
    pub(crate) fn new(
        run: &FormRun,
        exports: Vec<AppMethodSig>,
        app_vars: HashSet<String>,
    ) -> ClientNames {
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
        let (form_props, form_methods, extension) = form_members(&extensions_of(run));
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
                        reuse: reuse_of(m.cached),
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
            ext_form_modules: run
                .ext_modules()
                .iter()
                .map(|m| fold_name(&m.module_name).to_string())
                .collect(),
            kind: NamesKind::Form,
            attrs,
            form_props,
            form_methods,
            commons,
            globals,
            app_vars,
            extension,
        }
    }

    pub(crate) fn application(
        run: &FormRun,
        exports: Vec<AppMethodSig>,
        app_vars: HashSet<String>,
    ) -> ClientNames {
        ClientNames {
            form_module: APPLICATION_MODULE.to_string(),
            ext_form_modules: HashSet::new(),
            kind: NamesKind::Application,
            attrs: HashSet::new(),
            form_props: HashSet::new(),
            form_methods: HashSet::new(),
            extension: HashSet::new(),
            ..ClientNames::new(run, exports, app_vars)
        }
    }

    pub(crate) fn command(
        run: &FormRun,
        module: &str,
        exports: Vec<AppMethodSig>,
        app_vars: HashSet<String>,
    ) -> ClientNames {
        ClientNames {
            form_module: module.to_string(),
            ext_form_modules: HashSet::new(),
            kind: NamesKind::Command,
            attrs: HashSet::new(),
            form_props: HashSet::new(),
            form_methods: HashSet::new(),
            extension: HashSet::new(),
            ..ClientNames::new(run, exports, app_vars)
        }
    }

    pub(crate) fn is_extension_member(&self, name: &str) -> bool {
        self.extension.contains(&*fold_name(name))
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
        if self.kind != NamesKind::Form {
            return false;
        }
        let folded = fold_name(module);
        folded == fold_name(&self.form_module) || self.ext_form_modules.contains(&*folded)
    }

    fn is_command(&self, module: &str) -> bool {
        self.kind == NamesKind::Command && fold_name(module) == fold_name(&self.form_module)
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
            .or_else(|| {
                super::dialogs::is_error_processing(name).then(|| AppGlobal::CommonModule {
                    name: super::dialogs::ERROR_PROCESSING[0].to_string(),
                })
            })
    }

    fn global_method(&self, name: &str, _ctx: ExecContext) -> Option<AppMethodSig> {
        self.globals.get(&*fold_name(name)).cloned()
    }

    fn application_variable(&self, name: &str, ctx: ExecContext) -> Option<ApplicationVariable> {
        (ctx.is_client() && self.app_vars.contains(&*fold_name(name))).then(|| {
            ApplicationVariable {
                module: ApplicationModule::Managed,
                name: name.to_string(),
            }
        })
    }

    fn context_value(&self, module: &str, name: &str) -> Option<ContextValue> {
        let n = fold_name(name);
        if self.is_command(module) {
            return matches!(&*n, "этотобъект" | "thisobject").then_some(ContextValue::ThisObject);
        }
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
        self.is_form(module)
            && (self.form_methods.contains(&*fold_name(name))
                || (SPREADSHEET_FORM_MODULES.contains(&module)
                    && fold_name(name) == fold_name("SaveDocument")))
    }
}
