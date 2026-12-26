use super::model::{Refusal, flag, fold, local, text};
use super::texts;
use super::wire::esc;
use md_model::{Configuration, MdKind, MdObject, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Important,
    Navigator,
    SeeAlso,
    Create,
    Reports,
    Tools,
    Config(u16, bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CfgGroup {
    id: String,
    text: String,
    tooltip: Option<String>,
    unseen: Option<String>,
}

fn cfg_groups(ix: &Index<'_>, lang: &str) -> std::sync::Arc<Vec<CfgGroup>> {
    std::sync::Arc::new(
        ix.cfg_groups
            .iter()
            .map(|g| {
                let full = format!("CommandGroup.{}", g.name);
                let unseen = if is_set(g.prop("Picture"), lang) {
                    Some(format!("the picture of {full}"))
                } else {
                    text(g.prop("Representation"))
                        .filter(|r| *r != "Auto")
                        .map(|r| format!("the representation {r} of {full}"))
                };
                CfgGroup {
                    id: g.id.to_string(),
                    text: local(&g.synonym, lang).unwrap_or_else(|| g.name.clone()),
                    tooltip: local_prop(g, "ToolTip", lang),
                    unseen,
                }
            })
            .collect(),
    )
}

const IMPORTANT_GROUP: &str = "1af6d528-0b86-4fba-ab95-bd7475db03ba";
const NAVIGATOR_GROUP: &str = "77ea1b8f-dd79-4717-9dba-5628e7f348cf";
const SEE_ALSO_GROUP: &str = "bc80566a-86a5-4e87-acd4-872239385a2e";
const NAVIGATOR_GROUP_PICTURE: &str = "v8res://mngcore/GroupLists.zip";

fn is_v85(c: &Configuration) -> bool {
    c.props
        .iter()
        .find(|p| p.name == "InterfaceCompatibilityMode")
        .and_then(|p| text(Some(&p.value)))
        .is_some_and(|m| matches!(m, "Version8_5" | "Version8_5EnableTaxi"))
}

fn is_en(lang: &str) -> bool {
    lang.eq_ignore_ascii_case("en")
        || lang
            .get(..3)
            .is_some_and(|p| p.eq_ignore_ascii_case("en_") || p.eq_ignore_ascii_case("en-"))
}

fn see_also_v85_text(lang: &str) -> &'static str {
    if is_en(lang) { "Other" } else { "Прочее" }
}

fn root_section_text(lang: &str) -> &'static str {
    if is_en(lang) {
        "Quick menu"
    } else {
        texts::text(texts::ROOT_SECTION)
    }
}

fn strip_action_suffix<'a>(text: &'a str, group_title: &str) -> &'a str {
    if group_title.is_empty() {
        return text;
    }
    let suffix = format!(": {group_title}");
    let suffix_lower: Vec<char> = suffix.chars().flat_map(char::to_lowercase).collect();
    let indices: Vec<(usize, char)> = text.char_indices().collect();
    if indices.len() <= suffix_lower.len() {
        return text;
    }
    let Some(&(cut, _)) = indices.get(indices.len() - suffix_lower.len()) else {
        return text;
    };
    let Some(tail) = text.get(cut..) else {
        return text;
    };
    let tail_lower: Vec<char> = tail.chars().flat_map(char::to_lowercase).collect();
    if tail_lower == suffix_lower {
        text.get(..cut).unwrap_or(text)
    } else {
        text
    }
}

fn strip_menu_text(menu: &str, raw_text: &str, group_title: &str) -> String {
    let stripped = strip_action_suffix(raw_text, group_title);
    if stripped.len() == raw_text.len() {
        return menu.to_owned();
    }
    let from = format!("<text>{}</text>", super::wire::esc_text(raw_text));
    let to = format!("<text>{}</text>", super::wire::esc_text(stripped));
    menu.replacen(&from, &to, 1)
}

const GROUPS: [(Group, &str, &str, texts::Text, &str, &str, u32); 6] = [
    (
        Group::Important,
        IMPORTANT_GROUP,
        "NavigationPanelImportant",
        texts::IMPORTANT_GROUP,
        "v8res://mngcore/GroupImpNav.zip",
        "navigator",
        0,
    ),
    (
        Group::Navigator,
        NAVIGATOR_GROUP,
        "NavigationPanelOrdinary",
        texts::NAVIGATOR_GROUP,
        NAVIGATOR_GROUP_PICTURE,
        "navigator",
        1,
    ),
    (
        Group::SeeAlso,
        SEE_ALSO_GROUP,
        "NavigationPanelSeeAlso",
        texts::SEE_ALSO_GROUP,
        "v8res://mngcore/GroupSeeAlsoNav.zip",
        "navigator",
        2000,
    ),
    (
        Group::Create,
        "4f499c31-050b-47c5-aa84-d0366c0a0da8",
        "ActionsPanelCreate",
        texts::CREATE_GROUP,
        "v8res://mngcore/GroupAdd.zip",
        "panel",
        0,
    ),
    (
        Group::Reports,
        "5b360bff-01a1-49b6-93d2-26e7e8e3a038",
        "ActionsPanelReports",
        texts::REPORTS_GROUP,
        "v8res://mngcore/GroupReports.zip",
        "panel",
        1,
    ),
    (
        Group::Tools,
        "aabb34e1-98c1-4bd0-bf7f-243f95437b44",
        "ActionsPanelTools",
        texts::TOOLS_GROUP,
        "v8res://mngcore/GroupService.zip",
        "panel",
        2,
    ),
];

impl Group {
    fn spec(self) -> (&'static str, texts::Text, &'static str, &'static str, u32) {
        GROUPS
            .iter()
            .find(|g| g.0 == self)
            .map(|g| (g.1, g.3, g.4, g.5, g.6))
            .unwrap_or((
                NAVIGATOR_GROUP,
                texts::NAVIGATOR_GROUP,
                NAVIGATOR_GROUP_PICTURE,
                "navigator",
                1,
            ))
    }

    fn of(id_or_name: &str) -> Option<Group> {
        GROUPS
            .iter()
            .find(|g| g.1.eq_ignore_ascii_case(id_or_name) || g.2 == id_or_name)
            .map(|g| g.0)
    }

    fn is_panel(self) -> bool {
        matches!(
            self,
            Group::Create | Group::Reports | Group::Tools | Group::Config(_, true)
        )
    }

    fn of_cfg(ix: &Index<'_>, name_or_id: &str) -> Option<Group> {
        let at = ix.cfg_groups.iter().position(|g| {
            g.id.to_string().eq_ignore_ascii_case(name_or_id)
                || format!("CommandGroup.{}", g.name) == name_or_id
        })?;
        let panel = match text(ix.cfg_groups.get(at)?.prop("Category"))? {
            "NavigationPanel" => false,
            "ActionsPanel" => true,
            _ => return None,
        };
        Some(Group::Config(u16::try_from(at).ok()?, panel))
    }
}

#[derive(Clone, Debug)]
struct Command {
    group: Group,
    visible: bool,
    reference: (String, String),
    key: (String, String, String),
    object: String,
    kind: MdKind,
    unseen: Option<String>,
    xml: String,
    menu: String,
    text: String,
    url: String,
    searched: Result<bool, String>,
    url_answer: Option<String>,
}

impl Command {
    fn hidden_by(&self, hidden: &HashSet<String>) -> bool {
        hidden.contains(&self.object) || hidden.contains(&self.reference.1)
    }
}

#[derive(Clone, Debug)]
struct Node {
    id: String,
    path: String,
    shown: String,
    tooltip: String,
    picture: Option<PictureRef>,
    commands: Vec<Command>,
    search: Vec<Command>,
    children: Vec<Node>,
    by_roles: bool,
    one_command: bool,
    cfg_groups: std::sync::Arc<Vec<CfgGroup>>,
}

impl Node {
    fn hidden_by(&self, hidden: &HashSet<String>) -> bool {
        hidden.contains(&self.id.to_ascii_lowercase())
    }

    fn no_nested_pictures(&self, hidden: &HashSet<String>) -> Result<(), String> {
        for child in self.children.iter().filter(|n| !n.hidden_by(hidden)) {
            if child.picture.is_some() {
                return Err(format!(
                    "the picture of the nested subsystem {}",
                    child.path
                ));
            }
            child.no_nested_pictures(hidden)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Section {
    pub id: String,
    pub name: String,
    pub shown: String,
    pub explanation: Option<String>,
    pub picture: Option<String>,
    pub picture_transparent: bool,
    picture_tx: Option<i32>,
    picture_ty: Option<i32>,
    pub picture_std: bool,
    is_v85: bool,
    lang: String,
    root: Result<Node, Refusal>,
    pub one_command: bool,
}

pub(crate) fn one_command_attr(on: bool) -> &'static str {
    if on {
        " oneCommandSubsystem=\"true\""
    } else {
        ""
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PictureRef {
    name: String,
    transparent: bool,
    std: bool,
    tx: Option<i32>,
    ty: Option<i32>,
}

const MENU_PREFIX: &str = "d@p1";

fn func_menu_picture(command: &str, depth: usize, taxi: bool) -> String {
    let prefix = format!("d{depth}p1");
    let out = command.replace(MENU_PREFIX, &prefix);
    if taxi {
        out.replace(
            &format!("<pic xmlns:{prefix}="),
            &format!("<picture xmlns:{prefix}="),
        )
    } else {
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PicContext {
    CommandAnswer,
    Commands,
    FuncMenuCommand,
}

impl PictureRef {
    fn xml(&self, ctx: PicContext) -> String {
        let mut attrs = String::new();
        if !self.transparent {
            attrs.push_str(" t=\"false\"");
        } else {
            if let Some(x) = self.tx.filter(|&v| v != -1) {
                attrs.push_str(&format!(" tx=\"{x}\""));
            }
            if let Some(y) = self.ty.filter(|&v| v != -1) {
                attrs.push_str(&format!(" ty=\"{y}\""));
            }
        }
        let name = esc(&self.name);
        match ctx {
            PicContext::CommandAnswer => format!(
                "<pic xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\" \
xmlns:d2p1=\"http://v8.1c.ru/8.1/data/ui\"{attrs} ref=\"d2p1:{name}\"/>"
            ),
            PicContext::Commands => format!("<cmi:pic{attrs} ref=\"v8ui:{name}\"/>"),
            PicContext::FuncMenuCommand => format!(
                "<pic xmlns:{MENU_PREFIX}=\"http://v8.1c.ru/8.1/data/ui\"{attrs} ref=\"{MENU_PREFIX}:{name}\"/>"
            ),
        }
    }
}

impl Section {
    pub fn command_xml(&self) -> String {
        let pic = self
            .picture
            .as_ref()
            .map(|p| {
                PictureRef {
                    name: p.clone(),
                    transparent: self.picture_transparent,
                    std: self.picture_std,
                    tx: self.picture_tx,
                    ty: self.picture_ty,
                }
                .xml(PicContext::CommandAnswer)
            })
            .unwrap_or_default();
        command_answer(
            &format!("0:{}", self.id),
            &format!("Subsystem.{}", self.name),
            &format!("Подсистема.{}", self.name),
            &self.name,
            &format!("e1cib/command/Подсистема.{}", self.name),
            (&self.shown, self.tooltip()),
            &pic,
        )
    }

    pub fn by_roles(&self) -> bool {
        self.root.as_ref().is_ok_and(|r| r.by_roles)
    }

    pub fn refusal(&self) -> Option<&Refusal> {
        self.root.as_ref().err()
    }

    pub fn tooltip(&self) -> &str {
        self.explanation.as_deref().unwrap_or(&self.shown)
    }

    pub fn commands_xml(
        &self,
        hidden: &HashSet<String>,
        cats: u8,
    ) -> Result<Option<String>, String> {
        let root = self.root.as_ref().map_err(|r| r.0.clone())?;
        if self.is_v85 && has_cfg_groups(root) {
            return Err("команды групп конфигурации в интерфейсе 8.5 (не наблюдалось)".into());
        }
        let body = if self.is_v85 {
            node_body_cats_v85(root, hidden, cats)?
        } else {
            node_body_cats(root, hidden, true, cats)?
        };
        let Some(body) = body else {
            return Ok(None);
        };
        Ok(Some(format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:cmi=\"http://v8.1c.ru/8.2/managed-application/cmi\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{body}</response>"
        )))
    }

    pub fn navigator_xml(&self, hidden: &HashSet<String>) -> Result<Option<String>, String> {
        self.commands_xml(hidden, 5)
    }

    pub fn func_menu_xml(&self, hidden: &HashSet<String>) -> Result<Option<String>, String> {
        if self.is_v85 {
            if self.root.as_ref().is_ok_and(has_cfg_groups) {
                return Err("команды групп конфигурации в меню функций (не наблюдалось)".into());
            }
            if self.navigator_xml(hidden)?.is_none() {
                return Ok(Some(empty_func_menu()));
            }
            let root = self.root.as_ref().map_err(|r| r.0.clone())?;
            root.no_nested_pictures(hidden)?;
            let shown = |c: &&Command, g: Group| c.group == g && c.visible && !c.hidden_by(hidden);
            let mut nav = Vec::new();
            for group in [Group::Important, Group::Navigator] {
                nav.extend(
                    root.commands
                        .iter()
                        .filter(|c| shown(c, group))
                        .map(|c| menu_item(&c.menu, false)),
                );
            }
            let see_also: Vec<String> = root
                .commands
                .iter()
                .filter(|c| shown(c, Group::SeeAlso))
                .map(|c| menu_item(&c.menu, false))
                .collect();
            let mut sections = Vec::new();
            collect_flat_menu_sections(&root.children, hidden, &mut sections);
            let mut actions = Vec::new();
            for group in [Group::Create, Group::Reports, Group::Tools] {
                let (_, text, picture, _, _) = group.spec();
                let title = texts::line(text, 0);
                let cmds: Vec<String> = root
                    .commands
                    .iter()
                    .filter(|c| shown(c, group))
                    .map(|c| menu_item(&strip_menu_text(&c.menu, &c.text, title), false))
                    .collect();
                if cmds.is_empty() {
                    continue;
                }
                actions.push(V85MenuGroup {
                    text: title.to_owned(),
                    picture: Some(picture),
                    commands: cmds,
                });
            }
            return Ok(Some(func_menu_v85(
                nav, see_also, sections, actions, &self.lang,
            )));
        }
        if self.navigator_xml(hidden)?.is_none() {
            return Ok(None);
        }
        let root = self.root.as_ref().map_err(|r| r.0.clone())?;
        let commands = |node: &Node, group: Group, important: bool, title: &str| -> Vec<MenuItem> {
            node.commands
                .iter()
                .filter(|c| c.group == group && c.visible && !c.hidden_by(hidden))
                .map(|c| MenuItem::Command {
                    xml: strip_menu_text(&c.menu, &c.text, title),
                    important,
                })
                .collect()
        };
        let group = |id: &str,
                     kind: &'static str,
                     text: &str,
                     picture: Option<&'static str>,
                     items: Vec<MenuItem>| {
            (!items.is_empty()).then(|| MenuItem::Group {
                id: id.to_owned(),
                kind,
                text: text.to_owned(),
                picture: picture.map(|u| format!("<picture tx=\"0\" ty=\"0\" url=\"{u}\"/>")),
                items,
            })
        };
        let cfg = |node: &Node, g: Group| -> Result<Option<(String, String)>, String> {
            let Group::Config(at, _) = g else {
                return Ok(None);
            };
            let c = node
                .cfg_groups
                .get(usize::from(at))
                .ok_or_else(|| format!("the command group {at} of the configuration"))?;
            if let Some(u) = &c.unseen {
                return Err(u.clone());
            }
            Ok(Some((c.id.clone(), c.text.clone())))
        };
        fn nested(
            node: &Node,
            hidden: &HashSet<String>,
            commands: &dyn Fn(&Node, Group, bool, &str) -> Vec<MenuItem>,
        ) -> Option<MenuItem> {
            let mut items = commands(node, Group::Important, true, "");
            items.extend(commands(node, Group::Navigator, false, ""));
            for g in cfg_groups_of(node, false) {
                items.extend(commands(node, g, false, ""));
            }
            for child in node.children.iter().filter(|n| !n.hidden_by(hidden)) {
                items.extend(nested(child, hidden, commands));
            }
            (!items.is_empty()).then(|| MenuItem::Group {
                id: node.id.clone(),
                kind: "Section",
                text: node.shown.clone(),
                picture: node
                    .picture
                    .as_ref()
                    .map(|p| p.xml(PicContext::FuncMenuCommand)),
                items,
            })
        }
        let mut nav = commands(root, Group::Important, true, "");
        nav.extend(commands(root, Group::Navigator, false, ""));
        for g in cfg_groups_of(root, false) {
            if let Some((id, text)) = cfg(root, g)? {
                if text.is_empty() {
                    nav.extend(commands(root, g, false, ""));
                } else {
                    nav.extend(group(
                        &id,
                        "Group",
                        &text,
                        None,
                        commands(root, g, false, ""),
                    ));
                }
            }
        }
        for child in root.children.iter().filter(|n| !n.hidden_by(hidden)) {
            nav.extend(nested(child, hidden, &commands));
        }
        {
            let (id, text, picture, _, _) = Group::SeeAlso.spec();
            let text = texts::line(text, 0);
            nav.extend(group(
                id,
                "SeeAlso",
                text,
                Some(picture),
                commands(root, Group::SeeAlso, false, ""),
            ));
        }
        let mut actions = Vec::new();
        for g in [Group::Create, Group::Reports, Group::Tools] {
            let (id, text, picture, _, _) = g.spec();
            let text = texts::line(text, 0);
            actions.extend(group(
                id,
                "Group",
                text,
                Some(picture),
                commands(root, g, false, text),
            ));
        }
        for g in cfg_groups_of(root, true) {
            if let Some((id, text)) = cfg(root, g)? {
                actions.extend(group(
                    &id,
                    "Group",
                    &text,
                    None,
                    commands(root, g, false, &text),
                ));
            }
        }
        Ok(Some(func_menu(nav, actions)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchEntry {
    pub text: String,
    pub url: String,
    pub section: String,
    pub group: Option<String>,
}

impl Section {
    pub fn search_entries(&self, hidden: &HashSet<String>) -> Result<Vec<SearchEntry>, String> {
        let root = self.root.as_ref().map_err(|r| r.0.clone())?;
        if has_cfg_groups(root) {
            return Err("команды групп конфигурации в поиске (не наблюдалось)".into());
        }
        let mut out = Vec::new();
        let entry = |c: &Command, section: &str, group: Option<Group>| SearchEntry {
            text: c.text.clone(),
            url: c.url.clone(),
            section: section.to_owned(),
            group: group.map(|g| texts::line(g.spec().1, 0).to_owned()),
        };
        if let Some(e) = root
            .search
            .iter()
            .chain(root.children.iter().flat_map(|n| n.search.iter()))
            .find_map(|c| c.searched.as_ref().err())
        {
            return Err(e.clone());
        }
        let shown = |c: &&Command| !c.hidden_by(hidden) && c.searched == Ok(true);
        let navigation = |n: &Node, out: &mut Vec<SearchEntry>| {
            for g in [Group::Important, Group::Navigator] {
                out.extend(
                    n.search
                        .iter()
                        .filter(shown)
                        .filter(|c| c.group == g)
                        .map(|c| entry(c, &n.shown, None)),
                );
            }
        };
        let actions = |n: &Node, out: &mut Vec<SearchEntry>| {
            for g in [Group::Create, Group::Reports, Group::Tools] {
                out.extend(
                    n.search
                        .iter()
                        .filter(shown)
                        .filter(|c| c.group == g)
                        .map(|c| entry(c, &n.shown, Some(g))),
                );
            }
        };
        navigation(root, &mut out);
        fn walk_children(
            children: &[Node],
            hidden: &HashSet<String>,
            is_v85: bool,
            navigation: &impl Fn(&Node, &mut Vec<SearchEntry>),
            actions: &impl Fn(&Node, &mut Vec<SearchEntry>),
            out: &mut Vec<SearchEntry>,
        ) -> Result<(), String> {
            for child in children.iter().filter(|n| !n.hidden_by(hidden)) {
                if !is_v85 && !child.children.is_empty() {
                    return Err(format!(
                        "{} with nested sections in the global search",
                        child.path
                    ));
                }
                navigation(child, out);
                actions(child, out);
                if is_v85 {
                    walk_children(&child.children, hidden, true, navigation, actions, out)?;
                }
            }
            Ok(())
        }
        walk_children(
            &root.children,
            hidden,
            self.is_v85,
            &navigation,
            &actions,
            &mut out,
        )?;
        out.extend(
            root.search
                .iter()
                .filter(shown)
                .filter(|c| c.group == Group::SeeAlso)
                .map(|c| entry(c, &root.shown, None)),
        );
        actions(root, &mut out);
        Ok(out)
    }
}

impl Section {
    pub fn url_answer(&self, url: &str) -> Option<Result<String, String>> {
        let root = self.root.as_ref().ok()?;
        let c = root
            .search
            .iter()
            .chain(root.children.iter().flat_map(|n| n.search.iter()))
            .find(|c| c.url == url)?;
        Some(match (&c.unseen, &c.url_answer) {
            (None, Some(a)) => Ok(a.clone()),
            (Some(u), _) => Err(u.clone()),
            (None, None) => Err(format!("the command {url} of an index other than 0")),
        })
    }

    pub fn nav_command_name(
        &self,
        kind: u32,
        uuid: &str,
        hidden: &HashSet<String>,
        use_fo: bool,
    ) -> Option<String> {
        let root = self.root.as_ref().ok()?;
        let kind_s = kind.to_string();
        fn walk<'a>(node: &'a Node, kind_s: &str, uuid: &str) -> Option<&'a Command> {
            if let Some(c) = node
                .commands
                .iter()
                .chain(&node.search)
                .find(|c| c.reference.0 == kind_s && c.reference.1.eq_ignore_ascii_case(uuid))
            {
                return Some(c);
            }
            for child in &node.children {
                if let Some(c) = walk(child, kind_s, uuid) {
                    return Some(c);
                }
            }
            None
        }
        let c = walk(root, &kind_s, uuid)?;
        if use_fo && c.hidden_by(hidden) {
            return None;
        }
        c.url.strip_prefix("e1cib/command/").map(str::to_owned)
    }

    pub fn find_command_by_name(
        &self,
        name: &str,
        hidden: &HashSet<String>,
        use_fo: bool,
    ) -> Option<String> {
        let root = self.root.as_ref().ok()?;
        let wanted = super::model::fold(name);
        fn walk<'a>(node: &'a Node, wanted: &str) -> Option<&'a Command> {
            if let Some(c) = node.search.iter().chain(&node.commands).find(|c| {
                c.url
                    .strip_prefix("e1cib/command/")
                    .is_some_and(|u| super::model::fold(u) == wanted)
            }) {
                return Some(c);
            }
            for child in &node.children {
                if let Some(c) = walk(child, wanted) {
                    return Some(c);
                }
            }
            None
        }
        let c = walk(root, &wanted)?;
        if use_fo && c.hidden_by(hidden) {
            return None;
        }
        Some(format!("{}:{}", c.reference.0, c.reference.1))
    }
}

pub fn search_presentation(e: &SearchEntry, words: &[String]) -> Option<String> {
    let (text, all) = mark(&e.text, words);
    if !all {
        return None;
    }
    let place = match &e.group {
        Some(g) => format!("{} - {}", e.section, mark(g, words).0),
        None => e.section.clone(),
    };
    Some(format!("{text}\n<fontsize 9><color #999999>{place}</></>"))
}

fn mark(text: &str, words: &[String]) -> (String, bool) {
    let mut found = vec![false; words.len()];
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let start = rest.find(char::is_alphanumeric).unwrap_or(rest.len());
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest
            .find(|c: char| !c.is_alphanumeric())
            .unwrap_or(rest.len());
        let word = &rest[..end];
        let lower = word.to_lowercase();
        let mut best: Option<usize> = None;
        for (w, f) in words.iter().zip(found.iter_mut()) {
            if !w.is_empty() && lower.starts_with(w.as_str()) {
                *f = true;
                let n = w.chars().count();
                if best.is_none_or(|b| b < n) {
                    best = Some(n);
                }
            }
        }
        match best {
            Some(n) => {
                let cut = word.char_indices().nth(n).map_or(word.len(), |(i, _)| i);
                out.push_str("<b><colorstyle -46>");
                out.push_str(&word[..cut]);
                out.push_str("</></>");
                out.push_str(&word[cut..]);
            }
            None => out.push_str(word),
        }
        rest = &rest[end..];
    }
    (out, found.iter().all(|f| *f))
}

enum MenuItem {
    Command {
        xml: String,
        important: bool,
    },
    Group {
        id: String,
        kind: &'static str,
        text: String,
        picture: Option<String>,
        items: Vec<MenuItem>,
    },
}

impl MenuItem {
    fn is_command(&self) -> bool {
        matches!(self, MenuItem::Command { .. })
    }

    fn is_important(&self) -> bool {
        matches!(
            self,
            MenuItem::Command {
                important: true,
                ..
            }
        )
    }

    fn weight(&self) -> i64 {
        match self {
            MenuItem::Command { .. } => 1,
            MenuItem::Group { items, .. } => 2 + items.iter().map(MenuItem::weight).sum::<i64>(),
        }
    }

    fn xml(&self, out: &mut String, depth: usize) {
        match self {
            MenuItem::Command { xml, important } => {
                out.push_str(&func_menu_picture(
                    &menu_item(xml, *important),
                    depth + 1,
                    true,
                ));
            }
            MenuItem::Group {
                id,
                kind,
                text,
                picture,
                items,
            } => {
                let picture = picture
                    .as_ref()
                    .map(|p| func_menu_picture(p, depth + 1, true))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "<group><id xsi:type=\"v8:UUID\">{id}</id><type>{kind}</type><text>{}</text>{picture}",
                    esc(text)
                ));
                for i in items {
                    i.xml(out, depth + 1);
                }
                out.push_str("</group>");
            }
        }
    }
}

fn menu_item(inside: &str, important: bool) -> String {
    let mark = if important {
        "<important>true</important>"
    } else {
        ""
    };
    format!("<command>{inside}{mark}</command>")
}

struct V85MenuGroup {
    text: String,
    picture: Option<&'static str>,
    commands: Vec<String>,
}

fn empty_func_menu() -> String {
    "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"/>"
        .to_owned()
}

fn collect_flat_menu_sections(
    children: &[Node],
    hidden: &HashSet<String>,
    out: &mut Vec<V85MenuGroup>,
) {
    for child in children {
        let mut cmds = Vec::new();
        for group in [Group::Important, Group::Navigator] {
            cmds.extend(
                child
                    .commands
                    .iter()
                    .filter(|c| c.group == group && c.visible && !c.hidden_by(hidden))
                    .map(|c| menu_item(&c.menu, false)),
            );
        }
        if !cmds.is_empty() {
            out.push(V85MenuGroup {
                text: child.shown.clone(),
                picture: None,
                commands: cmds,
            });
        }
        collect_flat_menu_sections(&child.children, hidden, out);
    }
}

fn func_menu_v85(
    nav: Vec<String>,
    see_also: Vec<String>,
    custom_and_sections: Vec<V85MenuGroup>,
    actions: Vec<V85MenuGroup>,
    lang: &str,
) -> String {
    let mut body = String::new();
    if !nav.is_empty() {
        body.push_str(&format!(
            "<group xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{}</group>",
            nav.concat()
        ));
    }
    if !see_also.is_empty() {
        body.push_str(&format!(
            "<group xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\"><type>SeeAlso</type><text>{}</text>{}</group>",
            esc(see_also_v85_text(lang)),
            see_also.concat()
        ));
    }
    for g in custom_and_sections {
        if g.commands.is_empty() {
            continue;
        }
        body.push_str(&format!(
            "<group xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\"><type>Group</type><text>{}</text>{}</group>",
            esc(&g.text),
            g.commands.concat()
        ));
    }
    for g in actions {
        if g.commands.is_empty() {
            continue;
        }
        let pic = g
            .picture
            .map(|u| format!("<picture tx=\"0\" ty=\"0\" url=\"{u}\"/>"))
            .unwrap_or_default();
        body.push_str(&format!(
            "<group xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\"><type>Actions</type><text>{}</text>{pic}{}</group>",
            esc(&g.text),
            g.commands.concat()
        ));
    }
    if body.is_empty() {
        return empty_func_menu();
    }
    let body = func_menu_picture(&body, 4, false);
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{body}</response>"
    )
}

fn menu_break(items: &[MenuItem]) -> (usize, i64, i64) {
    let n = items.len();
    let mut a = Vec::with_capacity(n);
    let mut b = Vec::with_capacity(n);
    for (i, x) in items.iter().enumerate() {
        a.push(x.weight());
        let mut gap = 0;
        if !x.is_command() && i != 0 {
            gap += 1;
        }
        if i > 0 && items.get(i - 1).is_some_and(MenuItem::is_important) && !x.is_important() {
            gap += 1;
        }
        b.push(gap);
    }
    let at = |v: &[i64], i: usize| v.get(i).copied().unwrap_or(0);
    let total: i64 = a.iter().sum::<i64>() + b.iter().sum::<i64>();
    let (mut split, mut left, mut right) = (n, total, 0);
    let mut diff = total.abs();
    while split >= 2 {
        let k = split - 1;
        let left2 = left - at(&a, k) - at(&b, k);
        let right2 = right + at(&a, k) + if split < n { at(&b, split) } else { 0 };
        let diff2 = (left2 - right2).abs();
        let bad = items.get(k).is_some_and(|x| !x.is_command())
            && split < n
            && items.get(split).is_some_and(MenuItem::is_command);
        if !(bad || diff2 <= diff) {
            break;
        }
        (split, left, right, diff) = (k, left2, right2, diff2);
    }
    if left < 2 || right == 1 {
        (split, left) = (n, total);
    }
    (split, left, total)
}

fn func_menu(nav: Vec<MenuItem>, actions: Vec<MenuItem>) -> String {
    let (mut ns, nl, nt) = menu_break(&nav);
    let (mut acts, al, at) = menu_break(&actions);
    let mut body = String::new();
    const NS: &str = "<group xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">";
    const NEW: &str = "<newColumn>true</newColumn>";
    let items = |list: &[MenuItem]| {
        let mut out = String::new();
        for i in list {
            i.xml(&mut out, 3);
        }
        out
    };
    if !nav.is_empty() {
        if (nt - al).abs() < (at - nl).abs() {
            ns = nav.len();
        } else {
            acts = actions.len();
        }
        let (first, second) = nav.split_at(ns);
        body.push_str(&format!("{NS}{}</group>", items(first)));
        if !second.is_empty() {
            body.push_str(&format!("{NS}{NEW}{}</group>", items(second)));
        }
    }
    if !actions.is_empty() {
        let (first, second) = actions.split_at(acts);
        let new = if nav.is_empty() { "" } else { NEW };
        body.push_str(&format!(
            "{NS}<type>Actions</type>{new}{}</group>",
            items(first)
        ));
        if !second.is_empty() {
            body.push_str(&format!(
                "{NS}<type>Actions</type>{NEW}{}</group>",
                items(second)
            ));
        }
    }
    let head = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";
    if body.is_empty() {
        return format!("{head}/>");
    }
    format!("{head}>{body}</response>")
}

const NO_TOOLTIP: &str =
    "<tooltip xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\"></tooltip>";

pub fn command_answer(
    id: &str,
    name_int: &str,
    name_rus: &str,
    md: &str,
    url: &str,
    (shown, tooltip): (&str, &str),
    more: &str,
) -> String {
    let shown = esc(shown);
    let tooltip = esc(tooltip);
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
id=\"{id}\" nameInt=\"{}\" nameRus=\"{}\" md=\"{}\" url=\"{}\"><text xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{shown}</text>\
<tooltip xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{tooltip}</tooltip>{more}</response>",
        esc(name_int),
        esc(name_rus),
        esc(md),
        esc(url)
    )
}

fn group_xml(node: &Node, hidden: &HashSet<String>, group: Group) -> Result<String, String> {
    if let Group::Config(at, panel) = group {
        return cfg_group_xml(node, hidden, at, panel);
    }
    let (id, text, picture, cat, order) = group.spec();
    let mut commands = String::new();
    for c in node
        .commands
        .iter()
        .filter(|c| c.group == group && c.visible && !c.hidden_by(hidden))
    {
        if let Some(u) = &c.unseen {
            return Err(u.clone());
        }
        commands.push_str(&c.xml);
    }
    if commands.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "<cmi:group id=\"{id}\" cat=\"{cat}\" order=\"{order}\"><cmi:text>{}</cmi:text><cmi:tooltip>{}</cmi:tooltip>\
<cmi:pic tx=\"0\" ty=\"0\" url=\"{picture}\"/>{commands}</cmi:group>",
        esc(texts::line(text, 0)),
        esc(texts::line(text, 1))
    ))
}

fn cfg_group_xml(
    node: &Node,
    hidden: &HashSet<String>,
    at: u16,
    panel: bool,
) -> Result<String, String> {
    let group = Group::Config(at, panel);
    let mut commands = String::new();
    for c in node
        .commands
        .iter()
        .filter(|c| c.group == group && c.visible && !c.hidden_by(hidden))
    {
        if let Some(u) = &c.unseen {
            return Err(u.clone());
        }
        commands.push_str(&c.xml);
    }
    if commands.is_empty() {
        return Ok(String::new());
    }
    let g = node
        .cfg_groups
        .get(usize::from(at))
        .ok_or_else(|| format!("the command group {at} of the configuration"))?;
    if let Some(u) = &g.unseen {
        return Err(u.clone());
    }
    let cat = if panel { "panel" } else { "navigator" };
    let tooltip = g
        .tooltip
        .as_ref()
        .map(|t| format!("<cmi:tooltip>{}</cmi:tooltip>", super::wire::esc_text(t)))
        .unwrap_or_default();
    Ok(format!(
        "<cmi:group id=\"{}\" cat=\"{cat}\" order=\"{}\"><cmi:text>{}</cmi:text>{tooltip}{commands}</cmi:group>",
        g.id,
        1000 + u32::from(at),
        super::wire::esc_text(&g.text)
    ))
}

fn cfg_groups_of(node: &Node, panel: bool) -> Vec<Group> {
    let mut out: Vec<Group> = node
        .commands
        .iter()
        .filter(|c| c.visible && matches!(c.group, Group::Config(_, p) if p == panel))
        .map(|c| c.group)
        .collect();
    out.sort();
    out.dedup();
    out
}

fn has_cfg_groups(node: &Node) -> bool {
    node.commands
        .iter()
        .any(|c| c.visible && matches!(c.group, Group::Config(..)))
        || node.children.iter().any(has_cfg_groups)
}

fn merged_ordinary_group_xml(
    node: &Node,
    hidden: &HashSet<String>,
    override_text: Option<&str>,
) -> Result<String, String> {
    let (id, text, picture, cat, order) = Group::Navigator.spec();
    let mut commands = String::new();
    for group in [Group::Important, Group::Navigator] {
        for c in node
            .commands
            .iter()
            .filter(|c| c.group == group && c.visible && !c.hidden_by(hidden))
        {
            if let Some(u) = &c.unseen {
                return Err(u.clone());
            }
            commands.push_str(&c.xml);
        }
    }
    if commands.is_empty() {
        return Ok(String::new());
    }
    let group_text = override_text.unwrap_or_else(|| texts::line(text, 0));
    Ok(format!(
        "<cmi:group id=\"{id}\" cat=\"{cat}\" order=\"{order}\"><cmi:text>{}</cmi:text><cmi:tooltip>{}</cmi:tooltip>\
<cmi:pic tx=\"0\" ty=\"0\" url=\"{picture}\"/>{commands}</cmi:group>",
        esc(group_text),
        esc(texts::line(text, 1))
    ))
}

fn collect_flat_sections_xml(
    children: &[Node],
    hidden: &HashSet<String>,
    out: &mut String,
) -> Result<(), String> {
    for child in children {
        let mut cmds = String::new();
        for group in [Group::Important, Group::Navigator] {
            for c in child
                .commands
                .iter()
                .filter(|c| c.group == group && c.visible && !c.hidden_by(hidden))
            {
                if let Some(u) = &c.unseen {
                    return Err(u.clone());
                }
                cmds.push_str(&c.xml);
            }
        }
        if !cmds.is_empty() {
            let (shown, tooltip) = (esc(&child.shown), super::wire::esc_text(&child.tooltip));
            out.push_str(&format!(
                "<cmi:section id=\"{}\" name=\"{}\" include=\"true\"{}><cmi:text>{shown}</cmi:text>\
<cmi:tooltip>{tooltip}</cmi:tooltip>{cmds}</cmi:section>",
                child.id,
                esc(&child.path),
                one_command_attr(child.one_command)
            ));
        }
        collect_flat_sections_xml(&child.children, hidden, out)?;
    }
    Ok(())
}

fn node_body_nav_v85(
    node: &Node,
    hidden: &HashSet<String>,
    override_text: Option<&str>,
) -> Result<Option<String>, String> {
    let mut out = String::new();
    out.push_str(&merged_ordinary_group_xml(node, hidden, override_text)?);
    for child in &node.children {
        if let Some(body) = node_body_nav_v85(child, hidden, Some(&child.shown))? {
            let (shown, tooltip) = (esc(&child.shown), super::wire::esc_text(&child.tooltip));
            out.push_str(&format!(
                "<cmi:section id=\"{}\" name=\"{}\" include=\"true\"{}><cmi:text>{shown}</cmi:text>\
<cmi:tooltip>{tooltip}</cmi:tooltip>{body}</cmi:section>",
                child.id,
                esc(&child.path),
                one_command_attr(child.one_command)
            ));
        }
    }
    if override_text.is_none() {
        out.push_str(&group_xml(node, hidden, Group::SeeAlso)?);
    }
    Ok((!out.is_empty()).then_some(out))
}

fn node_body_cats_v85(
    node: &Node,
    hidden: &HashSet<String>,
    cats: u8,
) -> Result<Option<String>, String> {
    if cats & 1 != 0 {
        node.no_nested_pictures(hidden)?;
    }
    if cats == 1 {
        return node_body_nav_v85(node, hidden, None);
    }
    let mut out = String::new();
    if cats & 1 != 0 {
        out.push_str(&merged_ordinary_group_xml(node, hidden, None)?);
        collect_flat_sections_xml(&node.children, hidden, &mut out)?;
        out.push_str(&group_xml(node, hidden, Group::SeeAlso)?);
    }
    if cats & 4 != 0 {
        for group in [Group::Create, Group::Reports, Group::Tools] {
            out.push_str(&group_xml(node, hidden, group)?);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

fn node_body_cats(
    node: &Node,
    hidden: &HashSet<String>,
    top: bool,
    cats: u8,
) -> Result<Option<String>, String> {
    let mut out = String::new();
    if cats & 1 != 0 {
        out.push_str(&group_xml(node, hidden, Group::Important)?);
        out.push_str(&group_xml(node, hidden, Group::Navigator)?);
        for g in cfg_groups_of(node, false) {
            out.push_str(&group_xml(node, hidden, g)?);
        }
        for child in &node.children {
            if child.hidden_by(hidden) {
                continue;
            }
            if let Some(body) = node_body_cats(child, hidden, false, 1)? {
                let (shown, tooltip) = (esc(&child.shown), super::wire::esc_text(&child.tooltip));
                let pic = child
                    .picture
                    .as_ref()
                    .map(|p| p.xml(PicContext::Commands))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "<cmi:section id=\"{}\" name=\"{}\" include=\"true\"{}><cmi:text>{shown}</cmi:text>\
<cmi:tooltip>{tooltip}</cmi:tooltip>{pic}{body}</cmi:section>",
                    child.id,
                    esc(&child.path),
                    one_command_attr(child.one_command)
                ));
            }
        }
        if top {
            out.push_str(&group_xml(node, hidden, Group::SeeAlso)?);
        }
    }
    if top && cats & 4 != 0 {
        for group in [Group::Create, Group::Reports, Group::Tools] {
            out.push_str(&group_xml(node, hidden, group)?);
        }
        for g in cfg_groups_of(node, true) {
            out.push_str(&group_xml(node, hidden, g)?);
        }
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
        MdKind::AccountingRegister => ("AccountingRegister", "РегистрБухгалтерии"),
        MdKind::ChartOfCalculationTypes => ("ChartOfCalculationTypes", "ПланВидовРасчета"),
        MdKind::CalculationRegister => ("CalculationRegister", "РегистрРасчета"),
        MdKind::BusinessProcess => ("BusinessProcess", "БизнесПроцесс"),
        MdKind::Task => ("Task", "Задача"),
        MdKind::InformationRegister => ("InformationRegister", "РегистрСведений"),
        MdKind::DocumentJournal => ("DocumentJournal", "ЖурналДокументов"),
        MdKind::AccumulationRegister => ("AccumulationRegister", "РегистрНакопления"),
        _ => return None,
    })
}

fn command_xml_with_pic(
    p: &str,
    id: &str,
    (name_int, name_rus): (&str, &str),
    md: &str,
    text: &str,
    tooltip: Option<&str>,
    picture: Option<&PictureRef>,
) -> String {
    let tooltip = tooltip
        .map(|t| format!("<{p}tooltip>{}</{p}tooltip>", super::wire::esc_text(t)))
        .unwrap_or_default();
    let pic = picture
        .map(|pic| {
            if p == "cmi:" {
                pic.xml(PicContext::Commands)
            } else {
                pic.xml(PicContext::Commands).replace("<cmi:pic", "<pic")
            }
        })
        .unwrap_or_default();
    format!(
        "<{p}command id=\"{id}\" nameInt=\"{}\" nameRus=\"{}\" md=\"{}\" url=\"e1cib/command/{}\" include=\"true\">\
<{p}text>{}</{p}text>{tooltip}{pic}</{p}command>",
        esc(name_int),
        esc(name_rus),
        esc(md),
        esc(name_rus),
        super::wire::esc_text(text)
    )
}

fn command_xml(
    p: &str,
    id: &str,
    name_int: &str,
    name_rus: &str,
    md: &str,
    text: &str,
    tooltip: Option<&str>,
) -> String {
    command_xml_with_pic(p, id, (name_int, name_rus), md, text, tooltip, None)
}

fn menu_command(
    id: &str,
    name_rus: &str,
    text: &str,
    tooltip: Option<&str>,
    picture: Option<&PictureRef>,
) -> String {
    let tooltip = tooltip
        .map(|t| format!("<tooltip>{}</tooltip>", super::wire::esc_text(t)))
        .unwrap_or_default();
    let pic = picture
        .map(|pic| pic.xml(PicContext::FuncMenuCommand))
        .unwrap_or_default();
    format!(
        "<id>{id}</id><url>e1cib/command/{}</url><text>{}</text>{tooltip}{pic}",
        esc(name_rus),
        super::wire::esc_text(text)
    )
}

fn local_prop(o: &MdObject, name: &str, lang: &str) -> Option<String> {
    match o.prop(name) {
        Some(Value::LStr(t)) => local(t, lang),
        _ => None,
    }
}

struct Part<'a> {
    group: Group,
    visible: bool,
    index: &'a str,
    id: String,
    name_int: String,
    name_rus: String,
    md: &'a str,
    text: String,
    tooltip: Option<String>,
    picture: Option<PictureRef>,
    unseen: Option<String>,
    menu_text: Option<String>,
}

fn part(o: &MdObject, p: Part<'_>) -> Command {
    let xml = command_xml_with_pic(
        "cmi:",
        &format!("{}:{}", p.index, p.id),
        (&p.name_int, &p.name_rus),
        p.md,
        &p.text,
        p.tooltip.as_deref(),
        p.picture.as_ref(),
    );
    let menu = menu_command(
        &format!("{}:{}", p.index, p.id),
        &p.name_rus,
        p.menu_text.as_deref().unwrap_or(&p.text),
        p.tooltip.as_deref(),
        p.picture.as_ref(),
    );
    let more_pic = p
        .picture
        .as_ref()
        .map(|pic| pic.xml(PicContext::CommandAnswer))
        .unwrap_or_default();
    Command {
        menu,
        url: format!("e1cib/command/{}", p.name_rus),
        text: p.text.clone(),
        searched: Ok(true),
        url_answer: match (p.index, p.tooltip.as_deref()) {
            ("0", Some(tooltip)) => Some(command_answer(
                &format!("0:{}", p.id),
                &p.name_int,
                &p.name_rus,
                p.md,
                &format!("e1cib/command/{}", p.name_rus),
                (&p.text, tooltip),
                &more_pic,
            )),
            ("0", None) => Some(
                command_answer(
                    &format!("0:{}", p.id),
                    &p.name_int,
                    &p.name_rus,
                    p.md,
                    &format!("e1cib/command/{}", p.name_rus),
                    (&p.text, ""),
                    &more_pic,
                )
                .replace(NO_TOOLTIP, ""),
            ),
            ("100", tooltip) if o.kind == MdKind::CommonForm => Some(command_answer(
                &format!("100:{}", p.id),
                &p.name_int,
                &p.name_rus,
                p.md,
                &format!("e1cib/command/{}", p.name_rus),
                (&p.text, tooltip.unwrap_or(&p.text)),
                &more_pic,
            )),
            _ => None,
        },
        group: p.group,
        visible: p.visible,
        reference: (p.index.to_owned(), p.id.to_ascii_lowercase()),
        key: (fold(&p.text), p.text, p.id),
        object: o.id.to_string(),
        kind: o.kind,
        unseen: p.unseen,
        xml,
    }
}

fn commands_of(
    ix: &Index<'_>,
    o: &MdObject,
    lang: &str,
    subsystem: &str,
) -> Result<Vec<Command>, Refusal> {
    let shown = local(&o.synonym, lang).unwrap_or_else(|| o.name.clone());
    let full = format!("{}.{}", o.kind.as_str(), o.name);
    let standard = !matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false)));
    let id = o.id.to_string();
    let mut out = Vec::new();
    match o.kind {
        MdKind::Configuration
        | MdKind::Language
        | MdKind::Subsystem
        | MdKind::StyleItem
        | MdKind::Style
        | MdKind::CommonPicture
        | MdKind::Interface
        | MdKind::SessionParameter
        | MdKind::Role
        | MdKind::CommonTemplate
        | MdKind::FilterCriterion
        | MdKind::CommonModule
        | MdKind::CommonAttribute
        | MdKind::XDTOPackage
        | MdKind::WebService
        | MdKind::HTTPService
        | MdKind::WSReference
        | MdKind::EventSubscription
        | MdKind::ScheduledJob
        | MdKind::SettingsStorage
        | MdKind::FunctionalOption
        | MdKind::FunctionalOptionsParameter
        | MdKind::DefinedType
        | MdKind::CommandGroup
        | MdKind::DocumentNumerator
        | MdKind::Sequence
        | MdKind::IntegrationService
        | MdKind::Bot
        | MdKind::WebSocketClient
        | MdKind::PaletteColor => return Ok(out),
        MdKind::Enum => {
            if standard {
                let text = local_prop(o, "ListPresentation", lang).unwrap_or_else(|| shown.clone());
                out.push(part(
                    o,
                    Part {
                        group: Group::Navigator,
                        visible: false,
                        index: "0",
                        id: o.id.to_string(),
                        name_int: format!("Enum.{}.OpenList", o.name),
                        name_rus: format!("Перечисление.{}.ОткрытьСписок", o.name),
                        md: &o.name,
                        tooltip: Some(text.clone()),
                        text,
                        picture: None,
                        unseen: Some(format!("the list of {full}")),
                        menu_text: None,
                    },
                ));
            }
            return Ok(out);
        }
        _ => {}
    }
    let explanation = explanation(o, lang);
    if let Some((en, ru)) = list_words(o.kind) {
        if standard {
            let text = local_prop(o, "ListPresentation", lang).unwrap_or_else(|| shown.clone());
            let tooltip = explanation
                .clone()
                .or_else(|| local_prop(o, "ExtendedListPresentation", lang))
                .unwrap_or_else(|| text.clone());
            out.push(part(
                o,
                Part {
                    group: Group::Navigator,
                    visible: !(matches!(
                        o.kind,
                        MdKind::AccumulationRegister
                            | MdKind::AccountingRegister
                            | MdKind::CalculationRegister
                    ) || o.kind == MdKind::InformationRegister
                        && super::model::text(o.prop("WriteMode")) == Some("RecorderSubordinate")),
                    index: "0",
                    id: id.clone(),
                    name_int: format!("{en}.{}.OpenList", o.name),
                    name_rus: format!("{ru}.{}.ОткрытьСписок", o.name),
                    md: &o.name,
                    tooltip: Some(tooltip),
                    text,
                    picture: None,
                    unseen: None,
                    menu_text: None,
                },
            ));
            if !matches!(
                o.kind,
                MdKind::AccountingRegister | MdKind::CalculationRegister
            ) {
                let (presentation, extended) = match o.kind {
                    MdKind::InformationRegister => {
                        ("RecordPresentation", "ExtendedRecordPresentation")
                    }
                    _ => ("ObjectPresentation", "ExtendedObjectPresentation"),
                };
                let object = local_prop(o, presentation, lang).unwrap_or_else(|| shown.clone());
                let unseen = if !matches!(
                    o.kind,
                    MdKind::Catalog | MdKind::Document | MdKind::InformationRegister
                ) {
                    Some(format!("the command Создать of {full}"))
                } else {
                    local_prop(o, extended, lang)
                        .filter(|e| explanation.is_none() && *e != object)
                        .map(|_| format!("{extended} of {full}"))
                };
                let template = texts::text(texts::CREATE_COMMAND);
                let mut lines = template.split('\n');
                let text = lines.next().unwrap_or_default().replacen("%s", &object, 1);
                let tooltip = lines.next().unwrap_or_default().replacen(
                    "%s",
                    explanation.as_deref().unwrap_or(&object),
                    1,
                );
                let create_tooltip = tooltip.clone();
                let mut create = part(
                    o,
                    Part {
                        group: Group::Create,
                        visible: false,
                        index: "1",
                        id: id.clone(),
                        name_int: format!("{en}.{}.Create", o.name),
                        name_rus: format!("{ru}.{}.Создать", o.name),
                        md: &o.name,
                        text,
                        tooltip: Some(tooltip),
                        picture: None,
                        unseen,
                        menu_text: Some(object.clone()),
                    },
                );
                if create.unseen.is_none() {
                    create.url_answer = Some(command_answer(
                        &format!("1:{id}"),
                        &format!("{en}.{}.Create", o.name),
                        &format!("{ru}.{}.Создать", o.name),
                        &o.name,
                        &format!("e1cib/command/{ru}.{}.Создать", o.name),
                        (&create.text, &create_tooltip),
                        "",
                    ));
                }
                create.searched = match o.kind {
                    MdKind::Catalog
                    | MdKind::Document
                    | MdKind::InformationRegister
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes => Ok(true),
                    MdKind::AccumulationRegister | MdKind::DocumentJournal => Ok(false),
                    _ => Err(format!("the command Создать of {full}")),
                };
                out.push(create);
                let mut folder = part(
                    o,
                    Part {
                        group: Group::Create,
                        visible: false,
                        index: "2",
                        id: id.clone(),
                        name_int: format!("{en}.{}.CreateFolder", o.name),
                        name_rus: format!("{ru}.{}.СоздатьГруппу", o.name),
                        md: &o.name,
                        text: shown.clone(),
                        tooltip: None,
                        picture: None,
                        unseen: Some(format!("the command СоздатьГруппу of {full}")),
                        menu_text: None,
                    },
                );
                let hierarchy = super::model::text(o.prop("HierarchyType"))
                    .unwrap_or("HierarchyFoldersAndItems");
                folder.searched = match o.kind {
                    MdKind::Catalog
                        if flag(o, "Hierarchical") && hierarchy == "HierarchyFoldersAndItems" =>
                    {
                        folder.text = format!("{shown}: создать группу");
                        Ok(true)
                    }
                    MdKind::Catalog
                    | MdKind::Document
                    | MdKind::InformationRegister
                    | MdKind::AccumulationRegister
                    | MdKind::DocumentJournal
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes => Ok(false),
                    MdKind::ChartOfCharacteristicTypes if !flag(o, "Hierarchical") => Ok(false),
                    _ => Err(format!("the command СоздатьГруппу of {full}")),
                };
                if o.kind == MdKind::Catalog
                    && flag(o, "Hierarchical")
                    && hierarchy != "HierarchyFoldersAndItems"
                {
                    folder.searched =
                        Err(format!("the command СоздатьГруппу of {full} ({hierarchy})"));
                }
                out.push(folder);
            }
        }
    } else {
        let open = match o.kind {
            MdKind::Report => Some((Group::Reports, "0", "Report", "Отчет")),
            MdKind::DataProcessor => Some((Group::Tools, "0", "DataProcessor", "Обработка")),
            MdKind::CommonForm => Some((Group::Tools, "100", "CommonForm", "ОбщаяФорма")),
            MdKind::Constant => Some((Group::Tools, "100", "Constant", "Константа")),
            MdKind::CommonCommand => None,
            _ => {
                return Err(Refusal(format!(
                    "{full} in the content of the subsystem {subsystem}"
                )));
            }
        };
        let has_open_target = match o.kind {
            MdKind::Report => {
                is_set(o.prop("DefaultForm"), lang)
                    || is_set(o.prop("AuxiliaryForm"), lang)
                    || is_set(o.prop("MainDataCompositionSchema"), lang)
            }
            MdKind::DataProcessor => {
                is_set(o.prop("DefaultForm"), lang) || is_set(o.prop("AuxiliaryForm"), lang)
            }
            MdKind::CommonForm => text(o.prop("FormType")) != Some("Ordinary"),
            _ => true,
        };
        if let Some((group, index, en, ru)) = open
            && standard
            && has_open_target
        {
            let unseen = local_prop(o, "ExtendedPresentation", lang)
                .filter(|e| explanation.is_none() && *e != shown)
                .map(|_| format!("ExtendedPresentation of {full}"));
            out.push(part(
                o,
                Part {
                    group,
                    visible: true,
                    index,
                    id: id.clone(),
                    name_int: format!("{en}.{}.Open", o.name),
                    name_rus: format!("{ru}.{}.Открыть", o.name),
                    md: &o.name,
                    text: shown.clone(),
                    tooltip: Some(explanation.clone().unwrap_or_else(|| shown.clone())),
                    picture: None,
                    unseen,
                    menu_text: None,
                },
            ));
        }
    }
    if o.kind == MdKind::CommonCommand
        && !is_set(o.prop("CommandParameterType"), lang)
        && !text(o.prop("Group")).is_some_and(|g| is_form_group(ix, g))
    {
        let group = text(o.prop("Group"));
        let group = group
            .and_then(|g| Group::of(g).or_else(|| Group::of_cfg(ix, g)))
            .ok_or_else(|| Refusal(format!("the group {} of {full}", group.unwrap_or("(none)"))))?;
        let (pic, pic_err) =
            match parse_picture_prop(o.prop("Picture"), &format!("Picture of {full}")) {
                Ok(p) => (p, None),
                Err(r) => (None, Some(r.0)),
            };
        let unseen = pic_err;
        out.push(part(
            o,
            Part {
                group,
                visible: true,
                index: "0",
                id: id.clone(),
                name_int: format!("CommonCommand.{}", o.name),
                name_rus: format!("ОбщаяКоманда.{}", o.name),
                md: &o.name,
                text: shown.clone(),
                tooltip: local_prop(o, "ToolTip", lang),
                picture: pic,
                unseen,
                menu_text: None,
            },
        ));
    }
    for cmd in o
        .children
        .iter()
        .filter(|ch| ch.tag == md_model::ChildTag::Command)
    {
        if is_set(cmd.prop("CommandParameterType"), lang) {
            continue;
        }
        if text(cmd.prop("Group")).is_some_and(|g| is_form_group(ix, g)) {
            continue;
        }
        let name = format!("{full}.Command.{}", cmd.name);
        let group =
            text(cmd.prop("Group")).and_then(|g| Group::of(g).or_else(|| Group::of_cfg(ix, g)));
        let representation = text(cmd.prop("Representation")).unwrap_or("Auto");
        let (pic, pic_err) =
            match parse_picture_prop(cmd.prop("Picture"), &format!("Picture of {name}")) {
                Ok(p) => (p, None),
                Err(r) => (None, Some(r.0)),
            };
        let unseen = match group {
            None => Some(format!(
                "the group {} of {name}",
                text(cmd.prop("Group")).unwrap_or("(none)")
            )),
            Some(_) => pic_err
                .or_else(|| {
                    is_set(cmd.prop("Shortcut"), lang).then(|| format!("Shortcut of {name}"))
                })
                .or_else(|| {
                    (representation != "Auto")
                        .then(|| format!("the representation {representation} of {name}"))
                }),
        };
        let Some(ru) = kind_word(o.kind) else {
            return Err(Refusal(format!(
                "{name} in the content of the subsystem {subsystem}"
            )));
        };
        out.push(part(
            o,
            Part {
                group: group.unwrap_or(Group::Navigator),
                visible: true,
                index: "0",
                id: cmd.id.to_string(),
                name_int: name.clone(),
                name_rus: format!("{ru}.{}.Команда.{}", o.name, cmd.name),
                md: &o.name,
                text: local(&cmd.synonym, lang).unwrap_or_else(|| cmd.name.clone()),
                tooltip: match cmd.prop("ToolTip") {
                    Some(Value::LStr(t)) => local(t, lang),
                    _ => None,
                },
                picture: pic,
                unseen,
                menu_text: None,
            },
        ));
    }
    Ok(out)
}

struct Index<'c> {
    by_id: HashMap<String, &'c MdObject>,
    by_name: HashMap<String, &'c MdObject>,
    content_missed: bool,
    cfg_groups: Vec<&'c MdObject>,
}

fn is_form_group(ix: &Index<'_>, g: &str) -> bool {
    g.starts_with("Form")
        || ix
            .by_name
            .get(g)
            .or_else(|| ix.by_id.get(g))
            .filter(|grp| grp.kind == MdKind::CommandGroup)
            .is_some_and(|grp| text(grp.prop("Category")).is_some_and(|k| k.starts_with("Form")))
}

impl<'c> Index<'c> {
    fn new(c: &'c Configuration) -> Index<'c> {
        let mut by_id = HashMap::new();
        let mut by_name = HashMap::new();
        for o in &c.objects {
            by_id.insert(o.id.to_string(), o);
            by_name.insert(format!("{}.{}", o.kind.as_str(), o.name), o);
        }
        let content_missed = c
            .diagnostics
            .misses
            .keys()
            .any(|k| k.starts_with("fail:Subsystem") && k.ends_with(".Content"));
        Index {
            by_id,
            by_name,
            content_missed,
            cfg_groups: c.of_kind(MdKind::CommandGroup).collect(),
        }
    }
}

fn content<'c>(ix: &Index<'c>, s: &MdObject) -> Result<Vec<&'c MdObject>, Refusal> {
    let refs = match s.prop("Content") {
        Some(Value::RefList(refs)) => refs.as_slice(),
        None if ix.content_missed => {
            return Err(Refusal(format!(
                "the content of the subsystem {} the loader did not read",
                s.name
            )));
        }
        None => &[],
        Some(_) => {
            return Err(Refusal(format!(
                "the content of the subsystem {} in another form",
                s.name
            )));
        }
    };
    let mut out = Vec::new();
    for r in refs {
        let found =
            r.id.and_then(|id| ix.by_id.get(&id.to_string()))
                .or_else(|| ix.by_name.get(&r.name))
                .copied();
        match found {
            Some(o) => out.push(o),
            None if r.id.is_some_and(|id| id.to_string() == r.name) => {}
            None => {
                return Err(Refusal(format!(
                    "the content {} of the subsystem {}",
                    r.name, s.name
                )));
            }
        }
    }
    Ok(out)
}

fn parse_picture_prop(prop: Option<&Value>, what: &str) -> Result<Option<PictureRef>, Refusal> {
    let Some(Value::Xml(x)) = prop else {
        return Ok(None);
    };
    if x.children.is_empty() && x.text.as_deref().is_none_or(|t| t.trim().is_empty()) {
        return Ok(None);
    }
    let mut name = None;
    let mut std = false;
    let mut transparent = false;
    let mut tx = None;
    let mut ty = None;
    for child in &x.children {
        let tag = child.name.rsplit(':').next().unwrap_or_default();
        let value = child.text.as_deref().unwrap_or_default().trim();
        match tag {
            "Ref" => {
                if let Some(n) = value.strip_prefix("CommonPicture.") {
                    name = Some(n.to_owned());
                    std = false;
                } else if let Some(n) = value.strip_prefix("StdPicture.") {
                    name = Some(n.to_owned());
                    std = true;
                }
            }
            "LoadTransparent" if value == "true" => transparent = true,
            "LoadTransparent" if value == "false" => transparent = false,
            "TransparentPixel" => {
                for (k, v) in &child.attrs {
                    if k == "x" {
                        tx = v.trim().parse::<i32>().ok().filter(|&n| n != -1);
                    } else if k == "y" {
                        ty = v.trim().parse::<i32>().ok().filter(|&n| n != -1);
                    }
                }
            }
            _ => {
                return Err(Refusal(format!("{what} ({tag})")));
            }
        }
    }
    name.map(|name| {
        Some(PictureRef {
            name,
            transparent,
            std,
            tx,
            ty,
        })
    })
    .ok_or_else(|| Refusal(format!("{what} (not a common picture)")))
}

fn by_name(a: &MdObject, b: &MdObject) -> std::cmp::Ordering {
    (fold(&a.name), &a.name).cmp(&(fold(&b.name), &b.name))
}

fn node(
    ix: &Index<'_>,
    s: &MdObject,
    path: &str,
    lang: &str,
    nested: bool,
    lifted: &mut Vec<Command>,
    access: &Access<'_>,
) -> Result<Option<Node>, Refusal> {
    if nested {
        if !flag(s, "IncludeInCommandInterface") {
            return Ok(None);
        }
    }
    let mut commands = Vec::new();
    for o in content(ix, s)? {
        for c in commands_of(ix, o, lang, &s.name)? {
            if !commands
                .iter()
                .any(|x: &Command| x.reference == c.reference)
            {
                commands.push(c);
            }
        }
    }
    let denied: Vec<(String, String)> = commands
        .iter()
        .filter(|c| !access.allows(&c.reference.0, &c.reference.1, Some(c.kind)))
        .map(|c| c.reference.clone())
        .collect();
    commands.retain(|c| !denied.contains(&c.reference));
    let settings = match s.parts.command_interface.as_ref() {
        None => Settings::default(),
        Some(ci) => settings(ci).ok_or_else(|| {
            Refusal(format!(
                "the command interface of the subsystem {path} (Ext/CommandInterface.xml) in another form"
            ))
        })?,
    };
    let by_roles = apply(ix, &settings, &mut commands, path, access)?;
    let mut search = commands.clone();
    order(ix, &settings, &mut search);
    let mut children_lifted = Vec::new();
    let mut nested_ones: Vec<&MdObject> = s.subsystems.iter().collect();
    nested_ones.sort_by(|a, b| by_name(a, b));
    if !settings.subsystems_order.is_empty() {
        let mut ordered = Vec::with_capacity(nested_ones.len());
        for id in &settings.subsystems_order {
            if let Some(at) = nested_ones
                .iter()
                .position(|o| o.id.to_string().eq_ignore_ascii_case(id))
            {
                ordered.push(nested_ones.remove(at));
            }
        }
        ordered.append(&mut nested_ones);
        nested_ones = ordered;
    }
    let mut children = Vec::new();
    for child in nested_ones {
        let id = child.id.to_string();
        if !(access.has)(&id, "View") {
            continue;
        }
        if let Some((_, v)) = settings
            .subsystems_visibility
            .iter()
            .find(|(u, _)| u.eq_ignore_ascii_case(&id))
            && !access.visible(v)
        {
            continue;
        }
        let child_path = format!("{path}.Подсистема.{}", child.name);
        if let Some(n) = node(
            ix,
            child,
            &child_path,
            lang,
            true,
            &mut children_lifted,
            access,
        )? {
            children.push(n);
        }
    }
    if nested {
        order(ix, &settings, &mut commands);
        let mut own = Vec::new();
        for c in commands {
            if !c.visible {
                continue;
            }
            match c.group {
                Group::Important | Group::Navigator | Group::Config(_, false) => own.push(c),
                Group::SeeAlso
                | Group::Create
                | Group::Reports
                | Group::Tools
                | Group::Config(_, true) => lifted.push(c),
            }
        }
        commands = own;
        lifted.append(&mut children_lifted);
    } else {
        order(ix, &settings, &mut commands);
        for c in children_lifted {
            if !commands
                .iter()
                .any(|x| x.reference == c.reference && x.visible)
            {
                commands.retain(|x| x.reference != c.reference);
                commands.push(c);
            }
        }
    }
    if !commands.iter().any(|c| c.visible) && children.is_empty() {
        return Ok(None);
    }
    if !nested {
        for c in children
            .iter()
            .flat_map(|n| n.search.iter())
            .filter(|c| c.group.is_panel())
        {
            if !search.iter().any(|x| x.reference == c.reference) {
                search.push(c.clone());
            }
        }
    }
    let shown = local(&s.synonym, lang).unwrap_or_else(|| s.name.clone());
    Ok(Some(Node {
        id: s.id.to_string(),
        path: path.to_owned(),
        tooltip: explanation(s, lang).unwrap_or_else(|| shown.clone()),
        picture: if nested {
            parse_picture_prop(
                s.prop("Picture"),
                &format!("the picture of the nested subsystem {path}"),
            )?
        } else {
            None
        },
        shown,
        commands,
        search,
        by_roles: by_roles || children.iter().any(|c| c.by_roles),
        children,
        one_command: flag(s, "UseOneCommand"),
        cfg_groups: cfg_groups(ix, lang),
    }))
}

fn apply(
    ix: &Index<'_>,
    settings: &Settings,
    commands: &mut [Command],
    path: &str,
    access: &Access<'_>,
) -> Result<bool, Refusal> {
    let what = format!("the command interface of the subsystem {path}");
    let mut by_roles = false;
    for (r, v) in &settings.visibility {
        if let Some(c) = commands
            .iter_mut()
            .find(|c| c.reference == (r.index.clone(), r.id.clone()))
        {
            by_roles |= v.roles > 0;
            c.visible = access.visible(v);
        }
    }
    for (r, group, _) in &settings.placement {
        let Some(c) = commands
            .iter_mut()
            .find(|c| c.reference == (r.index.clone(), r.id.clone()))
        else {
            continue;
        };
        if let Some(g) = Group::of(group).or_else(|| Group::of_cfg(ix, group)) {
            c.group = g;
        } else if ix
            .by_id
            .get(&group.to_ascii_lowercase())
            .is_some_and(|o| o.kind == MdKind::CommandGroup)
        {
            return Err(Refusal(format!(
                "the group {group} of the command {}:{} in {what}",
                r.index, r.id
            )));
        }
    }
    Ok(by_roles)
}

fn order(ix: &Index<'_>, settings: &Settings, commands: &mut [Command]) {
    let position = |c: &Command| {
        settings
            .order
            .iter()
            .filter(|(g, _)| Group::of(g).or_else(|| Group::of_cfg(ix, g)) == Some(c.group))
            .position(|(_, r)| c.reference == (r.index.clone(), r.id.clone()))
    };
    commands.sort_by(|a, b| match (position(a), position(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.key.cmp(&b.key),
    });
}

fn explanation(o: &MdObject, lang: &str) -> Option<String> {
    match o.prop("Explanation") {
        Some(Value::LStr(t)) => local(t, lang),
        _ => None,
    }
}

pub(crate) fn sections(
    c: &Configuration,
    lang: &str,
    settings: &Settings,
    access: &Access<'_>,
) -> Result<Vec<Section>, Refusal> {
    let order = &settings.subsystems_order;
    let mut out = Vec::new();
    let mut top: Vec<&MdObject> = c
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Subsystem && flag(o, "IncludeInCommandInterface"))
        .collect();
    top.sort_by(|a, b| by_name(a, b));
    if !order.is_empty() {
        let mut ordered = Vec::with_capacity(top.len());
        for id in order {
            if let Some(at) = top
                .iter()
                .position(|o| o.id.to_string().eq_ignore_ascii_case(id))
            {
                ordered.push(top.remove(at));
            }
        }
        ordered.append(&mut top);
        top = ordered;
    }
    let v85 = is_v85(c);
    let ix = Index::new(c);
    for s in top {
        let id = s.id.to_string();
        if !(access.has)(&id, "View") {
            continue;
        }
        if let Some((_, v)) = settings
            .subsystems_visibility
            .iter()
            .find(|(u, _)| u.eq_ignore_ascii_case(&id))
            && !access.visible(v)
        {
            continue;
        }
        let root = match node(
            &ix,
            s,
            &format!("Подсистема.{}", s.name),
            lang,
            false,
            &mut Vec::new(),
            access,
        ) {
            Ok(Some(n)) => Ok(n),
            Ok(None) => continue,
            Err(r) => Err(r),
        };
        let pic = parse_picture_prop(
            s.prop("Picture"),
            &format!("the picture of the subsystem {}", s.name),
        )?;
        let shown = local(&s.synonym, lang).unwrap_or_else(|| s.name.clone());
        out.push(Section {
            id: s.id.to_string(),
            name: s.name.clone(),
            shown,
            explanation: explanation(s, lang),
            picture: pic.as_ref().map(|p| p.name.clone()),
            picture_transparent: pic.as_ref().is_some_and(|p| p.transparent),
            picture_tx: pic.as_ref().and_then(|p| p.tx),
            picture_ty: pic.as_ref().and_then(|p| p.ty),
            picture_std: pic.as_ref().is_some_and(|p| p.std),
            is_v85: v85,
            lang: lang.to_owned(),
            root: root.map_err(|r| Refusal(format!("the section {}: {}", s.name, r.0))),
            one_command: flag(s, "UseOneCommand"),
        });
    }
    Ok(out)
}

pub(crate) fn hiding_options(c: &Configuration) -> Result<Vec<(String, Vec<String>)>, Refusal> {
    let split = hiding_options_split(c)?;
    match split.unknown.into_iter().next() {
        Some(u) => Err(u.reason),
        None => Ok(split.known),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct UnknownHiding {
    pub objects: Vec<String>,
    pub reason: Refusal,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HidingSplit {
    pub known: Vec<(String, Vec<String>)>,
    pub unknown: Vec<UnknownHiding>,
}

pub(crate) fn hiding_options_split(c: &Configuration) -> Result<HidingSplit, Refusal> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let unknown: Vec<UnknownHiding> = Vec::new();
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
        let mut commands = Vec::new();
        let mut subsystems = false;
        for name in &names {
            let parts: Vec<&str> = name.split('.').collect();
            if let ["Subsystem", top, rest @ ..] = parts.as_slice()
                && !rest.is_empty()
                && rest.len() % 2 == 0
                && rest.iter().step_by(2).all(|k| *k == "Subsystem")
            {
                let mut at = c.find(MdKind::Subsystem, top);
                for nested in rest.iter().skip(1).step_by(2) {
                    at = at.and_then(|s| s.subsystems.iter().find(|x| x.name == *nested));
                }
                let found = at.ok_or_else(|| {
                    Refusal(format!(
                        "the content {name} of the functional option {}",
                        option.name
                    ))
                })?;
                objects.push(found.id.to_string());
                subsystems = true;
                continue;
            }
            let (kind, object, command) = match parts.as_slice() {
                [kind, object] => (*kind, *object, None),
                [kind, object, "Command", command] => (*kind, *object, Some(*command)),
                _ => continue,
            };
            let found = MdKind::from_name(kind)
                .and_then(|k| c.objects.iter().find(|o| o.kind == k && o.name == object))
                .ok_or_else(|| {
                    Refusal(format!(
                        "the content {name} of the functional option {}",
                        option.name
                    ))
                })?;
            match command {
                None => objects.push(found.id.to_string()),
                Some(command) => {
                    if let Some(cmd) = found
                        .children
                        .iter()
                        .find(|ch| ch.tag == md_model::ChildTag::Command && ch.name == command)
                    {
                        commands.push(cmd.id.to_string());
                    }
                }
            }
        }
        if objects.is_empty() {
            if !commands.is_empty() && kept_in_boolean_constant(c, option) {
                out.push((option.name.clone(), commands));
            }
            continue;
        }
        objects.extend(commands);
        let form_group = |g: &str| {
            g.starts_with("Form")
                || g.strip_prefix("CommandGroup.").is_some_and(|name| {
                    c.find(MdKind::CommandGroup, name).is_some_and(|grp| {
                        text(grp.prop("Category")).is_some_and(|k| k.starts_with("Form"))
                    })
                })
        };
        let form_commands = !subsystems
            && names.iter().filter(|n| n.split('.').count() == 2).all(|n| {
                n.strip_prefix("CommonCommand.").is_some_and(|cmd| {
                    c.find(MdKind::CommonCommand, cmd)
                        .is_some_and(|o| text(o.prop("Group")).is_some_and(form_group))
                })
            });
        if form_commands {
            continue;
        }
        if matches!(option.prop("Location"), Some(Value::Ref(r))
            if r.name.starts_with("Catalog.") && r.name.split('.').nth(2) == Some("Attribute"))
        {
            continue;
        }
        out.push((option.name.clone(), objects));
    }
    Ok(HidingSplit {
        known: out,
        unknown,
    })
}

fn kept_in_boolean_constant(c: &Configuration, option: &MdObject) -> bool {
    let kept = match option.prop("Location") {
        Some(Value::Ref(r)) => r.name.strip_prefix("Constant.").and_then(|n| {
            c.objects
                .iter()
                .find(|o| o.kind == MdKind::Constant && o.name == n)
        }),
        _ => None,
    };
    kept.is_some_and(|k| {
        matches!(k.prop("Type"), Some(Value::Type(t))
            if t.types.len() == 1 && t.types.iter().all(|x| x.name.is_qname("xs:boolean")))
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tree {
    Leaf(String),
    List(Vec<Tree>),
}

impl Tree {
    fn text(&self) -> Option<&str> {
        match self {
            Tree::Leaf(t) => Some(t),
            Tree::List(_) => None,
        }
    }

    fn at(&self, i: usize) -> Option<&Tree> {
        match self {
            Tree::List(items) => items.get(i),
            Tree::Leaf(_) => None,
        }
    }
}

fn tree_of(ci: &md_model::parts::CommandInterface) -> Tree {
    tree(&ci.source, |n| n.as_list(), |n| n.text())
}

fn tree<'n, N>(
    root: &'n N,
    list: impl Fn(&'n N) -> Option<&'n [N]>,
    text: impl Fn(&'n N) -> Option<&'n str>,
) -> Tree {
    let mut stack: Vec<(&'n N, Vec<Tree>, usize)> = vec![(root, Vec::new(), 0usize)];
    loop {
        let Some((node, built, next)) = stack.last_mut() else {
            return Tree::List(Vec::new());
        };
        let node: &'n N = node;
        let done = match list(node) {
            None => Tree::Leaf(text(node).unwrap_or_default().to_owned()),
            Some(items) => {
                if let Some(child) = items.get(*next) {
                    *next += 1;
                    stack.push((child, Vec::new(), 0));
                    continue;
                }
                Tree::List(std::mem::take(built))
            }
        };
        stack.pop();
        match stack.last_mut() {
            Some((_, parent, _)) => parent.push(done),
            None => return done,
        }
    }
}

const CAI_PANEL: &str = "8b252cb5-d895-4c40-8ccb-581ce795fb80";
const CAI_GROUP: &str = "f1d2a809-46ac-46ab-8b37-b2135ac5b323";

const OBSERVED_PANELS: [&str; 4] = [
    "b553047f-c9aa-4157-978d-448ecad24248",
    "cbab57f2-a0f3-4f0a-89ea-4cb19570ab75",
    "b2735bd3-d822-4430-ba59-c9e869693b24",
    "8e10648b-f52d-4ec2-b4dd-87de33778d95",
];

enum CaiItem {
    Panel(String),
    Group(Vec<CaiItem>),
}

fn cai_items(body: &Tree, bad: &dyn Fn(&str) -> Refusal) -> Result<Vec<CaiItem>, Refusal> {
    let count: usize = body
        .at(1)
        .and_then(Tree::text)
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| bad("a side"))?;
    let mut out = Vec::new();
    for k in 0..count {
        let class = body.at(2 + 2 * k).and_then(Tree::text).unwrap_or_default();
        let item = body.at(3 + 2 * k).ok_or_else(|| bad("an element"))?;
        if class.eq_ignore_ascii_case(CAI_PANEL) {
            let uuid = item
                .at(2)
                .and_then(Tree::text)
                .ok_or_else(|| bad("a panel"))?
                .to_ascii_lowercase();
            if !OBSERVED_PANELS.contains(&uuid.as_str()) {
                return Err(bad(&format!("the panel {uuid}")));
            }
            out.push(CaiItem::Panel(uuid));
        } else if class.eq_ignore_ascii_case(CAI_GROUP) {
            let inner = item.at(3).ok_or_else(|| bad("a group of panels"))?;
            out.push(CaiItem::Group(cai_items(inner, bad)?));
        } else {
            return Err(bad(&format!("an element of the class {class}")));
        }
    }
    Ok(out)
}

fn write_cai_item(out: &mut String, wrap: &str, item: &CaiItem) {
    out.push_str(&format!("<app:{wrap}>"));
    match item {
        CaiItem::Panel(uuid) => out.push_str(&format!(
            "<app:panel><app:uuid>{uuid}</app:uuid></app:panel>"
        )),
        CaiItem::Group(items) => {
            out.push_str("<app:group>");
            for i in items {
                write_cai_item(out, "group", i);
            }
            out.push_str("</app:group>");
        }
    }
    out.push_str(&format!("</app:{wrap}>"));
}

pub(crate) fn client_panels(c: &Configuration) -> Result<Option<String>, Refusal> {
    let Some(part) = c.parts.client_interface.as_ref() else {
        return Ok(None);
    };
    let bad = |what: &str| {
        Refusal(format!(
            "{what} of the client application interface (Ext/ClientApplicationInterface.xml)"
        ))
    };
    let Tree::List(items) = tree(&part.node, |n| n.as_list(), |n| n.text()) else {
        return Err(bad("the form"));
    };
    if items.first().and_then(Tree::text) != Some("1") {
        return Err(bad("the version"));
    }
    let mut i = 1;
    let mut sides: [Vec<CaiItem>; 4] = Default::default();
    while let Some(side @ Tree::List(_)) = items.get(i) {
        i += 1;
        let name = side.at(1).and_then(Tree::text).unwrap_or_default();
        let body = side.at(2).ok_or_else(|| bad("a side"))?;
        let at = match name {
            "1" => 0,
            "3" => 1,
            "4" => 2,
            "2" => 3,
            _ => return Err(bad(&format!("the side {name}"))),
        };
        let parsed = cai_items(body, &bad)?;
        if let Some(slot) = sides.get_mut(at) {
            *slot = parsed;
        }
    }
    let mut defs = Vec::new();
    while let Some(tag) = items.get(i).and_then(Tree::text).filter(|t| *t != "0") {
        if !matches!(tag, "1" | "2") {
            return Err(bad("a definition of a panel"));
        }
        let id = items
            .get(i + 1)
            .and_then(|d| d.at(0))
            .and_then(Tree::text)
            .ok_or_else(|| bad("a definition of a panel"))?;
        defs.push(id.to_ascii_lowercase());
        i += 2;
    }
    let mut out = String::from("<app:panels>");
    for (side, name) in sides.iter().zip(["top", "left", "right", "bottom"]) {
        for item in side {
            write_cai_item(&mut out, name, item);
        }
    }
    for id in defs {
        out.push_str(&format!("<app:panelDef id=\"{id}\"/>"));
    }
    out.push_str("</app:panels>");
    Ok(Some(out))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CmdRef {
    index: String,
    id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Visibility {
    common: bool,
    roles: usize,
    values: Vec<(String, bool)>,
}

pub(crate) struct Access<'a> {
    pub roles: Option<&'a [String]>,
    pub has: &'a dyn Fn(&str, &'static str) -> bool,
}

impl Access<'_> {
    fn visible(&self, v: &Visibility) -> bool {
        match self.roles {
            None => v.common,
            Some(roles) => roles.iter().any(|r| {
                v.values
                    .iter()
                    .find(|(x, _)| x.eq_ignore_ascii_case(r))
                    .map_or(v.common, |(_, b)| *b)
            }),
        }
    }

    fn allows(&self, index: &str, uuid: &str, kind: Option<MdKind>) -> bool {
        let right = match (index, kind) {
            ("1", Some(MdKind::InformationRegister)) => "Edit",
            ("1" | "2", _) => "InteractiveInsert",
            _ => "View",
        };
        (self.has)(uuid, right)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    visibility: Vec<(CmdRef, Visibility)>,
    placement: Vec<(CmdRef, String, bool)>,
    order: Vec<(String, CmdRef)>,
    pub subsystems_order: Vec<String>,
    groups_order: Vec<String>,
    subsystems_visibility: Vec<(String, Visibility)>,
}

impl Settings {
    fn parts(&self) -> Vec<&'static str> {
        [
            ("CommandsVisibility", self.visibility.is_empty()),
            ("CommandsPlacement", self.placement.is_empty()),
            ("CommandsOrder", self.order.is_empty()),
            ("SubsystemsOrder", self.subsystems_order.is_empty()),
            ("GroupsOrder", self.groups_order.is_empty()),
            (
                "SubsystemsVisibility",
                self.subsystems_visibility.is_empty(),
            ),
        ]
        .into_iter()
        .filter_map(|(name, empty)| (!empty).then_some(name))
        .collect()
    }
}

fn leaf(t: Option<&Tree>) -> Option<String> {
    t.and_then(Tree::text).map(str::to_owned)
}

fn cmd_ref(t: &Tree) -> Option<CmdRef> {
    Some(CmdRef {
        index: leaf(t.at(0))?,
        id: leaf(t.at(1))?.to_ascii_lowercase(),
    })
}

fn visibility(t: &Tree) -> Option<Visibility> {
    let inner = t.at(1)?;
    let common = match inner.at(1)?.at(1)?.text()? {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let roles: usize = inner.at(2)?.text()?.parse().ok()?;
    let mut values = Vec::with_capacity(roles);
    for k in 0..roles {
        let role = inner.at(3 + 2 * k)?.text()?.to_ascii_lowercase();
        let value = match inner.at(4 + 2 * k)?.at(1)?.text()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        values.push((role, value));
    }
    Some(Visibility {
        common,
        roles,
        values,
    })
}

pub(crate) fn settings(ci: &md_model::parts::CommandInterface) -> Option<Settings> {
    let Tree::List(items) = tree_of(ci) else {
        return None;
    };
    if items.first().and_then(Tree::text) != Some("7") {
        return None;
    }
    let mut out = Settings::default();
    let mut i = 1usize;
    for (section, width) in [2usize, 3, 2, 1, 1, 2].into_iter().enumerate() {
        let Some(flag) = items.get(i) else {
            break;
        };
        i += 1;
        match flag.text()? {
            "0" => continue,
            "1" => {}
            _ => return None,
        }
        let n: usize = items.get(i)?.text()?.parse().ok()?;
        i += 1;
        for _ in 0..n {
            let item = items.get(i..i.checked_add(width)?)?;
            i += width;
            let dangling = |r: &Tree| matches!(r, Tree::List(x) if matches!(x.as_slice(), [only] if only.text().is_some()));
            if matches!((section, item), (0 | 1, [r, ..]) | (2, [_, r]) if dangling(r)) {
                continue;
            }
            match (section, item) {
                (0, [r, v]) => out.visibility.push((cmd_ref(r)?, visibility(v)?)),
                (1, [r, g, m]) => out.placement.push((
                    cmd_ref(r)?,
                    leaf(Some(g))?.to_ascii_lowercase(),
                    match m.text()? {
                        "1" => true,
                        "0" => false,
                        _ => return None,
                    },
                )),
                (2, [g, r]) => out
                    .order
                    .push((leaf(Some(g))?.to_ascii_lowercase(), cmd_ref(r)?)),
                (3, [u]) => out
                    .subsystems_order
                    .push(leaf(Some(u))?.to_ascii_lowercase()),
                (4, [g]) => out.groups_order.push(leaf(Some(g))?.to_ascii_lowercase()),
                (5, [u, v]) => out
                    .subsystems_visibility
                    .push((leaf(Some(u))?.to_ascii_lowercase(), visibility(v)?)),
                _ => return None,
            }
        }
    }
    (i == items.len()).then_some(out)
}

pub(crate) fn configuration_settings(
    ci: Option<&md_model::parts::CommandInterface>,
) -> Result<Settings, Refusal> {
    let Some(ci) = ci else {
        return Ok(Settings::default());
    };
    let s = settings(ci).ok_or_else(|| {
        Refusal(
            "the command interface of the configuration (Ext/CommandInterface.xml) in another form"
                .into(),
        )
    })?;
    let other: Vec<&str> = s
        .parts()
        .into_iter()
        .filter(|p| *p != "SubsystemsOrder" && *p != "SubsystemsVisibility")
        .collect();
    if !other.is_empty() {
        return Err(Refusal(format!(
            "{} of the command interface of the configuration (Ext/CommandInterface.xml)",
            other.join(", ")
        )));
    }
    Ok(s)
}

fn is_set(v: Option<&Value>, lang: &str) -> bool {
    match v {
        None => false,
        Some(Value::LStr(t)) => local(t, lang).is_some(),
        Some(Value::Text(t)) => !t.trim().is_empty(),
        Some(Value::Xml(x)) => {
            !x.children.is_empty() || x.text.as_deref().is_some_and(|t| !t.trim().is_empty())
        }
        Some(Value::Type(t)) => !t.types.is_empty(),
        Some(Value::Ref(r)) => !r.name.is_empty(),
        Some(_) => true,
    }
}

#[derive(Clone, Debug)]
struct PanelGroup {
    id: String,
    cat: &'static str,
    order: u32,
    text: String,
    tooltip: Option<String>,
    picture: Option<&'static str>,
    commands: Vec<RootCommand>,
}

#[derive(Clone, Debug)]
struct RootCommand {
    id: String,
    name_int: String,
    name_rus: String,
    md: String,
    text: String,
    tooltip: Option<String>,
    option_objects: Vec<String>,
}

impl PanelGroup {
    fn xml(&self, p: &str) -> String {
        let text = esc(&self.text);
        let tooltip = self
            .tooltip
            .as_ref()
            .map(|t| format!("<{p}tooltip>{}</{p}tooltip>", esc(t)))
            .unwrap_or_default();
        let picture = self
            .picture
            .map(|u| format!("<{p}pic tx=\"0\" ty=\"0\" url=\"{u}\"/>"))
            .unwrap_or_default();
        let commands: String = self
            .commands
            .iter()
            .map(|c| {
                command_xml(
                    p,
                    &c.id,
                    &c.name_int,
                    &c.name_rus,
                    &c.md,
                    &c.text,
                    c.tooltip.as_deref(),
                )
            })
            .collect();
        format!(
            "<{p}group id=\"{}\" cat=\"{}\" order=\"{}\"><{p}text>{text}</{p}text>{tooltip}{picture}{commands}</{p}group>",
            self.id, self.cat, self.order
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct MainSection {
    groups: Vec<PanelGroup>,
    is_v85: bool,
    lang: String,
}

impl MainSection {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn without(&self, hidden: &HashSet<String>) -> MainSection {
        let mut out = self.clone();
        out.groups.retain_mut(|g| {
            let before = g.commands.len();
            g.commands
                .retain(|c| !c.option_objects.iter().any(|o| hidden.contains(o)));
            before == 0 || !g.commands.is_empty()
        });
        out
    }

    pub fn option_objects(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .flat_map(|g| &g.commands)
            .flat_map(|c| c.option_objects.iter().map(String::as_str))
    }

    pub fn nav_command_name(
        &self,
        kind: u32,
        uuid: &str,
        hidden: &HashSet<String>,
        use_fo: bool,
    ) -> Option<String> {
        let wanted = format!("{kind}:{uuid}");
        let c = self
            .groups
            .iter()
            .flat_map(|g| &g.commands)
            .find(|c| c.id.eq_ignore_ascii_case(&wanted))?;
        if use_fo && c.option_objects.iter().any(|o| hidden.contains(o)) {
            return None;
        }
        if !c.name_rus.is_empty() {
            Some(c.name_rus.clone())
        } else if !c.name_int.is_empty() {
            Some(c.name_int.clone())
        } else {
            None
        }
    }

    pub fn find_command_by_name(
        &self,
        name: &str,
        hidden: &HashSet<String>,
        use_fo: bool,
    ) -> Option<String> {
        let wanted = super::model::fold(name);
        let c = self.groups.iter().flat_map(|g| &g.commands).find(|c| {
            super::model::fold(&c.name_rus) == wanted || super::model::fold(&c.name_int) == wanted
        })?;
        if use_fo && c.option_objects.iter().any(|o| hidden.contains(o)) {
            return None;
        }
        Some(c.id.clone())
    }

    pub fn func_menu_xml(&self) -> Result<String, String> {
        if self.is_v85 {
            let mut nav = Vec::new();
            let mut see_also = Vec::new();
            let mut custom_nav = Vec::new();
            let mut actions = Vec::new();
            for g in &self.groups {
                if g.cat == "navigator" {
                    let cmds: Vec<String> = g
                        .commands
                        .iter()
                        .map(|c| {
                            menu_item(
                                &menu_command(
                                    &c.id,
                                    &c.name_rus,
                                    &c.text,
                                    c.tooltip.as_deref(),
                                    None,
                                ),
                                false,
                            )
                        })
                        .collect();
                    if g.id.eq_ignore_ascii_case(IMPORTANT_GROUP)
                        || g.id.eq_ignore_ascii_case(NAVIGATOR_GROUP)
                    {
                        nav.extend(cmds);
                    } else if g.id.eq_ignore_ascii_case(SEE_ALSO_GROUP) {
                        see_also.extend(cmds);
                    } else if !cmds.is_empty() {
                        custom_nav.push(V85MenuGroup {
                            text: g.text.clone(),
                            picture: None,
                            commands: cmds,
                        });
                    }
                } else {
                    let cmds: Vec<String> = g
                        .commands
                        .iter()
                        .map(|c| {
                            let label = strip_action_suffix(&c.text, &g.text);
                            menu_item(
                                &menu_command(
                                    &c.id,
                                    &c.name_rus,
                                    label,
                                    c.tooltip.as_deref(),
                                    None,
                                ),
                                false,
                            )
                        })
                        .collect();
                    if !cmds.is_empty() {
                        actions.push(V85MenuGroup {
                            text: g.text.clone(),
                            picture: g.picture,
                            commands: cmds,
                        });
                    }
                }
            }
            return Ok(func_menu_v85(
                nav, see_also, custom_nav, actions, &self.lang,
            ));
        }
        let mut imp = Vec::new();
        let mut ord = Vec::new();
        let mut see_also = None;
        let mut actions = Vec::new();
        for g in &self.groups {
            let panel = g.cat != "navigator";
            let important = g.id.eq_ignore_ascii_case(IMPORTANT_GROUP);
            let cmds: Vec<MenuItem> = g
                .commands
                .iter()
                .map(|c| {
                    let text = if panel {
                        strip_action_suffix(&c.text, &g.text)
                    } else {
                        &c.text
                    };
                    MenuItem::Command {
                        xml: menu_command(&c.id, &c.name_rus, text, c.tooltip.as_deref(), None),
                        important,
                    }
                })
                .collect();
            let group = |kind: &'static str, items: Vec<MenuItem>| MenuItem::Group {
                id: g.id.clone(),
                kind,
                text: g.text.clone(),
                picture: g
                    .picture
                    .map(|u| format!("<picture tx=\"0\" ty=\"0\" url=\"{u}\"/>")),
                items,
            };
            if panel {
                if !cmds.is_empty() {
                    actions.push(group("Group", cmds));
                }
            } else if important {
                imp.extend(cmds);
            } else if g.id.eq_ignore_ascii_case(SEE_ALSO_GROUP) {
                if !cmds.is_empty() {
                    see_also = Some(group("SeeAlso", cmds));
                }
            } else if g.id.eq_ignore_ascii_case(NAVIGATOR_GROUP) || g.text.is_empty() {
                ord.extend(cmds);
            } else if !cmds.is_empty() {
                ord.push(group("Group", cmds));
            }
        }
        imp.append(&mut ord);
        imp.extend(see_also);
        Ok(func_menu(imp, actions))
    }

    pub fn search_entries(&self, shown: &str) -> Vec<SearchEntry> {
        self.groups
            .iter()
            .flat_map(|g| {
                g.commands.iter().map(move |c| SearchEntry {
                    text: c.text.clone(),
                    url: format!("e1cib/command/{}", c.name_rus),
                    section: shown.to_owned(),
                    group: (g.cat != "navigator").then(|| g.text.clone()),
                })
            })
            .collect()
    }

    pub fn panels_xml(&self) -> String {
        self.groups.iter().map(|g| g.xml("")).collect()
    }

    pub fn commands_xml(&self, category: &str) -> Option<String> {
        let include = |cat: &str| match category {
            "1" => cat == "navigator",
            "4" => cat == "panel",
            "5" => cat == "navigator" || cat == "panel",
            _ => false,
        };
        let body: String = self
            .groups
            .iter()
            .filter(|g| include(g.cat))
            .map(|g| g.xml("cmi:"))
            .collect();
        (!body.is_empty()).then(|| {
            format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:cmi=\"http://v8.1c.ru/8.2/managed-application/cmi\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{body}</response>"
            )
        })
    }
}

fn kind_word(kind: MdKind) -> Option<&'static str> {
    if let Some((_, ru)) = list_words(kind) {
        return Some(ru);
    }
    Some(match kind {
        MdKind::DataProcessor => "Обработка",
        MdKind::Report => "Отчет",
        _ => return None,
    })
}

fn common_form_open(
    ix: &Index<'_>,
    r: &CmdRef,
    lang: &str,
    optional: &HashSet<String>,
) -> Option<Result<RootCommand, Refusal>> {
    let o = ix
        .by_id
        .get(&r.id)
        .filter(|o| o.kind == MdKind::CommonForm)?;
    let full = format!("CommonForm.{}", o.name);
    if text(o.prop("FormType")) == Some("Ordinary")
        || matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false)))
    {
        return Some(Err(Refusal(format!("{full} has no command Открыть"))));
    }
    let extended = local_prop(o, "ExtendedPresentation", lang);
    let synonym = local(&o.synonym, lang);
    let shown = extended
        .clone()
        .or_else(|| synonym.clone())
        .unwrap_or_else(|| o.name.clone());
    let tooltip = explanation(o, lang)
        .or(extended)
        .or(synonym)
        .unwrap_or_else(|| o.name.clone());
    Some(Ok(RootCommand {
        id: format!("100:{}", o.id),
        name_int: format!("{full}.Open"),
        name_rus: format!("ОбщаяФорма.{}.Открыть", o.name),
        md: o.name.clone(),
        text: shown,
        tooltip: Some(tooltip),
        option_objects: optional
            .contains(&full)
            .then(|| o.id.to_string())
            .into_iter()
            .collect(),
    }))
}

fn root_command(
    c: &Configuration,
    ix: &Index<'_>,
    r: &CmdRef,
    lang: &str,
    optional: &HashSet<String>,
) -> Result<RootCommand, Refusal> {
    let unknown = || {
        Refusal(format!(
            "the command {}:{} of the main section",
            r.index, r.id
        ))
    };
    if r.index == "100" {
        return common_form_open(ix, r, lang, optional).ok_or_else(unknown)?;
    }
    if r.index != "0" {
        return Err(unknown());
    }
    if let Some(o) = ix.by_id.get(&r.id) {
        let full = format!("{}.{}", o.kind.as_str(), o.name);
        let option_objects: Vec<String> = optional
            .contains(&full)
            .then(|| o.id.to_string())
            .into_iter()
            .collect();
        if let Some((en, ru)) = list_words(o.kind) {
            for p in ["ExtendedListPresentation", "ExtendedPresentation"] {
                if is_set(o.prop(p), lang) {
                    return Err(Refusal(format!("{p} of {full}")));
                }
            }
            if matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false))) {
                return Err(Refusal(format!("{full} without its standard commands")));
            }
            let shown = match o.prop("ListPresentation") {
                Some(Value::LStr(t)) => local(t, lang),
                _ => None,
            }
            .or_else(|| local(&o.synonym, lang))
            .unwrap_or_else(|| o.name.clone());
            let tooltip = explanation(o, lang).unwrap_or_else(|| shown.clone());
            return Ok(RootCommand {
                id: format!("0:{}", o.id),
                name_int: format!("{en}.{}.OpenList", o.name),
                name_rus: format!("{ru}.{}.ОткрытьСписок", o.name),
                md: o.name.clone(),
                text: shown,
                tooltip: Some(tooltip),
                option_objects,
            });
        }
        let open = match o.kind {
            MdKind::Report => Some(("Report", "Отчет")),
            MdKind::DataProcessor => Some(("DataProcessor", "Обработка")),
            _ => None,
        };
        if let Some((en, ru)) = open {
            if is_set(o.prop("ExtendedPresentation"), lang) {
                return Err(Refusal(format!("ExtendedPresentation of {full}")));
            }
            if matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false))) {
                return Err(Refusal(format!("{full} without its standard commands")));
            }
            let shown = local(&o.synonym, lang).unwrap_or_else(|| o.name.clone());
            let tooltip = explanation(o, lang).unwrap_or_else(|| shown.clone());
            return Ok(RootCommand {
                id: format!("0:{}", o.id),
                name_int: format!("{en}.{}.Open", o.name),
                name_rus: format!("{ru}.{}.Открыть", o.name),
                md: o.name.clone(),
                text: shown,
                tooltip: Some(tooltip),
                option_objects,
            });
        }
        if o.kind == MdKind::CommonCommand {
            let props: Vec<(&str, Option<&Value>)> =
                ["Picture", "CommandParameterType", "Shortcut"]
                    .into_iter()
                    .map(|p| (p, o.prop(p)))
                    .collect();
            let tooltip = match o.prop("ToolTip") {
                Some(Value::LStr(t)) => local(t, lang),
                _ => None,
            };
            return own_command(&full, &props, text(o.prop("Representation")), lang).map(|()| {
                RootCommand {
                    id: format!("0:{}", o.id),
                    name_int: format!("CommonCommand.{}", o.name),
                    name_rus: format!("ОбщаяКоманда.{}", o.name),
                    md: o.name.clone(),
                    text: local(&o.synonym, lang).unwrap_or_else(|| o.name.clone()),
                    tooltip,
                    option_objects,
                }
            });
        }
        return Err(Refusal(format!("{full} in the main section")));
    }
    for o in &c.objects {
        let Some(cmd) = o
            .children
            .iter()
            .find(|ch| ch.tag == md_model::ChildTag::Command && ch.id.to_string() == r.id)
        else {
            continue;
        };
        let owner = format!("{}.{}", o.kind.as_str(), o.name);
        let full = format!("{owner}.Command.{}", cmd.name);
        let option_objects: Vec<String> = [
            optional.contains(&owner).then(|| o.id.to_string()),
            optional.contains(&full).then(|| cmd.id.to_string()),
        ]
        .into_iter()
        .flatten()
        .collect();
        let ru = kind_word(o.kind).ok_or_else(|| Refusal(format!("{full} in the main section")))?;
        let props: Vec<(&str, Option<&Value>)> = ["Picture", "CommandParameterType", "Shortcut"]
            .into_iter()
            .map(|p| (p, cmd.prop(p)))
            .collect();
        own_command(&full, &props, text(cmd.prop("Representation")), lang)?;
        let tooltip = match cmd.prop("ToolTip") {
            Some(Value::LStr(t)) => local(t, lang),
            _ => None,
        };
        return Ok(RootCommand {
            id: format!("0:{}", cmd.id),
            name_int: full.clone(),
            name_rus: format!("{ru}.{}.Команда.{}", o.name, cmd.name),
            md: o.name.clone(),
            text: local(&cmd.synonym, lang).unwrap_or_else(|| cmd.name.clone()),
            tooltip,
            option_objects,
        });
    }
    Err(unknown())
}

fn own_command(
    full: &str,
    props: &[(&str, Option<&Value>)],
    representation: Option<&str>,
    lang: &str,
) -> Result<(), Refusal> {
    if let Some((p, _)) = props.iter().find(|(_, v)| is_set(*v, lang)) {
        return Err(Refusal(format!("{p} of {full}")));
    }
    match representation {
        None | Some("Auto") => Ok(()),
        Some(other) => Err(Refusal(format!("the representation {other} of {full}"))),
    }
}

fn panel_group(
    c: &Configuration,
    ix: &Index<'_>,
    id: &str,
    lang: &str,
) -> Result<PanelGroup, Refusal> {
    if let Some(group) = Group::of(id) {
        let (gid, text, picture, cat, order) = group.spec();
        return Ok(PanelGroup {
            id: gid.to_owned(),
            cat,
            order,
            text: texts::line(text, 0).to_owned(),
            tooltip: Some(texts::line(text, 1).to_owned()),
            picture: Some(picture),
            commands: Vec::new(),
        });
    }
    let Some(g) = ix.by_id.get(id).filter(|g| g.kind == MdKind::CommandGroup) else {
        return Err(Refusal(format!("the group {id} of the main section")));
    };
    let full = format!("CommandGroup.{}", g.name);
    let cat = match text(g.prop("Category")) {
        Some("ActionsPanel") => "panel",
        Some("NavigationPanel") => "navigator",
        other => {
            return Err(Refusal(format!(
                "the category {} of {full}",
                other.unwrap_or("(none)")
            )));
        }
    };
    own_command(
        &full,
        &[("Picture", g.prop("Picture"))],
        text(g.prop("Representation")),
        lang,
    )?;
    let tooltip = match g.prop("ToolTip") {
        Some(Value::LStr(t)) => local(t, lang),
        _ => None,
    };
    let idx = c
        .of_kind(MdKind::CommandGroup)
        .position(|cg| cg.id == g.id)
        .unwrap_or(0) as u32;
    Ok(PanelGroup {
        id: g.id.to_string(),
        cat,
        order: 1000 + idx,
        text: local(&g.synonym, lang).unwrap_or_else(|| g.name.clone()),
        tooltip,
        picture: None,
        commands: Vec::new(),
    })
}

fn text_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

fn optional_names(c: &Configuration) -> HashSet<String> {
    let mut out = HashSet::new();
    for option in c.of_kind(MdKind::FunctionalOption) {
        if let Some(Value::RefList(refs)) = option.prop("Content") {
            out.extend(refs.iter().map(|r| r.name.clone()));
        }
    }
    out
}

pub(crate) fn main_section(
    c: &Configuration,
    lang: &str,
    ci: Option<&md_model::parts::CommandInterface>,
    access: &Access<'_>,
) -> Result<MainSection, Refusal> {
    let v85 = is_v85(c);
    let Some(ci) = ci else {
        return Ok(MainSection {
            groups: Vec::new(),
            is_v85: v85,
            lang: lang.to_owned(),
        });
    };
    let what = "the command interface of the main section (Ext/MainSectionCommandInterface.xml)";
    let s = settings(ci).ok_or_else(|| Refusal(format!("{what} in another form")))?;
    if !s.subsystems_order.is_empty() || !s.subsystems_visibility.is_empty() {
        return Err(Refusal(format!("the subsystems of {what}")));
    }
    let ix = Index::new(c);
    let optional = optional_names(c);
    let mut groups: Vec<PanelGroup> = Vec::new();
    let mut hidden: Vec<&CmdRef> = Vec::new();
    for (r, v) in &s.visibility {
        let kind = c
            .objects
            .iter()
            .find(|o| o.id.to_string().eq_ignore_ascii_case(&r.id))
            .map(|o| o.kind);
        if !access.visible(v) || !access.allows(&r.index, &r.id, kind) {
            hidden.push(r);
            continue;
        }
        let (_, group, manual) = s.placement.iter().find(|(p, _, _)| p == r).ok_or_else(|| {
            Refusal(format!(
                "the visible command {}:{} without its placement in {what}",
                r.index, r.id
            ))
        })?;
        if !manual {
            return Err(Refusal(format!(
                "the automatic placement of the command {}:{} in {what}",
                r.index, r.id
            )));
        }
        let command = root_command(c, &ix, r, lang, &optional)?;
        let at = match groups.iter().position(|g| &g.id == group) {
            Some(at) => at,
            None => {
                let g = panel_group(c, &ix, group, lang)?;
                if groups.iter().any(|x| x.cat == g.cat && x.order == g.order) {
                    return Err(Refusal(format!(
                        "two groups of the category {} and the order {} in {what}",
                        g.cat, g.order
                    )));
                }
                groups.push(g);
                groups.len() - 1
            }
        };
        if let Some(g) = groups.get_mut(at) {
            g.commands.push(command);
        }
    }
    for (r, _, _) in &s.placement {
        if !s.visibility.iter().any(|(v, _)| v == r) {
            return Err(Refusal(format!(
                "the placement of the command {}:{} it does not show in {what}",
                r.index, r.id
            )));
        }
    }
    for (group, r) in &s.order {
        if hidden.contains(&r) {
            continue;
        }
        let placed = s.placement.iter().any(|(p, g, _)| p == r && g == group);
        if !placed {
            return Err(Refusal(format!(
                "the order of the command {}:{} out of its group in {what}",
                r.index, r.id
            )));
        }
    }
    for g in &mut groups {
        let ordered: Vec<&CmdRef> = s
            .order
            .iter()
            .filter(|(group, r)| *group == g.id && !hidden.contains(&r))
            .map(|(_, r)| r)
            .collect();
        if g.commands.len() > 1 && ordered.is_empty() {
            let by_text = g.commands.windows(2).all(|w| match w {
                [a, b] => text_order(&a.text, &b.text) != std::cmp::Ordering::Greater,
                _ => true,
            });
            let placed: Vec<&CmdRef> = s
                .placement
                .iter()
                .filter(|(_, group, _)| *group == g.id)
                .map(|(r, _, _)| r)
                .collect();
            let shown: Vec<&CmdRef> = s
                .visibility
                .iter()
                .map(|(r, _)| r)
                .filter(|r| placed.contains(r))
                .collect();
            if !by_text || placed != shown {
                return Err(Refusal(format!(
                    "the commands of the group {} without an order in {what}",
                    g.text
                )));
            }
            continue;
        }
        if g.commands.len() > 1 && ordered.len() != g.commands.len() {
            return Err(Refusal(format!(
                "the commands of the group {} not all ordered in {what}",
                g.text
            )));
        }
        if g.commands.len() > 1 {
            let mut sorted = Vec::new();
            for r in ordered {
                let id = format!("{}:{}", r.index, r.id);
                if let Some(at) = g.commands.iter().position(|x| x.id == id) {
                    sorted.push(g.commands.remove(at));
                }
            }
            g.commands = sorted;
        }
    }
    for g in &s.groups_order {
        if groups.iter().any(|x| &x.id == g) {
            continue;
        }
        let mut placed = s
            .placement
            .iter()
            .filter(|(_, group, _)| group == g)
            .peekable();
        if placed.peek().is_none() || !placed.all(|(r, _, _)| hidden.contains(&r)) {
            return Err(Refusal(format!(
                "the order of the group {g} without its commands in {what}"
            )));
        }
    }
    if v85 {
        if let Some(imp_idx) = groups
            .iter()
            .position(|g| g.id.eq_ignore_ascii_case(IMPORTANT_GROUP))
        {
            let imp = groups.remove(imp_idx);
            if !imp.commands.is_empty() {
                if let Some(ord) = groups
                    .iter_mut()
                    .find(|g| g.id.eq_ignore_ascii_case(NAVIGATOR_GROUP))
                {
                    let mut merged = imp.commands;
                    merged.append(&mut ord.commands);
                    ord.commands = merged;
                } else {
                    let (_, text, picture, cat, order) = Group::Navigator.spec();
                    groups.push(PanelGroup {
                        id: NAVIGATOR_GROUP.to_owned(),
                        cat,
                        order,
                        text: texts::line(text, 0).to_owned(),
                        tooltip: Some(texts::line(text, 1).to_owned()),
                        picture: Some(picture),
                        commands: imp.commands,
                    });
                }
            }
        }
        if let Some(ord) = groups
            .iter_mut()
            .find(|g| g.id.eq_ignore_ascii_case(NAVIGATOR_GROUP))
        {
            ord.text = root_section_text(lang).to_owned();
        }
    }
    groups.sort_by_key(|g| (g.cat != "navigator", g.order));
    Ok(MainSection {
        groups,
        is_v85: v85,
        lang: lang.to_owned(),
    })
}

#[derive(Clone, Debug)]
pub(crate) struct Shortcut {
    xml: String,
    options: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Shortcuts(Vec<Shortcut>);

impl Shortcuts {
    pub fn xml(&self, hidden: &HashSet<String>) -> String {
        let body: String = self
            .0
            .iter()
            .filter(|s| !s.options.iter().any(|o| hidden.contains(o)))
            .map(|s| s.xml.as_str())
            .collect();
        if body.is_empty() {
            "<commandsWithShortCuts xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\"/>"
                .to_owned()
        } else {
            format!(
                "<commandsWithShortCuts xmlns=\"http://v8.1c.ru/8.2/managed-application/cmi\">{body}</commandsWithShortCuts>"
            )
        }
    }

    pub fn hides(&self, hidden: &HashSet<String>) -> bool {
        self.0
            .iter()
            .any(|s| s.options.iter().any(|o| hidden.contains(o)))
    }

    pub fn option_objects(&self) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .flat_map(|s| s.options.iter().map(String::as_str))
    }
}

fn group_category(c: &Configuration, group: Option<&str>) -> Option<u32> {
    let group = group?;
    for (prefix, cat) in [
        ("NavigationPanel", 1),
        ("FormNavigationPanel", 2),
        ("ActionsPanel", 4),
        ("FormCommandBar", 8),
    ] {
        if group.starts_with(prefix) && !group.contains('.') {
            return Some(cat);
        }
    }
    let name = group.strip_prefix("CommandGroup.").unwrap_or(group);
    let g = c
        .of_kind(MdKind::CommandGroup)
        .find(|g| g.name == name || g.id.to_string().eq_ignore_ascii_case(name))?;
    match text(g.prop("Category")) {
        Some("NavigationPanel") => Some(1),
        Some("FormNavigationPanel") => Some(2),
        Some("ActionsPanel") => Some(4),
        Some("FormCommandBar") => Some(8),
        _ => None,
    }
}

fn shortcut_xml(text: &str) -> Option<String> {
    let (code, mods) = bsl_stdlib::shortcut::parse_text(text)?;
    Some(bsl_stdlib::shortcut::shortcut_xml("shortCut", code, mods))
}

type ShortcutSource<'c> = (
    brace::Guid,
    String,
    Option<&'c Value>,
    Option<&'c Value>,
    Option<&'c Value>,
);

pub(crate) fn shortcuts(
    c: &Configuration,
    lang: &str,
    access: &Access<'_>,
) -> Result<Shortcuts, Refusal> {
    fn walk<'c>(s: &'c MdObject, out: &mut Vec<&'c MdObject>) {
        if out.iter().any(|o| o.id == s.id) {
            return;
        }
        out.push(s);
        for n in &s.subsystems {
            walk(n, out);
        }
    }
    let mut subsystems = Vec::new();
    for s in c.of_kind(MdKind::Subsystem) {
        walk(s, &mut subsystems);
    }
    let optional = optional_names(c);
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for o in &c.objects {
        let full = format!("{}.{}", o.kind.as_str(), o.name);
        let mut list: Vec<ShortcutSource<'_>> = Vec::new();
        if o.kind == MdKind::CommonCommand {
            list.push((
                o.id,
                full.clone(),
                o.prop("Shortcut"),
                o.prop("CommandParameterType"),
                o.prop("Group"),
            ));
        } else {
            for cmd in o.commands() {
                list.push((
                    cmd.id,
                    format!("{full}.Command.{}", cmd.name),
                    cmd.prop("Shortcut"),
                    cmd.prop("CommandParameterType"),
                    cmd.prop("Group"),
                ));
            }
        }
        for (id, name, shortcut, parameter, group) in list {
            if !is_set(shortcut, lang) || is_set(parameter, lang) {
                continue;
            }
            let key = format!("0:{id}");
            if !seen.insert(key.clone()) || !(access.has)(&id.to_string(), "View") {
                continue;
            }
            let text_of = text(shortcut).unwrap_or_default();
            let short = shortcut_xml(text_of)
                .ok_or_else(|| Refusal(format!("the shortcut {text_of} of {name}")))?;
            let mut fragments = String::new();
            match group_category(c, text(group)) {
                Some(cat @ (1 | 4)) => {
                    let mut holders: Vec<String> = subsystems
                        .iter()
                        .filter(|s| {
                            matches!(s.prop("Content"), Some(Value::RefList(r))
                                if r.iter().any(|x| x.id == Some(o.id) || x.name == full))
                        })
                        .map(|s| s.id.to_string().to_ascii_lowercase())
                        .collect();
                    holders.sort();
                    holders.dedup();
                    if holders.is_empty() {
                        holders.push("00000000-0000-0000-0000-000000000000".to_owned());
                    }
                    for h in holders {
                        fragments.push_str(&format!(
                            "<fragments><subsystem>{h}</subsystem><panel>{cat}</panel></fragments>"
                        ));
                    }
                }
                Some(cat) => fragments.push_str(&format!(
                    "<fragments><subsystem>00000000-0000-0000-0000-000000000000</subsystem><panel>{cat}</panel></fragments>"
                )),
                None => {}
            }
            let mut options = Vec::new();
            if optional.contains(&full) {
                options.push(o.id.to_string());
            }
            if o.kind != MdKind::CommonCommand && optional.contains(&name) {
                options.push(id.to_string());
            }
            out.push(Shortcut {
                xml: format!("<info><commandId>{key}</commandId>{short}{fragments}</info>"),
                options,
            });
        }
    }
    Ok(Shortcuts(out))
}
