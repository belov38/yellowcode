use std::collections::BTreeSet;

use md_model::{ChildTag, Configuration, MdKind, Value};
use roxmltree::{Document, Node};

use super::xml::escape;

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";

mod commands;
pub(crate) use commands::title_and_importance as command_title_and_importance;

const PICTURES: &str = include_str!("hippo/pictures.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Bar,
    Menu,
    Search,
    GroupBar,
    TableBar,
}

impl Place {
    fn word(self) -> &'static str {
        match self {
            Place::Bar => "bar",
            Place::Menu => "menu",
            Place::Search => "search",
            Place::GroupBar => "groupbar",
            Place::TableBar => "tablebar",
        }
    }
}

fn command_elem(uuid: &str, place: Place, variants: &[&str]) -> Option<&'static str> {
    variants
        .iter()
        .find_map(|v| commands::element(uuid, &format!("{}/{v}", place.word())))
        .or_else(|| commands::element(uuid, place.word()))
}

const FORM_PICTURES: &str = include_str!("hippo/form_pictures.txt");

fn form_picture(url: &str) -> Option<&'static str> {
    let q = url.split_once('?')?.1.replace("&amp;", "&");
    let get = |k: &str| {
        q.split('&')
            .find_map(|kv| kv.strip_prefix(k)?.strip_prefix('='))
            .map(str::to_string)
    };
    let form = get("form")?;
    let uuid = form.strip_prefix("urn:form:sys:")?;
    let field = get("field")?;
    let item = field.split_once(':')?.0;
    let key = format!("{uuid}:{item}:{}", get("prop")?);
    FORM_PICTURES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix(key.as_str())?.strip_prefix('\t'))
}

pub(crate) fn platform_text(key: &str) -> Option<&'static str> {
    commands::text(key).ok()
}

pub(super) fn picture_manifest(url: &str) -> Option<&'static str> {
    PICTURES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix(url)?.strip_prefix('\t'))
}

fn attr_of<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &tag[at..];
    Some(&rest[..rest.find('"')?])
}

fn esc(s: &str) -> String {
    let mut out = String::new();
    escape(s, &mut out);
    out
}

fn lf<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name((NS_LF, name)))
}

fn lf_all<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.has_tag_name((NS_LF, name)))
}

#[derive(Debug, Clone, PartialEq)]
enum FieldType {
    String(u32),
    Number(u32, u32),
    Date,
    DateTime,
    Time,
    Boolean,
    Ref,
    Enum,
    ValueList,
    CompositeRef,
    Characteristic,
    ExchangePlanRef,
    AnyRef,
    TypeDescription,
    StandardPeriod,
    RefOrString,
    Any,
    Picture,
    PeriodBound,
    ComposerField,
}

fn is_ref_typeset(t: &str) -> bool {
    t == "cfg:AnyRef"
        || t.starts_with("cfg:Characteristic.")
        || matches!(
            t,
            "cfg:CatalogRef"
                | "cfg:DocumentRef"
                | "cfg:EnumRef"
                | "cfg:ExchangePlanRef"
                | "cfg:BusinessProcessRef"
                | "cfg:BusinessProcessRoutePointRef"
                | "cfg:TaskRef"
                | "cfg:ChartOfCharacteristicTypesRef"
                | "cfg:ChartOfAccountsRef"
                | "cfg:ChartOfCalculationTypesRef"
        )
}

fn list_column_type(c: Node) -> Result<FieldType, String> {
    let t = field_type(c)
        .map(|t| match t {
            FieldType::CompositeRef
            | FieldType::Characteristic
            | FieldType::ExchangePlanRef
            | FieldType::AnyRef
            | FieldType::RefOrString
            | FieldType::TypeDescription => Ok(FieldType::Ref),
            t => Ok(t),
        })
        .and_then(|t| t);
    t.or_else(|e| {
        let types: Vec<&str> = lf(c, "tdp")
            .into_iter()
            .flat_map(|t| t.children())
            .filter(|n| n.tag_name().name() == "Type")
            .filter_map(|n| n.text())
            .collect();
        let type_sets: Vec<&str> = lf(c, "tdp")
            .into_iter()
            .flat_map(|t| t.children())
            .filter(|n| n.tag_name().name() == "TypeSet")
            .filter_map(|n| n.text())
            .collect();
        let reference = |t: &&str| {
            t.strip_prefix("cfg:")
                .and_then(|r| r.split_once('.'))
                .is_some_and(|(k, _)| k.ends_with("Ref"))
        };
        let ref_sets_only = !type_sets.is_empty() && type_sets.iter().all(|s| is_ref_typeset(s));
        if types == ["v8:Type"]
            || types == ["v8:TypeDescription"]
            || (!types.is_empty() && types.iter().all(reference))
            || (!types.is_empty()
                && types.iter().any(reference)
                && types.iter().all(|t| reference(t) || *t == "xs:string"))
            || (ref_sets_only && types.iter().all(|t| reference(t) || *t == "xs:string"))
        {
            Ok(FieldType::Ref)
        } else {
            Err(e)
        }
    })
}

fn field_type(item: Node) -> Result<FieldType, String> {
    let tdp = lf(item, "tdp").ok_or("a field without its type")?;
    let child = |name: &str| {
        tdp.descendants()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
    };
    let owned: Vec<String> = tdp
        .children()
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| {
            let t = n.text()?;
            Some(match t.split_once(':') {
                Some((p, local))
                    if p != "v8ui"
                        && n.lookup_namespace_uri(Some(p))
                            == Some("http://v8.1c.ru/8.1/data/ui") =>
                {
                    format!("v8ui:{local}")
                }
                _ => t.to_string(),
            })
        })
        .collect();
    let types: Vec<&str> = owned.iter().map(String::as_str).collect();
    match types.as_slice() {
        ["xs:string"] => Ok(FieldType::String(
            child("Length").and_then(|t| t.parse().ok()).unwrap_or(0),
        )),
        ["xs:decimal"] => Ok(FieldType::Number(
            child("Digits").and_then(|t| t.parse().ok()).unwrap_or(10),
            child("FractionDigits")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0),
        )),
        ["xs:dateTime"] if child("DateFractions") == Some("Date") => Ok(FieldType::Date),
        ["xs:dateTime"] if child("DateFractions") == Some("DateTime") => Ok(FieldType::DateTime),
        ["xs:dateTime"] if child("DateFractions") == Some("Time") => Ok(FieldType::Time),
        ["xs:boolean"] => Ok(FieldType::Boolean),
        [t] if t.starts_with("cfg:CatalogRef.")
            || t.starts_with("cfg:ChartOfCharacteristicTypesRef.") =>
        {
            Ok(FieldType::Ref)
        }
        [t] if t.starts_with("cfg:EnumRef.") => Ok(FieldType::Enum),
        [t] if t.ends_with(":AccumulationRecordType") => Ok(FieldType::Enum),
        ["v8:ValueListType"] => Ok(FieldType::ValueList),
        ["v8:TypeDescription"] => Ok(FieldType::TypeDescription),
        ["v8:StandardPeriod"] => Ok(FieldType::StandardPeriod),
        ["v8ui:Picture"] => Ok(FieldType::Picture),
        [
            "dcscor:Field",
            "xs:dateTime",
            "dcscor:DataCompositionPeriodAdditionType",
        ] => Ok(FieldType::PeriodBound),
        ["dcscor:Field"] => Ok(FieldType::ComposerField),
        [t] if (t.starts_with("dcscor:") || t.starts_with("dcsset:"))
            && t.contains(":DataComposition") =>
        {
            Ok(FieldType::Enum)
        }
        [t] if t.starts_with("dcscor:") || t.starts_with("dcsset:") => Ok(FieldType::String(0)),
        [_, _, ..]
            if types
                .iter()
                .all(|t| t.starts_with("cfg:CatalogRef.") || t.starts_with("cfg:DocumentRef.")) =>
        {
            Ok(FieldType::CompositeRef)
        }
        [] if tdp.children().any(|n| {
            n.tag_name().name() == "TypeSet"
                && n.text()
                    .is_some_and(|t| t.starts_with("cfg:Characteristic."))
        }) =>
        {
            Ok(FieldType::Characteristic)
        }
        [] if tdp
            .children()
            .any(|n| n.tag_name().name() == "TypeSet" && n.text() == Some("cfg:AnyRef")) =>
        {
            Ok(FieldType::AnyRef)
        }
        [] if tdp.children().any(|n| {
            n.tag_name().name() == "TypeSet" && n.text() == Some("cfg:ExchangePlanRef")
        }) =>
        {
            Ok(FieldType::ExchangePlanRef)
        }
        [_, _, ..]
            if types.contains(&"xs:string")
                && types.iter().all(|t| {
                    *t == "xs:string"
                        || t.strip_prefix("cfg:")
                            .and_then(|r| r.split_once('.'))
                            .is_some_and(|(k, _)| k.ends_with("Ref"))
                }) =>
        {
            Ok(FieldType::RefOrString)
        }
        [] if !tdp.children().any(|n| n.tag_name().name() == "TypeSet") => Ok(FieldType::String(0)),
        _ => Err(format!("a field of the type {}", types.join(", "))),
    }
}

fn number_choice(fraction: u32, input: Option<Node>) -> bool {
    fraction > 0 && input.and_then(|d| d.attribute("choiceBtn")) != Some("false")
}

fn reference_types(cfg: &Configuration) -> usize {
    cfg.objects
        .iter()
        .filter(|o| {
            matches!(
                o.kind,
                MdKind::Catalog
                    | MdKind::Document
                    | MdKind::Enum
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes
                    | MdKind::ExchangePlan
                    | MdKind::BusinessProcess
                    | MdKind::Task
            )
        })
        .count()
}

fn stretches(t: &FieldType) -> bool {
    match t {
        FieldType::String(l) => *l == 0 || *l > 10,
        FieldType::Number(0, _) => true,
        FieldType::Ref
        | FieldType::Enum
        | FieldType::ValueList
        | FieldType::TypeDescription
        | FieldType::StandardPeriod
        | FieldType::CompositeRef
        | FieldType::Characteristic
        | FieldType::ExchangePlanRef
        | FieldType::AnyRef
        | FieldType::RefOrString
        | FieldType::Any
        | FieldType::ComposerField => true,
        _ => false,
    }
}

struct DescIndex<'d> {
    doc: &'d Document<'d>,
    by_name: std::collections::HashMap<&'d str, Vec<Node<'d, 'd>>>,
    cmd_by_id: std::collections::HashMap<&'d str, Node<'d, 'd>>,
    cmd_by_name: std::collections::HashMap<&'d str, Node<'d, 'd>>,
    attr_by_folded: std::collections::HashMap<String, Node<'d, 'd>>,
    main_attr: Option<Node<'d, 'd>>,
    list_main_tables: std::cell::RefCell<std::collections::HashMap<String, Option<String>>>,
}

impl<'d> DescIndex<'d> {
    fn list_main_table(&self, attr: &str) -> Option<String> {
        if let Some(cached) = self.list_main_tables.borrow().get(attr) {
            return cached.clone();
        }
        let la = super::dlist::list_attr(self.doc.input_text(), attr);
        let result = if la.manual_query { None } else { la.main_table };
        self.list_main_tables
            .borrow_mut()
            .insert(attr.to_string(), result.clone());
        result
    }

    fn new(doc: &'d Document<'d>) -> Self {
        let mut by_name: std::collections::HashMap<&'d str, Vec<Node<'d, 'd>>> =
            std::collections::HashMap::new();
        let mut cmd_by_id = std::collections::HashMap::new();
        let mut cmd_by_name = std::collections::HashMap::new();
        let mut attr_by_folded = std::collections::HashMap::new();
        let mut main_attr = None;
        for n in doc.descendants() {
            if let Some(name) = n.attribute("name") {
                by_name.entry(name).or_default().push(n);
            }
            match n.tag_name().name() {
                "Command" => {
                    if let Some(id) = n.attribute("id") {
                        cmd_by_id.entry(id).or_insert(n);
                    }
                    if let Some(name) = n.attribute("name") {
                        cmd_by_name.entry(name).or_insert(n);
                    }
                }
                "Attribute" => {
                    if let Some(name) = n.attribute("name") {
                        attr_by_folded.entry(bsl_prim::fold_name(name)).or_insert(n);
                    }
                    if main_attr.is_none()
                        && n.children().any(|c| {
                            c.tag_name().name() == "MainAttribute" && c.text() == Some("true")
                        })
                    {
                        main_attr = Some(n);
                    }
                }
                _ => {}
            }
        }
        Self {
            doc,
            by_name,
            cmd_by_id,
            cmd_by_name,
            attr_by_folded,
            main_attr,
            list_main_tables: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }
}

struct Out<'d> {
    xml: String,
    pictures: Vec<String>,
    command_pictures: Vec<(String, String)>,
    desc: Option<&'d DescIndex<'d>>,
    common: std::collections::BTreeMap<String, String>,
    tri: Vec<(String, String)>,
    platform: bool,
    storage: bool,
    readonly: std::collections::HashSet<String>,
    user_shown: BTreeSet<String>,
}

pub(crate) fn storage_form(cfg: &md_model::Configuration, form_id: &str) -> bool {
    form_id.strip_prefix("urn:form:md:0:").is_some_and(|id| {
        cfg.objects.iter().any(|o| {
            o.kind == md_model::MdKind::SettingsStorage
                && o.forms
                    .iter()
                    .any(|f| f.id.to_string().eq_ignore_ascii_case(id))
        })
    })
}

impl Out<'_> {
    fn item(&mut self, name: &str, parent: Option<&str>, elem: &str) {
        self.xml.push_str(&format!(
            "<hlfl:item name=\"{}\" create=\"true\">",
            esc(name)
        ));
        match parent {
            Some("") => self.xml.push_str("<hlfl:parent/>"),
            Some(p) => self
                .xml
                .push_str(&format!("<hlfl:parent>{}</hlfl:parent>", esc(p))),
            None => {}
        }
        self.xml.push_str(elem);
        self.xml.push_str("</hlfl:item>");
        self.note_pictures(elem);
    }

    fn note_command_picture(&mut self, command: &str, elem: &str) {
        let Some(at) = elem.find("<hlfl:pic ") else {
            return;
        };
        let tag = &elem[at..at + elem[at..].find('>').unwrap_or(0)];
        let Some(r) = attr_of(tag, "ref") else {
            return;
        };
        let opaque = if tag.contains(" t=\"false\"") {
            "-t"
        } else {
            ""
        };
        let key = format!("std{opaque}:{}", r.split_once(':').map_or(r, |(_, n)| n));
        let id = command.split_once(':').map_or(command, |(i, _)| i);
        let name = self
            .desc
            .and_then(|d| d.cmd_by_id.get(id).copied())
            .and_then(|c| c.attribute("name"))
            .unwrap_or(id)
            .to_string();
        if !self.command_pictures.iter().any(|(_, k)| *k == key) {
            self.command_pictures.push((name, key));
        }
    }

    fn note_pictures(&mut self, elem: &str) {
        let mut rest = elem;
        while let Some(at) = rest
            .find("<hlfl:pic ")
            .into_iter()
            .chain(rest.find("<hlfl:hoverPic "))
            .chain(rest.find("<hlfl:rowsPic "))
            .chain(rest.find("<hlfl:picVal ").filter(|_| self.platform))
            .chain(rest.find("<hlfl:pict "))
            .min()
        {
            rest = &rest[at..];
            let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
            let offset = if tag.contains(" tx=\"") {
                "tx:"
            } else if tag.contains(" t=\"false\"")
                && (tag.contains("url=\"e1cib/formpict?")
                    || self.platform && tag.contains("url=\"v8res://"))
            {
                "t:"
            } else {
                ""
            };
            let key = attr_of(tag, "url")
                .map(|u| format!("{offset}{u}"))
                .or_else(|| {
                    let opaque = if tag.contains(" t=\"false\"") {
                        "-t"
                    } else {
                        ""
                    };
                    attr_of(tag, "ref")
                        .map(|r| format!("std{opaque}:{}", r.split_once(':').map_or(r, |(_, n)| n)))
                });
            if let Some(key) = key
                && !self.pictures.contains(&key)
            {
                self.pictures.push(key);
            }
            rest = &rest[tag.len()..];
        }
    }
}

pub(crate) struct Form<'a> {
    pub titles: &'a [(String, String)],
    pub hidden: &'a BTreeSet<String>,
    pub cfg: &'a Configuration,
    pub id: &'a str,
    pub pictures: &'a std::collections::BTreeMap<String, String>,
}

impl Form<'_> {
    fn report_sysform(&self) -> bool {
        super::generated::of_urn(self.cfg, self.id).is_some_and(|g| {
            matches!(
                g.kind,
                super::generated::GenKind::ReportSettings
                    | super::generated::GenKind::ReportVariant
            )
        })
    }

    fn report_variant(&self) -> bool {
        super::generated::of_urn(self.cfg, self.id)
            .is_some_and(|g| g.kind == super::generated::GenKind::ReportVariant)
    }

    fn report_settings(&self) -> bool {
        super::generated::of_urn(self.cfg, self.id)
            .is_some_and(|g| g.kind == super::generated::GenKind::ReportSettings)
    }

    fn bar_variants(&self) -> &'static [&'static str] {
        let owner = super::generated::of_urn(self.cfg, self.id)
            .map(|g| g.object)
            .or_else(|| {
                let uuid = self.id.rsplit(':').next()?;
                self.cfg.objects.iter().find(|o| {
                    o.kind != MdKind::CommonForm && o.forms.iter().any(|f| f.id.to_string() == uuid)
                })
            });
        if owner.is_some_and(|o| o.kind == MdKind::SettingsStorage) {
            return &["help"];
        }
        if owner.is_none() && super::pform::is_platform(self.id) {
            return &[];
        }
        match owner.map(|o| o.prop("IncludeHelpInContents")) {
            None | Some(Some(Value::Bool(true))) => &["help"],
            Some(_) => &[],
        }
    }
}

fn colors(b: Node) -> String {
    let mut out = String::new();
    for tag in ["txtClr", "bkClr", "brdClr"] {
        if let Some(c) = lf(b, tag) {
            let text = c.text().unwrap_or_default();
            if !text.contains(':') {
                out.push_str(&format!("<hlfl:{tag}>{}</hlfl:{tag}>", esc(text)));
                continue;
            }
            let (prefix, local) = text.split_once(':').unwrap_or(("", text));
            let ns = c.lookup_namespace_uri(Some(prefix)).unwrap_or_default();
            out.push_str(&format!(
                "<hlfl:{tag} xmlns:d5p1=\"{}\">d5p1:{}</hlfl:{tag}>",
                esc(ns),
                esc(local)
            ));
        }
    }
    out
}

const FORM_COMMAND: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

fn no_conversations(desc: Option<&DescIndex<'_>>, list_form: bool) -> Result<bool, String> {
    let Some(desc) = desc else {
        return Ok(list_form);
    };
    let Some(main) = desc.main_attr else {
        return Ok(true);
    };
    let ty = main
        .descendants()
        .find(|n| n.tag_name().name() == "Type" && n.children().all(|c| !c.is_element()))
        .and_then(|n| n.text())
        .unwrap_or_default();
    let object = |prefixes: &[&str]| prefixes.iter().any(|p| ty.starts_with(p));
    if object(&[
        "cfg:CatalogObject.",
        "cfg:DocumentObject.",
        "cfg:ChartOfCharacteristicTypesObject.",
        "cfg:InformationRegisterRecordManager.",
    ]) {
        Ok(false)
    } else if ty == "cfg:DynamicList"
        || ty == "cfg:ConstantsSet"
        || ty == "dcsset:SettingsComposer"
        || ty == "cfg:ReportObject"
        || ty == "cfg:DataProcessorObject"
        || object(&["cfg:DataProcessorObject.", "cfg:ReportObject."])
    {
        Ok(true)
    } else {
        Err(format!(
            "the layout of a form whose main attribute is of the type {ty}"
        ))
    }
}

fn form_description(form: &Form) -> Option<std::sync::Arc<str>> {
    let guid = super::generated::of_urn(form.cfg, form.id)
        .map(|g| g.pseudo)
        .or_else(|| {
            super::pform::by_key(form.id)
                .filter(|_| super::pform::is_platform(form.id))
                .and_then(|f| brace::Guid::parse(f.uuid))
        })
        .or_else(|| brace::Guid::parse(form.id.rsplit(':').next()?))?;
    super::descr::form_xml_arc(form.cfg, guid)
}

fn ru_of(n: Node) -> Option<String> {
    n.children()
        .filter(|i| i.tag_name().name() == "item")
        .find(|i| {
            i.children()
                .any(|c| c.tag_name().name() == "lang" && c.text() == Some("ru"))
        })
        .and_then(|i| i.children().find(|c| c.tag_name().name() == "content"))
        .and_then(|c| c.text())
        .map(str::to_string)
}

fn form_command(
    desc: Option<&DescIndex<'_>>,
    b: Node,
    command: &str,
    name: &str,
    in_bar: bool,
    platform: bool,
) -> Result<String, String> {
    let refuse = |why: &str| format!("the layout of the button {name} (command {command}: {why})");
    let (id, _) = command.split_once(':').ok_or_else(|| refuse("no id"))?;
    let desc = desc.ok_or_else(|| refuse("no description"))?;
    let c = desc
        .cmd_by_id
        .get(id)
        .copied()
        .ok_or_else(|| refuse("no command"))?;
    let child = |tag: &str| c.children().find(|n| n.tag_name().name() == tag);
    let title = child("Title")
        .and_then(ru_of)
        .or_else(|| lf(b, "title").and_then(|n| n.text()).map(str::to_string))
        .ok_or_else(|| refuse("no title"))?;
    let own = desc.by_name.get(name).and_then(|items| {
        items.iter().find_map(|i| {
            i.children()
                .find(|c| c.tag_name().name() == "ExtendedTooltip")?
                .children()
                .find(|c| c.tag_name().name() == "Title")
                .and_then(ru_of)
        })
    });
    let tooltip = own
        .or_else(|| child("ToolTip").and_then(ru_of))
        .filter(|t| !t.is_empty());
    let shortcut = match child("Shortcut").and_then(|n| n.text()) {
        None => String::new(),
        Some(k) => {
            let mut parts: Vec<&str> = k.split('+').collect();
            let key = parts
                .pop()
                .filter(|k| !k.is_empty())
                .ok_or_else(|| refuse(&format!("the shortcut {k}")))?;
            let mut mods = String::new();
            for m in ["Alt", "Ctrl", "Shift"] {
                if parts.contains(&m) {
                    mods.push_str(&format!(" {m}=\"true\""));
                }
            }
            if parts
                .iter()
                .any(|p| !matches!(*p, "Alt" | "Ctrl" | "Shift"))
            {
                return Err(refuse(&format!("the shortcut {k}")));
            }
            format!(
                "<hlfl:shortCut{mods}><Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"xs:string\">{}</Key></hlfl:shortCut>",
                esc(key)
            )
        }
    };
    let picture = match child("Picture") {
        None => None,
        Some(p) => {
            let r = p
                .children()
                .find(|n| n.tag_name().name() == "Ref")
                .and_then(|n| n.text())
                .unwrap_or_default();
            let name = r
                .strip_prefix("StdPicture.")
                .or_else(|| r.strip_prefix("CommonPicture."))
                .ok_or_else(|| refuse(&format!("the picture {r}")))?;
            let opaque = p
                .children()
                .find(|n| n.tag_name().name() == "LoadTransparent")
                .and_then(|n| n.text())
                == Some("false");
            Some(format!(
                "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{} ref=\"d5p1:{}\"/>",
                if opaque { " t=\"false\"" } else { "" },
                esc(name)
            ))
        }
    };
    let representation = child("Representation")
        .and_then(|n| n.text())
        .unwrap_or("Auto");
    let hyper = b.attribute("kind") == Some("CommandBarHyperlink");
    let repres = match (representation, &picture) {
        _ if hyper => " repres=\"Text\"",
        ("Auto", _) if in_bar => {
            if picture.is_some() {
                " repres=\"Picture\""
            } else {
                " repres=\"Text\""
            }
        }
        ("Auto", None) | ("TextPicture", _) | ("Auto", Some(_)) => "",
        ("Text", None) if platform => "",
        (r, _) => return Err(refuse(&format!("the representation {r}"))),
    };
    let mut colours = colors(b);
    if hyper && let Some(at) = colours.find("<hlfl:brdClr") {
        colours.truncate(at);
    }
    let tooltip = match tooltip {
        Some(t) if matches!(b.attribute("tooltipRepres"), None | Some("Balloon")) => {
            format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t))
        }
        _ => String::new(),
    };
    Ok(format!(
        "<hlfl:elem xsi:type=\"hlfl:Command\"{repres} locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"{}>\
{}{shortcut}{}{}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
        if hyper { " hyper=\"true\"" } else { "" },
        tooltip,
        picture.unwrap_or_default(),
        colours,
        esc(name),
        esc(&title)
    ))
}

fn based_on_command(form: &Form, name: &str) -> Option<String> {
    let rest = name.strip_suffix("СоздатьНаОсновании")?;
    let uuid = form.id.rsplit(':').next()?;
    let owner = super::generated::of_urn(form.cfg, form.id)
        .map(|g| g.object)
        .or_else(|| {
            form.cfg
                .objects
                .iter()
                .find(|o| o.forms.iter().any(|f| f.id.to_string() == uuid))
        });
    let owner_ref = match owner.map(|o| (&o.kind, &o.name)) {
        Some((MdKind::Catalog, n)) => Some(format!("Catalog.{n}")),
        Some((MdKind::Document, n)) => Some(format!("Document.{n}")),
        Some((MdKind::ChartOfCharacteristicTypes, n)) => {
            Some(format!("ChartOfCharacteristicTypes.{n}"))
        }
        Some((MdKind::ExchangePlan, n)) => Some(format!("ExchangePlan.{n}")),
        Some((MdKind::ChartOfAccounts, n)) => Some(format!("ChartOfAccounts.{n}")),
        Some((MdKind::BusinessProcess, n)) => Some(format!("BusinessProcess.{n}")),
        Some((MdKind::Task, n)) => Some(format!("Task.{n}")),
        Some((MdKind::ChartOfCalculationTypes, n)) => Some(format!("ChartOfCalculationTypes.{n}")),
        Some((MdKind::DocumentJournal, _)) => None,
        Some(_) => return None,
        None => None,
    };
    let journal_docs: Option<Vec<String>> = owner
        .filter(|o| o.kind == MdKind::DocumentJournal)
        .map(|o| match o.prop("RegisteredDocuments") {
            Some(Value::RefList(l)) => l.iter().map(|r| r.name.clone()).collect(),
            _ => Vec::new(),
        });
    form.cfg
        .objects
        .iter()
        .filter(|x| {
            let word = match x.kind {
                MdKind::Catalog => "Справочник",
                MdKind::Document => "Документ",
                MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристик",
                MdKind::ExchangePlan => "ПланОбмена",
                MdKind::ChartOfAccounts => "ПланСчетов",
                MdKind::BusinessProcess => "БизнесПроцесс",
                MdKind::Task => "Задача",
                MdKind::ChartOfCalculationTypes => "ПланВидовРасчета",
                _ => return false,
            };
            rest.ends_with(&format!("{word}{}", x.name))
                && matches!(x.prop("BasedOn"), Some(Value::RefList(l))
                if match (&journal_docs, &owner_ref) {
                    (Some(docs), _) => l.iter().any(|r| docs.contains(&r.name)),
                    (None, Some(o)) => l.iter().any(|r| &r.name == o),
                    (None, None) => !l.is_empty(),
                })
        })
        .max_by_key(|x| x.name.chars().count())
        .map(|x| {
            let idx = match x.kind {
                MdKind::Catalog | MdKind::ChartOfCharacteristicTypes | MdKind::ChartOfAccounts => 3,
                _ => 2,
            };
            format!("{idx}:{}", x.id)
        })
}

fn named_command(form: &Form, name: &str) -> Option<String> {
    let mut p = name.split('.');
    let (kind, object, word, command) = (p.next()?, p.next()?, p.next()?, p.next()?);
    if word != "Команда" || p.next().is_some() {
        return None;
    }
    let kind = match kind {
        "Документ" => MdKind::Document,
        "Справочник" => MdKind::Catalog,
        _ => return None,
    };
    let o = form
        .cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == object)?;
    o.children
        .iter()
        .find(|c| c.tag == ChildTag::Command && c.name == command)
        .map(|c| format!("0:{}", c.id))
}

fn user_hidden_in(desc: Option<&DescIndex<'_>>, name: &str) -> bool {
    desc.and_then(|d| d.by_name.get(name)).is_some_and(|nodes| {
        nodes
            .iter()
            .filter_map(|n| n.children().find(|c| c.tag_name().name() == "UserVisible"))
            .any(|u| {
                u.children()
                    .any(|c| c.tag_name().name() == "Common" && c.text() == Some("false"))
            })
    })
}

fn desc_prop(desc: Option<&DescIndex<'_>>, name: &str, prop: &str) -> Option<String> {
    desc?
        .by_name
        .get(name)?
        .iter()
        .find_map(|n| n.children().find(|c| c.tag_name().name() == prop))
        .and_then(|c| c.text())
        .map(str::to_string)
}

fn desc_attr(desc: Option<&DescIndex<'_>>, name: &str, attr: &str) -> Option<String> {
    desc?
        .by_name
        .get(name)?
        .iter()
        .find(|n| n.attribute("id").is_some())
        .and_then(|n| n.attribute(attr))
        .map(str::to_string)
}

fn own_look(elem: &str, b: Node, name: &str) -> Result<String, String> {
    let mut out = elem.to_string();
    let open_end = |s: &str| s.find('>').unwrap_or(s.len());
    let place = match b.attribute("org") {
        Some("AutoGenerated") => None,
        _ => b.attribute("locationInCommandBar"),
    };
    match place {
        None if b.attribute("org").is_none()
            && b.parent().is_some_and(|p| {
                p.attribute("kind") == Some("ButtonGroup")
                    && lf(p, "buttonsData")
                        .and_then(|d| lf(d, "repres"))
                        .and_then(|r| r.text())
                        == Some("Compact")
            })
            && out[..open_end(&out)]
                .contains("locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"")
            && !out[..open_end(&out)].contains(" sticky=") =>
        {
            let at = open_end(&out);
            out.insert_str(at, " sticky=\"true\"");
        }
        None => {}
        Some("InCommandBarAndInAdditionalSubmenu") => {
            let right = out[..open_end(&out)].contains(" right=\"true\"");
            let moved = !right
                && b.ancestors()
                    .any(|a| a.has_tag_name((NS_LF, "autoCommandBar")));
            out = out.replacen(" important=\"false\"", "", 1).replacen(
                "locationInCommandBar=\"InAdditionalSubmenu\"",
                "locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"",
                1,
            );
            if moved && !out[..open_end(&out)].contains(" sticky=") {
                let at = open_end(&out);
                out.insert_str(at, " sticky=\"true\"");
            }
        }
        Some("InAdditionalSubmenu") => {
            out = out.replacen(
                "locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"",
                "locationInCommandBar=\"InAdditionalSubmenu\"",
                1,
            );
            if !out[..open_end(&out)].contains(" important=") {
                out = out.replacen(
                    "xsi:type=\"hlfl:Command\"",
                    "xsi:type=\"hlfl:Command\" important=\"false\"",
                    1,
                );
            }
        }
        Some("InCommandBar") => {
            let head = &out[..open_end(&out)];
            if let Some(old) = attr_of(head, "locationInCommandBar").map(str::to_string)
                && old != "InCommandBar"
            {
                out = out.replacen(
                    &format!(" locationInCommandBar=\"{old}\""),
                    " locationInCommandBar=\"InCommandBar\"",
                    1,
                );
            }
            out = out.replacen(" important=\"false\"", "", 1);
        }
        Some(l) => return Err(format!("the layout of the button {name} in the place {l}")),
    }
    if b.attribute("repres") == Some("PictureAndText") {
        let head = &out[..open_end(&out)];
        if let Some(old) = attr_of(head, "repres").map(str::to_string) {
            out = out.replacen(&format!(" repres=\"{old}\""), "", 1);
        }
    } else if let Some(r) = b.attribute("repres") {
        if !matches!(r, "Picture" | "Text") {
            return Err(format!(
                "the layout of the button {name} of the representation {r}"
            ));
        }
        let head = &out[..open_end(&out)];
        out = match attr_of(head, "repres") {
            Some(old) => out.replacen(
                &format!(" repres=\"{old}\""),
                &format!(" repres=\"{r}\""),
                1,
            ),
            None => out.replacen(
                " locationInCommandBar=",
                &format!(" repres=\"{r}\" locationInCommandBar="),
                1,
            ),
        };
    }
    if let Some(t) = lf(b, "title").and_then(|t| t.text())
        && let (Some(a), Some(z)) = (out.find("<hlfl:title>"), out.find("</hlfl:title>"))
    {
        out.replace_range(a + "<hlfl:title>".len()..z, &esc(t));
    }
    if !out.contains("<hlfl:pic ")
        && let Some(pic) = lf(b, "pic").map(|p| {
            own_picture(b).unwrap_or_else(|| {
                p.document().input_text()[p.range()]
                    .replacen("<lf:pic", "<hlfl:pic", 1)
                    .replace("</lf:pic>", "</hlfl:pic>")
            })
        })
    {
        let at = ["<hlfl:txtClr", "<hlfl:bkClr", "<hlfl:brdClr", "<hlfl:e "]
            .iter()
            .filter_map(|t| out.find(t))
            .min()
            .ok_or_else(|| format!("the layout of the button {name} with a picture"))?;
        out.insert_str(at, &pic);
    }
    if let Some(v) = b.attribute("shapeRepres").filter(|v| *v != "None") {
        let at = open_end(&out);
        out.insert_str(at, &format!(" shapeRepres=\"{}\"", esc(v)));
    }
    Ok(out)
}

fn ru(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::LStr(l)) => {
            l.0.iter()
                .find(|(lang, t)| lang == "ru" && !t.is_empty())
                .map(|(_, t)| t.as_str())
        }
        _ => None,
    }
}

fn unset(v: Option<&Value>) -> bool {
    match v {
        None => true,
        Some(Value::Text(t)) => t.is_empty(),
        Some(Value::LStr(l)) => l.0.iter().all(|(_, s)| s.is_empty()),
        Some(Value::Xml(x)) => x.children.is_empty() && x.text.as_deref().unwrap_or("").is_empty(),
        _ => false,
    }
}

fn command_picture(v: Option<&Value>) -> Option<String> {
    let Some(Value::Xml(x)) = v else {
        return None;
    };
    let child = |n: &str| {
        x.children
            .iter()
            .find(|c| c.name.rsplit(':').next() == Some(n))
            .and_then(|c| c.text.as_deref())
            .map(str::trim)
    };
    let r = child("Ref")?;
    let name = r
        .strip_prefix("CommonPicture.")
        .or_else(|| r.strip_prefix("StdPicture."))?;
    Some(format!(
        "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{} ref=\"d5p1:{}\"/>",
        if child("LoadTransparent") == Some("false") {
            " t=\"false\""
        } else {
            ""
        },
        esc(name)
    ))
}

fn config_command(
    form: &Form,
    b: Node,
    command: &str,
    name: &str,
    in_bar: bool,
) -> Result<String, String> {
    let refuse = || format!("the layout of the button {name} (command {command})");
    let (source, uuid) = command.split_once(':').ok_or_else(refuse)?;
    let cats = "<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats>";
    match source {
        "0" => {
            if let Some(o) = form
                .cfg
                .objects
                .iter()
                .find(|o| o.kind != MdKind::CommonCommand && o.id.to_string() == uuid)
            {
                let synonym = o
                    .synonym
                    .0
                    .iter()
                    .find(|(l, t)| l == "ru" && !t.is_empty())
                    .map_or(o.name.as_str(), |(_, t)| t.as_str());
                let list = ru(o.prop("ListPresentation")).unwrap_or(synonym);
                return Ok(format!(
                    "<hlfl:elem xsi:type=\"hlfl:Command\"{} locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
<hlfl:tooltip>{l}</hlfl:tooltip>{}<hlfl:e formItem=\"{}\"><hlfl:title>{l}</hlfl:title>{cats}</hlfl:e></hlfl:elem>",
                    if in_bar { " repres=\"Text\"" } else { "" },
                    colors(b),
                    esc(name),
                    l = esc(list)
                ));
            }
            let (cmd_name, cmd_synonym, pic_prop, rep_prop, tip_prop) = if let Some(cc) = form
                .cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::CommonCommand && o.id.to_string() == uuid)
            {
                (
                    cc.name.as_str(),
                    &cc.synonym,
                    cc.prop("Picture"),
                    cc.prop("Representation"),
                    cc.prop("ToolTip"),
                )
            } else {
                let c = form
                    .cfg
                    .objects
                    .iter()
                    .flat_map(|o| o.children.iter())
                    .find(|c| c.tag == ChildTag::Command && c.id.to_string() == uuid)
                    .ok_or_else(refuse)?;
                (
                    c.name.as_str(),
                    &c.synonym,
                    c.prop("Picture"),
                    c.prop("Representation"),
                    c.prop("ToolTip"),
                )
            };
            let picture = if unset(pic_prop) {
                None
            } else {
                Some(command_picture(pic_prop).ok_or_else(refuse)?)
            };
            let representation = match rep_prop {
                Some(Value::Text(r)) => r.as_str(),
                _ => "Auto",
            };
            let eff_rep = match representation {
                "" | "Auto" => {
                    if in_bar {
                        "Picture"
                    } else {
                        "TextPicture"
                    }
                }
                "Text" => "Text",
                "Picture" => "Picture",
                "PictureAndText" | "TextPicture" => "TextPicture",
                _ => return Err(refuse()),
            };
            let eff_rep = if eff_rep == "Picture" && picture.is_none() {
                "Text"
            } else {
                eff_rep
            };
            let repres = match eff_rep {
                "Picture" => " repres=\"Picture\"",
                "Text" => " repres=\"Text\"",
                _ => "",
            };
            let tooltip = match tip_prop {
                Some(Value::LStr(l)) => {
                    l.0.iter()
                        .find(|(lang, t)| lang == "ru" && !t.is_empty())
                        .map(|(_, t)| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
                }
                v if unset(v) => None,
                _ => return Err(refuse()),
            };
            let title = cmd_synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.trim().is_empty())
                .map_or(cmd_name, |(_, t)| t.as_str());
            let loc = if super::session::window_interface(form.cfg) == "Версия8_5" {
                "InCommandBar"
            } else {
                "InCommandBarAndInAdditionalSubmenu"
            };
            Ok(format!(
                "<hlfl:elem xsi:type=\"hlfl:Command\"{repres} locationInCommandBar=\"{loc}\">{}{}{}\
<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>{cats}</hlfl:e></hlfl:elem>",
                tooltip.unwrap_or_default(),
                picture.unwrap_or_default(),
                colors(b),
                esc(name),
                esc(title)
            ))
        }
        "2" | "3" if !in_bar => {
            let o = form
                .cfg
                .objects
                .iter()
                .find(|o| o.id.to_string() == uuid)
                .ok_or_else(refuse)?;
            let synonym = o
                .synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or(o.name.as_str(), |(_, t)| t.as_str());
            let object = ru(o.prop("ObjectPresentation")).unwrap_or(synonym);
            let extended = ru(o.prop("ExtendedObjectPresentation")).unwrap_or(object);
            Ok(format!(
                "<hlfl:elem xsi:type=\"hlfl:Command\" locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
<hlfl:tooltip>{}</hlfl:tooltip><hlfl:e formItem=\"{}\"><hlfl:title>{}: создать на основании</hlfl:title>{cats}</hlfl:e>\
</hlfl:elem>",
                esc(extended),
                esc(name),
                esc(object)
            ))
        }
        _ => Err(refuse()),
    }
}

pub(crate) fn layouter(elements: &str, form: &Form) -> Result<String, String> {
    layouter_with_rights(elements, form, &super::rights::FormRights::default())
}

pub(crate) fn layouter_with_rights(
    elements: &str,
    form: &Form,
    rights: &super::rights::FormRights,
) -> Result<String, String> {
    let desc = form_description(form);
    let out = layout_with_desc(elements, form, desc.as_deref(), rights)?;
    Ok(hidden_fields(elements, out))
}

fn hidden_fields(elements: &str, layout: String) -> String {
    let Ok(doc) = Document::parse(elements.trim_start_matches('\u{feff}')) else {
        return layout;
    };
    let off: Vec<(String, &'static str)> = doc
        .descendants()
        .filter(|n| {
            (n.has_tag_name((NS_LF, "field"))
                || n.has_tag_name((NS_LF, "table"))
                || n.has_tag_name((NS_LF, "button")))
                && n.attribute("visible") == Some("false")
        })
        .filter_map(|n| n.attribute("name"))
        .map(|n| (n.to_string(), "visible"))
        .collect();
    if off.is_empty() {
        return layout;
    }
    let pre = opening_pre(&layout, &off);
    let outer: Vec<String> = doc
        .descendants()
        .filter(|n| n.has_tag_name((NS_LF, "table")) && n.attribute("visible") == Some("false"))
        .filter_map(|n| n.attribute("name"))
        .flat_map(|n| {
            ["richGroup", "group"].map(|p| format!("<hlfl:item name=\"{}#{p}\">", esc(n)))
        })
        .collect();
    let both = " visible=\"false\" groupVisible=\"false\"";
    let pre = outer
        .iter()
        .fold(pre, |pre, head| match pre.find(head.as_str()) {
            Some(at) => {
                let end = pre[at..].find("</hlfl:item>").map_or(pre.len(), |e| at + e);
                let part = &pre[at..end];
                let part = if part.contains(both) {
                    part.to_string()
                } else if part.contains(" visible=\"false\"") {
                    part.replacen(" visible=\"false\"", both, 1)
                } else {
                    part.replacen(" groupVisible=\"false\"", both, 1)
                };
                format!("{}{part}{}", &pre[..at], &pre[end..])
            }
            None => pre,
        });
    let wrapped = format!(
        "<r xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{pre}</r>"
    );
    let Ok(changes) = Document::parse(&wrapped) else {
        return layout;
    };
    let mut out = layout;
    for item in changes.root_element().children().filter(|c| c.is_element()) {
        let Some(name) = item.attribute("name") else {
            continue;
        };
        let Some(e) = item.descendants().find(|d| d.tag_name().name() == "e") else {
            continue;
        };
        let head = format!("<hlfl:item name=\"{}\" create=\"true\">", esc(name));
        let Some(at) = out.find(&head) else {
            continue;
        };
        let end = out[at..].find("</hlfl:item>").map_or(out.len(), |e| at + e);
        let Some(e_at) = out[at..end]
            .match_indices("<hlfl:e")
            .map(|(e, _)| at + e + "<hlfl:e".len())
            .find(|&e| matches!(out.as_bytes().get(e), Some(b' ' | b'>' | b'/')))
        else {
            continue;
        };
        let tag_end = out[e_at..].find(['>', '/']).map_or(out.len(), |t| e_at + t);
        let attrs: String = e
            .attributes()
            .filter(|a| !out[e_at..tag_end].contains(&format!(" {}=\"", a.name())))
            .map(|a| format!(" {}=\"{}\"", a.name(), esc(a.value())))
            .collect();
        let insert = match out[e_at..tag_end].find(" formItem=\"") {
            Some(f) => {
                let v = e_at + f + " formItem=\"".len();
                out[v..].find('"').map_or(tag_end, |q| v + q + 1)
            }
            None => e_at,
        };
        out.insert_str(insert, &attrs);
    }
    out
}

#[cfg_attr(not(test), allow(dead_code))]
fn layout(elements: &str, form: &Form, desc: Option<String>) -> Result<String, String> {
    layout_with_desc(
        elements,
        form,
        desc.as_deref(),
        &super::rights::FormRights::default(),
    )
}

fn layout_with_desc(
    elements: &str,
    form: &Form,
    desc: Option<&str>,
    rights: &super::rights::FormRights,
) -> Result<String, String> {
    let doc = Document::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the items of the form: {e}"))?;
    let desc_doc = desc.and_then(|d| Document::parse(d.trim_start_matches('\u{feff}')).ok());
    let desc_index = desc_doc.as_ref().map(DescIndex::new);
    let root = doc.root_element();
    let list_form = root
        .descendants()
        .any(|n| n.has_tag_name((NS_LF, "table")) && is_list_table(n));
    let mut o = Out {
        xml: String::new(),
        pictures: Vec::new(),
        command_pictures: Vec::new(),
        desc: desc_index.as_ref(),
        common: form.pictures.clone(),
        tri: Vec::new(),
        platform: super::pform::is_platform_like(form.cfg, form.id),
        storage: storage_form(form.cfg, form.id),
        readonly: rights.readonly_items.clone(),
        user_shown: rights.user_shown_items.clone(),
    };
    let no_conversations = no_conversations(o.desc, list_form)?;
    let bar_place = root.attribute("commandBarLocation").or_else(|| {
        o.platform
            .then_some(desc_doc.as_ref())
            .flatten()
            .and_then(|d| {
                d.root_element()
                    .children()
                    .find(|n| n.tag_name().name() == "CommandBarLocation")
            })
            .and_then(|n| n.text())
    });
    let barless = bar_place == Some("None");
    let own_title = (root.attribute("autoTitle") == Some("false") || o.platform)
        .then(|| lf(root, "title").and_then(|t| t.text()).map(str::to_string))
        .flatten();
    let barless_scroll = barless
        && root.attribute("scrollMode").is_none()
        && (o.platform
            || o.storage
            || !root.descendants().any(|n| {
                n.has_tag_name((NS_LF, "table"))
                    || matches!(
                        n.attribute("kind"),
                        Some("ChartField" | "SpreadsheetDocumentField")
                    )
            }));
    let form_spacing = root
        .attribute("verticalSpacing")
        .map(|s| format!(" verticalSpacing=\"{}\"", esc(s)))
        .unwrap_or_default();
    o.item(
        "",
        None,
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Form\"{}{}{}>{}</hlfl:elem>",
            root.attribute("width")
                .map(|w| format!(" width=\"{}\"", esc(w)))
                .unwrap_or_default()
                + &root
                    .attribute("height")
                    .map(|h| format!(" height=\"{}\"", esc(h)))
                    .unwrap_or_default()
                + &root
                    .attribute("enterKeyBehavior")
                    .map(|e| format!(" enter=\"{}\"", esc(e)))
                    .unwrap_or_default(),
            if barless_scroll {
                " verScroll=\"use\""
            } else {
                ""
            },
            if no_conversations {
                " convRepr=\"DontShow\""
            } else {
                ""
            },
            match (barless, own_title.as_deref()) {
                (true, t) => format!(
                    "<hlfl:e>{}<hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e><hlfl:fg grouping=\"Vertical\"{form_spacing} \
vAlign=\"Auto\"/>",
                    t.map(|t| format!("<hlfl:title>{}</hlfl:title>", esc(t)))
                        .unwrap_or_default()
                ),
                (false, Some(t)) => format!(
                    "<hlfl:e><hlfl:title>{}</hlfl:title></hlfl:e><hlfl:fg grouping=\"Vertical\"{form_spacing}/>",
                    esc(t)
                ),
                (false, None) => format!("<hlfl:fg grouping=\"Vertical\"{form_spacing}/>"),
            }
        ),
    );
    navigator(&mut o, root, form)?;
    if barless {
        let taxi = super::session::window_interface(form.cfg) != "Версия8_5";
        if !o.storage
            && !o.platform
            && root.children().any(|n| {
                n.has_tag_name((NS_LF, "table"))
                    && !(is_collection_table(n)
                        && n.attribute("commandBarLocation") == Some("None")
                        && n.attribute("searchStringLocation") == Some("None"))
                    && !(taxi && is_dynamic_list_table(n) && form_group_bar(n).is_some())
            })
        {
            return Err("the layout of a form without its command bar with a table".to_string());
        }
        if o.platform {
            note_bar_pictures(&mut o, root);
        }
        items(&mut o, root, "", form)?;
        return finish(o);
    }
    let tables: Vec<Node> = root
        .children()
        .filter(|n| n.has_tag_name((NS_LF, "table")))
        .collect();
    let bottom_bar = bar_place == Some("Bottom");
    if let Some(bar) = root
        .children()
        .find(|n| n.has_tag_name((NS_LF, "autoCommandBar")))
        .filter(|_| !bottom_bar)
    {
        let name = bar.attribute("name").unwrap_or_default();
        o.item(
            name,
            Some(""),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:CommandBar\" secCB=\"false\" loc=\"FormTop\"><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
                esc(name)
            ),
        );
        let (right, left): (Vec<Node>, Vec<Node>) = bar
            .children()
            .filter(|n| n.is_element())
            .partition(|b| is_right(*b));
        let mut bar_variants: Vec<&str> = form.bar_variants().to_vec();
        if tables
            .iter()
            .any(|t| t.attribute("commandBarLocation") == Some("None") && search_nowhere(*t))
        {
            bar_variants.insert(0, "nowhere");
        }
        for b in left {
            button(&mut o, b, name, Place::Bar, form, false, &bar_variants)?;
        }
        for t in &tables {
            search_in_bar(&mut o, name, *t, form)?;
        }
        for b in right {
            button(&mut o, b, name, Place::Bar, form, false, &bar_variants)?;
        }
    }
    let has_stretch = tables
        .iter()
        .any(|t| is_list_table(*t) || t.attribute("rowsCount").is_some())
        || root
            .children()
            .any(|n| n.attribute("kind") == Some("SpreadsheetDocumentField"));
    let scroll = if has_stretch || root.attribute("scrollMode").is_some() {
        "<hlfl:elem xsi:type=\"hlfl:Panel\">"
    } else {
        "<hlfl:elem xsi:type=\"hlfl:Panel\" verScroll=\"use\">"
    };
    o.item(
        "$scrl",
        Some(""),
        &format!(
            "{scroll}<hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Any\"/>\
<hlfl:fg grouping=\"Vertical\"{form_spacing} vAlign=\"Auto\"/></hlfl:elem>"
        ),
    );
    if o.platform && bottom_bar {
        note_bar_pictures(&mut o, root);
    }
    items(&mut o, root, "$scrl", form)?;
    if bottom_bar
        && let Some(bar) = root
            .children()
            .find(|n| n.has_tag_name((NS_LF, "autoCommandBar")))
    {
        let name = bar.attribute("name").unwrap_or_default();
        let align = lf(bar, "autoMenuData")
            .and_then(|d| d.attribute("hAlign"))
            .map(|a| format!(" hAlign=\"{}\"", esc(a)))
            .unwrap_or_default();
        o.item(
            name,
            Some(""),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:CommandBar\"{align} secCB=\"false\" loc=\"FormBottom\"><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
                esc(name)
            ),
        );
        let (right, left): (Vec<Node>, Vec<Node>) = bar
            .children()
            .filter(|n| n.is_element() && !n.has_tag_name((NS_LF, "autoMenuData")))
            .partition(|b| is_right(*b));
        let variants = if form.report_sysform() {
            form.bar_variants()
        } else {
            &[]
        };
        for b in left.into_iter().chain(right) {
            button(&mut o, b, name, Place::Bar, form, false, variants)?;
        }
    }
    finish(o)
}

fn note_bar_pictures(o: &mut Out, root: Node) {
    let Some(bar) = root
        .children()
        .find(|n| n.has_tag_name((NS_LF, "autoCommandBar")))
    else {
        return;
    };
    for b in bar.children().filter(|n| {
        n.has_tag_name((NS_LF, "button")) && n.attribute("org") != Some("AutoGenerated")
    }) {
        if let Some(elem) = command_of(b).and_then(|u| command_elem(u, Place::Bar, &[])) {
            o.note_pictures(elem);
        }
    }
}

fn finish(o: Out) -> Result<String, String> {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    if !o.pictures.is_empty() {
        out.push_str("<picmnf>");
        let platform_std = |u: &String| {
            u.strip_prefix("std-t:")
                .is_some_and(|n| !o.platform || !o.common.contains_key(n))
                || u.strip_prefix("std:").is_some_and(|_| !o.platform)
        };
        let others: Vec<String> = o
            .pictures
            .iter()
            .filter(|u| !platform_std(u))
            .cloned()
            .collect();
        let mut tail: Vec<(usize, String)> = o
            .pictures
            .iter()
            .filter(|u| platform_std(u))
            .map(|u| {
                let name = u
                    .strip_prefix("std-t:")
                    .or_else(|| u.strip_prefix("std:"))
                    .unwrap_or(u);
                let at = o.xml.find(&format!(":{name}\"/>")).unwrap_or(usize::MAX);
                (at, u.clone())
            })
            .collect();
        tail.sort();
        let head = if others.len() <= 8 { 0 } else { 9 };
        let (first, rest) = others.split_at(head);
        let mut first = first.to_vec();
        if o.platform && !o.command_pictures.is_empty() {
            let mut commands = o.command_pictures.clone();
            commands.sort_by(|a, b| a.0.cmp(&b.0));
            let of_command = |k: &String| commands.iter().any(|(_, c)| c == k);
            let moved: Vec<String> = commands
                .iter()
                .map(|(_, k)| k.clone())
                .filter(|k| first.contains(k))
                .collect();
            first.retain(|k| !of_command(k));
            first.extend(moved);
        }
        for url in rest
            .iter()
            .rev()
            .chain(first.iter())
            .chain(tail.iter().map(|(_, u)| u))
        {
            let named = url
                .strip_prefix("std:")
                .map(|n| (n, ""))
                .or_else(|| url.strip_prefix("std-t:").map(|n| (n, " t=\"false\"")));
            if let Some((name, opaque)) = named
                && let Some(variants) = o.common.get(name)
            {
                out.push_str(&format!(
                    "<manifest><pic xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui\"{opaque} ref=\"d4p1:{}\"/><extended>false</extended>\
{variants}</manifest>",
                    esc(name)
                ));
                continue;
            }
            let own = url
                .strip_prefix("t:")
                .map_or((url.as_str(), ""), |u| (u, " t=\"false\""));
            if own.0.starts_with("e1cib/formpict?") {
                let variants = form_picture(own.0)
                    .ok_or_else(|| format!("the manifest of the picture {url}"))?;
                out.push_str(&format!(
                    "<manifest><pic{} url=\"{}\"/><extended>false</extended>{variants}</manifest>",
                    own.1, own.0
                ));
                continue;
            }
            if let Some(name) = own.0.strip_prefix("std-t:")
                && picture_manifest(own.0).is_none()
            {
                let m = picture_manifest(&format!("std:{name}"))
                    .ok_or_else(|| format!("the manifest of the picture {url}"))?;
                out.push_str(&m.replacen(
                    "<pic xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui\" ref=",
                    "<pic xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=",
                    1,
                ));
                continue;
            }
            let m = picture_manifest(own.0)
                .ok_or_else(|| format!("the manifest of the picture {url}"))?;
            if own.1.is_empty() {
                out.push_str(m);
            } else {
                out.push_str(&m.replacen("<pic url=", &format!("<pic{} url=", own.1), 1));
            }
        }
        out.push_str("</picmnf>");
    }
    out.push_str("<hippo full=\"true\">");
    out.push_str(&o.xml);
    out.push_str("</hippo>");
    if !o.tri.is_empty() {
        out.push_str("<tri>");
        for (base, relative) in &o.tri {
            out.push_str(&format!(
                "<property base=\"{}\"><relative>{}</relative></property>",
                esc(base),
                esc(relative)
            ));
        }
        out.push_str("</tri>");
    }
    out.push_str("</response>");
    Ok(out)
}

fn is_list_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| t.children().any(|c| c.text() == Some("dl:DynamicList")))
}

fn command_of<'a>(b: Node<'a, '_>) -> Option<&'a str> {
    lf(b, "command")?.text()?.split_once(':').map(|(_, u)| u)
}

fn is_bar_search(c: Node) -> bool {
    c.has_tag_name((NS_LF, "searchStringRepresentationRef"))
        || (c.has_tag_name((NS_LF, "addition"))
            && c.attribute("kind") == Some("SearchStringRepresentation"))
}

fn is_right(b: Node) -> bool {
    b.has_tag_name((NS_LF, "button"))
        && command_of(b)
            .and_then(|u| command_elem(u, Place::Bar, &["help"]))
            .is_some_and(|e| e.contains(" right=\"true\""))
}

fn button(
    o: &mut Out,
    b: Node,
    parent: &str,
    place: Place,
    form: &Form,
    in_submenu: bool,
    variants: &[&str],
) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return Ok(());
    }
    match b.tag_name().name() {
        "button" => {
            let based_on = lf(b, "command")
                .is_none()
                .then(|| {
                    based_on_command(form, name)
                        .or_else(|| named_command(form, name))
                        .or_else(|| form_command_by_name(o.desc, name))
                        .or_else(|| described_command(form, o.desc, name))
                })
                .flatten();
            let command = based_on
                .as_deref()
                .unwrap_or_else(|| lf(b, "command").and_then(|c| c.text()).unwrap_or_default());
            let uuid = command
                .split_once(':')
                .map(|(_, u)| u)
                .ok_or_else(|| format!("the layout of the button {name}"))?;
            let in_bar = matches!(place, Place::Bar | Place::TableBar) && !in_submenu;
            let in_group = b.parent().and_then(|p| p.attribute("kind")) == Some("ButtonGroup");
            let with_variant: Vec<&str>;
            let variants = if form.report_variant() {
                with_variant = std::iter::once("variant")
                    .chain(variants.iter().copied())
                    .collect();
                &with_variant[..]
            } else {
                variants
            };
            let found = command_elem(uuid, place, variants).or_else(|| {
                form.report_settings()
                    .then(|| command_elem(uuid, place, &["variant"]))
                    .flatten()
            });
            let elem = match found {
                Some(elem) if in_group => {
                    elem.replace("{item}", &esc(name))
                        .replacen(" right=\"true\"", "", 1)
                }
                Some(elem) => elem.replace("{item}", &esc(name)),
                None if uuid == FORM_COMMAND => {
                    let elem = form_command(o.desc, b, command, name, in_bar, o.platform)?;
                    if o.platform {
                        o.note_command_picture(command, &elem);
                    }
                    elem
                }
                None if uuid == FORM_CREATE_BY_PARAM || uuid == TABLE_CREATE_BY_PARAM => {
                    create_by_param(form, b, name)?
                }
                None => config_command(form, b, command, name, in_bar)?,
            };
            let elem = own_look(&elem, b, name)?;
            let elem = match (b.attribute("tooltipRepres"), elem.find("<hlfl:tooltip>")) {
                (Some("None"), Some(at)) => match elem[at..].find("</hlfl:tooltip>") {
                    Some(z) => format!(
                        "{}{}",
                        &elem[..at],
                        &elem[at + z + "</hlfl:tooltip>".len()..]
                    ),
                    None => elem,
                },
                _ => elem,
            };
            let siblings = b.parent().map_or(0, |p| {
                p.children()
                    .filter(|c| c.has_tag_name((NS_LF, "button")))
                    .count()
            });
            let elem = if in_submenu && siblings > 1 {
                shown_in_list(form, b, uuid, elem)
            } else {
                elem
            };
            let elem = match (
                elem.contains("<hlfl:txtClr") || elem.contains("<hlfl:bkClr"),
                colors(b),
            ) {
                (false, c) if !c.is_empty() => match elem.find("<hlfl:e ") {
                    Some(at) => format!("{}{c}{}", &elem[..at], &elem[at..]),
                    None => elem,
                },
                _ => elem,
            };
            let elem = hyperlink(b, elem);
            let elem = if b.attribute("defButton") == Some("true") && !elem.contains(" defBtn=") {
                elem.replacen(
                    "xsi:type=\"hlfl:Command\"",
                    "xsi:type=\"hlfl:Command\" defBtn=\"true\"",
                    1,
                )
            } else {
                elem
            };
            let e_flags = format!(
                "{}{}",
                if b.attribute("enabled") == Some("false") {
                    " enabled=\"false\""
                } else {
                    ""
                },
                if b.attribute("visible") == Some("false") {
                    " visible=\"false\""
                } else {
                    ""
                }
            );
            let elem = if !e_flags.is_empty() {
                let target = format!("<hlfl:e formItem=\"{}\"", esc(name));
                elem.replacen(&target, &format!("{target}{e_flags}"), 1)
            } else {
                elem
            };
            o.item(name, Some(parent), &elem);
        }
        "group" => {
            let children: Vec<Node> = b
                .children()
                .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
                .collect();
            match b.attribute("kind") {
                Some("ButtonGroup") => {
                    if children.is_empty() {
                        return Ok(());
                    }
                    let sep = format!(
                        "<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                        esc(name)
                    );
                    o.item(&format!("{name}#beginSep"), Some(parent), &sep);
                    for c in children {
                        button(o, c, parent, place, form, in_submenu, variants)?;
                    }
                    o.item(&format!("{name}#endSep"), Some(parent), &sep);
                }
                Some("Popup") => {
                    let visible_children: Vec<Node> = children
                        .iter()
                        .copied()
                        .filter(|c| c.attribute("name").is_none_or(|n| !form.hidden.contains(n)))
                        .collect();
                    if visible_children.is_empty() {
                        return Ok(());
                    }
                    if b.attribute("degeneratable") == Some("true") && visible_children.len() == 1 {
                        return button(
                            o,
                            visible_children[0],
                            parent,
                            place,
                            form,
                            in_submenu,
                            variants,
                        );
                    }
                    let title = lf(b, "title").and_then(|t| t.text()).unwrap_or_default();
                    let pic = lf(b, "subMenuData")
                        .and_then(|d| lf(d, "pic"))
                        .and_then(|p| p.attribute("url"));
                    let repres = match lf(b, "subMenuData").and_then(|d| d.attribute("repres")) {
                        Some("Text") => "",
                        _ => " repres=\"TextPicture\"",
                    };
                    let elem = match pic {
                        Some(pic) => format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\"{repres}><hlfl:pic url=\"{}\"/>\
<hlfl:e formItem=\"{n}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(pic),
                            esc(title),
                            n = esc(name)
                        ),
                        None => format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\">{}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            lf(b, "tooltip")
                                .and_then(|t| t.text())
                                .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
                                .unwrap_or_default(),
                            esc(name),
                            esc(title)
                        ),
                    };
                    o.item(name, Some(parent), &elem);
                    for c in children {
                        button(o, c, name, place, form, true, variants)?;
                    }
                }
                k => return Err(format!("the layout of the group {name} ({k:?})")),
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn created_field(
    created: &str,
    parent: &str,
    cfg: &Configuration,
    id: &str,
) -> Option<(String, String)> {
    let text = format!(
        "<response xmlns:lf=\"{NS_LF}\" xmlns=\"{NS_LF}\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">\
{created}</response>"
    );
    let doc = Document::parse(&text).ok()?;
    let n = doc.root_element().children().find(|c| c.is_element())?;
    let name = n.attribute("name")?.to_string();
    let hidden = BTreeSet::new();
    let pictures = std::collections::BTreeMap::new();
    let form = Form {
        titles: &[],
        hidden: &hidden,
        cfg,
        id,
        pictures: &pictures,
    };
    let mut o = Out {
        xml: String::new(),
        pictures: Vec::new(),
        command_pictures: Vec::new(),
        desc: None,
        common: std::collections::BTreeMap::new(),
        tri: Vec::new(),
        platform: super::pform::is_platform_like(form.cfg, form.id),
        storage: storage_form(form.cfg, form.id),
        readonly: Default::default(),
        user_shown: Default::default(),
    };
    field(&mut o, n, parent, &form).ok()?;
    let mut pre = o.xml;
    let mut later = Vec::new();
    let head = format!("<hlfl:item name=\"{}\" create=\"true\">", esc(&name));
    if let Some(at) = pre.find(&head)
        && let Some(e) = pre[at..].find("<hlfl:elem ").map(|e| at + e)
        && let Some(z) = pre[e..].find('>').map(|z| e + z)
    {
        let mut tag = pre[e..z].to_string();
        for attr in ["inputByStringChoiceDataGetMode", "choice", "choiceHistory"] {
            if let Some(v) = attr_of(&format!(" {tag}"), attr).map(str::to_string) {
                tag = tag.replacen(&format!(" {attr}=\"{v}\""), "", 1);
                later.push(format!(" {attr}=\"{v}\""));
            }
        }
        pre.replace_range(e..z, &tag);
    }
    let kind = attr_of(&pre[pre.find(&head)?..], "xsi:type")
        .unwrap_or("hlfl:TextBox")
        .to_string();
    let post = if later.is_empty() {
        String::new()
    } else {
        format!(
            "<hlfl:item name=\"{}\"><hlfl:elem xsi:type=\"{kind}\"{}/></hlfl:item>",
            esc(&name),
            later.concat()
        )
    };
    Some((pre, post))
}

pub(crate) fn created_items(
    created: &str,
    parent: &str,
    cfg: &Configuration,
    id: &str,
) -> Result<String, String> {
    let text = format!(
        "<response xmlns:lf=\"{NS_LF}\" xmlns=\"{NS_LF}\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">\
<lf:form>{created}</lf:form></response>"
    );
    let doc = Document::parse(&text).map_err(|e| format!("the items the code added: {e}"))?;
    let root = doc
        .root_element()
        .children()
        .find(|c| c.is_element())
        .ok_or("the items the code added: none")?;
    let hidden = BTreeSet::new();
    let pictures = std::collections::BTreeMap::new();
    let form = Form {
        titles: &[],
        hidden: &hidden,
        cfg,
        id,
        pictures: &pictures,
    };
    let mut o = Out {
        xml: String::new(),
        pictures: Vec::new(),
        command_pictures: Vec::new(),
        desc: None,
        common: std::collections::BTreeMap::new(),
        tri: Vec::new(),
        platform: super::pform::is_platform_like(form.cfg, form.id),
        storage: storage_form(form.cfg, form.id),
        readonly: Default::default(),
        user_shown: Default::default(),
    };
    items(&mut o, root, parent, &form)?;
    Ok(o.xml)
}

fn laid_items(part: &str) -> Result<Vec<(String, Option<String>, String)>, String> {
    let wrapped = format!(
        "<p xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{part}</p>"
    );
    let doc = Document::parse(&wrapped).map_err(|e| format!("the layout: {e}"))?;
    let mut out = Vec::new();
    for n in doc.root_element().children().filter(|n| n.is_element()) {
        let name = n
            .attribute("name")
            .ok_or("an item of the layout without a name")?
            .to_string();
        let parent = n
            .children()
            .find(|c| c.tag_name().name() == "parent")
            .and_then(|c| c.text())
            .map(str::to_string);
        out.push((name, parent, wrapped[n.range()].to_string()));
    }
    Ok(out)
}

pub(crate) fn variant_user_settings_layout(
    old: &(String, String),
    new: &(String, String),
) -> Result<String, String> {
    let (pre, post) = user_settings_layout_diff(old, new)?;
    if pre.is_empty() && post.is_empty() {
        return Ok(String::new());
    }
    let post = if post.is_empty() {
        String::new()
    } else {
        format!("<post>{post}</post>")
    };
    Ok(format!("<hippo><key/><pre>{pre}</pre>{post}</hippo>"))
}

pub(crate) fn user_settings_layout_diff(
    old: &(String, String),
    new: &(String, String),
) -> Result<(String, String), String> {
    let (old_pre, new_pre) = (laid_items(&old.0)?, laid_items(&new.0)?);
    let (old_post, new_post) = (laid_items(&old.1)?, laid_items(&new.1)?);
    let find = |items: &[(String, Option<String>, String)], name: &str| {
        items.iter().position(|(n, _, _)| n == name)
    };
    let post_of = |items: &[(String, Option<String>, String)], name: &str| {
        items
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, _, t)| t.clone())
    };
    let mut changed: Vec<&str> = Vec::new();
    for (name, parent, text) in &new_pre {
        if let Some(k) = find(&old_pre, name) {
            let (_, old_parent, old_text) = &old_pre[k];
            if old_text == text && post_of(&old_post, name) == post_of(&new_post, name) {
                continue;
            }
            if old_parent != parent {
                return Err(format!("the item {name} laid out under another parent"));
            }
            changed.push(name);
        }
    }
    let under =
        |items: &[(String, Option<String>, String)], name: &str, roots: &dyn Fn(&str) -> bool| {
            let mut at = Some(name.to_string());
            let mut steps = 0;
            while let Some(n) = at {
                if roots(&n) {
                    return true;
                }
                steps += 1;
                if steps > items.len() {
                    break;
                }
                at = items
                    .iter()
                    .find(|(x, _, _)| *x == n)
                    .and_then(|(_, p, _)| p.clone());
            }
            false
        };
    let is_changed = |n: &str| changed.contains(&n);
    let stays = |name: &str| {
        let owner = name.strip_suffix("КонтекстноеМеню").unwrap_or(name);
        find(&old_pre, name).is_some()
            && !under(&new_pre, name, &is_changed)
            && (owner == name || !under(&new_pre, owner, &is_changed))
    };
    let mut pre = String::new();
    let mut created: Vec<&str> = Vec::new();
    for (k, (name, parent, text)) in new_pre.iter().enumerate() {
        if stays(name) {
            continue;
        }
        if is_changed(name) {
            pre.push_str(&format!(
                "<hlfl:item name=\"{}\" remove=\"true\"/>",
                esc(name)
            ));
        }
        let siblings: Vec<&str> = new_pre
            .iter()
            .filter(|(_, p, _)| parent.is_some() && p == parent)
            .map(|(n, _, _)| n.as_str())
            .collect();
        let at = siblings.iter().position(|n| n == name);
        let placed = parent.is_some()
            && !text.contains(" index=\"")
            && new_pre[k + 1..]
                .iter()
                .any(|(n, p, _)| p == parent && stays(n));
        match (placed, at) {
            (true, Some(i)) => pre.push_str(&text.replacen(
                " create=\"true\"",
                &format!(" create=\"true\" index=\"{i}\""),
                1,
            )),
            _ => pre.push_str(text),
        }
        created.push(name);
    }
    let gone = |n: &str| find(&new_pre, n).is_none();
    for (name, parent, _) in &old_pre {
        let Some(p) = parent else {
            continue;
        };
        if gone(name)
            && !under(&old_pre, p, &|x: &str| {
                find(&old_pre, x).is_some() && (gone(x) || under(&new_pre, x, &is_changed))
            })
        {
            pre.push_str(&format!(
                "<hlfl:item name=\"{}\" remove=\"true\"/>",
                esc(name)
            ));
        }
    }
    let mut post = String::new();
    for (name, _, text) in &new_post {
        if created.contains(&name.as_str())
            || (find(&new_pre, name).is_none()
                && post_of(&old_post, name).as_deref() != Some(text.as_str()))
        {
            post.push_str(text);
        }
    }
    Ok((pre, post))
}

pub(crate) fn created_user_settings_layout(
    elchs: &str,
    elements: &str,
    layout: &str,
) -> Option<(String, String)> {
    let wrapped = format!(
        "<elchs xmlns:lf=\"{NS_LF}\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">{elchs}</elchs>"
    );
    let doc = Document::parse(&wrapped).ok()?;
    let els = Document::parse(elements.trim_start_matches('\u{feff}')).ok()?;
    let changes: Vec<Node> = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .collect();
    let first_root_pid = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("0"))
        .find_map(|c| {
            let pid = c.attribute("pid")?;
            let g = els.descendants().find(|n| {
                n.has_tag_name((NS_LF, "group"))
                    && n.attribute("kind") == Some("UsualGroup")
                    && n.attribute("id") == Some(pid)
            })?;
            let gname = g.attribute("name")?;
            (!layout.contains(&format!("name=\"{}\"", esc(gname)))).then_some((pid, g, gname))
        });
    let (root_pid, root_group, root_name) = first_root_pid?;
    let created: Vec<&str> = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("0"))
        .filter_map(|c| c.attribute("id"))
        .collect();
    if !changes.iter().any(|c| {
        c.attribute("type") == Some("3")
            && c.attribute("id").is_some_and(|id| created.contains(&id))
            && c.children().any(|f| f.has_tag_name((NS_LF, "field")))
    }) {
        return None;
    }

    let mut id_to_name: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    id_to_name.insert(root_pid, root_name);
    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        if let (Some(id), Some(name)) = (c.attribute("id"), c.attribute("name")) {
            id_to_name.insert(id, name);
        }
    }

    let mut pre = String::new();
    let mut post = String::new();

    let root_data = lf(root_group, "usualData");
    let root_grouping = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("3") && c.attribute("id") == Some(root_pid))
        .filter_map(|c| lf(*c, "group").and_then(|g| lf(g, "usualData")))
        .filter_map(|d| d.attribute("grouping"))
        .next_back()
        .or_else(|| root_data.and_then(|d| d.attribute("grouping")))
        .unwrap_or("Vertical");
    let root_repr = match root_data.and_then(|d| d.attribute("repres")) {
        Some("WeakSeparation") => " repr=\"NoneBigTitle\"",
        Some("NormalSeparation") => " repr=\"Margin\"",
        _ => "",
    };
    let root_ver_stretch = if root_group.attribute("verStretch") == Some("false") {
        " verStretch=\"false\""
    } else {
        ""
    };
    let root_through = if !root_repr.is_empty() {
        " throughAlign=\"false\""
    } else {
        ""
    };
    let root_tooltip = lf(root_group, "tooltip")
        .and_then(|t| t.text())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let rn = esc(root_name);
    pre.push_str(&format!(
        "<hlfl:item name=\"{rn}#richGroup\" create=\"true\" index=\"0\"><hlfl:parent>$scrl</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{rn}\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{rn}\" create=\"true\"><hlfl:parent>{rn}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:LogGroup\"{root_repr}{root_ver_stretch}{root_through}>\
<hlfl:fnt xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>\
{root_tooltip}<hlfl:e formItem=\"{rn}\"/><hlfl:fg grouping=\"{}\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>",
        esc(root_grouping)
    ));

    let push_title = |out: &mut String, n_esc: &str, title: &str, wraps: bool| {
        if wraps {
            out.push_str(&format!(
                "<hlfl:item name=\"{n_esc}#title\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>",
                esc(title)
            ));
        } else {
            out.push_str(&format!(
                "<hlfl:item name=\"{n_esc}#title\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>",
                esc(title)
            ));
        }
    };

    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        let (Some(id), Some(name), Some(pid)) =
            (c.attribute("id"), c.attribute("name"), c.attribute("pid"))
        else {
            continue;
        };
        let Some(&parent) = id_to_name.get(pid) else {
            continue;
        };
        let n_esc = esc(name);
        let p_esc = esc(parent);
        let def = changes
            .iter()
            .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
            .filter_map(|x| x.children().find(|ch| ch.is_element()))
            .find(|ch| ch.attribute("kind").is_some());
        let Some(def) = def else {
            continue;
        };
        if def.attribute("userVisible") == Some("false") {
            continue;
        }
        match (def.tag_name().name(), def.attribute("kind")) {
            ("group", Some("UsualGroup")) => {
                let data = lf(def, "usualData");
                let grouping = data
                    .and_then(|d| d.attribute("grouping"))
                    .unwrap_or("Vertical");
                let ver_stretch = if def.attribute("verStretch") == Some("false") {
                    " verStretch=\"false\""
                } else {
                    ""
                };
                let united = if data.and_then(|d| d.attribute("united")) == Some("false") {
                    " throughAlign=\"false\" united=\"false\""
                } else {
                    ""
                };
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:LogGroup\"{ver_stretch}{united}>\
<hlfl:fnt xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>\
<hlfl:e formItem=\"{n_esc}\"/><hlfl:fg grouping=\"{}\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>",
                    esc(grouping)
                ));
            }
            ("field", Some("CheckBoxField")) => {
                let title = lf(def, "title").and_then(|t| t.text()).unwrap_or_default();
                let wraps = title.contains(' ');
                let fe = if wraps {
                    "<hlfl:fe stretch=\"Hor\"/>"
                } else {
                    ""
                };
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\" titlePlcm=\"Left\"><hlfl:e formItem=\"{n_esc}\"/>{fe}</hlfl:elem></hlfl:item>"
                ));
                push_title(&mut pre, &n_esc, title, wraps);
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:CheckBox\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{n_esc}КонтекстноеМеню</hlfl:cm></hlfl:ewcm>\
</hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}КонтекстноеМеню\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:ContextMenu\">\
<hlfl:e formItem=\"{n_esc}КонтекстноеМеню\"/></hlfl:elem></hlfl:item>"
                ));
            }
            ("field", Some("InputField"))
                if lf(def, "tdp").is_some_and(|t| {
                    t.descendants().any(|x| {
                        x.text()
                            .is_some_and(|v| v.ends_with(":DataCompositionComparisonType"))
                    })
                }) =>
            {
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:TextBox\" dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
enableCreateButton=\"false\" buttonsCount=\"1\">\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"6\" maxWidth=\"40\" height=\"1\" minHeight=\"1\"/>\
<hlfl:ewcm><hlfl:cm>{n_esc}КонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}КонтекстноеМеню\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:ContextMenu\">\
<hlfl:e formItem=\"{n_esc}КонтекстноеМеню\"/></hlfl:elem></hlfl:item>"
                ));
                post.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\"><hlfl:elem xsi:type=\"hlfl:TextBox\" choice=\"Items\" choiceHistory=\"false\"/></hlfl:item>"
                ));
            }
            ("field", Some("InputField")) => {
                let title_loc = def.attribute("titleLocation").unwrap_or("Auto");
                let titled = title_loc != "None";
                let plcm = if title_loc == "Left" {
                    " titlePlcm=\"Left\""
                } else {
                    ""
                };
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"{plcm}><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>"
                ));
                if titled {
                    let title = lf(def, "title").and_then(|t| t.text()).unwrap_or_default();
                    push_title(&mut pre, &n_esc, title, title.contains(' '));
                }
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:TextBox\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" enableCreateButton=\"false\" useStdFontForMaxWidthCalculate=\"true\" mobileTextEdit=\"false\">\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"6\" height=\"1\" minHeight=\"1\" stretch=\"Hor\"/>\
<hlfl:ewcm><hlfl:cm>{n_esc}КонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}КонтекстноеМеню\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:ContextMenu\">\
<hlfl:e formItem=\"{n_esc}КонтекстноеМеню\"/></hlfl:elem></hlfl:item>"
                ));
                let auto_mark =
                    lf(def, "inputData").and_then(|d| d.attribute("autoMark")) == Some("true");
                let choice = if lf(def, "inputData").and_then(|d| d.attribute("choice"))
                    == Some("FoldersAndItems")
                {
                    ""
                } else {
                    " choice=\"Items\""
                };
                let post_attrs = if auto_mark {
                    format!(
                        "autoChoice=\"true\" autoMark=\"true\" finalInputByStringChoiceDataGetMode=\"false\"{choice} searchOnInput=\"Check\""
                    )
                } else {
                    format!(
                        "finalInputByStringChoiceDataGetMode=\"false\"{choice} searchOnInput=\"Check\""
                    )
                };
                post.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\"><hlfl:elem xsi:type=\"hlfl:TextBox\" {post_attrs}/></hlfl:item>"
                ));
            }
            _ => {}
        }
    }
    Some((pre, post))
}

pub(crate) fn opening_pre(layout: &str, off: &[(String, &'static str)]) -> String {
    let Ok(doc) = Document::parse(layout.trim_start_matches('\u{feff}')) else {
        return String::new();
    };
    const HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    struct It {
        name: String,
        parent: String,
        kind: String,
        of: String,
    }
    let items: Vec<It> = doc
        .descendants()
        .filter(|n| {
            n.has_tag_name((HL, "item"))
                && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
        })
        .filter_map(|n| {
            let elem = n.children().find(|c| c.has_tag_name((HL, "elem")))?;
            let e = elem.children().find(|c| c.has_tag_name((HL, "e")));
            Some(It {
                name: n.attribute("name")?.to_string(),
                parent: n
                    .children()
                    .find(|c| c.has_tag_name((HL, "parent")))
                    .and_then(|p| p.text())
                    .unwrap_or("")
                    .to_string(),
                kind: elem.attribute((XSI, "type")).unwrap_or("").to_string(),
                of: e
                    .and_then(|e| e.attribute("formItem"))
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect();
    let parent_of = |name: &str| items.iter().find(|i| i.name == name);
    let mut out = String::new();
    for it in &items {
        let mut attrs: Vec<(String, &str)> = Vec::new();
        for (target, word) in off {
            let group = match *word {
                "visible" => "groupVisible",
                _ => "groupEnabled",
            };
            if &it.of == target {
                let outer = parent_of(&it.parent).is_none_or(|p| &p.of != target);
                if outer {
                    attrs.push((word.to_string(), "false"));
                } else if it.kind == "hlfl:LogGroup" {
                    attrs.push((group.to_string(), "false"));
                } else {
                    attrs.push((word.to_string(), "false"));
                    attrs.push((group.to_string(), "false"));
                }
            } else {
                let mut p = parent_of(&it.parent).filter(|_| !it.name.is_empty());
                let mut under = false;
                let mut steps = 0;
                while let Some(x) = p {
                    if &x.of == target {
                        under = true;
                        break;
                    }
                    steps += 1;
                    if x.name.is_empty() || steps > items.len() {
                        break;
                    }
                    p = parent_of(&x.parent);
                }
                if under {
                    attrs.push((group.to_string(), "false"));
                }
            }
        }
        if attrs.is_empty() {
            continue;
        }
        let a: String = attrs.iter().map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
        out.push_str(&format!(
            "<hlfl:item name=\"{}\"><hlfl:elem xsi:type=\"{}\"><hlfl:e{a}/></hlfl:elem></hlfl:item>",
            esc(&it.name),
            esc(&it.kind)
        ));
    }
    out
}

fn hyperlink(b: Node, elem: String) -> String {
    if b.attribute("kind") != Some("CommandBarHyperlink") {
        return elem;
    }
    let open = elem.find('>').unwrap_or(elem.len());
    let mut head = elem[..open].to_string();
    if head.contains(" hyper=\"true\"") {
        return elem;
    }
    let mut rest = elem[open..].to_string();
    for r in [" repres=\"Picture\"", " repres=\"TextPicture\""] {
        head = head.replacen(r, " repres=\"Text\"", 1);
    }
    if !head.contains(" repres=") {
        head = head.replacen(
            "xsi:type=\"hlfl:Command\"",
            "xsi:type=\"hlfl:Command\" repres=\"Text\"",
            1,
        );
    }
    if let Some(at) = head.find(" locationInCommandBar=\"") {
        let from = at + " locationInCommandBar=\"".len();
        let end = from + head[from..].find('"').map_or(0, |e| e + 1);
        head.insert_str(end, " hyper=\"true\"");
    }
    if let Some(a) = rest.find("<hlfl:brdClr")
        && let Some(z) = rest[a..].find("</hlfl:brdClr>")
    {
        rest.replace_range(a..a + z + "</hlfl:brdClr>".len(), "");
    }
    head + &rest
}

fn form_command_by_name(desc: Option<&DescIndex<'_>>, name: &str) -> Option<String> {
    let command = name.strip_prefix("Форма")?;
    let id = desc?.cmd_by_name.get(command)?.attribute("id")?;
    Some(format!("{id}:{FORM_COMMAND}"))
}

fn described_command(form: &Form, desc: Option<&DescIndex<'_>>, name: &str) -> Option<String> {
    let full = desc_prop(desc, name, "CommandName")?;
    let p: Vec<&str> = full.split('.').collect();
    let kind = |k: &str| match k {
        "Catalog" => Some(MdKind::Catalog),
        "Document" => Some(MdKind::Document),
        "Report" => Some(MdKind::Report),
        "DataProcessor" => Some(MdKind::DataProcessor),
        "CommonCommand" => Some(MdKind::CommonCommand),
        _ => None,
    };
    match p.as_slice() {
        ["CommonCommand", n] => form
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonCommand && o.name == *n)
            .map(|o| format!("0:{}", o.id)),
        [k, n, "Command", c] => {
            let k = kind(k)?;
            let o = form
                .cfg
                .objects
                .iter()
                .find(|o| o.kind == k && o.name == *n)?;
            let c = o
                .children
                .iter()
                .find(|x| x.tag == ChildTag::Command && x.name == *c)?;
            Some(format!("0:{}", c.id))
        }
        [k, n, "StandardCommand", "Open" | "OpenList"] => {
            let k = kind(k)?;
            form.cfg
                .objects
                .iter()
                .find(|o| o.kind == k && o.name == *n)
                .map(|o| format!("0:{}", o.id))
        }
        _ => None,
    }
}

const SHOW_IN_LIST: &str = "3a17e914-ec6a-4280-b4df-78914f40522b";

fn shown_in_list(form: &Form, b: Node, uuid: &str, elem: String) -> String {
    if uuid != SHOW_IN_LIST {
        return elem;
    }
    let Some(obj) = lf(b, "commandParam")
        .and_then(|p| p.text())
        .and_then(|id| form.cfg.objects.iter().find(|x| x.id.to_string() == id))
    else {
        return elem;
    };
    let synonym = obj
        .synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map_or(obj.name.as_str(), |(_, t)| t.as_str());
    let title = esc(ru(obj.prop("ListPresentation")).unwrap_or(synonym));
    elem.replacen(
        "<hlfl:tooltip>Показать в списке</hlfl:tooltip>",
        &format!("<hlfl:tooltip>{title}</hlfl:tooltip>"),
        1,
    )
    .replacen(
        "<hlfl:title>Показать в списке</hlfl:title>",
        &format!("<hlfl:title>{title}</hlfl:title>"),
        1,
    )
}

const FORM_CREATE_BY_PARAM: &str = "0ce53bd5-a3c5-43e0-b051-54c835a87be5";

const TABLE_CREATE_BY_PARAM: &str = "b59f3c87-e213-4947-abae-9dbaffaef147";

fn create_by_param(form: &Form, b: Node, name: &str) -> Result<String, String> {
    let refuse = || format!("the layout of the button {name} (command СоздатьПоПараметру)");
    let doc = lf(b, "commandParam")
        .and_then(|p| p.children().find(|c| c.tag_name().name() == "Type"))
        .and_then(|t| t.text())
        .and_then(|t| t.strip_prefix("cfg:DocumentRef."))
        .ok_or_else(refuse)?;
    let o = form
        .cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Document && o.name == doc)
        .ok_or_else(refuse)?;
    let title = o
        .synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map_or(o.name.as_str(), |(_, t)| t.as_str());
    Ok(format!(
        "<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
        esc(name),
        esc(title)
    ))
}

fn header_and_lines(t: Node) -> String {
    let mut out = String::new();
    if t.attribute("showHeader") == Some("false") {
        out.push_str(" showHeader=\"false\"");
    }
    if let Some(v) = t.attribute("verScroll") {
        out.push_str(&format!(" verScroll=\"{}\"", esc(v)));
    }
    if t.attribute("showHorLinesBWA") == Some("false") {
        out.push_str(" horLines=\"false\" horLinesBWD=\"false\"");
    }
    if t.attribute("showVerLinesBWA") == Some("false") {
        out.push_str(" verLinesBWD=\"false\"");
    }
    out
}

fn search_nowhere(t: Node) -> bool {
    if t.attribute("searchStringLocation") != Some("None") {
        return false;
    }
    let id = t.attribute("id").unwrap_or_default();
    !t.document().descendants().any(|a| {
        a.has_tag_name((NS_LF, "addition"))
            && a.attribute("kind") == Some("SearchStringRepresentation")
            && lf(a, "source")
                .and_then(|s| lf(s, "elementId"))
                .and_then(|e| e.text())
                == Some(id)
    })
}

fn search_in_bar(o: &mut Out, bar: &str, t: Node, form: &Form) -> Result<(), String> {
    if t.attribute("commandBarLocation") != Some("None") {
        return Ok(());
    }
    if t.attribute("name").is_some_and(|n| form.hidden.contains(n)) {
        return Ok(());
    }
    search_parts(o, bar, t, form)
}

fn search_parts(o: &mut Out, bar: &str, t: Node, form: &Form) -> Result<(), String> {
    for p in lf_all(t, "predefined") {
        let mut menu: Option<String> = None;
        for c in p.children().filter(|c| c.is_element()) {
            let name = c.attribute("name").unwrap_or_default();
            let nowhere = |a: &str| t.attribute(a) == Some("None");
            match c.tag_name().name() {
                "searchStringRepresentationRef" if nowhere("searchStringLocation") => {}
                "searchControlRef" if nowhere("searchControlLocation") => {}
                "searchStringRepresentationRef" => o.item(
                    &format!("{bar}{name}"),
                    Some(bar),
                    &format!(
                        "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                        esc(name)
                    ),
                ),
                "searchControlRef" => {
                    let m = format!("{bar}{name}");
                    o.item(
                        &m,
                        Some(bar),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"Picture\"><hlfl:pic url=\"v8res://core/_search3.zip\"/>\
<hlfl:e formItem=\"{}\"><hlfl:title>Управление поиском</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
<hlfl:item>SearchControl</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(name)
                        ),
                    );
                    menu = Some(m);
                }
                "button" | "group" => {
                    if let Some(m) = &menu {
                        button(o, c, m, Place::Search, form, true, &[])?;
                    }
                }
                _ => menu = None,
            }
        }
    }
    Ok(())
}

fn table_rich(o: &mut Out, form: &Form, t: Node, name: &str, parent: &str) {
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let title_top = t.attribute("titleLocation") == Some("Top");
    let table_title = title_top
        .then(|| {
            lf(t, "title").and_then(|x| x.text()).or_else(|| {
                (o.platform || o.storage)
                    .then(|| title_of(form, name).ok())
                    .flatten()
            })
        })
        .flatten();
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}><hlfl:e formItem=\"{n_esc}\"/>{}</hlfl:elem>",
            if table_title.is_some() {
                " titlePlcm=\"Top\""
            } else {
                ""
            },
            if table_title.is_some() {
                "<hlfl:fe stretch=\"Hor\"/>"
            } else {
                ""
            }
        ),
    );
    if let Some(title) = table_title {
        let wraps = title.contains(' ');
        let title_cats = if wraps {
            "<hlfl:item>Title</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
        } else {
            "<hlfl:item>Title</hlfl:item></hlfl:cats></hlfl:e>"
        };
        o.item(
            &format!("{name}#title"),
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>{title_cats}</hlfl:elem>",
                esc(title)
            ),
        );
    }
}

fn title_of<'f>(form: &'f Form, name: &str) -> Result<&'f str, String> {
    form.titles
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, t)| t.as_str())
        .ok_or_else(|| format!("the title of the field {name}"))
}

fn context_menu(o: &mut Out, n: Node) {
    for p in lf_all(n, "predefined") {
        for c in p.children().filter(|c| {
            c.has_tag_name((NS_LF, "contextMenuRef")) || c.has_tag_name((NS_LF, "contextMenu"))
        }) {
            let m = c.attribute("name").unwrap_or_default();
            o.item(
                m,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m)
                ),
            );
        }
    }
}

fn context_menu_name<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| {
            c.has_tag_name((NS_LF, "contextMenuRef")) || c.has_tag_name((NS_LF, "contextMenu"))
        })
        .and_then(|c| c.attribute("name"))
}

fn field(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let kind = n.attribute("kind").unwrap_or_default();
    let prop = lf(n, "propName").and_then(|p| p.text()).unwrap_or_default();
    let total = total_number(form, o.desc, n);
    let formatted = formatted_string(n)
        || lf(n, "tdp").is_none()
            && desc_attribute_type(o.desc, n).is_some_and(|t| t.ends_with(":FormattedString"));
    let multi_val = kind == "InputField"
        && lf(n, "inputData")
            .and_then(|d| lf(d, "multipleValueDataPath"))
            .is_some();
    let t = match (field_type(n), total) {
        _ if formatted || multi_val => FieldType::String(0),
        (Ok(t), _) => t,
        (Err(_), Some(q)) => FieldType::Number(q.digits, q.fraction),
        (Err(_), None) if lf(n, "tdp").is_none() && o.platform => FieldType::Any,
        (Err(e), None) => return Err(e),
    };
    let attribute = data_attribute(form, o.desc, n);
    let multi_line =
        attribute.is_some_and(|a| matches!(a.prop("MultiLine"), Some(Value::Bool(true))));
    let title = column_title(form, o.desc, n, name)?;
    let title = title.as_str();
    let wraps = title.contains(' ');
    let n_esc = esc(name);
    let element = match (kind, &t) {
        ("CheckBoxField", FieldType::Boolean) => {
            match lf(n, "checkData").and_then(|d| d.attribute("checkBoxType")) {
                Some("Switcher") => "<hlfl:elem xsi:type=\"hlfl:Switcher\">".to_string(),
                None | Some("Auto") | Some("CheckBox") => {
                    "<hlfl:elem xsi:type=\"hlfl:CheckBox\">".to_string()
                }
                Some(k) => {
                    return Err(format!(
                        "the layout of the check box {name} of the kind {k}"
                    ));
                }
            }
        }
        ("InputField", FieldType::Boolean) => {
            return Err(format!(
                "the layout of an input field of a boolean ({name})"
            ));
        }
        ("InputField", _) => {
            let ref_look = if t == FieldType::Ref {
                ref_attrs(form, o.desc, n, prop.ends_with(".PARENT"))
            } else {
                String::new()
            };
            let number_look: String;
            let composite_look: String;
            let attrs = match &t {
                FieldType::String(_) if multi_val => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" buttonsCount=\"1\""
                }
                FieldType::String(_) if prop.ends_with(".CODE") || prop.ends_with(".NUMBER") => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" warningOnEditMode=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::String(_) if prop.ends_with(".DESCRIPTION") => {
                    "choiceBtnRepresentation=\"ShowInInputField\" autoChoice=\"true\" autoMark=\"true\" quickChoice=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::String(_) => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::Number(..) => {
                    number_look = format!(
                        "{}choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\"{} quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\"",
                        if attribute.is_some_and(|a| matches!(
                            a.prop("MarkNegatives"),
                            Some(Value::Bool(true))
                        )) {
                            "markNegatives=\"true\" "
                        } else {
                            ""
                        },
                        if attribute.is_some_and(checks_filling) {
                            " autoChoice=\"true\" autoMark=\"true\""
                        } else {
                            ""
                        }
                    );
                    number_look.as_str()
                }
                FieldType::Date => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" format=\"DLF=D\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::DateTime if prop.ends_with(".DATE") => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" autoChoice=\"true\" format=\"DLF=DT\" \
autoMark=\"true\" quickChoice=\"true\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::DateTime | FieldType::PeriodBound => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" format=\"DLF=DT\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Ref => ref_look.as_str(),
                FieldType::Enum if composer_type(n) => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Enum => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInDropList\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"true\" buttonsCount=\"1\""
                }
                FieldType::ValueList if n.attribute("org") == Some("AddedFromContext") => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" choice=\"Items\" buttonsCount=\"1\" mobileTextEdit=\"false\""
                }
                FieldType::ValueList => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" clearBtn=\"true\" \
quickChoice=\"auto\" finalQuickChoice=\"false\" choice=\"Items\" enableCreateButton=\"false\" \
buttonsCount=\"2\" mobileTextEdit=\"false\""
                }
                FieldType::TypeDescription => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::StandardPeriod => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Characteristic => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" buttonsCount=\"1\" \
mobileTextEdit=\"false\""
                }
                FieldType::CompositeRef => {
                    let required = prop.ends_with(".OWNER")
                        || attribute.is_some_and(checks_filling)
                        || lf(n, "inputData").and_then(|d| d.attribute("autoMark")) == Some("true");
                    composite_look = format!(
                        "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\"{} quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" enableCreateButton=\"true\" \
choiceHistory=\"true\" buttonsCount=\"1\" mobileTextEdit=\"false\"",
                        if required {
                            " autoChoice=\"true\" autoMark=\"true\""
                        } else {
                            ""
                        }
                    );
                    composite_look.as_str()
                }
                FieldType::RefOrString => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" buttonsCount=\"1\" \
mobileTextEdit=\"false\""
                }
                FieldType::ExchangePlanRef => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"true\" buttonsCount=\"1\" mobileTextEdit=\"false\""
                }
                FieldType::AnyRef if reference_types(form.cfg) > 20 => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" searchOnInput=\"Check\" \
buttonsCount=\"1\" mobileTextEdit=\"false\""
                }
                FieldType::AnyRef => {
                    return Err(format!(
                        "the layout of the input field {name} of a reference of any kind of at most 20 types"
                    ));
                }
                FieldType::Boolean => "",
                FieldType::Any => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" searchOnInput=\"Check\" \
enableCreateButton=\"false\" mobileTextEdit=\"false\""
                }
                FieldType::ComposerField => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" clearBtn=\"true\" \
quickChoice=\"true\" choice=\"Items\" enableCreateButton=\"false\" buttonsCount=\"2\" mobileTextEdit=\"false\""
                }
                FieldType::Picture | FieldType::Time => {
                    return Err(format!(
                        "the layout of the input field {name} of the type {t:?}"
                    ));
                }
            };
            let mut attrs = input_data(n, &t, attrs)?;
            if multi_line
                && !attrs.contains(" multiLine=")
                && n.attribute("readOnly") != Some("true")
            {
                attrs = attrs.replacen(
                    " enableCreateButton=",
                    " multiLine=\"true\" enableCreateButton=",
                    1,
                );
            }
            let password = attribute
                .and_then(|a| a.prop("PasswordMode"))
                .or_else(|| constant_of(form, o.desc, n).and_then(|k| k.prop("PasswordMode")));
            if matches!(password, Some(Value::Bool(true))) {
                attrs = format!("pwd=\"true\" {attrs}");
            }
            if attribute.is_some_and(|a| matches!(a.prop("ExtendedEdit"), Some(Value::Bool(true))))
            {
                attrs = format!("extended=\"true\" {attrs}");
            }
            if let Some(h) = n.attribute("hAlign") {
                attrs = format!("hAlign=\"{}\" {attrs}", esc(h));
            }
            if multi_val
                && !attrs.contains("useStdFontForMaxWidthCalculate=")
                && desc_prop(o.desc, name, "AutoMaxWidth").as_deref() == Some("false")
            {
                attrs = attrs.replacen(
                    " buttonsCount=",
                    " useStdFontForMaxWidthCalculate=\"true\" buttonsCount=",
                    1,
                );
            }
            let pict = lf(n, "inputData")
                .and_then(|d| lf(d, "pict"))
                .and_then(|p| p.attribute("ref"))
                .and_then(|r| r.split_once(':'))
                .map(|(_, r)| {
                    format!(
                        "<hlfl:pict xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" ref=\"d5p1:{}\"/>",
                        esc(r)
                    )
                })
                .unwrap_or_default();
            let own_width = lf(n, "inputData").and_then(|d| d.attribute("width"));
            if let Some(buttons) = own_width.and_then(packed_width).map(|(_, b)| b)
                && !attrs.contains(" buttonsCount=")
            {
                attrs = attrs.replacen(
                    " mobileTextEdit=",
                    &format!(" buttonsCount=\"{buttons}\" mobileTextEdit="),
                    1,
                );
            } else if o.platform
                && !attrs.contains(" useStdFontForWidthCalculate=")
                && own_width.is_some()
            {
                attrs = attrs.replacen(
                    " useStdFontForMaxWidthCalculate=",
                    " useStdFontForWidthCalculate=\"true\" useStdFontForMaxWidthCalculate=",
                    1,
                );
            }
            format!("<hlfl:elem xsi:type=\"hlfl:TextBox\" {attrs}>{pict}")
        }
        ("LabelField", FieldType::Number(..) | FieldType::Ref | FieldType::Boolean)
        | ("LabelField", FieldType::String(_)) => {
            let data = lf(n, "textData");
            let has = |a: &str| data.and_then(|d| d.attribute(a));
            let mut e = String::from("<hlfl:elem xsi:type=\"hlfl:Label\"");
            if let Some(h) = n.attribute("hAlign") {
                e.push_str(&format!(" hAlign=\"{}\"", esc(h)));
            }
            e.push_str(" vAlign=\"Auto\"");
            if formatted {
                e.push_str(" formatted=\"true\"");
            }
            let hyper = o.platform && has("hyper") == Some("true");
            if hyper {
                e.push_str(" hyper=\"true\"");
            }
            if matches!(t, FieldType::String(_)) && has("width").is_some() {
                e.push_str(" useStdFontForWidthCalculate=\"true\"");
            }
            if has("autoMaxWidth") == Some("false") {
                e.push_str(" useStdFontForMaxWidthCalculate=\"true\"");
            }
            e.push('>');
            if let Some(f) = data.and_then(|d| lf(d, "fnt")) {
                let text = &f.document().input_text()[f.range()];
                e.push_str(&text.replacen("<lf:fnt", "<hlfl:fnt", 1));
            }
            if let Some(c) = data.and_then(|d| lf(d, "txtClr")) {
                let style = c
                    .text()
                    .and_then(|v| v.split_once(':'))
                    .map(|(_, s)| s)
                    .unwrap_or("");
                e.push_str(&format!(
                    "<hlfl:txtClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:{}</hlfl:txtClr>",
                    esc(style)
                ));
            }
            for a in data.into_iter().flat_map(|d| d.attributes()) {
                let string = matches!(t, FieldType::String(_));
                let known = match a.name() {
                    "clearEvents" | "horStretch" | "verStretch" | "autoMaxWidth" => true,
                    "width" | "rowsCount" => string,
                    "hyper" => hyper,
                    _ => false,
                };
                if !known {
                    return Err(format!("the layout of the label {name} with {}", a.name()));
                }
            }
            e
        }
        ("LabelField", FieldType::Date | FieldType::DateTime) => {
            if desc_prop(o.desc, name, "Format").is_some() {
                return Err(format!(
                    "the layout of the label {name} of a date with its own format"
                ));
            }
            let data = lf(n, "textData");
            let mut e = String::from("<hlfl:elem xsi:type=\"hlfl:Label\"");
            if let Some(h) = n.attribute("hAlign") {
                e.push_str(&format!(" hAlign=\"{}\"", esc(h)));
            }
            e.push_str(" vAlign=\"Auto\"");
            e.push_str(if matches!(t, FieldType::Date) {
                " format=\"DLF=D\""
            } else {
                " format=\"DLF=DT\""
            });
            if data.and_then(|d| d.attribute("width")).is_some() {
                e.push_str(" useStdFontForWidthCalculate=\"true\"");
            }
            if data.and_then(|d| d.attribute("autoMaxWidth")) == Some("false") {
                e.push_str(" useStdFontForMaxWidthCalculate=\"true\"");
            }
            e.push('>');
            for a in data.into_iter().flat_map(|d| d.attributes()) {
                if !matches!(
                    a.name(),
                    "clearEvents" | "horStretch" | "verStretch" | "autoMaxWidth" | "width"
                ) {
                    return Err(format!("the layout of the label {name} with {}", a.name()));
                }
            }
            e
        }
        ("ProgressBarField", FieldType::Number(..)) => {
            let percent =
                lf(n, "progressBarData").and_then(|d| d.attribute("showPercent")) == Some("true");
            format!(
                "<hlfl:elem xsi:type=\"hlfl:ProgressBar\"{}>",
                if percent { " showPercent=\"true\"" } else { "" }
            )
        }
        ("TrackBarField", FieldType::Number(..)) if o.platform => {
            let mut e = String::from("<hlfl:elem xsi:type=\"hlfl:TrackBar\"");
            for a in lf(n, "trackBarData")
                .into_iter()
                .flat_map(|d| d.attributes())
            {
                let attr = match a.name() {
                    "width" | "height" => continue,
                    "minVal" => "minValue",
                    "maxVal" => "maxValue",
                    "step" => "step",
                    "pageSize" => "page",
                    "markingStep" => "markingStep",
                    "marking" => "marking",
                    other => {
                        return Err(format!("the layout of the track bar {name} with {other}"));
                    }
                };
                e.push_str(&format!(" {attr}=\"{}\"", esc(a.value())));
            }
            e.push('>');
            e
        }
        _ => return Err(format!("the layout of a field {kind} ({name})")),
    };
    let track = lf(n, "trackBarData").filter(|_| kind == "TrackBarField");
    let progress = kind == "ProgressBarField" || track.is_some();
    let min_val = lf(n, "inputData")
        .and_then(|d| lf(d, "minVal"))
        .and_then(|m| {
            let ty = m.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))?;
            let val = m.text()?;
            Some(format!(
                "<hlfl:minValue xsi:type=\"{}\">{}</hlfl:minValue>",
                esc(ty),
                esc(val)
            ))
        })
        .unwrap_or_default();
    let border = lf(n, "inputData").map(colors).unwrap_or_default();
    let tooltip = field_tooltip(form, o.desc, n)
        .or_else(|| {
            n.attribute("tooltipRepres")
                .is_none()
                .then(|| lf(n, "tooltip").and_then(|t| t.text()).map(str::to_string))
                .flatten()
        })
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
        .unwrap_or_default();
    let own_tooltip = if o.platform && kind == "CheckBoxField" {
        ""
    } else {
        tooltip.as_str()
    };
    let element = format!("{element}{min_val}{border}{own_tooltip}");
    let stretch = stretches(&t);
    let input = lf(n, "inputData");
    let text_data = lf(n, "textData");
    let rows_count = input
        .or(text_data)
        .and_then(|d| d.attribute("rowsCount"))
        .or((input.and_then(|d| d.attribute("mlt")) == Some("true")).then_some("2"))
        .or((multi_line && matches!(t, FieldType::String(_))).then_some("3"));
    let ver_fixed = text_data.and_then(|d| d.attribute("verStretch")) == Some("false")
        || (o.platform && rows_count == Some("1"));
    let place = if untitled(o, n) {
        None
    } else {
        Some(match n.attribute("titleLocation") {
            Some("Top") => "Top",
            Some("Left") => "Left",
            Some("Right") => "Right",
            _ => "Auto",
        })
    };
    let tooltip_repres = n
        .attribute("tooltipRepres")
        .filter(|r| *r != "None" && !(*r == "ShowBottom" && lf(n, "tooltip").is_none()));
    let button_tooltip = tooltip_repres.is_some();
    if let Some(r) = tooltip_repres.filter(|r| !matches!(*r, "Button" | "ShowRight")) {
        return Err(format!(
            "the layout of the field {name} with its tooltip {r}"
        ));
    }
    let hor_attr = input.or(text_data).and_then(|d| d.attribute("horStretch"));
    let ctrl_hor = match hor_attr {
        Some("false") => false,
        Some("true") => true,
        _ => stretch,
    };
    let title_hor = place.is_some() && wraps && !composer_type(n);
    let ext_hor = tooltip_repres == Some("ShowRight");
    let group_fe = if rows_count.is_some() && !ver_fixed {
        "<hlfl:fe stretch=\"Any\"/>"
    } else if ctrl_hor || title_hor || ext_hor || progress || rows_count.is_some() {
        "<hlfl:fe stretch=\"Hor\"/>"
    } else {
        ""
    };
    let disabled = n.attribute("enabled") == Some("false");
    let rich_enabled = if disabled { " enabled=\"false\"" } else { "" };
    let child_enabled = if disabled {
        " enabled=\"false\" groupEnabled=\"false\""
    } else {
        ""
    };
    let read_only_attr = if (kind == "InputField" && n.attribute("readOnly") == Some("true"))
        || o.readonly.contains(name)
    {
        " readOnly=\"true\""
    } else if n
        .ancestors()
        .skip(1)
        .any(|a| a.has_tag_name((NS_LF, "group")) && a.attribute("readOnly") == Some("true"))
    {
        " groupReadOnly=\"true\""
    } else {
        ""
    };
    o.item(
        &format!("{name}#richGroup"),
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}{}><hlfl:e formItem=\"{n_esc}\"{rich_enabled}/>{group_fe}</hlfl:elem>",
            place.map(|p| format!(" titlePlcm=\"{p}\"")).unwrap_or_default(),
            if button_tooltip {
                " extTooltipPlcm=\"Right\""
            } else {
                ""
            }
        ),
    );
    match tooltip_repres {
        Some("Button") => ext_tooltip_button(o, n)?,
        Some(_) => ext_tooltip_right(o, n)?,
        None => {}
    }
    let rows = n
        .attribute("titleRowsCount")
        .map(|r| format!(" minTitleRowsCount=\"{}\"", esc(r)))
        .unwrap_or_default();
    let title_cats = if wraps {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
    } else {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item></hlfl:cats></hlfl:e>"
    };
    if place.is_some() {
        o.item(
            &format!("{name}#title"),
            Some(&format!("{name}#richGroup")),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{rows}>{tooltip}<hlfl:e formItem=\"{n_esc}\"{child_enabled}><hlfl:title>{}</hlfl:title><hlfl:cats>{title_cats}</hlfl:elem>",
                esc(title)
            ),
        );
    }
    let skip = if n.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else if prop.ends_with(".CODE")
        || prop.ends_with(".NUMBER")
        || n.attribute("skipOnInput") == Some("true")
        || (o.platform
            && kind == "LabelField"
            && lf(n, "textData").and_then(|d| d.attribute("hyper")) == Some("true"))
    {
        " skip=\"true\""
    } else {
        ""
    };
    let mut cut_to_max = false;
    let fe = match &t {
        FieldType::Boolean if kind != "LabelField" => n
            .attribute("groupHAlign")
            .filter(|_| o.platform)
            .map(|a| format!("<hlfl:fe gridHAlign=\"{}\"/>", esc(a)))
            .unwrap_or_default(),
        _ if track.is_some() => {
            let size =
                |a: &str, d: &str| track.and_then(|t| t.attribute(a)).unwrap_or(d).to_string();
            format!(
                "<hlfl:fe width=\"{}\" minWidth=\"4\" height=\"{}\" minHeight=\"1\" stretch=\"Hor\"/>",
                esc(&size("width", "32")),
                esc(&size("height", "1"))
            )
        }
        _ if progress => {
            "<hlfl:fe width=\"32\" minWidth=\"4\" height=\"1\" minHeight=\"1\" stretch=\"Hor\"/>"
                .to_string()
        }
        _ => {
            let width = match &t {
                FieldType::String(0)
                | FieldType::Ref
                | FieldType::Enum
                | FieldType::ValueList
                | FieldType::TypeDescription
                | FieldType::StandardPeriod
                | FieldType::CompositeRef
                | FieldType::Characteristic
                | FieldType::ExchangePlanRef
                | FieldType::AnyRef
                | FieldType::RefOrString
                | FieldType::Any
                | FieldType::ComposerField => 15,
                FieldType::Picture | FieldType::Time => {
                    return Err(format!("the width of an input field of the type {t:?}"));
                }
                FieldType::String(l) => (*l).min(40),
                FieldType::Number(0, _) => 15,
                FieldType::Number(d, f) if kind == "LabelField" => {
                    let nonneg = number_nonnegative(n)
                        || lf(n, "tdp").is_none() && total.is_some_and(|q| q.nonnegative);
                    (*d).min(40) - u32::from(*f > 0 && nonneg)
                }
                FieldType::Number(d, f) => {
                    (*d).min(40)
                        - u32::from(*f > 0 && (number_nonnegative(n) || !number_choice(*f, input)))
                }
                FieldType::Date => 9,
                FieldType::DateTime | FieldType::PeriodBound => 15,
                FieldType::Boolean => 10,
            };
            let own_width = input
                .or(text_data)
                .and_then(|d| d.attribute("width"))
                .and_then(|w| packed_width(w).map(|(w, _)| w).or_else(|| w.parse().ok()));
            let auto_max = input
                .or(text_data)
                .and_then(|d| d.attribute("autoMaxWidth"))
                != Some("false")
                && !(multi_val
                    && desc_prop(o.desc, name, "AutoMaxWidth").as_deref() == Some("false"));
            let own_max = input
                .and_then(|d| d.attribute("maxWidth"))
                .and_then(|m| m.parse::<u32>().ok())
                .filter(|m| !auto_max && *m > 0);
            let width = match (own_width, own_max) {
                (Some(w), _) => w,
                (None, Some(m)) if m < width => {
                    cut_to_max = true;
                    m
                }
                (None, _) => width,
            };
            let min = match &t {
                FieldType::Number(..) => width.min(6),
                _ if o.platform => width.min(6),
                _ => 6,
            };
            let max = match own_max {
                Some(m) => format!(" maxWidth=\"{m}\""),
                None if !auto_max => String::new(),
                None => " maxWidth=\"40\"".to_string(),
            };
            format!(
                "<hlfl:fe width=\"{width}\" minWidth=\"{min}\"{max} height=\"{}\" minHeight=\"1\"{}/>",
                rows_count.unwrap_or("1"),
                if rows_count.is_some() && !ver_fixed {
                    " stretch=\"Any\""
                } else if rows_count.is_some()
                    || stretch && input.and_then(|d| d.attribute("horStretch")) != Some("false")
                    || o.platform && input.and_then(|d| d.attribute("horStretch")) == Some("true")
                    || lf(n, "textData").and_then(|d| d.attribute("horStretch")) == Some("true")
                {
                    " stretch=\"Hor\""
                } else {
                    ""
                }
            )
        }
    };
    let element = match attr_of(&element, "buttonsCount").map(str::to_string) {
        Some(b) if cut_to_max => element.replacen(&format!(" buttonsCount=\"{b}\""), "", 1),
        _ => element,
    };
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&format!("{name}#richGroup")),
        &format!(
            "{element}<hlfl:e formItem=\"{n_esc}\"{child_enabled}{read_only_attr}{skip}><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
{}</hlfl:cats></hlfl:e>{fe}<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            if kind == "LabelField" {
                "<hlfl:item>AmpersandIsData</hlfl:item>"
            } else {
                ""
            },
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn ext_tooltip_right(o: &mut Out, n: Node) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let text = lf(n, "tooltip").and_then(|t| t.text()).ok_or_else(|| {
        format!("the layout of the field {name} with its tooltip on the right without it")
    })?;
    let tip = lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| c.has_tag_name((NS_LF, "extTooltipRef")))
        .and_then(|c| c.attribute("name"))
        .ok_or_else(|| format!("the layout of the field {name} without its extended tooltip"))?;
    let tip_esc = esc(tip);
    let tip_rich = format!("{tip}#richGroup");
    o.item(
        &tip_rich,
        Some(&format!("{name}#richGroup")),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{tip_esc}\"><hlfl:cats><hlfl:item>ExtTooltip\
</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    o.item(
        tip,
        Some(&tip_rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"Left\" vAlign=\"Auto\"><hlfl:e formItem=\"{tip_esc}\"><hlfl:title>{}\
</hlfl:title><hlfl:cats><hlfl:item>ExtTooltip</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData\
</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe minWidth=\"1\" maxWidth=\"40\" stretch=\"Hor\"/></hlfl:elem>",
            esc(text)
        ),
    );
    Ok(())
}

fn ext_tooltip_button(o: &mut Out, n: Node) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let text = lf(n, "tooltip").and_then(|t| t.text()).ok_or_else(|| {
        format!("the layout of the field {name} with a tooltip button without a tooltip")
    })?;
    let tip = lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| c.has_tag_name((NS_LF, "extTooltipRef")))
        .and_then(|c| c.attribute("name"))
        .ok_or_else(|| format!("the layout of the field {name} without its extended tooltip"))?;
    let (n_esc, t_esc, tip_esc) = (esc(name), esc(text), esc(tip));
    let rich = format!("{name}#richGroup");
    let panel = format!("{name}#extTooltipPnl");
    o.item(
        &format!("{name}#extTooltipBtn"),
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\"><hlfl:pic url=\"v8res://core/tooltip.zip\"/><hlfl:hoverPic \
url=\"v8res://core/tooltiph.zip\"/><hlfl:extTooltip>{t_esc}</hlfl:extTooltip><hlfl:e formItem=\"{n_esc}\" skip=\"true\">\
<hlfl:cats><hlfl:item>ExtTooltip</hlfl:item><hlfl:item>Anchor</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe \
anchorName=\"{n_esc}#extTooltip\"/></hlfl:elem>"
        ),
    );
    o.item(
        &panel,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:SeparatePanel\" apr=\"ExtTooltip\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats>\
<hlfl:item>ExtTooltip</hlfl:item><hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe anchorName=\"{n_esc}#extTooltip\" layerNumber=\"1\"/><hlfl:fg grouping=\"AlwaysHorizontal\" \
horizontalSpacing=\"None\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );
    let tip_rich = format!("{tip}#richGroup");
    o.item(
        &tip_rich,
        Some(&panel),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{tip_esc}\"><hlfl:cats><hlfl:item>ExtTooltip\
</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    o.item(
        tip,
        Some(&tip_rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{tip_esc}\"><hlfl:title>{t_esc}</hlfl:title><hlfl:cats>\
<hlfl:item>ExtTooltip</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe \
stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    o.item(
        &format!("{name}#extTooltipPnlCloseBtn"),
        Some(&panel),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\" pictureSize=\"AutoSizeIgnoreScale\"><hlfl:tooltip>Закрыть\
</hlfl:tooltip><hlfl:pic url=\"v8res://core/CloseMedium.zip\"/><hlfl:hoverPic url=\"v8res://core/CloseMedium_Hover.zip\"/>\
<hlfl:e formItem=\"{n_esc}\" skip=\"true\"><hlfl:cats><hlfl:item>ExtTooltip</hlfl:item><hlfl:item>CloseBtnImage</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe gridHAlign=\"Right\" gridVAlign=\"Top\"/></hlfl:elem>"
        ),
    );
    Ok(())
}

fn ref_attrs(form: &Form, desc: Option<&DescIndex<'_>>, n: Node, parent: bool) -> String {
    let target = lf(n, "tdp")
        .and_then(|t| t.children().find(|c| c.tag_name().name() == "Type"))
        .and_then(|t| t.text())
        .and_then(|t| {
            t.split_once(':')
                .map(|(_, r)| r)
                .unwrap_or(t)
                .strip_prefix("CatalogRef.")
        })
        .and_then(|name| {
            form.cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::Catalog && o.name == name)
        });
    let text = |p: &str| match target.and_then(|o| o.prop(p)) {
        Some(Value::Text(t)) => Some(t.as_str()),
        Some(Value::Bool(true)) => Some("true"),
        Some(Value::Bool(false)) => Some("false"),
        _ => None,
    };
    let quick = text("QuickChoice") == Some("true");
    let background = text("ChoiceDataGetModeOnInputByString") == Some("Background");
    let create = text("CreateOnInput") != Some("DontUse");
    let required = data_object(form, desc, n).is_some_and(|(o, field)| {
        let own = o.children.iter().find(|a| {
            matches!(
                a.tag,
                ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
            ) && bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(&field)
        });
        matches!(own.and_then(|a| a.prop("FillChecking")), Some(Value::Text(t)) if t == "ShowError")
    });
    let mut out = String::from(
        "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInDropList\" openBtn=\"true\"",
    );
    if required {
        out.push_str(" autoChoice=\"true\" autoMark=\"true\"");
    }
    if quick {
        out.push_str(" quickChoice=\"true\"");
    }
    if background {
        out.push_str(" inputByStringChoiceDataGetMode=\"Background\"");
    }
    let choice_val: Option<&str> = if parent {
        Some("Folders")
    } else if let Some(attr) = data_attribute(form, desc, n) {
        match attr.prop("ChoiceFoldersAndItems") {
            Some(Value::Text(t)) if t == "Folders" => Some("Folders"),
            Some(Value::Text(t)) if t == "FoldersAndItems" => None,
            _ => Some("Items"),
        }
    } else if lf(n, "propName")
        .and_then(|p| p.text())
        .is_some_and(|p| p.contains('.'))
        && data_object(form, desc, n).is_some()
    {
        Some("Items")
    } else if super::session::compat_code(form.cfg) < 80314 {
        None
    } else {
        Some("Items")
    };
    if let Some(c) = choice_val {
        out.push_str(&format!(" choice=\"{c}\""));
    }
    out.push_str(&format!(
        " enableCreateButton=\"{create}\" choiceHistory=\"true\" buttonsCount=\"2\"{}",
        if quick {
            ""
        } else {
            " mobileTextEdit=\"false\""
        }
    ));
    out
}

fn more_buttons(attrs: &str) -> String {
    match attr_of(&format!(" {attrs}"), "buttonsCount").and_then(|b| b.parse::<u32>().ok()) {
        Some(b) => attrs.replacen(
            &format!(" buttonsCount=\"{b}\""),
            &format!(" buttonsCount=\"{}\"", b + 1),
            1,
        ),
        None => format!("{attrs} buttonsCount=\"1\""),
    }
}

fn input_data(n: Node, t: &FieldType, attrs: &str) -> Result<String, String> {
    let name = n.attribute("name").unwrap_or_default();
    let Some(d) = lf(n, "inputData") else {
        return Ok(attrs.to_string());
    };
    let mut out = attrs.to_string();
    for a in d.attributes() {
        match (a.name(), a.value()) {
            ("wrap" | "extendedEditMultipleValues" | "clearEvents" | "autofillHint", _) => {}
            ("psw", "false") if matches!(t, FieldType::Any) => {}
            ("dropListBtn", "false") => out = out.replacen("dropListBtn=\"true\" ", "", 1),
            ("choiceListBtn" | "dropListBtn", "true") => {
                if !out.contains("dropListBtn=") {
                    out = out.replacen(
                        "choiceBtnRepresentation=",
                        "dropListBtn=\"true\" choiceBtnRepresentation=",
                        1,
                    );
                    out = more_buttons(&out);
                }
            }
            ("listChoice", "true")
                if matches!(t, FieldType::Number(..)) && !out.contains("dropListBtn=") =>
            {
                out = out.replacen(
                    "choiceBtnRepresentation=\"ShowInInputField\"",
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" listChoiceMode=\"true\"",
                    1,
                );
            }
            ("listChoice", "true")
                if matches!(t, FieldType::String(_)) && !out.contains("dropListBtn=") =>
            {
                out = out.replacen(
                    "choiceBtnRepresentation=\"ShowInInputField\"",
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" listChoiceMode=\"true\"",
                    1,
                );
                out = more_buttons(&out);
            }
            ("listChoice", "true") => {
                let rep = attr_of(&format!(" {out}"), "choiceBtnRepresentation")
                    .ok_or_else(|| format!("the layout of the field {name} with its list choice"))?
                    .to_string();
                out = out.replacen(
                    &format!("choiceBtnRepresentation=\"{rep}\""),
                    &format!("choiceBtnRepresentation=\"{rep}\" listChoiceMode=\"true\""),
                    1,
                );
            }
            ("textEdit", "false") => {
                if let Some(choice) = attr_of(&format!(" {out}"), "choice").map(str::to_string) {
                    out = out.replacen(
                        &format!(" choice=\"{choice}\""),
                        &format!(" choice=\"{choice}\" textEdit=\"false\""),
                        1,
                    );
                } else {
                    out = out.replacen(
                        " enableCreateButton=",
                        " textEdit=\"false\" enableCreateButton=",
                        1,
                    );
                }
            }
            ("choiceBtnRepresentation", v) => {
                let old = attr_of(&format!(" {out}"), "choiceBtnRepresentation")
                    .ok_or_else(|| {
                        format!("the layout of the field {name} without its choice button")
                    })?
                    .to_string();
                out = out.replacen(
                    &format!("choiceBtnRepresentation=\"{old}\""),
                    &format!("choiceBtnRepresentation=\"{}\"", esc(v)),
                    1,
                );
            }
            ("choiceBtn", "true")
                if !matches!(t, FieldType::Number(..)) && !out.contains("choiceBtn=\"true\"") =>
            {
                out = out.replacen(
                    "choiceBtnRepresentation=",
                    "choiceBtn=\"true\" choiceBtnRepresentation=",
                    1,
                );
                out = more_buttons(&out);
            }
            ("clearBtn", "true" | "false")
            | ("horStretch", _)
            | ("width", _)
            | ("choiceBtn", _)
            | ("spinBtn", "true")
            | ("rowsCount", _)
            | ("mlt", "true")
            | ("autoMaxWidth", "false")
            | ("maxWidth", _)
            | ("multipleValuesHyperlink", "true")
            | ("typeDomainEnabled", "false")
            | ("choiceType", "false")
            | ("inputFormat", _)
            | ("editTextUpdateMode", _) => {}
            ("choice", v)
                if v != "Items"
                    && matches!(t, FieldType::Any)
                    && d.attribute("allowInputEmptyMultipleValues") == Some("true") =>
            {
                if let Some(old) = attr_of(&format!(" {out}"), "choice").map(str::to_string) {
                    out = out.replacen(&format!(" choice=\"{old}\""), "", 1);
                }
            }
            ("choice", v) => {
                if let Some(old) = attr_of(&format!(" {out}"), "choice").map(str::to_string) {
                    if v == "FoldersAndItems" {
                        out = out.replacen(&format!(" choice=\"{old}\""), "", 1);
                    } else {
                        out = out.replacen(
                            &format!(" choice=\"{old}\""),
                            &format!(" choice=\"{}\"", esc(v)),
                            1,
                        );
                    }
                } else if v != "FoldersAndItems" {
                    out = out.replacen(
                        " enableCreateButton=",
                        &format!(" choice=\"{}\" enableCreateButton=", esc(v)),
                        1,
                    );
                }
            }
            ("autoChoice" | "autoMark", "true") => {
                if !out.contains(" autoChoice=\"true\"") {
                    let at = if out.contains(" openBtn=\"true\"") {
                        " openBtn=\"true\""
                    } else {
                        " finalInputByStringChoiceDataGetMode="
                    };
                    let with = if at.starts_with(" openBtn") {
                        format!("{at} autoChoice=\"true\" autoMark=\"true\"")
                    } else {
                        format!(" autoChoice=\"true\" autoMark=\"true\"{at}")
                    };
                    out = out.replacen(at, &with, 1);
                }
            }
            ("createBtn", "false") => {
                out = out.replacen(
                    " enableCreateButton=\"true\"",
                    " enableCreateButton=\"false\"",
                    1,
                );
            }
            ("quickChoice", "true") => {
                if !out.contains(" quickChoice=\"true\"") {
                    if let Some(choice) = attr_of(&format!(" {out}"), "choice").map(str::to_string)
                    {
                        out = out.replacen(
                            &format!(" choice=\"{choice}\""),
                            &format!(" quickChoice=\"true\" choice=\"{choice}\""),
                            1,
                        );
                    } else {
                        out = out.replacen(
                            " enableCreateButton=",
                            " quickChoice=\"true\" enableCreateButton=",
                            1,
                        );
                    }
                }
                out = out.replacen(" mobileTextEdit=\"false\"", "", 1);
            }
            ("openBtn", "false") | ("allowInputEmptyMultipleValues", _) => {}
            (k, v) => return Err(format!("the layout of the field {name} with {k}={v}")),
        }
    }
    if let (FieldType::Number(_, f), true) = (t, out.starts_with("choiceBtn=\"true\" ")) {
        let spin = d.attribute("spinBtn") == Some("true");
        let choice = number_choice(*f, Some(d));
        if !choice {
            out = out.replacen("choiceBtn=\"true\" ", "", 1);
        }
        if spin {
            out = out.replacen(
                "choiceBtnRepresentation=\"ShowInInputField\"",
                "choiceBtnRepresentation=\"ShowInInputField\" spinBtn=\"true\"",
                1,
            );
        }
        let buttons = usize::from(choice)
            + usize::from(spin)
            + usize::from(out.contains("dropListBtn=\"true\""));
        let replaced = if buttons > 0 {
            format!(" buttonsCount=\"{buttons}\"")
        } else {
            String::new()
        };
        if let Some(at) = out.find(" buttonsCount=\"") {
            let end = at + 15 + out[at + 15..].find('"').unwrap_or(0) + 1;
            out.replace_range(at..end, &replaced);
        }
    }
    if let Some(fmt) = d.attribute("inputFormat")
        && !out.contains(" format=")
    {
        out = out.replacen(
            " quickChoice=",
            &format!(" format=\"{}\" quickChoice=", esc(fmt)),
            1,
        );
    }
    if d.attribute("clearBtn") == Some("true") && !out.contains(" clearBtn=\"true\"") {
        let at = out
            .find("choiceBtnRepresentation=\"")
            .and_then(|a| out[a + 25..].find('"').map(|e| a + 25 + e + 1))
            .ok_or_else(|| format!("the layout of the field {name} with its clear button"))?;
        out.insert_str(at, " clearBtn=\"true\"");
        if d.attribute("dropListBtn") != Some("false") {
            out = more_buttons(&out);
        }
    }
    if (d.attribute("rowsCount").is_some() || d.attribute("mlt") == Some("true"))
        && n.attribute("readOnly") != Some("true")
    {
        out = out.replacen(
            " enableCreateButton=",
            " multiLine=\"true\" enableCreateButton=",
            1,
        );
    }
    if d.attribute("width").is_some() {
        out = out.replacen(
            " buttonsCount=",
            " useStdFontForWidthCalculate=\"true\" buttonsCount=",
            1,
        );
    }
    if d.attribute("autoMaxWidth") == Some("false") {
        match [" buttonsCount=", " mobileTextEdit="]
            .iter()
            .find_map(|a| out.find(a))
        {
            Some(at) => out.insert_str(at, " useStdFontForMaxWidthCalculate=\"true\""),
            None => out.push_str(" useStdFontForMaxWidthCalculate=\"true\""),
        }
    }
    if d.attribute("wrap") == Some("false") {
        out = format!("wrap=\"false\" {out}");
    }
    Ok(out)
}

fn raw_attribute<'t>(n: Node<'t, '_>, name: &str) -> Option<&'t str> {
    let text = &n.document().input_text()[n.range()];
    let tag = &text[..text.find('>').unwrap_or(text.len())];
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &tag[at..];
    Some(&rest[..rest.find('"')?])
}

fn field_tooltip(form: &Form, desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let (o, field) = data_object(form, desc, n)?;
    if let Some(a) = o.children.iter().find(|a| {
        matches!(
            a.tag,
            ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
        ) && bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(&field)
    }) {
        return ru(a.prop("ToolTip")).map(str::to_string);
    }
    let en = match field.as_str() {
        "PARENT" => "Parent",
        "CODE" => "Code",
        "DESCRIPTION" => "Description",
        "OWNER" => "Owner",
        "DATE" => "Date",
        "NUMBER" => "Number",
        _ => return None,
    };
    match o.prop("StandardAttributes") {
        Some(Value::StandardAttributes(l)) => l
            .iter()
            .find(|a| a.name == en)
            .and_then(|a| {
                ru(a.props
                    .iter()
                    .find(|p| p.name == "ToolTip")
                    .map(|p| &p.value))
            })
            .map(str::to_string),
        _ => None,
    }
}

fn navigator(o: &mut Out, root: Node, form: &Form) -> Result<(), String> {
    let Some(nav) = lf(root, "navigator") else {
        return Ok(());
    };
    let visible = |b: &Node| b.attribute("userVisible") != Some("false");
    let groups: Vec<Node> = lf_all(nav, "group")
        .filter(|g| lf_all(*g, "button").any(|b| visible(&b)))
        .collect();
    if groups.is_empty() {
        return Ok(());
    }
    let nav_name = nav.attribute("name").unwrap_or("Navigator");
    o.item(
        nav_name,
        Some(""),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Navigator\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
            esc(nav_name)
        ),
    );
    for g in groups {
        let name = g.attribute("name").unwrap_or_default();
        let data = lf(g, "subMenuData")
            .ok_or_else(|| format!("the layout of the submenu {name} without its data"))?;
        let pic = lf(data, "pic")
            .ok_or_else(|| format!("the layout of the submenu {name} without a picture"))?;
        let group_id = lf(data, "cmdGroups")
            .and_then(|c| c.text())
            .unwrap_or_default();
        let text = |tag: &str| lf(g, tag).and_then(|t| t.text()).unwrap_or_default();
        o.item(
            name,
            Some(nav_name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"TextPicture\"><hlfl:tooltip>{}</hlfl:tooltip><hlfl:pic tx=\"{}\" \
ty=\"{}\" url=\"{}\"/><hlfl:groupId>{}</hlfl:groupId><hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                esc(text("tooltip")),
                esc(pic.attribute("tx").unwrap_or("0")),
                esc(pic.attribute("ty").unwrap_or("0")),
                esc(pic.attribute("url").unwrap_or_default()),
                esc(group_id),
                esc(name),
                esc(text("title"))
            ),
        );
        for b in lf_all(g, "button").filter(visible) {
            let b_name = b.attribute("name").unwrap_or_default();
            let command = lf(b, "command").and_then(|c| c.text()).unwrap_or_default();
            let refuse = || format!("the layout of the button {b_name} (command {command})");
            let uuid = command.split_once(':').map(|(_, u)| u).ok_or_else(refuse)?;
            let obj = form
                .cfg
                .objects
                .iter()
                .find(|x| x.id.to_string() == uuid)
                .ok_or_else(refuse)?;
            let synonym = obj
                .synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or(obj.name.as_str(), |(_, t)| t.as_str());
            let title = ru(obj.prop("ListPresentation")).unwrap_or(synonym);
            let tooltip = ru(obj.prop("Explanation")).unwrap_or(title);
            o.item(
                b_name,
                Some(name),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Command\" locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
<hlfl:tooltip>{}</hlfl:tooltip><hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e></hlfl:elem>",
                    esc(tooltip),
                    esc(b_name),
                    esc(title)
                ),
            );
        }
    }
    Ok(())
}

fn titled(o: &mut Out, n: Node, parent: &str, title: &str, fe: &str) {
    let wraps = o.platform && title.contains(' ');
    let (fe, wrap) = if wraps {
        (
            "<hlfl:fe stretch=\"Hor\"/>",
            "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>",
        )
    } else {
        (fe, "</hlfl:cats></hlfl:e>")
    };
    let name = n.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let place = match n.attribute("titleLocation") {
        Some("Left") => "Left",
        _ => "Auto",
    };
    o.item(
        &format!("{name}#richGroup"),
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\" titlePlcm=\"{place}\"><hlfl:e formItem=\"{n_esc}\"/>{fe}</hlfl:elem>"),
    );
    o.item(
        &format!("{name}#title"),
        Some(&format!("{name}#richGroup")),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item>{wrap}</hlfl:elem>",
            esc(title)
        ),
    );
}

fn radio(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let radio_data = lf(n, "radioData");
    let Some(list) = radio_data.and_then(|d| lf(d, "valList")) else {
        return Ok(());
    };
    let mut shown_values: Vec<String> = Vec::new();
    for item in list.children().filter(|c| c.tag_name().name() == "item") {
        let value = item.children().find(|c| c.tag_name().name() == "value");
        let shown = item
            .children()
            .find(|c| c.tag_name().name() == "presentation")
            .and_then(|p| p.text())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .or_else(|| {
                let v = value?;
                let ty = v
                    .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .unwrap_or("");
                if let Some(enum_name) = ty
                    .split_once(':')
                    .map_or(ty, |(_, t)| t)
                    .strip_prefix("EnumRef.")
                {
                    let e = form
                        .cfg
                        .objects
                        .iter()
                        .find(|x| x.kind == MdKind::Enum && x.name == enum_name)?;
                    let ev = e.children.iter().find(|c| {
                        c.tag == ChildTag::EnumValue && Some(c.name.as_str()) == v.text()
                    })?;
                    return Some(
                        ev.synonym
                            .0
                            .iter()
                            .find(|(l, t)| l == "ru" && !t.is_empty())
                            .map_or_else(|| ev.name.clone(), |(_, t)| t.clone()),
                    );
                }
                if ty == "xs:boolean" {
                    return Some(if v.text() == Some("true") {
                        "Да".to_string()
                    } else {
                        "Нет".to_string()
                    });
                }
                Some(v.text().unwrap_or("").to_string())
            })
            .ok_or_else(|| format!("the title of a value of the radio buttons {name}"))?;
        shown_values.push(shown);
    }
    if shown_values.is_empty() {
        return Ok(());
    }
    let title = column_title(form, o.desc, n, name)?;
    let kind = radio_data
        .and_then(|d| d.attribute("radioButtonType"))
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "RadioButtonType"));
    let raw_cols: usize = radio_data
        .and_then(|d| d.attribute("colsCount"))
        .and_then(|v| v.parse().ok())
        .or_else(|| desc_prop(o.desc, name, "ColumnsCount").and_then(|v| v.parse().ok()))
        .unwrap_or(0);
    let clmns_cnt = shown_values.len().min(raw_cols);
    let elem_title_height: u32 = radio_data
        .and_then(|d| d.attribute("elementTitleHeight"))
        .and_then(|v| v.parse().ok())
        .or_else(|| desc_prop(o.desc, name, "ItemTitleHeight").and_then(|v| v.parse().ok()))
        .unwrap_or(0);
    if kind.as_deref() == Some("Tumbler") {
        let n_esc = esc(name);
        let untitled = n.attribute("titleLocation") == Some("None");
        let title_left = n.attribute("titleLocation") == Some("Left");
        let title_plcm = if title_left { "Left" } else { "Auto" };
        let repres = radio_data
            .and_then(|d| d.attribute("tbRepres"))
            .map(str::to_string)
            .or_else(|| desc_prop(o.desc, name, "TumblerRepresentation"))
            .filter(|v| v != "Auto");
        let elem_height: u32 = radio_data
            .and_then(|d| d.attribute("elementHeight"))
            .and_then(|v| v.parse().ok())
            .or_else(|| desc_prop(o.desc, name, "ItemHeight").and_then(|v| v.parse().ok()))
            .unwrap_or(0);
        let elem_width: u32 = radio_data
            .and_then(|d| d.attribute("elementWidth"))
            .and_then(|v| v.parse().ok())
            .or_else(|| desc_prop(o.desc, name, "ItemWidth").and_then(|v| v.parse().ok()))
            .unwrap_or(0);
        let eq_clmns = radio_data
            .and_then(|d| d.attribute("eqWidth"))
            .map(|v| v.to_ascii_lowercase())
            .or_else(|| {
                desc_prop(o.desc, name, "EqualColumnsWidth").map(|v| v.to_ascii_lowercase())
            })
            .filter(|v| v == "true" || v == "false");
        let wrap = if title.contains(' ') {
            "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
        } else {
            "</hlfl:cats></hlfl:e>"
        };
        if untitled {
            o.item(
                &format!("{name}#richGroup"),
                Some(parent),
                &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"),
            );
        } else {
            o.item(
                &format!("{name}#richGroup"),
                Some(parent),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:RichElement\" titlePlcm=\"{title_plcm}\"><hlfl:e formItem=\"{n_esc}\"/>{}</hlfl:elem>",
                    if title_left { "" } else { "<hlfl:fe stretch=\"Hor\"/>" }
                ),
            );
        }
        if !untitled {
            o.item(
                &format!("{name}#title"),
                Some(&format!("{name}#richGroup")),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item>{wrap}</hlfl:elem>",
                    esc(&title)
                ),
            );
        }
        let mut attrs = String::new();
        if let Some(r) = repres.as_deref() {
            attrs.push_str(&format!(" repres=\"{}\"", esc(r)));
        }
        if clmns_cnt != 2 {
            attrs.push_str(&format!(" clmnsCnt=\"{clmns_cnt}\""));
        }
        attrs.push_str(" cbMode=\"false\"");
        if elem_height != 0 {
            attrs.push_str(&format!(" elemHeight=\"{elem_height}\""));
        }
        if elem_title_height != 0 {
            attrs.push_str(&format!(" elemTitleHeight=\"{elem_title_height}\""));
        }
        if elem_width != 0 {
            attrs.push_str(&format!(" elemWidth=\"{elem_width}\""));
        }
        if let Some(eq) = eq_clmns.as_deref() {
            attrs.push_str(&format!(" eqClmns=\"{eq}\""));
        }
        let items: String = shown_values
            .iter()
            .map(|v| {
                if v.is_empty() {
                    "<hlfl:item/>".to_string()
                } else {
                    format!("<hlfl:item title=\"{}\"/>", esc(v))
                }
            })
            .collect();
        let cm =
            context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
        o.item(
            name,
            Some(&format!("{name}#richGroup")),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Tumbler\"{attrs}><hlfl:items>{items}</hlfl:items>\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
                esc(cm)
            ),
        );
        context_menu(o, n);
        return Ok(());
    }
    if kind
        .as_deref()
        .is_some_and(|k| k != "RadioButtons" && k != "Auto")
    {
        return Err(format!(
            "the layout of the radio buttons {name} of the kind {kind:?}"
        ));
    }
    let orientation = radio_data
        .and_then(|d| d.attribute("orientation"))
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "Orientation"))
        .unwrap_or_else(|| "Vertical".to_string());
    let mut attrs = String::new();
    if clmns_cnt != 0 {
        attrs.push_str(&format!(" clmnsCnt=\"{clmns_cnt}\""));
    }
    if orientation != "Horizontal" {
        attrs.push_str(&format!(" orientation=\"{}\"", esc(&orientation)));
    }
    if elem_title_height != 0 {
        attrs.push_str(&format!(" elemTitleHeight=\"{elem_title_height}\""));
    }
    let titles: String = shown_values
        .iter()
        .map(|v| format!("<hlfl:item>{}</hlfl:item>", esc(v)))
        .collect();
    titled(o, n, parent, &title, "");
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&format!("{name}#richGroup")),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RadioGroup\"{attrs}><hlfl:titles>{titles}</hlfl:titles><hlfl:e \
formItem=\"{}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:ewcm>\
<hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn image(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let Some(data) = lf(n, "imageData") else {
        return image_of_description(o, n, parent);
    };
    if !untitled(o, n) {
        return Err(format!("the layout of the picture {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let mut attrs = String::new();
    if let Some(v) = data.attribute("pictureSize") {
        attrs.push_str(&format!(" pictureSize=\"{}\"", esc(v)));
    }
    for a in ["startDrag", "drag"] {
        if data.attribute(a) == Some("true") {
            attrs.push_str(&format!(" {a}=\"true\""));
        }
    }
    let text = raw_attribute(data, "picText")
        .map(|t| format!("<hlfl:picTxt>{t}</hlfl:picTxt>"))
        .unwrap_or_default();
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\"{attrs}>{text}<hlfl:brd width=\"1\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" \
xsi:type=\"ControlBorderType\">Single</style></hlfl:brd><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" minWidth=\"1\" height=\"{}\" minHeight=\"1\" \
stretch=\"Any\"/><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(data.attribute("width").unwrap_or("10")),
            esc(data.attribute("height").unwrap_or("10")),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn untitled(o: &Out, n: Node) -> bool {
    if let Some(t) = n.attribute("titleLocation") {
        return t == "None";
    }
    let name = n.attribute("name").unwrap_or_default();
    o.desc
        .and_then(|d| d.by_name.get(name))
        .is_some_and(|nodes| {
            nodes
                .iter()
                .filter(|d| d.tag_name().name().ends_with("Field"))
                .filter_map(|d| {
                    d.children()
                        .find(|c| c.tag_name().name() == "TitleLocation")
                })
                .any(|c| c.text() == Some("None"))
        })
}

fn image_of_description(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let refuse = || format!("the layout of the picture {name} without its data");
    let desc = o.desc.ok_or_else(refuse)?;
    let item = desc
        .by_name
        .get(name)
        .and_then(|nodes| nodes.iter().find(|d| d.tag_name().name() == "PictureField"))
        .copied()
        .ok_or_else(refuse)?;
    let prop = |tag: &str| item.children().find(|c| c.tag_name().name() == tag);
    let text = |tag: &str| prop(tag).and_then(|c| c.text());
    if text("TitleLocation") != Some("None") {
        return Err(format!("the layout of the picture {name} with its title"));
    }
    let mut attrs = String::new();
    if let Some(v) = text("PictureSize") {
        attrs.push_str(&format!(" pictureSize=\"{}\"", esc(v)));
    }
    for (tag, a) in [("EnableStartDrag", "startDrag"), ("EnableDrag", "drag")] {
        if text(tag) == Some("true") {
            attrs.push_str(&format!(" {a}=\"true\""));
        }
    }
    let shown = prop("NonselectedPictureText")
        .and_then(ru_of)
        .map(|t| format!("<hlfl:picTxt>{}</hlfl:picTxt>", esc(&t)))
        .unwrap_or_default();
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\"{attrs}>{shown}<hlfl:brd width=\"1\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" \
xsi:type=\"ControlBorderType\">Single</style></hlfl:brd><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" minWidth=\"1\" height=\"{}\" minHeight=\"1\" \
stretch=\"Any\"/><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(text("Width").unwrap_or("10")),
            esc(text("Height").unwrap_or("10")),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn document(o: &mut Out, n: Node, parent: &str, kind: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    if !untitled(o, n) {
        return Err(format!("the layout of the document {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:{kind}\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"50\" height=\"10\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    for m in lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
    {
        let m_name = m.attribute("name").unwrap_or_default();
        for b in m
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
        {
            button(o, b, m_name, Place::Menu, form, false, &[])?;
        }
    }
    Ok(())
}

fn pages(o: &mut Out, g: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let repres = lf(g, "pagesData")
        .and_then(|d| d.attribute("repres"))
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "PagesRepresentation"));
    let tabs = match repres.as_deref() {
        Some("TabsOnTop") | None => "",
        Some("None") => " tabs=\"None\"",
        Some(r) => {
            return Err(format!(
                "the layout of the pages {name} of the representation {r}"
            ));
        }
    };
    if !lf_all(g, "group").any(|p| p.attribute("kind") == Some("Page")) {
        return Err(format!(
            "the layout of the item {name} (pages without a page)"
        ));
    }
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Pages\"{tabs}><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e>{}</hlfl:elem>",
            g.attribute("width")
                .map(|w| format!("<hlfl:fe width=\"{}\"/>", esc(w)))
                .unwrap_or_default()
        ),
    );
    for p in lf_all(g, "group") {
        let p_name = p.attribute("name").unwrap_or_default();
        if p.attribute("kind") != Some("Page") {
            return Err(format!(
                "the layout of the item {p_name} of the pages {name}"
            ));
        }
        if form.hidden.contains(p_name) || p.attribute("userVisible") == Some("false") {
            continue;
        }
        let p_esc = esc(p_name);
        let grouping = lf(p, "pageData")
            .and_then(|d| d.attribute("grouping"))
            .unwrap_or("Vertical");
        let fg = format!("<hlfl:fg grouping=\"{}\" vAlign=\"Auto\"/>", esc(grouping));
        let title = match lf(p, "title").and_then(|t| t.text()) {
            None if o.platform => String::new(),
            t => format!("<hlfl:title>{}</hlfl:title>", esc(t.unwrap_or(p_name))),
        };
        let tooltip = lf(p, "tooltip")
            .and_then(|t| t.text())
            .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
            .unwrap_or_default();
        let data_len = lf(p, "pageData")
            .filter(|d| lf(*d, "propName").is_some())
            .map(|d| match field_type(d) {
                Ok(FieldType::Number(digits, _)) if number_nonnegative(d) => Ok(digits),
                Ok(FieldType::Number(digits, _)) => Ok(digits.saturating_sub(1)),
                _ => Err(format!("the layout of the page {p_name} with its data")),
            })
            .transpose()?;
        o.item(
            p_name,
            Some(name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Page\"{}{}>{}<hlfl:e formItem=\"{p_esc}\">{title}<hlfl:cats>\
{}<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>{fg}</hlfl:elem>",
                if lf(p, "pageData").and_then(|d| d.attribute("showTitle")) == Some("false") {
                    " showTitle=\"false\""
                } else {
                    ""
                },
                data_len.map(|l| format!(" dataLen=\"{l}\"")).unwrap_or_default(),
                lf(p, "pageData")
                    .and_then(|d| lf(d, "pic"))
                    .and_then(|i| {
                        i.attribute("url")
                            .map(|u| format!("<hlfl:pic url=\"{}\"/>", esc(u)))
                            .or_else(|| {
                                let r = i.attribute("ref")?;
                                let local = r.split_once(':').map_or(r, |(_, n)| n);
                                Some(format!(
                                    "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d5p1:{}\"/>",
                                    esc(local)
                                ))
                            })
                    })
                    .unwrap_or_default(),
                if data_len.is_some() { "<hlfl:item>ShowData</hlfl:item>" } else { "" }
            ),
        );
        let p_rich = format!("{p_name}#richGroup");
        let content = format!("{p_name}#content");
        o.item(
            &p_rich,
            Some(p_name),
            &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{p_esc}\"/></hlfl:elem>"),
        );
        o.item(
            &content,
            Some(&p_rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:LogGroup\"{} throughAlign=\"false\" role=\"PageContentRole\">{tooltip}<hlfl:e \
formItem=\"{p_esc}\"/>{fg}</hlfl:elem>",
                p.attribute("horStretch")
                    .map(|v| format!(" horStretch=\"{}\"", esc(v)))
                    .unwrap_or_default()
                    + &p.attribute("verStretch")
                        .filter(|_| o.platform)
                        .map(|v| format!(" verStretch=\"{}\"", esc(v)))
                        .unwrap_or_default()
            ),
        );
        items(o, p, &content, form)?;
    }
    Ok(())
}

fn command_bar_group(
    o: &mut Out,
    g: Node,
    scope: Node,
    parent: &str,
    form: &Form,
) -> Result<(), String> {
    command_bar_with(o, g, scope, parent, form, false)
}

fn command_bar_with(
    o: &mut Out,
    g: Node,
    scope: Node,
    parent: &str,
    form: &Form,
    main: bool,
) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    let empty = !g.children().any(|c| {
        c.has_tag_name((NS_LF, "button"))
            || c.has_tag_name((NS_LF, "group"))
            || c.has_tag_name((NS_LF, "addition"))
    });
    if empty && lf(g, "menuData").and_then(|d| lf(d, "cmdGroups")).is_none() {
        return Ok(());
    }
    let source = lf(g, "menuData")
        .and_then(|d| lf(d, "cmdGroups"))
        .and_then(|c| c.text())
        .and_then(|t| t.split_once(':').map(|(id, _)| id.to_string()));
    let root = scope.ancestors().last();
    let item_source = desc_prop(o.desc, name, "CommandSource")
        .and_then(|s| {
            s.strip_prefix("Item.")
                .or_else(|| s.strip_prefix("Form.Item."))
                .map(str::to_string)
        })
        .or_else(|| {
            let r = root?;
            g.children()
                .filter(|c| c.has_tag_name((NS_LF, "button")))
                .find_map(|b| {
                    let (id, uuid) = lf(b, "command")?.text()?.split_once(':')?;
                    if id == "0" || uuid == FORM_COMMAND {
                        return None;
                    }
                    r.descendants()
                        .find(|n| n.has_tag_name((NS_LF, "table")) && n.attribute("id") == Some(id))
                        .and_then(|t| t.attribute("name"))
                        .map(str::to_string)
                })
        });
    let (attrs, place) = match (&source, &item_source) {
        _ if main => (" secCB=\"false\"".to_string(), Place::Bar),
        (Some(id), _) if id == "0" => (" secCB=\"false\"".to_string(), Place::Bar),
        (Some(id), _) => {
            let item = root
                .and_then(|r| {
                    r.descendants().find(|n| {
                        n.attribute("id") == Some(id.as_str()) && n.attribute("name").is_some()
                    })
                })
                .and_then(|n| n.attribute("name"))
                .ok_or_else(|| format!("the source {id} of the command bar {name}"))?;
            (format!(" source=\"{}\"", esc(item)), Place::GroupBar)
        }
        (None, Some(item)) => (format!(" source=\"{}\"", esc(item)), Place::TableBar),
        (None, None) => (" secCB=\"false\"".to_string(), Place::Bar),
    };
    let attrs = match lf(g, "menuData").and_then(|d| d.attribute("hAlign")) {
        Some(h) if attrs.starts_with(" secCB") => format!(" hAlign=\"{}\"{attrs}", esc(h)),
        Some(h) if !attrs.contains(" hAlign=") => format!("{attrs} hAlign=\"{}\"", esc(h)),
        _ => attrs,
    };
    o.item(
        name,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:CommandBar\"{attrs}><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e>{}</hlfl:elem>",
            esc(name),
            if g.attribute("horStretch") == Some("false") {
                ""
            } else {
                "<hlfl:fe stretch=\"Hor\"/>"
            }
        ),
    );
    let sheet_source = place == Place::GroupBar
        && source.as_ref().zip(root).is_some_and(|(id, r)| {
            r.descendants().any(|n| {
                n.attribute("id") == Some(id.as_str())
                    && n.attribute("kind") == Some("SpreadsheetDocumentField")
            })
        });
    let mut bar_variants: Vec<&str> = Vec::new();
    if place == Place::Bar {
        bar_variants = form.bar_variants().to_vec();
        if main {
            bar_variants.insert(0, "listbar");
        }
        if root.is_some_and(|r| {
            r.descendants().any(|t| {
                t.has_tag_name((NS_LF, "table"))
                    && t.attribute("commandBarLocation") == Some("None")
                    && search_nowhere(t)
            })
        }) {
            bar_variants.insert(0, "nowhere");
        }
    }
    let variants: &[&str] = if place == Place::Bar {
        &bar_variants
    } else if sheet_source {
        &["moxel"]
    } else {
        &[]
    };
    for b in g.children().filter(|c| c.is_element()) {
        match b.tag_name().name() {
            "group" if main && cmd_groups_of(b) == Some(GLOBAL_COMMAND_GROUPS) => {}
            "button" | "group" => button(o, b, name, place, form, false, variants)?,
            "addition" => {
                let a_name = b.attribute("name").unwrap_or_default();
                if form.hidden.contains(a_name) {
                    continue;
                }
                match b.attribute("kind") {
                    Some("SearchStringRepresentation") => o.item(
                        &format!("{name}{a_name}"),
                        Some(name),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                            esc(a_name)
                        ),
                    ),
                    Some("SearchControl") => {
                        let m = format!("{name}{a_name}");
                        let title = lf(b, "title")
                            .and_then(|t| t.text())
                            .unwrap_or("Управление поиском");
                        o.item(
                            &m,
                            Some(name),
                            &format!(
                                "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"Picture\"><hlfl:pic url=\"v8res://core/_search3.zip\"/>\
<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
<hlfl:item>SearchControl</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                                esc(a_name),
                                esc(title)
                            ),
                        );
                        for c in b.children().filter(|c| {
                            c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group"))
                        }) {
                            button(o, c, &m, Place::Search, form, true, &[])?;
                        }
                    }
                    k => {
                        return Err(format!(
                            "the layout of the addition {a_name} ({k:?}) in the command bar {name}"
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

const USUAL_STANDARD: [&str; 2] = [
    "39bb0fe9-771d-4dd5-8a6e-2d16984523af",
    "b08b7a35-583a-4756-b814-0436ff9139c0",
];

fn usual_standard_button(
    o: &mut Out,
    b: Node,
    parent: &str,
    name: &str,
    uuid: &str,
) -> Result<(), String> {
    let refuse = |why: &str| format!("the layout of the button {name} (command 0:{uuid}: {why})");
    let (title, tooltip, key) = commands::texts(uuid).ok_or_else(|| refuse("no texts"))?;
    if lf(b, "title").is_some()
        || b.attribute("repres").is_some()
        || desc_prop(o.desc, name, "Representation").is_some()
        || own_picture(b).is_some()
        || !colors(b).is_empty()
        || b.attribute("buttonImportance").is_some()
    {
        return Err(refuse("its own look"));
    }
    let tooltip = match tooltip {
        Some(t) if b.attribute("tooltipRepres") != Some("None") => {
            format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t))
        }
        _ => String::new(),
    };
    let shortcut = match key {
        None => String::new(),
        Some(k) => {
            let mut parts: Vec<&str> = k.split('+').collect();
            let key = parts.pop().unwrap_or_default();
            let mut mods = String::new();
            for m in ["Alt", "Ctrl", "Shift"] {
                if parts.contains(&m) {
                    mods.push_str(&format!(" {m}=\"true\""));
                }
            }
            format!(
                "<hlfl:shortCut{mods}><Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"xs:string\">{}</Key></hlfl:shortCut>",
                esc(key)
            )
        }
    };
    let skip = if b.attribute("skipOnInput") == Some("false") {
        ""
    } else {
        " skip=\"true\""
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Button\" representation=\"Text\">{tooltip}{shortcut}<hlfl:e formItem=\"{n_esc}\"{skip}>\
<hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            esc(title)
        ),
    );
    Ok(())
}

fn usual_button(o: &mut Out, b: Node, parent: &str, _form: &Form) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    let command = lf(b, "command").and_then(|c| c.text()).unwrap_or_default();
    if let Some(uuid) = command.strip_prefix("0:")
        && USUAL_STANDARD.contains(&uuid)
    {
        return usual_standard_button(o, b, parent, name, uuid);
    }
    if command.split_once(':').map(|(_, u)| u) != Some(FORM_COMMAND) {
        return Err(format!(
            "the layout of the button {name} (command {command})"
        ));
    }
    let look = form_command(o.desc, b, command, name, true, o.platform)?;
    let between = |a: &str, z: &str| {
        let i = look.find(a)? + a.len();
        Some(look[i..i + look[i..].find(z)?].to_string())
    };
    let tooltip = match between("<hlfl:tooltip>", "</hlfl:tooltip>") {
        Some(t) if b.attribute("tooltipRepres") != Some("None") => {
            format!("<hlfl:tooltip>{t}</hlfl:tooltip>")
        }
        _ => String::new(),
    };
    let title = lf(b, "title")
        .and_then(|t| t.text())
        .map(esc)
        .or_else(|| between("<hlfl:title>", "</hlfl:title>"))
        .unwrap_or_default();
    if look.contains("<hlfl:shortCut") {
        return Err(format!("the layout of the button {name} with a shortcut"));
    }
    let picture = look
        .find("<hlfl:pic ")
        .map(|a| {
            let z = a + look[a..].find("/>").map_or(0, |e| e + 2);
            look[a..z].to_string()
        })
        .or_else(|| own_picture(b));
    let command_repres = command
        .split_once(':')
        .and_then(|(id, _)| o.desc?.cmd_by_id.get(id).copied())
        .and_then(|c| {
            c.children()
                .find(|n| n.tag_name().name() == "Representation")
        })
        .and_then(|n| n.text())
        .map(str::to_string);
    let own = b
        .attribute("repres")
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "Representation"))
        .or(command_repres.filter(|r| r == "TextPicture"));
    let (representation, middle, e_title) = match (own.as_deref(), picture) {
        (Some("Picture"), Some(pic)) => (
            "Picture",
            format!("{pic}<hlfl:pictTitle>{title}</hlfl:pictTitle>"),
            String::new(),
        ),
        (None | Some("Text"), None) => (
            "Text",
            String::new(),
            format!("<hlfl:title>{title}</hlfl:title>"),
        ),
        (Some("TextPicture" | "PictureAndText"), pic) => (
            "PictureAndText",
            pic.unwrap_or_default(),
            format!("<hlfl:title>{title}</hlfl:title>"),
        ),
        (r, p) => {
            return Err(format!(
                "the layout of the button {name} of the representation {r:?} with a picture {}",
                p.is_some()
            ));
        }
    };
    let skip = if b.attribute("skipOnInput") == Some("false") {
        ""
    } else {
        " skip=\"true\""
    };
    let colors = colors(b);
    let importance = match b.attribute("buttonImportance") {
        Some(v) if b.attribute("visible") != Some("false") => {
            format!(" picLocation=\"Left\" buttonImportance=\"{}\"", esc(v))
        }
        _ => String::new(),
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Button\"{importance} representation=\"{representation}\">{tooltip}{middle}{colors}\
<hlfl:e formItem=\"{n_esc}\"{skip}>{e_title}<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>"
        ),
    );
    Ok(())
}

fn own_picture(b: Node) -> Option<String> {
    let p = lf(b, "pic")?;
    let name = p.attribute("ref")?.split_once(':')?.1;
    let opaque = if p.attribute("t") == Some("false") {
        " t=\"false\""
    } else {
        ""
    };
    Some(format!(
        "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{opaque} ref=\"d5p1:{}\"/>",
        esc(name)
    ))
}

fn hyperlink_button(o: &mut Out, b: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    let command = lf(b, "command")
        .and_then(|c| c.text())
        .map(str::to_string)
        .or_else(|| described_command(form, o.desc, name))
        .unwrap_or_default();
    let refuse = || format!("the layout of the hyperlink button {name} (command {command})");
    let (source, uuid) = command.split_once(':').ok_or_else(refuse)?;
    let (default_title, explanation) = if uuid == FORM_COMMAND {
        let c = o
            .desc
            .and_then(|d| d.cmd_by_id.get(source).copied())
            .ok_or_else(refuse)?;
        let child = |tag: &str| c.children().find(|n| n.tag_name().name() == tag);
        let title = child("Title").and_then(ru_of).ok_or_else(refuse)?;
        let tooltip = child("ToolTip").and_then(ru_of);
        (title, tooltip)
    } else {
        if source != "0" {
            return Err(refuse());
        }
        if let Some(c) = form
            .cfg
            .objects
            .iter()
            .flat_map(|o| o.children.iter())
            .find(|c| c.tag == ChildTag::Command && c.id.to_string() == uuid)
        {
            let title = c
                .synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or(c.name.as_str(), |(_, t)| t.as_str())
                .to_string();
            let tooltip = match c.prop("ToolTip") {
                Some(Value::LStr(l)) => {
                    l.0.iter()
                        .find(|(lang, t)| lang == "ru" && !t.is_empty())
                        .map(|(_, t)| t.clone())
                }
                v if unset(v) => None,
                _ => return Err(refuse()),
            };
            (title, tooltip)
        } else {
            let obj = form
                .cfg
                .objects
                .iter()
                .find(|x| x.id.to_string() == uuid)
                .ok_or_else(refuse)?;
            let synonym = obj
                .synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or(obj.name.as_str(), |(_, t)| t.as_str());
            (
                ru(obj.prop("ListPresentation"))
                    .unwrap_or(synonym)
                    .to_string(),
                ru(obj.prop("Explanation")).map(str::to_string),
            )
        }
    };
    let title = lf(b, "title")
        .and_then(|t| t.text())
        .unwrap_or(&default_title)
        .to_string();
    let tooltip = lf(b, "tooltip")
        .and_then(|t| t.text())
        .map(str::to_string)
        .or(explanation)
        .unwrap_or_else(|| default_title.clone());
    let mut colours = colors(b);
    if let Some(at) = colours.find("<hlfl:brdClr") {
        colours.truncate(at);
    }
    let wraps = title.contains(' ');
    let n_esc = esc(name);
    let skip = if b.attribute("skipOnInput") == Some("false") {
        ""
    } else {
        " skip=\"true\""
    };
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/>{}</hlfl:elem>",
            if wraps {
                "<hlfl:fe stretch=\"Hor\"/>"
            } else {
                ""
            }
        ),
    );
    let cats = if wraps {
        "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item>"
    } else {
        "<hlfl:item>Primary</hlfl:item>"
    };
    let max = if b.attribute("autoMaxWidth") == Some("false") {
        ""
    } else {
        " maxWidth=\"40\""
    };
    o.item(
        &format!("{name}#text"),
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"true\">{}{colours}\
<hlfl:e formItem=\"{n_esc}\"{skip}><hlfl:title>{}</hlfl:title><hlfl:cats>{cats}</hlfl:cats></hlfl:e>\
<hlfl:fe minWidth=\"1\"{max} minHeight=\"1\"{}/></hlfl:elem>",
            if b.attribute("tooltipRepres") == Some("None") {
                String::new()
            } else {
                format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&tooltip))
            },
            esc(&title),
            if wraps { " stretch=\"Hor\"" } else { "" }
        ),
    );
    Ok(())
}

fn label_decoration(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let title_node = lf(n, "title");
    let title = title_node
        .and_then(|t| lf(t, "str"))
        .and_then(|t| t.text())
        .unwrap_or_default();
    let formatted = title_node
        .and_then(|t| lf(t, "formatted"))
        .and_then(|t| t.text())
        == Some("true");
    let mut h_align = "Left";
    let mut hyper = false;
    let mut v_align = " vAlign=\"Auto\"".to_string();
    if let Some(d) = lf(n, "textData") {
        for a in d.attributes() {
            match a.name() {
                "clearEvents" => {}
                "hAlign" if o.platform => h_align = a.value(),
                "vAlign" if o.platform => {
                    v_align = if a.value() == "Center" {
                        String::new()
                    } else {
                        format!(" vAlign=\"{}\"", esc(a.value()))
                    }
                }
                "hyper" if a.value() == "true" => hyper = true,
                other => return Err(format!("the layout of the label {name} with {other}")),
            }
        }
    }
    let height = n.attribute("height").filter(|_| o.platform || hyper);
    let grid_v = n.attribute("groupVAlign").filter(|_| o.platform);
    let wraps = title.contains(' ');
    let stretched = wraps || (o.platform || hyper) && n.attribute("horStretch") == Some("true");
    let hidden = n.attribute("visible") == Some("false");
    let rich_vis = if hidden { " visible=\"false\"" } else { "" };
    let child_vis = if hidden {
        " visible=\"false\" groupVisible=\"false\""
    } else {
        ""
    };
    let max = if n.attribute("autoMaxWidth") == Some("false") {
        ""
    } else {
        " maxWidth=\"40\""
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"{rich_vis}/>{}</hlfl:elem>",
            if stretched {
                "<hlfl:fe stretch=\"Hor\"/>"
            } else {
                ""
            }
        ),
    );
    let font = lf(n, "fnt")
        .map(|f| f.document().input_text()[f.range()].replacen("<lf:fnt", "<hlfl:fnt", 1))
        .unwrap_or_default();
    let font = lf(n, "txtClr")
        .filter(|_| o.platform)
        .and_then(|c| c.text())
        .and_then(|t| t.split_once(':'))
        .map(|(_, style)| {
            format!(
                "<hlfl:txtClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:{}</hlfl:txtClr>",
                esc(style)
            )
        })
        .unwrap_or_default()
        + &font;
    let tooltip = lf(n, "tooltip")
        .and_then(|t| t.text())
        .filter(|_| o.platform || !hyper)
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let skip = if n.attribute("skipOnInput") == Some("false") || (hyper && !o.platform) {
        ""
    } else {
        " skip=\"true\""
    };
    let cats = if wraps && height.is_none() {
        "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>Primary</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item>"
    } else {
        "<hlfl:item>Primary</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item>"
    };
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the label {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"{h_align}\"{v_align}{}{}>{font}{tooltip}<hlfl:e formItem=\"{n_esc}\"{child_vis}\
{skip}>{}<hlfl:cats>{cats}</hlfl:cats></hlfl:e><hlfl:fe minWidth=\"1\"{max}{}{}{}/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            if formatted { " formatted=\"true\"" } else { "" },
            if hyper { " hyper=\"true\"" } else { "" },
            if title_node.is_none() && o.platform {
                String::new()
            } else {
                format!("<hlfl:title>{}</hlfl:title>", esc(title))
            },
            height
                .map(|h| format!(" height=\"{}\"", esc(h)))
                .unwrap_or_default(),
            grid_v
                .map(|v| format!(" gridVAlign=\"{}\"", esc(v)))
                .unwrap_or_default(),
            if stretched { " stretch=\"Hor\"" } else { "" },
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn picture_decoration(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let Some(data) = lf(n, "pictureData") else {
        return Err(format!(
            "the layout of the picture decoration {name} without its picture"
        ));
    };
    let own = lf(data, "pic").and_then(|p| {
        let url = p
            .attribute("url")
            .filter(|u| u.starts_with("e1cib/formpict?") || u.starts_with("v8res://"))?;
        let t = p.attribute("t");
        (p.attributes().count() == 1 + usize::from(t.is_some())).then_some((t, url))
    });
    let mut attrs = String::new();
    for a in data.attributes() {
        match a.name() {
            "clearEvents" => {}
            "hyper" if o.platform && a.value() == "true" => attrs.push_str(" hyper=\"true\""),
            "fileDragMode" => attrs.push_str(&format!(" fileDragMode=\"{}\"", esc(a.value()))),
            other => {
                return Err(format!(
                    "the layout of the picture decoration {name} with {other}"
                ));
            }
        }
    }
    let pic = match own {
        Some((t, url)) => format!(
            "<hlfl:pic{} url=\"{}\"/>",
            t.map(|t| format!(" t=\"{}\"", esc(t))).unwrap_or_default(),
            esc(url)
        ),
        None => lf(data, "pic")
            .and_then(|p| {
                let r = p.attribute("ref")?;
                let (prefix, pic) = r.split_once(':')?;
                let t = p.attribute("t");
                (p.lookup_namespace_uri(Some(prefix)) == Some("http://v8.1c.ru/8.1/data/ui")
                    && p.attributes().count() == 1 + usize::from(t.is_some())
                    && t.is_none_or(|t| t == "false"))
                .then(|| {
                    format!(
                        "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{} ref=\"d5p1:{}\"/>",
                        if t.is_some() { " t=\"false\"" } else { "" },
                        esc(pic)
                    )
                })
            })
            .ok_or_else(|| format!("the layout of the picture decoration {name}: its picture"))?,
    };
    let tooltip = lf(n, "tooltip")
        .and_then(|t| t.text())
        .filter(|_| o.platform)
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let grid = n
        .attribute("groupHAlign")
        .filter(|_| o.platform)
        .map(|a| format!(" gridHAlign=\"{}\"", esc(a)))
        .unwrap_or_default();
    let background = lf(data, "backgroundShowMode")
        .and_then(|b| b.text())
        .map(|b| {
            format!(
                "<hlfl:backgroundShowMode>{}</hlfl:backgroundShowMode>",
                esc(b)
            )
        })
        .unwrap_or_default();
    let width = n
        .attribute("width")
        .map(|v| format!(" width=\"{}\"", esc(v)))
        .unwrap_or_default();
    let height = n
        .attribute("height")
        .map(|v| format!(" height=\"{}\"", esc(v)))
        .unwrap_or_default();
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    let cm = context_menu_name(n)
        .ok_or_else(|| format!("the context menu of the picture decoration {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\"{attrs}>{tooltip}{pic}{background}<hlfl:e formItem=\"{n_esc}\" skip=\"true\"><hlfl:cats>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe{width} minWidth=\"1\"{height} minHeight=\"1\"{grid}/><hlfl:ewcm>\
<hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn free_addition(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let elem = match n.attribute("kind") {
        Some("SearchStringRepresentation") => {
            "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">"
                .to_string()
        }
        Some("ViewStatusRepresentation") => "<hlfl:elem xsi:type=\"hlfl:ViewStatus\">".to_string(),
        k => return Err(format!("the layout of the addition {name} ({k:?})")),
    };
    let width = if n.attribute("kind") == Some("ViewStatusRepresentation") {
        30
    } else {
        10
    };
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    let cm =
        context_menu_name(n).ok_or_else(|| format!("the context menu of the addition {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "{elem}<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe \
width=\"{width}\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn items(o: &mut Out, node: Node, parent: &str, form: &Form) -> Result<(), String> {
    for n in node.children().filter(|n| n.is_element()) {
        let name = n.attribute("name").unwrap_or_default();
        if form.hidden.contains(name) {
            continue;
        }
        match n.tag_name().name() {
            "event" | "addProps" | "navigator" | "autoCommandBar" | "title" | "tooltip"
            | "commands" | "predefined" | "usualData" | "pageData" | "pagesData" | "menuData"
            | "titleTxtClr" | "titleFnt" => {}
            "field" => match n.attribute("kind") {
                Some("CalendarField") => calendar(o, n, parent)?,
                Some("PlannerField") => planner(o, n, parent)?,
                Some("ChartField") => chart(o, n, parent)?,
                Some("PeriodField") => period(o, n, parent)?,
                Some("SpreadsheetDocumentField") => spreadsheet(o, n, parent)?,
                Some("RadioButtonField") => radio(o, n, parent, form)?,
                Some("PictureField") => image(o, n, parent)?,
                Some("HTMLDocumentField") => document(o, n, parent, "HTML", form)?,
                Some("FormattedDocumentField") => document(o, n, parent, "FormattedDoc", form)?,
                _ => field(o, n, parent, form)?,
            },
            "table" => table(o, n, parent, form)?,
            "group" if n.attribute("kind") == Some("UsualGroup") => {
                let start = o.xml.len();
                usual_group(o, n, parent, form)?;
                if o.platform && n.attribute("visible") == Some("false") {
                    let own = format!("<hlfl:e formItem=\"{}\"", esc(name));
                    let mut out = String::with_capacity(o.xml.len() - start + 256);
                    let mut rest = &o.xml[start..];
                    while let Some(at) = rest.find("<hlfl:e formItem=\"") {
                        let head = &rest[..at];
                        let tail = &rest[at..];
                        let prefix = "<hlfl:e formItem=\"".len();
                        let close = tail[prefix..]
                            .find('"')
                            .map_or(tail.len(), |e| prefix + e + 1);
                        out.push_str(head);
                        out.push_str(&tail[..close]);
                        let menu = head.ends_with("<hlfl:elem xsi:type=\"hlfl:ContextMenu\">");
                        let marked = tail[close..]
                            .split_once('>')
                            .is_some_and(|(a, _)| a.contains("groupVisible="));
                        if tail.starts_with(&own) && tail[own.len()..].starts_with(['/', '>', ' '])
                        {
                            out.push_str(" visible=\"false\" groupVisible=\"false\"");
                        } else if !menu && !marked {
                            out.push_str(" groupVisible=\"false\"");
                        }
                        rest = &tail[close..];
                    }
                    out.push_str(rest);
                    o.xml.truncate(start);
                    o.xml.push_str(&out);
                }
            }
            "group" if n.attribute("kind") == Some("Pages") => pages(o, n, parent, form)?,
            "group" if n.attribute("kind") == Some("CommandBar") => {
                command_bar_group(o, n, node, parent, form)?
            }
            "button" if n.attribute("kind") == Some("UsualButton") => {
                usual_button(o, n, parent, form)?
            }
            "button" if n.attribute("kind") == Some("Hyperlink") => {
                hyperlink_button(o, n, parent, form)?
            }
            "decoration" if n.attribute("kind") == Some("Label") => label_decoration(o, n, parent)?,
            "decoration" if n.attribute("kind") == Some("Picture") => {
                picture_decoration(o, n, parent)?
            }
            "addition" => free_addition(o, n, parent)?,
            other => return Err(format!("the layout of the item {name} ({other})")),
        }
    }
    Ok(())
}

fn has_items(g: Node, form: &Form) -> bool {
    g.children().any(|c| {
        c.is_element()
            && matches!(
                c.tag_name().name(),
                "field" | "table" | "group" | "button" | "decoration"
            )
            && c.attribute("userVisible") != Some("false")
            && !form
                .hidden
                .contains(c.attribute("name").unwrap_or_default())
            && !(c.tag_name().name() == "group"
                && c.attribute("kind") == Some("UsualGroup")
                && !has_items(c, form))
    })
}

fn usual_group(o: &mut Out, g: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    if !has_items(g, form) {
        return Ok(());
    }
    let refuse = |what: &str| Err(format!("the layout of the usual group {name} ({what})"));
    let data = lf(g, "usualData")
        .ok_or_else(|| format!("the layout of the usual group {name} without its data"))?;
    let repres =
        data.attribute("repres")
            .unwrap_or(if o.platform { "WeakSeparation" } else { "None" });
    let behavior = match data.attribute("bhv") {
        None | Some("Auto") => "Usual",
        Some(b) => b,
    };
    let shown = data.attribute("showTitle") != Some("false");
    let grouping = data.attribute("grouping").unwrap_or(if o.platform {
        "HorizontalIfPossible"
    } else {
        "Vertical"
    });
    let managed = match data.attribute("mngRepres") {
        None => false,
        Some("Button") => true,
        Some(m) => return refuse(&format!("the managed representation {m}")),
    };
    if data.attribute("united").is_some_and(|u| u != "false") {
        return refuse("united");
    }
    let tooltip = lf(g, "tooltip")
        .and_then(|t| t.text())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    let stretch = g
        .attribute("horStretch")
        .map(|v| format!(" horStretch=\"{}\"", esc(v)))
        .unwrap_or_default()
        + &g.attribute("verStretch")
            .map(|v| format!(" verStretch=\"{}\"", esc(v)))
            .unwrap_or_default();
    let grouping = match grouping {
        "AutoScreenTypeSensitive" => "AlwaysHorizontal",
        g => g,
    };
    let h_align = data
        .attribute("hAlign")
        .filter(|_| o.platform)
        .map(|a| format!(" hAlign=\"{}\"", esc(a)))
        .unwrap_or_default();
    let spacing = g
        .ancestors()
        .filter(|a| a.has_tag_name((NS_LF, "group")))
        .find_map(|a| lf(a, "usualData").and_then(|d| d.attribute("verticalSpacing")))
        .or_else(|| g.document().root_element().attribute("verticalSpacing"))
        .filter(|_| o.platform)
        .map(|a| format!(" verticalSpacing=\"{}\"", esc(a)))
        .unwrap_or_default();
    let h_spacing = data
        .attribute("horizontalSpacing")
        .filter(|_| o.platform)
        .map(|a| format!(" horizontalSpacing=\"{}\"", esc(a)))
        .unwrap_or_default();
    let v_align = data
        .attribute("vAlign")
        .filter(|_| o.platform)
        .unwrap_or("Auto");
    let fg = format!(
        "<hlfl:fg grouping=\"{}\"{h_spacing}{spacing}{h_align} vAlign=\"{}\"/>",
        esc(grouping),
        esc(v_align)
    );
    let grid = if o.platform {
        let mut fe = String::new();
        for (from, to) in [
            ("height", "height"),
            ("groupHAlign", "gridHAlign"),
            ("groupVAlign", "gridVAlign"),
        ] {
            if let Some(a) = g.attribute(from) {
                fe.push_str(&format!(" {to}=\"{}\"", esc(a)));
            }
        }
        if fe.is_empty() {
            fe
        } else {
            format!("<hlfl:fe{fe}/>")
        }
    } else {
        String::new()
    };
    let format = data
        .attribute("format")
        .map(|f| format!(" formatString=\"{}\"", esc(f)))
        .unwrap_or_default();
    let repr = match repres {
        "None" => "",
        "WeakSeparation" => " repr=\"NoneBigTitle\"",
        "NormalSeparation" if data.attribute("united") == Some("false") => " repr=\"NoneBigTitle\"",
        "NormalSeparation" => " repr=\"Margin\"",
        "StrongSeparation" => " repr=\"LeftLine\"",
        r => return refuse(&format!("the representation {r}")),
    };
    let through = data.attribute("throughAlign") != Some("Use");
    let united = if data.attribute("united") == Some("false") {
        " united=\"false\""
    } else {
        ""
    };
    if !shown {
        if behavior != "Usual" || managed {
            return refuse(&format!("the behaviour {behavior} without its title"));
        }
        let through = if repres != "None" && through {
            " throughAlign=\"false\""
        } else {
            ""
        };
        o.item(
            name,
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:LogGroup\"{format}{repr}{stretch}{through}{united}>{}<hlfl:fnt \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>{tooltip}<hlfl:e \
formItem=\"{n_esc}\"/>{grid}{fg}</hlfl:elem>",
                colors(data)
            ),
        );
        return items(o, g, name, form);
    }
    let title = lf(g, "title").and_then(|t| t.text()).unwrap_or_default();
    let wraps = title.contains(' ');
    let (bhv, icon) = match (behavior, managed) {
        ("Usual", false) => ("", ""),
        ("PopUp", false) if repres == "None" => (" behavior=\"PopUp\"", ""),
        ("Collapsible", false) => (" behavior=\"Collapsible\"", ""),
        ("PopUp" | "Collapsible", true) => {
            if behavior == "PopUp" {
                (" behavior=\"PopUp\"", " behaviorIcon=\"true\"")
            } else {
                (" behavior=\"Collapsible\"", " behaviorIcon=\"true\"")
            }
        }
        (b, m) => return refuse(&format!("the behaviour {b}, managed {m}")),
    };
    let margin = if data.attribute("leftMargin") == Some("false") {
        " collapsibleLeftMargin=\"false\""
    } else {
        ""
    };
    let through = if through && !(repres == "None" && (o.platform || behavior == "Usual")) {
        " throughAlign=\"false\""
    } else {
        ""
    };
    let untitled = o.platform && lf(g, "title").is_none();
    let title_look = {
        let mut look = String::new();
        if let Some(style) = lf(g, "titleTxtClr")
            .and_then(|c| c.text())
            .and_then(|t| t.split_once(':'))
            .map(|(_, s)| s)
        {
            look.push_str(&format!(
                "<hlfl:txtClr xmlns:d6p1=\"http://v8.1c.ru/8.1/data/ui/style\">d6p1:{}</hlfl:txtClr>",
                esc(style)
            ));
        }
        if let Some(f) = lf(g, "titleFnt") {
            look.push_str(&f.document().input_text()[f.range()].replacen(
                "<lf:titleFnt",
                "<hlfl:fnt",
                1,
            ));
        }
        look
    };
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" showTitle=\"true\"{format}{repr}{stretch}{through}{united}{bhv}{icon}{margin}>\
{title_look}{tooltip}<hlfl:e formItem=\"{n_esc}\"/>{fg}</hlfl:elem>"
        ),
    );
    let title_font = lf(g, "titleFnt")
        .map(|f| f.document().input_text()[f.range()].replacen("<lf:titleFnt", "<hlfl:fnt", 1))
        .unwrap_or_default();
    let popup = behavior == "PopUp";
    let panel = format!("{name}#panel");
    let label_format = data
        .attribute("format")
        .map(|f| format!(" format=\"{}\"", esc(f)))
        .unwrap_or_default();
    let cats = |anchor: bool| {
        if wraps {
            format!(
                "<hlfl:item>Title</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item>{}<hlfl:item>SlaveVisibility</hlfl:item>\
<hlfl:item>GroupTitle</hlfl:item>",
                if anchor {
                    "<hlfl:item>Anchor</hlfl:item>"
                } else {
                    ""
                }
            )
        } else {
            format!(
                "<hlfl:item>Title</hlfl:item><hlfl:item>Primary</hlfl:item>{}<hlfl:item>SlaveVisibility</hlfl:item>\
<hlfl:item>GroupTitle</hlfl:item>",
                if anchor {
                    "<hlfl:item>Anchor</hlfl:item>"
                } else {
                    ""
                }
            )
        }
    };
    let title_fe = |anchor: bool| {
        format!(
            "<hlfl:fe maxWidth=\"40\"{} gridHAlign=\"Left\" gridVAlign=\"Center\"{}/>",
            if wraps { " stretch=\"Hor\"" } else { "" },
            if anchor {
                format!(" anchorName=\"{}\"", esc(&panel))
            } else {
                String::new()
            }
        )
    };
    if managed {
        let title_group = format!("{name}#titleGroup");
        o.item(
            &title_group,
            Some(name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:LogGroup\" role=\"HyperlinkButtonGroupRole\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>SlaveVisibility</hlfl:item><hlfl:item>GroupTitle</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe{} gridHAlign=\"Left\" gridVAlign=\"Center\"/><hlfl:fg grouping=\"AlwaysHorizontal\" horizontalSpacing=\"None\"/></hlfl:elem>",
                if wraps { " stretch=\"Hor\"" } else { "" }
            ),
        );
        o.item(
            &format!("{name}#titleBtn"),
            Some(&title_group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\" keepOriginalSize=\"true\"><hlfl:pic url=\"v8res://core/hideshow.zip\"/>\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>BehaviorIcon</hlfl:item><hlfl:item>SlaveVisibility</hlfl:item></hlfl:cats>\
</hlfl:e><hlfl:fe gridVAlign=\"Center\"/></hlfl:elem>"
            ),
        );
        o.item(
            &format!("{name}#title"),
            Some(&title_group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{label_format} pseudoHyperlink=\"true\">{tooltip}<hlfl:e formItem=\"{n_esc}\">\
<hlfl:title>{}</hlfl:title><hlfl:cats>{}</hlfl:cats></hlfl:e>{}</hlfl:elem>",
                esc(title),
                cats(popup),
                title_fe(popup)
            ),
        );
    } else if popup {
        o.item(
            &format!("{name}#title"),
            Some(name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"true\">{tooltip}<hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title>\
<hlfl:cats>{}</hlfl:cats></hlfl:e>{}</hlfl:elem>",
                esc(title),
                cats(true),
                title_fe(true)
            ),
        );
    } else {
        let hyper = if behavior == "Collapsible" {
            " hyper=\"true\""
        } else {
            ""
        };
        o.item(
            &format!("{name}#title"),
            Some(name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{label_format}{hyper}>{title_font}{tooltip}<hlfl:e formItem=\"{n_esc}\">{}\
<hlfl:cats>{}</hlfl:cats></hlfl:e>{}</hlfl:elem>",
                if untitled {
                    String::new()
                } else {
                    format!("<hlfl:title>{}</hlfl:title>", esc(title))
                },
                cats(false),
                title_fe(false)
            ),
        );
    }
    if !popup {
        return items(o, g, name, form);
    }
    o.item(
        &panel,
        Some(name),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:SeparatePanel\"{stretch} apr=\"PopUp\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats>\
<hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe anchorName=\"{p}\"/>{fg}</hlfl:elem>",
            p = esc(&panel)
        ),
    );
    items(o, g, &panel, form)?;
    o.item(
        &format!("{name}#CloseBtn"),
        Some(&panel),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\" pictureSize=\"AutoSizeIgnoreScale\"><hlfl:tooltip>Закрыть</hlfl:tooltip>\
<hlfl:pic gx=\"0\" url=\"v8res://core/CloseMedium.zip\"/><hlfl:hoverPic gx=\"0\" url=\"v8res://core/CloseMedium_Hover.zip\"/>\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>CloseBtnImage</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>"
        ),
    );
    Ok(())
}

fn calendar(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "calendarData")
        .ok_or_else(|| format!("the layout of the calendar {name} without its data"))?;
    if !untitled(o, n) {
        return Err(format!("the layout of the calendar {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"),
    );
    let sel = data
        .attribute("dateSel")
        .map(|v| format!(" dateSel=\"{}\"", esc(v)))
        .unwrap_or_default();
    let size = |a: &str| data.attribute(a).unwrap_or("10").to_string();
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Calendar\"{sel}><hlfl:brd width=\"1\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" \
xsi:type=\"ControlBorderType\">Single</style></hlfl:brd>{}<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" stretch=\"Hor\"/><hlfl:ewcm><hlfl:cm>{}\
</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            colors(data),
            size("width"),
            size("height"),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn chart(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "chartData")
        .ok_or_else(|| format!("the layout of the chart {name} without its data"))?;
    if !untitled(o, n) {
        return Err(format!("the layout of the chart {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Chart\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            data.attribute("width").unwrap_or("50"),
            data.attribute("height").unwrap_or("10"),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn period(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    if !untitled(o, n) {
        return Err(format!("the layout of the period {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Period\"><hlfl:brd width=\"1\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" \
xsi:type=\"ControlBorderType\">Single</style></hlfl:brd><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn spreadsheet(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    if !untitled(o, n) {
        return Err(format!(
            "the layout of the spreadsheet document {name} with its title"
        ));
    }
    let data = lf(n, "spereadsheetData");
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"
        ),
    );
    let mut attrs = String::new();
    if data.and_then(|d| d.attribute("showHorScroll")) == Some("true") {
        attrs.push_str(" horScroll=\"UseAlways\"");
    }
    if data.and_then(|d| d.attribute("showVerScroll")) == Some("true") {
        attrs.push_str(" verScroll=\"UseAlways\"");
    }
    if let Some(sel) = data.and_then(|d| d.attribute("selectionMode")) {
        attrs.push_str(&format!(" selShow=\"{}\"", esc(sel)));
    }
    if data.and_then(|d| d.attribute("startDrag")) != Some("false") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if data.and_then(|d| d.attribute("drag")) != Some("false") {
        attrs.push_str(" drag=\"true\"");
    }
    let def = if n.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let width = data.and_then(|d| d.attribute("width")).unwrap_or("100");
    let height = data.and_then(|d| d.attribute("height")).unwrap_or("10");
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Moxel\"{attrs}><hlfl:e formItem=\"{n_esc}\"{def}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(width),
            esc(height),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn planner(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "plannerData")
        .ok_or_else(|| format!("the layout of the planner {name} without its data"))?;
    if !untitled(o, n) {
        return Err(format!("the layout of the planner {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let link = if data.attribute("dimensionItemHyperlink") == Some("true") {
        " dimensionItemHyperlink=\"true\""
    } else {
        ""
    };
    let size = |a: &str, d: &'static str| data.attribute(a).unwrap_or(d).to_string();
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Planner\"{link}><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            size("width", "10"),
            size("height", "1"),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

pub(crate) fn list_width(t: Node, hidden: &BTreeSet<String>, extra: usize) -> String {
    let columns = t
        .children()
        .filter(|c| {
            (c.has_tag_name((NS_LF, "field"))
                || (c.has_tag_name((NS_LF, "group")) && c.attribute("kind") == Some("ColumnGroup")))
                && c.attribute("userVisible") != Some("false")
                && !hidden.contains(c.attribute("name").unwrap_or_default())
        })
        .count()
        + extra;
    match t.attribute("width") {
        Some(w) => w.to_string(),
        None => (12 * columns + 4).clamp(40, 88).to_string(),
    }
}

fn table(o: &mut Out, t: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = t.attribute("name").unwrap_or_default();
    if is_collection_table(t)
        || lf(t, "tdp").is_none()
            && collection_attr(form, o.desc, t).is_some_and(|(_, a)| a.is_none())
    {
        return collection_table(o, t, parent, form);
    }
    if !is_list_table(t) {
        return Err(format!(
            "the layout of the table {name} (not of a dynamic list)"
        ));
    }
    let own_bar = match t.attribute("commandBarLocation") {
        Some("None") => None,
        _ => {
            let bar = form_group_bar(t)
                .filter(|_| super::session::window_interface(form.cfg) != "Версия8_5");
            match bar {
                Some(b) => Some(b),
                None => {
                    return Err(format!(
                        "the layout of the table {name} with a command bar of its own"
                    ));
                }
            }
        }
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let group = format!("{name}#group");
    table_rich(o, form, t, name, parent);
    o.item(
        &group,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" horStretch=\"true\" role=\"TableGroupRole\"><hlfl:e formItem=\"{n_esc}\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );
    if let Some(bar) = own_bar {
        command_bar_with(o, bar, t, &group, form, true)?;
    }
    let status = t.attribute("viewStatusLocation") != Some("None");
    for p in lf_all(t, "predefined") {
        for c in p
            .children()
            .filter(|c| status && c.has_tag_name((NS_LF, "viewStatusRepresentationRef")))
        {
            let v = c.attribute("name").unwrap_or_default();
            let v_rich = format!("{v}#richGroup");
            let width = t
                .attribute("width")
                .map(|w| format!(" width=\"{}\"", esc(w)))
                .unwrap_or_default();
            o.item(
                &v_rich,
                Some(&group),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{}\"/><hlfl:fe{width} stretch=\"Hor\"/>\
</hlfl:elem>",
                    esc(v)
                ),
            );
            o.item(
                v,
                Some(&v_rich),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ViewStatus\"><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe width=\"30\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                    esc(v)
                ),
            );
        }
    }
    let menu =
        context_menu_name(t).ok_or_else(|| format!("the context menu of the table {name}"))?;
    let mut attrs = String::new();
    if t.attribute("rowsSelection") == Some("SingleRow") {
        attrs.push_str(" sel=\"SingleRow\"");
    }
    if let Some(v) = t.attribute("rowSelection") {
        attrs.push_str(&format!(" rowSel=\"{}\"", esc(v)));
    }
    attrs.push_str(&header_and_lines(t));
    attrs.push_str(" fixedLeft=\"4294967295\" fixedRight=\"4294967295\"");
    if t.attribute("useAltRowColorBWA") == Some("false") {
        attrs.push_str(" altRowColorBWD=\"false\"");
    }
    if t.attribute("autoInsert") == Some("true") {
        attrs.push_str(" autoInsert=\"true\"");
    }
    if let Some(v) = t.attribute("initTreeView") {
        attrs.push_str(&format!(" initTreeView=\"{}\"", esc(v)));
    }
    if t.attribute("startDrag") == Some("true") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if t.attribute("drag") == Some("true") {
        attrs.push_str(" drag=\"true\"");
    }
    let rows = t.attribute("rowsCount");
    if let Some(v) = rows {
        attrs.push_str(&format!(" rowsCount=\"{}\"", esc(v)));
    }
    if lf(t, "rowsPicProp").is_some() {
        attrs.push_str(" filledRowsPictureProperty=\"true\"");
    }
    match t.attribute("repres") {
        None => attrs.push_str(" repres=\"HierarchicalList\""),
        Some("Tree") => attrs.push_str(" repres=\"Tree\""),
        Some(_) => {}
    }
    let choice = t.attribute("choiceMode") == Some("true");
    if choice {
        attrs.push_str(" choiceMode=\"true\"");
    }
    let width = list_width(t, form.hidden, 0);
    let height = if rows.is_some() {
        "maxHeight=\"50\""
    } else {
        "height=\"16\""
    };
    let border = if rows.is_some() || t.attribute("useAltRowColorBWA") == Some("false") {
        "<hlfl:brdClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:BorderColor</hlfl:brdClr>"
    } else {
        ""
    };
    let def = if t.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    o.item(
        name,
        Some(&group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Table\"{attrs}>{}{border}<hlfl:e formItem=\"{n_esc}\"{def}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{width}\" {height} stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            rows_picture(t),
            esc(menu)
        ),
    );
    let fixed = |c: &Node| c.attribute("fixedInTable") == Some("Left");
    if let Some(c) =
        lf_all(t, "field").find(|c| c.attribute("fixedInTable").is_some_and(|f| f != "Left"))
    {
        return Err(format!(
            "the layout of the column {} fixed on the right",
            c.attribute("name").unwrap_or_default()
        ));
    }
    for c in lf_all(t, "field").filter(fixed) {
        column(o, c, name, form)?;
    }
    for c in t.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" if !fixed(&c) => column(o, c, name, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") => {
                column_group(o, c, name, form)?
            }
            _ => {}
        }
    }
    for p in lf_all(t, "predefined") {
        for m in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
        {
            let m_name = m.attribute("name").unwrap_or_default();
            o.item(
                m_name,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m_name)
                ),
            );
            let mut variants: Vec<&str> = Vec::new();
            if search_nowhere(t) {
                variants.push("nowhere");
            }
            if choice {
                variants.push("choice");
            }
            for b in m.children().filter(|n| n.is_element()) {
                button(o, b, m_name, Place::Menu, form, false, &variants)?;
            }
        }
    }
    Ok(())
}

const FORM_COMMAND_GROUPS: &str = "0:02023637-7868-4a5f-8576-835a76e0c9ba";
const GLOBAL_COMMAND_GROUPS: &str = "0:2ef6d6fa-847a-485e-8684-d37a3ab5efb8";

fn cmd_groups_of<'a, 'i>(g: Node<'a, 'i>) -> Option<&'a str> {
    lf(g, "buttonsData")
        .and_then(|d| lf(d, "cmdGroups"))
        .and_then(|c| c.text())
}

fn form_group_bar<'a, 'i>(t: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    lf_all(t, "predefined")
        .flat_map(|p| p.children())
        .find(|c| c.has_tag_name((NS_LF, "autoCommandBar")))
        .filter(|b| {
            b.children().any(|c| {
                c.has_tag_name((NS_LF, "group")) && cmd_groups_of(c) == Some(FORM_COMMAND_GROUPS)
            })
        })
}

fn is_dynamic_list_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children()
            .any(|c| c.text().is_some_and(|x| x.ends_with(":DynamicList")))
    })
}

fn is_collection_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children().any(|c| {
            c.text().is_some_and(|x| {
                x.ends_with(":FormDataCollection")
                    || x.ends_with(":FormDataStructureAndCollection")
                    || x == "v8:ValueListType"
                    || x.starts_with("dcsset:")
                    || x == "dcscor:Appearance"
            })
        })
    })
}

fn composer_type(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children().any(|c| {
            c.text()
                .is_some_and(|x| x.starts_with("dcsset:") || x.starts_with("dcscor:"))
        })
    })
}

fn is_composer_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children().any(|c| {
            c.text()
                .is_some_and(|x| x.starts_with("dcsset:") || x == "dcscor:Appearance")
        })
    })
}

fn is_record_set_table(t: Node) -> bool {
    lf(t, "tdp").is_some_and(|d| {
        d.children().any(|c| {
            c.text()
                .is_some_and(|x| x.ends_with(":FormDataStructureAndCollection"))
        })
    }) || lf(t, "propName")
        .and_then(|p| p.text())
        .is_some_and(|p| p.contains(".REGISTERRECORDS."))
}

fn collection_attr<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    n: Node,
) -> Option<(&'c md_model::Child, Option<&'c md_model::Child>)> {
    let (o, field) = data_object(form, desc, n)?;
    let (section, attr) = match field.split_once('.') {
        Some((s, a)) => (s.to_string(), Some(a.to_string())),
        None => (field, None),
    };
    let ts = o.children.iter().find(|c| {
        c.tag == ChildTag::TabularSection
            && bsl_prim::fold_name(&c.name) == bsl_prim::fold_name(&section)
    })?;
    let a = attr.and_then(|a| {
        ts.children.iter().find(|c| {
            c.tag == ChildTag::Attribute && bsl_prim::fold_name(&c.name) == bsl_prim::fold_name(&a)
        })
    });
    Some((ts, a))
}

fn checks_filling(c: &md_model::Child) -> bool {
    matches!(c.prop("FillChecking"), Some(Value::Text(t)) if t == "ShowError")
}

fn collection_table(o: &mut Out, t: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = t.attribute("name").unwrap_or_default();
    let barless = t.attribute("commandBarLocation") == Some("None");
    let bottom = match t.attribute("commandBarLocation") {
        None | Some("None") | Some("Top") => false,
        Some("Bottom") => true,
        Some(l) => {
            return Err(format!(
                "the layout of the table {name} with its command bar {l}"
            ));
        }
    };
    let shown = |attr: &str| match t.attribute(attr) {
        None => Ok(true),
        Some("None") => Ok(false),
        Some(l) => Err(format!(
            "the layout of the table {name} with its {attr} {l}"
        )),
    };
    let (search, status) = (shown("searchStringLocation")?, shown("viewStatusLocation")?);
    let desc = o.desc;
    let prop = |attr: &str, tag: &str| {
        t.attribute(attr)
            .map(str::to_string)
            .or_else(|| desc_prop(desc, name, tag))
    };
    let own_width = prop("width", "Width");
    let layout_width = desc_attr(desc, name, "layoutWidth").filter(|_| o.platform);
    let status_width = own_width.is_some() || (layout_width.is_none() && !is_composer_table(t));
    let width = own_width.or(layout_width).unwrap_or_else(|| {
        if is_composer_table(t) && form.report_variant() {
            "76".to_string()
        } else if is_composer_table(t) && o.platform {
            list_width(t, form.hidden, 0)
        } else if is_composer_table(t) {
            let sum: u32 = t
                .descendants()
                .filter(|c| c.has_tag_name((NS_LF, "field")))
                .map(|c| match c.attribute("kind") {
                    Some("CheckBoxField") => 1,
                    _ => lf(c, "inputData")
                        .and_then(|d| d.attribute("width"))
                        .and_then(|w| w.parse().ok())
                        .unwrap_or(15),
                })
                .sum();
            sum.max(40).to_string()
        } else {
            "40".to_string()
        }
    });
    let width = width.as_str();
    let rows = prop("rowsCount", "HeightInTableRows");
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let group = format!("{name}#group");
    table_rich(o, form, t, name, parent);
    o.item(
        &group,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" horStretch=\"true\" role=\"TableGroupRole\"><hlfl:e formItem=\"{n_esc}\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );
    let bar = lf_all(t, "predefined")
        .flat_map(|p| p.children())
        .find(|c| c.has_tag_name((NS_LF, "autoCommandBar")));
    let refs: Vec<Node> = lf_all(t, "predefined").flat_map(|p| p.children()).collect();
    let write_bar = |o: &mut Out| -> Result<(), String> {
        let bar =
            bar.ok_or_else(|| format!("the layout of the table {name} without its command bar"))?;
        let bar_name = bar.attribute("name").unwrap_or_default();
        o.item(
            bar_name,
            Some(&group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:CommandBar\" source=\"{n_esc}\"><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary\
</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe{} stretch=\"Hor\"/></hlfl:elem>",
                esc(bar_name),
                if bottom || prop("width", "Width").is_none() {
                    String::new()
                } else {
                    format!(" width=\"{}\"", esc(width))
                }
            ),
        );
        let variants: &[&str] = if is_composer_table(t) {
            &["composer"]
        } else {
            &[]
        };
        let (right, left): (Vec<Node>, Vec<Node>) = bar
            .children()
            .filter(|c| c.is_element() && !is_bar_search(*c))
            .partition(|b| o.platform && is_right(*b));
        for b in left {
            button(o, b, bar_name, Place::TableBar, form, false, variants)?;
        }
        if o.platform && search {
            for c in bar.children().filter(|c| is_bar_search(*c)) {
                let s = c.attribute("name").unwrap_or_default();
                o.item(
                    &format!("{bar_name}{s}"),
                    Some(bar_name),
                    &format!(
                        "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                        esc(s)
                    ),
                );
            }
        }
        for b in right {
            button(o, b, bar_name, Place::TableBar, form, false, variants)?;
        }
        let bar_autofill =
            lf(bar, "autoMenuData").and_then(|d| d.attribute("fillStd")) != Some("false");
        for c in refs.iter().filter(|c| {
            search
                && bar_autofill
                && !is_record_set_table(t)
                && !is_composer_table(t)
                && c.has_tag_name((NS_LF, "searchStringRepresentationRef"))
        }) {
            let s = c.attribute("name").unwrap_or_default();
            o.item(
                &format!("{bar_name}{s}"),
                Some(bar_name),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                    esc(s)
                ),
            );
        }
        Ok(())
    };
    if !bottom && !barless {
        write_bar(o)?;
    }
    let own: Vec<Node> = t
        .children()
        .filter(|c| o.platform && c.has_tag_name((NS_LF, "viewStatusRepresentation")))
        .collect();
    for c in refs.iter().chain(own.iter()).filter(|c| {
        status
            && (c.has_tag_name((NS_LF, "viewStatusRepresentationRef"))
                || c.has_tag_name((NS_LF, "viewStatusRepresentation")))
    }) {
        let v = c.attribute("name").unwrap_or_default();
        let v_rich = format!("{v}#richGroup");
        o.item(
            &v_rich,
            Some(&group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{}\"/><hlfl:fe{} stretch=\"Hor\"/>\
</hlfl:elem>",
                esc(v),
                if status_width {
                    format!(" width=\"{}\"", esc(width))
                } else {
                    String::new()
                }
            ),
        );
        o.item(
            v,
            Some(&v_rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:ViewStatus\"><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe width=\"30\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                esc(v)
            ),
        );
    }
    let mut attrs = String::from(" inplEdit=\"true\"");
    let tree = t
        .attribute("initTreeView")
        .filter(|_| is_composer_table(t))
        .map(|v| format!(" initTreeView=\"{}\"", esc(v)));
    let tree_late = form.report_variant();
    if !tree_late && let Some(v) = &tree {
        attrs.push_str(v);
    }
    for (attr, v) in [
        ("changeRowSet", t.attribute("changeRowSet")),
        ("changeRowOrder", t.attribute("changeRowOrder")),
    ] {
        if v == Some("false") {
            attrs.push_str(&format!(" {attr}=\"false\""));
        }
    }
    if t.attribute("rowsSelection") == Some("SingleRow") {
        attrs.push_str(" sel=\"SingleRow\"");
    }
    if let Some(v) = prop("rowSelection", "RowSelectionMode") {
        attrs.push_str(&format!(" rowSel=\"{}\"", esc(&v)));
    }
    attrs.push_str(&header_and_lines(t));
    attrs.push_str(" fixedLeft=\"4294967295\" fixedRight=\"4294967295\"");
    if t.attribute("useAltRowColorBWA") == Some("false") {
        attrs.push_str(" altRowColorBWD=\"false\"");
    }
    if tree_late {
        if t.attribute("useAltRowColorBWA") == Some("true") {
            attrs.push_str(" altRowColor=\"true\" altRowColorBWD=\"true\"");
        }
        if let Some(v) = &tree {
            attrs.push_str(v);
        }
    }
    if prop("autoInsert", "AutoInsertNewRow").as_deref() == Some("true") {
        attrs.push_str(" autoInsert=\"true\"");
    }
    let filling = collection_attr(form, o.desc, t).is_some_and(|(ts, _)| checks_filling(ts));
    let incomplete = |attr: &str, tag: &str| match prop(attr, tag).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => filling,
    };
    if incomplete("autoMarkIncomplete", "AutoMarkIncomplete") {
        attrs.push_str(" autoMarkNotcompleted=\"true\"");
    }
    if incomplete("autoAddIncomplete", "AutoAddIncomplete") {
        attrs.push_str(" autoInsertNotcompleted=\"true\"");
    }
    if let Some(v) = t.attribute("initRowActivation") {
        attrs.push_str(&format!(" initRowActivation=\"{}\"", esc(v)));
    }
    if let Some(v) = t.attribute("rowActionsShowType") {
        attrs.push_str(&format!(" rowActionsShowType=\"{}\"", esc(v)));
    }
    if prop("startDrag", "EnableStartDrag").as_deref() == Some("true") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if prop("drag", "EnableDrag").as_deref() == Some("true") {
        attrs.push_str(" drag=\"true\"");
    }
    let tree_table = t.attribute("repres") == Some("Tree");
    let row_use = t
        .attribute("currentRowUse")
        .map(|v| format!(" currentRowUse=\"{}\"", esc(v)));
    if !tree_table && let Some(v) = &row_use {
        attrs.push_str(v);
    }
    if let Some(v) = t.attribute("initListView") {
        attrs.push_str(&format!(" initListView=\"{}\"", esc(v)));
    }
    if t.attribute("useOutput") == Some("Disable") {
        attrs.push_str(" output=\"false\"");
    }
    if let Some(r) = &rows {
        attrs.push_str(&format!(" rowsCount=\"{}\"", esc(r)));
    }
    if t.attribute("repres").is_none() && (is_record_set_table(t) || is_composer_table(t)) {
        attrs.push_str(" repres=\"HierarchicalList\"");
    }
    if tree_table {
        attrs.push_str(" repres=\"Tree\"");
        if let Some(v) = &row_use {
            attrs.push_str(v);
        }
    }
    if (is_composer_table(t) || o.platform) && t.attribute("choiceMode") == Some("true") {
        attrs.push_str(" choiceMode=\"true\"");
    }
    if lf(t, "rowsPicProp").is_some() {
        attrs.push_str(" filledRowsPictureProperty=\"true\"");
    }
    let rows_pic = rows_picture(t);
    let web_border = lf(t, "brdClr")
        .and_then(|b| b.text())
        .and_then(|v| v.split_once(':'))
        .filter(|_| o.platform)
        .filter(|(p, _)| {
            lf(t, "brdClr").and_then(|b| b.lookup_namespace_uri(Some(p)))
                == Some("http://v8.1c.ru/8.1/data/ui/colors/web")
        })
        .map(|(_, c)| {
            format!(
                "<hlfl:brdClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/colors/web\">d5p1:{}</hlfl:brdClr>",
                esc(c)
            )
        });
    let border = if let Some(b) = &web_border {
        b.as_str()
    } else if lf(t, "brdClr").is_some() || desc_prop(desc, name, "BorderColor").is_some() {
        "<hlfl:brdClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:BorderColor</hlfl:brdClr>"
    } else {
        ""
    };
    let table_ro = t.attribute("readOnly") == Some("true")
        || (is_composer_table(t)
            && t.attribute("choiceMode") == Some("true")
            && lf(t, "propName")
                .and_then(|p| p.text())
                .is_some_and(|p| p.contains('.'))
            && !lf(t, "tdp").is_some_and(|d| {
                d.children()
                    .any(|c| c.text().is_some_and(|x| x.ends_with(":Settings")))
            }));
    let read_only = if table_ro && is_composer_table(t) && t.attribute("readOnly") != Some("true") {
        " readOnly=\"true\""
    } else if table_ro {
        " readOnly=\"true\" groupReadOnly=\"true\""
    } else {
        ""
    };
    let def = if t.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let own_height = t
        .attribute("height")
        .filter(|_| o.platform)
        .map(|h| format!("height=\"{}\"", esc(h)));
    let height = if rows.is_some() {
        "maxHeight=\"50\"".to_string()
    } else {
        own_height.unwrap_or_else(|| "height=\"8\"".to_string())
    };
    let menu =
        context_menu_name(t).ok_or_else(|| format!("the context menu of the table {name}"))?;
    let stretch = if t.attribute("verStretch") == Some("false") {
        "Hor"
    } else {
        "Any"
    };
    o.item(
        name,
        Some(&group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Table\"{attrs}>{rows_pic}{border}<hlfl:e formItem=\"{n_esc}\"{read_only}{def}><hlfl:cats><hlfl:item>\
ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" {height} stretch=\"{stretch}\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(width),
            esc(menu)
        ),
    );
    let value_list =
        lf(t, "tdp").is_some_and(|d| d.children().any(|c| c.text() == Some("v8:ValueListType")));
    for c in t.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" if value_list => value_column(o, c, t, name)?,
            "field" => edit_column(o, c, name, table_ro, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") && !value_list => {
                edit_column_group(o, c, name, table_ro, form)?
            }
            "group" if c.attribute("kind") == Some("ColumnGroup") && o.platform => {
                value_column_group(o, c, t, name)?
            }
            _ => {}
        }
    }
    for p in lf_all(t, "predefined") {
        for m in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
        {
            let m_name = m.attribute("name").unwrap_or_default();
            o.item(
                m_name,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m_name)
                ),
            );
            let variants: &[&str] = if is_composer_table(t) {
                &["composer", "coll"]
            } else if search_nowhere(t) {
                &["nowhere", "coll"]
            } else {
                &["coll"]
            };
            for b in m.children().filter(|n| n.is_element()) {
                button(o, b, m_name, Place::Menu, form, false, variants)?;
            }
        }
    }
    if bottom && !barless {
        write_bar(o)?;
    }
    Ok(())
}

fn value_column(o: &mut Out, c: Node, t: Node, table: &str) -> Result<(), String> {
    let name = c.attribute("name").unwrap_or_default();
    let prop = lf(c, "propName").and_then(|p| p.text()).unwrap_or_default();
    let presentation = prop.ends_with(".PRESENTATION");
    let check = prop.ends_with(".CHECK");
    let picture = prop.ends_with(".PICTURE");
    let value = prop.ends_with(".VALUE");
    let tdp = lf(c, "tdp");
    let single_type = tdp.and_then(lf_v8_type);
    let platform_values = o.platform && single_type.is_some_and(|t| t.starts_with("v8:"));
    let typed_string = value && single_type == Some("xs:string");
    if (!value && !presentation && !check && !picture)
        || (value && tdp.is_some() && !platform_values && !typed_string)
    {
        return Err(format!("the layout of the column {name} of a value list"));
    }
    let wrap = if lf(c, "inputData").and_then(|d| d.attribute("wrap")) == Some("false") {
        " wrap=\"false\""
    } else {
        ""
    };
    let title = lf(c, "title")
        .and_then(|t| t.text())
        .unwrap_or(if presentation {
            "Представление"
        } else if check {
            "Пометка"
        } else if picture {
            "Картинка"
        } else {
            "Значение"
        });
    let title = if t.attribute("showHeader") == Some("false") {
        format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(title))
    } else {
        return Err(format!(
            "the layout of the column {name} of a value list with its header"
        ));
    };
    let mut ro = String::new();
    if c.attribute("readOnly") == Some("true") {
        ro.push_str(" readOnly=\"true\"");
    }
    if t.attribute("readOnly") == Some("true") {
        ro.push_str(" groupReadOnly=\"true\"");
    }
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    let label = c.attribute("kind") == Some("LabelField");
    let pic_field = c.attribute("kind") == Some("PictureField") || picture;
    let look = if check {
        "mode=\"Check\""
    } else if pic_field {
        "mode=\"Picture\""
    } else if label {
        if c.attribute("columnEditMode").is_some() {
            "mode=\"Text\" editMode=\"Auto\""
        } else {
            "mode=\"Text\""
        }
    } else if platform_values {
        "editMode=\"Auto\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\""
    } else if presentation || typed_string {
        "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\""
    } else {
        "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" finalQuickChoice=\"false\" \
finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" searchOnInput=\"Check\""
    };
    let footer = match c.attribute("footerHAlign") {
        Some(h) if o.platform || o.storage || typed_string || check => {
            format!(" footerHAlign=\"{}\"", esc(h))
        }
        _ => String::new(),
    };
    let (first, footer) = if check || label || pic_field {
        (String::new(), footer)
    } else {
        (footer, String::new())
    };
    let size = if check {
        String::new()
    } else if pic_field {
        " width=\"2\"".to_string()
    } else if typed_string {
        let len = tdp
            .and_then(|d| {
                d.descendants()
                    .find(|n| n.tag_name().name() == "Length")
                    .and_then(|n| n.text())
                    .and_then(|s| s.parse::<u32>().ok())
            })
            .unwrap_or(0);
        if len == 0 {
            " stretch=\"Hor\" width=\"15\"".to_string()
        } else if len <= 10 {
            format!(" width=\"{len}\"")
        } else {
            format!(" stretch=\"Hor\" width=\"{}\"", len.min(15))
        }
    } else {
        " stretch=\"Hor\" width=\"15\"".to_string()
    };
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{first}{wrap} {look}{footer}{size} height=\"1\" \
displayImportance=\"Auto\" autoWidthInTable=\"None\">{title}<hlfl:e formItem=\"{}\"{ro}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}

fn lf_v8_type<'a>(tdp: Node<'a, 'a>) -> Option<&'a str> {
    let mut types = tdp
        .children()
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| n.text());
    let one = types.next()?;
    types.next().is_none().then_some(one)
}

fn value_column_group(o: &mut Out, g: Node, t: Node, table: &str) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    let grouping = lf(g, "columnsData")
        .and_then(|d| d.attribute("grouping"))
        .map(|v| format!(" grouping=\"{}\"", esc(v)))
        .unwrap_or_default();
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumnsGroup\"{grouping}><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            esc(name)
        ),
    );
    for c in g.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" => value_column(o, c, t, name)?,
            "predefined" | "columnsData" => {}
            other => {
                return Err(format!(
                    "the layout of the item of the kind {other} in the columns {name} of a value list"
                ));
            }
        }
    }
    Ok(())
}

fn edit_column_group(
    o: &mut Out,
    g: Node,
    parent: &str,
    table_ro: bool,
    form: &Form,
) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    if form.hidden.contains(name)
        || g.attribute("userVisible") == Some("false")
        || (!o.user_shown.contains(name) && user_hidden_in(o.desc, name))
    {
        return Ok(());
    }
    let grouping = lf(g, "columnsData")
        .and_then(|d| d.attribute("grouping"))
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "Group"));
    let group_attr = match grouping.as_deref() {
        Some("Horizontal") => " grouping=\"Horizontal\"",
        Some("InCell") => " grouping=\"InCell\"",
        None | Some("Vertical") => "",
        Some(other) => {
            return Err(format!(
                "the layout of the column group {name} of the grouping {other}"
            ));
        }
    };
    let show_in_header =
        lf(g, "columnsData").and_then(|d| d.attribute("showInHeader")) == Some("true");
    let show_attr = if show_in_header {
        " showInHeader=\"true\""
    } else {
        ""
    };
    let tooltip = lf(g, "tooltip")
        .and_then(|n| n.text())
        .filter(|_| show_in_header)
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let title = lf(g, "title")
        .and_then(|n| n.text())
        .filter(|_| show_in_header)
        .map(|t| format!("<hlfl:title>{}</hlfl:title>", esc(t)))
        .unwrap_or_default();
    o.item(
        name,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumnsGroup\"{group_attr}{show_attr}>{tooltip}<hlfl:e formItem=\"{}\">\
{title}<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            esc(name)
        ),
    );
    for c in g.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" => edit_column(o, c, name, table_ro, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") => {
                edit_column_group(o, c, name, table_ro, form)?
            }
            _ => {}
        }
    }
    Ok(())
}

fn edit_column(
    o: &mut Out,
    c: Node,
    table: &str,
    table_ro: bool,
    form: &Form,
) -> Result<(), String> {
    let name = c.attribute("name").unwrap_or_default();
    if form.hidden.contains(name)
        || c.attribute("userVisible") == Some("false")
        || (!o.user_shown.contains(name) && user_hidden_in(o.desc, name))
    {
        return Ok(());
    }
    let kind = c.attribute("kind").unwrap_or_default();
    if !matches!(
        kind,
        "InputField" | "LabelField" | "CheckBoxField" | "PictureField"
    ) {
        return Err(format!("the layout of the column {name} ({kind})"));
    }
    let any_ref = kind == "InputField"
        && (lf(c, "tdp").is_none()
            || lf(c, "tdp").is_some_and(|d| {
                d.children()
                    .any(|x| x.tag_name().name() == "TypeSet" && x.text() == Some("cfg:AnyRef"))
            }));
    let t = if any_ref || kind == "PictureField" {
        None
    } else {
        Some(field_type(c)?)
    };
    let input = lf(c, "inputData");
    let attr = collection_attr(form, o.desc, c).and_then(|(_, a)| a);
    let record_set = lf(c, "propName")
        .and_then(|p| p.text())
        .is_some_and(|p| p.contains(".REGISTERRECORDS."));
    let ids: Vec<&str> = lf(c, "prop")
        .map(|p| lf_all(p, "id").filter_map(|i| i.text()).collect())
        .unwrap_or_default();
    let composer = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(is_composer_table);
    let through = ids.len() > 3 && !record_set && !composer;
    if through && let Some((last, base)) = ids.split_last() {
        o.tri.push((base.join(" "), last.to_string()));
    }
    let own = !record_set && (attr.is_some() || collection_attr(form, o.desc, c).is_some());
    let read_only = kind == "LabelField"
        || c.attribute("readOnly") == Some("true")
        || o.readonly.contains(name);
    let parameter_name = composer
        && lf(c, "propName")
            .and_then(|p| p.text())
            .is_some_and(|p| p.ends_with(".PARAMETER"));
    let e_read_only = read_only || through || parameter_name;
    let required = !read_only && !table_ro && attr.is_some_and(checks_filling);
    let mut out = String::new();
    let picture = kind == "PictureField" || matches!(t, Some(FieldType::Picture));
    let available_field = composer
        && c.ancestors()
            .find(|a| a.has_tag_name((NS_LF, "table")))
            .is_some_and(|t| {
                lf(t, "propName")
                    .and_then(|p| p.text())
                    .is_some_and(|p| !p.contains('.'))
                    && lf(t, "tdp").is_some_and(|d| {
                        d.children()
                            .any(|x| x.text() == Some("dcsset:AvailableFields"))
                    })
            });
    let own_ro_table = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("readOnly") == Some("true"));
    if kind == "LabelField" {
        out.push_str(" mode=\"Text\"");
    } else if kind == "CheckBoxField" {
        out.push_str(" mode=\"Check\"");
    } else if picture {
        out.push_str(" mode=\"Image\"");
    }
    if o.platform && !composer {
        if c.attribute("showInFooter") == Some("false")
            && c.attribute("showInHeader") != Some("false")
        {
            out.push_str(" showInFooter=\"false\"");
        }
        if let Some(v) = c.attribute("hAlign") {
            out.push_str(&format!(" columnHAlign=\"{}\"", esc(v)));
        }
        if let Some(v) = c.attribute("headerHAlign") {
            out.push_str(&format!(" headerHAlign=\"{}\"", esc(v)));
        }
    }
    let no_header = c.attribute("showInHeader") == Some("false");
    if no_header {
        out.push_str(" showInHeader=\"false\" showInFooter=\"false\"");
    }
    let desc = o.desc;
    if let Some(v) = c
        .attribute("footerHAlign")
        .map(str::to_string)
        .or_else(|| desc_prop(desc, name, "FooterHorizontalAlign"))
    {
        out.push_str(&format!(" footerHAlign=\"{}\"", esc(&v)));
    }
    if (!table_ro || o.platform) && c.attribute("columnEditMode").is_some() {
        match c.attribute("columnEditMode").filter(|_| composer) {
            Some(_) if c.attribute("autoEditMode") == Some("true") => {
                out.push_str(" editMode=\"Auto\"");
            }
            Some(m) => out.push_str(&format!(" editMode=\"{}\"", esc(m))),
            None => out.push_str(" editMode=\"Auto\""),
        }
    }
    if o.platform && !composer && c.attribute("autoCellHeight") == Some("true") {
        out.push_str(" autoCellHeight=\"true\"");
    }
    let platform_hyper = o.platform && !composer && c.attribute("cellHyper") == Some("true");
    let hyper_late = platform_hyper && kind == "InputField";
    if platform_hyper && !hyper_late {
        out.push_str(" hyper=\"true\"");
        if let Some(w) = lf(c, "imageData").and_then(|d| d.attribute("width")) {
            out.push_str(&format!(" width=\"{}\"", esc(w)));
        }
    }
    if attr.is_some_and(|a| matches!(a.prop("MarkNegatives"), Some(Value::Bool(true))))
        && !read_only
        && !table_ro
    {
        out.push_str(" markNegatives=\"true\"");
    }
    let mut wrap_false = false;
    let mut clear_btn = false;
    let mut list_choice = false;
    let mut rows: Option<&str> = lf(c, "textData")
        .and_then(|d| d.attribute("rowsCount"))
        .filter(|r| o.platform && *r != "1");
    if let Some(d) = input {
        for a in d.attributes() {
            match (a.name(), a.value()) {
                ("rowsCount", v) if o.platform => rows = Some(v),
                ("wrap", "false") => wrap_false = true,
                ("clearBtn", "true") => clear_btn = true,
                ("clearBtn", "false") => {}
                ("listChoice" | "listChoiceMode", "true") => list_choice = true,
                ("listChoice" | "listChoiceMode", "false") => {}
                ("spinBtn" | "quickChoice" | "extendedEditMultipleValues" | "clearEvents", _) => {}
                (
                    "choiceListBtn" | "choiceBtn" | "dropListBtn" | "openBtn" | "createBtn"
                    | "choiceBtnRep" | "chooseType" | "multiLine" | "maxWidth" | "autoMaxWidth"
                    | "mask" | "editFormat" | "autoMark" | "autoChoice" | "markNegatives"
                    | "multipleValues",
                    _,
                ) => {}
                ("horStretch", _) => {}
                ("choice" | "allowInputEmptyMultipleValues", _) if composer => {}
                ("width", _) => {}
                (k, v) => return Err(format!("the layout of the column {name} with {k}={v}")),
            }
        }
    }
    if wrap_false && !matches!(t, Some(FieldType::DateTime)) {
        out.push_str(" wrap=\"false\"");
    }
    let spin = input.and_then(|d| d.attribute("spinBtn")) == Some("true");
    let quick = input.and_then(|d| d.attribute("quickChoice")) != Some("false");
    let auto = if required {
        " autoChoice=\"true\" autoMark=\"true\""
    } else {
        ""
    };
    let stretch = if t.as_ref().is_none_or(stretches) {
        " stretch=\"Hor\""
    } else {
        ""
    };
    let stretch = match input
        .and_then(|d| d.attribute("horStretch"))
        .filter(|_| composer)
    {
        Some("true") => " stretch=\"Hor\"",
        Some(_) => "",
        None => stretch,
    };
    let own_width = input
        .and_then(|d| d.attribute("width"))
        .filter(|_| composer);
    let composer_width = own_width.map_or_else(
        || " width=\"15\"".to_string(),
        |w| format!(" width=\"{}\" useStdFontForWidthCalculate=\"true\"", esc(w)),
    );
    let importance = match c
        .attribute("displayImportance")
        .map(str::to_string)
        .or_else(|| desc_attr(desc, name, "DisplayImportance"))
    {
        Some(v) if v != "Usual" => format!(" displayImportance=\"{}\"", esc(&v)),
        _ if table_ro || !own => " displayImportance=\"Auto\"".to_string(),
        _ => String::new(),
    };
    match (t.as_ref(), kind) {
        (None, "InputField") if composer => out.push_str(&format!(
            " choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" finalQuickChoice=\"false\" \
finalInputByStringChoiceDataGetMode=\"false\" searchOnInput=\"Check\"{stretch} width=\"{}\" \
useStdFontForWidthCalculate=\"true\" height=\"1\"{importance}",
            esc(input.and_then(|d| d.attribute("width")).unwrap_or("15"))
        )),
        (None, "InputField") => {
            let has_tdp = lf(c, "tdp").is_some();
            let has_dt = lf(c, "tdp").is_some_and(|tdp| {
                tdp.children()
                    .any(|n| n.tag_name().name() == "Type" && n.text() == Some("xs:dateTime"))
            });
            if has_dt {
                out.push_str(" format=\"DLF=DT\" inputFormat=\"DLF=DT\"");
            }
            if has_tdp {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if clear_btn {
                out.push_str(" clearBtn=\"true\"");
            }
            if has_tdp {
                out.push_str(" enableCreateButton=\"auto\"");
            }
            let buttons = usize::from(has_tdp) + usize::from(clear_btn);
            let btns = if buttons > 0 {
                format!(" buttonsCount=\"{buttons}\"")
            } else {
                String::new()
            };
            out.push_str(&format!(
                " quickChoice=\"auto\" finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" \
choice=\"Items\" searchOnInput=\"Check\" stretch=\"Hor\" width=\"15\"{btns} height=\"1\"{importance}"
            ));
        }
        (Some(FieldType::DateTime | FieldType::Date), "LabelField") if o.platform => {
            let data = lf(c, "textData");
            let format = data.and_then(|d| d.attribute("format")).unwrap_or(
                if matches!(t, Some(FieldType::Date)) {
                    "DLF=D"
                } else {
                    "DLF=DT"
                },
            );
            let own = data.and_then(|d| d.attribute("width"));
            let width = own.unwrap_or(if matches!(t, Some(FieldType::Date)) {
                "9"
            } else {
                "15"
            });
            let stretch = match data.and_then(|d| d.attribute("horStretch")) {
                Some("false") => String::new(),
                Some("true") => " stretch=\"Hor\"".to_string(),
                _ => stretch.to_string(),
            };
            out.push_str(&format!(
                " format=\"{}\"{stretch} width=\"{}\"{} height=\"1\"{importance}",
                esc(format),
                esc(width),
                if own.is_some() {
                    " useStdFontForWidthCalculate=\"true\""
                } else {
                    ""
                }
            ));
        }
        (Some(FieldType::Number(d, _)), "LabelField") => out.push_str(&format!(
            " width=\"{}\" height=\"1\"{importance} defaultHeaderFooterWidth=\"{}\"",
            (*d).min(40),
            (*d).min(10)
        )),
        (Some(FieldType::String(l)), "LabelField") => {
            let w = if *l == 0 { 15 } else { (*l).min(40) };
            let footer = if *l == 0 {
                String::new()
            } else {
                format!(" defaultHeaderFooterWidth=\"{}\"", (*l).min(20))
            };
            out.push_str(&format!(
                "{stretch} width=\"{w}\" height=\"1\"{importance}{footer}"
            ));
        }
        (Some(FieldType::PeriodBound), "InputField") => out.push_str(&format!(
            " format=\"DLF=DT\" inputFormat=\"DLF=DT\" choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" \
quickChoice=\"auto\" finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" \
stretch=\"Hor\"{composer_width} buttonsCount=\"1\" height=\"1\"{importance}"
        )),
        (Some(FieldType::DateTime), "InputField") if composer => out.push_str(&format!(
            " format=\"DLF=DT\" inputFormat=\"DLF=DT\" choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" \
quickChoice=\"true\" choice=\"Items\"{stretch}{composer_width} buttonsCount=\"1\" height=\"1\"{importance}"
        )),
        (Some(FieldType::DateTime), "InputField") => {
            let wrap = if wrap_false { " wrap=\"false\"" } else { "" };
            out.push_str(&format!(
                " format=\"DLF=DT\" inputFormat=\"DLF=DT\"{wrap} choiceBtnRepresentation=\"ShowInInputField\" \
quickChoice=\"true\" choice=\"Items\" width=\"15\" height=\"1\"{importance}"
            ));
        }
        (Some(FieldType::Number(d, f)), _) => {
            let choice = !read_only && !table_ro && number_choice(*f, input);
            let nonneg = number_nonnegative(c);
            if choice {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if spin {
                out.push_str(" spinBtn=\"true\"");
            }
            out.push_str(auto);
            out.push_str(" quickChoice=\"true\" choice=\"Items\"");
            let width = (*d).min(40) - u32::from(*f > 0 && (nonneg || !choice));
            let buttons = usize::from(choice) + usize::from(spin);
            out.push_str(&format!(" width=\"{width}\""));
            if buttons > 0 {
                out.push_str(&format!(" buttonsCount=\"{buttons}\""));
            }
            out.push_str(&format!(
                " height=\"1\"{importance} defaultHeaderFooterWidth=\"{}\"",
                (*d).min(10)
            ));
        }
        (Some(FieldType::Ref), "InputField") => {
            out.push_str(" dropListBtn=\"true\"");
            if required {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInDropList\" openBtn=\"true\" enableCreateButton=\"true\"");
            out.push_str(auto);
            let refs = ref_attrs(form, o.desc, c, false);
            if refs.contains(" quickChoice=\"true\"") && quick {
                out.push_str(" quickChoice=\"true\"");
            }
            if refs.contains("inputByStringChoiceDataGetMode=\"Background\"") {
                out.push_str(" inputByStringChoiceDataGetMode=\"Background\"");
            }
            if let Some(id) = c
                .descendants()
                .find(|d| d.has_tag_name((NS_LF, "choiceFormId")))
                .and_then(|f| f.text())
            {
                out.push_str(&format!(" choiceForm=\"{}\"", esc(id)));
            }
            out.push_str(&format!(
                " choice=\"Items\"{stretch} width=\"15\" buttonsCount=\"2\" height=\"1\"{importance}"
            ));
        }
        (Some(FieldType::String(0)), "InputField") if composer && c.attribute("cellHyper") == Some("true") => {
            let chosen = c.attribute("columnEditMode").is_none();
            if chosen {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if chosen {
                out.push_str(" clearBtn=\"true\"");
            }
            out.push_str(&format!(
                " quickChoice=\"true\" choice=\"Items\" hyper=\"true\"{stretch} width=\"15\"{} height=\"1\"{importance}",
                if chosen { " buttonsCount=\"2\"" } else { "" }
            ));
        }
        (Some(FieldType::String(0)), "InputField") if composer && own_width.is_some() => {
            out.push_str(&format!(
                " choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\"{stretch}{composer_width} \
height=\"1\"{importance}"
            ));
        }
        (Some(FieldType::String(l)), "InputField") => {
            if list_choice {
                out.push_str(" dropListBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if clear_btn {
                out.push_str(" clearBtn=\"true\"");
            }
            out.push_str(auto);
            out.push_str(" quickChoice=\"true\" choice=\"Items\"");
            if hyper_late {
                out.push_str(" hyper=\"true\"");
            }
            if list_choice {
                out.push_str(" listChoiceMode=\"true\"");
            }
            let w = if *l == 0 { 15 } else { (*l).min(40) };
            let footer = if *l == 0 && (table_ro || !own) {
                String::new()
            } else {
                format!(
                    " defaultHeaderFooterWidth=\"{}\"",
                    if *l == 0 { 15 } else { (*l).min(20) }
                )
            };
            let buttons = usize::from(list_choice) + usize::from(clear_btn);
            let btns = if buttons > 0 {
                format!(" buttonsCount=\"{buttons}\"")
            } else {
                String::new()
            };
            out.push_str(&format!(
                "{stretch} width=\"{w}\"{btns} height=\"1\"{importance}{footer}"
            ));
        }
        (None, "PictureField")
            if o.platform
                && !composer
                && let Ok(FieldType::Number(d, _)) = field_type(c) =>
        {
            out.push_str(&format!(
                "{importance} defaultHeaderFooterWidth=\"{}\"",
                d.min(10)
            ));
        }
        (None, "PictureField") | (Some(FieldType::Picture), "InputField") => out.push_str(&importance),
        (Some(FieldType::ComposerField), "InputField") => out.push_str(&format!(
            " choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" clearBtn=\"true\" quickChoice=\"true\" choice=\"Items\"\
{stretch}{composer_width} buttonsCount=\"2\" height=\"1\"{importance}"
        )),
        (Some(FieldType::Boolean), "CheckBoxField") => {
            out.push_str(&format!(" height=\"1\"{importance}"));
        }
        (Some(FieldType::Enum), "InputField") => {
            let drop_list = !(composer && table_ro);
            if drop_list {
                out.push_str(" dropListBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            out.push_str(auto);
            out.push_str(" quickChoice=\"true\"");
            if composer {
                out.push_str(" choice=\"Items\"");
            }
            let own = input.and_then(|d| d.attribute("width"));
            out.push_str(&format!(
                "{stretch} width=\"{}\"{}{} height=\"1\"{importance}",
                esc(own.unwrap_or("15")),
                if own.is_some() {
                    " useStdFontForWidthCalculate=\"true\""
                } else {
                    ""
                },
                if drop_list { " buttonsCount=\"1\"" } else { "" }
            ));
        }
        (
            Some(
                FieldType::CompositeRef
                | FieldType::AnyRef
                | FieldType::ExchangePlanRef
                | FieldType::Characteristic
                | FieldType::ValueList
                | FieldType::RefOrString
                | FieldType::TypeDescription
                | FieldType::StandardPeriod
                | FieldType::Date
                | FieldType::Time
                | FieldType::Boolean,
            ),
            "InputField",
        ) if !composer => {
            let editable = !read_only && !table_ro;
            out.push_str(&input_table_column_attrs(
                o,
                c,
                form,
                InputTableColumnOpts {
                    editable,
                    emit_wrap_and_mark: false,
                    emit_footer_and_header: false,
                    emit_auto_width_in_table: false,
                    importance: &importance,
                },
            ));
        }
        _ => return Err(format!("the layout of the column {name} of the type {t:?}")),
    }
    if let Some(r) = rows {
        out = out.replacen(" height=\"1\"", &format!(" height=\"{}\"", esc(r)), 1);
    }
    let title = column_title(form, o.desc, c, name)?;
    let tooltip = attr
        .and_then(|a| ru(a.prop("ToolTip")))
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let def = if c.attribute("defItem") == Some("true")
        || desc_prop(desc, name, "DefaultItem").as_deref() == Some("true")
    {
        " def=\"true\""
    } else {
        ""
    };
    let ro = if composer && (table_ro || picture || available_field) {
        if table_ro && form.report_variant() {
            " readOnly=\"true\" groupReadOnly=\"true\""
        } else if table_ro && own_ro_table {
            if picture || c.attribute("columnEditMode").is_none() {
                " readOnly=\"true\" groupReadOnly=\"true\""
            } else {
                " groupReadOnly=\"true\""
            }
        } else if table_ro {
            " groupReadOnly=\"true\" readOnly=\"true\""
        } else {
            " readOnly=\"true\""
        }
    } else if table_ro && o.platform && c.attribute("enabled") == Some("false") {
        " enabled=\"false\" groupReadOnly=\"true\""
    } else if table_ro && o.platform && c.attribute("readOnly") == Some("true") {
        " readOnly=\"true\" groupReadOnly=\"true\""
    } else if table_ro {
        " groupReadOnly=\"true\""
    } else if o.platform && !composer && c.attribute("enabled") == Some("false") {
        if c.attribute("skipOnInput") == Some("true") {
            " enabled=\"false\" readOnly=\"true\" skip=\"true\""
        } else {
            " enabled=\"false\" readOnly=\"true\""
        }
    } else if e_read_only {
        " readOnly=\"true\""
    } else {
        ""
    };
    let headless = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("showHeader") == Some("false"));
    let (inv_title, e_title) =
        if c.attribute("titleLocation") == Some("None") || headless || no_header {
            (
                format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
                String::new(),
            )
        } else {
            (
                String::new(),
                format!("<hlfl:title>{}</hlfl:title>", esc(&title)),
            )
        };
    let hyper = match c
        .attribute("cellHyperlinkDisplayVariant")
        .filter(|_| composer || platform_hyper)
    {
        Some(v) => format!(
            " cellHyperlinkRepresentation=\"Show\" cellHyperlinkDisplayVariant=\"{}\"",
            esc(v)
        ),
        None => String::new(),
    };
    let std_pic = |n: Option<Node>| {
        let r = n?.attribute("ref")?;
        Some(r.split_once(':').map_or(r, |(_, l)| l).to_string())
    };
    let header_pic = std_pic(lf(c, "headerPic"));
    let tooltip = match (&header_pic, lf(c, "tooltip").and_then(|t| t.text())) {
        (Some(_), Some(t)) if tooltip.is_empty() => {
            format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t))
        }
        _ => tooltip,
    };
    let pictures = match header_pic {
        Some(h) => {
            let value = std_pic(lf(c, "imageData").and_then(|d| lf(d, "picValues")))
                .unwrap_or_else(|| h.clone());
            format!(
                "<hlfl:headerPic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d5p1:{}\"/>\
<hlfl:picVal xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d5p1:{}\"/>",
                esc(&h),
                esc(&value)
            )
        }
        None => match lf(c, "imageData")
            .and_then(|d| lf(d, "picValues"))
            .and_then(|p| Some((p.attribute("url")?, p.attribute("t"))))
            .filter(|_| o.platform && !composer)
        {
            Some((url, t)) => format!(
                "<hlfl:picVal{} url=\"{}\"/>",
                if t == Some("false") {
                    " t=\"false\""
                } else {
                    ""
                },
                esc(url)
            ),
            None => String::new(),
        },
    };
    let pictures = match lf(c, "textData")
        .and_then(|d| lf(d, "txtClr"))
        .filter(|_| o.platform && !composer)
    {
        Some(clr) => {
            let v = clr.text().unwrap_or_default();
            let colour = match v.split_once(':') {
                Some((_, l)) => format!(
                    "<hlfl:txtClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:{}</hlfl:txtClr>",
                    esc(l)
                ),
                None => format!("<hlfl:txtClr>{}</hlfl:txtClr>", esc(v)),
            };
            format!(
                "{pictures}{colour}<hlfl:fnt xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" ref=\"style:NormalTextFont\" \
kind=\"StyleItem\"/>"
            )
        }
        None => match lf(c, "inputData")
            .and_then(|d| lf(d, "fnt"))
            .filter(|_| o.platform && !composer)
        {
            Some(f) => format!(
                "{pictures}{}",
                f.document().input_text()[f.range()].replacen("<lf:fnt", "<hlfl:fnt", 1)
            ),
            None => pictures,
        },
    };
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{out} autoWidthInTable=\"None\"{hyper}>{tooltip}{inv_title}{pictures}<hlfl:e \
formItem=\"{}\"{ro}{def}>{e_title}<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}

fn total_number(
    form: &Form,
    desc: Option<&DescIndex<'_>>,
    n: Node,
) -> Option<md_model::NumberQualifiers> {
    let (o, field) = data_object(form, desc, n)?;
    let (section, total) = field.split_once(".TOTAL")?;
    o.children
        .iter()
        .filter(|t| {
            t.tag == ChildTag::TabularSection
                && bsl_prim::fold_name(&t.name) == bsl_prim::fold_name(section)
        })
        .flat_map(|t| t.children.iter())
        .find(|a| bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(total))?
        .type_desc()?
        .number
}

fn rows_picture(t: Node) -> String {
    let Some(p) = lf(t, "rowsPic") else {
        return String::new();
    };
    if let Some(url) = p.attribute("url") {
        let opaque = if p.attribute("t") == Some("false") {
            " t=\"false\""
        } else {
            ""
        };
        return format!("<hlfl:rowsPic{opaque} url=\"{}\"/>", esc(url));
    }
    let r = p.attribute("ref").unwrap_or_default();
    let r = r.split_once(':').map_or(r, |(_, n)| n);
    let at = |k: &str| {
        p.attribute(k)
            .map(|v| format!(" {k}=\"{}\"", esc(v)))
            .unwrap_or_default()
    };
    format!(
        "<hlfl:rowsPic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{}{} ref=\"d5p1:{}\"/>",
        at("tx"),
        at("ty"),
        esc(r)
    )
}

fn number_nonnegative(c: Node) -> bool {
    lf(c, "tdp").is_some_and(|t| {
        t.descendants()
            .any(|n| n.tag_name().name() == "AllowedSign" && n.text() == Some("Nonnegative"))
    })
}

fn column_catalog<'c>(form: &Form<'c>, c: Node) -> Option<&'c md_model::MdObject> {
    let types: Vec<&str> = lf(c, "tdp")?
        .children()
        .filter(|t| t.tag_name().name() == "Type")
        .filter_map(|t| t.text())
        .collect();
    let [t] = types.as_slice() else {
        return None;
    };
    let name = t
        .split_once(':')
        .map_or(*t, |(_, r)| r)
        .strip_prefix("CatalogRef.")?;
    form.cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Catalog && o.name == name)
}

struct InputTableColumnOpts<'a> {
    editable: bool,
    emit_wrap_and_mark: bool,
    emit_footer_and_header: bool,
    emit_auto_width_in_table: bool,
    importance: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tri {
    False,
    True,
    Auto,
}

fn tri_attr(node: Option<Node>, name: &str) -> Tri {
    match node.and_then(|d| d.attribute(name)) {
        Some("true") => Tri::True,
        Some("false") => Tri::False,
        _ => Tri::Auto,
    }
}

fn md_text_prop<'a>(o: &'a md_model::MdObject, prop: &str) -> Option<&'a str> {
    match o.prop(prop) {
        Some(Value::Text(t)) => Some(t.as_str()),
        Some(Value::Bool(true)) => Some("true"),
        Some(Value::Bool(false)) => Some("false"),
        _ => None,
    }
}

fn md_u32_prop(o: &md_model::MdObject, prop: &str) -> Option<u32> {
    match o.prop(prop) {
        Some(Value::Text(t)) => t.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn applied_ref_object<'c>(
    cfg: &'c Configuration,
    ty: &str,
) -> Option<(MdKind, &'c md_model::MdObject)> {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    let (prefix, name) = local.split_once('.')?;
    let kind = match prefix {
        "CatalogRef" => MdKind::Catalog,
        "DocumentRef" => MdKind::Document,
        "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "ExchangePlanRef" => MdKind::ExchangePlan,
        "BusinessProcessRef" => MdKind::BusinessProcess,
        "TaskRef" => MdKind::Task,
        "BusinessProcessRoutePointRef" => MdKind::BusinessProcess,
        _ => return None,
    };
    let obj = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && bsl_prim::fold_name(&o.name) == bsl_prim::fold_name(name))?;
    Some((kind, obj))
}

fn enum_ref_object<'c>(cfg: &'c Configuration, ty: &str) -> Option<&'c md_model::MdObject> {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    let name = local.strip_prefix("EnumRef.")?;
    cfg.objects.iter().find(|o| {
        o.kind == MdKind::Enum && bsl_prim::fold_name(&o.name) == bsl_prim::fold_name(name)
    })
}

fn is_set_like_type(ty: &str) -> bool {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    matches!(
        local,
        "AnyRef"
            | "CatalogRef"
            | "DocumentRef"
            | "EnumRef"
            | "ChartOfAccountsRef"
            | "ChartOfCharacteristicTypesRef"
            | "ExchangePlanRef"
            | "BusinessProcessRef"
            | "TaskRef"
            | "BusinessProcessRoutePointRef"
    )
}

fn is_system_enum_type(ty: &str) -> bool {
    ty.ends_with(":AccumulationRecordType")
        || ty.ends_with(":AccountType")
        || ty.ends_with(":AccountingRecordType")
        || ((ty.starts_with("dcscor:") || ty.starts_with("dcsset:"))
            && ty.contains(":DataComposition"))
        || ty.ends_with(":ComparisonType")
}

fn is_clearable_type(ty: &str) -> bool {
    matches!(
        ty,
        "v8:ValueListType"
            | "dcsset:DataCompositionSettings"
            | "dcsset:DataCompositionUserSettings"
            | "dcsset:DataCompositionFilter"
            | "dcsset:DataCompositionOrder"
            | "dcsset:DataCompositionSelection"
            | "dcsset:DataCompositionConditionalAppearance"
            | "dcsset:DataCompositionDataParameters"
    )
}

fn supports_create_on_input(cfg: &Configuration, ty: &str) -> Option<bool> {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    if local.starts_with("BusinessProcessRoutePointRef.") {
        return None;
    }
    let (_, obj) = applied_ref_object(cfg, ty)?;
    Some(md_text_prop(obj, "CreateOnInput") == Some("Use"))
}

fn table_column_number_width(d: u32, f: u32, nonneg: bool, fallback_w: u32) -> u32 {
    if d == 0 {
        return fallback_w;
    }
    let int_digits = d.saturating_sub(f);
    let sep =
        (int_digits / 3).saturating_sub(u32::from(int_digits > 0 && int_digits.is_multiple_of(3)));
    let chars = d + u32::from(f != 0) + u32::from(f != 0 && f == d) + u32::from(!nonneg) + sep;
    let factor = if chars < 6 { 5.5_f64 } else { 5.4_f64 };
    let w = (f64::from(chars) * factor * 0.125).ceil() as u32;
    if w == 0 { fallback_w } else { w }
}

fn applied_ref_qc_mode(kind: MdKind, ty: &str, obj: &md_model::MdObject) -> u8 {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    if local.starts_with("BusinessProcessRoutePointRef.") {
        return 3;
    }
    match kind {
        MdKind::Document => 2,
        MdKind::BusinessProcess | MdKind::Task => 0,
        MdKind::ExchangePlan => {
            if md_text_prop(obj, "QuickChoice") == Some("false") {
                0
            } else {
                1
            }
        }
        MdKind::Catalog | MdKind::ChartOfAccounts | MdKind::ChartOfCharacteristicTypes => {
            match md_text_prop(obj, "ChoiceMode") {
                Some("FromForm") => 2,
                Some("QuickChoice") => 3,
                _ => u8::from(md_text_prop(obj, "QuickChoice") == Some("true")),
            }
        }
        _ => 0,
    }
}

fn resolve_table_column_create_button(
    cfg: &Configuration,
    types: &[String],
    set_like: bool,
    create_btn_prop: Tri,
    attr: Option<&md_model::Child>,
) -> Tri {
    if create_btn_prop == Tri::False {
        return Tri::False;
    }
    let total = types.len();
    let can_create: Option<Vec<bool>> = if !set_like && total <= 20 {
        let v: Vec<bool> = types
            .iter()
            .filter_map(|t| supports_create_on_input(cfg, t))
            .collect();
        if v.is_empty() {
            return Tri::False;
        }
        if create_btn_prop == Tri::True && v.len() == total {
            return Tri::True;
        }
        Some(v)
    } else {
        if create_btn_prop == Tri::True {
            return Tri::Auto;
        }
        None
    };

    let edit_coi = attr.and_then(|a| match a.prop("CreateOnInput") {
        Some(Value::Text(t)) => Some(t.as_str()),
        _ => None,
    });
    match edit_coi {
        Some("DontUse") => return Tri::False,
        Some("Use") => {
            return if can_create.as_ref().is_some_and(|v| v.len() == total) {
                Tri::True
            } else {
                Tri::Auto
            };
        }
        _ => {}
    }

    let Some(v) = can_create else {
        return Tri::Auto;
    };
    if v.len() != total {
        return Tri::Auto;
    }
    let n_use = v.iter().filter(|&&u| u).count();
    if n_use == 0 {
        Tri::False
    } else if n_use == total {
        Tri::True
    } else {
        Tri::Auto
    }
}

fn input_table_column_attrs(
    o: &Out,
    c: Node,
    form: &Form,
    opts: InputTableColumnOpts<'_>,
) -> String {
    let name = c.attribute("name").unwrap_or_default();
    let input = lf(c, "inputData");
    let attr = data_attribute(form, o.desc, c);

    let compat = super::session::compat_code(form.cfg);
    let iface = form
        .cfg
        .props
        .iter()
        .find(|p| p.name == "InterfaceCompatibilityMode")
        .and_then(|p| match &p.value {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .unwrap_or("");
    let is_85 = matches!(iface, "Version8_5EnableTaxi" | "Version8_5");
    let is_82 = matches!(iface, "Version8_2" | "Version8_2EnableTaxi");
    let taxi_or_85 = !is_82;
    let gt_833 = compat > 80303;
    let fallback_w: u32 = if compat < 80307 { 20 } else { 15 };

    let tdp = lf(c, "tdp");
    let tdp_child = |tag: &str| -> Option<&str> {
        tdp.and_then(|t| {
            t.descendants()
                .find(|n| n.tag_name().name() == tag)
                .and_then(|n| n.text())
        })
    };
    let types: Vec<String> = tdp
        .into_iter()
        .flat_map(|t| t.children())
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| {
            let t = n.text()?;
            Some(match t.split_once(':') {
                Some((p, local))
                    if p != "v8ui"
                        && n.lookup_namespace_uri(Some(p))
                            == Some("http://v8.1c.ru/8.1/data/ui") =>
                {
                    format!("v8ui:{local}")
                }
                _ => t.to_string(),
            })
        })
        .collect();
    let has_typeset = tdp.is_some_and(|t| t.children().any(|n| n.tag_name().name() == "TypeSet"));
    let set_like = has_typeset || types.iter().any(|t| is_set_like_type(t));
    let is_single = types.len() == 1 && !set_like;
    let composite = set_like || types.len() >= 2;

    let str_len: u32 = tdp_child("Length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let num_digits: u32 = tdp_child("Digits")
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let num_frac: u32 = tdp_child("FractionDigits")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let num_nonneg = number_nonnegative(c);
    let date_dq: u8 = match tdp_child("DateFractions") {
        Some("Date") => 1,
        Some("Time") => 2,
        _ => 3,
    };
    let default_date_fmt = match date_dq {
        1 => "DLF=D",
        2 => "DLF=T",
        _ => "DLF=DT",
    };

    let mut mode: u8 = 0;
    let mut info_clear = false;
    let mut info_open = false;
    let mut qc_mode: u8 = 0;
    let mut ibs_background = false;
    let mut dhfw: u32 = 0;
    let mut w0: u32 = fallback_w;

    if is_single {
        let t = types[0].as_str();
        if t == "xs:string" {
            w0 = if str_len == 0 {
                fallback_w
            } else {
                str_len.min(50)
            };
            qc_mode = 3;
            dhfw = if str_len == 0 { 0 } else { str_len.min(20) };
        } else if t == "xs:decimal" {
            w0 = table_column_number_width(num_digits, num_frac, num_nonneg, fallback_w);
            mode = if num_frac == 0 { 0 } else { 2 };
            qc_mode = 3;
            if num_digits > 0 {
                dhfw = (num_digits + if num_frac != 0 { 1 + num_frac } else { 0 }).min(10);
            }
        } else if t == "xs:dateTime" {
            let mut w: u32 = match date_dq {
                3 => 13,
                2 => 6,
                _ => 7,
            };
            if compat >= 80307 {
                w += 2;
            }
            if is_85 {
                w += 3;
            }
            w0 = w;
            mode = if date_dq == 2 && !is_85 { 0 } else { 2 };
            qc_mode = 3;
        } else if t == "xs:boolean" {
            w0 = 10;
            mode = 1;
            qc_mode = 3;
        } else if t == "v8ui:Picture" {
            w0 = 2;
            qc_mode = 3;
        } else if t == "v8:StandardBeginningDate" {
            w0 = 20;
            mode = 3;
            qc_mode = 3;
        } else if matches!(
            t,
            "v8:TypeDescription" | "v8ui:Color" | "v8ui:Font" | "v8ui:Line" | "v8:StandardPeriod"
        ) {
            mode = 2;
            qc_mode = 3;
        } else if is_clearable_type(t) {
            mode = 2;
            info_clear = true;
            qc_mode = 2;
        } else if let Some(obj) = enum_ref_object(form.cfg, t) {
            mode = 4;
            info_open = false;
            qc_mode = match md_text_prop(obj, "ChoiceMode") {
                Some("FromForm") => 2,
                Some("QuickChoice") => 3,
                _ => u8::from(md_text_prop(obj, "QuickChoice") != Some("false")),
            };
        } else if let Some((kind, obj)) = applied_ref_object(form.cfg, t) {
            mode = 4;
            info_open = true;
            if matches!(kind, MdKind::Catalog | MdKind::ChartOfAccounts) {
                let len = if md_text_prop(obj, "DefaultPresentation") == Some("AsCode") {
                    md_u32_prop(obj, "CodeLength")
                } else {
                    md_u32_prop(obj, "DescriptionLength")
                }
                .unwrap_or(0);
                w0 = if len == 0 {
                    fallback_w
                } else {
                    len.min(fallback_w)
                };
            }
            qc_mode = applied_ref_qc_mode(kind, t, obj);
            ibs_background =
                md_text_prop(obj, "ChoiceDataGetModeOnInputByString") == Some("Background");
        } else if is_system_enum_type(t) {
            if compat >= 80303 {
                mode = 1;
            }
            qc_mode = 3;
        }
    }

    let auto_hor_stretch = if types.is_empty() || set_like {
        true
    } else {
        types.iter().any(|t| match t.as_str() {
            "xs:dateTime" | "xs:boolean" => false,
            "xs:decimal" => num_digits == 0,
            "xs:string" => str_len == 0 || str_len > 10,
            _ => true,
        })
    };

    let list_choice_mode = input.is_some_and(|d| {
        matches!(
            d.attribute("listChoice")
                .or_else(|| d.attribute("listChoiceMode")),
            Some("true")
        )
    });
    let choose_type = input.and_then(|d| d.attribute("chooseType")) != Some("false");
    let multiple_values = input.is_some_and(|d| d.attribute("multipleValues") == Some("true"));
    let list_only = !composite && multiple_values && types.iter().any(|t| t == "v8:ValueListType");

    let quick_choice_prop = match tri_attr(input, "quickChoice") {
        Tri::Auto => match attr.and_then(|a| match a.prop("QuickChoice") {
            Some(Value::Text(t)) => Some(t.as_str()),
            Some(Value::Bool(true)) => Some("Use"),
            Some(Value::Bool(false)) => Some("DontUse"),
            _ => None,
        }) {
            Some("Use") => Tri::True,
            Some("DontUse") => Tri::False,
            _ => Tri::Auto,
        },
        other => other,
    };

    let auto_mark = match tri_attr(input, "autoMark") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => attr.is_some_and(checks_filling),
    };
    let auto_choice = match tri_attr(input, "autoChoice") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => auto_mark,
    };
    let mark_negatives = match tri_attr(input, "markNegatives") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => {
            attr.is_some_and(|a| matches!(a.prop("MarkNegatives"), Some(Value::Bool(true))))
        }
    };

    let is_value_list = is_single && types[0] == "v8:ValueListType";
    let final_qc_for_buttons = is_single;
    let final_quick_choice = is_single && !is_value_list;
    let final_ibs_mode = is_single;

    let quick_for_buttons = match quick_choice_prop {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => final_qc_for_buttons,
    };
    let editable = opts.editable;

    let choice_btn = match tri_attr(input, "choiceBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => {
            if composite && choose_type {
                true
            } else if !editable {
                false
            } else if taxi_or_85 && gt_833 {
                if list_choice_mode {
                    false
                } else if matches!(mode, 2 | 3) {
                    true
                } else if mode == 4 {
                    !quick_for_buttons
                } else {
                    false
                }
            } else {
                list_choice_mode || mode != 0
            }
        }
    };

    let explicit_rep: u8 = match input.and_then(|d| d.attribute("choiceBtnRep")) {
        Some("ShowInDropList") => 1,
        Some("ShowInDropListAndInInputField") => 2,
        Some("ShowInInputField") => 3,
        _ => 0,
    };
    let mut choice_btn_rep: u8 = if !gt_833 {
        3
    } else if !taxi_or_85 {
        if list_choice_mode || quick_for_buttons {
            3
        } else if explicit_rep != 0 {
            explicit_rep
        } else if mode == 4 {
            2
        } else {
            3
        }
    } else if explicit_rep != 0 {
        explicit_rep
    } else if mode == 4 {
        1
    } else {
        3
    };
    if composite && choose_type {
        choice_btn_rep = if choice_btn_rep == 1 { 2 } else { 3 };
    }
    let choice_btn_rep_str = match choice_btn_rep {
        1 => "ShowInDropList",
        2 => "ShowInDropListAndInInputField",
        _ => "ShowInInputField",
    };

    let choice_list_btn = if gt_833 {
        false
    } else {
        match tri_attr(input, "choiceListBtn") {
            Tri::True => true,
            Tri::False => false,
            Tri::Auto => editable && mode == 3,
        }
    };

    let drop_list_btn = if !gt_833 {
        false
    } else {
        match tri_attr(input, "dropListBtn") {
            Tri::True => true,
            Tri::False => false,
            Tri::Auto => {
                if !editable {
                    false
                } else if mode == 3 {
                    true
                } else if taxi_or_85 {
                    list_choice_mode || matches!(mode, 1 | 3 | 4)
                } else {
                    false
                }
            }
        }
    };

    let clear_btn = match tri_attr(input, "clearBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => editable && info_clear && !list_only,
    };

    let spin_btn = match tri_attr(input, "spinBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => false,
    };

    let open_btn = match tri_attr(input, "openBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => info_open && !list_only,
    };

    let mut btns: u32 = 0;
    if choice_list_btn {
        btns += 1;
    }
    if drop_list_btn {
        btns += 1;
    }
    if choice_btn && choice_btn_rep != 1 {
        btns += 1;
    }
    if clear_btn {
        btns += 1;
    }
    if spin_btn {
        btns += if is_85 { 2 } else { 1 };
    }
    if open_btn {
        btns += 1;
    }
    if is_85 {
        if c.attribute("warningOnEditRepres") == Some("Show")
            || desc_prop(o.desc, name, "WarningOnEditRepresentation").as_deref() == Some("Show")
        {
            btns += 1;
        }
        if lf(c, "predefined")
            .and_then(|p| lf(p, "contextMenuRef"))
            .and_then(|r| r.attribute("name"))
            .is_some_and(|cm| {
                o.desc.and_then(|d| d.by_name.get(cm)).is_some_and(|nodes| {
                    nodes.iter().any(|n| {
                        n.children().any(|ch| {
                            ch.tag_name().name() == "ChildItems"
                                && ch.children().any(|item| item.is_element())
                        })
                    })
                })
            })
        {
            btns += 1;
        }
    }
    if compat < 80307 {
        let min_btns = if composite
            || (!types.iter().any(|t| t == "xs:decimal") && !types.iter().any(|t| t == "xs:string"))
        {
            2
        } else {
            1
        };
        btns = btns.max(min_btns);
    }

    let own_width = input
        .and_then(|d| d.attribute("width"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&w| w > 0);
    let auto_max_width = input.and_then(|d| d.attribute("autoMaxWidth")) != Some("false")
        && desc_prop(o.desc, name, "AutoMaxWidth").as_deref() != Some("false");
    let max_width = input
        .and_then(|d| d.attribute("maxWidth"))
        .and_then(|s| s.parse::<u32>().ok())
        .or_else(|| desc_prop(o.desc, name, "MaxWidth").and_then(|s| s.parse::<u32>().ok()))
        .unwrap_or(0);

    let (width, use_std_font, final_btns) = match own_width {
        Some(ow) => (ow, true, if compat >= 80307 { btns } else { 0 }),
        None => {
            if !auto_max_width && max_width > 0 && max_width < w0 {
                (max_width, false, 0)
            } else if auto_max_width && w0 > 40 {
                (40, false, 0)
            } else {
                (w0, false, btns)
            }
        }
    };

    let height: u32 = input
        .and_then(|d| d.attribute("rowsCount"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&h| h > 0)
        .unwrap_or_else(|| {
            if c.attribute("autoCellHeight") == Some("true")
                || attr.is_some_and(|a| matches!(a.prop("MultiLine"), Some(Value::Bool(true))))
            {
                3
            } else if input.is_some_and(|d| d.attribute("multiLine") == Some("true")) {
                if is_85 { 3 } else { 2 }
            } else {
                1
            }
        });

    let stretch = match desc_prop(o.desc, name, "HorizontalStretch")
        .or_else(|| {
            input
                .and_then(|d| d.attribute("horStretch"))
                .map(str::to_string)
        })
        .as_deref()
    {
        Some("true") => true,
        Some("false") => false,
        _ => is_85 || auto_hor_stretch || (compat >= 80310 && list_choice_mode),
    };

    let has_date = types.iter().any(|t| t == "xs:dateTime");
    let format = c
        .attribute("format")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            attr.and_then(|a| ru(a.prop("Format")))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .or_else(|| has_date.then(|| default_date_fmt.to_string()));
    let input_format = input
        .and_then(|d| d.attribute("editFormat"))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            attr.and_then(|a| ru(a.prop("EditFormat")))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .or_else(|| has_date.then(|| default_date_fmt.to_string()));

    let mask = input
        .and_then(|d| d.attribute("mask"))
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .or_else(|| {
            attr.and_then(|a| match a.prop("Mask") {
                Some(Value::Text(t)) if !t.is_empty() => Some(t.clone()),
                _ => None,
            })
        });

    let enable_create = resolve_table_column_create_button(
        form.cfg,
        &types,
        set_like,
        tri_attr(input, "createBtn"),
        attr,
    );

    let mut resolved_qc = quick_choice_prop;
    if final_quick_choice {
        match qc_mode {
            0 if resolved_qc == Tri::Auto => resolved_qc = Tri::False,
            1 if resolved_qc == Tri::Auto => resolved_qc = Tri::True,
            2 => resolved_qc = Tri::False,
            3 => resolved_qc = Tri::True,
            _ => {}
        }
    }

    let search_on_input = if types.is_empty() || set_like {
        Some("Check")
    } else {
        None
    };

    let choice_val: Option<&str> = if mode == 4 {
        if let Some(a) = attr {
            match a.prop("ChoiceFoldersAndItems") {
                Some(Value::Text(t)) if t == "Folders" => Some("Folders"),
                Some(Value::Text(t)) if t == "FoldersAndItems" => None,
                _ => Some("Items"),
            }
        } else if lf(c, "propName")
            .and_then(|p| p.text())
            .is_some_and(|p| p.contains('.'))
            && data_object(form, o.desc, c).is_some()
        {
            Some("Items")
        } else if compat < 80314 {
            None
        } else {
            Some("Items")
        }
    } else {
        None
    };

    let mut out = String::new();
    if opts.emit_footer_and_header
        && let Some(fh) = c.attribute("footerHAlign")
    {
        out.push_str(&format!(" footerHAlign=\"{}\"", esc(fh)));
    }
    if let Some(f) = &format {
        out.push_str(&format!(" format=\"{}\"", esc(f)));
    }
    if let Some(f) = &input_format {
        out.push_str(&format!(" inputFormat=\"{}\"", esc(f)));
    }
    if opts.emit_wrap_and_mark {
        if input.is_some_and(|d| d.attribute("wrap") == Some("false")) {
            out.push_str(" wrap=\"false\"");
        }
        if mark_negatives {
            out.push_str(" markNegatives=\"true\"");
        }
    }
    if drop_list_btn {
        out.push_str(" dropListBtn=\"true\"");
    }
    if choice_btn {
        out.push_str(" choiceBtn=\"true\"");
    }
    if choice_list_btn {
        out.push_str(" choiceListBtn=\"true\"");
    }
    out.push_str(&format!(
        " choiceBtnRepresentation=\"{choice_btn_rep_str}\""
    ));
    if clear_btn {
        out.push_str(" clearBtn=\"true\"");
    }
    if spin_btn {
        out.push_str(" spinBtn=\"true\"");
    }
    if open_btn {
        out.push_str(" openBtn=\"true\"");
    }
    if auto_choice {
        out.push_str(" autoChoice=\"true\"");
    }
    if auto_mark {
        out.push_str(" autoMark=\"true\"");
    }
    if let Some(m) = &mask {
        out.push_str(&format!(" mask=\"{}\"", esc(m)));
    }
    match enable_create {
        Tri::True => out.push_str(" enableCreateButton=\"true\""),
        Tri::Auto => out.push_str(" enableCreateButton=\"auto\""),
        Tri::False => {}
    }
    match resolved_qc {
        Tri::True => out.push_str(" quickChoice=\"true\""),
        Tri::Auto => out.push_str(" quickChoice=\"auto\""),
        Tri::False => {}
    }
    if !final_quick_choice {
        out.push_str(" finalQuickChoice=\"false\"");
    }
    if ibs_background {
        out.push_str(" inputByStringChoiceDataGetMode=\"Background\"");
    }
    if !final_ibs_mode {
        out.push_str(" finalInputByStringChoiceDataGetMode=\"false\"");
    }
    if let Some(s) = search_on_input {
        out.push_str(&format!(" searchOnInput=\"{s}\""));
    }
    if let Some(ch) = choice_val {
        out.push_str(&format!(" choice=\"{ch}\""));
    }
    if list_choice_mode {
        out.push_str(" listChoiceMode=\"true\"");
    }
    if opts.emit_footer_and_header && c.attribute("showInHeader") == Some("false") {
        out.push_str(" showInHeader=\"false\"");
    }
    if stretch {
        out.push_str(" stretch=\"Hor\"");
    }
    out.push_str(&format!(" width=\"{width}\""));
    if use_std_font {
        out.push_str(" useStdFontForWidthCalculate=\"true\"");
    }
    if final_btns > 0 {
        out.push_str(&format!(" buttonsCount=\"{final_btns}\""));
    }
    out.push_str(&format!(" height=\"{height}\""));
    if let Some(fix) = c.attribute("fixedInTable") {
        out.push_str(&format!(" fixedInTable=\"{}\"", esc(fix)));
    }
    out.push_str(opts.importance);
    if dhfw > 0 {
        out.push_str(&format!(" defaultHeaderFooterWidth=\"{dhfw}\""));
    }
    if opts.emit_auto_width_in_table {
        let aw = match c.attribute("autoWidthInTable") {
            Some(v) if v != "Auto" => v,
            _ if is_85 => "ByDataAndTitle",
            _ => "None",
        };
        out.push_str(&format!(" autoWidthInTable=\"{}\"", esc(aw)));
    }
    out
}

fn column(o: &mut Out, c: Node, table: &str, form: &Form) -> Result<(), String> {
    let name = c.attribute("name").unwrap_or_default();
    if form.hidden.contains(name)
        || c.attribute("userVisible") == Some("false")
        || (!o.user_shown.contains(name) && user_hidden_in(o.desc, name))
    {
        return Ok(());
    }
    let input = c.attribute("kind") == Some("InputField");
    if input && !o.storage {
        let editable = c.attribute("readOnly") != Some("true")
            && !c.ancestors().any(|a| {
                matches!(a.tag_name().name(), "table" | "group")
                    && a.attribute("readOnly") == Some("true")
            });
        let title = column_title(form, o.desc, c, name)?;
        let importance = match c
            .attribute("displayImportance")
            .map(str::to_string)
            .or_else(|| desc_attr(o.desc, name, "DisplayImportance"))
        {
            Some(v) if v != "Usual" => format!(" displayImportance=\"{}\"", esc(&v)),
            _ => " displayImportance=\"Auto\"".to_string(),
        };
        let attrs = input_table_column_attrs(
            o,
            c,
            form,
            InputTableColumnOpts {
                editable,
                emit_wrap_and_mark: true,
                emit_footer_and_header: true,
                emit_auto_width_in_table: true,
                importance: &importance,
            },
        );
        let def = if c.attribute("defItem") == Some("true") {
            " def=\"true\""
        } else {
            ""
        };
        let cm =
            context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
        let tooltip = if matches!(c.attribute("tooltipRepres"), None | Some("Balloon")) {
            lf(c, "tooltip")
                .and_then(|t| t.text())
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .or_else(|| data_tooltip(form, o.desc, c))
                .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let headless = c
            .ancestors()
            .find(|a| a.has_tag_name((NS_LF, "table")))
            .is_some_and(|t| t.attribute("showHeader") == Some("false"));
        let (inv, shown_title) = if headless || c.attribute("showInHeader") == Some("false") {
            (
                format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
                String::new(),
            )
        } else {
            (
                String::new(),
                format!("<hlfl:title>{}</hlfl:title>", esc(&title)),
            )
        };
        o.item(
            name,
            Some(table),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{attrs}>{tooltip}{inv}<hlfl:e \
formItem=\"{}\" readOnly=\"true\"{def}>{shown_title}<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
                esc(name),
                esc(cm)
            ),
        );
        context_menu(o, c);
        return Ok(());
    }
    let input_ref = input && column_catalog(form, c).is_some();
    if input && !input_ref && !matches!(field_type(c), Ok(FieldType::String(_))) {
        return Err(format!("the layout of the column {name} (InputField)"));
    }
    if !input
        && c.attribute("kind") != Some("LabelField")
        && c.attribute("kind") != Some("CheckBoxField")
    {
        return Err(format!(
            "the layout of the column {name} ({})",
            c.attribute("kind").unwrap_or_default()
        ));
    }
    let own_width = lf(c, "textData")
        .or_else(|| lf(c, "inputData"))
        .and_then(|d| d.attribute("width"));
    let primitive_types: Vec<&str> = lf(c, "tdp")
        .into_iter()
        .flat_map(|t| t.children())
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| n.text())
        .collect();
    let primitive = primitive_types.len() > 1
        && primitive_types.iter().all(|t| {
            matches!(
                *t,
                "xs:string" | "xs:decimal" | "xs:dateTime" | "xs:boolean"
            )
        });
    if primitive && own_width.is_none() {
        return Err(format!(
            "the layout of the column {name} of several primitive types without its own width"
        ));
    }
    let t = if primitive {
        FieldType::Any
    } else {
        list_column_type(c)?
    };
    let title = column_title(form, o.desc, c, name)?;
    let stretch = if stretches(&t) && !primitive {
        " stretch=\"Hor\""
    } else {
        ""
    };
    let size = match &t {
        _ if primitive => " width=\"0\" height=\"1\" displayImportance=\"Auto\"".to_string(),
        FieldType::Ref if input_ref => {
            let width = column_catalog(form, c)
                .and_then(|o| match o.prop("DescriptionLength") {
                    Some(Value::Text(t)) => t.trim().parse::<u32>().ok(),
                    _ => None,
                })
                .ok_or_else(|| format!("the width of the column {name} of a reference"))?;
            format!(
                "{stretch} width=\"{}\" buttonsCount=\"2\" height=\"1\" displayImportance=\"Auto\"",
                width.min(40)
            )
        }
        FieldType::Ref => {
            let width = column_catalog(form, c)
                .and_then(|o| match o.prop("DescriptionLength") {
                    Some(Value::Text(t)) => t.trim().parse::<u32>().ok(),
                    _ => None,
                })
                .map_or(15, |l| l.clamp(1, 15));
            format!("{stretch} width=\"{width}\" height=\"1\" displayImportance=\"Auto\"")
        }
        FieldType::String(0) | FieldType::Enum => {
            format!("{stretch} width=\"15\" height=\"1\" displayImportance=\"Auto\"")
        }
        FieldType::String(l) => format!(
            "{stretch} width=\"{}\" height=\"1\" displayImportance=\"Auto\" defaultHeaderFooterWidth=\"{}\"",
            (*l).min(40),
            (*l).min(20)
        ),
        FieldType::Number(d, _) => format!(
            " width=\"{}\" height=\"1\" displayImportance=\"Auto\" defaultHeaderFooterWidth=\"{}\"",
            (*d).min(40) - u32::from(number_nonnegative(c)),
            (*d).min(10)
        ),
        FieldType::Date => {
            " format=\"DLF=D\" width=\"9\" height=\"1\" displayImportance=\"Auto\"".to_string()
        }
        FieldType::DateTime | FieldType::PeriodBound => {
            " format=\"DLF=DT\" width=\"15\" height=\"1\" displayImportance=\"Auto\"".to_string()
        }
        FieldType::Time => {
            " format=\"DLF=T\" width=\"8\" height=\"1\" displayImportance=\"Auto\"".to_string()
        }
        FieldType::Boolean => " height=\"1\" displayImportance=\"Auto\"".to_string(),
        FieldType::ValueList
        | FieldType::TypeDescription
        | FieldType::StandardPeriod
        | FieldType::CompositeRef
        | FieldType::Characteristic
        | FieldType::ExchangePlanRef
        | FieldType::AnyRef
        | FieldType::RefOrString
        | FieldType::Any
        | FieldType::Picture
        | FieldType::ComposerField => {
            return Err(format!("the layout of the column {name} of the type {t:?}"));
        }
    };
    let size = match own_width {
        Some(w) => replace_width(&size, w),
        None => size,
    };
    let size = match desc_prop(o.desc, name, "HorizontalStretch").as_deref() {
        Some("true") if !size.contains(" stretch=\"Hor\"") => format!(" stretch=\"Hor\"{size}"),
        Some("false") => size.replacen(" stretch=\"Hor\"", "", 1),
        _ => size,
    };
    let size = match c.attribute("fixedInTable") {
        Some(f) => size.replacen(
            " height=\"1\"",
            &format!(" height=\"1\" fixedInTable=\"{}\"", esc(f)),
            1,
        ),
        None => size,
    };
    let mode = if input_ref {
        let wrap = if !o.storage
            && lf(c, "inputData").is_some_and(|d| d.attribute("wrap") == Some("false"))
        {
            " wrap=\"false\""
        } else {
            ""
        };
        let attrs = ref_attrs(form, o.desc, c, false);
        let attrs = attrs
            .split_once(" enableCreateButton=")
            .map_or(attrs.as_str(), |(head, _)| head)
            .to_string();
        format!("{wrap} {attrs}")
    } else if input {
        let wrap = if !o.storage
            && lf(c, "inputData").is_some_and(|d| d.attribute("wrap") == Some("false"))
        {
            " wrap=\"false\""
        } else {
            ""
        };
        let auto = if data_attribute(form, o.desc, c).is_some_and(checks_filling) {
            " autoChoice=\"true\" autoMark=\"true\""
        } else {
            ""
        };
        let mask = lf(c, "inputData")
            .and_then(|d| d.attribute("mask"))
            .filter(|m| !m.is_empty())
            .map(str::to_string)
            .or_else(|| {
                data_attribute(form, o.desc, c).and_then(|a| match a.prop("Mask") {
                    Some(Value::Text(t)) if !t.is_empty() => Some(t.clone()),
                    _ => None,
                })
            })
            .map(|m| format!(" mask=\"{}\"", esc(&m)))
            .unwrap_or_default();
        format!(
            "{wrap} choiceBtnRepresentation=\"ShowInInputField\"{auto}{mask} quickChoice=\"true\""
        )
    } else if t == FieldType::Boolean {
        " mode=\"Check\"".to_string()
    } else if data_attribute(form, o.desc, c)
        .is_some_and(|a| matches!(a.prop("MarkNegatives"), Some(Value::Bool(true))))
    {
        " mode=\"Text\" markNegatives=\"true\"".to_string()
    } else {
        " mode=\"Text\"".to_string()
    };
    let footer = c
        .attribute("footerHAlign")
        .map(|v| format!(" footerHAlign=\"{}\"", esc(v)))
        .unwrap_or_default();
    let mode = if input && o.storage {
        let wrap = if lf(c, "inputData").is_some_and(|d| d.attribute("wrap") == Some("false")) {
            " wrap=\"false\""
        } else {
            ""
        };
        format!("{footer}{wrap}{mode}")
    } else {
        format!("{mode}{footer}")
    };
    let def = if c.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    let tooltip = if matches!(c.attribute("tooltipRepres"), None | Some("Balloon")) {
        lf(c, "tooltip")
            .and_then(|t| t.text())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .or_else(|| data_tooltip(form, o.desc, c))
            .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let headless = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("showHeader") == Some("false"));
    let (header, inv, shown_title) = if headless {
        (
            "",
            format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
            String::new(),
        )
    } else if c.attribute("showInHeader") == Some("false") {
        (
            " showInHeader=\"false\"",
            format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
            String::new(),
        )
    } else {
        (
            "",
            String::new(),
            format!("<hlfl:title>{}</hlfl:title>", esc(&title)),
        )
    };
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{mode}{header}{size} autoWidthInTable=\"None\">{tooltip}{inv}<hlfl:e \
formItem=\"{}\" readOnly=\"true\"{def}>{shown_title}<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}

fn replace_width(size: &str, w: &str) -> String {
    match size.find(" width=\"") {
        Some(i) => {
            let start = i + " width=\"".len();
            let end = size[start..]
                .find('"')
                .map_or(size.len(), |e| start + e + 1);
            format!(
                "{}{}\" useStdFontForWidthCalculate=\"true\"{}",
                &size[..start],
                w,
                &size[end..]
            )
        }
        None => size.to_string(),
    }
}

fn column_group(o: &mut Out, g: Node, table: &str, form: &Form) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return Ok(());
    }
    if g.attribute("showInHeader") == Some("false") {
        return Err(format!(
            "the layout of the group of columns {name} without its header"
        ));
    }
    let title = lf(g, "title").and_then(|t| t.text()).unwrap_or_default();
    let tooltip = lf(g, "tooltip")
        .and_then(|t| t.text())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumnsGroup\" grouping=\"{}\" showInHeader=\"true\">{tooltip}<hlfl:e \
formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            esc(g.attribute("grouping").unwrap_or("Horizontal")),
            esc(name),
            esc(title)
        ),
    );
    for c in lf_all(g, "field") {
        column(o, c, name, form)?;
    }
    Ok(())
}

fn data_attribute<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Option<&'c md_model::Child> {
    let (o, field) = data_object(form, desc, c)?;
    o.children.iter().find(|a| {
        matches!(
            a.tag,
            ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
        ) && crate::names::same(&a.name, &field)
    })
}

fn resolve_table_field<'c>(
    cfg: &'c Configuration,
    table: &str,
    field: String,
) -> Option<(&'c md_model::MdObject, String)> {
    let (kind, name) = table.split_once('.')?;
    let name = name.split('.').next().unwrap_or(name);
    let o = cfg.objects.iter().find(|o| {
        o.name == name
            && matches!(
                (kind, o.kind),
                ("Catalog" | "Справочник", MdKind::Catalog)
                    | ("Document" | "Документ", MdKind::Document)
                    | ("DataProcessor" | "Обработка", MdKind::DataProcessor)
                    | (
                        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик",
                        MdKind::ChartOfCharacteristicTypes
                    )
                    | ("ChartOfAccounts" | "ПланСчетов", MdKind::ChartOfAccounts)
                    | (
                        "ChartOfCalculationTypes" | "ПланВидовРасчета",
                        MdKind::ChartOfCalculationTypes
                    )
                    | (
                        "InformationRegister" | "РегистрСведений",
                        MdKind::InformationRegister
                    )
                    | (
                        "AccumulationRegister" | "РегистрНакопления",
                        MdKind::AccumulationRegister
                    )
                    | (
                        "AccountingRegister" | "РегистрБухгалтерии",
                        MdKind::AccountingRegister
                    )
                    | (
                        "CalculationRegister" | "РегистрРасчета",
                        MdKind::CalculationRegister
                    )
                    | (
                        "DocumentJournal" | "ЖурналДокументов",
                        MdKind::DocumentJournal
                    )
                    | ("ExchangePlan" | "ПланОбмена", MdKind::ExchangePlan)
                    | ("BusinessProcess" | "БизнесПроцесс", MdKind::BusinessProcess)
                    | ("Task" | "Задача", MdKind::Task)
            )
    })?;
    Some((o, field))
}

fn data_objects<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Vec<(&'c md_model::MdObject, String)> {
    let Some(path) = lf(c, "propName").and_then(|p| p.text()) else {
        return Vec::new();
    };
    let Some((list, field)) = path.split_once('.') else {
        return Vec::new();
    };
    let fallback_xml: Option<std::sync::Arc<str>>;
    let fallback_doc: Option<Document<'_>>;
    let fallback_idx: Option<DescIndex<'_>>;
    let idx = match desc {
        Some(d) => d,
        None => {
            fallback_xml = form_description(form);
            fallback_doc = fallback_xml
                .as_deref()
                .and_then(|d| Document::parse(d.trim_start_matches('\u{feff}')).ok());
            fallback_idx = fallback_doc.as_ref().map(DescIndex::new);
            let Some(i) = fallback_idx.as_ref() else {
                return Vec::new();
            };
            i
        }
    };
    let Some(a) = idx.attr_by_folded.get(&bsl_prim::fold_name(list)).copied() else {
        return Vec::new();
    };
    let Some(attr) = a.attribute("name") else {
        return Vec::new();
    };
    let object_type = a
        .descendants()
        .find(|n| n.tag_name().name() == "Type" && n.children().all(|c| !c.is_element()))
        .and_then(|t| t.text())
        .and_then(|t| t.strip_prefix("cfg:"))
        .and_then(|t| {
            let (k, n) = t.split_once('.')?;
            Some(format!("{}.{n}", k.strip_suffix("Object")?))
        });
    if let Some(m) = object_type {
        return resolve_table_field(form.cfg, &m, field.to_string())
            .into_iter()
            .collect();
    }
    let la = super::dlist::list_attr(idx.doc.input_text(), attr);
    if la.manual_query {
        let Some(q) = la.query_text.as_deref() else {
            return Vec::new();
        };
        return super::dlist::column_sources(q, field)
            .into_iter()
            .filter_map(|(t, f)| resolve_table_field(form.cfg, &t, f))
            .collect();
    }
    let Some(m) = idx.list_main_table(attr) else {
        return Vec::new();
    };
    resolve_table_field(form.cfg, &m, field.to_string())
        .into_iter()
        .collect()
}

fn data_object<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Option<(&'c md_model::MdObject, String)> {
    data_objects(form, desc, c).into_iter().next()
}

fn formatted_string(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children()
            .any(|c| c.text().is_some_and(|x| x.ends_with(":FormattedString")))
    })
}

fn desc_attribute_title(desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let path = lf(n, "propName")?.text()?;
    if path.contains('.') {
        return None;
    }
    let attr = desc?
        .attr_by_folded
        .get(&bsl_prim::fold_name(path))
        .copied()?;
    attr.children()
        .find(|t| t.tag_name().name() == "Title")
        .and_then(ru_of)
}

fn desc_column_title(desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let path = lf(n, "propName")?.text()?;
    let (attr, column) = path.split_once('.')?;
    if column.contains('.') {
        return None;
    }
    let col = desc?
        .attr_by_folded
        .get(&bsl_prim::fold_name(attr))
        .copied()?
        .descendants()
        .filter(|c| c.tag_name().name() == "Column")
        .find(|c| {
            c.attribute("name")
                .is_some_and(|x| crate::names::same(x, column))
        })?;
    Some(
        col.children()
            .find(|t| t.tag_name().name() == "Title")
            .and_then(ru_of)
            .unwrap_or_else(|| col.attribute("name").unwrap_or_default().to_string()),
    )
}

fn desc_attribute_type(desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let path = lf(n, "propName")?.text()?;
    if path.contains('.') {
        return None;
    }
    desc?
        .attr_by_folded
        .get(&bsl_prim::fold_name(path))
        .copied()?
        .descendants()
        .find(|t| t.tag_name().name() == "Type" && t.children().all(|c| !c.is_element()))
        .and_then(|t| t.text())
        .map(str::to_string)
}

fn constant_of<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Option<&'c md_model::MdObject> {
    let path = lf(c, "propName")?.text()?;
    let (attr, constant) = path.split_once('.')?;
    let fallback_xml: Option<std::sync::Arc<str>>;
    let fallback_doc: Option<Document<'_>>;
    let fallback_idx: Option<DescIndex<'_>>;
    let idx = match desc {
        Some(d) => d,
        None => {
            fallback_xml = form_description(form);
            fallback_doc = fallback_xml
                .as_deref()
                .and_then(|d| Document::parse(d.trim_start_matches('\u{feff}')).ok());
            fallback_idx = fallback_doc.as_ref().map(DescIndex::new);
            fallback_idx.as_ref()?
        }
    };
    let set = idx
        .attr_by_folded
        .get(&bsl_prim::fold_name(attr))
        .copied()?
        .descendants()
        .any(|n| n.tag_name().name() == "Type" && n.text() == Some("cfg:ConstantsSet"));
    if !set {
        return None;
    }
    form.cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Constant && crate::names::same(&o.name, constant))
}

fn standard_attr_en(field: &str) -> Option<&'static str> {
    const MAP: &[(&str, &str)] = &[
        ("Code", "Код"),
        ("Description", "Наименование"),
        ("Owner", "Владелец"),
        ("Parent", "Родитель"),
        ("Ref", "Ссылка"),
        ("DeletionMark", "ПометкаУдаления"),
        ("IsFolder", "ЭтоГруппа"),
        ("Predefined", "Предопределенный"),
        ("PredefinedDataName", "ИмяПредопределенныхДанных"),
        ("Date", "Дата"),
        ("Number", "Номер"),
        ("Posted", "Проведен"),
        ("Period", "Период"),
        ("Recorder", "Регистратор"),
        ("LineNumber", "НомерСтроки"),
        ("Active", "Активность"),
        ("ValueType", "ТипЗначения"),
        ("Order", "Порядок"),
        ("Type", "Вид"),
        ("OffBalance", "Забалансовый"),
        ("Started", "Стартован"),
        ("Completed", "Завершен"),
        ("HeadTask", "ВедущаяЗадача"),
        ("BusinessProcess", "БизнесПроцесс"),
        ("RoutePoint", "ТочкаМаршрута"),
        ("Executed", "Выполнена"),
        ("ThisNode", "ЭтотУзел"),
        ("SentNo", "НомерОтправленного"),
        ("ReceivedNo", "НомерПринятого"),
    ];
    MAP.iter()
        .find(|(en, ru)| crate::names::same(field, en) || crate::names::same(field, ru))
        .map(|(en, _)| *en)
}

fn data_tooltip(form: &Form, desc: Option<&DescIndex<'_>>, c: Node) -> Option<String> {
    for (o, field) in data_objects(form, desc, c) {
        if let Some(a) = o.children.iter().find(|a| {
            matches!(
                a.tag,
                ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
            ) && crate::names::same(&a.name, &field)
        }) && let Some(tip) = ru(a.prop("ToolTip"))
        {
            return Some(tip.to_string());
        }
        if let Some(en) = standard_attr_en(&field)
            && let Some(Value::StandardAttributes(l)) = o.prop("StandardAttributes")
            && let Some(tip) = l.iter().find(|a| a.name == en).and_then(|a| {
                ru(a.props
                    .iter()
                    .find(|p| p.name == "ToolTip")
                    .map(|p| &p.value))
            })
        {
            return Some(tip.to_string());
        }
        if o.kind == MdKind::DocumentJournal
            && let Some(col) = o
                .children
                .iter()
                .find(|ch| ch.tag == ChildTag::Column && crate::names::same(&ch.name, &field))
            && let Some(Value::RefList(refs)) = col.prop("References")
            && let Some(first) = refs.first()
        {
            let parts: Vec<&str> = first.name.split('.').collect();
            if let ["Document" | "Документ", doc, "Attribute" | "Реквизит", attr] = parts.as_slice()
                && let Some(d) = form
                    .cfg
                    .objects
                    .iter()
                    .find(|d| d.kind == MdKind::Document && d.name == *doc)
                && let Some(a) = d
                    .children
                    .iter()
                    .find(|ch| ch.tag == ChildTag::Attribute && ch.name == *attr)
                && let Some(tip) = ru(a.prop("ToolTip"))
            {
                return Some(tip.to_string());
            }
        }
    }
    None
}

fn name_words(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if i > 0 && ch.is_uppercase() {
            out.push(' ');
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn column_title(
    form: &Form,
    desc: Option<&DescIndex<'_>>,
    c: Node,
    name: &str,
) -> Result<String, String> {
    if let Some(t) = lf(c, "title").and_then(|t| t.text()) {
        return Ok(t.to_string());
    }
    if let Ok(t) = title_of(form, name) {
        if super::pform::is_platform(form.id)
            && !t.contains(' ')
            && t.chars().any(char::is_uppercase)
        {
            return Ok(name_words(t));
        }
        return Ok(t.to_string());
    }
    if let Some(p) = lf(c, "propName")
        .and_then(|p| p.text())
        .filter(|p| p.starts_with("КОМПОНОВЩИКНАСТРОЕК.USERSETTINGS["))
    {
        return Ok(if p.ends_with("].USE") {
            "Использование".to_string()
        } else {
            String::new()
        });
    }
    if let Some((o, field)) = data_object(form, desc, c).filter(|(o, _)| o.kind == MdKind::Document)
    {
        let standard = match field.as_str() {
            "DATE" => Some(("Date", "Дата")),
            "NUMBER" => Some(("Number", "Номер")),
            _ => None,
        };
        if let Some((en, ru_name)) = standard {
            let own = match o.prop("StandardAttributes") {
                Some(Value::StandardAttributes(l)) => {
                    l.iter().find(|a| a.name == en).and_then(|a| {
                        ru(a.props
                            .iter()
                            .find(|p| p.name == "Synonym")
                            .map(|p| &p.value))
                    })
                }
                _ => None,
            };
            return Ok(own.unwrap_or(ru_name).to_string());
        }
    }
    if let Some((_, field)) = lf(c, "propName")
        .and_then(|p| p.text())
        .and_then(|p| p.split_once('.'))
        && !field.contains('.')
    {
        let standard = match field {
            "PERIOD" => Some("Период"),
            "RECORDER" => Some("Регистратор"),
            "LINENUMBER" => Some("Номер строки"),
            "DATE" => Some("Дата"),
            "NUMBER" => Some("Номер"),
            "TYPE" => Some("Тип документа"),
            "VALUETYPE" => Some("Тип значения"),
            "REF" => Some("Ссылка"),
            "DELETIONMARK" => Some("Пометка удаления"),
            "PREDEFINED" => Some("Предопределенный"),
            "PREDEFINEDDATANAME" => Some("Имя предопределенных данных"),
            "PARENT" => Some("Родитель"),
            "OWNER" => Some("Владелец"),
            _ => None,
        };
        if let Some(t) = standard {
            return Ok(t.to_string());
        }
    }
    let prop_name = lf(c, "propName").and_then(|p| p.text()).unwrap_or_default();
    if let Some(rest) = prop_name.split_once(".REGISTERRECORDS.").map(|(_, r)| r)
        && let Some((register, field)) = rest.split_once('.')
    {
        let standard = match field {
            "LINENUMBER" => Some("N"),
            "RECORDTYPE" => Some("Вид движения"),
            "ACTIVE" => Some("Активность"),
            "PERIOD" => Some("Период"),
            "RECORDER" => Some("Регистратор"),
            _ => None,
        };
        if let Some(t) = standard {
            return Ok(t.to_string());
        }
        let fold = |s: &str| bsl_prim::fold_name(s);
        if let Some(a) = form
            .cfg
            .objects
            .iter()
            .filter(|r| {
                matches!(
                    r.kind,
                    MdKind::AccumulationRegister | MdKind::InformationRegister
                )
            })
            .find(|r| fold(&r.name) == fold(register))
            .and_then(|r| r.children.iter().find(|a| fold(&a.name) == fold(field)))
        {
            return Ok(a
                .synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or_else(|| a.name.clone(), |(_, t)| t.clone()));
        }
    }
    let prop = lf(c, "propName").and_then(|p| p.text()).unwrap_or_default();
    if prop.matches('.').count() == 2 && prop.ends_with(".LINENUMBER") {
        return Ok("N".to_string());
    }
    let synonym = |a: &md_model::Child| {
        a.synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map_or_else(|| a.name.clone(), |(_, t)| t.clone())
    };
    if let Some((o, field)) = data_object(form, desc, c)
        && let Some((section, total)) = field.split_once(".TOTAL")
        && let Some(a) = o
            .children
            .iter()
            .filter(|t| {
                t.tag == ChildTag::TabularSection
                    && bsl_prim::fold_name(&t.name) == bsl_prim::fold_name(section)
            })
            .flat_map(|t| t.children.iter())
            .find(|a| bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(total))
    {
        return Ok(format!("{} (итог)", synonym(a)));
    }
    if let Some((_, uuid)) = prop.rsplit_once('.').and_then(|(_, l)| l.split_once(':'))
        && let Some(g) = brace::Guid::parse(&uuid.to_ascii_lowercase())
        && let Some(a) = form
            .cfg
            .objects
            .iter()
            .flat_map(|o| o.children.iter())
            .find(|a| a.id == g)
    {
        return Ok(synonym(a));
    }
    if let Some(k) = constant_of(form, desc, c) {
        return Ok(k
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map_or_else(|| k.name.clone(), |(_, t)| t.clone()));
    }
    if let Some(t) = desc_attribute_title(desc, c) {
        return Ok(t);
    }
    if let Some(t) = desc_column_title(desc, c) {
        return Ok(t);
    }
    if let Some((o, field)) = data_object(form, desc, c)
        && let Some(ca) = super::generated::catalog_common_attr(form.cfg, o, &field)
    {
        return Ok(ca
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map_or_else(|| ca.name.clone(), |(_, t)| t.clone()));
    }
    let a = data_attribute(form, desc, c)
        .or_else(|| collection_attr(form, desc, c).and_then(|(_, a)| a))
        .ok_or_else(|| format!("the title of the field {name}"))?;
    Ok(a.synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map_or_else(|| a.name.clone(), |(_, t)| t.clone()))
}

fn packed_width(w: &str) -> Option<(u32, u32)> {
    let w: u32 = w.parse().ok()?;
    (w >= 1_000_000).then_some((w % 100_000, (w / 100_000) % 10))
}
