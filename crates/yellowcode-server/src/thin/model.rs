use super::pictures;
pub use super::pictures::Picture;
use super::sections;
pub use super::sections::Section;
use super::texts;
use super::wire::{esc, hex};
use ibschema::storage::StorageMap;
use md_model::{Configuration, LocalString, MdKind, MdObject, ModuleKind, Value};
use std::collections::HashMap;
use yellowcode_core::service::thin::{Digest, Sha1, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

impl From<super::pictures::Refusal> for Refusal {
    fn from(r: super::pictures::Refusal) -> Self {
        Refusal(r.0)
    }
}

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

const REF_GROUPS: [(MdKind, &str, &str, &str); 8] = [
    (
        MdKind::Catalog,
        "e61ef7b8-f3e1-4f4b-8ac7-676e90524997",
        "CatalogRef",
        "СправочникСсылка",
    ),
    (
        MdKind::ExchangePlan,
        "0a52f9de-73ea-4507-81e8-66217bead73a",
        "ExchangePlanRef",
        "ПланОбменаСсылка",
    ),
    (
        MdKind::ChartOfCalculationTypes,
        "593cd424-0877-470d-91f9-b90a982059b4",
        "ChartOfCalculationTypesRef",
        "ПланВидовРасчетаСсылка",
    ),
    (
        MdKind::Document,
        "38bfd075-3e63-4aaa-a93e-94521380d579",
        "DocumentRef",
        "ДокументСсылка",
    ),
    (
        MdKind::ChartOfCharacteristicTypes,
        "99892482-ed55-4fb5-a7f7-20888820a758",
        "ChartOfCharacteristicTypesRef",
        "ПланВидовХарактеристикСсылка",
    ),
    (
        MdKind::ChartOfAccounts,
        "ac606d60-0209-4159-8e4c-794bc091ce38",
        "ChartOfAccountsRef",
        "ПланСчетовСсылка",
    ),
    (
        MdKind::BusinessProcess,
        "214fa4d8-6ba4-4748-a5e1-6332b5887780",
        "BusinessProcessRef",
        "БизнесПроцессСсылка",
    ),
    (
        MdKind::Task,
        "6291e9b3-8df5-44e1-b6b2-d9fe008016c0",
        "TaskRef",
        "ЗадачаСсылка",
    ),
];
pub(crate) fn is_ref_group_kind(kind: MdKind) -> bool {
    REF_GROUPS.iter().any(|(k, _, _, _)| *k == kind)
}

const ROUTE_POINTS: (&str, &str, &str) = (
    "11e5f865-1501-40c6-b4d4-022095a296a5",
    "BusinessProcessRoutePointRef",
    "ТочкаМаршрутаБизнесПроцессаСсылка",
);
pub(crate) const CALL_REF_KINDS: [(MdKind, &str); 2] = [
    (MdKind::Catalog, "CatalogRef"),
    (MdKind::Document, "DocumentRef"),
];
const TAIL_SETS: [(&str, &str, Option<MdKind>); 10] = [
    (
        "474c3bf6-08b5-4ddc-a2ad-989cedf11583",
        "EnumRef",
        Some(MdKind::Enum),
    ),
    (
        "cc48cafe-e438-41a6-a8fc-b4e5abc0f313",
        "ConstantValueManager",
        None,
    ),
    (
        "0a52f9de-73ea-4507-81e8-66217bead73a",
        "ExchangePlanRef",
        Some(MdKind::ExchangePlan),
    ),
    ("280f5f0e-9c8a-49cc-bf6d-4d296cc17a63", "AnyRef", None),
    (
        "214fa4d8-6ba4-4748-a5e1-6332b5887780",
        "BusinessProcessRef",
        Some(MdKind::BusinessProcess),
    ),
    (
        "11e5f865-1501-40c6-b4d4-022095a296a5",
        "BusinessProcessRoutePointRef",
        Some(MdKind::BusinessProcess),
    ),
    (
        "99892482-ed55-4fb5-a7f7-20888820a758",
        "ChartOfCharacteristicTypesRef",
        Some(MdKind::ChartOfCharacteristicTypes),
    ),
    (
        "6291e9b3-8df5-44e1-b6b2-d9fe008016c0",
        "TaskRef",
        Some(MdKind::Task),
    ),
    (
        "ac606d60-0209-4159-8e4c-794bc091ce38",
        "ChartOfAccountsRef",
        Some(MdKind::ChartOfAccounts),
    ),
    (
        "593cd424-0877-470d-91f9-b90a982059b4",
        "ChartOfCalculationTypesRef",
        Some(MdKind::ChartOfCalculationTypes),
    ),
];
const UNSERVED: [MdKind; 1] = [MdKind::CalculationRegister];

pub struct ClientModule {
    pub id: String,
    pub source: Vec<u8>,
}

pub struct ServerModule {
    pub id: String,
    pub name: String,
}

pub struct Window {
    pub sections: Vec<Section>,
    pub pictures: Result<Vec<Picture>, Refusal>,
    pub pictures_xml: Result<String, Refusal>,
    pub picture_variants: std::sync::Arc<std::collections::BTreeMap<String, String>>,
    pub cmi_xml: String,
    pub main: sections::MainSection,
    pub shortcuts: sections::Shortcuts,
    pub main_picture: Option<(Vec<u8>, String)>,
    pub main_picture_zip: bool,
    pub main_picture_svg: bool,
    pub main_unserved: Option<String>,
    pub home: Option<HomePage>,
}

#[derive(Debug, Clone)]
pub struct HomePage {
    pub state: String,
    pub forms: Vec<HomeForm>,
}

#[derive(Debug, Clone)]
pub struct HomeForm {
    pub form: form_host::proto::session::DesktopForm,
    pub visible: bool,
    pub objects: Vec<String>,
}

fn home_page(c: &Configuration, access: &sections::Access<'_>) -> Option<HomePage> {
    let d = form_host::proto::session::desktop(c)?;
    let roles = access.roles.unwrap_or(&[]);
    let forms = d
        .forms
        .into_iter()
        .filter_map(|f| {
            let id = brace::Guid::parse(&f.uuid)?;
            let standard = !f.cid.starts_with("0:");
            let objects: Vec<brace::Guid> = c.objects.iter().find_map(|o| {
                if standard {
                    (o.id == id).then(|| vec![o.id])
                } else if o.id == id && o.kind == MdKind::CommonForm {
                    Some(vec![o.id])
                } else {
                    o.forms.iter().any(|x| x.id == id).then(|| vec![id, o.id])
                }
            })?;
            let holder = objects.last()?.to_string();
            if !(access.has)(&holder, "View") {
                return None;
            }
            let visible = f.visibility.visible(roles);
            Some(HomeForm {
                form: f,
                visible,
                objects: objects
                    .iter()
                    .map(|g| g.to_string().to_ascii_lowercase())
                    .collect(),
            })
        })
        .collect();
    Some(HomePage {
        state: d.state,
        forms,
    })
}

pub const CONFVER_SLOT: &str = "\u{1}confver\u{1}";

pub struct Model {
    pub config_id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub copyright: String,
    pub vendor_url: String,
    pub separators: usize,
    pub supported: bool,
    pub presentation: String,
    pub compat: u32,
    pub langs: String,
    pub confver: String,
    pub confver_bytes: [u8; 16],
    pub types_hash: String,
    pub types_xml: Result<String, Refusal>,
    pub any_ref_xml: Result<String, Refusal>,
    pub ref_set_types: Vec<(String, String)>,
    pub characteristic_types: Vec<(String, Result<String, Refusal>)>,
    pub defined_types: Vec<(String, Result<String, Refusal>)>,
    pub defs_xml: String,
    pub clients: Vec<ClientModule>,
    pub servers: Vec<ServerModule>,
    pub own_commands: HashMap<String, (String, String, String)>,
    pub ref_types: HashMap<String, String>,
    pub type_misc: HashMap<String, TypeMiscMeta>,
    pub window: Result<Window, Refusal>,
    pub lang: String,
    pub splash: Result<Option<Splash>, Refusal>,
    pub panels: Result<Option<String>, Refusal>,
    pub hiding_options: Result<Vec<(String, Vec<String>)>, Refusal>,
    pub(crate) hiding_split: Result<sections::HidingSplit, Refusal>,
    pub options: Vec<String>,
    pub interface: Interface,
    pub modality: u8,
    pub module_ids: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interface {
    Taxi,
    TaxiEnableVersion82,
    Version82,
    Version82EnableTaxi,
    Version85,
    Version85EnableTaxi,
}

impl Interface {
    pub(crate) fn is_v82(self) -> bool {
        matches!(self, Interface::Version82 | Interface::Version82EnableTaxi)
    }

    pub(crate) fn is_v85(self) -> bool {
        matches!(self, Interface::Version85 | Interface::Version85EnableTaxi)
    }
}

pub(crate) fn text(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

pub(crate) fn flag(o: &MdObject, name: &str) -> bool {
    matches!(o.prop(name), Some(Value::Bool(true)))
}

fn config_prop<'a>(c: &'a Configuration, name: &str) -> Option<&'a Value> {
    c.props.iter().find(|p| p.name == name).map(|p| &p.value)
}

fn config_text<'a>(c: &'a Configuration, name: &str) -> Option<&'a str> {
    text(config_prop(c, name))
}

pub(crate) fn local(s: &LocalString, lang: &str) -> Option<String> {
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

pub fn data_separator(c: &Configuration) -> Option<&str> {
    c.of_kind(MdKind::CommonAttribute)
        .find(|o| text(o.prop("DataSeparation")) == Some("Separate"))
        .map(|o| o.name.as_str())
}

fn interface(c: &Configuration) -> Result<Interface, Refusal> {
    match config_text(c, "InterfaceCompatibilityMode").unwrap_or("Taxi") {
        "Taxi" => Ok(Interface::Taxi),
        "TaxiEnableVersion8_2" => Ok(Interface::TaxiEnableVersion82),
        "Version8_2" => Ok(Interface::Version82),
        "Version8_2EnableTaxi" => Ok(Interface::Version82EnableTaxi),
        "Version8_5" => Ok(Interface::Version85),
        "Version8_5EnableTaxi" => Ok(Interface::Version85EnableTaxi),
        other => Err(Refusal(format!("InterfaceCompatibilityMode = {other}"))),
    }
}

fn modality(c: &Configuration) -> Result<u8, Refusal> {
    match config_text(c, "ModalityUseMode").unwrap_or("DontUse") {
        "Use" => Ok(0),
        "UseWithWarnings" => Ok(1),
        "DontUse" => Ok(2),
        other => Err(Refusal(format!("ModalityUseMode = {other}"))),
    }
}

impl Model {
    pub fn build(c: &Configuration, storage: &StorageMap) -> Result<Model, Refusal> {
        Model::build_with(
            c,
            storage,
            &sections::Access {
                roles: None,
                has: &|_, _| true,
            },
        )
    }

    pub(crate) fn build_with(
        c: &Configuration,
        storage: &StorageMap,
        access: &sections::Access<'_>,
    ) -> Result<Model, Refusal> {
        Self::build_with_extensions(
            c,
            storage,
            access,
            &super::extensions::ExtModules::default(),
        )
    }

    pub(crate) fn build_with_extensions(
        c: &Configuration,
        storage: &StorageMap,
        access: &sections::Access<'_>,
        ext: &super::extensions::ExtModules,
    ) -> Result<Model, Refusal> {
        if config_text(c, "ScriptVariant").is_some_and(|v| v != "Russian") {
            return Err(Refusal("a script variant other than Russian".into()));
        }
        let interface = interface(c)?;
        let modality = modality(c)?;
        let config_id = c.id.to_string();
        let name = config_text(c, "Name").unwrap_or_default().to_owned();
        let (lang, langs) = languages(c)?;
        let presentation = match config_prop(c, "Synonym") {
            Some(Value::LStr(s)) => local(s, &lang),
            _ => None,
        }
        .unwrap_or_else(|| name.clone());
        let compat = compat(c)?;
        let types_xml = unserved(c).and_then(|()| {
            let view = |o: &MdObject| (access.has)(&o.id.to_string(), "View");
            types_xml(c, storage, &lang, compat, &ext.own_data_ids, &view)
        });
        let any_ref_xml = unserved(c).and_then(|()| any_ref_xml(c));
        let ref_set_types = ref_set_types(c);
        let characteristic_types = characteristic_types(c);
        let defined_types = defined_types(c);
        let types_hash = types_version(&types_xml);
        let (defs_xml, clients, servers) = modules(c, &config_id, ext)?;
        let module_ids = server_module_ids(c, &config_id);
        let window =
            unserved(c).and_then(|()| window(c, &config_id, &lang, interface, compat, access));
        let splash = splash(c, &lang);
        let hiding_options = sections::hiding_options(c);
        let hiding_split = sections::hiding_options_split(c);
        let panels = panels(c, &window);
        let options = c
            .of_kind(MdKind::FunctionalOption)
            .map(|o| o.name.clone())
            .collect();
        let mut ref_types = HashMap::new();
        for (kind, set) in CALL_REF_KINDS.into_iter().chain([(
            MdKind::ChartOfCharacteristicTypes,
            "ChartOfCharacteristicTypesRef",
        )]) {
            for o in c.of_kind(kind) {
                if let Some(t) = o.generated_types.iter().find(|t| t.category == "Ref") {
                    ref_types.insert(t.type_id.to_string(), format!("{set}.{}", o.name));
                }
            }
        }
        let type_misc = type_misc_index(c);
        let mut h = Sha256::new();
        let (cmi, pictures_xml) = match &window {
            Ok(w) => (
                Ok(format!("{}{:?}", w.cmi_xml, w.shortcuts)),
                w.pictures_xml.clone(),
            ),
            Err(r) => (Err(r.clone()), Err(r.clone())),
        };
        let defs = Ok(defs_xml.clone());
        for part in [&types_xml, &defs, &cmi, &pictures_xml] {
            let part = answer_bytes(part);
            h.update((part.len() as u64).to_le_bytes());
            h.update(part);
        }
        for m in &clients {
            h.update((m.source.len() as u64).to_le_bytes());
            h.update(&m.source);
        }
        if let Ok(w) = &window {
            for p in w.pictures.iter().flatten() {
                h.update((p.file.len() as u64).to_le_bytes());
                h.update(&p.file);
            }
            if let Some((main, _)) = &w.main_picture {
                h.update((main.len() as u64).to_le_bytes());
                h.update(main);
            }
        }
        if let Ok(Some(sp)) = &splash {
            h.update((sp.file.len() as u64).to_le_bytes());
            h.update(&sp.file);
            h.update(sp.copyright.as_bytes());
        }
        h.update(super::build_id::build_id());
        let forms = form_host::proto::session::forms_token(c);
        h.update((forms.len() as u64).to_le_bytes());
        h.update(forms.as_bytes());
        let nothing_hidden = std::collections::HashSet::new();
        for section in window.iter().flat_map(|w| &w.sections) {
            let xml = section
                .navigator_xml(&nothing_hidden)
                .ok()
                .flatten()
                .unwrap_or_default();
            h.update((xml.len() as u64).to_le_bytes());
            h.update(xml.as_bytes());
        }
        match &hiding_options {
            Ok(hiding) => {
                for (name, objects) in hiding {
                    h.update((name.len() as u64).to_le_bytes());
                    h.update(name.as_bytes());
                    for o in objects {
                        h.update(o.as_bytes());
                    }
                }
            }
            Err(r) => h.update(r.0.as_bytes()),
        }
        if !ext.confver_salt.is_empty() {
            h.update((ext.confver_salt.len() as u64).to_le_bytes());
            h.update(&ext.confver_salt);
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
            copyright: match config_prop(c, "Copyright") {
                Some(Value::LStr(t)) => local(t, &lang).unwrap_or_default(),
                _ => String::new(),
            },
            vendor_url: match config_prop(c, "VendorInformationAddress") {
                Some(Value::LStr(t)) => local(t, &lang).unwrap_or_default(),
                _ => String::new(),
            },
            separators: c
                .of_kind(MdKind::CommonAttribute)
                .filter(|o| text(o.prop("DataSeparation")) == Some("Separate"))
                .count(),
            supported: c
                .parts
                .binaries
                .iter()
                .any(|(n, _)| n.starts_with("ParentConfigurations")),
            presentation,
            compat,
            types_hash,
            types_xml,
            any_ref_xml,
            ref_set_types,
            characteristic_types,
            defined_types,
            defs_xml,
            own_commands: ext.own_commands.clone(),
            clients,
            servers,
            ref_types,
            type_misc,
            window,
            lang: lang.clone(),
            splash,
            panels,
            hiding_options,
            hiding_split,
            options,
            interface,
            modality,
            module_ids,
        })
    }

    pub fn refusals(&self) -> Vec<(&'static str, &Refusal)> {
        let sections = self
            .window
            .iter()
            .flat_map(|w| &w.sections)
            .map(|s| ("cmi/commands of a section", s.refusal()));
        [
            ("types", self.types_xml.as_ref().err()),
            ("cmi, pictureCollection", self.window.as_ref().err()),
            (
                "pictureCollection",
                self.window
                    .as_ref()
                    .ok()
                    .and_then(|w| w.pictures.as_ref().err()),
            ),
            ("splash", self.splash.as_ref().err()),
            (
                "the panels of the configuration",
                self.panels.as_ref().err(),
            ),
        ]
        .into_iter()
        .chain(sections)
        .chain([("functional options", self.hiding_options.as_ref().err())])
        .filter_map(|(what, r)| r.map(|r| (what, r)))
        .collect()
    }

    pub fn section(&self, id: &str) -> Option<&Section> {
        self.window
            .iter()
            .flat_map(|w| &w.sections)
            .find(|s| s.id.eq_ignore_ascii_case(id))
    }

    pub fn section_of_point(&self, point: &str) -> Option<&Section> {
        let name = point.strip_prefix("e1cib/navigationpoint/")?;
        self.window
            .iter()
            .flat_map(|w| &w.sections)
            .find(|s| fold(&s.name) == fold(name))
    }

    pub fn full_name(&self) -> String {
        let mut out = if self.version.is_empty() {
            self.presentation.clone()
        } else {
            format!("{} ({})", self.presentation, self.version)
        };
        if !self.copyright.is_empty() {
            out.push('\n');
            out.push_str(&self.copyright);
        }
        if !self.vendor_url.is_empty() {
            out.push_str(&format!("\n({})", self.vendor_url));
        }
        out
    }
}

pub(crate) fn fold(name: &str) -> String {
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

fn answer_bytes(answer: &Result<String, Refusal>) -> &[u8] {
    match answer {
        Ok(text) => text.as_bytes(),
        Err(r) => r.0.as_bytes(),
    }
}

fn unserved(c: &Configuration) -> Result<(), Refusal> {
    for kind in UNSERVED {
        if let Some(o) = c.of_kind(kind).next() {
            return Err(Refusal(format!(
                "objects of the kind {kind:?} ({}) in the types and the main window of the thin client",
                o.name
            )));
        }
    }
    Ok(())
}

pub(crate) fn window(
    c: &Configuration,
    config_id: &str,
    lang: &str,
    interface: Interface,
    compat: u32,
    access: &sections::Access<'_>,
) -> Result<Window, Refusal> {
    let settings = sections::configuration_settings(c.parts.command_interface.as_ref())?;
    let main = sections::main_section(c, lang, c.parts.main_section.as_ref(), access)?;
    let (main_picture, main_picture_zip, main_picture_svg, main_unserved) =
        match main_section_picture(c) {
            Ok(Some((p, kind))) => (
                Some(p),
                kind == MainPicture::Zip,
                kind == MainPicture::Svg,
                None,
            ),
            Ok(None) => (None, false, false, None),
            Err(r) => (None, false, false, Some(r.0)),
        };
    if !matches!(
        interface,
        Interface::Taxi
            | Interface::Version85
            | Interface::Version85EnableTaxi
            | Interface::TaxiEnableVersion82
            | Interface::Version82EnableTaxi
    ) && (!main.is_empty()
        || main_picture.is_some()
        || main_unserved.is_some()
        || !settings.subsystems_order.is_empty())
    {
        return Err(Refusal(format!(
            "the command interface or the picture of the main section in the interface {interface:?}"
        )));
    }
    let sections = sections::sections(c, lang, &settings, access)?;
    let pictures = pictures::pictures(c).map_err(Refusal::from);
    for s in &sections {
        if let Some(p) = &s.picture
            && !s.picture_std
            && c.find(MdKind::CommonPicture, p).is_none()
        {
            return Err(Refusal(format!(
                "the picture {p} of the subsystem {}",
                s.name
            )));
        }
    }
    let pictures_xml = pictures
        .as_ref()
        .map_err(Refusal::clone)
        .and_then(|p| pictures::info_xml(p, compat).map_err(Refusal::from));
    let picture_variants = std::sync::Arc::new(
        pictures
            .as_ref()
            .map(|ps| pictures::variants_by_name(ps))
            .unwrap_or_default(),
    );
    let shortcuts = sections::shortcuts(c, lang, access)?;
    let cmi_xml = cmi_xml(
        config_id,
        &sections,
        &main,
        main_picture.is_some() || main_unserved.is_some(),
        interface,
        &shortcuts.xml(&std::collections::HashSet::new()),
    );
    let main_picture = main_picture.map(|png| {
        let version = version_of(&png);
        (png, version)
    });
    Ok(Window {
        sections,
        pictures,
        pictures_xml,
        picture_variants,
        cmi_xml,
        main,
        shortcuts,
        main_picture,
        main_picture_zip,
        main_picture_svg,
        main_unserved,
        home: home_page(c, access),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainPicture {
    Png,
    Zip,
    Svg,
}

fn main_section_picture(c: &Configuration) -> Result<Option<(Vec<u8>, MainPicture)>, Refusal> {
    if let Some(p) = c.config_picture("MainSectionPicture")
        && !p.load_transparent
        && p.transparent_pixel.is_none()
    {
        if p.ext == "zip" {
            return Ok(Some((p.data.clone(), MainPicture::Zip)));
        }
        if p.ext == "svg" {
            let text = String::from_utf8_lossy(&p.data).to_lowercase();
            if ["<script", "<set", "<foreignobject"]
                .iter()
                .any(|t| text.contains(t))
            {
                return Err(Refusal(
                    "the SVG picture MainSectionPicture of the configuration with script, set or foreignObject"
                        .to_string(),
                ));
            }
            return Ok(Some((p.data.clone(), MainPicture::Svg)));
        }
    }
    Ok(config_png(c, "MainSectionPicture")?.map(|png| (png, MainPicture::Png)))
}

type PictureAnswer = (Vec<u8>, &'static str, String);

fn config_picture_file(c: &Configuration, name: &str) -> Result<Option<PictureAnswer>, Refusal> {
    let Some(p) = c.config_picture(name) else {
        return Ok(None);
    };
    if p.load_transparent || p.transparent_pixel.is_some() {
        return Err(Refusal(format!(
            "the transparent picture {name} of the configuration of the form {}",
            p.ext
        )));
    }
    let d = &p.data;
    let inline = "inline; filename*=\"utf-8'en'untitled\"".to_owned();
    let attachment = |ext: &str| format!("attachment; filename*=\"utf-8'en'picture.{ext}\"");
    let (ty, disposition) = if d.starts_with(b"BM") {
        ("image/bmp", inline)
    } else if d.starts_with(b"\x89PNG") {
        ("image/png", inline)
    } else if d.starts_with(b"GIF8") {
        ("image/gif", inline)
    } else if d.starts_with(&[0xff, 0xd8, 0xff]) {
        ("image/jpeg", inline)
    } else if d.starts_with(b"II*\0") || d.starts_with(b"MM\0*") {
        ("image/tiff", inline)
    } else if d.starts_with(&[0, 0, 1, 0]) {
        ("application/octet-stream", attachment("ico"))
    } else if d.starts_with(&[1, 0, 0, 0]) && d.get(40..44) == Some(b" EMF") {
        ("application/octet-stream", attachment("emf"))
    } else if d.starts_with(&[0xd7, 0xcd, 0xc6, 0x9a]) || d.starts_with(&[1, 0, 9, 0]) {
        ("application/octet-stream", attachment("wmf"))
    } else if d.starts_with(b"PK\x03\x04") {
        ("application/octet-stream", attachment("zip"))
    } else if p.ext == "svg" || d.windows(4).take(512).any(|w| w == b"<svg") {
        return Err(Refusal(format!(
            "the SVG picture {name} of the configuration"
        )));
    } else {
        ("application/octet-stream", inline)
    };
    Ok(Some((p.data.clone(), ty, disposition)))
}

fn config_png(c: &Configuration, name: &str) -> Result<Option<Vec<u8>>, Refusal> {
    let Some(p) = c.config_picture(name) else {
        return Ok(None);
    };
    if p.ext != "png" || p.load_transparent || p.transparent_pixel.is_some() {
        return Err(Refusal(format!(
            "the picture {name} of the configuration of the form {} (transparent: {})",
            p.ext, p.load_transparent
        )));
    }
    Ok(Some(p.data.clone()))
}

#[derive(Debug, Clone)]
pub struct Splash {
    pub file: Vec<u8>,
    pub content_type: &'static str,
    pub disposition: String,
    pub copyright: String,
}

/// answer and `metadata/splash`) [S, demo base 000, 003]. The text is not `Copyright` (a «Copyright © …» text there) but
fn splash(c: &Configuration, lang: &str) -> Result<Option<Splash>, Refusal> {
    let Some((file, content_type, disposition)) = config_picture_file(c, "Splash")? else {
        return Ok(None);
    };
    match config_prop(c, "BriefInformation") {
        Some(Value::LStr(t)) => match local(t, lang) {
            Some(copyright) if !copyright.is_empty() => Ok(Some(Splash {
                file,
                content_type,
                disposition,
                copyright,
            })),
            _ => Err(Refusal("a splash without BriefInformation".into())),
        },
        _ => Err(Refusal("a splash without BriefInformation".into())),
    }
}

fn panels(c: &Configuration, window: &Result<Window, Refusal>) -> Result<Option<String>, Refusal> {
    let Some(panels) = sections::client_panels(c)? else {
        return Ok(None);
    };
    let w = window.as_ref().map_err(Refusal::clone)?;
    w.main
        .func_menu_xml()
        .map_err(|r| Refusal(format!("the menu of functions of the root section: {r}")))?;
    Ok(Some(panels))
}

fn languages(c: &Configuration) -> Result<(String, String), Refusal> {
    let default = match config_prop(c, "DefaultLanguage") {
        Some(Value::Ref(r)) => r.name.rsplit('.').next().unwrap_or_default().to_owned(),
        Some(Value::Text(t)) => t.rsplit('.').next().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let mut default_code = String::new();
    for l in c.of_kind(MdKind::Language) {
        if !default.is_empty() && l.name == default {
            default_code = text(l.prop("LanguageCode")).unwrap_or_default().to_owned();
            break;
        }
    }
    if !default_code.is_empty() && default_code != "ru" {
        return Err(Refusal(format!("the default language {default_code}")));
    }
    let mut items = String::new();
    for l in c.of_kind(MdKind::Language) {
        let lc = text(l.prop("LanguageCode")).unwrap_or_default();
        let shown = local(&l.synonym, &default_code)
            .or_else(|| local(&l.synonym, lc))
            .unwrap_or_else(|| l.name.clone());
        items.push_str(&format!(
            "<app:lang id=\"{}\" code=\"{}\">{}</app:lang>",
            esc(lc),
            esc(&l.name),
            esc(&shown)
        ));
    }
    let alias = "ru";
    let langs = format!(
        "<app:langs alias=\"{alias}\" current=\"{default_code}\" default=\"{default_code}\">{items}</app:langs>"
    );
    let lang = if default_code.is_empty() {
        alias.to_owned()
    } else {
        default_code
    };
    Ok((lang, langs))
}

fn type_of<'o>(o: &'o MdObject, category: &str) -> Result<&'o md_model::GeneratedType, Refusal> {
    o.generated_types
        .iter()
        .find(|t| t.category == category)
        .ok_or_else(|| {
            Refusal(format!(
                "{}.{} without its type {category}",
                o.kind.as_str(),
                o.name
            ))
        })
}

fn table_of(o: &MdObject, storage: &StorageMap, reference: bool) -> Result<u32, Refusal> {
    let s = storage
        .object(o.id)
        .ok_or_else(|| Refusal(format!("{} without its table in the base", o.name)))?;
    let n = if reference {
        storage.ref_number(s.main)
    } else {
        Some(storage.table(s.main).number).filter(|n| *n != 0)
    };
    n.ok_or_else(|| Refusal(format!("{} without its table in the base", o.name)))
}

fn route_points_table(o: &MdObject, storage: &StorageMap) -> Result<u32, Refusal> {
    storage
        .object(o.id)
        .into_iter()
        .flat_map(|s| s.service.iter())
        .map(|(_, t)| storage.table(*t))
        .find(|t| t.phys.starts_with("_BPrPoints"))
        .map(|t| t.number)
        .filter(|n| *n != 0)
        .ok_or_else(|| {
            Refusal(format!(
                "the route points of {} without their table",
                o.name
            ))
        })
}

fn common_applies(ca: &MdObject, full: &str) -> bool {
    let auto = text(ca.prop("AutoUse")).is_none_or(|u| u == "Use");
    let Some(Value::Xml(content)) = ca.prop("Content") else {
        return auto;
    };
    for item in content.children.iter().filter(|c| c.name == "xr:Item") {
        let part = |name: &str| {
            item.children
                .iter()
                .find(|c| c.name == name)
                .and_then(|c| c.text.as_deref())
        };
        if part("xr:Metadata") != Some(full) {
            continue;
        }
        return match part("xr:Use") {
            Some("Use") => true,
            Some("DontUse") => false,
            _ => auto,
        };
    }
    auto
}

fn separators_of(c: &Configuration, full: &str) -> Result<String, Refusal> {
    let mut out = String::new();
    for ca in c.of_kind(MdKind::CommonAttribute) {
        if text(ca.prop("DataSeparation")) != Some("Separate")
            || text(ca.prop("SeparatedDataUse")) != Some("IndependentlyAndSimultaneously")
            || !common_applies(ca, full)
        {
            continue;
        }
        let number = matches!(ca.prop("Type"), Some(Value::Type(t))
            if matches!(t.types.as_slice(), [one] if one.name.legacy_qname().as_deref() == Some("xs:decimal")));
        if !number {
            return Err(Refusal(format!(
                "the separator {} of {full} not of the type Number",
                ca.name
            )));
        }
        out.push_str(&format!(
            "<app:sep name=\"{}\" type=\"xs:decimal\"/>",
            esc(&ca.name)
        ));
    }
    Ok(out)
}

fn set_members(c: &Configuration, set: &str) -> Option<Vec<String>> {
    let kind = match set {
        "cfg:CatalogRef" => MdKind::Catalog,
        "cfg:DocumentRef" => MdKind::Document,
        "cfg:EnumRef" => MdKind::Enum,
        "cfg:ExchangePlanRef" => MdKind::ExchangePlan,
        "cfg:ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "cfg:ChartOfAccountsRef" => MdKind::ChartOfAccounts,
        "cfg:ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
        "cfg:BusinessProcessRef" => MdKind::BusinessProcess,
        "cfg:TaskRef" => MdKind::Task,
        _ => return None,
    };
    Some(
        c.of_kind(kind)
            .map(|o| format!("{set}.{}", o.name))
            .collect(),
    )
}

fn dimension_type(
    c: &Configuration,
    register: &MdObject,
    d: &md_model::Child,
    compat: u32,
) -> Result<String, Refusal> {
    let refused = || {
        Refusal(format!(
            "the type of the dimension {} of InformationRegister.{}",
            d.name, register.name
        ))
    };
    let t = c.expand_type(d.type_desc().ok_or_else(refused)?);
    if t.types.len() > 1 {
        return Ok(String::new());
    }
    let mut types = Vec::new();
    for one in &t.types {
        let name = one.name.legacy_qname().ok_or_else(refused)?;
        if !one.set {
            types.push(name);
        } else if name == "cfg:AnyIBRef" {
            return Ok(format!(" type=\"{}\"", any_ib_ref(compat)));
        } else {
            types.extend(set_members(c, &name).ok_or_else(refused)?);
        }
    }
    let one = match types.as_slice() {
        [one] => one,
        [] => return Err(refused()),
        _ => return Ok(String::new()),
    };
    let reference = one
        .strip_prefix("cfg:")
        .and_then(|n| n.split_once('.'))
        .is_some_and(|(set, _)| set.ends_with("Ref"));
    if matches!(
        one.as_str(),
        "xs:string" | "xs:decimal" | "xs:boolean" | "xs:dateTime" | "v8:UUID"
    ) || reference
    {
        Ok(format!(" type=\"{}\"", esc(one)))
    } else {
        Err(refused())
    }
}

fn record_presentation(o: &MdObject, lang: &str) -> Result<String, Refusal> {
    let record = match o.prop("RecordPresentation") {
        Some(Value::LStr(t)) => local(t, lang),
        _ => None,
    };
    Ok(record.unwrap_or_else(|| o.name.clone()))
}

pub const ANY_REF: &str = "280f5f0e-9c8a-49cc-bf6d-4d296cc17a63";

fn any_ref_xml(c: &Configuration) -> Result<String, Refusal> {
    let mut ids = std::collections::BTreeSet::new();
    for o in &c.objects {
        match o.kind {
            MdKind::Enum
            | MdKind::Catalog
            | MdKind::ExchangePlan
            | MdKind::Document
            | MdKind::ChartOfCharacteristicTypes
            | MdKind::ChartOfAccounts
            | MdKind::ChartOfCalculationTypes
            | MdKind::Task => {
                ids.insert(type_of(o, "Ref")?.type_id.to_string().to_lowercase());
            }
            MdKind::BusinessProcess => {
                ids.insert(type_of(o, "Ref")?.type_id.to_string().to_lowercase());
                if let Ok(rp) = type_of(o, "RoutePointRef") {
                    ids.insert(rp.type_id.to_string().to_lowercase());
                }
            }
            _ => {}
        }
    }
    let mut r = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
clsid=\"{ANY_REF}\" name=\"cfg:AnyRef\">"
    );
    for id in ids {
        r.push_str(&format!("<app:type>{id}</app:type>"));
    }
    r.push_str("</response>");
    Ok(r)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickChoiceMode {
    SoftFromForm,
    SoftInList,
    HardFromForm,
    HardInList,
}

impl QuickChoiceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            QuickChoiceMode::SoftFromForm => "SoftFromForm",
            QuickChoiceMode::SoftInList => "SoftInList",
            QuickChoiceMode::HardFromForm => "HardFromForm",
            QuickChoiceMode::HardInList => "HardInList",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypeMiscMeta {
    pub obj_id: brace::Guid,
    pub kind: MdKind,
    pub qcm: Option<QuickChoiceMode>,
    pub create_on_input_use: bool,
    pub ibscm_background: bool,
    pub choi_auto: bool,
}

pub const CORE85_MISC_TYPES: [&str; 22] = [
    "b0be78f2-0ee6-4d31-a3bb-77dd32ba5bec",
    "9b6abf8b-0173-48e5-b0a0-83b21fcf63c5",
    "aae38c48-a877-411c-a6d3-fbaa1f83c4bd",
    "5d4125ad-f6e7-4313-be32-f71d0ab60915",
    "4772b3b4-f4a3-49c0-a1a5-8cb5961511a3",
    "ee8d3e7c-f930-4a76-8aad-4ff9083a6ea6",
    "e6f51714-91cb-4dce-94fe-90ae3e3e1ad1",
    "0387f3a2-7df5-4804-948b-4580a51e4a15",
    "2fdc88ec-7c9b-43cd-8ba5-873f043bdd88",
    "d47d59f8-73f0-481c-8b5e-f6384c0a4804",
    "e199ca70-93cf-46ce-a54b-6edc88c3a296",
    "af40a278-63bc-478e-91a8-19e0d16b10b5",
    "4500381b-db30-4a10-9db4-990038032acf",
    "220455ea-6c85-4513-996f-bbe79ed07774",
    "3ee983d7-ace7-40f9-bb7e-2e916fcddd56",
    "fc01b5df-97fe-449b-83d4-218a090e681e",
    "f5c65050-3bbb-11d5-b988-0050bae0a95d",
    "acf6192e-81ca-46ef-93a6-5a6968b78663",
    "e603c0f2-92fb-4d47-8f38-a44a381cf235",
    "9cd510c7-abfc-11d4-9434-004095e12fc7",
    "9cd510c8-abfc-11d4-9434-004095e12fc7",
    "87126200-3e98-44e0-b931-ccb1d7edc497",
];

fn map_choice_mode(o: &MdObject, default_quick_choice: bool) -> QuickChoiceMode {
    let quick = match o.prop("QuickChoice") {
        Some(Value::Bool(b)) => *b,
        _ => default_quick_choice,
    };
    match text(o.prop("ChoiceMode")) {
        Some("FromForm") => QuickChoiceMode::HardFromForm,
        Some("QuickChoice") => QuickChoiceMode::HardInList,
        _ => {
            if quick {
                QuickChoiceMode::SoftInList
            } else {
                QuickChoiceMode::SoftFromForm
            }
        }
    }
}

fn type_misc_index(c: &Configuration) -> HashMap<String, TypeMiscMeta> {
    let mut out = HashMap::new();
    for o in &c.objects {
        let has_create_on_input = matches!(
            o.kind,
            MdKind::Catalog
                | MdKind::Document
                | MdKind::ExchangePlan
                | MdKind::ChartOfCharacteristicTypes
                | MdKind::ChartOfAccounts
                | MdKind::ChartOfCalculationTypes
                | MdKind::BusinessProcess
                | MdKind::Task
        );
        let create_on_input_use =
            has_create_on_input && text(o.prop("CreateOnInput")) == Some("Use");
        let has_choi = has_create_on_input || o.kind == MdKind::Enum;
        let choi_auto = has_choi && text(o.prop("ChoiceHistoryOnInput")) != Some("DontUse");
        let bg = has_create_on_input
            && text(o.prop("ChoiceDataGetModeOnInputByString")) == Some("Background");
        for gt in &o.generated_types {
            let is_ref = gt.category == "Ref";
            let qcm = if is_ref {
                match o.kind {
                    MdKind::Catalog
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ExchangePlan
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes => Some(map_choice_mode(o, false)),
                    MdKind::Enum => Some(map_choice_mode(o, true)),
                    MdKind::Document => Some(QuickChoiceMode::HardFromForm),
                    MdKind::BusinessProcess | MdKind::Task => Some(QuickChoiceMode::SoftFromForm),
                    _ => None,
                }
            } else if gt.category == "RoutePointRef" && o.kind == MdKind::BusinessProcess {
                Some(QuickChoiceMode::HardInList)
            } else {
                None
            };
            out.insert(
                gt.type_id.to_string().to_lowercase(),
                TypeMiscMeta {
                    obj_id: o.id,
                    kind: o.kind,
                    qcm,
                    create_on_input_use,
                    ibscm_background: is_ref && bg,
                    choi_auto,
                },
            );
        }
    }
    out
}

fn ref_set_types(c: &Configuration) -> Vec<(String, String)> {
    const SETS: [(MdKind, &str, &str, &str); 21] = [
        (
            MdKind::Enum,
            "Ref",
            "474c3bf6-08b5-4ddc-a2ad-989cedf11583",
            "EnumRef",
        ),
        (
            MdKind::Catalog,
            "Ref",
            "e61ef7b8-f3e1-4f4b-8ac7-676e90524997",
            "CatalogRef",
        ),
        (
            MdKind::ExchangePlan,
            "Ref",
            "0a52f9de-73ea-4507-81e8-66217bead73a",
            "ExchangePlanRef",
        ),
        (
            MdKind::Document,
            "Ref",
            "38bfd075-3e63-4aaa-a93e-94521380d579",
            "DocumentRef",
        ),
        (
            MdKind::ChartOfCharacteristicTypes,
            "Ref",
            "99892482-ed55-4fb5-a7f7-20888820a758",
            "ChartOfCharacteristicTypesRef",
        ),
        (
            MdKind::ChartOfAccounts,
            "Ref",
            "ac606d60-0209-4159-8e4c-794bc091ce38",
            "ChartOfAccountsRef",
        ),
        (
            MdKind::ChartOfCalculationTypes,
            "Ref",
            "593cd424-0877-470d-91f9-b90a982059b4",
            "ChartOfCalculationTypesRef",
        ),
        (
            MdKind::BusinessProcess,
            "Ref",
            "214fa4d8-6ba4-4748-a5e1-6332b5887780",
            "BusinessProcessRef",
        ),
        (
            MdKind::BusinessProcess,
            "RoutePointRef",
            "11e5f865-1501-40c6-b4d4-022095a296a5",
            "BusinessProcessRoutePointRef",
        ),
        (
            MdKind::Task,
            "Ref",
            "6291e9b3-8df5-44e1-b6b2-d9fe008016c0",
            "TaskRef",
        ),
        (
            MdKind::Catalog,
            "Object",
            "e2cb8e3e-31d7-4ebb-8cd2-3187c9586dce",
            "CatalogObject",
        ),
        (
            MdKind::Document,
            "Object",
            "f72bc2d7-45ee-4e28-84f8-87e13876a85b",
            "DocumentObject",
        ),
        (
            MdKind::ChartOfCharacteristicTypes,
            "Object",
            "8f03014d-120b-4706-a0d8-d914e8fb56f3",
            "ChartOfCharacteristicTypesObject",
        ),
        (
            MdKind::ExchangePlan,
            "Object",
            "b07cb0a1-1ca9-4efd-8824-140e7c7fe683",
            "ExchangePlanObject",
        ),
        (
            MdKind::ChartOfAccounts,
            "Object",
            "71b5c8fd-60d6-4b3f-abd6-99e41a45d05c",
            "ChartOfAccountsObject",
        ),
        (
            MdKind::ChartOfCalculationTypes,
            "Object",
            "58624d2c-d2af-4161-bd55-e2c2e2f2c0e6",
            "ChartOfCalculationTypesObject",
        ),
        (
            MdKind::BusinessProcess,
            "Object",
            "1ea9fa7c-007b-4d21-8e10-1c311e80703f",
            "BusinessProcessObject",
        ),
        (
            MdKind::Task,
            "Object",
            "f2e2c026-7780-42d0-8008-4d5ba4a2432e",
            "TaskObject",
        ),
        (
            MdKind::InformationRegister,
            "RecordSet",
            "07a69271-b204-40d7-842e-a5ce48c0c9bc",
            "InformationRegisterRecordSet",
        ),
        (
            MdKind::Sequence,
            "RecordSet",
            "90639d75-0c70-4dce-994e-17840d13a3e3",
            "SequenceRecordSet",
        ),
        (
            MdKind::Constant,
            "ValueManager",
            "cc48cafe-e438-41a6-a8fc-b4e5abc0f313",
            "ConstantValueManager",
        ),
    ];
    let mut out = Vec::with_capacity(SETS.len());
    for (kind, category, clsid, name) in SETS {
        let ids: std::collections::BTreeSet<String> = c
            .of_kind(kind)
            .filter_map(|o| type_of(o, category).ok())
            .map(|t| t.type_id.to_string().to_lowercase())
            .collect();
        let mut r = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
clsid=\"{clsid}\" name=\"cfg:{name}\">"
        );
        for id in ids {
            r.push_str(&format!("<app:type>{id}</app:type>"));
        }
        r.push_str("</response>");
        out.push((clsid.to_string(), r));
    }
    out
}

fn characteristic_types(c: &Configuration) -> Vec<(String, Result<String, Refusal>)> {
    c.of_kind(MdKind::ChartOfCharacteristicTypes)
        .filter_map(|o| {
            let t = o
                .generated_types
                .iter()
                .find(|t| t.category == "Characteristic")?;
            let clsid = t.type_id.to_string().to_lowercase();
            let qname = format!("cfg:Characteristic.{}", esc(&o.name));
            Some((clsid.clone(), type_set_xml(c, o, &clsid, &qname)))
        })
        .collect()
}

fn defined_types(c: &Configuration) -> Vec<(String, Result<String, Refusal>)> {
    c.of_kind(MdKind::DefinedType)
        .filter_map(|o| {
            let t = o
                .generated_types
                .iter()
                .find(|t| t.category == "DefinedType")?;
            let clsid = t.type_id.to_string().to_lowercase();
            let qname = format!("cfg:DefinedType.{}", esc(&o.name));
            Some((clsid.clone(), type_set_xml(c, o, &clsid, &qname)))
        })
        .collect()
}

fn resolve_type_set_member(c: &Configuration, t: &md_model::TypeRef) -> Option<String> {
    let q = t.name.legacy_qname().unwrap_or_default();
    let fixed = match q.as_str() {
        "xs:boolean" => Some("5d4125ad-f6e7-4313-be32-f71d0ab60915"),
        "xs:decimal" => Some("b0be78f2-0ee6-4d31-a3bb-77dd32ba5bec"),
        "xs:string" => Some("9b6abf8b-0173-48e5-b0a0-83b21fcf63c5"),
        "xs:dateTime" => Some("aae38c48-a877-411c-a6d3-fbaa1f83c4bd"),
        "xs:base64Binary" => Some("87126200-3e98-44e0-b931-ccb1d7edc497"),
        "xs:QName" => Some("3330818a-d0f6-466d-a8a1-75e98516f972"),
        "v8:Null" => Some("af40a278-63bc-478e-91a8-19e0d16b10b5"),
        "v8:Type" => Some("d47d59f8-73f0-481c-8b5e-f6384c0a4804"),
        "v8:Undefined" => Some("ee8d3e7c-f930-4a76-8aad-4ff9083a6ea6"),
        "v8:UUID" => Some("fc01b5df-97fe-449b-83d4-218a090e681e"),
        "v8:ValueStorage" => Some("e199ca70-93cf-46ce-a54b-6edc88c3a296"),
        "v8:TypeDescription" => Some("f5c65050-3bbb-11d5-b988-0050bae0a95d"),
        "v8:ValueListType" => Some("4772b3b4-f4a3-49c0-a1a5-8cb5961511a3"),
        "v8:ValueTable" => Some("acf6192e-81ca-46ef-93a6-5a6968b78663"),
        "v8:ValueTree" => Some("e603c0f2-92fb-4d47-8f38-a44a381cf235"),
        "v8:Array" => Some("51e7a0d2-530b-11d4-b98a-008048da3034"),
        "v8:FixedArray" => Some("4500381b-db30-4a10-9db4-990038032acf"),
        "v8:Structure" => Some("4238019d-7e49-4fc9-91db-b6b951d5cf8e"),
        "v8:FixedStructure" => Some("3ee983d7-ace7-40f9-bb7e-2e916fcddd56"),
        "v8:Map" => Some("3d48feae-a9c6-4c5a-a099-9eb6477630c6"),
        "v8:FixedMap" => Some("220455ea-6c85-4513-996f-bbe79ed07774"),
        "v8:StandardBeginningDate" => Some("0387f3a2-7df5-4804-948b-4580a51e4a15"),
        "v8:StandardPeriod" => Some("2fdc88ec-7c9b-43cd-8ba5-873f043bdd88"),
        "v8:NumberQualifiers" => Some("f6f6ce00-392c-49ed-8c6e-4e0295fd4051"),
        "v8:StringQualifiers" => Some("a5e1773c-a947-455a-a2f7-c51736d3f2de"),
        "v8:DateQualifiers" => Some("e73e1337-53df-4b30-a78c-ee1e8cf30fc0"),
        "v8:BinaryDataQualifiers" => Some("73315712-166d-400d-adaf-287bd8f41b8d"),
        "v8ui:Picture" => Some("e6f51714-91cb-4dce-94fe-90ae3e3e1ad1"),
        "v8ui:Color" => Some("9cd510c7-abfc-11d4-9434-004095e12fc7"),
        "v8ui:Font" => Some("9cd510c8-abfc-11d4-9434-004095e12fc7"),
        "v8ui:Border" => Some("4d10ca00-111a-4d43-9c96-92cd773716de"),
        "v8ui:Line" => Some("20da8ba7-aab3-445e-ae6b-6b206014abc9"),
        "cfg:AnyRef" | "ent:AnyRef" | "ent:AnyIBRef" | "cfg:AnyIBRef" => Some(ANY_REF),
        "cfg:CatalogRef" => Some("e61ef7b8-f3e1-4f4b-8ac7-676e90524997"),
        "cfg:DocumentRef" => Some("38bfd075-3e63-4aaa-a93e-94521380d579"),
        "cfg:EnumRef" => Some("474c3bf6-08b5-4ddc-a2ad-989cedf11583"),
        "cfg:ChartOfCharacteristicTypesRef" => Some("99892482-ed55-4fb5-a7f7-20888820a758"),
        "cfg:ExchangePlanRef" => Some("0a52f9de-73ea-4507-81e8-66217bead73a"),
        "cfg:ChartOfAccountsRef" => Some("ac606d60-0209-4159-8e4c-794bc091ce38"),
        "cfg:ChartOfCalculationTypesRef" => Some("593cd424-0877-470d-91f9-b90a982059b4"),
        "cfg:BusinessProcessRef" => Some("214fa4d8-6ba4-4748-a5e1-6332b5887780"),
        "cfg:BusinessProcessRoutePointRef" => Some("11e5f865-1501-40c6-b4d4-022095a296a5"),
        "cfg:TaskRef" => Some("6291e9b3-8df5-44e1-b6b2-d9fe008016c0"),
        "cfg:CatalogObject" => Some("e2cb8e3e-31d7-4ebb-8cd2-3187c9586dce"),
        "cfg:DocumentObject" => Some("f72bc2d7-45ee-4e28-84f8-87e13876a85b"),
        "cfg:ChartOfCharacteristicTypesObject" => Some("8f03014d-120b-4706-a0d8-d914e8fb56f3"),
        "cfg:ExchangePlanObject" => Some("b07cb0a1-1ca9-4efd-8824-140e7c7fe683"),
        "cfg:ChartOfAccountsObject" => Some("71b5c8fd-60d6-4b3f-abd6-99e41a45d05c"),
        "cfg:ChartOfCalculationTypesObject" => Some("58624d2c-d2af-4161-bd55-e2c2e2f2c0e6"),
        "cfg:BusinessProcessObject" => Some("1ea9fa7c-007b-4d21-8e10-1c311e80703f"),
        "cfg:TaskObject" => Some("f2e2c026-7780-42d0-8008-4d5ba4a2432e"),
        "cfg:InformationRegisterRecordSet" => Some("07a69271-b204-40d7-842e-a5ce48c0c9bc"),
        "cfg:SequenceRecordSet" => Some("90639d75-0c70-4dce-994e-17840d13a3e3"),
        "cfg:ConstantValueManager" => Some("cc48cafe-e438-41a6-a8fc-b4e5abc0f313"),
        _ => None,
    };
    if let Some(id) = fixed {
        return Some(id.to_owned());
    }
    if let Some(rest) = q.strip_prefix("cfg:")
        && let Some((prefix, name)) = rest.split_once('.')
    {
        let target = match prefix {
            "CatalogRef" => Some((MdKind::Catalog, "Ref")),
            "CatalogObject" => Some((MdKind::Catalog, "Object")),
            "DocumentRef" => Some((MdKind::Document, "Ref")),
            "DocumentObject" => Some((MdKind::Document, "Object")),
            "EnumRef" => Some((MdKind::Enum, "Ref")),
            "ChartOfCharacteristicTypesRef" => Some((MdKind::ChartOfCharacteristicTypes, "Ref")),
            "ChartOfCharacteristicTypesObject" => {
                Some((MdKind::ChartOfCharacteristicTypes, "Object"))
            }
            "Characteristic" => Some((MdKind::ChartOfCharacteristicTypes, "Characteristic")),
            "ChartOfAccountsRef" => Some((MdKind::ChartOfAccounts, "Ref")),
            "ChartOfAccountsObject" => Some((MdKind::ChartOfAccounts, "Object")),
            "ChartOfCalculationTypesRef" => Some((MdKind::ChartOfCalculationTypes, "Ref")),
            "ChartOfCalculationTypesObject" => Some((MdKind::ChartOfCalculationTypes, "Object")),
            "ExchangePlanRef" => Some((MdKind::ExchangePlan, "Ref")),
            "ExchangePlanObject" => Some((MdKind::ExchangePlan, "Object")),
            "BusinessProcessRef" => Some((MdKind::BusinessProcess, "Ref")),
            "BusinessProcessObject" => Some((MdKind::BusinessProcess, "Object")),
            "BusinessProcessRoutePointRef" => Some((MdKind::BusinessProcess, "RoutePointRef")),
            "TaskRef" => Some((MdKind::Task, "Ref")),
            "TaskObject" => Some((MdKind::Task, "Object")),
            "DefinedType" => Some((MdKind::DefinedType, "DefinedType")),
            "InformationRegisterRecordSet" => Some((MdKind::InformationRegister, "RecordSet")),
            "AccumulationRegisterRecordSet" => Some((MdKind::AccumulationRegister, "RecordSet")),
            "AccountingRegisterRecordSet" => Some((MdKind::AccountingRegister, "RecordSet")),
            "CalculationRegisterRecordSet" => Some((MdKind::CalculationRegister, "RecordSet")),
            "SequenceRecordSet" => Some((MdKind::Sequence, "RecordSet")),
            "ConstantValueManager" => Some((MdKind::Constant, "ValueManager")),
            _ => None,
        };
        if let Some((kind, category)) = target {
            let obj = c
                .of_kind(kind)
                .find(|r| r.name == name)
                .or_else(|| c.find(kind, name))?;
            return type_of(obj, category)
                .ok()
                .map(|gt| gt.type_id.to_string().to_lowercase());
        }
    }
    None
}

fn type_set_xml(
    c: &Configuration,
    o: &MdObject,
    clsid: &str,
    qname: &str,
) -> Result<String, Refusal> {
    let unseen = |what: &str| {
        Refusal(format!(
            "the value type of {}.{}: {what}",
            o.kind.as_str(),
            o.name
        ))
    };
    let td = match o.prop("Type") {
        Some(Value::Type(td)) => td,
        None => {
            return Ok(format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
clsid=\"{clsid}\" name=\"{qname}\"></response>"
            ));
        }
        Some(_) => return Err(unseen("no type")),
    };
    let mut ids = std::collections::BTreeSet::new();
    for t in &td.types {
        let id = resolve_type_set_member(c, t).ok_or_else(|| {
            let q = t.name.legacy_qname().unwrap_or_default();
            unseen(&format!("the type {q}"))
        })?;
        ids.insert(id);
    }
    let mut r = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
clsid=\"{clsid}\" name=\"{qname}\">"
    );
    for id in ids {
        r.push_str(&format!("<app:type>{id}</app:type>"));
    }
    if let Some(s) = td.string {
        if s.length != 0 {
            r.push_str(&format!("<app:string length=\"{}\"", s.length));
            if s.fixed {
                r.push_str(" varying=\"false\"");
            }
            r.push_str("/>");
        }
    }
    if let Some(n) = td.number {
        let digits = n.digits.min(64);
        let fraction = if digits == 0 { 0 } else { n.fraction };
        if digits != 0 || n.nonnegative {
            r.push_str("<app:number");
            if digits != 0 {
                r.push_str(&format!(" length=\"{digits}\""));
            }
            if fraction != 0 {
                r.push_str(&format!(" precision=\"{fraction}\""));
            }
            if n.nonnegative {
                r.push_str(" positive=\"true\"");
            }
            r.push_str("/>");
        }
    }
    if let Some(d) = td.date {
        match d {
            md_model::DateFractions::Date => r.push_str("<app:date fractions=\"Date\"/>"),
            md_model::DateFractions::Time => r.push_str("<app:date fractions=\"Time\"/>"),
            md_model::DateFractions::DateTime => {}
        }
    }
    if let Some(b) = td.binary {
        if b.length != 0 {
            r.push_str(&format!("<app:string length=\"{}\"", b.length));
            if b.fixed {
                r.push_str(" varying=\"false\"");
            }
            r.push_str("/>");
        }
    }
    r.push_str("</response>");
    Ok(r)
}

fn recorders<'a>(c: &'a Configuration, o: &MdObject, full: &str) -> Vec<&'a MdObject> {
    c.of_kind(MdKind::Document)
        .filter(|d| {
            matches!(d.prop("RegisterRecords"), Some(Value::RefList(r))
                if r.iter().any(|x| x.id == Some(o.id) || x.name == full))
        })
        .collect()
}

const ANY_IB_REF_FROM: u32 = 80323;

fn any_ib_ref(compat: u32) -> &'static str {
    if compat < ANY_IB_REF_FROM {
        "ent:AnyRef"
    } else {
        "ent:AnyIBRef"
    }
}

fn recorder_type(c: &Configuration, o: &MdObject, full: &str, compat: u32) -> String {
    match recorders(c, o, full).as_slice() {
        [one] => format!("cfg:DocumentRef.{}", esc(&one.name)),
        _ => any_ib_ref(compat).to_owned(),
    }
}

pub(crate) fn types_version(types: &Result<String, Refusal>) -> String {
    bytes_version(answer_bytes(types))
}

pub(crate) fn text_version(types: &str) -> String {
    bytes_version(types.as_bytes())
}

fn bytes_version(bytes: &[u8]) -> String {
    hex(Sha256::digest(bytes).get(..16).unwrap_or_default())
}

pub(crate) fn types_with_access(
    xml: &str,
    c: &Configuration,
    view: &dyn Fn(&MdObject) -> bool,
) -> String {
    const HEAD: &str = "<app:type clsid=\"";
    const MARK: &str = " hasAccess=\"false\"";
    let mut allowed: HashMap<String, bool> = HashMap::new();
    for o in c.objects.iter().filter(|o| is_ref_group_kind(o.kind)) {
        let seen = view(o);
        for t in &o.generated_types {
            if t.category == "Ref" || t.category == "RoutePointRef" {
                allowed.insert(t.type_id.to_string(), seen);
            }
        }
    }
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(at) = rest.find(HEAD) {
        let (before, tag) = rest.split_at(at);
        out.push_str(before);
        let end = tag.find('>').map_or(tag.len(), |e| e + 1);
        let (tag, after) = tag.split_at(end);
        rest = after;
        let id = tag
            .strip_prefix(HEAD)
            .and_then(|t| t.split('"').next())
            .unwrap_or_default();
        match allowed.get(id) {
            Some(seen) => {
                let bare = tag.replacen(MARK, "", 1);
                match bare.strip_suffix("/>").filter(|_| !seen) {
                    Some(open) => {
                        out.push_str(open);
                        out.push_str(MARK);
                        out.push_str("/>");
                    }
                    None => out.push_str(&bare),
                }
            }
            None => out.push_str(tag),
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn types_xml(
    c: &Configuration,
    storage: &StorageMap,
    lang: &str,
    compat: u32,
    own_ext_ids: &std::collections::HashSet<String>,
    view: &dyn Fn(&MdObject) -> bool,
) -> Result<String, Refusal> {
    let access = |o: &MdObject| if view(o) { "" } else { " hasAccess=\"false\"" };
    let ext_attr = |o: &MdObject| {
        if own_ext_ids.contains(&o.id.to_string()) {
            " extension=\"true\""
        } else {
            ""
        }
    };
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
namespace=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">",
    );
    let enums: Vec<&MdObject> = c.of_kind(MdKind::Enum).collect();
    if enums.is_empty() {
        r.push_str("<app:enums en=\"\" ru=\"\"/>");
    } else {
        r.push_str("<app:enums clsid=\"474c3bf6-08b5-4ddc-a2ad-989cedf11583\" name=\"cfg:EnumRef\" en=\"EnumRef\" ru=\"ПеречислениеСсылка\">");
        for o in enums {
            r.push_str(&format!(
                "<app:type clsid=\"{}\" table=\"{}\" code=\"{}\"{}",
                type_of(o, "Ref")?.type_id,
                table_of(o, storage, false)?,
                esc(&o.name),
                ext_attr(o),
            ));
            if o.enum_values().next().is_none() {
                r.push_str("/>");
                continue;
            }
            r.push('>');
            for v in o.enum_values() {
                r.push_str(&format!(
                    "<app:val uuid=\"{}\" code=\"{}\" color=\"auto\"/>",
                    v.id,
                    esc(&v.name)
                ));
            }
            r.push_str("</app:type>");
        }
        r.push_str("</app:enums>");
    }
    let mut empty_refs = String::new();
    for (kind, clsid, en, ru) in REF_GROUPS {
        let objects: Vec<&MdObject> = c.of_kind(kind).collect();
        if objects.is_empty() {
            if matches!(kind, MdKind::Catalog | MdKind::Document) {
                empty_refs.push_str(&format!(
                    "<app:typeSet clsid=\"{clsid}\" name=\"cfg:{en}\"/>"
                ));
            }
            continue;
        }
        if kind == MdKind::BusinessProcess {
            let (clsid, en, ru) = ROUTE_POINTS;
            r.push_str(&format!(
                "<app:refs clsid=\"{clsid}\" name=\"cfg:{en}\" en=\"{en}\" ru=\"{ru}\">"
            ));
            for o in &objects {
                r.push_str(&format!(
                    "<app:type clsid=\"{}\" table=\"{}\" code=\"{}\" bppoint=\"true\"{}/>",
                    type_of(o, "RoutePointRef")?.type_id,
                    route_points_table(o, storage)?,
                    esc(&o.name),
                    access(o),
                ));
            }
            r.push_str("</app:refs>");
        }
        r.push_str(&format!(
            "<app:refs clsid=\"{clsid}\" name=\"cfg:{en}\" en=\"{en}\" ru=\"{ru}\">"
        ));
        for o in objects {
            r.push_str(&format!(
                "<app:type clsid=\"{}\" table=\"{}\" code=\"{}\"{}{}/>",
                type_of(o, "Ref")?.type_id,
                table_of(o, storage, true)?,
                esc(&o.name),
                ext_attr(o),
                access(o),
            ));
        }
        r.push_str("</app:refs>");
    }
    let registers: Vec<&MdObject> = c.of_kind(MdKind::AccumulationRegister).collect();
    if !registers.is_empty() {
        r.push_str(
            "<app:regs en=\"AccumulationRegisterRecordKey\" ru=\"РегистрНакопленияКлючЗаписи\">",
        );
        for o in registers {
            let full = format!("AccumulationRegister.{}", o.name);
            let recorder = recorder_type(c, o, &full, compat);
            r.push_str(&format!(
                "<app:type clsid=\"{}\" code=\"{}\" recorder=\"{recorder}\"/>",
                type_of(o, "RecordKey")?.type_id,
                esc(&o.name),
            ));
        }
        r.push_str("</app:regs>");
    }
    let registers: Vec<&MdObject> = c.of_kind(MdKind::AccountingRegister).collect();
    if !registers.is_empty() {
        r.push_str(
            "<app:regs en=\"AccountingRegisterRecordKey\" ru=\"РегистрБухгалтерииКлючЗаписи\">",
        );
        for o in registers {
            let full = format!("AccountingRegister.{}", o.name);
            let recorder = recorder_type(c, o, &full, compat);
            r.push_str(&format!(
                "<app:type clsid=\"{}\" code=\"{}\" recorder=\"{recorder}\"/>",
                type_of(o, "RecordKey")?.type_id,
                esc(&o.name),
            ));
        }
        r.push_str("</app:regs>");
    }
    let registers: Vec<&MdObject> = c.of_kind(MdKind::InformationRegister).collect();
    if registers.is_empty() {
        r.push_str("<app:infoRegs en=\"\" ru=\"\"/>");
    } else {
        r.push_str("<app:infoRegs clsid=\"07a69271-b204-40d7-842e-a5ce48c0c9bc\" name=\"cfg:InformationRegisterRecordSet\" en=\"InformationRegisterRecordKey\" ru=\"РегистрСведенийКлючЗаписи\">");
        for o in registers {
            let full = format!("InformationRegister.{}", o.name);
            let recorder = match text(o.prop("WriteMode")) {
                None | Some("Independent") => String::new(),
                Some("RecorderSubordinate") => {
                    format!(" recorder=\"{}\"", recorder_type(c, o, &full, compat))
                }
                Some(m) => return Err(Refusal(format!("{full} of the write mode {m}"))),
            };
            let seps = separators_of(c, &full)?;
            let empty = o.dimensions().next().is_none() && seps.is_empty();
            let periodicity = text(o.prop("InformationRegisterPeriodicity"));
            let period = if periodicity.is_some_and(|p| p != "Nonperiodical") {
                " period=\"true\""
            } else {
                ""
            };
            let time = if matches!(periodicity, Some("Second" | "RecorderPosition")) {
                " timePeriodicity=\"true\""
            } else {
                ""
            };
            r.push_str(&format!(
                "<app:type clsid=\"{}\" code=\"{}\"{recorder}{period} present=\"{}\"{time}{}>",
                type_of(o, "RecordKey")?.type_id,
                esc(&o.name),
                esc(&record_presentation(o, lang)?),
                if empty { "/" } else { "" }
            ));
            if empty {
                continue;
            }
            for d in o.dimensions() {
                r.push_str(&format!(
                    "<app:dim name=\"{}\"{}/>",
                    esc(&d.name),
                    dimension_type(c, o, d, compat)?
                ));
            }
            r.push_str(&seps);
            r.push_str("</app:type>");
        }
        r.push_str("</app:infoRegs>");
    }
    for o in c.of_kind(MdKind::DefinedType) {
        r.push_str(&format!(
            "<app:typeSet clsid=\"{}\" name=\"cfg:DefinedType.{}\"/>",
            type_of(o, "DefinedType")?.type_id,
            esc(&o.name)
        ));
    }
    r.push_str(&empty_refs);
    for (clsid, name, kind) in TAIL_SETS {
        if kind.is_none_or(|k| c.of_kind(k).next().is_none()) {
            r.push_str(&format!(
                "<app:typeSet clsid=\"{clsid}\" name=\"cfg:{name}\"/>"
            ));
        }
        if name == "BusinessProcessRef" {
            for o in c.of_kind(MdKind::ChartOfCharacteristicTypes) {
                r.push_str(&format!(
                    "<app:typeSet clsid=\"{}\" name=\"cfg:Characteristic.{}\"/>",
                    type_of(o, "Characteristic")?.type_id,
                    esc(&o.name)
                ));
            }
        }
    }
    let constants: Vec<&MdObject> = c.of_kind(MdKind::Constant).collect();
    if constants.is_empty() {
        r.push_str("<app:constValueKeys en=\"\" ru=\"\"/>");
    } else {
        r.push_str("<app:constValueKeys en=\"ConstantValueKey\" ru=\"КонстантаКлючЗначения\">");
        for o in constants {
            let seps = separators_of(c, &format!("Constant.{}", o.name))?;
            let clsid = value_key_type(o);
            let code = esc(&o.name);
            if seps.is_empty() {
                r.push_str(&format!("<app:type clsid=\"{clsid}\" code=\"{code}\"/>"));
            } else {
                r.push_str(&format!(
                    "<app:type clsid=\"{clsid}\" code=\"{code}\">{seps}</app:type>"
                ));
            }
        }
        r.push_str("</app:constValueKeys>");
    }
    r.push_str("</response>");
    Ok(r)
}

fn value_key_type(o: &MdObject) -> String {
    match o.generated_types.iter().find(|t| t.category == "ValueKey") {
        Some(t) => t.type_id.to_string(),
        None => uuid5(o.id.as_bytes(), "typeId"),
    }
}

fn uuid5(namespace: &[u8; 16], name: &str) -> String {
    let digest = Sha1::new()
        .chain_update(namespace)
        .chain_update(name.as_bytes())
        .finalize();
    let mut b = [0u8; 16];
    for (to, from) in b.iter_mut().zip(digest.iter()) {
        *to = *from;
    }
    b[6] = (b[6] & 0x0f) | 0x50;
    b[8] = (b[8] & 0x3f) | 0x80;
    brace::Guid::from_bytes(b).to_string()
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
    out.extend(form_host::proto::cmi::command_module_ids(c));
    out
}

fn extension_client_module(base: &[u8], ext: &[u8]) -> Vec<u8> {
    let text = |b: &[u8]| {
        String::from_utf8_lossy(b)
            .trim_start_matches('\u{feff}')
            .to_owned()
    };
    with_bom(appobj::intercepts::client_text(&text(base), &text(ext)).as_bytes())
}

type Modules = (String, Vec<ClientModule>, Vec<ServerModule>);

fn modules(
    c: &Configuration,
    config_id: &str,
    ext: &super::extensions::ExtModules,
) -> Result<Modules, Refusal> {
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
        "<m:main id=\"{}\" name=\"МодульУправляемогоПриложения\" cached=\"0\"><m:securityInfo>{SECURITY_INFO}</m:securityInfo>",
        esc(&id)
    ));
    let mut overs = Vec::with_capacity(ext.application.len());
    for (entry_id, ext_name, enc, text, sec) in &ext.application {
        let source = extension_client_module(&main, text);
        let id = format!(
            "urn:module:extnmd:{entry_id}@property='{MAIN_PROPERTY}';version='{}';extension='{enc}'",
            version_of(&source)
        );
        r.push_str(&format!(
            "<m:extension id=\"{}\" name=\"{} МодульУправляемогоПриложения\" cached=\"0\"><m:securityInfo>{sec}</m:securityInfo></m:extension>",
            esc(&id),
            esc(ext_name),
        ));
        overs.push(ClientModule { id, source });
    }
    r.push_str("</m:main>");
    clients.push(ClientModule { id, source: main });
    clients.extend(overs);
    let commons: Vec<&MdObject> = c.of_kind(MdKind::CommonModule).collect();
    let id_of = |o: &MdObject, source: &[u8]| -> (String, Option<&str>, &str) {
        let oid = o.id.to_string();
        if let Some((ext_name, enc, sec)) = ext.own_common.get(&oid) {
            (
                format!(
                    "urn:module:extnmd:{oid}@property='{COMMON_PROPERTY}';version='{}';extension='{enc}'",
                    version_of(source)
                ),
                Some(ext_name.as_str()),
                sec.as_str(),
            )
        } else {
            (
                format!(
                    "urn:module:md:{oid}@property='{COMMON_PROPERTY}';version='{}'",
                    version_of(source)
                ),
                None,
                SECURITY_INFO,
            )
        }
    };
    let borrowed_xml = |base_name: &str, base: Option<&[u8]>, clients: &mut Vec<ClientModule>| {
        let folded = base_name.to_lowercase();
        let mut exts = String::new();
        for (target, entry_id, ext_name, enc, raw_src, sec) in &ext.borrowed_common {
            if target != &folded {
                continue;
            }
            let src = match base {
                Some(base) => extension_client_module(base, raw_src),
                None => raw_src.clone(),
            };
            let eid = format!(
                "urn:module:extnmd:{entry_id}@property='{COMMON_PROPERTY}';version='{}';extension='{enc}'",
                version_of(&src)
            );
            exts.push_str(&format!(
                "<m:extension id=\"{}\" name=\"{} ОбщийМодуль.{}.Модуль\" cached=\"0\"><m:securityInfo>{sec}</m:securityInfo></m:extension>",
                esc(&eid),
                esc(ext_name),
                esc(base_name),
            ));
            if base.is_some() {
                clients.push(ClientModule {
                    id: eid,
                    source: src,
                });
            }
        }
        exts
    };
    let client = |o: &MdObject| flag(o, "ClientManagedApplication");
    for global in [true, false] {
        for o in commons
            .iter()
            .filter(|o| client(o) && flag(o, "Global") == global)
        {
            let source = with_bom(o.module(ModuleKind::Module).map_or(&[][..], |m| &m.source));
            let (id, own_ext, sec) = id_of(o, &source);
            let element = if global { "global" } else { "client" };
            let code = if global {
                String::new()
            } else {
                format!(" code=\"{}\"", esc(&o.name))
            };
            let mod_name = match own_ext {
                Some(ext_name) => format!("{ext_name} ОбщийМодуль.{}.Модуль", o.name),
                None => format!("ОбщийМодуль.{}.Модуль", o.name),
            };
            let ext_children = if own_ext.is_none() {
                borrowed_xml(&o.name, Some(&source), &mut clients)
            } else {
                String::new()
            };
            r.push_str(&format!(
                "<m:{element} id=\"{}\"{code} name=\"{}\" cached=\"{}\"><m:securityInfo>{sec}</m:securityInfo>{ext_children}</m:{element}>",
                esc(&id),
                esc(&mod_name),
                cached(o)?
            ));
            clients.push(ClientModule { id, source });
        }
    }
    for o in commons
        .iter()
        .filter(|o| !client(o) && flag(o, "Server") && flag(o, "ServerCall") && !flag(o, "Global"))
    {
        let source = o.module(ModuleKind::Module).map_or(&[][..], |m| &m.source);
        let (id, own_ext, sec) = id_of(o, source);
        let ext_children = if own_ext.is_none() {
            borrowed_xml(&o.name, None, &mut clients)
        } else {
            String::new()
        };
        r.push_str(&format!(
            "<m:server id=\"{}\" code=\"{}\" cached=\"{}\"><m:securityInfo>{sec}</m:securityInfo>{ext_children}</m:server>",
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

fn cmi_xml(
    config_id: &str,
    sections: &[Section],
    main_section: &sections::MainSection,
    main_picture: bool,
    interface: Interface,
    shortcuts: &str,
) -> String {
    let main = esc(texts::text(if interface.is_v82() {
        texts::DESKTOP
    } else {
        texts::ROOT_SECTION
    }));
    let desktop = esc(texts::text(texts::DESKTOP));
    let mut items = String::new();
    let mut urls = format!(
        "<data><np fragment=\"{config_id}\" subTheme=\"0:{config_id}\"/><url>e1cib/navigationpoint/startpage</url>\
<presentation>{desktop}</presentation><shortPresentation>{desktop}</shortPresentation></data>"
    );
    for s in sections {
        let shown = esc(&s.shown);
        let tooltip = esc(s.tooltip());
        let pic = s
            .picture
            .as_ref()
            .map(|p| {
                let opaque = if s.picture_transparent {
                    ""
                } else {
                    " t=\"false\""
                };
                format!("<pic{opaque} ref=\"v8ui:{}\"/>", esc(p))
            })
            .unwrap_or_default();
        items.push_str(&format!(
            "<section id=\"{}\" name=\"Подсистема.{}\" include=\"true\"{}><text>{shown}</text><tooltip>{tooltip}</tooltip>{pic}</section>",
            s.id,
            esc(&s.name),
            sections::one_command_attr(s.one_command)
        ));
        urls.push_str(&format!(
            "<data><np fragment=\"{id}\" subTheme=\"0:{id}\"/><url>e1cib/navigationpoint/{}</url>\
<presentation>{shown}</presentation><shortPresentation>{shown}</shortPresentation></data>",
            esc(&s.name),
            id = s.id
        ));
    }
    let main_pic = if main_picture {
        format!("<pic url=\"e1cib/metadata/MainSectionPicture?confver={CONFVER_SLOT}\"/>")
    } else {
        "<pic url=\"v8res://backend/_mainSection.zip\"/>".to_owned()
    };
    let panels = main_section.panels_xml();
    let panels = if panels.is_empty() {
        "<panels xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\"/>"
            .to_owned()
    } else {
        format!(
            "<panels xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">{panels}</panels>"
        )
    };
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<defaultNPHandleInfo xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" theme=\"true\" subTheme=\"false\" \
standard=\"true\" defGroupCat=\"navigator\"><listFilter>false</listFilter><usageMode>Single</usageMode>\
<modifiesData>false</modifiesData><createGroupCommand>false</createGroupCommand></defaultNPHandleInfo>\
<toplevelSubsystems xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\">\
<section id=\"{config_id}\" name=\"Конфигурация\" include=\"true\"><text>{main}</text><tooltip>{main}</tooltip>\
{main_pic}{items}</section></toplevelSubsystems>\
<urls xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{urls}</urls>{panels}\
{shortcuts}</response>"
    )
}
