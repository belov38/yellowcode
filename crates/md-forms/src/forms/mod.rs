mod code_order;
mod codecs_a;
mod codecs_b;
mod command_policy;
mod ctx;
pub(crate) use ctx::SET_CATEGORIES;
pub(crate) mod decode;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod dump_fixture;
mod fe;
pub(crate) use fe::PREFIX as NAMESPACE_PREFIXES;
mod model;
mod py;
mod query;
mod section_codecs;
mod sections;
#[doc(hidden)]
pub mod shared;
mod std_commands;
mod stored;
mod strict338;
pub(crate) mod upgrade;
pub(crate) mod variant;
mod visible;
pub mod wire;
mod write;
pub mod xml_build;
mod xmlconv;

use std::sync::Arc;

use brace::Guid;

use crate::entries::EntryData;
use crate::load::LoadCtx;
use crate::xml_out::{DumpSink, Part, PartStatus, paths};
use crate::{Configuration, MdKind, MdObject, Result, SubKind};

pub use md_model::forms::{Form, FormAttribute, FormCommand, FormItem, FormParameter};
pub(crate) use md_model::forms::{FormShared, FormSource};
pub(crate) use model::{attribute_types, form_from_decoded};
use shared::Shared;
pub use stored::{StoredForm, StoredProp};
pub use variant::Serialization;
pub use visible::{encode_input_field_visible, set_input_field_visible};

pub use md_graphics::graph::FormSettingsLookup;

pub trait FormResolution: FormSettingsLookup {
    fn predefined_name(&self, id: &Guid) -> Option<&str>;
    fn without_standard_commands(&self, full: &str) -> bool {
        let _ = full;
        false
    }
    fn master_dimensions(&self, full: &str) -> Option<Vec<&str>> {
        let _ = full;
        None
    }
}
impl FormResolution for Configuration {
    fn predefined_name(&self, id: &Guid) -> Option<&str> {
        self.predef.get(id).map(String::as_str)
    }
    fn without_standard_commands(&self, full: &str) -> bool {
        let Some((kind, name)) = full.split_once('.') else {
            return false;
        };
        md_model::MdKind::from_name(kind)
            .and_then(|k| self.find(k, name))
            .is_some_and(|o| {
                matches!(
                    o.prop("UseStandardCommands"),
                    Some(md_model::Value::Bool(false))
                )
            })
    }
    fn master_dimensions(&self, full: &str) -> Option<Vec<&str>> {
        let (kind, name) = full.split_once('.')?;
        let o = md_model::MdKind::from_name(kind).and_then(|k| self.find(k, name))?;
        Some(
            o.children
                .iter()
                .filter(|d| {
                    d.tag == md_model::ChildTag::Dimension
                        && matches!(d.prop("Master"), Some(md_model::Value::Bool(true)))
                })
                .map(|d| d.name.as_str())
                .collect(),
        )
    }
}

pub(crate) fn form_shared(shared: &FormShared) -> Option<&Shared> {
    match shared {
        FormShared::Native(value) => crate::state::<Shared>(&**value),
        FormShared::Managed(value) => {
            let value = value.downcast_ref::<Shared>();
            debug_assert!(value.is_some(), "form state of another type");
            value
        }
    }
}

pub fn shared_facts(form: &Form) -> Option<&Shared> {
    form_shared(form.shared.as_ref()?)
}

pub fn serialization(form: &Form) -> Option<Serialization> {
    let source = form.source.as_ref()?;
    match source.entry() {
        Some(EntryData::Brace(doc)) => Serialization::of(&doc.root),
        Some(_) => None,
        None => Serialization::of_text(source.bytes()?),
    }
}

#[doc(hidden)]
pub fn summarize(root: &brace::Node) -> Option<Form> {
    decode::decode_form(root).map(|d| form_from_decoded(&d))
}

#[doc(hidden)]
pub fn translate_entry(
    root: &brace::Node,
) -> std::result::Result<(brace::Node, upgrade::Stats), String> {
    upgrade::translate_entry(root)
}

#[doc(hidden)]
pub fn canonical_for_twin(root: &brace::Node) -> Option<brace::Node> {
    upgrade::canon::canonical(root)
}

#[doc(hidden)]
pub fn item_names_and_reverse(root: &brace::Node) -> std::result::Result<Vec<String>, String> {
    let d = decode::decode_form(root).ok_or("form decode failed")?;
    if root.at(1) != Some(&d.form.to_raw()) {
        return Err("form to_raw differs".into());
    }
    let mut names = Vec::new();
    for it in d.items() {
        if let Some(n) = it.name() {
            names.push(n.to_string());
        }
    }
    Ok(names)
}

pub type FormXml = (String, Vec<(String, Vec<u8>)>, bool);

fn find_form(cfg: &Configuration, id: Guid) -> Option<&Form> {
    let mut stack: Vec<&MdObject> = cfg.objects.iter().collect();
    while let Some(o) = stack.pop() {
        if o.kind == MdKind::CommonForm
            && o.id == id
            && let Some(f) = &o.form
        {
            return Some(f);
        }
        if let Some(f) = o
            .forms
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.form.as_ref())
        {
            return Some(f);
        }
        let mut external: Vec<_> = o.external.iter().collect();
        while let Some(e) = external.pop() {
            if let Some(f) = e
                .forms
                .iter()
                .find(|s| s.id == id)
                .and_then(|s| s.form.as_ref())
            {
                return Some(f);
            }
            external.extend(&e.nested);
        }
        stack.extend(&o.subsystems);
    }
    None
}

pub fn form_xml(cfg: &Configuration, id: Guid) -> Option<FormXml> {
    write_form(cfg, id, find_form(cfg, id)?)
}

pub type FieldMap = (String, Vec<(String, u32)>);

pub fn stored_form(cfg: &Configuration, id: Guid) -> Option<StoredForm> {
    let source = find_form(cfg, id)?.source.as_ref()?;
    if let Some(data) = source.entry() {
        let EntryData::Brace(doc) = data else {
            return None;
        };
        return stored::stored_form_of(&doc.root);
    }
    stored::stored_form_of(&brace::parse_doc(source.bytes()?).ok()?.root)
}

pub fn dl_field_maps(
    cfg: &Configuration,
    id: Guid,
) -> Option<std::result::Result<Vec<FieldMap>, String>> {
    let source = find_form(cfg, id)?.source.as_ref()?;
    let parsed;
    let root = if let Some(data) = source.entry() {
        let EntryData::Brace(doc) = data else {
            return Some(Err("the form is not a brace entry".into()));
        };
        &doc.root
    } else {
        parsed = match brace::parse_doc(source.bytes()?) {
            Ok(d) => d,
            Err(_) => return Some(Err("the form does not parse".into())),
        };
        &parsed.root
    };
    Some(field_maps(root))
}

pub fn navigator_ext_tooltip(cfg: &Configuration, id: Guid) -> Option<String> {
    let source = find_form(cfg, id)?.source.as_ref()?;
    let parsed;
    let root = if let Some(data) = source.entry() {
        let EntryData::Brace(doc) = data else {
            return None;
        };
        &doc.root
    } else {
        parsed = brace::parse_doc(source.bytes()?).ok()?;
        &parsed.root
    };
    navigator_ext_tooltip_from_root(root, cfg.settings.script_variant)
}

fn navigator_ext_tooltip_from_root(
    root: &brace::Node,
    script_variant: mdconf_core::ScriptVariant,
) -> Option<String> {
    let d = decode::decode_form(root)?;
    let tail = d.tail();
    if tail.get(2)?.text()? != "1" {
        return None;
    }
    let nav = tail.get(3)?.as_list()?;
    let ver: u32 = nav.first()?.text()?.parse().ok()?;
    let fallback = || match script_variant {
        mdconf_core::ScriptVariant::Russian => "NavigatorРасширеннаяПодсказка".to_string(),
        mdconf_core::ScriptVariant::English => "NavigatorExtendedTooltip".to_string(),
    };
    if ver < 19 {
        return Some(fallback());
    }
    let tooltip = nav.iter().find_map(|x| {
        let e = x.as_list()?;
        let ev: u32 = e.first()?.text()?.parse().ok()?;
        let is_id0 = e
            .get(1)?
            .as_list()
            .is_some_and(|p| p.len() == 1 && p.first().and_then(brace::Node::text) == Some("0"));
        ((8..=12).contains(&ev) && e.len() > 24 && is_id0).then_some(e)
    });
    let Some(e) = tooltip else {
        return Some(fallback());
    };
    let has_uv = e.get(4).and_then(brace::Node::text) == Some("1")
        && e.get(5).is_some_and(brace::Node::is_list);
    let name_idx = if has_uv { 7 } else { 6 };
    let name = e.get(name_idx).and_then(brace::Node::as_str).unwrap_or("");
    if name.is_empty() {
        Some(fallback())
    } else {
        Some(name.to_string())
    }
}

fn field_maps(root: &brace::Node) -> std::result::Result<Vec<FieldMap>, String> {
    let d = decode::decode_form(root).ok_or("the form does not decode")?;
    let mut out = Vec::new();
    for rec in &d.attrs {
        let Some(bag) = rec.body.get(14) else {
            continue;
        };
        let settings = ctx::bag_dict(bag)
            .map_err(|_| format!("the settings of the attribute {} do not read", rec.name))?;
        let fields = stored_map(&settings, "Fields", &rec.name)?;
        let fileds = stored_map(&settings, "Fileds", &rec.name)?;
        if fields != fileds {
            return Err(format!(
                "the field map of the attribute {} differs from its second spelling FiledsMapItem",
                rec.name
            ));
        }
        if !fields.is_empty() {
            out.push((rec.name.clone(), fields));
        }
    }
    Ok(out)
}

pub(crate) fn stored_map(
    settings: &py::Dict<String, &brace::Node>,
    spelling: &str,
    attr: &str,
) -> std::result::Result<Vec<(String, u32)>, String> {
    let id_key = format!("{spelling}MapItemId");
    let name_key = format!("{spelling}MapItemName");
    let bad = |what: &str| format!("the field map of the attribute {attr}: {what}");
    let index = |k: &str, prefix: &str| -> Option<std::result::Result<usize, String>> {
        let rest = k.strip_prefix(prefix)?;
        Some(
            (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
                .then(|| rest.parse().ok())
                .flatten()
                .ok_or_else(|| bad(&format!("the key {k} has no number"))),
        )
    };
    let ids: Vec<usize> = settings
        .keys()
        .filter_map(|k| index(k, &id_key))
        .collect::<std::result::Result<_, _>>()?;
    let names: Vec<usize> = settings
        .keys()
        .filter_map(|k| index(k, &name_key))
        .collect::<std::result::Result<_, _>>()?;
    if ids.len() != names.len() {
        return Err(bad("a number or a name without its pair"));
    }
    let typed = |n: &brace::Node, tag: &str| -> Option<String> {
        let l = n.as_list()?;
        let [t, v] = l else {
            return None;
        };
        if v.as_list().is_some() || t.as_list().is_some() || py::py_str(t) != tag {
            return None;
        }
        Some(py::py_str(v).into_owned())
    };
    let mut out = Vec::with_capacity(ids.len());
    for i in 0..ids.len() {
        let (Some(fid), Some(name)) = (
            settings.get(&format!("{id_key}{i}")),
            settings.get(&format!("{name_key}{i}")),
        ) else {
            return Err(bad(&format!(
                "the pair {i} missing (a gap in the numbering)"
            )));
        };
        let fid = typed(fid, "N")
            .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|t| t.parse::<u32>().ok())
            .ok_or_else(|| bad(&format!("the number {i} is not {{\"N\",<digits>}}")))?;
        let name = typed(name, "S")
            .ok_or_else(|| bad(&format!("the name {i} is not {{\"S\",<string>}}")))?;
        out.push((name, fid));
    }
    Ok(out)
}

fn write_form(cfg: &Configuration, id: Guid, f: &Form) -> Option<FormXml> {
    let owner = cfg
        .index
        .names
        .get(&id)
        .and_then(|n| n.rsplit_once(".Form."))
        .map(|(o, _)| o);
    form_xml_resolved(cfg, f, owner)
}

pub fn form_xml_resolved(
    cfg: &dyn FormResolution,
    f: &Form,
    owner: Option<&str>,
) -> Option<FormXml> {
    let (xml, serialization) = render(cfg, f, owner, &mut None)?;
    if serialization == variant::V3_38.serialization && strict338::refusal(&xml.0).is_some() {
        return None;
    }
    Some(xml)
}

fn render(
    cfg: &dyn FormResolution,
    f: &Form,
    owner: Option<&str>,
    code: &mut Option<&'static str>,
) -> Option<(FormXml, Serialization)> {
    let shared = form_shared(f.shared.as_ref()?)?;
    let source = f.source.as_ref()?;
    let parsed;
    let root = if let Some(data) = source.entry() {
        let EntryData::Brace(doc) = data else {
            return None;
        };
        &doc.root
    } else {
        parsed = brace::parse_doc(source.bytes()?).ok()?;
        &parsed.root
    };
    if Serialization::of(root).is_some_and(Serialization::is_4_59) {
        return write::form_to_xml(cfg, shared, root, owner)
            .map(|x| (x, variant::V4_59.serialization));
    }
    let d = decode::decode_form(root)?;
    let mut stats = upgrade::Stats::default();
    let entry = upgrade::writer_set::for_writer(&d, &mut stats).ok()?;
    let xml = write::form_to_xml_coded(cfg, shared, &entry, owner, d.layout.serialization, code)?;
    Some((xml, d.layout.serialization))
}

pub fn form_refusal(cfg: &Configuration, id: Guid) -> Option<String> {
    let f = find_form(cfg, id)?;
    let owner = cfg
        .index
        .names
        .get(&id)
        .and_then(|n| n.rsplit_once(".Form."))
        .map(|(o, _)| o);
    form_refusal_resolved(cfg, f, owner)
}

pub fn form_refusal_resolved(
    cfg: &dyn FormResolution,
    f: &Form,
    owner: Option<&str>,
) -> Option<String> {
    if serialization(f).is_none_or(Serialization::is_4_59) {
        return None;
    }
    let source = f.source.as_ref()?;
    let refusal = match source.entry() {
        Some(EntryData::Brace(doc)) => upgrade::refusal_of(&doc.root),
        Some(_) => return None,
        None => upgrade::refusal_of(&brace::parse_doc(source.bytes()?).ok()?.root),
    };
    if refusal.is_some() {
        return refusal;
    }
    let mut code = None;
    match render(cfg, f, owner, &mut code) {
        None => Some(code.unwrap_or("writer-failed").to_string()),
        Some((xml, s)) if s == variant::V3_38.serialization => {
            strict338::refusal(&xml.0).map(str::to_string)
        }
        Some(_) => None,
    }
}

#[doc(hidden)]
pub fn writer_entry(
    root: &brace::Node,
) -> std::result::Result<(brace::Node, upgrade::Stats), String> {
    upgrade::writer_entry(root)
}

pub fn plain_picture_path(p: &str) -> bool {
    p.split('/')
        .all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains(['\\', ':', '\0']))
}

fn put_files(sink: &mut DumpSink, dir: &str, (text, pictures, deferred): FormXml) -> Result<()> {
    let files = std::iter::once((format!("{dir}/Ext/Form.xml"), text.into_bytes())).chain(
        pictures
            .into_iter()
            .filter(|(p, _)| plain_picture_path(p))
            .map(|(p, b)| (format!("{dir}/Ext/Form/{p}"), b)),
    );
    for (rel, data) in files {
        if deferred {
            sink.defer(&rel);
        } else {
            sink.put(Part::Forms, &rel, &data)?;
        }
    }
    Ok(())
}

fn dump_external(
    cfg: &Configuration,
    sink: &mut DumpSink,
    source: &MdObject,
    o: &md_model::ExternalObject,
    parent: Option<&md_model::ExternalObject>,
) -> Result<()> {
    let dir = paths::external_dir(cfg, source, o, parent);
    for s in &o.forms {
        if let Some(x) = s.form.as_ref().and_then(|f| write_form(cfg, s.id, f)) {
            put_files(sink, &format!("{dir}/Forms/{}", s.name), x)?;
        }
    }
    for n in &o.nested {
        dump_external(cfg, sink, source, n, Some(o))?;
    }
    Ok(())
}

fn load_external(
    cx: &LoadCtx,
    o: &mut md_model::ExternalObject,
    shared: &Arc<Shared>,
    misses: &mut FormMisses,
) {
    for f in &mut o.forms {
        f.form = load_form(cx, f.id, shared, misses);
    }
    for n in &mut o.nested {
        load_external(cx, n, shared, misses);
    }
}

#[doc(hidden)]
pub fn dump(cfg: &Configuration, sink: &mut DumpSink) -> Result<PartStatus> {
    let mut stack: Vec<&MdObject> = cfg.objects.iter().rev().collect();
    while let Some(o) = stack.pop() {
        if o.kind == MdKind::CommonForm
            && let Some(x) = o.form.as_ref().and_then(|f| write_form(cfg, o.id, f))
        {
            put_files(sink, &paths::object_dir(cfg, o), x)?;
        }
        for s in &o.forms {
            if let Some(x) = s.form.as_ref().and_then(|f| write_form(cfg, s.id, f)) {
                put_files(sink, &paths::sub_dir(cfg, o, s), x)?;
            }
        }
        for e in &o.external {
            dump_external(cfg, sink, o, e, None)?;
        }
        stack.extend(o.subsystems.iter().rev());
    }
    Ok(PartStatus::Written)
}

fn load_form(
    cx: &LoadCtx,
    id: Guid,
    shared: &Arc<Shared>,
    misses: &mut FormMisses,
) -> Option<Form> {
    let name = format!("{id}.0");
    let data = cx.entries.doc(&name).ok().flatten();
    let form = data.as_ref().and_then(|data| {
        let EntryData::Brace(doc) = &**data else {
            return None;
        };
        if !doc.bom || !doc.lead.is_empty() {
            return None;
        }
        let d = match decode::decode_form_with(&doc.root, shared.tables()) {
            Ok(d) => d,
            Err(failure) => {
                misses.failed(id, failure);
                return None;
            }
        };
        let events = match codecs_a::event_list(shared.tables(), d.events()) {
            Ok(Some(events)) => events,
            _ => Vec::new(),
        };
        if d.layout.strict && cx.opts.check_form_translation {
            let mut stats = upgrade::Stats::default();
            if let Err(refusal) = upgrade::translate(&d, &mut stats) {
                misses.untranslatable(d.layout.serialization, &refusal);
            } else if let Ok(tables) = cx.resource().upgrade_tables() {
                let n = upgrade::writer_set::table_bag_21_hits(&d, tables);
                if n > 0 {
                    misses.writer_set(d.layout.serialization, "table-bag-21", n);
                }
            }
        }
        let mut f = form_from_decoded(&d);
        f.events = events;
        f.shared = Some(FormShared::Native(Arc::<Shared>::clone(shared)));
        f.source = Some(if cx.opts.keep_source {
            FormSource::Doc(Arc::clone(data))
        } else {
            FormSource::Text(brace::write_doc(doc).into())
        });
        Some(f)
    });
    if !cx.opts.keep_source {
        cx.entries.forget(&name);
    }
    form
}

pub(crate) const SERIALIZATION_UUIDS: u32 = 10;

#[derive(Default)]
struct FormMisses(std::collections::BTreeMap<String, u32>);

impl FormMisses {
    fn add(&mut self, key: String) -> u32 {
        let n = self.0.entry(key).or_insert(0);
        *n = n.saturating_add(1);
        *n
    }

    fn failed(&mut self, id: Guid, failure: decode::Failure) {
        self.add("form:failed".to_string());
        match failure {
            decode::Failure::Shape => {}
            decode::Failure::Unsupported(s) => {
                if self.add(format!("form:serialization:{s}")) <= SERIALIZATION_UUIDS {
                    self.add(format!("form:serialization-uuid:{s}:{id}"));
                }
            }
            decode::Failure::Rejected(layout) => {
                if layout.strict {
                    self.add(format!("form:failed:{}", layout.serialization));
                }
            }
        }
    }

    fn untranslatable(&mut self, s: Serialization, refusal: &upgrade::Refusal) {
        self.add(format!("form:untranslatable:{s}"));
        self.add(format!("form:untranslatable:{s}:{refusal}"));
    }

    fn writer_set(&mut self, s: Serialization, rule: &str, n: usize) {
        let key = format!("form:writer-set:{rule}:{s}");
        for _ in 0..n {
            self.add(key.clone());
        }
    }
}

#[doc(hidden)]
pub fn load(cx: &LoadCtx, cfg: &mut Configuration) -> Result<()> {
    let shared = Arc::new(shared::build(cx, cfg)?);
    let mut misses = FormMisses::default();
    memory_budget::profile::progress_total(cfg.objects.len());
    for top in cfg.objects.iter_mut().rev() {
        let mut stack: Vec<&mut MdObject> = vec![top];
        while let Some(o) = stack.pop() {
            if o.kind == MdKind::CommonForm {
                o.form = load_form(cx, o.id, &shared, &mut misses);
            }
            for f in &mut o.forms {
                if f.kind == SubKind::Form {
                    f.form = load_form(cx, f.id, &shared, &mut misses);
                }
            }
            for e in &mut o.external {
                load_external(cx, e, &shared, &mut misses);
            }
            stack.extend(o.subsystems.iter_mut());
        }
        memory_budget::profile::progress_step();
    }
    for (key, count) in misses.0 {
        let n = cfg.diagnostics.misses.entry(key).or_insert(0);
        *n = n.saturating_add(count);
    }
    Ok(())
}

impl FormResolution for md_model::external::ExternalDocument {
    fn predefined_name(&self, _id: &brace::Guid) -> Option<&str> {
        None
    }
}

#[doc(hidden)]
pub fn read_external(context: &LoadCtx<'_>, id: Guid, shared: &Arc<Shared>) -> Result<Form> {
    let mut misses = FormMisses::default();
    let form = load_form(context, id, shared, &mut misses);
    context.entries.check_refused()?;
    let form = form.ok_or_else(|| crate::Error::Format {
        entry: format!("{id}.0"),
        what: format!("unsupported or malformed managed form: {:?}", misses.0),
    })?;
    if misses
        .0
        .keys()
        .any(|key| key.starts_with("form:untranslatable:"))
    {
        return Err(crate::Error::Format {
            entry: format!("{id}.0"),
            what: format!("form conversion refused: {:?}", misses.0),
        });
    }
    Ok(form)
}

pub(crate) mod tables;
