use super::texts;
use super::wire::{esc, hex};
use ibschema::storage::StorageMap;
use md_model::{Configuration, LocalString, MdKind, MdObject, ModuleKind, Value};
use std::collections::HashMap;
use yellowcode_core::service::thin::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

const MAIN_PROPERTY: &str = "d22e852a-cf8a-4f77-8ccb-3548e7792bea";
const COMMON_PROPERTY: &str = "d5963243-262e-4398-b4d7-fb16d06484f6";
const SESSION_PROPERTY: &str = "9b7bbbae-9771-46f2-9e4d-2489e0ffc702";
const OBJECT_PROPERTY: &str = "a637f77f-3840-441d-a1c3-699c8c5cb7e0";
const MANAGER_PROPERTY: &str = "d1b64a2c-8078-4982-8190-8f81aefda192";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";

pub(crate) const REF_SETS: [(MdKind, &str, &str, &str); 2] = [
    (
        MdKind::Catalog,
        "e61ef7b8-f3e1-4f4b-8ac7-676e90524997",
        "CatalogRef",
        "СправочникСсылка",
    ),
    (
        MdKind::Document,
        "38bfd075-3e63-4aaa-a93e-94521380d579",
        "DocumentRef",
        "ДокументСсылка",
    ),
];
pub(crate) const EMPTY_SETS: [(&str, &str); 10] = [
    ("474c3bf6-08b5-4ddc-a2ad-989cedf11583", "EnumRef"),
    (
        "cc48cafe-e438-41a6-a8fc-b4e5abc0f313",
        "ConstantValueManager",
    ),
    ("0a52f9de-73ea-4507-81e8-66217bead73a", "ExchangePlanRef"),
    ("280f5f0e-9c8a-49cc-bf6d-4d296cc17a63", "AnyRef"),
    ("214fa4d8-6ba4-4748-a5e1-6332b5887780", "BusinessProcessRef"),
    (
        "11e5f865-1501-40c6-b4d4-022095a296a5",
        "BusinessProcessRoutePointRef",
    ),
    (
        "99892482-ed55-4fb5-a7f7-20888820a758",
        "ChartOfCharacteristicTypesRef",
    ),
    ("6291e9b3-8df5-44e1-b6b2-d9fe008016c0", "TaskRef"),
    ("ac606d60-0209-4159-8e4c-794bc091ce38", "ChartOfAccountsRef"),
    (
        "593cd424-0877-470d-91f9-b90a982059b4",
        "ChartOfCalculationTypesRef",
    ),
];
const UNSERVED: [MdKind; 15] = [
    MdKind::Enum,
    MdKind::Constant,
    MdKind::ExchangePlan,
    MdKind::ChartOfCharacteristicTypes,
    MdKind::ChartOfAccounts,
    MdKind::ChartOfCalculationTypes,
    MdKind::BusinessProcess,
    MdKind::Task,
    MdKind::InformationRegister,
    MdKind::AccumulationRegister,
    MdKind::AccountingRegister,
    MdKind::CalculationRegister,
    MdKind::FunctionalOption,
    MdKind::CommonCommand,
    MdKind::DocumentJournal,
];

pub struct ClientModule {
    pub id: String,
    pub source: Vec<u8>,
}

pub struct ServerModule {
    pub id: String,
    pub name: String,
}

pub struct Model {
    pub config_id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub presentation: String,
    pub compat: u32,
    pub langs: String,
    pub confver: String,
    pub confver_bytes: [u8; 16],
    pub types_hash: String,
    pub types_xml: String,
    pub defs_xml: String,
    pub cmi_xml: String,
    pub clients: Vec<ClientModule>,
    pub servers: Vec<ServerModule>,
    pub ref_types: HashMap<String, String>,
    pub sections: Vec<Section>,
    pub module_ids: HashMap<String, String>,
}

pub struct Section {
    pub id: String,
    pub name: String,
    pub shown: String,
    pub navigator_xml: String,
}

const NAVIGATOR_GROUP: &str = "77ea1b8f-dd79-4717-9dba-5628e7f348cf";
const NAVIGATOR_GROUP_PICTURE: &str = "v8res://mngcore/GroupLists.zip";

fn text(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

fn flag(o: &MdObject, name: &str) -> bool {
    matches!(o.prop(name), Some(Value::Bool(true)))
}

fn config_prop<'a>(c: &'a Configuration, name: &str) -> Option<&'a Value> {
    c.props.iter().find(|p| p.name == name).map(|p| &p.value)
}

fn config_text<'a>(c: &'a Configuration, name: &str) -> Option<&'a str> {
    text(config_prop(c, name))
}

fn local(s: &LocalString, lang: &str) -> Option<String> {
    s.0.iter()
        .find(|(l, _)| l == lang)
        .or_else(|| s.0.first())
        .map(|(_, t)| t.clone())
        .filter(|t| !t.is_empty())
}

fn version_of(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    format!("{}00000000", hex(digest.get(..16).unwrap_or_default()))
}

fn with_bom(source: &[u8]) -> Vec<u8> {
    if source.starts_with(b"\xef\xbb\xbf") {
        source.to_vec()
    } else {
        [b"\xef\xbb\xbf".as_slice(), source].concat()
    }
}

fn compat(c: &Configuration) -> Result<u32, Refusal> {
    let mode = config_text(c, "CompatibilityMode").unwrap_or("DontUse");
    if mode == "DontUse" {
        return Ok(80501);
    }
    let parts: Vec<u32> = mode
        .strip_prefix("Version")
        .map(|v| v.split('_').filter_map(|p| p.parse().ok()).collect())
        .unwrap_or_default();
    match parts.as_slice() {
        [a, b, c] if *b < 100 && *c < 100 => Ok(a * 10000 + b * 100 + c),
        _ => Err(Refusal(format!("the compatibility mode {mode}"))),
    }
}

impl Model {
    pub fn build(c: &Configuration, storage: &StorageMap) -> Result<Model, Refusal> {
        for kind in UNSERVED {
            if let Some(o) = c.of_kind(kind).next() {
                return Err(Refusal(format!(
                    "objects of the kind {kind:?} ({}) in the types and the main window of the thin client",
                    o.name
                )));
            }
        }
        if config_text(c, "ScriptVariant").is_some_and(|v| v != "Russian") {
            return Err(Refusal("a script variant other than Russian".into()));
        }
        for (prop, observed) in [
            ("ModalityUseMode", "DontUse"),
            ("InterfaceCompatibilityMode", "Taxi"),
        ] {
            if let Some(v) = config_text(c, prop).filter(|v| *v != observed) {
                return Err(Refusal(format!("{prop} = {v}")));
            }
        }
        placed_in_sections(c)?;
        let config_id = c.id.to_string();
        let name = config_text(c, "Name").unwrap_or_default().to_owned();
        let (lang, langs) = languages(c)?;
        let presentation = match config_prop(c, "Synonym") {
            Some(Value::LStr(s)) => local(s, &lang),
            _ => None,
        }
        .unwrap_or_else(|| name.clone());
        let types_xml = types_xml(c, storage)?;
        let types_hash = hex(Sha256::digest(types_xml.as_bytes())
            .get(..16)
            .unwrap_or_default());
        let (defs_xml, clients, servers) = modules(c, &config_id)?;
        let module_ids = server_module_ids(c, &config_id);
        let cmi_xml = cmi_xml(c, &config_id, &lang)?;
        let sections = sections(c, &lang)?;
        let mut ref_types = HashMap::new();
        for (kind, _, set, _) in REF_SETS {
            for o in c.of_kind(kind) {
                if let Some(t) = o.generated_types.iter().find(|t| t.category == "Ref") {
                    ref_types.insert(t.type_id.to_string(), format!("{set}.{}", o.name));
                }
            }
        }
        let mut h = Sha256::new();
        for part in [
            types_xml.as_bytes(),
            defs_xml.as_bytes(),
            cmi_xml.as_bytes(),
        ] {
            h.update((part.len() as u64).to_le_bytes());
            h.update(part);
        }
        for m in &clients {
            h.update((m.source.len() as u64).to_le_bytes());
            h.update(&m.source);
        }
        let forms = form_host::proto::session::forms_token(c);
        h.update((forms.len() as u64).to_le_bytes());
        h.update(forms.as_bytes());
        for section in &sections {
            h.update((section.navigator_xml.len() as u64).to_le_bytes());
            h.update(section.navigator_xml.as_bytes());
        }
        let mut confver_bytes = [0u8; 16];
        for (to, from) in confver_bytes.iter_mut().zip(h.finalize()) {
            *to = from;
        }
        Ok(Model {
            confver: format!("{}00000000", hex(&confver_bytes)),
            confver_bytes,
            langs,
            config_id,
            name,
            vendor: config_text(c, "Vendor").unwrap_or_default().to_owned(),
            version: config_text(c, "Version").unwrap_or_default().to_owned(),
            presentation,
            compat: compat(c)?,
            types_hash,
            types_xml,
            defs_xml,
            cmi_xml,
            clients,
            servers,
            ref_types,
            sections,
            module_ids,
        })
    }

    pub fn section(&self, id: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.id.eq_ignore_ascii_case(id))
    }

    pub fn section_of_point(&self, point: &str) -> Option<&Section> {
        let name = point.strip_prefix("e1cib/navigationpoint/")?;
        self.sections.iter().find(|s| fold(&s.name) == fold(name))
    }

    pub fn full_name(&self) -> String {
        if self.version.is_empty() {
            self.presentation.clone()
        } else {
            format!("{} ({})", self.presentation, self.version)
        }
    }
}

fn placed_in_sections(c: &Configuration) -> Result<(), Refusal> {
    let mut content = Vec::new();
    for s in c
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Subsystem && flag(o, "IncludeInCommandInterface"))
    {
        match s.prop("Content") {
            Some(Value::RefList(refs)) => content.extend(refs.iter()),
            None => {}
            Some(_) => {
                return Err(Refusal(format!(
                    "the content of the subsystem {} in another form",
                    s.name
                )));
            }
        }
    }
    for (kind, ..) in REF_SETS {
        for o in c.of_kind(kind) {
            let full = format!("{kind:?}.{}", o.name);
            if !content.iter().any(|r| r.id == Some(o.id) || r.name == full) {
                return Err(Refusal(format!(
                    "{full} outside the subsystems of the command interface (its commands in the root section)"
                )));
            }
        }
    }
    Ok(())
}

fn fold(name: &str) -> String {
    name.chars()
        .map(|c| {
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        })
        .collect()
}

fn command_words(kind: MdKind) -> Option<(&'static str, &'static str)> {
    match kind {
        MdKind::Catalog => Some(("Catalog", "Справочник")),
        MdKind::Document => Some(("Document", "Документ")),
        _ => None,
    }
}

fn sections(c: &Configuration, lang: &str) -> Result<Vec<Section>, Refusal> {
    let mut out = Vec::new();
    for s in c
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Subsystem && flag(o, "IncludeInCommandInterface"))
    {
        let refs = match s.prop("Content") {
            Some(Value::RefList(refs)) => refs.as_slice(),
            _ => &[],
        };
        let mut commands = Vec::new();
        for r in refs {
            let Some(o) = c.objects.iter().find(|o| {
                r.id == Some(o.id)
                    || command_words(o.kind)
                        .is_some_and(|_| r.name == format!("{:?}.{}", o.kind, o.name))
            }) else {
                return Err(Refusal(format!(
                    "the content {} of the subsystem {}",
                    r.name, s.name
                )));
            };
            let Some((en, ru)) = command_words(o.kind) else {
                return Err(Refusal(format!(
                    "{:?}.{} in the content of the subsystem {}",
                    o.kind, o.name, s.name
                )));
            };
            for prop in ["ListPresentation", "ExtendedListPresentation"] {
                if let Some(Value::LStr(t)) = o.prop(prop)
                    && local(t, lang).is_some()
                {
                    return Err(Refusal(format!("{prop} of {en}.{}", o.name)));
                }
            }
            if matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false))) {
                return Err(Refusal(format!(
                    "{en}.{} without its standard commands",
                    o.name
                )));
            }
            let shown = local(&o.synonym, lang).unwrap_or_else(|| o.name.clone());
            commands.push((
                fold(&shown),
                shown,
                o.id.to_string(),
                en,
                ru,
                o.name.clone(),
            ));
        }
        commands.sort();
        let mut list = String::new();
        for (_, shown, id, en, ru, name) in &commands {
            let shown = esc(shown);
            let name = esc(name);
            list.push_str(&format!(
                "<cmi:command id=\"0:{id}\" nameInt=\"{en}.{name}.OpenList\" nameRus=\"{ru}.{name}.ОткрытьСписок\" \
md=\"{name}\" url=\"e1cib/command/{ru}.{name}.ОткрытьСписок\" include=\"true\"><cmi:text>{shown}</cmi:text>\
<cmi:tooltip>{shown}</cmi:tooltip></cmi:command>"
            ));
        }
        let group = esc(texts::text(texts::NAVIGATOR_GROUP));
        let navigator_xml = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:cmi=\"http://v8.1c.ru/8.2/managed-application/cmi\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<cmi:group id=\"{NAVIGATOR_GROUP}\" cat=\"navigator\" order=\"1\"><cmi:text>{group}</cmi:text><cmi:tooltip>{group}</cmi:tooltip>\
<cmi:pic tx=\"0\" ty=\"0\" url=\"{NAVIGATOR_GROUP_PICTURE}\"/>{list}</cmi:group></response>"
        );
        out.push(Section {
            id: s.id.to_string(),
            name: s.name.clone(),
            shown: local(&s.synonym, lang).unwrap_or_else(|| s.name.clone()),
            navigator_xml,
        });
    }
    Ok(out)
}

fn languages(c: &Configuration) -> Result<(String, String), Refusal> {
    let default = match config_prop(c, "DefaultLanguage") {
        Some(Value::Ref(r)) => r.name.rsplit('.').next().unwrap_or_default().to_owned(),
        Some(Value::Text(t)) => t.rsplit('.').next().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let mut code = None;
    let mut items = String::new();
    for l in c.of_kind(MdKind::Language) {
        let lc = text(l.prop("LanguageCode")).unwrap_or_default();
        if l.name == default {
            code = Some(lc.to_owned());
        }
        let shown = local(&l.synonym, lc).unwrap_or_else(|| l.name.clone());
        items.push_str(&format!(
            "<app:lang id=\"{}\" code=\"{}\">{}</app:lang>",
            esc(lc),
            esc(&l.name),
            esc(&shown)
        ));
    }
    let code =
        code.ok_or_else(|| Refusal("a configuration without its default language".into()))?;
    if code != "ru" {
        return Err(Refusal(format!("the default language {code}")));
    }
    let langs = format!(
        "<app:langs alias=\"{code}\" current=\"{code}\" default=\"{code}\">{items}</app:langs>"
    );
    Ok((code, langs))
}

fn types_xml(c: &Configuration, storage: &StorageMap) -> Result<String, Refusal> {
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
namespace=\"http://v8.1c.ru/8.1/data/enterprise/current-config\"><app:enums en=\"\" ru=\"\"/>",
    );
    let mut empty_refs = String::new();
    for (kind, clsid, en, ru) in REF_SETS {
        let objects: Vec<&MdObject> = c.of_kind(kind).collect();
        if objects.is_empty() {
            empty_refs.push_str(&format!(
                "<app:typeSet clsid=\"{clsid}\" name=\"cfg:{en}\"/>"
            ));
            continue;
        }
        r.push_str(&format!(
            "<app:refs clsid=\"{clsid}\" name=\"cfg:{en}\" en=\"{en}\" ru=\"{ru}\">"
        ));
        for o in objects {
            let ty = o
                .generated_types
                .iter()
                .find(|t| t.category == "Ref")
                .ok_or_else(|| Refusal(format!("{} without its reference type", o.name)))?;
            let table = storage
                .object(o.id)
                .and_then(|s| storage.ref_number(s.main))
                .ok_or_else(|| Refusal(format!("{} without its table in the base", o.name)))?;
            r.push_str(&format!(
                "<app:type clsid=\"{}\" table=\"{table}\" code=\"{}\"/>",
                ty.type_id,
                esc(&o.name)
            ));
        }
        r.push_str("</app:refs>");
    }
    r.push_str("<app:infoRegs en=\"\" ru=\"\"/>");
    r.push_str(&empty_refs);
    for (clsid, name) in EMPTY_SETS {
        r.push_str(&format!(
            "<app:typeSet clsid=\"{clsid}\" name=\"cfg:{name}\"/>"
        ));
    }
    r.push_str("<app:constValueKeys en=\"\" ru=\"\"/></response>");
    Ok(r)
}

fn cached(o: &MdObject) -> Result<u8, Refusal> {
    match text(o.prop("ReturnValuesReuse")).unwrap_or("DontUse") {
        "DontUse" => Ok(0),
        "DuringRequest" => Ok(1),
        "DuringSession" => Ok(2),
        other => Err(Refusal(format!(
            "ReturnValuesReuse = {other} of {}",
            o.name
        ))),
    }
}

fn server_module_ids(c: &Configuration, config_id: &str) -> HashMap<String, String> {
    let id = |object: &str, property: &str, source: &[u8]| {
        format!(
            "urn:module:md:{object}@property='{property}';version='{}'",
            version_of(source)
        )
    };
    let mut out = HashMap::new();
    if let Some(m) = c
        .modules
        .iter()
        .find(|m| m.kind == ModuleKind::SessionModule)
    {
        out.insert(
            "МодульСеанса".to_owned(),
            id(config_id, SESSION_PROPERTY, &m.source),
        );
    }
    for o in c
        .of_kind(MdKind::CommonModule)
        .filter(|o| flag(o, "Server"))
    {
        let source = o.module(ModuleKind::Module).map_or(&[][..], |m| &m.source);
        let source = if flag(o, "ClientManagedApplication") {
            with_bom(source)
        } else {
            source.to_vec()
        };
        out.insert(
            format!("ОбщийМодуль.{}.Модуль", o.name),
            id(&o.id.to_string(), COMMON_PROPERTY, &source),
        );
    }
    for (kind, word) in [
        (MdKind::Catalog, "Справочник"),
        (MdKind::Document, "Документ"),
    ] {
        for o in c.of_kind(kind) {
            for (module, suffix, property) in [
                (ModuleKind::ObjectModule, "МодульОбъекта", OBJECT_PROPERTY),
                (
                    ModuleKind::ManagerModule,
                    "МодульМенеджера",
                    MANAGER_PROPERTY,
                ),
            ] {
                if let Some(m) = o.module(module) {
                    out.insert(
                        format!("{word}.{}.{suffix}", o.name),
                        id(&o.id.to_string(), property, &m.source),
                    );
                }
            }
        }
    }
    out
}

type Modules = (String, Vec<ClientModule>, Vec<ServerModule>);

fn modules(c: &Configuration, config_id: &str) -> Result<Modules, Refusal> {
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" alias=\"ru\">",
    );
    let mut clients = Vec::new();
    let mut servers = Vec::new();
    let main = with_bom(
        c.modules
            .iter()
            .find(|m| m.kind == ModuleKind::ManagedApplicationModule)
            .map_or(&[][..], |m| &m.source),
    );
    let id = format!(
        "urn:module:md:{config_id}@property='{MAIN_PROPERTY}';version='{}'",
        version_of(&main)
    );
    r.push_str(&format!(
        "<m:main id=\"{}\" name=\"МодульУправляемогоПриложения\" cached=\"0\"><m:securityInfo>{SECURITY_INFO}</m:securityInfo></m:main>",
        esc(&id)
    ));
    clients.push(ClientModule { id, source: main });
    let commons: Vec<&MdObject> = c.of_kind(MdKind::CommonModule).collect();
    let id_of = |o: &MdObject, source: &[u8]| {
        format!(
            "urn:module:md:{}@property='{COMMON_PROPERTY}';version='{}'",
            o.id,
            version_of(source)
        )
    };
    let client = |o: &MdObject| flag(o, "ClientManagedApplication");
    for global in [true, false] {
        for o in commons
            .iter()
            .filter(|o| client(o) && flag(o, "Global") == global)
        {
            let source = with_bom(o.module(ModuleKind::Module).map_or(&[][..], |m| &m.source));
            let id = id_of(o, &source);
            let element = if global { "global" } else { "client" };
            let code = if global {
                String::new()
            } else {
                format!(" code=\"{}\"", esc(&o.name))
            };
            r.push_str(&format!(
                "<m:{element} id=\"{}\"{code} name=\"ОбщийМодуль.{}.Модуль\" cached=\"{}\"><m:securityInfo>{SECURITY_INFO}</m:securityInfo></m:{element}>",
                esc(&id),
                esc(&o.name),
                cached(o)?
            ));
            clients.push(ClientModule { id, source });
        }
    }
    for o in commons
        .iter()
        .filter(|o| !client(o) && flag(o, "Server") && flag(o, "ServerCall"))
    {
        if flag(o, "Global") || flag(o, "Privileged") {
            return Err(Refusal(format!(
                "the global or privileged server call module {}",
                o.name
            )));
        }
        let source = o.module(ModuleKind::Module).map_or(&[][..], |m| &m.source);
        let id = id_of(o, source);
        r.push_str(&format!(
            "<m:server id=\"{}\" code=\"{}\" cached=\"{}\"><m:securityInfo>{SECURITY_INFO}</m:securityInfo></m:server>",
            esc(&id),
            esc(&o.name),
            cached(o)?
        ));
        servers.push(ServerModule {
            id,
            name: o.name.clone(),
        });
    }
    r.push_str("</response>");
    Ok((r, clients, servers))
}

fn cmi_xml(c: &Configuration, config_id: &str, lang: &str) -> Result<String, Refusal> {
    let main = esc(texts::text(texts::ROOT_SECTION));
    let desktop = esc(texts::text(texts::DESKTOP));
    let mut sections = String::new();
    let mut urls = format!(
        "<data><np fragment=\"{config_id}\" subTheme=\"0:{config_id}\"/><url>e1cib/navigationpoint/startpage</url>\
<presentation>{desktop}</presentation><shortPresentation>{desktop}</shortPresentation></data>"
    );
    for s in c.objects.iter().filter(|o| o.kind == MdKind::Subsystem) {
        if !s.subsystems.is_empty() {
            return Err(Refusal(format!("the nested subsystems of {}", s.name)));
        }
        if !flag(s, "IncludeInCommandInterface") {
            continue;
        }
        if matches!(s.prop("Picture"), Some(Value::Xml(x)) if !x.children.is_empty() || x.text.as_deref().is_some_and(|t| !t.trim().is_empty()))
        {
            return Err(Refusal(format!("the picture of the subsystem {}", s.name)));
        }
        let shown = esc(&local(&s.synonym, lang).unwrap_or_else(|| s.name.clone()));
        sections.push_str(&format!(
            "<section id=\"{}\" name=\"Подсистема.{}\" include=\"true\"><text>{shown}</text><tooltip>{shown}</tooltip></section>",
            s.id,
            esc(&s.name)
        ));
        urls.push_str(&format!(
            "<data><np fragment=\"{id}\" subTheme=\"0:{id}\"/><url>e1cib/navigationpoint/{}</url>\
<presentation>{shown}</presentation><shortPresentation>{shown}</shortPresentation></data>",
            esc(&s.name),
            id = s.id
        ));
    }
    Ok(format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<defaultNPHandleInfo xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" theme=\"true\" subTheme=\"false\" \
standard=\"true\" defGroupCat=\"navigator\"><listFilter>false</listFilter><usageMode>Single</usageMode>\
<modifiesData>false</modifiesData><createGroupCommand>false</createGroupCommand></defaultNPHandleInfo>\
<toplevelSubsystems xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">\
<section id=\"{config_id}\" name=\"Конфигурация\" include=\"true\"><text>{main}</text><tooltip>{main}</tooltip>\
<pic url=\"v8res://backend/_mainSection.zip\"/>{sections}</section></toplevelSubsystems>\
<urls xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{urls}</urls>\
<panels xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\"/>\
<commandsWithShortCuts xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\"/></response>"
    ))
}
