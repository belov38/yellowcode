use super::model::{Refusal, flag, fold, local, text};
use super::texts;
use super::wire::esc;
use md_model::{Configuration, MdKind, MdObject, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Navigator,
    Tools,
}

const NAVIGATOR_GROUP: &str = "77ea1b8f-dd79-4717-9dba-5628e7f348cf";
const NAVIGATOR_GROUP_PICTURE: &str = "v8res://mngcore/GroupLists.zip";
const TOOLS_GROUP: &str = "aabb34e1-98c1-4bd0-bf7f-243f95437b44";
const TOOLS_GROUP_PICTURE: &str = "v8res://mngcore/GroupService.zip";

#[derive(Clone, Debug)]
struct Command {
    group: Group,
    key: (String, String, String),
    object: String,
    object_name: String,
    xml: String,
}

#[derive(Clone, Debug)]
struct Node {
    id: String,
    path: String,
    shown: String,
    commands: Vec<Command>,
    children: Vec<Node>,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub id: String,
    pub name: String,
    pub shown: String,
    pub picture: Option<String>,
    root: Node,
}

impl Section {
    pub fn command_xml(&self) -> String {
        let pic = self
            .picture
            .as_ref()
            .map(|p| {
                format!(
                    "<pic xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" xmlns:d2p1=\"http://v8.1c.ru/8.1/data/ui\" \
t=\"false\" ref=\"d2p1:{}\"/>",
                    esc(p)
                )
            })
            .unwrap_or_default();
        command_answer(
            &self.id,
            &format!("Subsystem.{}", self.name),
            &format!("Подсистема.{}", self.name),
            &self.name,
            &format!("e1cib/command/Подсистема.{}", self.name),
            &self.shown,
            &pic,
        )
    }

    pub fn navigator_xml(&self, hidden: &HashSet<String>) -> Result<Option<String>, String> {
        let Some(body) = node_body(&self.root, hidden, true)? else {
            return Ok(None);
        };
        Ok(Some(format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:cmi=\"http://v8.1c.ru/8.2/managed-application/cmi\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{body}</response>"
        )))
    }
}

pub fn command_answer(
    id: &str,
    name_int: &str,
    name_rus: &str,
    md: &str,
    url: &str,
    shown: &str,
    more: &str,
) -> String {
    let shown = esc(shown);
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
id=\"0:{id}\" nameInt=\"{}\" nameRus=\"{}\" md=\"{}\" url=\"{}\"><text xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{shown}</text>\
<tooltip xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{shown}</tooltip>{more}</response>",
        esc(name_int),
        esc(name_rus),
        esc(md),
        esc(url)
    )
}

fn group_xml(node: &Node, hidden: &HashSet<String>, group: Group) -> String {
    let (id, text, picture, cat, order) = match group {
        Group::Navigator => (
            NAVIGATOR_GROUP,
            texts::NAVIGATOR_GROUP,
            NAVIGATOR_GROUP_PICTURE,
            "navigator",
            1,
        ),
        Group::Tools => (
            TOOLS_GROUP,
            texts::TOOLS_GROUP,
            TOOLS_GROUP_PICTURE,
            "panel",
            2,
        ),
    };
    let commands: String = node
        .commands
        .iter()
        .filter(|c| c.group == group && !hidden.contains(&c.object))
        .map(|c| c.xml.as_str())
        .collect();
    if commands.is_empty() {
        return String::new();
    }
    let text = esc(texts::text(text));
    format!(
        "<cmi:group id=\"{id}\" cat=\"{cat}\" order=\"{order}\"><cmi:text>{text}</cmi:text><cmi:tooltip>{text}</cmi:tooltip>\
<cmi:pic tx=\"0\" ty=\"0\" url=\"{picture}\"/>{commands}</cmi:group>"
    )
}

fn node_body(node: &Node, hidden: &HashSet<String>, top: bool) -> Result<Option<String>, String> {
    let mut out = group_xml(node, hidden, Group::Navigator);
    let own = !out.is_empty();
    for child in &node.children {
        if let Some(body) = node_body(child, hidden, false)? {
            if !own {
                return Err(node.path.clone());
            }
            let shown = esc(&child.shown);
            out.push_str(&format!(
                "<cmi:section id=\"{}\" name=\"{}\" include=\"true\"><cmi:text>{shown}</cmi:text>\
<cmi:tooltip>{shown}</cmi:tooltip>{body}</cmi:section>",
                child.id,
                esc(&child.path)
            ));
        }
    }
    if top {
        out.push_str(&group_xml(node, hidden, Group::Tools));
    }
    Ok((!out.is_empty()).then_some(out))
}

fn list_words(kind: MdKind) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        MdKind::Catalog => ("Catalog", "Справочник"),
        MdKind::Document => ("Document", "Документ"),
        MdKind::ExchangePlan => ("ExchangePlan", "ПланОбмена"),
        MdKind::ChartOfCharacteristicTypes => {
            ("ChartOfCharacteristicTypes", "ПланВидовХарактеристик")
        }
        MdKind::ChartOfAccounts => ("ChartOfAccounts", "ПланСчетов"),
        MdKind::BusinessProcess => ("BusinessProcess", "БизнесПроцесс"),
        MdKind::Task => ("Task", "Задача"),
        MdKind::InformationRegister => ("InformationRegister", "РегистрСведений"),
        MdKind::DocumentJournal => ("DocumentJournal", "ЖурналДокументов"),
        _ => return None,
    })
}

fn presentation_of_its_own(o: &MdObject, lang: &str) -> Option<&'static str> {
    [
        "ListPresentation",
        "ExtendedListPresentation",
        "ExtendedPresentation",
        "Explanation",
    ]
    .into_iter()
    .find(|p| matches!(o.prop(p), Some(Value::LStr(t)) if local(t, lang).is_some()))
}

fn command_xml(
    id: &str,
    name_int: &str,
    name_rus: &str,
    md: &str,
    text: &str,
    tooltip: Option<&str>,
) -> String {
    let tooltip = tooltip
        .map(|t| format!("<cmi:tooltip>{}</cmi:tooltip>", esc(t)))
        .unwrap_or_default();
    format!(
        "<cmi:command id=\"{id}\" nameInt=\"{}\" nameRus=\"{}\" md=\"{}\" url=\"e1cib/command/{}\" include=\"true\">\
<cmi:text>{}</cmi:text>{tooltip}</cmi:command>",
        esc(name_int),
        esc(name_rus),
        esc(md),
        esc(name_rus),
        esc(text)
    )
}

fn command(o: &MdObject, lang: &str, subsystem: &str) -> Result<Option<Command>, Refusal> {
    let shown = local(&o.synonym, lang).unwrap_or_else(|| o.name.clone());
    let full = format!("{}.{}", o.kind.as_str(), o.name);
    if let Some(p) = presentation_of_its_own(o, lang) {
        return Err(Refusal(format!("{p} of {full}")));
    }
    let standard = o.prop("UseStandardCommands");
    match o.kind {
        MdKind::Enum => {
            if matches!(standard, Some(Value::Bool(true))) {
                return Err(Refusal(format!("{full} with its standard commands")));
            }
            return Ok(None);
        }
        MdKind::AccumulationRegister => return Ok(None),
        _ => {}
    }
    if matches!(standard, Some(Value::Bool(false))) {
        return Err(Refusal(format!("{full} without its standard commands")));
    }
    let key = (fold(&shown), shown.clone(), o.id.to_string());
    if let Some((en, ru)) = list_words(o.kind) {
        let xml = command_xml(
            &format!("0:{}", o.id),
            &format!("{en}.{}.OpenList", o.name),
            &format!("{ru}.{}.ОткрытьСписок", o.name),
            &o.name,
            &shown,
            Some(&shown),
        );
        return Ok(Some(Command {
            group: Group::Navigator,
            key,
            object: o.id.to_string(),
            object_name: full.clone(),
            xml,
        }));
    }
    match o.kind {
        MdKind::Constant => Ok(Some(Command {
            group: Group::Tools,
            key,
            object: o.id.to_string(),
            object_name: full.clone(),
            xml: command_xml(
                &format!("100:{}", o.id),
                &format!("Constant.{}.Open", o.name),
                &format!("Константа.{}.Открыть", o.name),
                &o.name,
                &shown,
                Some(&shown),
            ),
        })),
        MdKind::CommonCommand => {
            let group = match text(o.prop("Group")) {
                Some("NavigationPanelOrdinary") => Group::Navigator,
                Some("ActionsPanelTools") => Group::Tools,
                other => {
                    return Err(Refusal(format!(
                        "the group {} of {full}",
                        other.unwrap_or("(none)")
                    )));
                }
            };
            for p in ["ToolTip", "Picture", "CommandParameterType"] {
                let set = match o.prop(p) {
                    None => false,
                    Some(Value::LStr(t)) => local(t, lang).is_some(),
                    Some(Value::Text(t)) => !t.trim().is_empty(),
                    Some(Value::Xml(x)) => {
                        !x.children.is_empty()
                            || x.text.as_deref().is_some_and(|t| !t.trim().is_empty())
                    }
                    Some(Value::Type(t)) => !t.types.is_empty(),
                    Some(Value::Ref(r)) => !r.name.is_empty(),
                    Some(_) => true,
                };
                if set {
                    return Err(Refusal(format!("{p} of {full}")));
                }
            }
            Ok(Some(Command {
                group,
                key,
                object: o.id.to_string(),
                object_name: full.clone(),
                xml: command_xml(
                    &format!("0:{}", o.id),
                    &format!("CommonCommand.{}", o.name),
                    &format!("ОбщаяКоманда.{}", o.name),
                    &o.name,
                    &shown,
                    None,
                ),
            }))
        }
        _ => Err(Refusal(format!(
            "{full} in the content of the subsystem {subsystem}"
        ))),
    }
}

struct Index<'c> {
    by_id: HashMap<String, &'c MdObject>,
    by_name: HashMap<String, &'c MdObject>,
}

impl<'c> Index<'c> {
    fn new(c: &'c Configuration) -> Index<'c> {
        let mut by_id = HashMap::new();
        let mut by_name = HashMap::new();
        for o in &c.objects {
            by_id.insert(o.id.to_string(), o);
            by_name.insert(format!("{}.{}", o.kind.as_str(), o.name), o);
        }
        Index { by_id, by_name }
    }
}

fn content<'c>(ix: &Index<'c>, s: &MdObject) -> Result<Vec<&'c MdObject>, Refusal> {
    let refs = match s.prop("Content") {
        Some(Value::RefList(refs)) => refs.as_slice(),
        None => &[],
        Some(_) => {
            return Err(Refusal(format!(
                "the content of the subsystem {} in another form",
                s.name
            )));
        }
    };
    refs.iter()
        .map(|r| {
            r.id.and_then(|id| ix.by_id.get(&id.to_string()))
                .or_else(|| ix.by_name.get(&r.name))
                .copied()
                .ok_or_else(|| {
                    Refusal(format!(
                        "the content {} of the subsystem {}",
                        r.name, s.name
                    ))
                })
        })
        .collect()
}

pub(crate) fn picture(s: &MdObject) -> Result<Option<String>, Refusal> {
    let Some(Value::Xml(x)) = s.prop("Picture") else {
        return Ok(None);
    };
    if x.children.is_empty() && x.text.as_deref().is_none_or(|t| t.trim().is_empty()) {
        return Ok(None);
    }
    let mut name = None;
    for child in &x.children {
        let tag = child.name.rsplit(':').next().unwrap_or_default();
        let value = child.text.as_deref().unwrap_or_default().trim();
        match tag {
            "Ref" => name = value.strip_prefix("CommonPicture.").map(str::to_owned),
            "LoadTransparent" if value == "false" => {}
            _ => {
                return Err(Refusal(format!(
                    "the picture of the subsystem {} ({tag})",
                    s.name
                )));
            }
        }
    }
    name.map(Some).ok_or_else(|| {
        Refusal(format!(
            "the picture of the subsystem {} (not a common picture)",
            s.name
        ))
    })
}

fn by_name(a: &MdObject, b: &MdObject) -> std::cmp::Ordering {
    (fold(&a.name), &a.name).cmp(&(fold(&b.name), &b.name))
}

fn node(
    ix: &Index<'_>,
    s: &MdObject,
    path: &str,
    lang: &str,
    top: Option<&HashSet<String>>,
) -> Result<Node, Refusal> {
    let nested = top.is_some();
    if flag(s, "UseOneCommand") {
        return Err(Refusal(format!(
            "UseOneCommand of the subsystem {}",
            s.name
        )));
    }
    if matches!(s.prop("Explanation"), Some(Value::LStr(t)) if local(t, lang).is_some()) {
        return Err(Refusal(format!("Explanation of the subsystem {}", s.name)));
    }
    if nested {
        if !flag(s, "IncludeInCommandInterface") {
            return Err(Refusal(format!(
                "the nested subsystem {path} out of the command interface"
            )));
        }
        if picture(s)?.is_some() {
            return Err(Refusal(format!(
                "the picture of the nested subsystem {path}"
            )));
        }
    }
    let objects = content(ix, s)?;
    let mut commands = Vec::new();
    for o in &objects {
        let Some(command) = command(o, lang, &s.name)? else {
            continue;
        };
        if let Some(top) = top
            && command.group == Group::Tools
        {
            if !top.contains(&command.object) {
                return Err(Refusal(format!(
                    "the command of the panel {} of the nested subsystem {path}",
                    command.object_name
                )));
            }
            continue;
        }
        commands.push(command);
    }
    commands.sort_by(|a, b| a.key.cmp(&b.key));
    let own: HashSet<String> = objects.iter().map(|o| o.id.to_string()).collect();
    let mut children = Vec::new();
    let mut nested_ones: Vec<&MdObject> = s.subsystems.iter().collect();
    nested_ones.sort_by(|a, b| by_name(a, b));
    for child in nested_ones {
        let child_path = format!("{path}.Подсистема.{}", child.name);
        children.push(node(
            ix,
            child,
            &child_path,
            lang,
            Some(top.unwrap_or(&own)),
        )?);
    }
    if !commands.iter().any(|c| c.group == Group::Navigator) && !children.is_empty() {
        return Err(Refusal(format!(
            "the subsystem {path} without commands of its own above its nested subsystems"
        )));
    }
    if s.parts
        .command_interface
        .as_ref()
        .is_some_and(|ci| !empty_interface(ci))
    {
        return Err(Refusal(format!(
            "the command interface of the subsystem {path} (Ext/CommandInterface.xml)"
        )));
    }
    Ok(Node {
        id: s.id.to_string(),
        path: path.to_owned(),
        shown: local(&s.synonym, lang).unwrap_or_else(|| s.name.clone()),
        commands,
        children,
    })
}

pub(crate) fn sections(c: &Configuration, lang: &str) -> Result<Vec<Section>, Refusal> {
    let mut out = Vec::new();
    let mut top: Vec<&MdObject> = c
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Subsystem && flag(o, "IncludeInCommandInterface"))
        .collect();
    top.sort_by(|a, b| by_name(a, b));
    let ix = Index::new(c);
    for s in top {
        let root = node(&ix, s, &format!("Подсистема.{}", s.name), lang, None)?;
        out.push(Section {
            id: s.id.to_string(),
            name: s.name.clone(),
            shown: root.shown.clone(),
            picture: picture(s)?,
            root,
        });
    }
    Ok(out)
}

pub(crate) fn hiding_options(c: &Configuration) -> Result<Vec<(String, Vec<String>)>, Refusal> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for option in c.of_kind(MdKind::FunctionalOption) {
        let names: Vec<&str> = match option.prop("Content") {
            Some(Value::RefList(r)) => r.iter().map(|x| x.name.as_str()).collect(),
            None => Vec::new(),
            Some(_) => {
                return Err(Refusal(format!(
                    "the content of the functional option {} in another form",
                    option.name
                )));
            }
        };
        let mut objects = Vec::new();
        for name in names {
            let mut parts = name.split('.');
            let (Some(kind), Some(object), None) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let found = MdKind::from_name(kind)
                .and_then(|k| c.objects.iter().find(|o| o.kind == k && o.name == object))
                .ok_or_else(|| {
                    Refusal(format!(
                        "the content {name} of the functional option {}",
                        option.name
                    ))
                })?;
            let id = found.id.to_string();
            if out.iter().any(|(_, o)| o.contains(&id)) {
                return Err(Refusal(format!(
                    "{name} in the content of two functional options"
                )));
            }
            objects.push(id);
        }
        if objects.is_empty() {
            continue;
        }
        let kept = match option.prop("Location") {
            Some(Value::Ref(r)) => r.name.strip_prefix("Constant.").and_then(|n| {
                c.objects
                    .iter()
                    .find(|o| o.kind == MdKind::Constant && o.name == n)
            }),
            _ => None,
        };
        let boolean = kept.is_some_and(|k| {
            matches!(k.prop("Type"), Some(Value::Type(t))
                if t.types.len() == 1 && t.types.iter().all(|x| x.name.is_qname("xs:boolean")))
        });
        if !boolean {
            return Err(Refusal(format!(
                "the functional option {} of objects not kept in a Boolean constant",
                option.name
            )));
        }
        out.push((option.name.clone(), objects));
    }
    Ok(out)
}

pub(crate) fn empty_interface(ci: &md_model::parts::CommandInterface) -> bool {
    let Some(items) = ci.source.as_list() else {
        return false;
    };
    if items.first().and_then(|n| n.text()) != Some("7") {
        return false;
    }
    let mut i = 1usize;
    for _ in 0..6 {
        let Some(flag) = items.get(i) else {
            break;
        };
        i += 1;
        match flag.text() {
            Some("0") => {}
            Some("1") => {
                if items.get(i).and_then(|n| n.text()) != Some("0") {
                    return false;
                }
                i += 1;
            }
            _ => return false,
        }
    }
    i == items.len()
}
