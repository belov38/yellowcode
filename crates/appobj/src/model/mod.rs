mod behavior;
mod extra;
mod kinds;
mod recorders;
mod stdattrs;
mod storage;
mod types;
mod words;

pub use behavior::*;
pub use extra::*;
pub use kinds::{KINDS, ObjKind};
pub use stdattrs::{StdAttr, std_attrs};
pub use storage::{ModelStorage, ObjStorage, std_fields as storage_fields};
pub use types::{TypeAtom, TypeSet};

use bsl_compiler::{CommonFlags, Reuse};
use bsl_prim::fold_name;
use md_model::{
    Child, ChildTag, Configuration, LocalString, MdKind, MdObject, MdRef, ModuleKind, Value,
};
use platform_catalog::messages::Lang;
use std::collections::HashMap;
use std::sync::Arc;

pub type Uuid16 = brace::Guid;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct ObjId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldRole {
    Standard,
    Attribute,
    Dimension,
    Resource,
    AddressingAttribute,
    AccountingFlag,
    Common,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Usage {
    #[default]
    ForItem,
    ForFolder,
    ForFolderAndItem,
}

#[derive(Clone, Debug)]
pub struct FieldDef {
    pub md: Option<Uuid16>,
    pub name: String,
    pub synonym: LocalString,
    pub std: Option<StdAttr>,
    pub role: FieldRole,
    pub types: TypeSet,
    pub usage: Usage,
    pub fill_check: bool,
    pub deny_incomplete: bool,
    pub indexed: bool,
}

#[derive(Clone, Debug)]
pub struct TabDef {
    pub std_list: Option<ibschema::storage::StdList>,
    pub md: Uuid16,
    pub name: String,
    pub synonym: LocalString,
    pub usage: Usage,
    pub fields: Vec<FieldDef>,
}

#[derive(Clone, Debug)]
pub struct EnumValueDef {
    pub md: Uuid16,
    pub name: String,
    pub synonym: LocalString,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjModules {
    pub object: bool,
    pub manager: bool,
    pub record_set: bool,
    pub value_manager: bool,
}

#[derive(Clone, Debug)]
pub struct ObjDef {
    pub id: ObjId,
    pub kind: ObjKind,
    pub md: Uuid16,
    pub name: String,
    pub synonym: LocalString,
    pub object_presentation: LocalString,
    pub record_presentation: LocalString,
    pub comment: String,
    pub fields: Vec<FieldDef>,
    pub value: Option<FieldDef>,
    pub common: Vec<FieldDef>,
    pub tabular: Vec<TabDef>,
    pub enum_values: Vec<EnumValueDef>,
    pub behavior: Behavior,
    pub generated: Vec<md_model::GeneratedType>,
    pub modules: ObjModules,
}

pub struct AppModel {
    pub config: Arc<Configuration>,
    pub script: md_model::ScriptVariant,
    pub lang_code: String,
    pub objects: Vec<ObjDef>,
    pub common_modules: Vec<CommonModuleDef>,
    pub session_params: Vec<SessionParamDef>,
    pub subscriptions: Vec<SubscriptionDef>,
    pub subsystems: Vec<SubsystemDef>,
    pub storage: Option<ModelStorage>,
    pub diagnostics: Vec<String>,
    pub unknown_words: Vec<String>,
    by_uuid: HashMap<Uuid16, ObjId>,
    tops: HashMap<Uuid16, usize>,
    by_name: HashMap<(ObjKind, String), ObjId>,
    common_by_name: HashMap<String, usize>,
    param_by_name: HashMap<String, usize>,
    subsystem_by_id: HashMap<Uuid16, usize>,
    kind_ranges: Vec<std::ops::Range<usize>>,
    empty: ObjDef,
}

fn text(c: &[md_model::Prop], name: &str) -> Option<String> {
    c.iter()
        .find(|p| p.name == name)
        .and_then(|p| match &p.value {
            Value::Text(t) => Some(t.clone()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
}

struct Ctx<'a> {
    cfg: &'a Configuration,
    by_type_id: &'a HashMap<Uuid16, ObjId>,
    diag: Vec<String>,
}

impl Ctx<'_> {
    fn types(&mut self, td: Option<&md_model::TypeDescription>) -> TypeSet {
        let map = self.by_type_id;
        let lookup = |g: Uuid16| map.get(&g).copied();
        match td {
            Some(td) => TypeSet::of_diag(self.cfg, td, &lookup, &mut self.diag),
            None => TypeSet::default(),
        }
    }

    fn common_attributes(&mut self, kind: ObjKind, o: &MdObject) -> Vec<FieldDef> {
        if !kind.is_reference() || kind == ObjKind::Enum {
            return Vec::new();
        }
        let full = format!("{}.{}", o.kind.as_str(), o.name);
        let cfg = self.cfg;
        let mut out = Vec::new();
        for ca in cfg
            .objects
            .iter()
            .filter(|c| c.kind == MdKind::CommonAttribute)
        {
            if crate::recordset::text(ca, "DataSeparation") == Some("Separate")
                || !crate::recordset::applies(ca, &full)
            {
                continue;
            }
            let td = match ca.prop("Type") {
                Some(Value::Type(t)) => Some(t),
                _ => None,
            };
            out.push(FieldDef {
                md: Some(ca.id),
                name: ca.name.clone(),
                synonym: ca.synonym.clone(),
                std: None,
                role: FieldRole::Common,
                types: self.types(td),
                usage: Usage::ForFolderAndItem,
                fill_check: crate::recordset::text(ca, "FillChecking") == Some("ShowError"),
                deny_incomplete: false,
                indexed: false,
            });
        }
        out
    }

    fn field(&mut self, c: &Child, role: FieldRole) -> FieldDef {
        FieldDef {
            md: Some(c.id),
            name: c.name.clone(),
            synonym: c.synonym.clone(),
            std: None,
            role,
            types: self.types(c.type_desc()),
            usage: text(&c.props, "Use").map_or(Usage::ForItem, |t| parse_usage(&t)),
            fill_check: text(&c.props, "FillChecking").is_some_and(|t| t == "ShowError"),
            deny_incomplete: text(&c.props, "DenyIncompleteValues").is_some_and(|t| t == "true"),
            indexed: text(&c.props, "Indexing").is_some_and(|t| t != "DontIndex"),
        }
    }

    fn flag(&mut self, c: &Child) -> FieldDef {
        FieldDef {
            types: TypeSet::of_atom(TypeAtom::Bool),
            usage: Usage::ForFolderAndItem,
            ..self.field(c, FieldRole::AccountingFlag)
        }
    }

    fn constant_value(&mut self, o: &MdObject) -> FieldDef {
        let td = match o.prop("Type") {
            Some(Value::Type(t)) => Some(t),
            _ => None,
        };
        FieldDef {
            md: Some(o.id),
            name: o.name.clone(),
            synonym: o.synonym.clone(),
            std: None,
            role: FieldRole::Attribute,
            types: self.types(td),
            usage: Usage::ForItem,
            fill_check: false,
            deny_incomplete: false,
            indexed: false,
        }
    }
}

fn role_of(tag: ChildTag) -> Option<FieldRole> {
    match tag {
        ChildTag::Attribute => Some(FieldRole::Attribute),
        ChildTag::Dimension => Some(FieldRole::Dimension),
        ChildTag::Resource => Some(FieldRole::Resource),
        ChildTag::AddressingAttribute => Some(FieldRole::AddressingAttribute),
        ChildTag::AccountingFlag => Some(FieldRole::AccountingFlag),
        _ => None,
    }
}

fn common_flags(o: &MdObject) -> CommonFlags {
    let b = |n: &str| o.prop(n).is_some_and(|v| matches!(v, Value::Bool(true)));
    CommonFlags {
        server: b("Server"),
        client_managed: b("ClientManagedApplication"),
        client_ordinary: b("ClientOrdinaryApplication"),
        external_connection: b("ExternalConnection"),
        server_call: b("ServerCall"),
        global: b("Global"),
        privileged: b("Privileged"),
        reuse: match o.prop("ReturnValuesReuse") {
            Some(Value::Text(t)) if t == "DuringRequest" => Reuse::DuringRequest,
            Some(Value::Text(t)) if t == "DuringSession" => Reuse::DuringSession,
            _ => Reuse::DontUse,
        },
    }
}

fn numerator_of<'a>(cfg: &'a Configuration, r: &MdRef) -> Option<&'a MdObject> {
    let name = r.name.rsplit('.').next().unwrap_or(&r.name);
    cfg.objects
        .iter()
        .filter(|o| o.kind == MdKind::DocumentNumerator)
        .find(|o| match r.id {
            Some(id) => o.id == id,
            None => fold_name(&o.name) == fold_name(name),
        })
}

fn with_nested(top: &MdObject) -> impl Iterator<Item = &MdObject> {
    let mut stack = vec![top];
    std::iter::from_fn(move || {
        let o = stack.pop()?;
        stack.extend(o.subsystems.iter().rev());
        Some(o)
    })
}

impl AppModel {
    pub fn build(config: Arc<Configuration>) -> crate::error::Result<AppModel> {
        let cfg: &Configuration = &config;
        let script = cfg.script_variant();
        let lock = cfg.data_lock_control_mode();
        let mut diagnostics = Vec::new();

        let mut unknown_words = Vec::new();
        let mut of_common = None;
        for o in &cfg.objects {
            if let Some(what) = words::unknown(o) {
                if o.kind == MdKind::CommonAttribute && of_common.is_none() {
                    of_common = Some(what.clone());
                }
                unknown_words.push(what);
            }
        }

        let mut src: Vec<(ObjKind, &MdObject)> = Vec::new();
        let mut kind_ranges = Vec::with_capacity(KINDS.len());
        for k in KINDS {
            let start = src.len();
            src.extend(
                cfg.objects
                    .iter()
                    .filter(|o| ObjKind::of_md(o.kind) == Some(k))
                    .map(|o| (k, o)),
            );
            kind_ranges.push(start..src.len());
        }
        let mut tops = HashMap::new();
        for (at, top) in config.objects.iter().enumerate() {
            for o in with_nested(top) {
                tops.entry(o.id).or_insert(at);
            }
        }
        let mut by_uuid = HashMap::new();
        let mut by_name = HashMap::new();
        let mut by_type_id = HashMap::new();
        for (i, (k, o)) in src.iter().enumerate() {
            let id = ObjId(i as u32);
            if *by_uuid.entry(o.id).or_insert(id) != id {
                diagnostics.push(format!("duplicate uuid of {} {}", k.name(Lang::En), o.name));
            }
            let key = (*k, fold_name(&o.name));
            if *by_name.entry(key).or_insert(id) != id {
                diagnostics.push(format!("duplicate name: {}.{}", k.name(Lang::En), o.name));
            }
            for g in o.generated_types.iter().filter(|g| g.category == "Ref") {
                by_type_id.entry(g.type_id).or_insert(id);
            }
        }

        let resolve = |r: &MdRef| -> Option<Uuid16> {
            if let Some(id) = r.id {
                return Some(id);
            }
            let (w, n) = r.name.split_once('.')?;
            let k = ObjKind::from_word(w)?;
            let id = by_name.get(&(k, fold_name(n)))?;
            src.get(id.0 as usize).map(|(_, o)| o.id)
        };

        let numerator = |r: &MdRef| numerator_of(cfg, r);

        let recorder_docs = recorders::index(&src, &by_uuid, &resolve, &mut diagnostics);

        let mut cx = Ctx {
            cfg,
            by_type_id: &by_type_id,
            diag: Vec::new(),
        };
        let mut unknown_words = Vec::new();
        let mut objects = Vec::with_capacity(src.len());
        for (i, (kind, o)) in src.iter().enumerate() {
            let id = ObjId(i as u32);
            let mut unknown = Vec::new();
            let mut behavior = behavior::parse(*kind, o, lock, &resolve, &numerator, &mut unknown);
            behavior.unknown = unknown
                .first()
                .cloned()
                .or_else(|| words::unknown(o))
                .or_else(|| of_common.clone());
            behavior.exchange_date = config.compatibility_mode().has_exchange_date();
            unknown_words.append(&mut unknown);
            let owners: Vec<ObjId> = behavior
                .owners
                .iter()
                .filter_map(|u| by_uuid.get(u).copied())
                .collect();
            let mut journal_docs = Vec::new();
            let mut journal_number = None;
            if *kind == ObjKind::DocumentJournal {
                if let Some(Value::RefList(docs)) = o.prop("RegisteredDocuments") {
                    for d in docs {
                        match resolve(d).and_then(|u| by_uuid.get(&u).copied()) {
                            Some(did)
                                if src
                                    .get(did.0 as usize)
                                    .is_some_and(|(k, _)| *k == ObjKind::Document) =>
                            {
                                journal_docs.push(did)
                            }
                            _ => diagnostics.push(format!(
                                "DocumentJournal {}: a registered document is not resolved",
                                o.name
                            )),
                        }
                    }
                }
                let mut numbers = journal_docs.iter().filter_map(|d| {
                    let (k, doc) = src.get(d.0 as usize)?;
                    Some(stdattrs::number_type(&behavior::parse(
                        *k,
                        doc,
                        lock,
                        &resolve,
                        &numerator,
                        &mut Vec::new(),
                    )))
                });
                if let Some(first) = numbers.next()
                    && numbers.all(|n| n == first)
                {
                    journal_number = Some(first);
                }
            }
            let sequence_docs: Vec<ObjId> = match o.prop("Documents") {
                Some(Value::RefList(docs)) if *kind == ObjKind::Sequence => docs
                    .iter()
                    .filter_map(|d| by_uuid.get(&resolve(d)?).copied())
                    .filter(|d| {
                        src.get(d.0 as usize)
                            .is_some_and(|(k, _)| *k == ObjKind::Document)
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let sx = stdattrs::StdCtx {
                kind: *kind,
                me: id,
                owners: &owners,
                recorder_docs: if *kind == ObjKind::Sequence {
                    &sequence_docs
                } else {
                    recorder_docs.get(i).map_or(&[], Vec::as_slice)
                },
                journal_docs: &journal_docs,
                journal_number,
                script,
            };
            let mut fields = stdattrs::std_fields(o, &behavior, &sx);
            let mut tabular = Vec::new();
            let mut enum_values = Vec::new();
            for c in &o.children {
                match c.tag {
                    ChildTag::TabularSection => {
                        let len = text(&c.props, "LineNumberLength")
                            .and_then(|t| t.parse().ok())
                            .unwrap_or(9);
                        let mut tf = vec![stdattrs::line_number_field(script, len)];
                        for a in c.children.iter().filter(|a| a.tag == ChildTag::Attribute) {
                            tf.push(cx.field(a, FieldRole::Attribute));
                        }
                        tabular.push(TabDef {
                            std_list: None,
                            md: c.id,
                            name: c.name.clone(),
                            synonym: c.synonym.clone(),
                            usage: text(&c.props, "Use")
                                .map_or(Usage::ForItem, |t| parse_usage(&t)),
                            fields: tf,
                        });
                    }
                    ChildTag::EnumValue => enum_values.push(EnumValueDef {
                        md: c.id,
                        name: c.name.clone(),
                        synonym: c.synonym.clone(),
                    }),
                    t => {
                        if let Some(role) = role_of(t) {
                            fields.push(if role == FieldRole::AccountingFlag {
                                cx.flag(c)
                            } else {
                                cx.field(c, role)
                            });
                        }
                    }
                }
            }
            let has = |k| o.module(k).is_some();
            let value = (*kind == ObjKind::Constant).then(|| cx.constant_value(o));
            let common = cx.common_attributes(*kind, o);
            objects.push(ObjDef {
                id,
                kind: *kind,
                md: o.id,
                name: o.name.clone(),
                synonym: o.synonym.clone(),
                object_presentation: match o.prop("ObjectPresentation") {
                    Some(Value::LStr(s)) => s.clone(),
                    _ => LocalString::default(),
                },
                record_presentation: match o.prop("RecordPresentation") {
                    Some(Value::LStr(s)) => s.clone(),
                    _ => LocalString::default(),
                },
                comment: o.comment.clone(),
                fields,
                value,
                common,
                tabular,
                enum_values,
                behavior,
                generated: o.generated_types.clone(),
                modules: ObjModules {
                    object: has(ModuleKind::ObjectModule),
                    manager: has(ModuleKind::ManagerModule),
                    record_set: has(ModuleKind::RecordSetModule),
                    value_manager: has(ModuleKind::ValueManagerModule),
                },
            });
        }

        for (_, s) in src.iter().filter(|(k, _)| *k == ObjKind::Sequence) {
            if let Some(Value::RefList(docs)) = s.prop("Documents") {
                for d in docs {
                    let Some(did) = resolve(d).and_then(|u| by_uuid.get(&u).copied()) else {
                        continue;
                    };
                    if let Some(doc) = objects
                        .get_mut(did.0 as usize)
                        .filter(|d| d.kind == ObjKind::Document)
                    {
                        doc.behavior.sequences.push(s.id);
                    }
                }
            }
            let mut dimensions = s
                .children
                .iter()
                .filter(|c| c.tag == md_model::ChildTag::Dimension)
                .peekable();
            let mapped = dimensions.peek().is_none()
                || dimensions.any(|d| {
                    matches!(d.prop("RegisterRecordsMap"), Some(Value::RefList(m)) if !m.is_empty())
                });
            if let Some(Value::RefList(registers)) = s.prop("RegisterRecords")
                && mapped
                && !registers.is_empty()
            {
                if let Some(o) = by_uuid
                    .get(&s.id)
                    .and_then(|id| objects.get_mut(id.0 as usize))
                {
                    o.behavior.moves_back = true;
                }
                for r in registers {
                    if let Some(register) = resolve(r)
                        .and_then(|u| by_uuid.get(&u))
                        .and_then(|id| objects.get_mut(id.0 as usize))
                    {
                        register.behavior.bounded_sequences.push(s.id);
                    }
                }
            }
        }

        let mut common_modules = Vec::new();
        let mut session_params = Vec::new();
        let mut subscriptions = Vec::new();
        let mut common_by_name = HashMap::new();
        let mut param_by_name = HashMap::new();
        for o in &cfg.objects {
            match o.kind {
                MdKind::CommonModule => {
                    let has_text = o
                        .module(ModuleKind::Module)
                        .is_some_and(|m| !m.text().trim().is_empty());
                    match common_by_name.entry(fold_name(&o.name)) {
                        std::collections::hash_map::Entry::Occupied(_) => {
                            diagnostics.push(format!("duplicate name: CommonModule.{}", o.name));
                        }
                        std::collections::hash_map::Entry::Vacant(v) => {
                            v.insert(common_modules.len());
                        }
                    }
                    common_modules.push(CommonModuleDef {
                        md: o.id,
                        name: o.name.clone(),
                        flags: common_flags(o),
                        has_text,
                    });
                }
                MdKind::SessionParameter => {
                    let td = match o.prop("Type") {
                        Some(Value::Type(t)) => Some(t),
                        _ => None,
                    };
                    match param_by_name.entry(fold_name(&o.name)) {
                        std::collections::hash_map::Entry::Occupied(_) => {
                            diagnostics
                                .push(format!("duplicate name: SessionParameter.{}", o.name));
                        }
                        std::collections::hash_map::Entry::Vacant(v) => {
                            v.insert(session_params.len());
                        }
                    }
                    let types = cx.types(td);
                    session_params.push(SessionParamDef {
                        md: o.id,
                        name: o.name.clone(),
                        synonym: o.synonym.clone(),
                        types,
                    });
                }
                MdKind::EventSubscription => {
                    let td = match o.prop("Source") {
                        Some(Value::Type(t)) => Some(t),
                        _ => None,
                    };
                    let source = cx.types(td);
                    let full = text(&o.props, "Handler").unwrap_or_default();
                    let parts: Vec<&str> = full.split('.').collect();
                    let handler = match parts.as_slice() {
                        [_, m, f] => (m.to_string(), f.to_string()),
                        _ => {
                            cx.diag.push(format!(
                                "event subscription {}: unusual handler {full:?}",
                                o.name
                            ));
                            (String::new(), full.clone())
                        }
                    };
                    subscriptions.push(SubscriptionDef {
                        md: o.id,
                        name: o.name.clone(),
                        source,
                        event: text(&o.props, "Event").unwrap_or_default(),
                        handler,
                    });
                }
                _ => {}
            }
        }
        let subsystems = extra::subsystem_tree(cfg);
        let mut subsystem_by_id = HashMap::new();
        for (k, def) in subsystems.iter().enumerate() {
            if let Some(o) = extra::subsystem_object(cfg, def) {
                subsystem_by_id.entry(o.id).or_insert(k);
            }
        }
        diagnostics.extend(cx.diag);
        diagnostics.sort();
        diagnostics.dedup();

        let empty = ObjDef {
            id: ObjId(u32::MAX),
            kind: ObjKind::Catalog,
            md: Uuid16::NIL,
            name: String::new(),
            synonym: LocalString::default(),
            object_presentation: LocalString::default(),
            record_presentation: LocalString::default(),
            comment: String::new(),
            fields: Vec::new(),
            value: None,
            common: Vec::new(),
            tabular: Vec::new(),
            enum_values: Vec::new(),
            behavior: Behavior::default(),
            generated: Vec::new(),
            modules: ObjModules::default(),
        };
        let lang_code = config
            .default_language()
            .and_then(|l| l.props.iter().find(|p| p.name == "LanguageCode"))
            .and_then(|p| match &p.value {
                Value::Text(t) if !t.is_empty() => Some(t.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "ru".to_string());
        Ok(AppModel {
            config,
            script,
            lang_code,
            objects,
            common_modules,
            session_params,
            subscriptions,
            subsystems,
            storage: None,
            diagnostics,
            unknown_words,
            by_uuid,
            tops,
            by_name,
            common_by_name,
            param_by_name,
            subsystem_by_id,
            kind_ranges,
            empty,
        })
    }

    pub fn obj(&self, id: ObjId) -> &ObjDef {
        self.objects.get(id.0 as usize).unwrap_or(&self.empty)
    }

    pub fn by_uuid(&self, md: Uuid16) -> Option<ObjId> {
        self.by_uuid.get(&md).copied()
    }

    pub fn object_of(&self, md: Uuid16) -> Option<&MdObject> {
        let top = self.config.objects.get(*self.tops.get(&md)?)?;
        with_nested(top).find(|o| o.id == md)
    }

    pub fn find(&self, kind: ObjKind, name: &str) -> Option<ObjId> {
        self.by_name.get(&(kind, fold_name(name))).copied()
    }

    pub fn of_kind(&self, kind: ObjKind) -> impl Iterator<Item = &ObjDef> {
        self.kind_ranges
            .get(kind.index())
            .and_then(|r| self.objects.get(r.clone()))
            .unwrap_or(&[])
            .iter()
    }

    pub fn common_module(&self, name: &str) -> Option<&CommonModuleDef> {
        self.common_by_name
            .get(&fold_name(name))
            .and_then(|i| self.common_modules.get(*i))
    }

    pub fn session_param(&self, name: &str) -> Option<(usize, &SessionParamDef)> {
        let i = *self.param_by_name.get(&fold_name(name))?;
        self.session_params.get(i).map(|p| (i, p))
    }

    pub fn subsystem(&self, k: usize) -> Option<&MdObject> {
        extra::subsystem_object(&self.config, self.subsystems.get(k)?)
    }

    pub fn subsystem_by_uuid(&self, md: Uuid16) -> Option<usize> {
        self.subsystem_by_id.get(&md).copied()
    }

    fn find_subsystem(&self, seg: &[&str]) -> Option<MdPath> {
        let (pairs, rest) = seg.as_chunks::<2>();
        if !rest.is_empty() {
            return None;
        }
        let mut at: Option<usize> = None;
        for [word, name] in pairs {
            if !matches!(fold_name(word).as_str(), "подсистема" | "subsystem") {
                return None;
            }
            let want = fold_name(name);
            let named = |k: usize| {
                self.subsystem(k)
                    .is_some_and(|o| fold_name(&o.name) == want)
            };
            at = Some(match at {
                None => (0..self.subsystems.len()).find(|&k| {
                    self.subsystems.get(k).is_some_and(|d| d.parent.is_none()) && named(k)
                })?,
                Some(parent) => self
                    .subsystems
                    .get(parent)?
                    .children
                    .iter()
                    .copied()
                    .find(|&k| named(k))?,
            });
        }
        at.map(MdPath::Subsystem)
    }

    pub fn find_full_name(&self, full: &str) -> Option<MdPath> {
        let seg: Vec<&str> = full.split('.').collect();
        let word = fold_name(seg.first()?);
        if matches!(word.as_str(), "httpсервис" | "httpservice") {
            let name = fold_name(seg.get(1)?);
            let (s, service) = self
                .config
                .objects
                .iter()
                .enumerate()
                .find(|(_, o)| o.kind == MdKind::HTTPService && fold_name(&o.name) == name)?;
            if seg.len() == 2 {
                return Some(MdPath::Other(s));
            }
            if !matches!(seg.len(), 4 | 6)
                || !matches!(fold_name(seg.get(2)?).as_str(), "шаблонurl" | "urltemplate")
            {
                return None;
            }
            let name = fold_name(seg.get(3)?);
            let u = service
                .children
                .iter()
                .position(|c| c.tag == ChildTag::URLTemplate && fold_name(&c.name) == name)?;
            if seg.len() == 4 {
                return Some(MdPath::HttpUrlTemplate(s, u));
            }
            if !matches!(fold_name(seg.get(4)?).as_str(), "метод" | "method") {
                return None;
            }
            let name = fold_name(seg.get(5)?);
            return service
                .children
                .get(u)?
                .children
                .iter()
                .position(|c| c.tag == ChildTag::Method && fold_name(&c.name) == name)
                .map(|m| MdPath::HttpMethod(s, u, m));
        }
        if matches!(word.as_str(), "webсервис" | "webservice") {
            let name = fold_name(seg.get(1)?);
            let (s, service) = self
                .config
                .objects
                .iter()
                .enumerate()
                .find(|(_, o)| o.kind == MdKind::WebService && fold_name(&o.name) == name)?;
            if seg.len() == 2 {
                return Some(MdPath::Other(s));
            }
            if !matches!(seg.len(), 4 | 6)
                || !matches!(fold_name(seg.get(2)?).as_str(), "операция" | "operation")
            {
                return None;
            }
            let name = fold_name(seg.get(3)?);
            let u = service
                .children
                .iter()
                .position(|c| c.tag == ChildTag::Operation && fold_name(&c.name) == name)?;
            if seg.len() == 4 {
                return Some(MdPath::WebOperation(s, u));
            }
            if !matches!(fold_name(seg.get(4)?).as_str(), "параметр" | "parameter") {
                return None;
            }
            let name = fold_name(seg.get(5)?);
            return service
                .children
                .get(u)?
                .children
                .iter()
                .position(|c| c.tag == ChildTag::Parameter && fold_name(&c.name) == name)
                .map(|m| MdPath::WebParameter(s, u, m));
        }
        if matches!(word.as_str(), "подсистема" | "subsystem") {
            return self.find_subsystem(&seg);
        }
        match (word.as_str(), seg.len()) {
            ("конфигурация" | "configuration", 1) => {
                return Some(MdPath::Configuration);
            }
            ("общиймодуль" | "commonmodule", 2) => {
                return self
                    .common_by_name
                    .get(&fold_name(seg.get(1)?))
                    .map(|i| MdPath::CommonModule(*i));
            }
            ("параметрсеанса" | "sessionparameter", 2) => {
                return self
                    .session_param(seg.get(1)?)
                    .map(|(i, _)| MdPath::SessionParam(i));
            }
            ("подписканасобытие" | "eventsubscription", 2) => {
                let n = fold_name(seg.get(1)?);
                return self
                    .subscriptions
                    .iter()
                    .position(|s| fold_name(&s.name) == n)
                    .map(MdPath::Subscription);
            }
            _ => {}
        }
        let kind = ObjKind::from_word(seg.first()?)?;
        let id = self.find(kind, seg.get(1)?)?;
        let o = self.obj(id);
        let member = |fields: &[FieldDef], role: &[FieldRole], name: &str| {
            let n = fold_name(name);
            fields
                .iter()
                .position(|f| f.std.is_none() && role.contains(&f.role) && fold_name(&f.name) == n)
        };
        let roles = |w: &str| -> Option<&'static [FieldRole]> {
            match fold_name(w).as_str() {
                "реквизит" | "attribute" => Some(&[FieldRole::Attribute]),
                "измерение" | "dimension" => Some(&[FieldRole::Dimension]),
                "ресурс" | "resource" => Some(&[FieldRole::Resource]),
                "реквизитадресации" | "addressingattribute" => {
                    Some(&[FieldRole::AddressingAttribute])
                }
                _ => None,
            }
        };
        let is_tab = |w: &str| matches!(fold_name(w).as_str(), "табличнаячасть" | "tabularsection");
        match seg.len() {
            2 => Some(MdPath::Object(id)),
            4 => {
                let (w, n) = (seg.get(2)?, seg.get(3)?);
                if let Some(r) = roles(w) {
                    member(&o.fields, r, n).map(|i| MdPath::Field(id, None, i))
                } else if is_tab(w) {
                    let nn = fold_name(n);
                    o.tabular
                        .iter()
                        .position(|t| fold_name(&t.name) == nn)
                        .map(|i| MdPath::Tabular(id, i))
                } else if matches!(fold_name(w).as_str(), "форма" | "form") {
                    let nn = fold_name(n);
                    self.config
                        .objects
                        .iter()
                        .find(|m| m.id == o.md)?
                        .forms
                        .iter()
                        .position(|f| fold_name(&f.name) == nn)
                        .map(|i| MdPath::Form(id, i))
                } else if matches!(fold_name(w).as_str(), "команда" | "command") {
                    let nn = fold_name(n);
                    self.config
                        .objects
                        .iter()
                        .find(|m| m.id == o.md)?
                        .children
                        .iter()
                        .position(|c| c.tag == ChildTag::Command && fold_name(&c.name) == nn)
                        .map(|i| MdPath::Command(id, i))
                } else if matches!(fold_name(w).as_str(), "графа" | "column")
                    && o.kind == ObjKind::DocumentJournal
                {
                    let nn = fold_name(n);
                    self.config
                        .objects
                        .iter()
                        .find(|m| m.id == o.md)?
                        .children
                        .iter()
                        .position(|c| c.tag == ChildTag::Column && fold_name(&c.name) == nn)
                        .map(|i| MdPath::Column(id, i))
                } else if let Some(tag) = flag_tag(w).filter(|_| o.kind == ObjKind::ChartOfAccounts)
                {
                    let nn = fold_name(n);
                    self.config
                        .objects
                        .iter()
                        .find(|m| m.id == o.md)?
                        .children
                        .iter()
                        .position(|c| c.tag == tag && fold_name(&c.name) == nn)
                        .map(|i| MdPath::Flag(id, i))
                } else if matches!(fold_name(w).as_str(), "макет" | "template") {
                    let nn = fold_name(n);
                    self.config
                        .objects
                        .iter()
                        .find(|m| m.id == o.md)?
                        .templates
                        .iter()
                        .position(|t| fold_name(&t.name) == nn)
                        .map(|i| MdPath::Template(id, i))
                } else if matches!(fold_name(w).as_str(), "значениеперечисления" | "enumvalue")
                {
                    let nn = fold_name(n);
                    o.enum_values
                        .iter()
                        .position(|v| fold_name(&v.name) == nn)
                        .map(|i| MdPath::EnumValue(id, i))
                } else {
                    None
                }
            }
            6 if is_tab(seg.get(2)?) => {
                let nn = fold_name(seg.get(3)?);
                let ti = o.tabular.iter().position(|t| fold_name(&t.name) == nn)?;
                let r = roles(seg.get(4)?)?;
                let t = o.tabular.get(ti)?;
                member(&t.fields, r, seg.get(5)?).map(|i| MdPath::Field(id, Some(ti), i))
            }
            _ => None,
        }
    }
}

fn flag_tag(word: &str) -> Option<ChildTag> {
    match fold_name(word).as_str() {
        "признакучета" | "accountingflag" => Some(ChildTag::AccountingFlag),
        "признакучетасубконто" | "extdimensionaccountingflag" => {
            Some(ChildTag::ExtDimensionAccountingFlag)
        }
        _ => None,
    }
}
