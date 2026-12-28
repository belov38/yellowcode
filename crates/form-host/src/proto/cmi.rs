use appobj::model::ObjKind;
use md_model::{Child, ChildTag, Configuration, MdKind, MdObject, ModuleKind, Value};
use platform_catalog::messages::Lang;

use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, form_module_part, module_id};
use super::xml::{PROLOG, escape};

const PROP_COMMAND_MODULE: &str = "078a6af8-d22c-4248-9c33-7e90075a3d2c";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const NS_CMI: &str = "http://v8.1c.ru/8.2/managed-application/cmi";
const HANDLER: &str = "ОбработкаКоманды";

enum Found<'a> {
    Object {
        object: &'a MdObject,
        kind: ObjKind,
        command: &'a Child,
    },
    Common(&'a MdObject),
}

impl<'a> Found<'a> {
    fn raw_id(&self) -> String {
        match self {
            Found::Object { command, .. } => command.id.to_string(),
            Found::Common(o) => o.id.to_string(),
        }
    }
    fn id(&self) -> String {
        format!("0:{}", self.raw_id())
    }
    fn name(&self, lang: Lang) -> String {
        match self {
            Found::Object {
                object,
                kind,
                command,
            } => {
                let word = match lang {
                    Lang::Ru => "Команда",
                    Lang::En => "Command",
                };
                format!(
                    "{}.{}.{word}.{}",
                    kind.name(lang),
                    object.name,
                    command.name
                )
            }
            Found::Common(o) => {
                let word = match lang {
                    Lang::Ru => "ОбщаяКоманда",
                    Lang::En => "CommonCommand",
                };
                format!("{word}.{}", o.name)
            }
        }
    }
    fn md_name(&self) -> &'a str {
        match self {
            Found::Object { object, .. } => &object.name,
            Found::Common(o) => &o.name,
        }
    }
    fn short_name(&self) -> &'a str {
        match self {
            Found::Object { command, .. } => &command.name,
            Found::Common(o) => &o.name,
        }
    }
    fn synonym(&self) -> String {
        let (syn, fallback) = match self {
            Found::Object { command, .. } => (&command.synonym, &command.name),
            Found::Common(o) => (&o.synonym, &o.name),
        };
        syn.0
            .iter()
            .find(|(l, _)| l == "ru")
            .or_else(|| syn.0.first())
            .map(|(_, t)| t.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| fallback.clone())
    }
    fn prop(&self, name: &str) -> Option<&'a Value> {
        match self {
            Found::Object { command, .. } => command.prop(name),
            Found::Common(o) => o.prop(name),
        }
    }
    fn text_prop(&self, name: &str) -> Option<String> {
        match self.prop(name)? {
            Value::Text(t) => Some(t.clone()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }
    fn parameter_types(&self, cfg: &Configuration) -> Vec<String> {
        described_types(self.prop("CommandParameterType"))
            .map_or_else(Vec::new, |t| client_types(cfg, &t))
    }
    fn module(&self) -> Option<&'a md_model::Module> {
        match self {
            Found::Object { command, .. } => command
                .module
                .as_ref()
                .filter(|m| m.kind == ModuleKind::CommandModule || m.kind == ModuleKind::Module),
            Found::Common(o) => o
                .modules
                .iter()
                .find(|m| m.kind == ModuleKind::CommandModule || m.kind == ModuleKind::Module),
        }
    }
    fn module_text(&self) -> Option<String> {
        self.module().map(|m| m.text().into_owned())
    }
}

fn commands(cfg: &Configuration) -> impl Iterator<Item = Found<'_>> {
    let object_cmds = cfg.objects.iter().flat_map(|o| {
        let kind = ObjKind::of_md(o.kind);
        o.children
            .iter()
            .filter(|c| c.tag == ChildTag::Command)
            .filter_map(move |c| {
                kind.map(|kind| Found::Object {
                    object: o,
                    kind,
                    command: c,
                })
            })
    });
    let common_cmds = cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonCommand)
        .map(Found::Common);
    object_cmds.chain(common_cmds)
}

fn by_link<'a>(cfg: &'a Configuration, link: &str) -> Option<Found<'a>> {
    let name = link.strip_prefix("e1cib/command/")?;
    let parts: Vec<&str> = name.split('.').collect();
    let low = |s: &str| s.to_lowercase();
    match parts.as_slice() {
        [class, command]
            if class.eq_ignore_ascii_case("ОбщаяКоманда")
                || class.eq_ignore_ascii_case("CommonCommand") =>
        {
            let want = low(command);
            cfg.objects
                .iter()
                .find(|o| o.kind == MdKind::CommonCommand && low(&o.name) == want)
                .map(Found::Common)
        }
        [class, object, word, command] => {
            if !word.eq_ignore_ascii_case("Команда") && !word.eq_ignore_ascii_case("Command")
            {
                return None;
            }
            let kind = ObjKind::from_word(class).or_else(|| ObjKind::from_en(class))?;
            commands(cfg).find(|f| match f {
                Found::Object {
                    object: o,
                    kind: k,
                    command: c,
                } => *k == kind && low(&o.name) == low(object) && low(&c.name) == low(command),
                Found::Common(_) => false,
            })
        }
        _ => None,
    }
}

fn by_id<'a>(cfg: &'a Configuration, id: &str) -> Option<Found<'a>> {
    let id = id.to_lowercase();
    commands(cfg).find(|f| f.id() == id)
}

pub fn command_module_ids(cfg: &Configuration) -> Vec<(String, String)> {
    commands(cfg)
        .filter(|f| matches!(f, Found::Object { .. }))
        .filter_map(|f| {
            let module = f.module()?;
            Some((
                format!("{}.МодульКоманды", f.name(Lang::Ru)),
                module_id(&f.raw_id(), PROP_COMMAND_MODULE, Some("1"), &module.source),
            ))
        })
        .collect()
}

pub fn command_module_text(cfg: &Configuration, full: &str) -> Option<String> {
    let name = full.strip_suffix(".МодульКоманды")?;
    commands(cfg)
        .find(|f| f.name(Lang::Ru).to_lowercase() == name.to_lowercase())
        .and_then(|f| f.module_text())
}

pub fn command_module(cfg: &Configuration, id: &str) -> Option<(String, String)> {
    let f = by_id(cfg, id)?;
    let text = f.module_text()?;
    Some((format!("{}.МодульКоманды", f.name(Lang::Ru)), text))
}

pub fn url_body(cfg: &Configuration, link: &str) -> Option<String> {
    let f = by_link(cfg, link)?;
    f.module_text()?;
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\" id=\"{}\" nameInt=\"",
        f.id()
    ));
    escape(&f.name(Lang::En), &mut out);
    out.push_str("\" nameRus=\"");
    escape(&f.name(Lang::Ru), &mut out);
    out.push_str("\" md=\"");
    escape(f.md_name(), &mut out);
    out.push_str("\" url=\"");
    escape(&format!("e1cib/command/{}", f.name(Lang::Ru)), &mut out);
    out.push_str(&format!("\"><text xmlns=\"{NS_CMI}\">"));
    escape(&f.synonym(), &mut out);
    out.push_str("</text>");
    param(&f.parameter_types(cfg), &mut out);
    out.push_str("</response>");
    Some(out)
}

pub(super) fn client_types(cfg: &Configuration, t: &md_model::TypeDescription) -> Vec<String> {
    let mut out = Vec::new();
    for r in cfg.expand_type(t).types {
        let Some(name) = r.name.legacy_qname() else {
            continue;
        };
        match type_set(&name) {
            TypeSet::None => out.push(name),
            TypeSet::References(kind) => {
                let mut refs: Vec<(String, String)> = cfg
                    .objects
                    .iter()
                    .filter_map(|o| {
                        let word = ref_word(o.kind)?;
                        let id = o.type_id("Ref")?;
                        kind.is_none_or(|k| k == word)
                            .then(|| (id.to_string(), format!("cfg:{word}.{}", o.name)))
                    })
                    .collect();
                refs.sort();
                out.extend(refs.into_iter().map(|(_, t)| t));
            }
            TypeSet::Unknown => {
                eprintln!("yellowcode: the parameter of a command: {name} stands for no types");
            }
        }
    }
    out
}

fn ref_word(kind: MdKind) -> Option<&'static str> {
    Some(match kind {
        MdKind::Catalog => "CatalogRef",
        MdKind::Document => "DocumentRef",
        MdKind::Enum => "EnumRef",
        MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
        MdKind::ChartOfAccounts => "ChartOfAccountsRef",
        MdKind::ChartOfCalculationTypes => "ChartOfCalculationTypesRef",
        MdKind::ExchangePlan => "ExchangePlanRef",
        MdKind::BusinessProcess => "BusinessProcessRef",
        MdKind::Task => "TaskRef",
        _ => return None,
    })
}

enum TypeSet<'a> {
    None,
    References(Option<&'a str>),
    Unknown,
}

fn type_set(name: &str) -> TypeSet<'_> {
    match name.strip_prefix("cfg:") {
        Some("AnyRef" | "AnyIBRef") => TypeSet::References(None),
        Some(kind) if !kind.contains('.') && kind.ends_with("Ref") => {
            TypeSet::References(Some(kind))
        }
        Some(t) if !t.contains('.') => TypeSet::Unknown,
        Some(t) if t.starts_with("DefinedType.") || t.starts_with("Characteristic.") => {
            TypeSet::Unknown
        }
        _ => TypeSet::None,
    }
}

pub(super) fn parameter_is_told(cfg: &Configuration, o: &MdObject) -> bool {
    described_types(o.prop("CommandParameterType")).is_none_or(|t| types_are_told(cfg, &t))
}

pub(super) fn types_are_told(cfg: &Configuration, t: &md_model::TypeDescription) -> bool {
    !cfg.expand_type(t).types.iter().any(|r| {
        r.name
            .legacy_qname()
            .is_some_and(|name| matches!(type_set(&name), TypeSet::Unknown))
    })
}

fn described_types(v: Option<&Value>) -> Option<md_model::TypeDescription> {
    match v? {
        Value::Type(t) => Some(t.clone()),
        Value::Xml(x) => Some(md_model::TypeDescription {
            types: x
                .children
                .iter()
                .filter_map(|c| {
                    let set = match c.name.rsplit(':').next()? {
                        "TypeSet" => true,
                        "Type" => false,
                        _ => return None,
                    };
                    let text = c.text.as_deref()?.trim();
                    let local = text.split_once(':').map_or(text, |(_, l)| l);
                    let name = md_model::XmlTypeName::from_qname(text)
                        .or_else(|| md_model::XmlTypeName::from_qname(&format!("cfg:{local}")))?;
                    Some(md_model::TypeRef {
                        name,
                        set,
                        type_id: None,
                    })
                })
                .collect(),
            ..Default::default()
        }),
        _ => None,
    }
}

fn param(types: &[String], out: &mut String) {
    if types.is_empty() {
        return;
    }
    out.push_str(&format!("<param xmlns=\"{NS_CMI}\">"));
    for t in types {
        out.push_str("<v8:Type>");
        escape(t, out);
        out.push_str("</v8:Type>");
        if t == "xs:string" {
            out.push_str(
                "<v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers>",
            );
        }
    }
    out.push_str("</param>");
}

pub fn command_body(cfg: &Configuration, id: &str) -> Result<String, String> {
    if let Some(f) = by_id(cfg, id) {
        let link = format!("e1cib/command/{}", f.name(Lang::Ru));
        return url_body(cfg, &link)
            .ok_or_else(|| format!("the command {id} has no command module"));
    }
    let (kind, object) = navigation(cfg, id)?;
    let text = presentation(object, "ListPresentation").unwrap_or_else(|_| object_synonym(object));
    let tooltip = presentation(object, "Explanation").unwrap_or_else(|_| text.clone());
    let types = match kind {
        Navigation::Owned => owners(object)?,
        Navigation::Register => master_dimensions(cfg, object)?,
        Navigation::ByRecorder => recorder_types(cfg, object)?,
        Navigation::Criterion => criterion_types(object)?,
    };
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\" id=\""
    ));
    escape(id, &mut out);
    out.push_str("\" nameInt=\"\" nameRus=\"\" md=\"");
    escape(&object.name, &mut out);
    out.push_str(&format!("\" url=\"\"><text xmlns=\"{NS_CMI}\">"));
    escape(&text, &mut out);
    out.push_str(&format!("</text><tooltip xmlns=\"{NS_CMI}\">"));
    escape(&tooltip, &mut out);
    out.push_str("</tooltip>");
    param(&types, &mut out);
    out.push_str("</response>");
    Ok(out)
}

pub fn handler_nav_body(cfg: &Configuration, id: &str) -> Result<String, String> {
    let (kind, object) = navigation(cfg, id)?;
    let param = match kind {
        Navigation::Owned => "Владелец".to_string(),
        Navigation::ByRecorder => "Регистратор".to_string(),
        Navigation::Criterion => "Значение".to_string(),
        Navigation::Register => {
            let masters: Vec<&Child> = object
                .dimensions()
                .filter(|d| matches!(d.prop("Master"), Some(Value::Bool(true))))
                .collect();
            match masters.as_slice() {
                [d] => d.name.clone(),
                _ => {
                    return Err(format!(
                        "cmi/handler of the navigation command {id}: {} master dimensions (not observed)",
                        masters.len()
                    ));
                }
            }
        }
    };
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:cmi=\"{NS_CMI}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" theme=\"false\" subTheme=\"true\" standard=\"true\" \
defGroupCat=\"form\"><cmi:formId>urn:form:md:4:{}</cmi:formId><cmi:listFilter>true</cmi:listFilter>\
<cmi:param>",
        object.id
    ));
    escape(&param, &mut out);
    out.push_str(
        "</cmi:param><cmi:usageMode>Single</cmi:usageMode><cmi:modifiesData>false</cmi:modifiesData>\
<cmi:createGroupCommand>false</cmi:createGroupCommand></response>",
    );
    Ok(out)
}

#[derive(Clone, Copy, Debug)]
pub struct ExtCommandInfo<'a> {
    pub ext_name: &'a str,
    pub encoded_ext_name: &'a str,
    pub security_info: &'a str,
}

pub fn handler_short_body(cfg: &Configuration, id: &str) -> Result<Option<String>, String> {
    handler_short_body_with_ext(cfg, id, None)
}

pub fn handler_short_body_with_ext(
    cfg: &Configuration,
    id: &str,
    ext: Option<ExtCommandInfo<'_>>,
) -> Result<Option<String>, String> {
    let Some(full) = handler_body_with_ext(cfg, id, ext)? else {
        return Ok(None);
    };
    let cut = "</cmi:createGroupCommand>";
    let Some(at) = full.find(cut) else {
        return Err(format!(
            "cmi/handler of the command {id}: no createGroupCommand"
        ));
    };
    Ok(Some(format!("{}</response>", &full[..at + cut.len()])))
}

fn based_on_object<'a>(cfg: &'a Configuration, id: &str) -> Option<&'a MdObject> {
    let uuid = id.strip_prefix("2:")?.to_lowercase();
    cfg.objects
        .iter()
        .filter(|o| matches!(o.kind, MdKind::Document | MdKind::Catalog))
        .find(|o| o.id.to_string() == uuid)
}

pub fn based_on_handler_body(cfg: &Configuration, id: &str) -> Option<String> {
    let o = based_on_object(cfg, id)?;
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:cmi=\"{NS_CMI}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" theme=\"false\" subTheme=\"false\" standard=\"true\" \
defGroupCat=\"toolbar\"><cmi:formId>urn:form:md:0:{}</cmi:formId><cmi:listFilter>false</cmi:listFilter>\
<cmi:param>Основание</cmi:param><cmi:usageMode>Single</cmi:usageMode><cmi:modifiesData>false</cmi:modifiesData>\
<cmi:createGroupCommand>false</cmi:createGroupCommand></response>",
        o.id
    ));
    Some(out)
}

pub fn based_on_command_body(cfg: &Configuration, id: &str) -> Option<Result<String, String>> {
    let o = based_on_object(cfg, id)?;
    Some((|| {
        let shown = super::autoitems::ru(o.prop("ObjectPresentation"))
            .unwrap_or_else(|| super::autoitems::synonym(o));
        let tooltip = super::autoitems::ru(o.prop("ExtendedObjectPresentation"))
            .unwrap_or_else(|| shown.clone());
        let mut typed: Vec<(String, String)> = Vec::new();
        for r in super::autoitems::refs(o, "BasedOn") {
            let (kind, name) = r
                .split_once('.')
                .ok_or_else(|| format!("the basis {r} of {}", o.name))?;
            let (word, md) = match kind {
                "Catalog" => ("CatalogRef", MdKind::Catalog),
                "Document" => ("DocumentRef", MdKind::Document),
                _ => return Err(format!("the basis {r} of {} (not observed)", o.name)),
            };
            let id = cfg
                .find(md, name)
                .and_then(|b| b.generated_types.iter().find(|t| t.category == "Ref"))
                .map(|t| t.type_id.to_string())
                .ok_or_else(|| format!("the reference type of the basis {r} of {}", o.name))?;
            typed.push((id, format!("<v8:Type>cfg:{word}.{name}</v8:Type>")));
        }
        typed.sort();
        let types: String = typed.into_iter().map(|(_, t)| t).collect();
        let mut out = String::from(PROLOG);
        out.push_str(&format!(
            "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\" id=\"2:{}\" nameInt=\"\" nameRus=\"\" md=\"",
            o.id
        ));
        escape(&o.name, &mut out);
        out.push_str(&format!("\" url=\"\"><text xmlns=\"{NS_CMI}\">"));
        escape(&format!("{shown}: создать на основании"), &mut out);
        out.push_str(&format!("</text><tooltip xmlns=\"{NS_CMI}\">"));
        escape(&tooltip, &mut out);
        out.push_str(&format!(
            "</tooltip><param xmlns=\"{NS_CMI}\">{types}</param></response>"
        ));
        Ok(out)
    })())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Navigation {
    Owned,
    Register,
    ByRecorder,
    Criterion,
}

fn navigation<'a>(cfg: &'a Configuration, id: &str) -> Result<(Navigation, &'a MdObject), String> {
    let (n, uuid) = id
        .split_once(':')
        .ok_or_else(|| format!("the command {id} (no kind)"))?;
    let kind = match n {
        "4" => Navigation::Owned,
        "3" => Navigation::Register,
        "1" => Navigation::ByRecorder,
        "0" => Navigation::Criterion,
        _ => return Err(format!("the command {id} (not observed)")),
    };
    let uuid = uuid.to_lowercase();
    let object = cfg
        .objects
        .iter()
        .find(|o| o.id.to_string() == uuid)
        .ok_or_else(|| format!("the command {id} (no object)"))?;
    let want = match kind {
        Navigation::Owned => MdKind::Catalog,
        Navigation::Register => MdKind::InformationRegister,
        Navigation::ByRecorder => MdKind::AccumulationRegister,
        Navigation::Criterion => MdKind::FilterCriterion,
    };
    if object.kind != want {
        return Err(format!(
            "the command {id} of {} {:?} (not observed)",
            object.name, object.kind
        ));
    }
    Ok((kind, object))
}

fn criterion_types(o: &MdObject) -> Result<Vec<String>, String> {
    let Some(Value::Type(td)) = o.prop("Type") else {
        return Err(format!(
            "the type of the filter criterion {} (none)",
            o.name
        ));
    };
    let mut out = Vec::new();
    for t in &td.types {
        let q = t.name.legacy_qname().unwrap_or_default();
        if !q.starts_with("cfg:") || !q.contains("Ref.") {
            return Err(format!(
                "the filter criterion {} of the type {q} (not observed)",
                o.name
            ));
        }
        out.push(q);
    }
    Ok(out)
}

fn object_synonym(o: &MdObject) -> String {
    o.synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map_or_else(|| o.name.clone(), |(_, t)| t.clone())
}

fn presentation(o: &MdObject, name: &str) -> Result<String, String> {
    let text = match o.prop(name) {
        Some(Value::LStr(l)) => {
            l.0.iter()
                .find(|(lang, _)| lang == "ru")
                .or_else(|| l.0.first())
                .map(|(_, t)| t.clone())
        }
        _ => None,
    };
    text.filter(|t| !t.is_empty())
        .ok_or_else(|| format!("{name} of {} is empty (not observed)", o.name))
}

fn owners(o: &MdObject) -> Result<Vec<String>, String> {
    let Some(Value::RefList(list)) = o.prop("Owners") else {
        return Err(format!("the catalog {} has no owners", o.name));
    };
    let mut names = list
        .iter()
        .map(|r| {
            r.name
                .strip_prefix("Catalog.")
                .map(|n| format!("cfg:CatalogRef.{n}"))
                .ok_or_else(|| format!("the owner {} of {} (not observed)", r.name, o.name))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() {
        return Err(format!("the catalog {} has no owners", o.name));
    }
    names.sort();
    Ok(names)
}

fn recorder_types(cfg: &Configuration, o: &MdObject) -> Result<Vec<String>, String> {
    let full = format!("AccumulationRegister.{}", o.name);
    let mut docs: Vec<(String, String)> = cfg
        .objects
        .iter()
        .filter(|d| d.kind == MdKind::Document)
        .filter(|d| matches!(d.prop("RegisterRecords"), Some(Value::RefList(l)) if l.iter().any(|r| r.name == full)))
        .filter_map(|d| {
            d.generated_types
                .iter()
                .find(|t| t.category == "Ref")
                .map(|t| (t.type_id.to_string(), format!("cfg:DocumentRef.{}", d.name)))
        })
        .collect();
    if docs.is_empty() {
        return Err(format!("the register {} has no recorder", o.name));
    }
    docs.sort();
    Ok(docs.into_iter().map(|(_, t)| t).collect())
}

fn master_dimensions(cfg: &Configuration, o: &MdObject) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for d in o.children.iter().filter(|c| {
        c.tag == ChildTag::Dimension && matches!(c.prop("Master"), Some(Value::Bool(true)))
    }) {
        let t = d
            .type_desc()
            .ok_or_else(|| format!("the dimension {} of {} has no type", d.name, o.name))?;
        out.extend(client_types(cfg, t));
    }
    if out.is_empty() {
        return Err(format!("the register {} has no master dimension", o.name));
    }
    Ok(out)
}

pub fn open_list_handler_body(
    cfg: &Configuration,
    id: &str,
    section: Option<(&str, &str)>,
) -> Option<Result<String, String>> {
    let uuid = id.strip_prefix("0:")?.to_lowercase();
    let o = cfg.objects.iter().find(|o| o.id.to_string() == uuid)?;
    let ru = match o.kind {
        MdKind::Catalog => "Справочник",
        MdKind::Document => "Документ",
        MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристик",
        MdKind::InformationRegister => "РегистрСведений",
        MdKind::AccumulationRegister => "РегистрНакопления",
        MdKind::DocumentJournal => "ЖурналДокументов",
        _ => return None,
    };
    if matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false))) {
        return Some(Err(format!(
            "the command ОткрытьСписок of {ru}.{} without its standard commands (not observed)",
            o.name
        )));
    }
    let ru_of = |l: &md_model::LocalString| {
        l.0.iter()
            .find(|(lang, _)| lang == "ru")
            .map(|(_, t)| t.clone())
            .filter(|t| !t.is_empty())
    };
    let text = match o.prop("ListPresentation") {
        Some(Value::LStr(l)) => ru_of(l),
        _ => None,
    }
    .or_else(|| ru_of(&o.synonym))
    .unwrap_or_else(|| o.name.clone());
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:cmi=\"{NS_CMI}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" theme=\"false\" subTheme=\"true\" standard=\"true\" \
defGroupCat=\"navigator\"><cmi:formId>urn:form:md:4:{uuid}</cmi:formId><cmi:listFilter>false</cmi:listFilter>\
<cmi:usageMode>Single</cmi:usageMode><cmi:modifiesData>false</cmi:modifiesData>\
<cmi:createGroupCommand>false</cmi:createGroupCommand>"
    ));
    if let Some((point, shown)) = section {
        out.push_str("<cmi:url>e1cib/navigationpoint/");
        escape(&format!("{point}/{ru}.{}.ОткрытьСписок", o.name), &mut out);
        out.push_str("</cmi:url><cmi:presentation>");
        escape(&format!("{shown} - {text}"), &mut out);
        out.push_str("</cmi:presentation><cmi:shortPresentation>");
        escape(&text, &mut out);
        out.push_str("</cmi:shortPresentation>");
    }
    out.push_str("</response>");
    Some(Ok(out))
}

pub fn create_handler_body(
    cfg: &Configuration,
    id: &str,
    section: Option<(&str, &str)>,
) -> Option<Result<String, String>> {
    let uuid = id.strip_prefix("1:")?.to_lowercase();
    let o = cfg.objects.iter().find(|o| o.id.to_string() == uuid)?;
    let (ru, md) = match o.kind {
        MdKind::Catalog => ("Справочник", 0),
        MdKind::Document => ("Документ", 0),
        MdKind::ChartOfCharacteristicTypes => ("ПланВидовХарактеристик", 0),
        MdKind::InformationRegister => ("РегистрСведений", 3),
        _ => return None,
    };
    if matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false))) {
        return Some(Err(format!(
            "the command Создать of {ru}.{} without its standard commands (not observed)",
            o.name
        )));
    }
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:cmi=\"{NS_CMI}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" theme=\"false\" subTheme=\"false\" standard=\"true\" \
defGroupCat=\"panel\"><cmi:formId>urn:form:md:{md}:{uuid}</cmi:formId><cmi:listFilter>false</cmi:listFilter>\
<cmi:usageMode>Single</cmi:usageMode><cmi:modifiesData>false</cmi:modifiesData>\
<cmi:createGroupCommand>false</cmi:createGroupCommand>"
    ));
    if let Some((point, shown)) = section {
        out.push_str("<cmi:url>e1cib/navigationpoint/");
        escape(point, &mut out);
        out.push_str("</cmi:url><cmi:presentation>");
        escape(shown, &mut out);
        out.push_str("</cmi:presentation><cmi:shortPresentation>");
        escape(shown, &mut out);
        out.push_str("</cmi:shortPresentation>");
    }
    out.push_str("</response>");
    Some(Ok(out))
}

pub fn open_handler_body(
    cfg: &Configuration,
    id: &str,
    section: Option<(&str, &str)>,
) -> Option<Result<String, String>> {
    let (index, uuid) = id.split_once(':')?;
    let uuid = uuid.to_lowercase();
    let (kinds, md): (&[MdKind], u8) = match index {
        "0" => (&[MdKind::Report, MdKind::DataProcessor], 8),
        "100" => (&[MdKind::CommonForm, MdKind::Constant], 7),
        _ => return None,
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| kinds.contains(&o.kind) && o.id.to_string() == uuid)?;
    let word = match o.kind {
        MdKind::Report => "Отчет",
        MdKind::DataProcessor => "Обработка",
        MdKind::Constant => "Константа",
        _ => "ОбщаяФорма",
    };
    if matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false))) {
        return Some(Err(format!(
            "the command Открыть of {word}.{} without its standard commands (not observed)",
            o.name
        )));
    }
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:cmi=\"{NS_CMI}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" theme=\"false\" subTheme=\"false\" standard=\"true\" \
defGroupCat=\"panel\"><cmi:formId>urn:form:md:{md}:{uuid}</cmi:formId><cmi:listFilter>false</cmi:listFilter>\
<cmi:usageMode>Single</cmi:usageMode><cmi:modifiesData>false</cmi:modifiesData>\
<cmi:createGroupCommand>false</cmi:createGroupCommand>"
    ));
    let Some((point, shown)) = section else {
        out.push_str("</response>");
        return Some(Ok(out));
    };
    out.push_str("<cmi:url>e1cib/navigationpoint/");
    escape(point, &mut out);
    out.push_str("</cmi:url><cmi:presentation>");
    escape(shown, &mut out);
    out.push_str("</cmi:presentation><cmi:shortPresentation>");
    escape(shown, &mut out);
    out.push_str("</cmi:shortPresentation></response>");
    Some(Ok(out))
}

pub fn handler_body(cfg: &Configuration, id: &str) -> Result<Option<String>, String> {
    handler_body_with_ext(cfg, id, None)
}

pub fn handler_body_with_ext(
    cfg: &Configuration,
    id: &str,
    ext: Option<ExtCommandInfo<'_>>,
) -> Result<Option<String>, String> {
    let Some(f) = by_id(cfg, id) else {
        return Ok(None);
    };
    let Some(module) = f.module() else {
        return Ok(None);
    };
    let text = module.text();
    let client = form_module_part(&text, "3");
    if !client.to_lowercase().contains(&HANDLER.to_lowercase()) {
        return Ok(None);
    }
    let category = group_category(cfg, &f)?;
    let methods = server_methods(&text).map_err(|e| format!("{}: {e}", f.name(Lang::Ru)))?;
    let usage = f
        .text_prop("ParameterUseMode")
        .unwrap_or_else(|| "Single".into());
    let modifies = f
        .text_prop("ModifiesData")
        .unwrap_or_else(|| "false".into());
    let base_mid = module_id(&f.raw_id(), PROP_COMMAND_MODULE, Some("3"), &module.source);
    let (mid, mname, sec_info) = match ext {
        Some(e) => {
            let ext_mid = base_mid.replacen("urn:module:md:", "urn:module:extnmd:", 1);
            (
                format!("{ext_mid};extension='{}'", e.encoded_ext_name),
                format!("{} {}.МодульКоманды", e.ext_name, f.name(Lang::Ru)),
                e.security_info,
            )
        }
        None => (
            base_mid,
            format!("{}.МодульКоманды", f.name(Lang::Ru)),
            SECURITY_INFO,
        ),
    };
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:cmi=\"{NS_CMI}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" theme=\"false\" subTheme=\"false\" standard=\"false\" \
defGroupCat=\"{category}\"><cmi:moduleInfo moduleId=\""
    ));
    escape(&mid, &mut out);
    out.push_str("\" moduleName=\"");
    escape(&mname, &mut out);
    out.push_str(&format!(
        "\"><cmi:securityInfo>{sec_info}</cmi:securityInfo></cmi:moduleInfo>\
<cmi:name>CommandProcessing</cmi:name><cmi:nameRu>{HANDLER}</cmi:nameRu><cmi:listFilter>false</cmi:listFilter>\
<cmi:usageMode>"
    ));
    escape(&usage, &mut out);
    out.push_str("</cmi:usageMode><cmi:modifiesData>");
    escape(&modifies, &mut out);
    out.push_str("</cmi:modifiesData><cmi:createGroupCommand>false</cmi:createGroupCommand><cmi:moduleInfoEx><cmi:clnModule>");
    escape(&client, &mut out);
    out.push_str("</cmi:clnModule>");
    if methods.is_empty() {
        out.push_str("<cmi:mtd/>");
    } else {
        out.push_str("<cmi:mtd>");
        for m in &methods {
            out.push_str(&format!(
                "<{} xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"",
                m.tag()
            ));
            escape(&m.name, &mut out);
            if m.params == 0 {
                out.push_str("\"/>");
            } else {
                out.push_str(&format!("\" params=\"{}\"/>", m.params));
            }
        }
        out.push_str("</cmi:mtd>");
    }
    out.push_str("<cmi:moduleImage/></cmi:moduleInfoEx></response>");
    Ok(Some(out))
}

fn group_category(cfg: &Configuration, f: &Found<'_>) -> Result<&'static str, String> {
    let group = match f.prop("Group") {
        Some(Value::Text(t)) => t.clone(),
        _ => String::new(),
    };
    let category = match group.strip_prefix("CommandGroup.") {
        Some(name) => cfg
            .objects
            .iter()
            .find(|o| {
                o.kind == MdKind::CommandGroup && o.name.to_lowercase() == name.to_lowercase()
            })
            .and_then(|o| match o.prop("Category") {
                Some(Value::Text(t)) => Some(t.clone()),
                _ => None,
            })
            .ok_or_else(|| {
                format!(
                    "the group {group} of the command {} has no category",
                    f.short_name()
                )
            })?,
        None => group.clone(),
    };
    for (prefix, cat) in [
        ("FormCommandBar", "toolbar"),
        ("ActionsPanel", "panel"),
        ("FormNavigationPanel", "form"),
        ("NavigationPanel", "navigator"),
    ] {
        if category.starts_with(prefix) {
            return Ok(cat);
        }
    }
    Err(format!(
        "the group {group:?} of the command {} (not observed)",
        f.short_name()
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerMethod {
    pub name: String,
    pub function: bool,
    pub params: usize,
    pub by_val: Vec<bool>,
}

impl ServerMethod {
    fn tag(&self) -> &'static str {
        if self.function { "func" } else { "proc" }
    }
}

pub fn server_methods(text: &str) -> Result<Vec<ServerMethod>, String> {
    let src = bsl_syntax::SourceText::from_module_str("", text);
    let parsed = bsl_syntax::parse(
        &src,
        &bsl_syntax::ParseOptions {
            mode: bsl_syntax::ParseMode::Module,
            context: bsl_syntax::ExecContext::Server,
            methods_only: false,
            extension: false,
            builtins: &bsl_syntax::NoBuiltins,
        },
    );
    if let Some(e) = parsed.error {
        return Err(format!("the module does not parse: {e:?}"));
    }
    let mut out = Vec::new();
    for m in &parsed.module.methods {
        let directives: Vec<String> = m
            .annotations
            .iter()
            .map(|a| a.name.name.to_lowercase())
            .collect();
        let server = match directives.as_slice() {
            [d] if d == "наклиенте" || d == "atclient" => false,
            [d] if d == "насервере" || d == "atserver" => true,
            [] => true,
            _ => {
                return Err(format!(
                    "the method {} with the directives {directives:?} (not observed)",
                    m.name.name
                ));
            }
        };
        if !server {
            continue;
        }
        if m.params.iter().any(|p| p.default.is_some()) {
            return Err(format!(
                "the server method {} with a default value of a parameter (not observed)",
                m.name.name
            ));
        }
        out.push(ServerMethod {
            name: m.name.name.clone(),
            function: m.kind == bsl_syntax::ast::MethodKind::Function,
            params: m.params.len(),
            by_val: m.params.iter().map(|p| p.by_val).collect(),
        });
    }
    Ok(out)
}
