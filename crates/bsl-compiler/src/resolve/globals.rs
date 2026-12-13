use super::{Arity, GlobalLookup};
use crate::app::{AppNames, ContextValue};
use crate::compat;
use crate::ir::{Callee, GlobalRef, Place};
use crate::options::{CompileOptions, ModuleKind};
use crate::sym::Sym;
use bsl_prim::CompatMode;
use bsl_syntax::ExecContext;
use bsl_syntax::ast::Ident;
use platform_catalog::{Avail, Catalog, Context, GlobalMethod, TypeIdx, TypeKind};

const OBSERVED_8327_BUILD: &str = "8.3.27.1859";

pub(crate) fn platform_context(ctx: ExecContext) -> Context {
    match ctx {
        ExecContext::Server => Context::Server,
        ExecContext::ThinClient => Context::ThinClient,
        ExecContext::WebClient => Context::WebClient,
        ExecContext::MobileClient => Context::MobileClient,
        ExecContext::ThickClientManaged | ExecContext::ThickClientOrdinary => Context::ThickClient,
        ExecContext::ExternalConnection => Context::ExternalConnection,
        ExecContext::MobileAppClient => Context::MobileAppClient,
        ExecContext::MobileAppServer => Context::MobileAppServer,
        ExecContext::MobileStandaloneServer => Context::MobileStandaloneServer,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Platform<'a> {
    pub catalog: &'a Catalog,
    pub ctx: ExecContext,
    pub compat: CompatMode,
}

impl<'a> Platform<'a> {
    pub(crate) fn new(o: &CompileOptions<'a>) -> Platform<'a> {
        Platform {
            catalog: o.catalog,
            ctx: o.context,
            compat: o.compat,
        }
    }

    pub(crate) fn on_server(self) -> bool {
        self.ctx == ExecContext::Server
    }

    pub(crate) fn observed_server(self) -> bool {
        self.on_server()
            && (self.catalog.platform() != OBSERVED_8327_BUILD
                || self.compat == CompatMode::DontUse)
    }

    fn available(self, a: Avail) -> bool {
        a.has(platform_context(self.ctx))
    }

    pub(crate) fn property(self, name: &str) -> Option<u16> {
        let i = self.catalog.find_global_property_idx(name)?;
        let p = self.catalog.global_properties().get(usize::from(i))?;
        (!p.name_ru.contains('<') && self.available(p.avail)).then_some(i)
    }

    pub(crate) fn system_enum(self, name: &str) -> Option<TypeIdx> {
        self.catalog.find_types(name).iter().copied().find(|&t| {
            let info = self.catalog.type_info(t);
            if self.observed_server() {
                match info.server_compile {
                    Some(s) => s.global_value,
                    None => info.kind == TypeKind::Enum && info.enum_global,
                }
            } else if self.on_server() {
                info.kind == TypeKind::Enum && info.enum_global
            } else {
                info.kind == TypeKind::Enum && (info.enum_global || self.available(info.avail))
            }
        })
    }

    pub(crate) fn method(self, name: &str) -> Option<(u16, &'a GlobalMethod)> {
        let i = self.catalog.find_global_method_idx(name)?;
        let g = self.catalog.global_methods().get(usize::from(i))?;
        let known = if self.observed_server() {
            g.server_known
        } else if self.on_server() {
            self.available(g.info.avail)
        } else {
            (g.builtin && g.server_known) || self.available(g.info.avail)
        };
        (known && !compat::hides(self.compat, g)).then_some((i, g))
    }

    pub(crate) fn method_name_clashes(self, name: &str) -> bool {
        self.method(name)
            .is_some_and(|(_, g)| g.server_known || !g.info.avail.has(Context::Server))
    }

    pub(crate) fn new_type(self, name: &str) -> Option<TypeIdx> {
        self.catalog.find_types(name).iter().copied().find(|&t| {
            let info = self.catalog.type_info(t);
            if self.observed_server() {
                info.server_compile
                    .map_or(info.presentation_ru.is_some(), |s| s.type_known)
            } else if self.on_server() {
                info.presentation_ru.is_some()
            } else {
                self.available(info.avail)
            }
        })
    }
}

fn this_module_here(ctx: ExecContext) -> bool {
    matches!(
        ctx,
        ExecContext::ThinClient | ExecContext::WebClient | ExecContext::ThickClientManaged
    )
}

pub(crate) struct Globals<'a> {
    app: &'a dyn AppNames,
    module: &'a str,
    kind: ModuleKind,
    platform: Platform<'a>,
}

impl<'a> Globals<'a> {
    pub(crate) fn new(o: &CompileOptions<'a>) -> Globals<'a> {
        Globals {
            app: o.app,
            module: o.module_name,
            kind: o.kind,
            platform: Platform::new(o),
        }
    }
}

impl Globals<'_> {
    fn value_in(&mut self, id: &Ident, sym: &Sym, with_context: bool) -> Option<Place> {
        let name = id.name.as_str();
        match self
            .app
            .context_value(self.module, name)
            .filter(|_| with_context)
        {
            Some(ContextValue::Module(g)) if this_module_here(self.platform.ctx) => {
                return Some(Place::Global(GlobalRef::App(g)));
            }
            Some(ContextValue::Module(_)) => {}
            Some(ContextValue::ThisObject)
                if self.kind == ModuleKind::Command && !self.platform.ctx.is_client() => {}
            Some(_) => return Some(Place::Context(sym.clone())),
            None => {}
        }
        let global = if let Some(g) = self.app.global_value(name, self.platform.ctx) {
            GlobalRef::App(g)
        } else if let Some(variable) = self.app.application_variable(name, self.platform.ctx) {
            GlobalRef::ApplicationVariable(variable)
        } else if let Some(i) = self.platform.property(name) {
            GlobalRef::PlatformProperty(i)
        } else {
            GlobalRef::SystemEnum(self.platform.system_enum(name)?)
        };
        Some(Place::Global(global))
    }
}

impl GlobalLookup for Globals<'_> {
    fn value(&mut self, id: &Ident, sym: &Sym) -> Option<Place> {
        self.value_in(id, sym, true)
    }

    fn value_without_context(&mut self, id: &Ident, sym: &Sym) -> Option<Place> {
        self.value_in(id, sym, false)
    }

    fn method_name_taken(&mut self, id: &Ident, with_context: bool) -> bool {
        let name = id.name.as_str();
        let global_module = matches!(self.kind, ModuleKind::Common(f) if f.global);
        self.platform.method_name_clashes(name)
            || (!global_module && self.app.global_method(name, self.platform.ctx).is_some())
            || (with_context && self.app.context_method(self.module, name))
    }

    fn method(&mut self, id: &Ident, sym: &Sym) -> Option<(Callee, Arity)> {
        let name = id.name.as_str();
        if self.app.context_method(self.module, name) {
            return Some((Callee::Context(sym.clone()), Arity::UNCHECKED));
        }
        if let Some(sig) = self.app.global_method(name, self.platform.ctx) {
            let arity = Arity::of_app(&sig);
            return Some((Callee::App(sig), arity));
        }
        let (i, g) = self.platform.method(name)?;
        Some((Callee::Platform(i), Arity::of_platform(g)))
    }
}
