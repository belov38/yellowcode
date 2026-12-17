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

const REF_GROUPS: [(MdKind, &str, &str, &str); 7] = [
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
const UNSERVED: [MdKind; 2] = [MdKind::ChartOfCalculationTypes, MdKind::CalculationRegister];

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
    pub main_picture: Option<(Vec<u8>, String)>,
    pub main_picture_zip: bool,
    pub main_unserved: Option<String>,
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
    pub defs_xml: String,
    pub clients: Vec<ClientModule>,
    pub servers: Vec<ServerModule>,
    pub ref_types: HashMap<String, String>,
    pub type_misc: HashMap<String, TypeMiscMeta>,
    pub window: Result<Window, Refusal>,
    pub lang: String,
    pub desktop: String,
    pub desktop_plain: String,
    pub splash: Result<Option<Splash>, Refusal>,
    pub panels: Result<Option<String>, Refusal>,
    pub hiding_options: Result<Vec<(String, Vec<String>)>, Refusal>,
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
    Version85EnableTaxi,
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
        let types_xml = unserved(c).and_then(|()| types_xml(c, storage, &lang, compat));
        let any_ref_xml = unserved(c).and_then(|()| any_ref_xml(c));
        let ref_set_types = ref_set_types(c);
        let characteristic_types = characteristic_types(c);
        let types_hash = hex(Sha256::digest(answer_bytes(&types_xml))
            .get(..16)
            .unwrap_or_default());
        let (defs_xml, clients, servers) = modules(c, &config_id)?;
        let module_ids = server_module_ids(c, &config_id);
        let window =
            unserved(c).and_then(|()| window(c, &config_id, &lang, interface, compat, access));
        let splash = splash(c, &lang);
        let hiding_options = sections::hiding_options(c);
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
            Ok(w) => (Ok(w.cmi_xml.clone()), w.pictures_xml.clone()),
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
        let mut confver_bytes = [0u8; 16];
        for (to, from) in confver_bytes.iter_mut().zip(h.finalize()) {
            *to = from;
        }
        Ok(Model {
            desktop: form_host::proto::session::desktop_xml(c, "app:"),
            desktop_plain: form_host::proto::session::desktop_xml(c, ""),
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
            defs_xml,
            clients,
            servers,
            ref_types,
            type_misc,
            window,
            lang: lang.clone(),
            splash,
            panels,
            hiding_options,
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
    let (main_picture, main_picture_zip, main_unserved) = match main_section_picture(c) {
        Ok(Some((p, zip))) => (Some(p), zip, None),
        Ok(None) => (None, false, None),
        Err(r) => (None, false, Some(r.0)),
    };
    if !matches!(
        interface,
        Interface::Taxi | Interface::Version85EnableTaxi | Interface::TaxiEnableVersion82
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
    let pictures = pictures::pictures(c);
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
        .and_then(|p| pictures::info_xml(p, compat));
    let picture_variants = std::sync::Arc::new(
        pictures
            .as_ref()
            .map(|ps| {
                ps.iter()
                    .filter(|p| !p.transparent)
                    .map(|p| (p.name.clone(), pictures::variants_xml(p)))
                    .collect()
            })
            .unwrap_or_default(),
    );
    let shortcuts = sections::shortcuts_xml(c, lang)?;
    let cmi_xml = cmi_xml(
        config_id,
        &sections,
        &main,
        main_picture.is_some() || main_unserved.is_some(),
        interface,
        &shortcuts,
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
        main_picture,
        main_picture_zip,
        main_unserved,
    })
}

fn main_section_picture(c: &Configuration) -> Result<Option<(Vec<u8>, bool)>, Refusal> {
    if let Some(p) = c.config_picture("MainSectionPicture")
        && p.ext == "zip"
        && !p.load_transparent
        && p.transparent_pixel.is_none()
    {
        return Ok(Some((p.data.clone(), true)));
    }
    Ok(config_png(c, "MainSectionPicture")?.map(|png| (png, false)))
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
    let mut types = Vec::new();
    for one in &t.types {
        let name = one.name.legacy_qname().ok_or_else(refused)?;
        if !one.set {
            types.push(name);
        } else if name == "cfg:AnyIBRef" && t.types.len() == 1 {
            let what = format!(
                "the dimension {} of InformationRegister.{}",
                d.name, register.name
            );
            return Ok(format!(" type=\"{}\"", any_ib_ref(compat, &what)?));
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
    let mut ids = Vec::new();
    for o in &c.objects {
        match o.kind {
            MdKind::Enum
            | MdKind::Catalog
            | MdKind::ExchangePlan
            | MdKind::Document
            | MdKind::ChartOfCharacteristicTypes => {
                ids.push(type_of(o, "Ref")?.type_id.to_string().to_lowercase())
            }
            k if REF_GROUPS.iter().any(|g| g.0 == k) => {
                return Err(Refusal(format!(
                    "cfg:AnyRef with {}.{} (a reference of this kind was not seen in it)",
                    o.kind.as_str(),
                    o.name
                )));
            }
            _ => {}
        }
    }
    ids.sort();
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
    const SETS: [(MdKind, &str, &str); 8] = [
        (
            MdKind::Enum,
            "474c3bf6-08b5-4ddc-a2ad-989cedf11583",
            "EnumRef",
        ),
        (
            MdKind::Catalog,
            "e61ef7b8-f3e1-4f4b-8ac7-676e90524997",
            "CatalogRef",
        ),
        (
            MdKind::ExchangePlan,
            "0a52f9de-73ea-4507-81e8-66217bead73a",
            "ExchangePlanRef",
        ),
        (
            MdKind::Document,
            "38bfd075-3e63-4aaa-a93e-94521380d579",
            "DocumentRef",
        ),
        (
            MdKind::ChartOfCharacteristicTypes,
            "99892482-ed55-4fb5-a7f7-20888820a758",
            "ChartOfCharacteristicTypesRef",
        ),
        (
            MdKind::ChartOfAccounts,
            "ac606d60-0209-4159-8e4c-794bc091ce38",
            "ChartOfAccountsRef",
        ),
        (
            MdKind::BusinessProcess,
            "214fa4d8-6ba4-4748-a5e1-6332b5887780",
            "BusinessProcessRef",
        ),
        (
            MdKind::Task,
            "6291e9b3-8df5-44e1-b6b2-d9fe008016c0",
            "TaskRef",
        ),
    ];
    let mut out = Vec::with_capacity(SETS.len());
    for (kind, clsid, name) in SETS {
        let mut ids: Vec<String> = c
            .of_kind(kind)
            .filter_map(|o| type_of(o, "Ref").ok())
            .map(|t| t.type_id.to_string().to_lowercase())
            .collect();
        ids.sort();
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
            Some((
                t.type_id.to_string().to_lowercase(),
                characteristic_xml(c, o, &t.type_id.to_string()),
            ))
        })
        .collect()
}

fn characteristic_xml(c: &Configuration, o: &MdObject, clsid: &str) -> Result<String, Refusal> {
    let unseen = |what: &str| {
        Refusal(format!(
            "the value type of ChartOfCharacteristicTypes.{}: {what}",
            o.name
        ))
    };
    let Some(Value::Type(td)) = o.prop("Type") else {
        return Err(unseen("no type"));
    };
    let mut ids = Vec::new();
    for t in &td.types {
        let q = t.name.legacy_qname().unwrap_or_default();
        let id = match q.as_str() {
            "xs:string" => "9b6abf8b-0173-48e5-b0a0-83b21fcf63c5".to_string(),
            "xs:decimal" => "b0be78f2-0ee6-4d31-a3bb-77dd32ba5bec".to_string(),
            "xs:boolean" => "5d4125ad-f6e7-4313-be32-f71d0ab60915".to_string(),
            "xs:dateTime" => "aae38c48-a877-411c-a6d3-fbaa1f83c4bd".to_string(),
            q if q.starts_with("cfg:CatalogRef.") && !t.set => {
                let name = &q["cfg:CatalogRef.".len()..];
                let r = c
                    .of_kind(MdKind::Catalog)
                    .find(|r| r.name == name)
                    .ok_or_else(|| unseen(&format!("the type {q}")))?;
                type_of(r, "Ref")?.type_id.to_string().to_lowercase()
            }
            q if q.starts_with("cfg:ChartOfCharacteristicTypesRef.") && !t.set => {
                let name = &q["cfg:ChartOfCharacteristicTypesRef.".len()..];
                let r = c
                    .of_kind(MdKind::ChartOfCharacteristicTypes)
                    .find(|r| r.name == name)
                    .ok_or_else(|| unseen(&format!("the type {q}")))?;
                type_of(r, "Ref")?.type_id.to_string().to_lowercase()
            }
            other => return Err(unseen(&format!("the type {other}"))),
        };
        ids.push(id);
    }
    ids.sort();
    let mut r = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
clsid=\"{}\" name=\"cfg:Characteristic.{}\">",
        clsid.to_lowercase(),
        esc(&o.name)
    );
    for id in ids {
        r.push_str(&format!("<app:type>{id}</app:type>"));
    }
    let has = |q: &str| {
        td.types
            .iter()
            .any(|t| t.name.legacy_qname().as_deref() == Some(q))
    };
    if has("xs:string") {
        match td.string {
            Some(s) if !s.fixed && s.length > 0 => {
                r.push_str(&format!("<app:string length=\"{}\"/>", s.length))
            }
            _ => return Err(unseen("the qualifiers of the string")),
        }
    }
    if has("xs:decimal") {
        match td.number {
            Some(n) if n.fraction == 0 && !n.nonnegative => {
                r.push_str(&format!("<app:number length=\"{}\"/>", n.digits))
            }
            Some(n) if !n.nonnegative => r.push_str(&format!(
                "<app:number length=\"{}\" precision=\"{}\"/>",
                n.digits, n.fraction
            )),
            _ => return Err(unseen("the qualifiers of the number")),
        }
    }
    if has("xs:dateTime") {
        match td.date {
            Some(md_model::DateFractions::Date) => r.push_str("<app:date fractions=\"Date\"/>"),
            _ => return Err(unseen("the fractions of the date")),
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

const ANY_REF_UNTIL: u32 = 80312;
const ANY_IB_REF_FROM: u32 = 80327;

fn any_ib_ref(compat: u32, what: &str) -> Result<&'static str, Refusal> {
    if compat <= ANY_REF_UNTIL {
        Ok("ent:AnyRef")
    } else if compat >= ANY_IB_REF_FROM {
        Ok("ent:AnyIBRef")
    } else {
        Err(Refusal(format!(
            "{what}: a reference of any object in the compatibility mode {compat}"
        )))
    }
}

fn types_xml(
    c: &Configuration,
    storage: &StorageMap,
    lang: &str,
    compat: u32,
) -> Result<String, Refusal> {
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
            if o.enum_values().next().is_none() {
                return Err(Refusal(format!("Enum.{} without values", o.name)));
            }
            r.push_str(&format!(
                "<app:type clsid=\"{}\" table=\"{}\" code=\"{}\">",
                type_of(o, "Ref")?.type_id,
                table_of(o, storage, false)?,
                esc(&o.name)
            ));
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
                    "<app:type clsid=\"{}\" table=\"{}\" code=\"{}\" bppoint=\"true\"/>",
                    type_of(o, "RoutePointRef")?.type_id,
                    route_points_table(o, storage)?,
                    esc(&o.name)
                ));
            }
            r.push_str("</app:refs>");
        }
        r.push_str(&format!(
            "<app:refs clsid=\"{clsid}\" name=\"cfg:{en}\" en=\"{en}\" ru=\"{ru}\">"
        ));
        for o in objects {
            r.push_str(&format!(
                "<app:type clsid=\"{}\" table=\"{}\" code=\"{}\"/>",
                type_of(o, "Ref")?.type_id,
                table_of(o, storage, true)?,
                esc(&o.name)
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
            let recorder = match recorders(c, o, &full).as_slice() {
                [] => return Err(Refusal(format!("{full} with 0 recorders"))),
                [one] => format!("cfg:DocumentRef.{}", esc(&one.name)),
                _ => any_ib_ref(compat, &full)?.to_owned(),
            };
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
            let found = recorders(c, o, &full).len();
            if found < 2 {
                return Err(Refusal(format!("{full} with {found} recorders")));
            }
            if compat > ANY_REF_UNTIL {
                return Err(Refusal(format!(
                    "{full} of several recorders in the compatibility mode {compat}"
                )));
            }
            let recorder = any_ib_ref(compat, &full)?;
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
                    let recorders: Vec<&MdObject> = c
                        .of_kind(MdKind::Document)
                        .filter(|d| {
                            matches!(d.prop("RegisterRecords"), Some(Value::RefList(r))
                                if r.iter().any(|x| x.id == Some(o.id) || x.name == full))
                        })
                        .collect();
                    match recorders.as_slice() {
                        [] => return Err(Refusal(format!("{full} with 0 recorders"))),
                        [one] => format!(" recorder=\"cfg:DocumentRef.{}\"", esc(&one.name)),
                        _ => format!(" recorder=\"{}\"", any_ib_ref(compat, &full)?),
                    }
                }
                Some(m) => return Err(Refusal(format!("{full} of the write mode {m}"))),
            };
            let seps = separators_of(c, &full)?;
            if o.dimensions().next().is_none() && seps.is_empty() {
                return Err(Refusal(format!("{full} without dimensions")));
            }
            let periodicity = text(o.prop("InformationRegisterPeriodicity"));
            let period = if periodicity.is_some_and(|p| p != "Nonperiodical") {
                " period=\"true\""
            } else {
                ""
            };
            let time = if periodicity == Some("Second") {
                " timePeriodicity=\"true\""
            } else {
                ""
            };
            r.push_str(&format!(
                "<app:type clsid=\"{}\" code=\"{}\"{recorder}{period} present=\"{}\"{time}>",
                type_of(o, "RecordKey")?.type_id,
                esc(&o.name),
                esc(&record_presentation(o, lang)?)
            ));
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
        .filter(|o| !client(o) && flag(o, "Server") && flag(o, "ServerCall") && !flag(o, "Global"))
    {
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

fn cmi_xml(
    config_id: &str,
    sections: &[Section],
    main_section: &sections::MainSection,
    main_picture: bool,
    interface: Interface,
    shortcuts: &str,
) -> String {
    let main = esc(texts::text(if interface == Interface::Version82 {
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
            "<section id=\"{}\" name=\"Подсистема.{}\" include=\"true\"><text>{shown}</text><tooltip>{tooltip}</tooltip>{pic}</section>",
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
