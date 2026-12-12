pub(crate) use crate::{allocation, codec_base64};
pub(crate) mod context;
mod dcs;
pub mod dcs_build;
mod external_owned;
mod files;
#[doc(hidden)]
pub use external_owned::read_external_owned;
mod kind;
mod links;
pub(crate) mod moxel;
pub(crate) mod moxel_view;
pub mod mxl_build;
pub(crate) mod mxltables;
pub(crate) mod mxlxml;
mod simple;
pub mod simple_build;
pub(crate) mod tree;
mod type_view;
mod xdto;

use crate::load::LoadCtx;
use crate::xml_out::{DumpSink, Part, PartStatus, paths};
use crate::{Configuration, MdKind, MdObject, Result};

pub use md_model::templates::{Template, TemplateType};

type Fail = &'static str;

#[derive(Debug)]
struct Failure {
    why: Fail,
    detail: Option<String>,
}

impl From<Fail> for Failure {
    fn from(why: Fail) -> Self {
        Self { why, detail: None }
    }
}

fn convert(
    cfg: &Configuration,
    data: &crate::entries::EntryData,
    raw: &[u8],
    kind: TemplateType,
) -> std::result::Result<Vec<(String, Vec<u8>)>, Failure> {
    const FAILED: Fail = "failed";
    match kind {
        TemplateType::ActiveDocument | TemplateType::GeographicalSchema => Ok(Vec::new()),
        TemplateType::SpreadsheetDocument => {
            let bytes = entry_bytes(data, raw).ok_or(FAILED)?;
            let xml = crate::graph::sheet::template_xml_with(
                cfg,
                bytes,
                allocation::Allocation::Native,
                mxlxml::RowCoverage::Stored,
            )
            .map_err(|error| Failure {
                why: FAILED,
                detail: Some(error.legacy().0),
            })?
            .native()
            .map_err(|_| FAILED)?;
            Ok(vec![("Template.xml".to_string(), xml)])
        }
        TemplateType::GraphicalSchema => {
            let xml = crate::graph::schema_template(cfg, data).ok_or(FAILED)?;
            Ok(vec![("Template.xml".to_string(), xml)])
        }
        TemplateType::DataCompositionSchema => {
            let bytes = entry_bytes(data, raw).ok_or(FAILED)?;
            let xml = dcs::convert(cfg, bytes).ok_or(FAILED)?;
            Ok(vec![("Template.xml".to_string(), xml)])
        }
        _ => simple::convert_simple(cfg, data, raw, kind).map_err(Failure::from),
    }
}

fn failed(
    kind: TemplateType,
    name: impl FnOnce() -> String,
    failure: Failure,
    misses: &mut Vec<String>,
    notes: &mut Vec<String>,
) {
    misses.push(format!("templates:{}:{}", kind.name(), failure.why));
    if let Some(detail) = failure.detail {
        notes.push(format!("template {} not converted: {detail}", name()));
    }
}

pub(crate) fn convert_with(
    lookup: &dyn context::Lookup,
    data: &crate::EntryData,
    raw: &[u8],
    kind: TemplateType,
    allocation: allocation::Allocation<'_>,
    row_coverage: mxlxml::RowCoverage,
) -> crate::graph::read::R<allocation::Owned<Vec<files::File>>> {
    use crate::graph::read::{Read, ReadError};
    let read = Read::new(allocation);
    let xml = match kind {
        TemplateType::ActiveDocument | TemplateType::GeographicalSchema => {
            return Ok(allocation.vector(0)?.finish());
        }
        TemplateType::SpreadsheetDocument => crate::graph::sheet::template_xml_with(
            lookup,
            entry_bytes(data, raw).ok_or_else(|| read.invalid("failed"))?,
            allocation,
            row_coverage,
        )?,
        TemplateType::GraphicalSchema => {
            let tree =
                tree::entry(data, allocation).map_err(|error| mxlxml::source_error(error, read))?;
            crate::graph::gschema::to_xml_with(lookup, tree.root(), None, allocation)?
        }
        TemplateType::DataCompositionSchema => dcs::convert_with(
            entry_bytes(data, raw).ok_or_else(|| read.invalid("failed"))?,
            lookup,
            allocation,
        )?,
        _ => {
            return simple::convert_with(allocation, lookup, data, raw, kind).map_err(|error| {
                match error {
                    simple::SimpleError::Memory(error) => ReadError::Memory(error),
                    simple::SimpleError::Path => read.invalid("path"),
                    simple::SimpleError::Failed => read.invalid("failed"),
                }
            });
        }
    };
    let mut files = files::FileSet::new(allocation)?;
    files.put(&["Template.xml"], xml)?;
    Ok(files.finish()?)
}

type Slot = (Vec<usize>, Option<usize>);

fn object_at<'a>(cfg: &'a mut Configuration, path: &[usize]) -> Option<&'a mut MdObject> {
    let (first, rest) = path.split_first()?;
    let mut o = cfg.objects.get_mut(*first)?;
    for &i in rest {
        o = o.subsystems.get_mut(i)?;
    }
    Some(o)
}

fn collect(
    cfg: &Configuration,
    cx: &LoadCtx,
    o: &MdObject,
    path: &mut Vec<usize>,
    out: &mut Vec<(Slot, Template)>,
    misses: &mut Vec<String>,
    notes: &mut Vec<String>,
) -> Result<()> {
    let mut one = |id: brace::Guid, common: bool, title: &str| -> Result<Option<Template>> {
        let Some(kind) = kind::template_type(cfg, cx.entries, id, common) else {
            return Ok(None);
        };
        let name = format!("{id}.0");
        let files = match (cx.entries.get(&name)?, cx.entries.raw(&name)?) {
            (Some(data), Some(raw)) => match convert(cfg, &data, &raw, kind) {
                Ok(files) => files,
                Err(failure) => {
                    let name = || {
                        if common {
                            format!("{}.{}", o.kind.as_str(), o.name)
                        } else {
                            format!("{}.{}.Template.{title}", o.kind.as_str(), o.name)
                        }
                    };
                    failed(kind, name, failure, misses, notes);
                    Vec::new()
                }
            },
            _ => Vec::new(),
        };
        if !cx.opts.keep_source {
            cx.entries.forget(&name);
        }
        Ok(Some(Template {
            kind: Some(kind),
            files,
        }))
    };
    if o.kind == MdKind::CommonTemplate
        && let Some(t) = one(o.id, true, "")?
    {
        out.push(((path.clone(), None), t));
    }
    for (i, s) in o.templates.iter().enumerate() {
        if let Some(t) = one(s.id, false, &s.name)? {
            out.push(((path.clone(), Some(i)), t));
        }
    }
    for (i, s) in o.subsystems.iter().enumerate() {
        path.push(i);
        collect(cfg, cx, s, path, out, misses, notes)?;
        path.pop();
    }
    Ok(())
}

fn collect_external(
    cfg: &Configuration,
    cx: &LoadCtx,
    o: &md_model::ExternalObject,
    found: &mut Vec<(brace::Guid, Template)>,
    misses: &mut Vec<String>,
    notes: &mut Vec<String>,
) -> Result<()> {
    for sub in &o.templates {
        let Some(kind) = kind::template_type(cfg, cx.entries, sub.id, false) else {
            continue;
        };
        let name = format!("{}.0", sub.id);
        let files = match (cx.entries.get(&name)?, cx.entries.raw(&name)?) {
            (Some(data), Some(raw)) => match convert(cfg, &data, &raw, kind) {
                Ok(files) => files,
                Err(failure) => {
                    let name = || format!("{}.Template.{}", o.name, sub.name);
                    failed(kind, name, failure, misses, notes);
                    Vec::new()
                }
            },
            _ => Vec::new(),
        };
        if !cx.opts.keep_source {
            cx.entries.forget(&name);
        }
        found.push((
            sub.id,
            Template {
                kind: Some(kind),
                files,
            },
        ));
    }
    for n in &o.nested {
        collect_external(cfg, cx, n, found, misses, notes)?;
    }
    Ok(())
}

fn install_external(o: &mut md_model::ExternalObject, found: &mut Vec<(brace::Guid, Template)>) {
    for s in &mut o.templates {
        if let Some(at) = found.iter().position(|(id, _)| *id == s.id) {
            s.template = Some(found.swap_remove(at).1);
        }
    }
    for n in &mut o.nested {
        install_external(n, found);
    }
}

fn dump_external(
    cfg: &Configuration,
    sink: &mut DumpSink,
    source: &MdObject,
    o: &md_model::ExternalObject,
    parent: Option<&md_model::ExternalObject>,
) -> Result<()> {
    let dir = paths::external_dir(cfg, source, o, parent);
    for sub in &o.templates {
        if let Some(t) = &sub.template {
            for (path, data) in &t.files {
                sink.put(
                    Part::Templates,
                    &format!("{dir}/Templates/{}/Ext/{path}", sub.name),
                    data,
                )?;
            }
        }
    }
    for n in &o.nested {
        dump_external(cfg, sink, source, n, Some(o))?;
    }
    Ok(())
}

#[doc(hidden)]
pub fn load(cx: &LoadCtx, cfg: &mut Configuration) -> Result<()> {
    let mut found = Vec::new();
    let mut misses = Vec::new();
    let mut notes = Vec::new();
    for (i, o) in cfg.objects.iter().enumerate() {
        collect(
            cfg,
            cx,
            o,
            &mut vec![i],
            &mut found,
            &mut misses,
            &mut notes,
        )?;
    }
    let mut external = Vec::new();
    for o in &cfg.objects {
        for e in &o.external {
            collect_external(cfg, cx, e, &mut external, &mut misses, &mut notes)?;
        }
    }
    cfg.diagnostics.notes.extend(notes);
    for o in &mut cfg.objects {
        for e in &mut o.external {
            install_external(e, &mut external);
        }
    }
    for key in misses {
        *cfg.diagnostics.misses.entry(key).or_insert(0) += 1;
    }
    for ((path, sub), t) in found {
        let Some(o) = object_at(cfg, &path) else {
            continue;
        };
        match sub {
            None => o.template = Some(t),
            Some(i) => {
                if let Some(s) = o.templates.get_mut(i) {
                    s.template = Some(t);
                }
            }
        }
    }
    Ok(())
}

fn dump_object(cfg: &Configuration, sink: &mut DumpSink, o: &MdObject) -> Result<()> {
    let mut write = |dir: &str, t: &Template| -> Result<()> {
        for (path, data) in &t.files {
            sink.put(Part::Templates, &format!("{dir}/Ext/{path}"), data)?;
        }
        Ok(())
    };
    if let Some(t) = &o.template {
        write(&paths::object_dir(cfg, o), t)?;
    }
    for s in &o.templates {
        if let Some(t) = &s.template {
            write(&paths::sub_dir(cfg, o, s), t)?;
        }
    }
    for external in &o.external {
        dump_external(cfg, sink, o, external, None)?;
    }
    for s in &o.subsystems {
        dump_object(cfg, sink, s)?;
    }
    Ok(())
}

#[doc(hidden)]
pub fn dump(cfg: &Configuration, sink: &mut DumpSink) -> Result<PartStatus> {
    for o in &cfg.objects {
        dump_object(cfg, sink, o)?;
    }
    Ok(PartStatus::Written)
}

pub(crate) fn entry_bytes<'a>(data: &crate::entries::EntryData, raw: &'a [u8]) -> Option<&'a [u8]> {
    match data {
        crate::entries::EntryData::Nested(_) => None,
        _ => Some(raw),
    }
}

#[doc(hidden)]
pub fn read_external(
    lookup: &dyn context::Lookup,
    data: &crate::EntryData,
    raw: &[u8],
    kind: TemplateType,
) -> Result<Template> {
    if matches!(
        kind,
        TemplateType::ActiveDocument | TemplateType::GeographicalSchema
    ) {
        return Err(crate::Error::Format {
            entry: "external template".into(),
            what: "unsupported template kind".into(),
        });
    }
    let files = convert_with(
        lookup,
        data,
        raw,
        kind,
        allocation::Allocation::Native,
        mxlxml::RowCoverage::FullHeight,
    )
    .map_err(|e| crate::Error::Format {
        entry: "external template".into(),
        what: e.legacy().0,
    })?
    .native()
    .map_err(|e| crate::Error::Format {
        entry: "external template".into(),
        what: e.to_string(),
    })?;
    Ok(Template {
        kind: Some(kind),
        files,
    })
}
