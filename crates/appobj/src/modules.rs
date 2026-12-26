use crate::model::{AppModel, KINDS, ObjId, ObjKind};
use crate::names::AppNamesImpl;
use bsl_compiler::ir::Intercept;
use bsl_compiler::{
    AppGlobal, AppMethodSig, AppNames, ApplicationVariable, CatalogBuiltins, CompileError,
    CompileOptions, CompiledModule, ContextValue, ModuleKind, compile,
};
use bsl_prim::{CompatMode, fold_name};
use bsl_syntax::{ExecContext, ParseMode, ParseOptions, SourceText};
use bsl_vm::{
    Exception, Execution, InterceptKind, Interceptor, Layer, ModuleContext, ModuleInstanceRef,
    ModuleRef,
};
use platform_catalog::messages::Lang;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type Compiled = Result<Arc<CompiledModule>, CompileError>;
type Got = Result<Arc<CompiledModule>, ModuleError>;

#[derive(PartialEq, Eq, Hash)]
struct Key {
    text: [u8; 32],
    names: [u8; 32],
    module: String,
    kind: [u8; 10],
    context: ExecContext,
    compat: CompatMode,
}

fn kind_bytes(k: ModuleKind) -> [u8; 10] {
    let (tag, f) = match k {
        ModuleKind::Common(f) => (0, Some(f)),
        ModuleKind::Object => (1, None),
        ModuleKind::Manager => (2, None),
        ModuleKind::RecordSet => (3, None),
        ModuleKind::ValueManager => (4, None),
        ModuleKind::Command => (5, None),
        ModuleKind::Form => (6, None),
        ModuleKind::Session => (7, None),
        ModuleKind::ManagedApplication => (8, None),
        ModuleKind::OrdinaryApplication => (9, None),
        ModuleKind::ExternalConnection => (10, None),
        ModuleKind::HttpService => (11, None),
        ModuleKind::WebService => (12, None),
    };
    let f = f.unwrap_or_default();
    [
        tag,
        f.server as u8,
        f.client_managed as u8,
        f.client_ordinary as u8,
        f.external_connection as u8,
        f.server_call as u8,
        f.global as u8,
        f.privileged as u8,
        f.reuse as u8,
        0,
    ]
}

#[derive(Clone, Debug)]
pub enum ModuleError {
    InvalidRef(ModuleRef),
    Compile(CompileError),
    Unrestored(String),
}

#[derive(Default)]
pub struct CompileCache {
    map: Mutex<HashMap<Key, Compiled>>,
    runs: AtomicU64,
}

impl CompileCache {
    pub fn compilations(&self) -> u64 {
        self.runs.load(Ordering::Relaxed)
    }

    fn get_or_compile(&self, key: Key, run: impl FnOnce() -> Compiled) -> Compiled {
        let Ok(mut map) = self.map.lock() else {
            self.runs.fetch_add(1, Ordering::Relaxed);
            return run();
        };
        if let Some(r) = map.get(&key) {
            return r.clone();
        }
        self.runs.fetch_add(1, Ordering::Relaxed);
        let r = run();
        map.insert(key, r.clone());
        r
    }
}

enum Source {
    Config(usize),
    Extension(Box<ExtSource>),
    Unrestored,
}

struct ExtSource {
    facts: usize,
    extension: String,
    base: String,
    base_ref: Option<ModuleRef>,
    safe: std::result::Result<bool, String>,
    text: Arc<str>,
    methods: OnceLock<std::result::Result<Arc<[ExtMethod]>, String>>,
}

#[derive(Clone, Debug)]
pub(crate) struct ExtMethod {
    pub folded: String,
    pub export: bool,
    pub intercept: bool,
}

fn hooks_of(
    base: &bsl_compiler::CompiledModule,
    base_text: &str,
    (extension, text, module): (&str, &str, &bsl_compiler::CompiledModule),
    layer: usize,
    hooks: &mut Vec<(u32, Interceptor)>,
    missing: &mut dyn FnMut(String) -> std::result::Result<(), String>,
) -> std::result::Result<(), String> {
    for (method, code) in (0u32..).zip(module.methods.iter()) {
        let Some(x) = &code.intercept else {
            continue;
        };
        let (kind, target) = match x {
            Intercept::Before(t) => (InterceptKind::Before, t),
            Intercept::After(t) => (InterceptKind::After, t),
            Intercept::Around(t) => (InterceptKind::Around, t),
            Intercept::ChangeAndValidate(t) => (InterceptKind::Replace, t),
        };
        let Some((target_idx, _)) = base.method(target) else {
            missing(format!(
                "расширение «{extension}» перехватывает метод {target}, которого нет в модуле"
            ))?;
            continue;
        };
        let around = kind == InterceptKind::Around;
        let taken = hooks.iter().any(|(m, h)| {
            *m == target_idx
                && h.layer == layer
                && (h.kind == kind
                    || kind != InterceptKind::Replace
                        && h.kind != InterceptKind::Replace
                        && (around || h.kind == InterceptKind::Around))
        });
        if taken {
            eprintln!(
                "yellowcode: расширение «{extension}»: {} метода {target}: метод уже перехвачен этим расширением: not called, as in 1C",
                code.name.name
            );
            continue;
        }
        if kind != InterceptKind::Replace
            || crate::intercepts::unchanged_part_matches(base_text, target, text, &code.name.name)
        {
            hooks.push((
                target_idx,
                Interceptor {
                    layer,
                    kind,
                    method,
                },
            ));
        }
    }
    Ok(())
}

const INTERCEPTS: [&str; 8] = [
    "перед",
    "после",
    "вместо",
    "изменениеиконтроль",
    "before",
    "after",
    "around",
    "changeandvalidate",
];

fn list_methods(module: &str, text: &str) -> std::result::Result<Arc<[ExtMethod]>, String> {
    let src = SourceText::from_module_utf8(module, text.as_bytes());
    let builtins = CatalogBuiltins(platform_catalog::catalog());
    let out = bsl_syntax::parse(
        &src,
        &ParseOptions {
            mode: ParseMode::Module,
            context: ExecContext::Server,
            methods_only: true,
            extension: true,
            builtins: &builtins,
        },
    );
    if let Some(e) = &out.error {
        return Err(format!(
            "модуль {module} не разобран (строка {})",
            e.pos.line
        ));
    }
    Ok(out
        .module
        .methods
        .iter()
        .map(|m| ExtMethod {
            folded: fold_name(&m.name.name),
            export: m.export,
            intercept: m
                .annotations
                .iter()
                .any(|a| INTERCEPTS.contains(&fold_name(&a.name.name).as_str())),
        })
        .collect())
}

struct Unprefixed<'a> {
    names: &'a AppNamesImpl,
    base: &'a str,
    methods: &'a HashSet<String>,
    extra_attrs: &'a HashSet<String>,
}

impl AppNames for Unprefixed<'_> {
    fn global_value(&self, name: &str, ctx: ExecContext) -> Option<AppGlobal> {
        self.names.global_value(name, ctx)
    }
    fn application_variable(&self, name: &str, ctx: ExecContext) -> Option<ApplicationVariable> {
        self.names.application_variable(name, ctx)
    }
    fn global_method(&self, name: &str, ctx: ExecContext) -> Option<AppMethodSig> {
        self.names.global_method(name, ctx)
    }
    fn context_value(&self, _module: &str, name: &str) -> Option<ContextValue> {
        if self.extra_attrs.contains(&fold_name(name)) {
            return Some(ContextValue::Member);
        }
        self.names.context_value(self.base, name)
    }
    fn context_method(&self, _module: &str, name: &str) -> bool {
        let folded = fold_name(name);
        matches!(folded.as_str(), "продолжитьвызов" | "proceedwithcall")
            || self.methods.contains(&folded)
            || self.names.context_method(self.base, name)
    }
}

struct Entry {
    source: Source,
    name: String,
    kind: ModuleKind,
    owner: Option<ObjId>,
    compiled: OnceLock<Compiled>,
}

pub struct Modules {
    names: Arc<AppNamesImpl>,
    cache: Arc<CompileCache>,
    compat: CompatMode,
    entries: Vec<Entry>,
    by_name: HashMap<String, u32>,
    ext_by_obj: HashMap<ObjId, Vec<ModuleRef>>,
    layers: HashMap<u32, Vec<ModuleRef>>,
    managers_ok: [OnceLock<()>; KINDS.len()],
}

fn words() -> Vec<(String, String)> {
    let mut w: Vec<(String, String)> = KINDS
        .iter()
        .map(|k| (k.name(Lang::Ru).to_string(), k.name(Lang::En).to_string()))
        .collect();
    for (r, e) in [
        ("ОбщийМодуль", "CommonModule"),
        ("Модуль", "Module"),
        ("МодульОбъекта", "ObjectModule"),
        ("МодульМенеджера", "ManagerModule"),
        ("МодульНабораЗаписей", "RecordSetModule"),
        ("МодульМенеджераЗначения", "ValueManagerModule"),
        ("Команда", "Command"),
        ("МодульКоманды", "CommandModule"),
        ("МодульСеанса", "SessionModule"),
        ("HTTPСервис", "HTTPService"),
        ("WebСервис", "WebService"),
        ("ИнтеграционныйСервис", "IntegrationService"),
        ("ОбщаяКоманда", "CommonCommand"),
        ("ОбщаяФорма", "CommonForm"),
        ("Форма", "Form"),
        ("ХранилищеНастроек", "SettingsStorage"),
        ("КритерийОтбора", "FilterCriterion"),
    ] {
        w.push((r.to_string(), e.to_string()));
    }
    w
}

fn md_kind(k: md_model::ModuleKind) -> Option<ModuleKind> {
    use md_model::ModuleKind as M;
    Some(match k {
        M::ObjectModule => ModuleKind::Object,
        M::ManagerModule => ModuleKind::Manager,
        M::RecordSetModule => ModuleKind::RecordSet,
        M::ValueManagerModule => ModuleKind::ValueManager,
        M::CommandModule => ModuleKind::Command,
        M::SessionModule => ModuleKind::Session,
        M::ManagedApplicationModule => ModuleKind::ManagedApplication,
        M::OrdinaryApplicationModule => ModuleKind::OrdinaryApplication,
        M::ExternalConnectionModule => ModuleKind::ExternalConnection,
        M::FormModule => ModuleKind::Form,
        M::Module => return None,
    })
}

impl Modules {
    pub fn new(names: Arc<AppNamesImpl>, cache: Arc<CompileCache>, compat: CompatMode) -> Modules {
        let words = words();
        let mut entries = Vec::new();
        let mut by_name = HashMap::new();
        for i in 0..names.module_count() {
            let Some(m) = names.module_at(i) else {
                continue;
            };
            let idx = entries.len() as u32;
            by_name.entry(fold_name(&m.name)).or_insert(idx);
            let en: Vec<&str> = m
                .name
                .split('.')
                .enumerate()
                .map(|(position, seg)| {
                    if !matches!(position, 0 | 2 | 4) {
                        return seg;
                    }
                    words
                        .iter()
                        .find(|(r, _)| r == seg)
                        .map_or(seg, |(_, e)| e.as_str())
                })
                .collect();
            by_name.entry(fold_name(&en.join("."))).or_insert(idx);
            entries.push(Entry {
                source: Source::Config(i),
                name: m.name,
                kind: m.kind,
                owner: m.owner,
                compiled: OnceLock::new(),
            });
        }
        Modules {
            names,
            cache,
            compat,
            entries,
            by_name,
            ext_by_obj: HashMap::new(),
            layers: HashMap::new(),
            managers_ok: std::array::from_fn(|_| OnceLock::new()),
        }
    }

    pub fn with_unrestored(mut self, model: &AppModel, paths: &[String]) -> Modules {
        for path in paths {
            let mut parts = path.splitn(3, '.');
            let (Some(kind), Some(name), Some(module)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let (kind, owner, ru) = if kind == "CommonModule" && module == "Module" {
                (
                    ModuleKind::Common(Default::default()),
                    None,
                    format!("ОбщийМодуль.{name}.Модуль"),
                )
            } else {
                let Some(def) = model
                    .objects
                    .iter()
                    .find(|d| d.kind.name(Lang::En) == kind && d.name == name)
                else {
                    continue;
                };
                let (kind, suffix) = match module {
                    "ObjectModule" => (ModuleKind::Object, "МодульОбъекта"),
                    "ManagerModule" => (ModuleKind::Manager, "МодульМенеджера"),
                    "RecordSetModule" => (ModuleKind::RecordSet, "МодульНабораЗаписей"),
                    "ValueManagerModule" => (ModuleKind::ValueManager, "МодульМенеджераЗначения"),
                    _ => continue,
                };
                (
                    kind,
                    Some(def.id),
                    format!("{}.{name}.{suffix}", def.kind.name(Lang::Ru)),
                )
            };
            if self.by_name.contains_key(&fold_name(&ru)) {
                continue;
            }
            let idx = self.entries.len() as u32;
            self.by_name.insert(fold_name(&ru), idx);
            self.by_name.entry(fold_name(path)).or_insert(idx);
            self.entries.push(Entry {
                source: Source::Unrestored,
                name: ru,
                kind,
                owner,
                compiled: OnceLock::new(),
            });
        }
        self
    }

    pub fn with_extensions(mut self, model: &AppModel, facts: &[crate::ExtensionFacts]) -> Modules {
        let mut order: Vec<usize> = (0..facts.len()).collect();
        order.sort_by_key(|&i| match facts.get(i).map(|e| &e.row) {
            Some(Ok(row)) => (
                false,
                row.purpose_code,
                row.scope_code,
                row.order,
                Some(row.id),
                i,
            ),
            _ => (true, 0, 0, 0, None, i),
        });
        for i in order {
            let Some(e) = facts.get(i) else {
                continue;
            };
            if matches!(&e.info, Ok(info) if !info.active) {
                continue;
            }
            let safe = match &e.info {
                Ok(info) if !info.security_profile.is_empty() => {
                    Err(format!("расширение «{}» с профилем безопасности", e.name))
                }
                Ok(info) => Ok(info.safe_mode),
                Err(why) => Err(format!("расширение «{}»: {why}", e.name)),
            };
            self.add_layers(i, e, &safe);
            let Ok(managers) = &e.managers else {
                continue;
            };
            for m in managers.iter().filter(|m| m.borrowed) {
                let Some(kind) =
                    ObjKind::from_en(&m.kind).filter(|k| k.md_kind().as_str() == m.kind)
                else {
                    continue;
                };
                let Some(obj) = model.find(kind, &m.object) else {
                    continue;
                };
                let base = format!(
                    "{}.{}.МодульМенеджера",
                    kind.name(Lang::Ru),
                    model.obj(obj).name
                );
                let at = ModuleRef(self.entries.len() as u32);
                let base_ref = self.module_ref(&base);
                self.entries.push(Entry {
                    source: Source::Extension(Box::new(ExtSource {
                        facts: i,
                        extension: e.name.clone(),
                        base: base.clone(),
                        base_ref,
                        safe: safe.clone(),
                        text: m.text.clone(),
                        methods: OnceLock::new(),
                    })),
                    name: format!("{} {base}", e.name),
                    kind: ModuleKind::Manager,
                    owner: Some(obj),
                    compiled: OnceLock::new(),
                });
                self.ext_by_obj.entry(obj).or_default().push(at);
                if let Some(b) = base_ref {
                    self.layers.entry(b.0).or_default().push(at);
                }
            }
        }
        self
    }

    fn add_layers(
        &mut self,
        i: usize,
        e: &crate::ExtensionFacts,
        safe: &std::result::Result<bool, String>,
    ) {
        let Ok(list) = &e.modules else {
            return;
        };
        for m in list {
            if m.object.is_empty() && !crate::intercepts::intercepts(&m.text) {
                continue;
            }
            let path = if m.object.is_empty() {
                m.module.clone()
            } else {
                format!("{}.{}.{}", m.kind, m.object, m.module)
            };
            let Some(base_ref) = self.module_ref(&path) else {
                continue;
            };
            let Some(base) = self.entry(base_ref) else {
                continue;
            };
            let (base_name, kind, owner) = (base.name.clone(), base.kind, base.owner);
            let at = ModuleRef(self.entries.len() as u32);
            self.entries.push(Entry {
                source: Source::Extension(Box::new(ExtSource {
                    facts: i,
                    extension: e.name.clone(),
                    base: base_name.clone(),
                    base_ref: Some(base_ref),
                    safe: safe.clone(),
                    text: m.text.clone(),
                    methods: OnceLock::new(),
                })),
                name: format!("{} {base_name}", e.name),
                kind,
                owner,
                compiled: OnceLock::new(),
            });
            self.layers.entry(base_ref.0).or_default().push(at);
        }
    }

    pub(crate) fn layer_runs(&self, facts: usize, module: ModuleRef) -> bool {
        self.layers.get(&module.0).is_some_and(|refs| {
            refs.iter().any(|&l| {
                matches!(self.entry(l).map(|e| &e.source), Some(Source::Extension(x)) if x.facts == facts)
            })
        })
    }

    pub(crate) fn layer_base(&self, m: ModuleRef) -> Option<ModuleRef> {
        match &self.entry(m)?.source {
            Source::Extension(x) => x.base_ref,
            Source::Config(_) | Source::Unrestored => None,
        }
    }

    pub(crate) fn extension_modules(&self) -> impl Iterator<Item = ModuleRef> + '_ {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e.source, Source::Extension(_)))
            .map(|(i, _)| ModuleRef(i as u32))
    }

    pub(crate) fn extension_managers(&self, obj: ObjId) -> &[ModuleRef] {
        self.ext_by_obj.get(&obj).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn extension_of(&self, m: ModuleRef) -> Option<(usize, &str)> {
        match &self.entry(m)?.source {
            Source::Extension(x) => Some((x.facts, x.extension.as_str())),
            Source::Config(_) | Source::Unrestored => None,
        }
    }

    pub(crate) fn extension_methods(
        &self,
        m: ModuleRef,
    ) -> std::result::Result<Arc<[ExtMethod]>, String> {
        let e = self
            .entry(m)
            .ok_or_else(|| format!("internal: invalid module reference {}", m.0))?;
        let Source::Extension(x) = &e.source else {
            return Err(format!(
                "internal: {} is not a module of an extension",
                e.name
            ));
        };
        x.methods
            .get_or_init(|| list_methods(&e.name, &x.text))
            .clone()
    }

    pub fn compat(&self) -> CompatMode {
        self.compat
    }

    pub fn names(&self) -> &Arc<AppNamesImpl> {
        &self.names
    }

    pub fn cache(&self) -> &Arc<CompileCache> {
        &self.cache
    }

    pub fn module_ref(&self, name: &str) -> Option<ModuleRef> {
        self.by_name.get(&fold_name(name)).map(|&i| ModuleRef(i))
    }

    fn entry(&self, m: ModuleRef) -> Option<&Entry> {
        self.entries.get(m.0 as usize)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn name_of(&self, m: ModuleRef) -> Option<&str> {
        self.entry(m).map(|e| e.name.as_str())
    }

    pub fn compile_extension_form(
        &self,
        ext_name: &str,
        base_module_name: &str,
        text: &str,
        extra_attrs: &[String],
    ) -> Got {
        let full_name = format!("{ext_name} {base_module_name}");
        let mut methods = HashSet::new();
        if let Some(b) = self.module_ref(base_module_name)
            && let Ok(base) = self.compiled(b)
        {
            methods.extend(base.methods.iter().map(|m| m.name.folded.to_string()));
        }
        let attr_set: HashSet<String> = extra_attrs.iter().map(|a| fold_name(a)).collect();
        let mut sorted: Vec<&String> = methods.iter().collect();
        sorted.sort();
        let mut sorted_attrs: Vec<&String> = attr_set.iter().collect();
        sorted_attrs.sort();
        let mut digest = Sha256::new();
        digest.update(text.as_bytes());
        for m in sorted {
            digest.update([0]);
            digest.update(m.as_bytes());
        }
        digest.update([1]);
        for a in sorted_attrs {
            digest.update([0]);
            digest.update(a.as_bytes());
        }
        let hash: [u8; 32] = digest.finalize().into();
        let ctx = ExecContext::Server;
        let key = Key {
            text: hash,
            names: self.names.fingerprint(),
            module: full_name.clone(),
            kind: kind_bytes(ModuleKind::Form),
            context: ctx,
            compat: self.compat,
        };
        self.cache
            .get_or_compile(key, || {
                let unprefixed = Unprefixed {
                    names: &self.names,
                    base: base_module_name,
                    methods: &methods,
                    extra_attrs: &attr_set,
                };
                let o = CompileOptions {
                    module_name: &full_name,
                    kind: ModuleKind::Form,
                    context: ctx,
                    compat: self.compat,
                    catalog: platform_catalog::catalog(),
                    app: &unprefixed,
                    extension: Some(ext_name),
                };
                let src = SourceText::from_module_utf8(&full_name, text.as_bytes());
                compile(&src, &o)
            })
            .map_err(ModuleError::Compile)
    }

    pub fn compiled(&self, m: ModuleRef) -> Got {
        let e = self.entry(m).ok_or(ModuleError::InvalidRef(m))?;
        if let Source::Unrestored = &e.source {
            return Err(ModuleError::Unrestored(e.name.clone()));
        }
        e.compiled
            .get_or_init(|| self.compile_entry(e))
            .clone()
            .map_err(ModuleError::Compile)
    }

    fn compile_entry(&self, e: &Entry) -> Compiled {
        let (text, extension) = match &e.source {
            Source::Config(at) => (self.names.module_at(*at).map_or(&[][..], |s| s.text), None),
            Source::Unrestored => (&[][..], None),
            Source::Extension(x) => (x.text.as_bytes(), Some(&**x)),
        };
        let mut methods = HashSet::new();
        if let Some(b) = extension.and_then(|x| x.base_ref) {
            if let Ok(base) = self.compiled(b) {
                methods.extend(base.methods.iter().map(|m| m.name.folded.to_string()));
            }
        }
        let mut sorted: Vec<&String> = methods.iter().collect();
        sorted.sort();
        let mut digest = Sha256::new();
        digest.update(text);
        for m in sorted {
            digest.update([0]);
            digest.update(m.as_bytes());
        }
        let hash: [u8; 32] = digest.finalize().into();
        let ctx = ExecContext::Server;
        let key = Key {
            text: hash,
            names: self.names.fingerprint(),
            module: e.name.clone(),
            kind: kind_bytes(e.kind),
            context: ctx,
            compat: self.compat,
        };
        self.cache.get_or_compile(key, || {
            let empty_attrs = HashSet::new();
            let unprefixed = extension.map(|x| Unprefixed {
                names: &self.names,
                base: &x.base,
                methods: &methods,
                extra_attrs: &empty_attrs,
            });
            let app: &dyn AppNames = match &unprefixed {
                Some(u) => u,
                None => &*self.names,
            };
            let o = CompileOptions {
                module_name: &e.name,
                kind: e.kind,
                context: ctx,
                compat: self.compat,
                catalog: platform_catalog::catalog(),
                app,
                extension: extension.map(|x| x.extension.as_str()),
            };
            let src = SourceText::from_module_utf8(&e.name, text);
            compile(&src, &o)
        })
    }

    pub fn compiled_or_fatal(
        &self,
        m: ModuleRef,
        lang: Lang,
    ) -> Result<Arc<CompiledModule>, Exception> {
        match self.compiled(m) {
            Ok(c) => Ok(c),
            Err(ModuleError::Compile(err)) => match self.entry(m) {
                Some(e) => Err(bsl_vm::module_init_error(&e.name, &err, lang)),
                None => Err(invalid_ref(m)),
            },
            Err(ModuleError::InvalidRef(r)) => Err(invalid_ref(r)),
            Err(ModuleError::Unrestored(name)) => Err(internal_error(unrestored_text(&name))),
        }
    }

    pub fn instance(
        &self,
        ex: &mut Execution,
        m: ModuleRef,
    ) -> Result<ModuleInstanceRef, Exception> {
        self.instance_with(ex, m, ModuleContext::None)
    }

    pub fn instance_with(
        &self,
        ex: &mut Execution,
        m: ModuleRef,
        ctx: ModuleContext,
    ) -> Result<ModuleInstanceRef, Exception> {
        if let Some(Entry {
            source: Source::Unrestored,
            name,
            ..
        }) = self.entry(m)
        {
            return Err(ex.error(unrestored_refusal(name)));
        }
        let c = self.compiled_or_fatal(m, ex.lang())?;
        let copy = same_context(&ctx);
        let inst = ex.instantiate(&c, ctx)?;
        self.attach_layers(ex, m, &inst, &copy)?;
        Ok(inst)
    }

    pub fn form_hooks(
        &self,
        module_name: &str,
        base: &bsl_compiler::CompiledModule,
        layers: &[(&str, &str, &bsl_compiler::CompiledModule, bool)],
    ) -> std::result::Result<Vec<(u32, Interceptor)>, String> {
        let text = match self
            .module_ref(module_name)
            .and_then(|m| self.entry(m))
            .map(|e| &e.source)
        {
            Some(Source::Config(at)) => self.names.module_at(*at).map_or(&[][..], |s| s.text),
            _ => &[][..],
        };
        let text = String::from_utf8_lossy(text);
        let mut hooks: Vec<(u32, Interceptor)> = Vec::new();
        for (at, &(extension, ext_text, module, safe)) in layers.iter().enumerate() {
            if safe {
                continue;
            }
            let before = hooks.len();
            let mut note = |why: String| {
                eprintln!("yellowcode: {module_name}: {why}: not called, as in 1C");
                Ok(())
            };
            hooks_of(
                base,
                &text,
                (extension, ext_text, module),
                at,
                &mut hooks,
                &mut note,
            )?;
            let mut added = hooks.split_off(before);
            let same: Vec<u32> = added.iter().map(|(_, x)| x.method).collect();
            added.retain(|(m, x)| {
                x.kind != InterceptKind::Replace
                    || !hooks
                        .iter()
                        .any(|(n, y)| n == m && y.kind == InterceptKind::Replace)
            });
            for (k, code) in (0u32..).zip(module.methods.iter()) {
                if let Some(Intercept::ChangeAndValidate(target)) = &code.intercept
                    && base.method(target).is_some()
                    && !added.iter().any(|(_, x)| x.method == k)
                {
                    let why = if same.contains(&k) {
                        "метод уже изменён расширением, применённым раньше"
                    } else {
                        "изменяется другой текст метода, чем в модуле"
                    };
                    eprintln!(
                        "yellowcode: {module_name}: расширение «{extension}», &ИзменениеИКонтроль(\"{target}\"): {why}: not called, as in 1C"
                    );
                }
            }
            hooks.append(&mut added);
        }
        Ok(hooks)
    }

    pub(crate) fn attach_layers(
        &self,
        ex: &mut Execution,
        m: ModuleRef,
        inst: &ModuleInstanceRef,
        ctx: &ModuleContext,
    ) -> Result<(), Exception> {
        let Some(refs) = self.layers.get(&m.0) else {
            return Ok(());
        };
        let base_text = match self.entry(m).map(|e| &e.source) {
            Some(Source::Config(at)) => self.names.module_at(*at).map_or(&[][..], |s| s.text),
            _ => &[][..],
        };
        let base_text = String::from_utf8_lossy(base_text);
        let mut layers = Vec::with_capacity(refs.len());
        let mut hooks = Vec::new();
        for &l in refs {
            let Some(Entry {
                source: Source::Extension(x),
                ..
            }) = self.entry(l)
            else {
                continue;
            };
            let safe = match &x.safe {
                Ok(safe) => *safe,
                Err(why) => return Err(self.layer_refusal(ex, m, why)),
            };
            let compiled = match self.compiled(l) {
                Ok(c) => c,
                Err(ModuleError::Compile(err)) => {
                    let name = self.name_of(l).unwrap_or("");
                    let why = format!(
                        "модуль расширения «{}» не компилируется: {}",
                        x.extension,
                        err.cause_text(name, ex.lang())
                    );
                    return Err(self.layer_refusal(ex, m, &why));
                }
                Err(ModuleError::InvalidRef(r)) => return Err(invalid_ref(r)),
                Err(ModuleError::Unrestored(name)) => {
                    return Err(ex.error(unrestored_refusal(&name)));
                }
            };
            hooks_of(
                inst.module(),
                &base_text,
                (&x.extension, &x.text, &compiled),
                layers.len(),
                &mut hooks,
                &mut Err,
            )
            .map_err(|why| self.layer_refusal(ex, m, &why))?;
            let li = ex.instantiate(&compiled, same_context(ctx))?;
            layers.push(Layer { inst: li, safe });
        }
        if layers.is_empty() {
            return Ok(());
        }
        inst.attach_layers(layers, &hooks)
            .map_err(|e| self.layer_refusal(ex, m, &e.to_string()))
    }

    fn layer_refusal(&self, ex: &mut Execution, m: ModuleRef, why: &str) -> Exception {
        let module = self.name_of(m).unwrap_or("");
        ex.error(bsl_vm::HostError::not_implemented(
            "Перехват расширения",
            &format!("{module}: {why}"),
        ))
    }

    pub(crate) fn manager_of(&self, m: ModuleRef) -> Option<ObjId> {
        self.entry(m)
            .filter(|e| e.kind == ModuleKind::Manager)
            .and_then(|e| e.owner)
    }

    pub fn compile_managers(
        &self,
        model: &AppModel,
        kind: ObjKind,
        lang: Lang,
    ) -> Result<(), Exception> {
        let done = self.managers_ok.get(kind.index());
        if done.is_some_and(|d| d.get().is_some()) {
            return Ok(());
        }
        for (i, e) in self.entries.iter().enumerate() {
            let of_kind = e.owner.is_some_and(|o| model.obj(o).kind == kind);
            if e.kind == ModuleKind::Manager && of_kind && matches!(e.source, Source::Config(_)) {
                self.compiled_or_fatal(ModuleRef(i as u32), lang)?;
            }
        }
        if let Some(d) = done {
            let _ = d.set(());
        }
        Ok(())
    }

    pub(crate) fn initialize_globals(&self, lang: Lang) -> Result<(), Exception> {
        let mut exports = HashSet::new();
        for module in self.global_modules(ExecContext::Server) {
            let compiled = self.compiled_or_fatal(module, lang)?;
            for method in compiled.methods.iter().filter(|method| method.export) {
                if !exports.insert(method.name.clone()) {
                    return Err(duplicate_global_export(&method.name.name, lang));
                }
            }
        }
        Ok(())
    }

    pub fn global_modules(&self, ctx: ExecContext) -> Vec<ModuleRef> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                matches!(e.kind, ModuleKind::Common(f) if f.global
                && match ctx {
                    ExecContext::Server => f.server,
                    ExecContext::ExternalConnection => f.server && f.external_connection,
                    _ => false,
                })
            })
            .map(|(i, _)| ModuleRef(i as u32))
            .collect()
    }

    pub fn session_module(&self) -> Option<ModuleRef> {
        self.entries
            .iter()
            .position(|e| e.kind == ModuleKind::Session)
            .map(|i| ModuleRef(i as u32))
    }

    pub fn of_object(&self, obj: ObjId, kind: md_model::ModuleKind) -> Option<ModuleRef> {
        let want = md_kind(kind)?;
        self.entries
            .iter()
            .position(|e| {
                e.owner == Some(obj)
                    && e.kind == want
                    && matches!(e.source, Source::Config(_) | Source::Unrestored)
            })
            .map(|i| ModuleRef(i as u32))
    }

    pub fn record_set_module(&self, obj: ObjId) -> Option<ModuleRef> {
        let m = self.of_object(obj, md_model::ModuleKind::RecordSetModule)?;
        let text = match self.entry(m).map(|e| &e.source) {
            Some(Source::Config(at)) => self.names.module_at(*at).map_or(&[][..], |s| s.text),
            _ => return Some(m),
        };
        let text = String::from_utf8_lossy(text);
        let blank = text.trim_start_matches('\u{feff}').trim().is_empty();
        (!blank).then_some(m)
    }
}

fn duplicate_global_export(name: &str, lang: Lang) -> Exception {
    use bsl_vm::{Category, CategorySet, ErrorInfo, FatalError, FatalKind};
    use platform_catalog::messages;

    const LIBRARY_INIT: &str = "backbas:IDS_ERR_BSL_LIBRARY_INIT";
    const DUPLICATE: &str = "IDS_STX_PROC_DEFINED";
    let text = messages::text_key(LIBRARY_INIT, lang).unwrap_or(LIBRARY_INIT);
    let description = messages::render(DUPLICATE, Some(name), lang)
        .unwrap_or_else(|| format!("{DUPLICATE} ({name})"));
    let cause = ErrorInfo::new(
        description.into(),
        CategorySet::default().with(Category::AllErrors),
    );
    Exception::Fatal(std::rc::Rc::new(FatalError {
        kind: FatalKind::ModuleInit,
        text: text.to_owned(),
        cause: Some(std::rc::Rc::new(cause)),
    }))
}

pub(crate) fn unrestored_refusal(name: &str) -> bsl_vm::HostError {
    let mut e = bsl_vm::HostError::not_implemented(name, "");
    e.msg = bsl_vm::HostError::text(
        &unrestored_text(name),
        &format!("Not implemented in the replica ({name}: the text of the module is not restored from its image)"),
    )
    .msg;
    e
}

fn unrestored_text(name: &str) -> String {
    format!("Не реализовано в реплике ({name}: текст модуля не восстановлен из образа)")
}

fn invalid_ref(m: ModuleRef) -> Exception {
    internal_error(format!("internal: invalid module reference {}", m.0))
}

pub(crate) fn internal_error(text: String) -> Exception {
    Exception::Fatal(std::rc::Rc::new(bsl_vm::FatalError {
        kind: bsl_vm::FatalKind::Internal,
        text,
        cause: None,
    }))
}

pub(crate) fn same_context(ctx: &ModuleContext) -> ModuleContext {
    match ctx {
        ModuleContext::None => ModuleContext::None,
        ModuleContext::Object(o) => ModuleContext::Object(o.clone()),
        ModuleContext::Form(o) => ModuleContext::Form(o.clone()),
    }
}
