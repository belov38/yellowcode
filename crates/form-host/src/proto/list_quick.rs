use md_model::Configuration;

use super::composer_items as ci;
use super::dcs::Additional;
use super::query::{Opened, QueryError};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

#[derive(Clone, Debug)]
pub(crate) struct ListUser {
    table: i32,
    added: Result<Vec<Additional>, String>,
    created: Option<(Vec<i32>, String)>,
    in_columns: bool,
}

impl ListUser {
    fn new(table: i32) -> Self {
        Self {
            table,
            added: Ok(Vec::new()),
            created: None,
            in_columns: false,
        }
    }
}

pub(crate) fn note_sent(form: &crate::form::ServerFormObject, table: i32, body: &[u8]) {
    let Ok(text) = std::str::from_utf8(body) else {
        return;
    };
    let Ok(d) = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')) else {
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
    let added = match roxmltree::Document::parse(&text) {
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
    set_added(form, table, added);
}

fn note_user(form: &crate::form::ServerFormObject, table: i32, user: roxmltree::Node) {
    let added = super::dcs::additional_items(user).map_err(|e| match e {
        QueryError::Unobserved(w) => w,
        e => format!("{e:?}"),
    });
    set_added(form, table, added);
}

fn set_added(
    form: &crate::form::ServerFormObject,
    table: i32,
    added: Result<Vec<Additional>, String>,
) {
    let mut all = form.list_user();
    match all.iter_mut().find(|u| u.table == table) {
        Some(u) => u.added = added,
        None => {
            let mut u = ListUser::new(table);
            u.added = added;
            all.push(u);
        }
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
    let doc = roxmltree::Document::parse(form_text).ok()?;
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
    const USER_SETTINGS: &str = "e67e2953-cebe-4d97-bb93-12b17e6384f8";
    const ROOT: &str = "КомпоновщикНастроекПользовательскиеНастройки";
    const GROUP_CLASS: &str = "2883b55c-ecd7-431a-9da5-46fb5127d8ee";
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
    }
    let added = st.added.clone().map_err(unobserved)?;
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
    if quick.len() > 1 && v85 {
        return Err(unobserved(format!(
            "{} quick user settings of a list in the interface 8.5 (its columns by the width of the window)",
            quick.len()
        )));
    }
    if quick.len() == 1 && st.in_columns {
        return Err(unobserved(
            "a quick user setting of a list after its group stood in columns",
        ));
    }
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
    let mut shown = Vec::new();
    if !quick.is_empty() {
        let t = super::dlist::main_table(cfg, l.main)?;
        for a in &quick {
            let hidden = comparison_hidden(&a.comparison, v85)?;
            let (title, choice) = super::dcs::filter_field(cfg, &t, &a.left)?;
            shown.push((*a, hidden, title, choice));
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
    if !shown.is_empty() {
        let mut next = created_base
            .or_else(|| super::elements::last_id(cfg, ex, form_id))
            .map(|l| l + 1)
            .ok_or_else(|| unobserved("the items of the form are not given"))?;
        let columns = columns_of(shown.len());
        let in_columns = columns.len() > 1;
        if in_columns {
            new_created.push_str(&format!(
                "<lf:elemcs type=\"3\" id=\"{}\"><lf:group><lf:usualData grouping=\"AlwaysHorizontal\"/></lf:group>\
</lf:elemcs>",
                group.id
            ));
            st.in_columns = true;
        }
        let mut deleted: Vec<i32> = Vec::new();
        let mut types = String::new();
        let mut rest = &shown[..];
        for (c, count) in columns.iter().enumerate() {
            let (here, after) = rest.split_at(*count);
            rest = after;
            let parent = if in_columns {
                let id = next;
                next += 2;
                new_created.push_str(&format!(
                    "<lf:elemcs type=\"0\" id=\"{id}\" pid=\"{}\" aid=\"0\" name=\"{ROOT}Колонка{c}\">\
<lf:guid>{GROUP_CLASS}</lf:guid></lf:elemcs><lf:elemcs type=\"3\" id=\"{id}\"><lf:group org=\"AutoGenerated\" \
kind=\"UsualGroup\" verStretch=\"false\"><lf:title>Колонка {c}</lf:title><lf:usualData repres=\"None\" bhv=\"Usual\" \
showTitle=\"false\" united=\"false\" grouping=\"Vertical\"/></lf:group></lf:elemcs>",
                    group.id
                ));
                Some(id)
            } else {
                None
            };
            for (a, hidden, title, choice) in here {
                let nodes = ci::quick_filter_item_of(
                    super::dcs::compared_with_value(&a.comparison),
                    *hidden,
                );
                let ids = QuickIds {
                    first: next,
                    root: parent.unwrap_or(group.id).to_string(),
                    prefix: format!("{ROOT}Элемент{}", a.index),
                    data_ids: vec![
                        attr_id.to_string(),
                        "-6".into(),
                        "1".into(),
                        format!("{}:{USER_SETTINGS}", a.index),
                    ],
                    data_name: format!(
                        "{}.SETTINGSCOMPOSER.USERSETTINGS[{}]",
                        l.attr.to_uppercase(),
                        a.index
                    ),
                    title: title.clone(),
                    choice: choice.clone(),
                };
                ci::write_created(&mut new_created, &ids, &nodes);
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
            deleted.extend(parent);
        }
        new_created.push_str(&types);
        st.created = Some((deleted, new_created.clone()));
    }
    elchs.push_str(&new_created);
    let old_created = old.map(|(_, c)| c).unwrap_or_default();
    Ok(Some(super::report_form::UpdatedUserSettings {
        elchs,
        items: Some((old_created, new_created)),
    }))
}

fn columns_of(n: usize) -> Vec<usize> {
    match n {
        0 => Vec::new(),
        1 => vec![1],
        n => {
            let cols = 2;
            (0..cols)
                .map(|c| n / cols + usize::from(c < n % cols))
                .collect()
        }
    }
}

fn comparison_hidden(c: &str, v85: bool) -> Result<bool, QueryError> {
    match c {
        "Equal" | "Contains" => Ok(true),
        _ if v85 => Err(unobserved(format!(
            "a quick filter item of a list of the comparison {c} in the interface 8.5"
        ))),
        _ => Ok(false),
    }
}
