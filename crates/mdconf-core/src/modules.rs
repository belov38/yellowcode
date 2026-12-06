use crate::entries::EntryData;
use crate::load::LoadCtx;
use crate::model::{Child, Diagnostics, MdObject, Module, ModuleKind};
use crate::{Configuration, Error, Result};
use brace::{Guid, Node};
use std::collections::HashSet;
use std::sync::Arc;

const BOM: &[u8] = b"\xef\xbb\xbf";

use md_xmlout::codec::modules::CONFIG_MODULES;

pub(crate) fn kind_of_file(file: &str) -> Option<ModuleKind> {
    Some(match file {
        "Module.bsl" => ModuleKind::Module,
        "ObjectModule.bsl" => ModuleKind::ObjectModule,
        "ManagerModule.bsl" => ModuleKind::ManagerModule,
        "RecordSetModule.bsl" => ModuleKind::RecordSetModule,
        "ValueManagerModule.bsl" => ModuleKind::ValueManagerModule,
        "CommandModule.bsl" => ModuleKind::CommandModule,
        _ => return None,
    })
}

fn entry(cx: &LoadCtx, name: &str) -> Result<Option<Arc<EntryData>>> {
    let d = cx.entries.get(name)?;
    if !cx.opts.keep_source {
        cx.entries.forget(name);
    }
    Ok(d)
}

pub(crate) fn is_plain_module_text(bytes: &[u8]) -> bool {
    let Some(body) = bytes.strip_prefix(BOM) else {
        return false;
    };
    std::str::from_utf8(body).is_ok()
        && !body.contains(&0)
        && body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{')
}

pub(crate) fn separate_module_text(data: &EntryData) -> Option<&[u8]> {
    match data {
        EntryData::Nested(items) => items
            .iter()
            .find(|(name, _)| name == "text")
            .map(|(_, bytes)| bytes.as_slice()),
        EntryData::Bytes(bytes) if is_plain_module_text(bytes) => Some(bytes),
        _ => None,
    }
}

fn module_text(cx: &LoadCtx, name: &str) -> Result<Option<Vec<u8>>> {
    Ok(entry(cx, name)?
        .as_deref()
        .and_then(separate_module_text)
        .map(<[u8]>::to_vec))
}

pub(crate) fn separate_module_image(data: &EntryData) -> Option<&[u8]> {
    let EntryData::Nested(items) = data else {
        return None;
    };
    if items.iter().any(|(name, _)| name == "text") {
        return None;
    }
    items
        .iter()
        .find(|(name, _)| name == "image")
        .map(|(_, bytes)| bytes.as_slice())
}

fn slot_module(
    cx: &LoadCtx,
    name: &str,
    kind: ModuleKind,
    owner: impl FnOnce() -> String,
) -> Result<Option<Module>> {
    let Some(data) = entry(cx, name)? else {
        return Ok(None);
    };
    if let Some(source) = separate_module_text(&data) {
        return Ok(Some(Module {
            kind,
            source: source.to_vec(),
        }));
    }
    let restored = match (&cx.opts.restore_modules, separate_module_image(&data)) {
        (Some(restorer), Some(image)) => restorer.restore(&owner(), kind, image),
        _ => None,
    };
    Ok(restored.map(|source| Module { kind, source }))
}

pub(crate) fn ordinary_form_module(items: &[(String, Vec<u8>)]) -> Option<Module> {
    let (_, source) = items.iter().find(|(name, _)| name == "module")?;
    if !items.iter().any(|(name, _)| name == "form")
        || !is_plain_module_text(source)
        || source.len() <= BOM.len()
    {
        return None;
    }
    Some(Module {
        kind: ModuleKind::FormModule,
        source: source.clone(),
    })
}

fn form_module(cx: &LoadCtx, id: Guid, diag: &mut Diagnostics) -> Result<Option<Module>> {
    let Some(d) = entry(cx, &format!("{id}.0"))? else {
        return Ok(None);
    };
    let doc = match &*d {
        EntryData::Brace(doc) => doc,
        EntryData::Nested(items) => return Ok(ordinary_form_module(items)),
        EntryData::Bytes(raw) => {
            let m = lenient_form_module(raw);
            if m.is_some() {
                *diag
                    .misses
                    .entry(format!("lenient:form-module {id}"))
                    .or_default() += 1;
            }
            return Ok(m);
        }
        _ => return Ok(None),
    };
    if !doc.bom || !doc.lead.is_empty() {
        return Ok(None);
    }
    Ok(match doc.root.at(2) {
        Some(Node::Str(s)) if !s.is_empty() => {
            let mut source = BOM.to_vec();
            source.extend_from_slice(s.as_bytes());
            Some(Module {
                kind: ModuleKind::FormModule,
                source,
            })
        }
        _ => None,
    })
}

pub(crate) fn lenient_form_module(raw: &[u8]) -> Option<Module> {
    let body = raw.strip_prefix(BOM)?;
    if body.first() != Some(&b'{') {
        return None;
    }
    let (mut depth, mut in_str, mut commas) = (0usize, false, 0);
    let mut i = 0;
    while let Some(&b) = body.get(i) {
        match (in_str, b) {
            (true, b'"') => in_str = false,
            (true, _) => {}
            (false, b'"') => in_str = true,
            (false, b'{') => depth += 1,
            (false, b'}') => depth = depth.checked_sub(1)?,
            (false, b',') if depth == 1 => {
                commas += 1;
                if commas == 2 {
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if commas != 2 {
        return None;
    }
    let mut rest = body.get(i + 1..)?.iter().copied().peekable();
    while rest.next_if(|c| c.is_ascii_whitespace()).is_some() {}
    rest.next_if_eq(&b'"')?;
    let mut text = Vec::new();
    loop {
        match rest.next()? {
            b'"' if rest.next_if_eq(&b'"').is_some() => text.push(b'"'),
            b'"' => break,
            c => text.push(c),
        }
    }
    if text.is_empty() || std::str::from_utf8(&text).is_err() {
        return None;
    }
    let mut source = BOM.to_vec();
    source.extend_from_slice(&text);
    Some(Module {
        kind: ModuleKind::FormModule,
        source,
    })
}

fn load_child(cx: &LoadCtx, owner: &str, c: &mut Child) -> Result<()> {
    if c.tag == crate::model::ChildTag::Command {
        c.module = slot_module(
            cx,
            &format!("{}.2", c.id),
            ModuleKind::CommandModule,
            || format!("{owner}.Command.{}", c.name),
        )?;
    }
    Ok(())
}

fn load_object(cx: &LoadCtx, o: &mut MdObject, diag: &mut Diagnostics) -> Result<()> {
    let owner = format!("{}.{}", o.kind.as_str(), o.name);
    for (suf, file) in cx.schema.modules(o.kind.as_str()) {
        let Some(kind) = kind_of_file(file) else {
            continue;
        };
        if let Some(m) = slot_module(cx, &format!("{}.{suf}", o.id), kind, || owner.clone())? {
            o.modules.push(m);
        }
    }
    for c in &mut o.children {
        load_child(cx, &owner, c)?;
    }
    for r in &mut o.recalculations {
        r.module = slot_module(
            cx,
            &format!("{}.0", r.id),
            ModuleKind::RecordSetModule,
            || format!("{owner}.Recalculation.{}", r.name),
        )?;
    }
    if o.kind == crate::MdKind::CommonForm {
        o.modules.extend(form_module(cx, o.id, diag)?);
    }
    for f in &mut o.forms {
        f.module = form_module(cx, f.id, diag)?;
    }
    for external in &mut o.external {
        load_external(cx, external, diag)?;
    }
    for s in &mut o.subsystems {
        load_object(cx, s, diag)?;
    }
    Ok(())
}

fn load_external(
    cx: &LoadCtx,
    o: &mut crate::model::ExternalObject,
    diag: &mut Diagnostics,
) -> Result<()> {
    for (suf, file) in cx.schema.modules(o.kind.as_str()) {
        let Some(kind) = kind_of_file(file) else {
            continue;
        };
        if let Some(source) = module_text(cx, &format!("{}.{suf}", o.id))? {
            o.modules.push(Module { kind, source });
        }
    }
    let owner = format!("{}.{}", o.kind.as_str(), o.name);
    for c in &mut o.children {
        load_child(cx, &owner, c)?;
    }
    for f in &mut o.forms {
        f.module = form_module(cx, f.id, diag)?;
    }
    for n in &mut o.nested {
        load_external(cx, n, diag)?;
    }
    Ok(())
}

pub(crate) fn slot_kinds(schema: &'static mdschema::Schema, kind: &str) -> Vec<ModuleKind> {
    schema
        .modules(kind)
        .iter()
        .filter_map(|(_, file)| kind_of_file(file))
        .collect()
}

pub(crate) fn validate_unique_kinds(cfg: &Configuration) -> Result<()> {
    fn check(modules: &[Module], owner: impl FnOnce() -> String) -> Result<()> {
        let mut seen = HashSet::new();
        for module in modules {
            if !seen.insert(module.kind) {
                return Err(Error::Build {
                    object: owner(),
                    path: "modules".into(),
                    what: format!("duplicate module kind {:?}", module.kind),
                });
            }
        }
        Ok(())
    }

    check(&cfg.modules, || {
        format!("Configuration ({})", cfg.header_id)
    })?;
    let mut stack: Vec<&MdObject> = cfg.objects.iter().rev().collect();
    while let Some(object) = stack.pop() {
        check(&object.modules, || {
            cfg.full_name(object.id)
                .map_or_else(|| format!("{} {}", object.id, object.name), str::to_string)
        })?;
        stack.extend(object.subsystems.iter().rev());
    }
    Ok(())
}

pub(crate) fn entry_slots<'c>(
    schema: &'static mdschema::Schema,
    cfg: &'c Configuration,
) -> Vec<(String, Option<&'c Module>)> {
    fn object<'c>(
        schema: &'static mdschema::Schema,
        o: &'c MdObject,
        out: &mut Vec<(String, Option<&'c Module>)>,
    ) {
        for (suf, file) in schema.modules(o.kind.as_str()) {
            let Some(kind) = kind_of_file(file) else {
                continue;
            };
            let module = o.modules.iter().find(|m| m.kind == kind);
            out.push((format!("{}.{suf}", o.id), module));
        }
        for c in &o.children {
            if c.tag == crate::model::ChildTag::Command {
                out.push((format!("{}.2", c.id), c.module.as_ref()));
            }
        }
        for r in &o.recalculations {
            out.push((format!("{}.0", r.id), r.module.as_ref()));
        }
        for s in &o.subsystems {
            object(schema, s, out);
        }
    }
    let mut out = Vec::new();
    for o in &cfg.objects {
        object(schema, o, &mut out);
    }
    for (suf, kind, _) in CONFIG_MODULES {
        let module = cfg.modules.iter().find(|m| m.kind == kind);
        out.push((format!("{}.{suf}", cfg.header_id), module));
    }
    out
}

pub fn load(cx: &LoadCtx, cfg: &mut Configuration) -> Result<()> {
    let mut objects = std::mem::take(&mut cfg.objects);
    let diag = &mut cfg.diagnostics;
    memory_budget::profile::progress_total(objects.len());
    let r = objects.iter_mut().try_for_each(|o| {
        load_object(cx, o, diag)?;
        memory_budget::profile::progress_step();
        Ok::<(), Error>(())
    });
    cfg.objects = objects;
    r?;
    let mut mods = Vec::new();
    for (suf, kind, _) in CONFIG_MODULES {
        let name = format!("{}.{suf}", cfg.header_id);
        if let Some(m) = slot_module(cx, &name, kind, || "Configuration".to_string())? {
            mods.push(m);
        }
    }
    cfg.modules = mods;
    Ok(())
}
