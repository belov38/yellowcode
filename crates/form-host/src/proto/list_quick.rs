use md_model::Configuration;

use super::composer_items as ci;
use super::dcs::Additional;
use super::query::{Opened, QueryError};
use super::xml::escape;

const USER_SETTINGS: &str = "e67e2953-cebe-4d97-bb93-12b17e6384f8";
const ROOT: &str = "КомпоновщикНастроекПользовательскиеНастройки";
const GROUP_CLASS: &str = "2883b55c-ecd7-431a-9da5-46fb5127d8ee";
const FIELD_CLASS: &str = "fd61cb9e-92dc-4c31-950a-c5105c637e71";

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ItemPresentations {
    index: usize,
    presentation: Option<String>,
    user_setting_presentation: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct ListUser {
    table: i32,
    added: Result<Vec<Additional>, String>,
    presentations: Vec<ItemPresentations>,
    created: Option<(Vec<i32>, String)>,
}

impl ListUser {
    fn new(table: i32) -> Self {
        Self {
            table,
            added: Ok(Vec::new()),
            presentations: Vec::new(),
            created: None,
        }
    }
}

pub(crate) fn note_sent(form: &crate::form::ServerFormObject, table: i32, body: &[u8]) {
    let Ok(text) = std::str::from_utf8(body) else {
        return;
    };
    let Ok(d) = xml_tree::parse(text.trim_start_matches('\u{feff}')) else {
        return;
    };
    let Some(list) = d.root_element().children().find(|c| {
        c.is_element()
            && c.tag_name().name() == "list"
            && c.attribute("ChangeState").is_some_and(|s| s != "0")
    }) else {
        return;
    };
    let Some(user) = list
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    else {
        return;
    };
    note_user(form, table, user);
}

pub(crate) fn note_changed(form: &crate::form::ServerFormObject, table: i32, v: roxmltree::Node) {
    let Some(list) = v.descendants().find(|n| {
        n.is_element()
            && n.tag_name().name() == "DynamicList"
            && n.attribute("ChangeState").is_some_and(|s| s != "0")
    }) else {
        return;
    };
    if let Some(user) = list
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    {
        note_user(form, table, user);
    }
}

pub(crate) fn note_variant(form: &crate::form::ServerFormObject, table: i32, wire: &str) {
    let text = format!("<w{}>{wire}</w>", super::rows::WIRE_ROOT_NS);
    let added = match xml_tree::parse(&text) {
        Ok(d) => match d
            .root_element()
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
        {
            Some(user) => {
                note_user(form, table, user);
                return;
            }
            None => Err("the user settings of a variant without userSettings".to_string()),
        },
        Err(e) => Err(format!("the user settings of a variant: {e}")),
    };
    set_added(form, table, added, Vec::new());
}

pub(crate) fn shows(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form: &crate::form::ServerFormObject,
    form_id: &str,
    l: &ListOf<'_>,
    wire: &str,
) -> Option<bool> {
    note_variant(form, l.table, wire);
    let built = rebuild(cfg, ex, form, form_id, None, l, false);
    form.list_user().retain(|u| u.table != l.table);
    built
        .ok()
        .map(|made| made.is_some_and(|m| !m.elchs.is_empty()))
}

fn note_user(form: &crate::form::ServerFormObject, table: i32, user: roxmltree::Node) {
    let added = super::dcs::additional_items(user).map_err(|e| match e {
        QueryError::Unobserved(w) => w,
        e => format!("{e:?}"),
    });
    let presentations = extract_presentations(user);
    set_added(form, table, added, presentations);
}

fn set_added(
    form: &crate::form::ServerFormObject,
    table: i32,
    added: Result<Vec<Additional>, String>,
    presentations: Vec<ItemPresentations>,
) {
    let mut all = form.list_user();
    match all.iter_mut().find(|u| u.table == table) {
        Some(u) => {
            u.added = added;
            u.presentations = presentations;
        }
        None => {
            let mut u = ListUser::new(table);
            u.added = added;
            u.presentations = presentations;
            all.push(u);
        }
    }
}

fn extract_presentations(user: roxmltree::Node) -> Vec<ItemPresentations> {
    fn kind_of<'a>(n: roxmltree::Node<'a, 'a>) -> &'a str {
        const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
        n.attribute((NS_XSI, "type"))
            .map(|t| t.rsplit(':').next().unwrap_or(t))
            .unwrap_or("")
    }
    let tops: Vec<_> = user.children().filter(|c| c.is_element()).collect();
    let mut out = Vec::new();
    let mut idx = tops.len();
    for top in &tops {
        if kind_of(*top) != "Filter" {
            continue;
        }
        for item in top
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "item")
        {
            if kind_of(item) != "FilterItemComparison" {
                continue;
            }
            let has_uid = item
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "userSettingID")
                .and_then(|c| c.text())
                .is_some_and(|s| !s.trim().is_empty());
            if !has_uid {
                continue;
            }
            let presentation = child_string_value(item, "presentation");
            let user_setting_presentation = child_string_value(item, "userSettingPresentation");
            out.push(ItemPresentations {
                index: idx,
                presentation,
                user_setting_presentation,
            });
            idx += 1;
        }
    }
    out
}

pub(crate) fn child_string_value(parent: roxmltree::Node, tag: &str) -> Option<String> {
    const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let node = parent
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == tag)?;
    let is_local = node
        .attribute((NS_XSI, "type"))
        .is_some_and(|t| t.rsplit(':').next() == Some("LocalStringType"))
        || node
            .children()
            .any(|c| c.is_element() && c.tag_name().name() == "item");
    let s = if is_local {
        let mut ru: Option<&str> = None;
        for it in node
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "item")
        {
            let lang = it
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "lang")
                .and_then(|c| c.text())
                .map(str::trim);
            if lang.is_some_and(|l| l.eq_ignore_ascii_case("ru")) {
                ru = it
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "content")
                    .and_then(|c| c.text());
                break;
            }
        }
        ru.unwrap_or("")
    } else {
        node.text().unwrap_or("")
    };
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QuickItemKind {
    FilterComparison { comparison: String, choice: String },
    CheckBoxOnly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuickItemSpec {
    pub(crate) index: usize,
    pub(crate) title: String,
    pub(crate) kind: QuickItemKind,
}

#[derive(Clone, Debug)]
pub(crate) struct QuickBuildOpts<'a> {
    pub(crate) group_id: i32,
    pub(crate) attr_id: i32,
    pub(crate) attr_name: &'a str,
    pub(crate) first_id: i32,
    pub(crate) v85: bool,
    pub(crate) compat_code: u32,
    pub(crate) screen_width: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuickBuilt {
    pub(crate) elchs: String,
    pub(crate) deleted: Vec<i32>,
    pub(crate) next_id: i32,
}

pub(crate) fn build_quick_elchs(items: &[QuickItemSpec], opts: &QuickBuildOpts<'_>) -> QuickBuilt {
    let mut next = opts.first_id;
    let mut new_created = String::new();
    let mut deleted: Vec<i32> = Vec::new();
    let mut types = String::new();

    if items.is_empty() {
        return QuickBuilt {
            elchs: new_created,
            deleted,
            next_id: next,
        };
    }

    let columns = columns_of(items.len(), opts.v85, opts.screen_width);
    let in_columns = columns.len() > 1;
    let bhv = if opts.compat_code >= 80320 {
        " bhv=\"Usual\""
    } else {
        ""
    };
    let check_title_loc = if opts.v85 { "Right" } else { "Left" };
    let attr_upper = opts.attr_name.to_uppercase();

    if in_columns {
        new_created.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{}\"><lf:group><lf:usualData grouping=\"AlwaysHorizontal\"/></lf:group>\
</lf:elemcs>",
            opts.group_id
        ));
    }

    let mut rest = items;
    for (c, count) in columns.iter().enumerate() {
        let (here, after) = rest.split_at(*count);
        rest = after;
        let parent = if in_columns {
            let id = next;
            next += 2;
            new_created.push_str(&format!(
                "<lf:elemcs type=\"0\" id=\"{id}\" pid=\"{}\" aid=\"0\" name=\"{ROOT}Колонка{c}\">\
<lf:guid>{GROUP_CLASS}</lf:guid></lf:elemcs><lf:elemcs type=\"3\" id=\"{id}\"><lf:group org=\"AutoGenerated\" \
kind=\"UsualGroup\" verStretch=\"false\"><lf:title>Колонка {c}</lf:title><lf:usualData repres=\"None\"{bhv} \
showTitle=\"false\" united=\"false\" grouping=\"Vertical\"/></lf:group></lf:elemcs>",
                opts.group_id
            ));
            Some(id)
        } else {
            None
        };
        let parent_id = parent.unwrap_or(opts.group_id);
        for spec in here {
            match &spec.kind {
                QuickItemKind::CheckBoxOnly => {
                    let id = next;
                    next += 4;
                    let mut title_esc = String::new();
                    escape(&spec.title, &mut title_esc);
                    new_created.push_str(&format!(
                        "<lf:elemcs type=\"0\" id=\"{id}\" pid=\"{parent_id}\" aid=\"0\" \
name=\"{ROOT}Элемент{}Использование\"><lf:guid>{FIELD_CLASS}</lf:guid></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{id}\"><lf:field org=\"AutoGenerated\" kind=\"CheckBoxField\" \
titleLocation=\"{check_title_loc}\" clearEvents=\"true\">\
<lf:prop><lf:id>{}</lf:id><lf:id>-6</lf:id><lf:id>1</lf:id><lf:id>{}:{USER_SETTINGS}</lf:id><lf:id>10000</lf:id></lf:prop>\
<lf:propName>{attr_upper}.SETTINGSCOMPOSER.USERSETTINGS[{}].USE</lf:propName>\
<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp><lf:title>{title_esc}</lf:title><lf:checkData/></lf:field></lf:elemcs>",
                        spec.index, opts.attr_id, spec.index, spec.index
                    ));
                    types.push_str(&format!(
                        "<lf:elemcs type=\"3\" id=\"{id}\"><lf:field><lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>\
<lf:checkData/></lf:field></lf:elemcs>"
                    ));
                    deleted.push(id);
                }
                QuickItemKind::FilterComparison { comparison, choice } => {
                    let hidden = comparison_hidden(comparison, opts.v85);
                    let with_value = super::dcs::compared_with_value(comparison);
                    let nodes = if with_value && hidden {
                        ci::quick_filter_item()
                    } else {
                        ci::quick_filter_item_of(with_value, hidden)
                    };
                    let ids = QuickIds {
                        first: next,
                        root: parent_id.to_string(),
                        prefix: format!("{ROOT}Элемент{}", spec.index),
                        data_ids: vec![
                            opts.attr_id.to_string(),
                            "-6".into(),
                            "1".into(),
                            format!("{}:{USER_SETTINGS}", spec.index),
                        ],
                        data_name: format!(
                            "{attr_upper}.SETTINGSCOMPOSER.USERSETTINGS[{}]",
                            spec.index
                        ),
                        title: spec.title.clone(),
                        choice: choice.clone(),
                    };
                    let mut chunk = String::new();
                    ci::write_created(&mut chunk, &ids, &nodes);
                    if opts.compat_code < 80320 {
                        chunk = chunk.replace(" bhv=\"Usual\"", "");
                    }
                    if opts.v85 {
                        chunk = chunk.replace(
                            "kind=\"CheckBoxField\" titleLocation=\"Left\"",
                            "kind=\"CheckBoxField\" titleLocation=\"Right\"",
                        );
                    }
                    new_created.push_str(&chunk);
                    ci::write_types(&mut types, &ids, &nodes);
                    let mut groups = Vec::new();
                    for n in &nodes {
                        let id = next + i32::from(n.at.1);
                        match n.kind {
                            ci::Kind::Field(_) => deleted.push(id),
                            _ => groups.push(id),
                        }
                    }
                    deleted.extend(groups);
                    next += i32::from(ci::span(&nodes, ci::Phase::A));
                }
            }
        }
        deleted.extend(parent);
    }
    new_created.push_str(&types);
    QuickBuilt {
        elchs: new_created,
        deleted,
        next_id: next,
    }
}

struct QuickIds {
    first: i32,
    root: String,
    prefix: String,
    data_ids: Vec<String>,
    data_name: String,
    title: String,
    choice: String,
}

impl ci::Ids for QuickIds {
    fn id(&self, at: ci::At) -> String {
        (self.first + i32::from(at.1)).to_string()
    }
    fn root(&self) -> String {
        self.root.clone()
    }
    fn prefix(&self) -> &str {
        &self.prefix
    }
    fn data_ids(&self) -> &[String] {
        &self.data_ids
    }
    fn data_name(&self) -> &str {
        &self.data_name
    }
    fn item_title(&self) -> &str {
        &self.title
    }
    fn item_choice(&self) -> &str {
        &self.choice
    }
}

fn settings_group(form_text: &str, attr: &str) -> Option<(String, bool)> {
    let doc = xml_tree::parse(form_text).ok()?;
    let text = |n: roxmltree::Node, tag: &str| {
        n.children()
            .find(|c| c.tag_name().name() == tag)
            .and_then(|c| c.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let tbl = doc.descendants().find(|n| {
        n.is_element()
            && n.tag_name().name() == "Table"
            && text(*n, "DataPath").as_deref() == Some(attr)
    })?;
    let group = text(tbl, "UserSettingsGroup")?;
    let handled = tbl
        .children()
        .filter(|c| c.tag_name().name() == "Events")
        .flat_map(|e| e.children())
        .any(|e| {
            e.attribute("name")
                .is_some_and(|n| n.contains("UserSettingsFormItems"))
        });
    Some((group, handled))
}

pub(crate) fn update(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    o: &Opened,
    l: &super::rows::ListRef,
    standard: bool,
) -> Result<Option<super::report_form::UpdatedUserSettings>, QueryError> {
    let list = ListOf {
        table: l.table,
        form: l.form,
        attr: &l.attr,
        main: &l.main,
        quick_shown: l.quick.borrow().is_some(),
    };
    rebuild(
        cfg,
        ex,
        &o.form.form,
        &o.form_id,
        o.created_base,
        &list,
        standard,
    )
}

pub(crate) struct ListOf<'a> {
    pub(crate) table: i32,
    pub(crate) form: brace::Guid,
    pub(crate) attr: &'a str,
    pub(crate) main: &'a str,
    pub(crate) quick_shown: bool,
}

pub(crate) fn rebuild(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form: &crate::form::ServerFormObject,
    form_id: &str,
    created_base: Option<i32>,
    l: &ListOf<'_>,
    standard: bool,
) -> Result<Option<super::report_form::UpdatedUserSettings>, QueryError> {
    let mut all = form.list_user();
    let at = match all.iter().position(|u| u.table == l.table) {
        Some(at) => at,
        None => {
            all.push(ListUser::new(l.table));
            all.len() - 1
        }
    };
    let Some(st) = all.get_mut(at) else {
        return Ok(None);
    };
    if standard {
        st.added = Ok(Vec::new());
        st.presentations.clear();
    }
    let added = st.added.clone().map_err(unobserved)?;
    let presentations = st.presentations.clone();
    let mut quick = Vec::new();
    for a in &added {
        match a.view_mode.as_str() {
            "QuickAccess" => quick.push(a),
            "Normal" | "Inaccessible" => {}
            v => {
                return Err(unobserved(format!(
                    "a quick user setting of a list of the view mode {v}"
                )));
            }
        }
    }
    if quick.is_empty() && st.created.is_none() {
        return Ok(None);
    }
    let form_text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
    let Some((group_name, handled)) = settings_group(&form_text, l.attr) else {
        return Ok(None);
    };
    if handled {
        return Err(unobserved(
            "the quick user settings of a list whose table creates their items",
        ));
    }
    if !quick.is_empty() && l.quick_shown {
        return Err(unobserved(
            "quick user settings added to a list with filter items of its settings shown",
        ));
    }
    let v85 = super::session::window_interface(cfg) == "Версия8_5";
    let compat_code = super::session::compat_code(cfg);
    let desc = super::descr::form_desc(cfg, l.form).ok_or_else(|| {
        unobserved("the quick user settings of a list of a form without its description")
    })?;
    let group = desc.find(&group_name).ok_or_else(|| {
        unobserved(format!(
            "the group {group_name} of the user settings of a list"
        ))
    })?;
    if group.kind != form_model::ItemKind::UsualGroup {
        return Ok(None);
    }
    let attr_id = desc
        .attributes
        .iter()
        .find(|a| a.name == l.attr)
        .map(|a| a.id)
        .ok_or_else(|| unobserved(format!("the attribute {} of a list", l.attr)))?;
    let mut specs = Vec::new();
    if !quick.is_empty() {
        let t = super::dlist::main_table(cfg, l.main)?;
        for a in &quick {
            let (field_title, choice) = super::dcs::filter_field(cfg, &t, &a.left)?;
            let pres = presentations.iter().find(|p| p.index == a.index);
            let presentation = pres.and_then(|p| p.presentation.as_deref());
            let us_pres = pres.and_then(|p| p.user_setting_presentation.as_deref());
            let title = us_pres
                .or(presentation)
                .map(str::to_string)
                .unwrap_or(field_title);
            let kind = if presentation.is_some() {
                QuickItemKind::CheckBoxOnly
            } else {
                QuickItemKind::FilterComparison {
                    comparison: a.comparison.clone(),
                    choice: effective_choice(&choice, &a.comparison),
                }
            };
            specs.push(QuickItemSpec {
                index: a.index,
                title,
                kind,
            });
        }
    }
    let old = st.created.take();
    let mut elchs = String::new();
    if let Some((ids, _)) = &old {
        for id in ids {
            elchs.push_str(&format!("<lf:elemcs type=\"1\" id=\"{id}\"/>"));
        }
    }
    let mut new_created = String::new();
    if !specs.is_empty() {
        let first_id = created_base
            .or_else(|| super::elements::last_id(cfg, ex, form_id))
            .map(|l| l + 1)
            .ok_or_else(|| unobserved("the items of the form are not given"))?;
        let built = build_quick_elchs(
            &specs,
            &QuickBuildOpts {
                group_id: group.id,
                attr_id,
                attr_name: l.attr,
                first_id,
                v85,
                compat_code,
                screen_width: 0,
            },
        );
        new_created = built.elchs;
        st.created = Some((built.deleted, new_created.clone()));
    }
    elchs.push_str(&new_created);
    let old_created = old.map(|(_, c)| c).unwrap_or_default();
    Ok(Some(super::report_form::UpdatedUserSettings {
        elchs,
        items: Some((old_created, new_created)),
    }))
}

fn columns_of(n: usize, v85: bool, screen_width: u32) -> Vec<usize> {
    match n {
        0 => Vec::new(),
        1 => vec![1],
        n => {
            let cols = if v85 && screen_width > 1440 { 3 } else { 2 }.min(n);
            (0..cols)
                .map(|c| n / cols + usize::from(c < n % cols))
                .collect()
        }
    }
}

pub(crate) fn effective_choice(base: &str, comparison: &str) -> String {
    match base {
        "Items" => match comparison {
            "InHierarchy" | "NotInHierarchy" => "Folders".into(),
            "InListByHierarchy" | "NotInListByHierarchy" => "FoldersAndItems".into(),
            _ => "Items".into(),
        },
        "Folders" => "Folders".into(),
        "FoldersAndItems" => match comparison {
            "InHierarchy" | "NotInHierarchy" => "Folders".into(),
            _ => "FoldersAndItems".into(),
        },
        other => other.to_string(),
    }
}

fn comparison_hidden(c: &str, v85: bool) -> bool {
    match c {
        "Equal" | "Contains" => true,
        "InList" | "InListByHierarchy" | "InHierarchy" => v85,
        _ => false,
    }
}
