use std::collections::HashMap;
use std::sync::Arc;

use super::code::Code;
use super::{ServerMethod, body_of, find_method, words};
use crate::modules::{ModuleDef, ModuleId, ModuleKind};
use crate::write::same_name;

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
}

impl<'c, 'f> Commons<'c, 'f> {
    pub(crate) fn new(
        defs: &'c [ModuleDef],
        texts: &'c mut CommonTexts,
        fetch: &'c mut Fetch<'f>,
    ) -> Commons<'c, 'f> {
        Commons {
            defs,
            texts,
            fetch,
            warnings: Vec::new(),
        }
    }

    fn module(&self, name: &str) -> Option<(String, &'c ModuleDef)> {
        self.defs.iter().find_map(|m| {
            if !matches!(
                m.kind,
                ModuleKind::Client | ModuleKind::Server | ModuleKind::Global
            ) {
                return None;
            }
            let code = module_code(m)?;
            same_name(&code, name).then_some((code, m))
        })
    }

    fn text(&mut self, code: &str, def: &ModuleDef) -> Option<Arc<Code>> {
        let key = code.to_lowercase();
        if !self.texts.texts.contains_key(&key) {
            let read = (self.fetch)(&def.id).map(|t| Arc::new(Code::of(&t)));
            if let Err(e) = &read {
                self.warnings
                    .push(format!("the client common module {code} was not read: {e}"));
            }
            self.texts.texts.insert(key.clone(), read);
        }
        self.texts.texts.get(&key)?.as_ref().ok().cloned()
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

fn is_this(w: &str) -> bool {
    matches!(w, "этаформа" | "этотобъект" | "thisform" | "thisobject")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Ctx {
    Form,
    Module(String),
}

impl Ctx {
    fn key(&self) -> String {
        match self {
            Ctx::Form => String::new(),
            Ctx::Module(m) => m.to_lowercase(),
        }
    }
}

pub(super) fn defined_names(code: &str) -> Vec<String> {
    let w = words(code);
    let starts = ["процедура", "procedure", "функция", "function"];
    w.iter()
        .zip(w.iter().skip(1))
        .filter(|((_, k), _)| starts.contains(&k.to_lowercase().as_str()))
        .map(|(_, (_, n))| n.to_lowercase())
        .collect()
}

fn last_word(s: &str) -> Option<&str> {
    let s = s.trim_end();
    let start = s
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
        .last()
        .map(|(i, _)| i)?;
    Some(&s[start..])
}

fn offset(text: &str, part: &str) -> usize {
    (part.as_ptr() as usize).saturating_sub(text.as_ptr() as usize)
}

struct Walk<'w, 'c, 'f> {
    form: Arc<Code>,
    methods: &'w [ServerMethod],
    commons: Option<&'w mut Commons<'c, 'f>>,
    defined: HashMap<String, Vec<String>>,
    globals: Option<Vec<(String, Vec<String>)>>,
    seen: Vec<(String, String)>,
    calls: Vec<String>,
}

impl Walk<'_, '_, '_> {
    fn call(&mut self, c: String) {
        if !self.calls.iter().any(|x| same_name(x, &c)) {
            self.calls.push(c);
        }
    }

    fn code_of(&mut self, ctx: &Ctx) -> Option<Arc<Code>> {
        match ctx {
            Ctx::Form => Some(self.form.clone()),
            Ctx::Module(m) => {
                let commons = self.commons.as_deref_mut()?;
                let (code, def) = commons.module(m)?;
                commons.text(&code, def)
            }
        }
    }

    fn defines(&mut self, ctx: &Ctx, text: &str, name: &str) -> bool {
        self.defined
            .entry(ctx.key())
            .or_insert_with(|| defined_names(text))
            .contains(&name.to_lowercase())
    }

    fn global_of(&mut self, name: &str) -> Option<String> {
        if self.globals.is_none() {
            let mut globals = Vec::new();
            if let Some(commons) = self.commons.as_deref_mut() {
                let defs: Vec<(String, &ModuleDef)> = commons
                    .defs
                    .iter()
                    .filter(|m| m.kind == ModuleKind::Global)
                    .filter_map(|m| Some((module_code(m)?, m)))
                    .collect();
                for (code, def) in defs {
                    if let Some(text) = commons.text(&code, def) {
                        globals.push((code, defined_names(&text.text)));
                    }
                }
            }
            self.globals = Some(globals);
        }
        let key = name.to_lowercase();
        self.globals
            .as_ref()?
            .iter()
            .find(|(_, names)| names.contains(&key))
            .map(|(code, _)| code.clone())
    }

    fn name(&mut self, ctx: &Ctx, name: &str) {
        if *ctx == Ctx::Form
            && let Some(m) = find_method(self.methods, name)
        {
            let n = m.name.clone();
            self.call(n);
            return;
        }
        let Some(code) = self.code_of(ctx) else {
            return;
        };
        if self.defines(ctx, &code.text, name) {
            self.procedure(ctx, name);
            return;
        }
        if let Some(g) = self.global_of(name) {
            self.procedure(&Ctx::Module(g), name);
        }
    }

    fn module_call(&mut self, module: &str, name: &str) {
        let Some((code, def)) = self.commons.as_deref().and_then(|c| c.module(module)) else {
            return;
        };
        if def.kind == ModuleKind::Server {
            self.call(format!("{code}.{name}"));
        } else {
            self.procedure(&Ctx::Module(code), name);
        }
    }

    fn procedure(&mut self, ctx: &Ctx, name: &str) {
        let key = (ctx.key(), name.to_lowercase());
        if self.seen.contains(&key) {
            return;
        }
        self.seen.push(key);
        let Some(code) = self.code_of(ctx) else {
            return;
        };
        if let Some(b) = body_of(&code.text, name) {
            let from = offset(&code.text, b);
            self.body(ctx, &code, from, from + b.len());
        }
    }

    fn body(&mut self, ctx: &Ctx, code: &Code, from: usize, to: usize) {
        let text = &code.text;
        for (at, w) in words(&text[from..to]) {
            let at = from + at;
            let after = text[at + w.len()..to].trim_start();
            if !after.starts_with('(') {
                continue;
            }
            let open = to - after.len();
            let before = text[..at].trim_end();
            let folded = w.to_lowercase();
            let prev = last_word(before).map(str::to_lowercase);
            if matches!(folded.as_str(), "описаниеоповещения" | "notifydescription")
                && matches!(prev.as_deref(), Some("новый" | "new"))
            {
                self.notify(ctx, code, open, to);
                continue;
            }
            if let Some(q) = before.strip_suffix('.') {
                let Some(q) = last_word(q) else {
                    continue;
                };
                if is_this(&q.to_lowercase()) {
                    self.name(ctx, w);
                } else {
                    self.module_call(q, w);
                }
                continue;
            }
            if matches!(
                folded.as_str(),
                "подключитьобработчикожидания" | "attachidlehandler"
            ) {
                if let Some((name, _)) = literal_arg(code, open + 1, to) {
                    self.name(ctx, &name);
                }
                continue;
            }
            self.name(ctx, w);
        }
    }

    fn notify(&mut self, ctx: &Ctx, code: &Code, open: usize, to: usize) {
        let Some((name, after)) = literal_arg(code, open + 1, to) else {
            return;
        };
        let rest = code.text[after..to].trim_start();
        let Some(rest) = rest.strip_prefix(',') else {
            return;
        };
        let Some((_, owner)) = words(rest).first().copied() else {
            return;
        };
        if !rest.trim_start().starts_with(owner) {
            return;
        }
        if is_this(&owner.to_lowercase()) {
            self.name(ctx, &name);
        } else if let Some((m, def)) = self.commons.as_deref().and_then(|c| c.module(owner))
            && def.kind != ModuleKind::Server
        {
            self.procedure(&Ctx::Module(m), &name);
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
        form: Arc::new(form.clone()),
        methods,
        commons,
        defined: HashMap::new(),
        globals: None,
        seen: Vec::new(),
        calls: Vec::new(),
    };
    walk.body(&Ctx::Form, form, from, to);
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
