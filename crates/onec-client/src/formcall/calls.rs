use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::code::Code;
use super::index::{CallKind, is_this};
use super::{ServerMethod, is_ident_char};
use crate::modules::{ModuleDef, ModuleId, ModuleKind};

#[derive(Debug, Clone, Default)]
pub(crate) struct CommonTexts {
    texts: HashMap<String, Result<Arc<Code>, String>>,
}

pub(crate) type Fetch<'f> = dyn FnMut(&ModuleId) -> Result<String, String> + 'f;

pub(crate) struct Commons<'c, 'f> {
    pub(crate) defs: &'c [ModuleDef],
    pub(crate) texts: &'c mut CommonTexts,
    pub(crate) fetch: &'c mut Fetch<'f>,
    pub(crate) warnings: Vec<String>,
    by_code: HashMap<String, Common<'c>>,
    globals: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone)]
struct Common<'c> {
    code: String,
    def: &'c ModuleDef,
}

impl<'c, 'f> Commons<'c, 'f> {
    pub(crate) fn new(
        defs: &'c [ModuleDef],
        texts: &'c mut CommonTexts,
        fetch: &'c mut Fetch<'f>,
    ) -> Commons<'c, 'f> {
        let mut by_code = HashMap::with_capacity(defs.len());
        for def in defs {
            if matches!(
                def.kind,
                ModuleKind::Client | ModuleKind::Server | ModuleKind::Global
            ) && let Some(code) = module_code(def)
            {
                by_code
                    .entry(code.to_lowercase())
                    .or_insert(Common { code, def });
            }
        }
        Commons {
            defs,
            texts,
            fetch,
            warnings: Vec::new(),
            by_code,
            globals: None,
        }
    }

    fn text(&mut self, key: &str, code: &str, def: &ModuleDef) -> Option<Arc<Code>> {
        if !self.texts.texts.contains_key(key) {
            let read = (self.fetch)(&def.id).map(|t| Arc::new(Code::of(&t)));
            if let Err(e) = &read {
                self.warnings
                    .push(format!("the client common module {code} was not read: {e}"));
            }
            self.texts.texts.insert(key.to_string(), read);
        }
        self.texts.texts.get(key)?.as_ref().ok().cloned()
    }

    fn text_of(&mut self, key: &str) -> Option<Arc<Code>> {
        if let Some(read) = self.texts.texts.get(key) {
            return read.as_ref().ok().cloned();
        }
        let Common { code, def } = self.by_code.get(key)?.clone();
        self.text(key, &code, def)
    }

    fn global_of(&mut self, folded: &str) -> Option<String> {
        if self.globals.is_none() {
            let mut globals = HashMap::new();
            for def in self.defs.iter().filter(|m| m.kind == ModuleKind::Global) {
                let Some(code) = module_code(def) else {
                    continue;
                };
                let key = code.to_lowercase();
                if let Some(text) = self.text(&key, &code, def) {
                    for name in text.index().names() {
                        globals
                            .entry(name.to_string())
                            .or_insert_with(|| key.clone());
                    }
                }
            }
            self.globals = Some(globals);
        }
        self.globals.as_ref()?.get(folded).cloned()
    }
}

fn module_code(m: &ModuleDef) -> Option<String> {
    if let Some(c) = &m.code {
        return Some(c.clone());
    }
    let rest = m.name.as_deref()?.split_once('.')?.1;
    let (code, _) = rest.rsplit_once('.')?;
    (!code.is_empty()).then(|| code.to_string())
}

fn first_word(s: &str) -> Option<&str> {
    let s = &s[s.find(is_ident_char)?..];
    Some(&s[..s.find(|c| !is_ident_char(c)).unwrap_or(s.len())])
}

fn offset(text: &str, part: &str) -> usize {
    (part.as_ptr() as usize).saturating_sub(text.as_ptr() as usize)
}

struct Walk<'w, 'c, 'f> {
    methods: HashMap<String, &'w ServerMethod>,
    commons: Option<&'w mut Commons<'c, 'f>>,
    seen: HashMap<String, HashSet<usize>>,
    calls: Vec<String>,
    called: HashSet<String>,
}

type Ctx<'a> = Option<&'a str>;

impl<'w> Walk<'w, '_, '_> {
    fn call(&mut self, c: String) {
        if self.called.insert(c.to_lowercase()) {
            self.calls.push(c);
        }
    }

    fn name(&mut self, ctx: Ctx, code: &Code, folded: &str) {
        if ctx.is_none()
            && let Some(m) = self.methods.get(folded)
        {
            let n = m.name.clone();
            self.call(n);
            return;
        }
        if code.index().proc(folded).is_some() {
            self.procedure(ctx, code, folded);
            return;
        }
        if let Some(commons) = self.commons.as_deref_mut()
            && let Some(g) = commons.global_of(folded)
            && let Some(code) = commons.text_of(&g)
        {
            self.procedure(Some(&g), &code, folded);
        }
    }

    fn module_call(&mut self, module: &str, folded: &str, name: &str) {
        let Some(commons) = self.commons.as_deref_mut() else {
            return;
        };
        let Some(common) = commons.by_code.get(module) else {
            return;
        };
        if common.def.kind == ModuleKind::Server {
            let call = format!("{}.{name}", common.code);
            self.call(call);
        } else if let Some(code) = commons.text_of(module) {
            self.procedure(Some(module), &code, folded);
        }
    }

    fn procedure(&mut self, ctx: Ctx, code: &Code, folded: &str) {
        let index = code.index();
        let Some(proc) = index.proc(folded) else {
            return;
        };
        let key = ctx.unwrap_or_default();
        let new = match self.seen.get_mut(key) {
            Some(seen) => seen.insert(proc),
            None => self
                .seen
                .insert(key.to_string(), HashSet::from([proc]))
                .is_none(),
        };
        if new && let Some((from, to)) = index.body(proc) {
            self.body(ctx, code, from, to);
        }
    }

    fn body(&mut self, ctx: Ctx, code: &Code, from: usize, to: usize) {
        let calls = &code.index().calls;
        let start = calls.partition_point(|c| c.at < from);
        for c in calls[start..].iter().take_while(|c| c.at < to) {
            if c.open >= to {
                continue;
            }
            match &c.kind {
                CallKind::Own(name) => self.name(ctx, code, name),
                CallKind::Of(module, name) => {
                    self.module_call(module, name, &code.text[c.at..c.at + c.len])
                }
                CallKind::Notify => self.notify(ctx, code, c.open, to),
                CallKind::Idle => {
                    if let Some((name, _)) = literal_arg(code, c.open + 1, to) {
                        self.name(ctx, code, &name.to_lowercase());
                    }
                }
                CallKind::Nameless => {}
            }
        }
    }

    fn notify(&mut self, ctx: Ctx, code: &Code, open: usize, to: usize) {
        let Some((name, after)) = literal_arg(code, open + 1, to) else {
            return;
        };
        let rest = code.text[after..to].trim_start();
        let Some(rest) = rest.strip_prefix(',') else {
            return;
        };
        let Some(owner) = first_word(rest) else {
            return;
        };
        if !rest.trim_start().starts_with(owner) {
            return;
        }
        let (owner, name) = (owner.to_lowercase(), name.to_lowercase());
        if is_this(&owner) {
            self.name(ctx, code, &name);
        } else if let Some(commons) = self.commons.as_deref_mut()
            && commons
                .by_code
                .get(&owner)
                .is_some_and(|m| m.def.kind != ModuleKind::Server)
            && let Some(code) = commons.text_of(&owner)
        {
            self.procedure(Some(&owner), &code, &name);
        }
    }
}

fn literal_arg(code: &Code, from: usize, to: usize) -> Option<(String, usize)> {
    let rest = code.text.get(from..to)?;
    let at = from + (rest.len() - rest.trim_start().len());
    let name = code.string_at(at)?.trim().to_string();
    (!name.is_empty()).then_some((name, at + 2))
}

pub(super) fn calls_in(
    form: &Code,
    from: usize,
    to: usize,
    methods: &[ServerMethod],
    commons: Option<&mut Commons>,
) -> Vec<String> {
    let mut walk = Walk {
        methods: methods.iter().map(|m| (m.name.to_lowercase(), m)).collect(),
        commons,
        seen: HashMap::new(),
        calls: Vec::new(),
        called: HashSet::new(),
    };
    walk.body(None, form, from, to);
    walk.calls
}

pub(super) fn calls_of(
    form: &Code,
    body: &str,
    methods: &[ServerMethod],
    commons: Option<&mut Commons>,
) -> Vec<String> {
    let from = offset(&form.text, body);
    calls_in(form, from, from + body.len(), methods, commons)
}
