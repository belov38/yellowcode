use mdconf::{Child, Configuration, MdObject, Module};

use super::scope::Scope;
use crate::reason;
use crate::viewer::module::{module_of, modules_of};
use crate::viewer::names::{child_tag_en, fold_path_name, module_name, sub_kind_en};
use crate::viewer::out::Lang;
use crate::viewer::path::{self, RECALC_EN, Target};

pub struct ModuleRef<'a> {
    pub path: String,
    pub owner: String,
    pub kind: mdconf::ModuleKind,
    pub module: &'a Module,
}

fn refs_of<'a>(owner: &str, mods: impl IntoIterator<Item = &'a Module>) -> Vec<ModuleRef<'a>> {
    mods.into_iter()
        .map(|m| ModuleRef {
            path: format!("{owner}.{}", module_name(m.kind, Lang::En)),
            owner: owner.to_string(),
            kind: m.kind,
            module: m,
        })
        .collect()
}

struct Lister<'a, 's> {
    scope: &'s Scope,
    out: Vec<ModuleRef<'a>>,
}

impl<'a> Lister<'a, '_> {
    fn add(&mut self, owner: &str, mods: impl IntoIterator<Item = &'a Module>) {
        let refs = refs_of(owner, mods);
        if !refs.is_empty() && self.scope.contains(owner) {
            self.out.extend(refs);
        }
    }

    fn child(&mut self, owner: &str, c: &'a Child) {
        let path = format!("{owner}.{}.{}", child_tag_en(c.tag), c.name);
        self.add(&path, &c.module);
        for c2 in &c.children {
            self.child(&path, c2);
        }
    }

    fn object(&mut self, path: &str, o: &'a MdObject) {
        self.add(path, &o.modules);
        for c in &o.children {
            self.child(path, c);
        }
        for s in o.forms.iter().chain(&o.templates) {
            self.add(
                &format!("{path}.{}.{}", sub_kind_en(s.kind), s.name),
                &s.module,
            );
        }
        for r in &o.recalculations {
            self.add(&format!("{path}.{RECALC_EN}.{}", r.name), &r.module);
        }
        for s in &o.subsystems {
            self.object(&format!("{path}.Subsystem.{}", s.name), s);
        }
    }
}

pub fn modules<'a>(cfg: &'a Configuration, scope: &Scope) -> Vec<ModuleRef<'a>> {
    let mut l = Lister {
        scope,
        out: Vec::new(),
    };
    l.add("Configuration", &cfg.modules);
    for o in &cfg.objects {
        l.object(&format!("{}.{}", o.kind.as_str(), o.name), o);
    }
    l.out
}

pub struct ImageModule {
    pub path: String,
    pub owner: String,
    pub kind: mdconf::ModuleKind,
    pub file: String,
    pub image: Vec<u8>,
}

fn image_entry(src: &dyn mdconf::EntrySource, name: &str) -> crate::Result<Option<Vec<u8>>> {
    let Some(stored) = src.stored_owned(name)? else {
        return Ok(None);
    };
    let Some(raw) = zraw::try_inflate(&stored, zraw::DEFAULT_LIMIT) else {
        return Ok(None);
    };
    if !v8cont::is_container(&raw) {
        return Ok(None);
    }
    let Ok(container) = v8cont::Container::open(&raw[..]) else {
        return Ok(None);
    };
    let has = |entry: &str| container.entries().iter().any(|e| e.name == entry);
    Ok((has("image") && !has("text")).then_some(raw))
}

struct ImageLister<'s> {
    cfg: &'s Configuration,
    scope: &'s Scope,
    src: &'s dyn mdconf::EntrySource,
    present: std::collections::HashSet<String>,
    out: Vec<ImageModule>,
}

impl ImageLister<'_> {
    fn slot(
        &mut self,
        owner: &str,
        kind: mdconf::ModuleKind,
        entry: String,
        bsl: impl FnOnce() -> String,
    ) -> crate::Result<()> {
        if !self.present.contains(&entry) || !self.scope.contains(owner) {
            return Ok(());
        }
        if let Some(image) = image_entry(self.src, &entry)? {
            let bsl = bsl();
            self.out.push(ImageModule {
                path: format!("{owner}.{}", module_name(kind, Lang::En)),
                owner: owner.to_string(),
                kind,
                file: format!("{}.bin", bsl.strip_suffix(".bsl").unwrap_or(&bsl)),
                image,
            });
        }
        Ok(())
    }

    fn object(&mut self, path: &str, o: &MdObject) -> crate::Result<()> {
        let cfg = self.cfg;
        let dir = || mdconf::xml_out::paths::object_dir(cfg, o);
        for (suffix, file) in mdconf::startup::modules(o.kind.as_str()) {
            let Some(kind) = mdconf::startup::module_kind(file) else {
                continue;
            };
            if !o.modules.iter().any(|m| m.kind == kind) {
                let entry = format!("{}.{suffix}", o.id);
                self.slot(path, kind, entry, || format!("{}/Ext/{file}", dir()))?;
            }
        }
        for c in o
            .children
            .iter()
            .filter(|c| c.tag == mdconf::ChildTag::Command)
        {
            if c.module.is_none() {
                let owner = format!("{path}.{}.{}", child_tag_en(c.tag), c.name);
                let file = || format!("{}/Commands/{}/Ext/CommandModule.bsl", dir(), c.name);
                let entry = format!("{}.2", c.id);
                self.slot(&owner, mdconf::ModuleKind::CommandModule, entry, file)?;
            }
        }
        for r in o.recalculations.iter().filter(|r| r.module.is_none()) {
            let owner = format!("{path}.{RECALC_EN}.{}", r.name);
            let file = || {
                let dir = mdconf::xml_out::paths::recalc_dir(cfg, o, r);
                format!("{dir}/Ext/RecordSetModule.bsl")
            };
            let entry = format!("{}.0", r.id);
            self.slot(&owner, mdconf::ModuleKind::RecordSetModule, entry, file)?;
        }
        for s in &o.subsystems {
            self.object(&format!("{path}.Subsystem.{}", s.name), s)?;
        }
        Ok(())
    }
}

pub fn image_modules(
    cfg: &Configuration,
    src: &dyn mdconf::EntrySource,
    scope: &Scope,
) -> crate::Result<Vec<ImageModule>> {
    let mut l = ImageLister {
        cfg,
        scope,
        src,
        present: src.list_owned()?.iter().map(|m| m.name.clone()).collect(),
        out: Vec::new(),
    };
    for (suffix, kind, file) in mdconf::xml_out::CONFIG_MODULES {
        if !cfg.modules.iter().any(|m| m.kind == kind) {
            let entry = format!("{}.{suffix}", cfg.header_id);
            l.slot("Configuration", kind, entry, || format!("Ext/{file}"))?;
        }
    }
    for o in &cfg.objects {
        l.object(&format!("{}.{}", o.kind.as_str(), o.name), o)?;
    }
    Ok(l.out)
}

pub(crate) fn image_address<'i>(
    cfg: &Configuration,
    images: &'i [ImageModule],
    address: &str,
) -> Option<&'i ImageModule> {
    let (prefix, last) = address.rsplit_once('.')?;
    let owner = if fold_path_name(prefix) == fold_path_name("Configuration")
        || fold_path_name(prefix) == fold_path_name("Конфигурация")
    {
        "Configuration".to_string()
    } else {
        path::canonical(cfg, &path::resolve(cfg, prefix).ok()?)
    };
    let last = fold_path_name(last);
    images.iter().find(|m| {
        m.owner == owner
            && [Lang::En, Lang::Ru]
                .into_iter()
                .any(|lang| fold_path_name(&module_name(m.kind, lang)) == last)
    })
}

fn list_paths(refs: &[ModuleRef<'_>]) -> String {
    refs.iter()
        .map(|r| r.path.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn only_module<'a>(cfg: &Configuration, t: &Target<'a>) -> crate::Result<ModuleRef<'a>> {
    let owner = path::canonical(cfg, t);
    let mut refs = refs_of(&owner, modules_of(t));
    match refs.len() {
        1 => Ok(refs.remove(0)),
        0 => Err(reason::tag(
            "user.path.no_module",
            format!("{owner} has no modules"),
        )),
        _ => Err(reason::tag(
            "user.path.ambiguous",
            format!(
                "several modules in {owner}, name one: {}",
                list_paths(&refs)
            ),
        )),
    }
}

pub fn resolve_module<'a>(cfg: &'a Configuration, path: &str) -> crate::Result<ModuleRef<'a>> {
    let mut prefix_failure = None;
    if let Some((prefix, last)) = path.rsplit_once('.')
        && let Ok(t) = path::resolve(cfg, prefix)
    {
        match module_of(cfg, &t, Some(last)) {
            Ok(module) => {
                let owner = path::canonical(cfg, &t);
                return Ok(ModuleRef {
                    path: format!("{owner}.{}", module_name(module.kind, Lang::En)),
                    owner,
                    kind: module.kind,
                    module,
                });
            }
            Err(_) => {
                let owner = path::canonical(cfg, &t);
                let available = list_paths(&refs_of(&owner, modules_of(&t)));
                prefix_failure = Some(format!(
                    "no module {last} in {owner} (available: {})",
                    if available.is_empty() {
                        "none"
                    } else {
                        &available
                    }
                ));
            }
        }
    }
    match path::resolve(cfg, path) {
        Ok(t) => only_module(cfg, &t),
        Err(e) => match prefix_failure {
            Some(msg) if e.suggestions.is_empty() => Err(reason::tag("user.path.module", msg)),
            _ => Err(e.into()),
        },
    }
}
