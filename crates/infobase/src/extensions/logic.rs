use super::cas::CasSource;
use super::cfe::{self, CfeEntry, RowEntry};
use super::zipped::{ZippedInfo, zipped_info};
use brace::{Guid, Node};
use mdconf::EntrySource;
use mdconf::extension_header::{InstalledHeader, ObjectBelonging};
use mdconf::extension_objects::ModuleReadFailure;
use mdconf::extension_reader::ExtensionRoot;
use mdconf::{Configuration, ConfigurationExt, LoadOptions, LoadProfile};
use memory_budget::{Category, Limits, MemoryBudget};
use onecd::{BlobVal, Value};
use std::path::Path;
use std::sync::Arc;

const BUDGET: u64 = 512 << 20;
const MAX_EXTENSIONS: usize = super::MAX_ITEMS;
const MAX_INTERCEPTS: usize = 65_536;
const MAX_MANAGER_BYTES: usize = 64 << 20;
const MAX_MANAGERS: usize = 65_536;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionLogic {
    pub extensions: Vec<ExtensionFacts>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ExtensionFacts {
    pub name: String,
    pub intercepts: Vec<Intercept>,
    pub subscriptions: Vec<String>,
    pub unreadable: Option<String>,
    pub row: Result<ExtensionRow, String>,
    pub info: Result<ZippedInfo, String>,
    pub version: Result<String, String>,
    pub structure: Result<ExtensionStructure, String>,
    pub managers: Result<Vec<ManagerSource>, String>,
    pub modules: Result<Vec<ModuleSource>, String>,
    pub data: Result<Arc<[u8]>, String>,
    pub own_entries: Vec<(String, String, Guid)>,
    pub adopted_forms: Vec<AdoptedFormSource>,
    pub has_borrowed_subobjects: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdoptedFormEvent {
    pub event_guid: Guid,
    pub handler: String,
    pub call_type: u8,
}

#[derive(Clone, PartialEq, Eq)]
pub struct AdoptedFormSource {
    pub owner_kind: String,
    pub owner_name: String,
    pub form_name: String,
    pub base_form_id: Option<Guid>,
    pub ext_form_id: Guid,
    pub form_xml: String,
    pub source: String,
    pub events: Vec<AdoptedFormEvent>,
}

impl std::fmt::Debug for AdoptedFormSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdoptedFormSource")
            .field("owner_kind", &self.owner_kind)
            .field("owner_name", &self.owner_name)
            .field("form_name", &self.form_name)
            .field("base_form_id", &self.base_form_id)
            .field("ext_form_id", &self.ext_form_id)
            .field("form_xml_bytes", &self.form_xml.len())
            .field("source_bytes", &self.source.len())
            .field("events", &self.events)
            .finish()
    }
}

impl std::fmt::Debug for ExtensionFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionFacts")
            .field("name", &self.name)
            .field("intercepts", &self.intercepts)
            .field("subscriptions", &self.subscriptions)
            .field("unreadable", &self.unreadable)
            .field("row", &self.row)
            .field("info", &self.info)
            .field("version", &self.version)
            .field("structure", &self.structure)
            .field("managers", &self.managers)
            .field("modules", &self.modules)
            .field(
                "data",
                &self
                    .data
                    .as_ref()
                    .map(|bytes| format!("{} bytes", bytes.len())),
            )
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ManagerSource {
    pub kind: String,
    pub object: String,
    pub borrowed: bool,
    pub text: String,
}

impl std::fmt::Debug for ManagerSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use sha2::{Digest, Sha256};
        let digest: [u8; 32] = Sha256::digest(self.text.as_bytes()).into();
        let short: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
        f.debug_struct("ManagerSource")
            .field("kind", &self.kind)
            .field("object", &self.object)
            .field("borrowed", &self.borrowed)
            .field(
                "text",
                &format_args!("{} bytes, sha256 {short}…", self.text.len()),
            )
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ModuleSource {
    pub entry_id: Guid,
    pub kind: String,
    pub object: String,
    pub module: String,
    pub text: String,
}

impl std::fmt::Debug for ModuleSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use sha2::{Digest, Sha256};
        let digest: [u8; 32] = Sha256::digest(self.text.as_bytes()).into();
        let short: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
        f.debug_struct("ModuleSource")
            .field("kind", &self.kind)
            .field("object", &self.object)
            .field("module", &self.module)
            .field(
                "text",
                &format_args!("{} bytes, sha256 {short}…", self.text.len()),
            )
            .finish()
    }
}

impl Default for ExtensionFacts {
    fn default() -> Self {
        fn not_read<T>() -> Result<T, String> {
            Err("not read".to_string())
        }
        ExtensionFacts {
            name: String::new(),
            intercepts: Vec::new(),
            subscriptions: Vec::new(),
            unreadable: None,
            row: not_read(),
            info: not_read(),
            version: not_read(),
            structure: not_read(),
            managers: not_read(),
            modules: not_read(),
            data: not_read(),
            own_entries: Vec::new(),
            adopted_forms: Vec::new(),
            has_borrowed_subobjects: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtensionRow {
    pub id: Guid,
    pub order: i64,
    pub purpose_code: i64,
    pub scope_code: i64,
    pub distributed: bool,
    pub master_node_empty: bool,
}

impl ExtensionRow {
    pub fn sort_key(&self) -> (bool, i64, i64, i64) {
        (
            self.master_node_empty,
            self.purpose_code,
            self.scope_code,
            self.order,
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionStructure {
    pub own: Vec<Guid>,
    pub changed: Vec<(String, String)>,
    pub role_rights: Vec<String>,
    pub tops: Vec<ExtensionTop>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionTop {
    pub kind: String,
    pub name: String,
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intercept {
    pub module: String,
    pub annotation: &'static str,
    pub method: String,
    pub target: String,
}

impl ExtensionFacts {
    pub fn intercepts_on_server(&self) -> bool {
        !self.intercepts.is_empty()
            || self
                .adopted_forms
                .iter()
                .any(|f| form_intercepts_on_server(&f.source))
    }

    fn leaves_unchanged(&self, top: &ExtensionTop) -> bool {
        let same = |kind: &str, object: &str| kind == top.kind && object == top.name;
        let changed = match &self.structure {
            Ok(s) => s.changed.iter().any(|(k, n)| same(k, n)),
            Err(_) => true,
        };
        let managed = match &self.managers {
            Ok(m) => m.iter().any(|m| same(&m.kind, &m.object)),
            Err(_) => true,
        };
        let moduled = match &self.modules {
            Ok(m) => m.iter().any(|m| same(&m.kind, &m.object)),
            Err(_) => true,
        };
        let formed = self
            .adopted_forms
            .iter()
            .any(|f| same(&f.owner_kind, &f.owner_name));
        !top.own
            && !changed
            && !managed
            && !moduled
            && !formed
            && !self
                .intercepts
                .iter()
                .any(|i| i.module.starts_with(&format!("{}.{}.", top.kind, top.name)))
    }
}

impl ExtensionLogic {
    pub fn lost_role_rights(&self) -> Vec<(String, String)> {
        self.extensions
            .iter()
            .filter(|e| !matches!(&e.info, Ok(info) if !info.active))
            .filter_map(|e| Some((e, e.structure.as_ref().ok()?)))
            .flat_map(|(e, s)| s.role_rights.iter().map(|r| (e.name.clone(), r.clone())))
            .collect()
    }

    pub fn served_refusal(&self) -> Option<String> {
        const OWN: [&str; 13] = [
            "Role",
            "CommonModule",
            "DataProcessor",
            "WebService",
            "XDTOPackage",
            "Catalog",
            "Report",
            "Subsystem",
            "CommonCommand",
            "EventSubscription",
            "CommonPicture",
            "CommonTemplate",
            "CommandGroup",
        ];
        const BORROWED: [&str; 12] = [
            "Language",
            "CommonModule",
            "Catalog",
            "Document",
            "Enum",
            "InformationRegister",
            "AccumulationRegister",
            "Constant",
            "ChartOfCharacteristicTypes",
            "Subsystem",
            "Report",
            "DataProcessor",
        ];
        for e in &self.extensions {
            let name = &e.name;
            if let Some(why) = &e.unreadable {
                return Some(format!("{name}: {why}"));
            }
            let (row, info, structure) = match (&e.row, &e.info, &e.structure) {
                (Ok(r), Ok(i), Ok(s)) => (r, i, s),
                (Err(why), _, _) | (_, Err(why), _) | (_, _, Err(why)) => {
                    return Some(format!("{name}: {why}"));
                }
            };
            if !matches!(row.purpose_code, 0..=2) || row.scope_code != 1 || row.distributed {
                return Some(format!(
                    "{name}: purpose {}, scope {}, distributed {}",
                    row.purpose_code, row.scope_code, row.distributed
                ));
            }
            if !info.security_profile.is_empty() {
                return Some(format!("{name}: has a security profile"));
            }
            if !info.active {
                continue;
            }
            if e.has_borrowed_subobjects {
                return Some(format!("{name}: has adopted forms or subobjects"));
            }
            if let Some(why) = structure.tops.iter().find_map(|t| {
                let observed = if t.own {
                    OWN.contains(&t.kind.as_str())
                } else {
                    BORROWED.contains(&t.kind.as_str()) || e.leaves_unchanged(t)
                };
                let whose = if t.own { "own" } else { "borrowed" };
                (!observed).then(|| format!("{name}: its {whose} {} {}", t.kind, t.name))
            }) {
                return Some(why);
            }
        }
        None
    }

    pub fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }

    pub fn read(path: &Path) -> ExtensionLogic {
        match read_all(path, cfe::MAX_KEPT_BYTES) {
            Ok(logic) => logic,
            Err(why) => ExtensionLogic {
                extensions: vec![ExtensionFacts {
                    unreadable: Some(why),
                    ..Default::default()
                }],
            },
        }
    }
}

fn read_all(path: &Path, kept_limit: u64) -> Result<ExtensionLogic, String> {
    let budget = MemoryBudget::new(Limits::new(BUDGET));
    let db = onecd::Database::open(
        path,
        onecd::OpenOptions {
            memory_budget: Some(budget.clone()),
            locking: onecd::Locking::None,
            ..onecd::OpenOptions::read_only()
        },
    )
    .map_err(|e| format!("the base: {e}"))?;
    let txn = db.read();
    let Some(info) = txn
        .find_table("_ExtensionsInfo")
        .map_err(|e| format!("_ExtensionsInfo: {e}"))?
    else {
        return Ok(ExtensionLogic::default());
    };
    let mut rows = Vec::new();
    for slot in 1..info.num_slots() {
        let Some(row) = info
            .get_managed(slot, &budget, Category::Metadata, super::ROW_BYTES)
            .map_err(|e| format!("_ExtensionsInfo: {e}"))?
        else {
            continue;
        };
        if rows.len() == MAX_EXTENSIONS {
            return Err(format!("more than {MAX_EXTENSIONS} extensions"));
        }
        rows.push((row_columns(&row), row_facts(&info, &row, &budget)));
    }
    let mut extensions = Vec::with_capacity(rows.len());
    let mut kept = 0u64;
    for row in rows {
        let (columns, row) = row;
        let mut facts = match row {
            Ok((name, info, Some(generation))) => {
                let mut facts = extension(&txn, &budget, name, generation);
                facts.info = info;
                facts.data = cfe::keep(&mut kept, facts.data, kept_limit);
                facts
            }
            Ok((name, info, None)) => ExtensionFacts {
                name,
                unreadable: Some("no applied copy in ConfigCAS".into()),
                info,
                ..Default::default()
            },
            Err((name, why)) => ExtensionFacts {
                name,
                unreadable: Some(why.clone()),
                info: Err(why),
                ..Default::default()
            },
        };
        facts.row = columns;
        extensions.push(facts);
    }
    Ok(ExtensionLogic { extensions })
}

type RowFacts = Result<(String, Result<ZippedInfo, String>, Option<[u8; 20]>), (String, String)>;

fn integer(value: Option<&Value>) -> Option<i64> {
    let Some(Value::Numeric(n)) = value else {
        return None;
    };
    if n.scale() != 0 {
        return None;
    }
    let abs = n
        .digits()
        .iter()
        .try_fold(0i64, |n, d| n.checked_mul(10)?.checked_add(i64::from(*d)))?;
    Some(if n.is_negative() { -abs } else { abs })
}

fn row_columns(row: &[Value]) -> Result<ExtensionRow, String> {
    let id = match row.first() {
        Some(Value::Binary(id)) => <[u8; 16]>::try_from(id.as_slice())
            .map(|id| ibschema::values::RefId(id).to_uuid())
            .map_err(|_| "the ID has another length".to_string())?,
        _ => return Err("the ID has another type".into()),
    };
    let number =
        |at: usize, what: &str| integer(row.get(at)).ok_or(format!("{what} is not a whole number"));
    let distributed = match row.get(8) {
        Some(Value::Bool(b)) => *b,
        _ => return Err("the distributed flag has another type".into()),
    };
    let master_node_empty = match row.get(7) {
        Some(Value::Binary(bytes)) => bytes.iter().all(|&b| b == 0),
        _ => true,
    };
    Ok(ExtensionRow {
        id,
        order: number(1, "the order")?,
        purpose_code: number(4, "the purpose")?,
        scope_code: number(5, "the scope")?,
        distributed,
        master_node_empty,
    })
}

fn row_facts(table: &onecd::TableRead<'_>, row: &[Value], budget: &MemoryBudget) -> RowFacts {
    let name = match row.get(2) {
        Some(Value::VarChar(name)) => name.clone(),
        _ => String::new(),
    };
    let bytes = match row.get(6) {
        Some(Value::Image(BlobVal::Data(bytes))) => bytes.clone(),
        Some(Value::Image(BlobVal::Ref(reference))) => {
            if reference.len as usize > super::GENERATION_BYTES {
                return Err((name, "the zipped information is too long".into()));
            }
            match table.blob_bytes_managed(
                *reference,
                budget,
                Category::ReaderWorking,
                super::GENERATION_BYTES as u64 + 256,
            ) {
                Ok(bytes) => bytes.to_vec(),
                Err(e) => return Err((name, format!("the zipped information: {e}"))),
            }
        }
        _ => return Err((name, "the zipped information has another type".into())),
    };
    match super::generation_key(&bytes, budget) {
        Ok(key) => {
            let info =
                zipped_info(&bytes, budget).map_err(|e| format!("the zipped information: {e}"));
            Ok((name, info, key))
        }
        Err(e) => Err((name, format!("the zipped information: {e}"))),
    }
}

fn extension(
    txn: &onecd::ReadTxn,
    budget: &MemoryBudget,
    name: String,
    generation: [u8; 20],
) -> ExtensionFacts {
    let mut facts = ExtensionFacts {
        name,
        ..Default::default()
    };
    if let Err(why) = collect(txn, budget, generation, &mut facts) {
        facts.unreadable = Some(why);
    }
    facts
}

fn collect(
    txn: &onecd::ReadTxn,
    budget: &MemoryBudget,
    generation: [u8; 20],
    facts: &mut ExtensionFacts,
) -> Result<(), String> {
    let source = CasSource::open(txn, budget, generation).map_err(|e| format!("ConfigCAS: {e}"))?;
    let root = ExtensionRoot::read_installed(&source, budget, |manifest| {
        source.prepare(manifest);
        Ok(())
    })
    .map_err(|e| format!("the root of the extension: {e}"))?
    .ok_or("the applied copy has no configinfo")?;
    facts.version = version(&source, budget, root.manifest().root_id);
    facts.data = data(&source, budget, &root.manifest().entries);
    let mut tops = Vec::new();
    let mut managers: Result<Vec<ManagerSource>, String> = Ok(Vec::new());
    let mut manager_bytes = 0usize;
    let mut modules: Result<Vec<ModuleSource>, String> = Ok(Vec::new());
    let mut module_bytes = 0usize;
    let mut objects = root
        .objects(&source)
        .map_err(|e| format!("the objects of the extension: {e}"))?;
    while let Some(object) = objects
        .next()
        .map_err(|e| format!("an object of the extension: {e}"))?
    {
        let header = object
            .installed_header()
            .map_err(|e| format!("an object header of the extension: {e}"))?;
        let kind = object.reference.kind.unwrap_or("Unknown");
        let name = header.name.to_string();
        tops.push(Top {
            entry: object.reference.entry_id,
            belonging: header.belonging(),
            kind: kind.to_string(),
            name: name.clone(),
        });
        if kind == "EventSubscription" {
            facts.subscriptions.push(name.clone());
        }
        for module in object
            .modules()
            .map_err(|e| format!("{kind}.{name}: {e}"))?
        {
            let module = module.map_err(|e| format!("{kind}.{name}: {e}"))?;
            let path = format!("{kind}.{name}.{}", module.name());
            let text = &*module_text(&module, &path)?;
            if module.name() == "ManagerModule" {
                keep_manager(
                    &mut managers,
                    &mut manager_bytes,
                    ManagerSource {
                        kind: kind.to_string(),
                        object: name.clone(),
                        borrowed: matches!(header.belonging(), ObjectBelonging::Adopted),
                        text: text.to_string(),
                    },
                    (MAX_MANAGERS, MAX_MANAGER_BYTES),
                );
            } else if matches!(header.belonging(), ObjectBelonging::Adopted)
                && BORROWED_MODULES.contains(&module.name())
            {
                keep_module(
                    &mut modules,
                    &mut module_bytes,
                    ModuleSource {
                        entry_id: object.reference.entry_id,
                        kind: kind.to_string(),
                        object: name.clone(),
                        module: module.name().to_string(),
                        text: text.to_string(),
                    },
                    (MAX_MANAGERS, MAX_MANAGER_BYTES),
                );
            }
            keep_intercepts(&mut facts.intercepts, &path, text)?;
        }
    }
    drop(objects);
    let root_modules = root
        .modules(&source, budget)
        .map_err(|e| format!("the root of the extension: {e}"))?;
    for module in root_modules {
        let module = module.map_err(|e| format!("the extension: {e}"))?;
        let name = module.name();
        if !matches!(name, "SessionModule" | "ManagedApplicationModule") {
            continue;
        }
        let text = module_text(&module, name)?;
        if name == "SessionModule" {
            keep_intercepts(&mut facts.intercepts, name, &text)?;
        }
        keep_module(
            &mut modules,
            &mut module_bytes,
            ModuleSource {
                entry_id: root.manifest().root_id,
                kind: ROOT_KIND.to_string(),
                object: String::new(),
                module: name.to_string(),
                text,
            },
            (MAX_MANAGERS, MAX_MANAGER_BYTES),
        );
    }
    let names: Vec<String> = root
        .manifest()
        .entries
        .iter()
        .map(|e| e.name.to_ascii_lowercase())
        .collect();
    facts.own_entries = tops
        .iter()
        .filter(|t| t.belonging == ObjectBelonging::Own)
        .map(|t| (t.kind.clone(), t.name.clone(), t.entry))
        .collect();
    let read = |name: &str| entry(&source, budget, name);
    let mut borrowed_subobjects = Vec::new();
    facts.structure = structure_with(
        &read,
        budget,
        root.manifest().root_id,
        &names,
        &tops,
        &mut borrowed_subobjects,
    );
    let has_adopted_common_form = tops
        .iter()
        .any(|t| t.belonging == ObjectBelonging::Adopted && t.kind == "CommonForm");
    if !borrowed_subobjects.is_empty() || has_adopted_common_form {
        match collect_adopted_forms(
            &source,
            &read,
            budget,
            root.manifest(),
            &tops,
            &borrowed_subobjects,
        ) {
            Ok((adopted, unhandled)) => {
                facts.adopted_forms = adopted;
                facts.has_borrowed_subobjects = unhandled;
            }
            Err(_) => {
                facts.has_borrowed_subobjects = true;
            }
        }
    }
    facts.managers = managers;
    facts.modules = modules;
    Ok(())
}

const FORM_PROP_GUID: &str = "32e087ab-1491-49b6-aba7-43571b41ac2b";

fn parse_ext_form_events(form_tree: &Node) -> Vec<AdoptedFormEvent> {
    let Some(body) = form_tree.get(&[1]).and_then(Node::as_list) else {
        return Vec::new();
    };
    let try_list = |node: &Node| -> Option<Vec<AdoptedFormEvent>> {
        let items = node.as_list()?;
        let n: usize = items.first()?.as_atom()?.parse().ok()?;
        let base_end = 1 + 2 * n;
        if items.len() < base_end + 2 {
            return None;
        }
        for i in 0..n {
            items.get(1 + 2 * i)?.as_guid()?;
            items.get(2 + 2 * i)?.as_str()?;
        }
        if items.get(base_end)?.as_atom() != Some("1")
            || items.get(base_end + 1)?.as_atom() != Some("0")
        {
            return None;
        }
        let mut out = Vec::new();
        let mut pos = base_end + 2;
        for _ in 0..n {
            let ev_guid = items.get(pos)?.as_guid()?;
            let _zero = items.get(pos + 1)?.as_atom()?;
            let count: usize = items.get(pos + 2)?.as_atom()?.parse().ok()?;
            pos += 3;
            let extra = count.saturating_sub(1);
            for _ in 0..extra {
                let handler = items.get(pos)?.as_str()?.to_string();
                let call_type: u8 = items.get(pos + 1)?.as_atom()?.parse().ok()?;
                pos += 2;
                if !handler.is_empty() && call_type <= 2 {
                    out.push(AdoptedFormEvent {
                        event_guid: ev_guid,
                        handler,
                        call_type,
                    });
                }
            }
        }
        Some(out)
    };
    if let Some(node) = body.get(19)
        && let Some(evs) = try_list(node)
    {
        return evs;
    }
    for idx in 15..=25 {
        if let Some(node) = body.get(idx)
            && let Some(evs) = try_list(node)
        {
            return evs;
        }
    }
    Vec::new()
}

fn collect_adopted_forms(
    source: &CasSource<'_>,
    read: &ReadEntry<'_>,
    budget: &MemoryBudget,
    manifest: &mdconf::configinfo::ConfigInfo,
    tops: &[Top],
    borrowed_subobjects: &[Guid],
) -> Result<(Vec<AdoptedFormSource>, bool), String> {
    let form_prop = Guid::parse(FORM_PROP_GUID).ok_or("bad FORM_PROP_GUID")?;
    let schema = mdschema::schema().map_err(|e| format!("schema: {e}"))?;
    let form_hdr_path = schema
        .kind("Form")
        .and_then(|k| k.header.as_deref())
        .ok_or("Form kind has no header path")?;
    let common_form_hdr_path = schema.kind("CommonForm").and_then(|k| k.header.as_deref());
    let ext_src =
        super::compose::ExtConfigSource::new(source, manifest).map_err(|e| format!("{e:?}"))?;
    let opts = LoadOptions {
        keep_source: true,
        profile: LoadProfile::Full,
        ..LoadOptions::default()
    };
    let ext_cfg =
        Configuration::load(&ext_src, &opts).map_err(|e| format!("extension config: {e}"))?;
    let mut adopted = Vec::new();
    let mut handled: std::collections::HashSet<Guid> = std::collections::HashSet::new();
    for top in tops {
        if top.belonging != ObjectBelonging::Adopted {
            continue;
        }
        let Some(ext_obj) = ext_cfg.objects.iter().find(|o| o.id == top.entry) else {
            continue;
        };
        if ext_obj.kind == mdschema::MdKind::CommonForm {
            if let Some(hdr_path) = common_form_hdr_path
                && let Ok(hdr_tree) = tree(read, budget, &ext_obj.id.to_string())
                && let Some(hdr_node) = hdr_tree.get(hdr_path)
                && let Ok(hdr) = InstalledHeader::from_node(hdr_node)
                && hdr.belonging() == ObjectBelonging::Adopted
            {
                let extended = hdr.property_states().any(|st| {
                    st.is_ok_and(|s| s.property_id == form_prop && s.wire_state.raw() == "3")
                });
                if extended
                    && let Some((form_xml, _, _)) = mdconf::forms::form_xml(&ext_cfg, ext_obj.id)
                {
                    let form_src = ext_obj
                        .modules
                        .iter()
                        .find(|m| m.kind == mdconf::model::ModuleKind::FormModule)
                        .map(|m| m.text().into_owned())
                        .unwrap_or_default();
                    let events = tree(read, budget, &format!("{}.0", ext_obj.id))
                        .map(|t| parse_ext_form_events(&t))
                        .unwrap_or_default();
                    let base_form_id = hdr.extended_object.filter(|&g| g != Guid::NIL);
                    adopted.push(AdoptedFormSource {
                        owner_kind: top.kind.clone(),
                        owner_name: top.name.clone(),
                        form_name: ext_obj.name.clone(),
                        base_form_id,
                        ext_form_id: ext_obj.id,
                        form_xml,
                        source: form_src,
                        events,
                    });
                }
            }
            continue;
        }
        for sub in &ext_obj.forms {
            let Ok(hdr_tree) = tree(read, budget, &sub.id.to_string()) else {
                continue;
            };
            let Some(hdr_node) = hdr_tree.get(form_hdr_path) else {
                continue;
            };
            let Ok(hdr) = InstalledHeader::from_node(hdr_node) else {
                continue;
            };
            if hdr.belonging() != ObjectBelonging::Adopted {
                continue;
            }
            handled.insert(sub.id);
            let extended = hdr.property_states().any(|st| {
                st.is_ok_and(|s| s.property_id == form_prop && s.wire_state.raw() == "3")
            });
            if !extended {
                continue;
            }
            let Some((form_xml, _, _)) = mdconf::forms::form_xml(&ext_cfg, sub.id) else {
                continue;
            };
            let form_src = sub
                .module
                .as_ref()
                .map(|m| m.text().into_owned())
                .unwrap_or_default();
            let events = tree(read, budget, &format!("{}.0", sub.id))
                .map(|t| parse_ext_form_events(&t))
                .unwrap_or_default();
            let base_form_id = hdr.extended_object.filter(|&g| g != Guid::NIL);
            adopted.push(AdoptedFormSource {
                owner_kind: top.kind.clone(),
                owner_name: top.name.clone(),
                form_name: sub.name.clone(),
                base_form_id,
                ext_form_id: sub.id,
                form_xml,
                source: form_src,
                events,
            });
        }
    }
    let unhandled = borrowed_subobjects.iter().any(|id| !handled.contains(id));
    Ok((adopted, unhandled))
}

fn data(
    source: &CasSource<'_>,
    budget: &MemoryBudget,
    entries: &[mdconf::configinfo::ConfigInfoEntry],
) -> Result<Arc<[u8]>, String> {
    cfe::check_names(entries.iter().map(|e| e.name.as_str())).map_err(|e| e.to_string())?;
    let names = std::iter::once("configinfo").chain(entries.iter().map(|e| e.name.as_str()));
    let mut rows = Vec::with_capacity(entries.len() + 1);
    let mut total = 0u64;
    for name in names {
        let (ctime, mtime, attrs) = source
            .meta(name)
            .ok_or_else(|| format!("{name}: no row in ConfigCAS"))?;
        let len = source
            .stored_len(name)
            .map_err(|e| format!("{name}: {e}"))?
            .ok_or_else(|| format!("{name}: no row in ConfigCAS"))?;
        total = cfe::within(total, len, cfe::MAX_BYTES)
            .ok_or_else(|| format!("more than {} bytes", cfe::MAX_BYTES))?;
        rows.push(RowEntry {
            entry: CfeEntry {
                name: name.to_owned(),
                ctime,
                mtime,
                size: len,
            },
            attrs,
        });
    }
    rows.rotate_left(1);
    let size = cfe::size(&rows)?;
    let _working = budget
        .try_reserve(Category::ReaderWorking, size.min(cfe::MAX_BYTES))
        .map_err(|e| format!("the CFE: {e}"))?;
    cfe::container(
        &rows,
        &mut Rows {
            source,
            rows: &rows,
        },
        cfe::MAX_BYTES,
    )
    .map(Arc::from)
}

struct Rows<'a> {
    source: &'a CasSource<'a>,
    rows: &'a [RowEntry],
}

impl v8cont::DataSource for Rows<'_> {
    fn write_data(&mut self, index: usize, out: &mut dyn std::io::Write) -> v8cont::Result<()> {
        let row = self
            .rows
            .get(index)
            .ok_or_else(|| v8cont::Error::LayoutMismatch(format!("no row for entry {index}")))?;
        let name = row.entry.name.as_str();
        let len = usize::try_from(row.entry.size)
            .map_err(|_| v8cont::Error::LayoutMismatch(format!("{name}: too long")))?;
        let bytes = self
            .source
            .stored_owned_bounded(name, len)
            .map_err(|e| std::io::Error::other(format!("{name}: {e}")))?
            .ok_or_else(|| std::io::Error::other(format!("{name}: no row in ConfigCAS")))?;
        out.write_all(&bytes)?;
        Ok(())
    }
}

fn keep_manager(
    managers: &mut Result<Vec<ManagerSource>, String>,
    bytes: &mut usize,
    source: ManagerSource,
    (max_modules, max_bytes): (usize, usize),
) {
    let Ok(list) = managers else {
        return;
    };
    *bytes = bytes.saturating_add(source.text.len());
    if *bytes > max_bytes || list.len() == max_modules {
        *managers = Err(format!(
            "more than {max_modules} manager modules or {max_bytes} bytes of their texts"
        ));
    } else {
        list.push(source);
    }
}

fn module_text(
    module: &mdconf::extension_objects::ExtensionModule<'_>,
    path: &str,
) -> Result<String, String> {
    let text = match module.read() {
        Ok(text) => text,
        Err(e) if matches!(e.source, ModuleReadFailure::NoSource) => {
            return Err(format!("{path}: the module keeps no source text"));
        }
        Err(e) => return Err(format!("{path}: {e}")),
    };
    let text = std::str::from_utf8(text.as_ref())
        .map_err(|_| format!("{path}: the module text is not UTF-8"))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text).to_string())
}

fn keep_intercepts(list: &mut Vec<Intercept>, path: &str, text: &str) -> Result<(), String> {
    for (annotation, method, target) in
        scan_intercepts(text).map_err(|why| format!("{path}: {why}"))?
    {
        if list.len() == MAX_INTERCEPTS {
            return Err(format!("more than {MAX_INTERCEPTS} intercepts"));
        }
        list.push(Intercept {
            module: path.to_string(),
            annotation,
            method,
            target,
        });
    }
    Ok(())
}

pub const ROOT_KIND: &str = "Configuration";

const BORROWED_MODULES: [&str; 4] = [
    "Module",
    "ObjectModule",
    "RecordSetModule",
    "ValueManagerModule",
];

fn keep_module(
    modules: &mut Result<Vec<ModuleSource>, String>,
    bytes: &mut usize,
    source: ModuleSource,
    (max_modules, max_bytes): (usize, usize),
) {
    let Ok(list) = modules else {
        return;
    };
    *bytes = bytes.saturating_add(source.text.len());
    if *bytes > max_bytes || list.len() == max_modules {
        *modules = Err(format!(
            "more than {max_modules} modules of borrowed objects or {max_bytes} bytes of their texts"
        ));
    } else {
        list.push(source);
    }
}

struct Top {
    entry: Guid,
    belonging: ObjectBelonging,
    kind: String,
    name: String,
}

const ENTRY_BYTES: u64 = 64 << 20;
const MAX_ENTRIES: usize = 65_536;

fn entry(
    source: &CasSource<'_>,
    budget: &MemoryBudget,
    name: &str,
) -> Result<Option<Vec<u8>>, String> {
    let Some(stored) = source
        .stored_owned_bounded(name, ENTRY_BYTES as usize)
        .map_err(|e| format!("{name}: {e}"))?
    else {
        return Ok(None);
    };
    zraw::inflate_budgeted(&stored, ENTRY_BYTES, budget, Category::ReaderWorking)
        .map(|bytes| Some(bytes.to_vec()))
        .map_err(|e| format!("{name}: {e}"))
}

type ReadEntry<'a> = dyn Fn(&str) -> Result<Option<Vec<u8>>, String> + 'a;

fn tree(
    read: &ReadEntry<'_>,
    budget: &MemoryBudget,
    name: &str,
) -> Result<memory_budget::Charged<Node>, String> {
    let bytes = read(name)?.ok_or(format!("{name}: no such entry"))?;
    brace::parse_bytes_budgeted(&bytes, budget, Category::ReaderWorking)
        .map_err(|e| format!("{name}: {e}"))
}

fn version(source: &CasSource<'_>, budget: &MemoryBudget, root_id: Guid) -> Result<String, String> {
    let read = |name: &str| entry(source, budget, name);
    config_rows::ext_root::version(&*tree(&read, budget, &root_id.to_string())?)
        .map_err(|e| e.to_string())
}

fn header(node: &Node) -> Option<(Guid, bool)> {
    let [
        version,
        identity,
        name,
        synonym,
        comment,
        belonging,
        count,
        ..,
    ] = node.as_list()?
    else {
        return None;
    };
    version.as_u32()?;
    count.as_u32()?;
    let [a, b, id] = identity.as_list()? else {
        return None;
    };
    a.as_u32()?;
    b.as_u32()?;
    if name.as_str().is_none()
        || !synonym.as_list()?.iter().all(|n| !n.is_list())
        || comment.as_str().is_none()
    {
        return None;
    }
    Some((id.as_guid()?, belonging.as_bool()?))
}

type Scanned = (Vec<(Guid, bool)>, std::collections::HashSet<Guid>);

fn scan_tree(root: &Node) -> Scanned {
    let mut headers = Vec::new();
    let mut named = std::collections::HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if let Some(h) = header(node) {
            headers.push(h);
        }
        match node.as_list() {
            Some(items) => stack.extend(items.iter().rev()),
            None => {
                if let Some(g) = node.as_guid() {
                    named.insert(g);
                }
            }
        }
    }
    (headers, named)
}

fn has_intercept(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars.get(i) != Some(&'&') {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while chars.get(end).is_some_and(|c| is_ident_char(*c)) {
            end += 1;
        }
        let word = fold(
            &chars
                .get(start..end)
                .unwrap_or_default()
                .iter()
                .collect::<String>(),
        );
        i = end;
        if !KINDS.iter().any(|(k, _)| *k == word) {
            continue;
        }
        let mut j = end;
        while chars.get(j).is_some_and(|c| c.is_whitespace()) {
            j += 1;
        }
        if chars.get(j) != Some(&'(') {
            continue;
        }
        j += 1;
        while chars.get(j).is_some_and(|c| c.is_whitespace()) {
            j += 1;
        }
        if chars.get(j) == Some(&'"') {
            return true;
        }
    }
    false
}

fn gives_rights(entry: &brace::Node) -> Option<bool> {
    let count = |i: usize| entry.at(i)?.at(0)?.text()?.trim().parse::<usize>().ok();
    let new_objects = match entry.at(3)?.text()?.trim() {
        "1" => true,
        "0" | "-1" | "4294967295" => false,
        _ => return None,
    };
    Some(count(1)? > 0 || count(2)? > 0 || new_objects)
}

fn structure_with(
    read: &ReadEntry<'_>,
    budget: &MemoryBudget,
    root_id: Guid,
    names: &[String],
    tops: &[Top],
    borrowed_subobjects: &mut Vec<Guid>,
) -> Result<ExtensionStructure, String> {
    use std::collections::{BTreeSet, HashMap, HashSet};
    if names.len() > MAX_ENTRIES {
        return Err(format!("more than {MAX_ENTRIES} entries"));
    }
    let mut files: HashMap<Guid, Scanned> = HashMap::new();
    let mut parts: HashMap<Guid, Vec<&str>> = HashMap::new();
    for name in names {
        match name.split_once('.') {
            None => {
                let Some(id) = Guid::parse(name) else {
                    continue;
                };
                if id == root_id {
                    continue;
                }
                files.insert(id, scan_tree(&*tree(read, budget, name)?));
            }
            Some((id, _)) => {
                if let Some(id) = Guid::parse(id) {
                    parts.entry(id).or_default().push(name);
                }
            }
        }
    }
    let mut own: BTreeSet<Guid> = BTreeSet::new();
    for (headers, _) in files.values() {
        own.extend(
            headers
                .iter()
                .filter(|(_, borrowed)| !borrowed)
                .map(|(id, _)| *id),
        );
    }
    let top_entries: HashSet<Guid> = tops.iter().map(|t| t.entry).collect();
    let mut changed = Vec::new();
    let mut role_rights = Vec::new();
    for top in tops {
        match top.belonging {
            ObjectBelonging::Own => continue,
            ObjectBelonging::Adopted => {}
            ObjectBelonging::Unknown => {
                return Err(format!("the object {} has another belonging", top.entry));
            }
        }
        let mut family = vec![top.entry];
        let mut seen: HashSet<Guid> = HashSet::from([top.entry]);
        let mut at = 0;
        while let Some(&id) = family.get(at) {
            at += 1;
            let Some((_, named)) = files.get(&id) else {
                return Err(format!("the object entry {id} is not in the manifest"));
            };
            let mut next: Vec<Guid> = named
                .iter()
                .copied()
                .filter(|g| files.contains_key(g) && !seen.contains(g) && !top_entries.contains(g))
                .collect();
            next.sort_unstable();
            for g in next {
                seen.insert(g);
                family.push(g);
            }
        }
        if family.len() > 1 {
            borrowed_subobjects.extend(family.iter().skip(1).copied());
        }
        let own_descendant = family.iter().any(|id| {
            files.get(id).is_some_and(|(headers, _)| {
                headers
                    .iter()
                    .enumerate()
                    .any(|(i, (_, borrowed))| !borrowed && !(*id == top.entry && i == 0))
            })
        });
        let mut intercept = false;
        for id in &family {
            for name in parts.get(id).into_iter().flatten() {
                let bytes = read(name)?.ok_or(format!("{name}: no such entry"))?;
                if has_intercept(&String::from_utf8_lossy(&bytes)) {
                    intercept = true;
                }
            }
        }
        let rights = top.kind == "Role"
            && match parts
                .get(&top.entry)
                .and_then(|names| names.iter().find(|n| n.ends_with(".0")))
            {
                Some(name) => gives_rights(&*tree(read, budget, name)?)
                    .ok_or(format!("{name}: the rights of a role are not read"))?,
                None => false,
            };
        if rights {
            role_rights.push(top.name.clone());
        }
        if own_descendant || intercept {
            changed.push((top.kind.clone(), top.name.clone()));
        }
    }
    Ok(ExtensionStructure {
        own: own.into_iter().collect(),
        changed,
        role_rights,
        tops: tops
            .iter()
            .map(|t| ExtensionTop {
                kind: t.kind.clone(),
                name: t.name.clone(),
                own: t.belonging == ObjectBelonging::Own,
            })
            .collect(),
    })
}

const KINDS: [(&str, &str); 8] = [
    ("перед", "&Перед"),
    ("before", "&Перед"),
    ("после", "&После"),
    ("after", "&После"),
    ("вместо", "&Вместо"),
    ("around", "&Вместо"),
    ("изменениеиконтроль", "&ИзменениеИКонтроль"),
    ("changeandvalidate", "&ИзменениеИКонтроль"),
];

fn is_ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn fold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

fn form_intercepts_on_server(text: &str) -> bool {
    let (mut client, mut intercept) = (false, false);
    for line in text.lines() {
        let t = line.trim_start().trim_start_matches('\u{feff}');
        if let Some(rest) = t.strip_prefix('&') {
            let word: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
            match word.to_lowercase().as_str() {
                "наклиенте" | "atclient" => client = true,
                "перед"
                | "before"
                | "после"
                | "after"
                | "вместо"
                | "around"
                | "изменениеиконтроль"
                | "changeandvalidate" => intercept = true,
                _ => {}
            }
        } else if !t.is_empty() && !t.starts_with("//") {
            if intercept && !client {
                return true;
            }
            (client, intercept) = (false, false);
        }
    }
    false
}

pub fn scan_intercepts(text: &str) -> Result<Vec<(&'static str, String, String)>, String> {
    let chars: Vec<char> = text.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let span = |a: usize, b: usize| {
        chars
            .iter()
            .skip(a)
            .take(b.saturating_sub(a))
            .collect::<String>()
    };
    let line_of = |i: usize| chars.iter().take(i).filter(|c| **c == '\n').count() + 1;
    let skip_space = |mut j: usize| {
        while at(j).is_some_and(char::is_whitespace) {
            j += 1;
        }
        j
    };
    let skip_ident = |mut j: usize| {
        while at(j).is_some_and(is_ident_char) {
            j += 1;
        }
        j
    };
    let mut out = Vec::new();
    let mut pending: Option<(&'static str, String)> = None;
    let mut i = 0;
    while let Some(c) = at(i) {
        if c == '/' && at(i + 1) == Some('/') {
            while at(i).is_some_and(|c| c != '\n') {
                i += 1;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            let close = c;
            i += 1;
            loop {
                match at(i) {
                    None => return Err(format!("line {}: an unclosed literal", line_of(i))),
                    Some(x) if x == close => {
                        if close == '"' && at(i + 1) == Some('"') {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    Some(_) => i += 1,
                }
            }
            continue;
        }
        if c == '&' {
            let start = i + 1;
            let end = skip_ident(start);
            let word = fold(&span(start, end));
            i = end;
            let Some(&(_, annotation)) = KINDS.iter().find(|(k, _)| *k == word) else {
                continue;
            };
            let line = line_of(start);
            let missing = || format!("line {line}: {annotation} without a method name");
            let mut j = skip_space(i);
            if at(j) != Some('(') {
                return Err(missing());
            }
            j = skip_space(j + 1);
            if at(j) != Some('"') {
                return Err(missing());
            }
            let name_start = j + 1;
            let mut k = name_start;
            while at(k).is_some_and(|c| c != '"' && c != '\n') {
                k += 1;
            }
            if at(k) != Some('"') {
                return Err(missing());
            }
            let target = span(name_start, k);
            if target.is_empty() || !target.chars().all(is_ident_char) {
                return Err(format!("line {line}: {annotation} names no method"));
            }
            j = skip_space(k + 1);
            if at(j) != Some(')') {
                return Err(missing());
            }
            if pending.is_some() {
                return Err(format!("line {line}: two intercepts of one method"));
            }
            pending = Some((annotation, target));
            i = j + 1;
            continue;
        }
        let starts_word = i == 0 || !at(i - 1).is_some_and(is_ident_char);
        if is_ident_char(c) && starts_word {
            let start = i;
            i = skip_ident(i);
            let word = fold(&span(start, i));
            if matches!(
                word.as_str(),
                "процедура" | "функция" | "procedure" | "function"
            ) && let Some((annotation, target)) = pending.take()
            {
                let name_start = skip_space(i);
                let name_end = skip_ident(name_start);
                if name_start == name_end {
                    return Err(format!(
                        "line {}: {annotation} is not followed by a method",
                        line_of(start)
                    ));
                }
                out.push((annotation, span(name_start, name_end), target));
                i = name_end;
            }
            continue;
        }
        i += 1;
    }
    if let Some((annotation, _)) = pending {
        return Err(format!("{annotation} is not followed by a method"));
    }
    Ok(out)
}
