use appobj::Application;
use appobj::model::ObjKind;
use form_model::{FormDesc, Item, ItemKind};
use md_model::{Configuration, MdKind, SubKind};
use onec_client::{AttrValue, FormItem, FormView, Value};
use platform_catalog::messages::Lang;
use serde_json::{Map, Value as J, json};

use crate::FormSpec;

fn local_ru(l: &md_model::LocalString) -> Option<String> {
    l.0.iter()
        .find(|(lang, _)| lang == "ru")
        .or_else(|| l.0.first())
        .map(|(_, t)| t.clone())
        .filter(|t| !t.is_empty())
}

fn synonym_of(props: &[md_model::Prop]) -> Option<String> {
    props
        .iter()
        .find(|p| p.name == "Synonym")
        .and_then(|p| match &p.value {
            md_model::Value::LStr(l) => {
                l.0.iter()
                    .find(|(lang, _)| lang == "ru")
                    .or_else(|| l.0.first())
                    .map(|(_, t)| t.clone())
            }
            _ => None,
        })
}

pub(super) fn config_synonym(cfg: &Configuration) -> String {
    synonym_of(&cfg.props).unwrap_or_default()
}

fn form_name_of(cfg: &Configuration, id: brace::Guid) -> Option<String> {
    for o in &cfg.objects {
        if o.kind == MdKind::CommonForm && o.id == id {
            return Some(format!("ОбщаяФорма.{}", o.name));
        }
        if let Some(f) = o
            .forms
            .iter()
            .find(|f| f.kind == SubKind::Form && f.id == id)
        {
            let word = match o.kind {
                MdKind::SettingsStorage => "ХранилищеНастроек",
                k => ObjKind::of_md(k)?.name(Lang::Ru),
            };
            return Some(format!("{word}.{}.Форма.{}", o.name, f.name));
        }
    }
    None
}

pub(super) fn home_forms(cfg: &Configuration) -> Vec<String> {
    home_form_ids(cfg).into_iter().map(|(n, _)| n).collect()
}

pub(super) fn home_form_ids(cfg: &Configuration) -> Vec<(String, String)> {
    let Some(part) = cfg.parts.home_page.as_ref() else {
        return Vec::new();
    };
    let Some(list) = part.node.as_list() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut i = 2usize;
    for _ in 0..2 {
        let Some(n) = list
            .get(i)
            .and_then(|n| n.text())
            .and_then(|t| t.parse::<usize>().ok())
        else {
            break;
        };
        i += 1;
        for it in list.iter().skip(i).take(n) {
            let uuid = it.at(1).and_then(|x| x.at(1)).and_then(|x| x.text());
            if let Some((g, name)) = uuid
                .and_then(brace::Guid::parse)
                .and_then(|g| form_name_of(cfg, g).map(|n| (g, n)))
            {
                out.push((name, g.to_string()));
            }
        }
        i += n;
    }
    out
}

pub(super) fn home_tab_title_85(cfg: &Configuration) -> Option<String> {
    let (_, guid_str) = home_form_ids(cfg).into_iter().next()?;
    let id = brace::Guid::parse(&guid_str)?;
    if let Some(xml) = crate::proto::descr::form_xml_text(cfg, id)
        && let Ok(doc) = roxmltree::Document::parse(&xml)
    {
        let root = doc.root_element();
        let show_title = root
            .children()
            .find(|n| n.tag_name().name() == "ShowTitle")
            .and_then(|n| n.text())
            .map(str::trim);
        if show_title == Some("false") {
            return None;
        }
        if let Some(title_node) = root.children().find(|n| n.tag_name().name() == "Title") {
            let mut first = None;
            for item in title_node
                .children()
                .filter(|n| n.tag_name().name() == "item")
            {
                let lang = item
                    .children()
                    .find(|n| n.tag_name().name() == "lang")
                    .and_then(|n| n.text())
                    .map(str::trim);
                let content = item
                    .children()
                    .find(|n| n.tag_name().name() == "content")
                    .and_then(|n| n.text())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(text) = content {
                    if lang == Some("ru") {
                        return Some(text.to_string());
                    }
                    if first.is_none() {
                        first = Some(text.to_string());
                    }
                }
            }
            if let Some(text) = first {
                return Some(text);
            }
        }
    }
    for o in &cfg.objects {
        if o.kind == MdKind::CommonForm && o.id == id {
            return synonym_of(&o.props)
                .filter(|s| !s.is_empty())
                .or_else(|| Some(o.name.clone()));
        }
        if let Some(f) = o
            .forms
            .iter()
            .find(|f| f.kind == SubKind::Form && f.id == id)
        {
            return synonym_of(&o.props)
                .filter(|s| !s.is_empty())
                .or_else(|| synonym_of(&f.props).filter(|s| !s.is_empty()))
                .or_else(|| Some(o.name.clone()));
        }
    }
    None
}

fn kind_of(it: &FormItem) -> Option<(&'static str, &'static str)> {
    let kind = it.kind.as_deref().unwrap_or("");
    Some(match it.tag.as_str() {
        "field" => (
            "field",
            match kind {
                "InputField" => "Поле ввода",
                "LabelField" => "Поле надписи",
                "CheckBoxField" => "Поле флажка",
                "PictureField" => "Поле картинки",
                "RadioButtonField" => "Поле переключателя",
                "SpreadSheetDocumentField" | "SpreadsheetDocumentField" => {
                    "Поле табличного документа"
                }
                "HTMLDocumentField" => "Поле HTML документа",
                "ChartField" => "Поле диаграммы",
                "CalendarField" => "Поле календаря",
                "PlannerField" => "Поле данных планировщика",
                "FormattedDocumentField" => "Поле форматированного документа",
                "ProgressBarField" => "Поле индикатора",
                "TextDocumentField" => "Поле текстового документа",
                "TrackBarField" => "Поле полосы регулирования",
                "GanttChartField" => "Поле диаграммы Ганта",
                "DendrogramField" => "Поле дендрограммы",
                "GraphicalSchemaField" => "Поле графической схемы",
                "GeographicalSchemaField" => "Поле географической схемы",
                "PeriodField" => "Поле периода",
                _ => return None,
            },
        ),
        "group" => (
            "group",
            match kind {
                "UsualGroup" => "Обычная группа",
                "Pages" => "Страницы",
                "Page" => "Страница",
                "ColumnGroup" => "Группа колонок",
                "ButtonGroup" => "Группа кнопок",
                "CommandBar" | "AutoCommandBar" => "Командная панель",
                "Popup" => "Подменю",
                "ContextMenu" => "Контекстное меню",
                _ => return None,
            },
        ),
        "autoCommandBar" => ("group", "Командная панель"),
        "contextMenu" | "contextMenuRef" => ("group", "Контекстное меню"),
        "table" => ("table", ""),
        "button" => (
            "button",
            match kind {
                "CommandBarButton" => "Кнопка командной панели",
                "CommandBarHyperlink" => "Гиперссылка командной панели",
                "Hyperlink" => "Гиперссылка",
                "UsualButton" => "Обычная кнопка",
                _ => return None,
            },
        ),
        "decoration" => (
            "decoration",
            match kind {
                "Label" => "Надпись",
                "Picture" => "Картинка",
                _ => return None,
            },
        ),
        "extTooltip" => ("decoration", "Надпись"),
        "addition" => (
            "addition",
            match kind {
                "SearchStringRepresentation" => "Отображение строки поиска",
                "ViewStatusRepresentation" => "Отображение состояния просмотра",
                "SearchControl" => "Управление поиском",
                _ => return None,
            },
        ),
        "searchStringRepresentationRef" => ("addition", "Отображение строки поиска"),
        "viewStatusRepresentationRef" => ("addition", "Отображение состояния просмотра"),
        "searchControlRef" => ("addition", "Управление поиском"),
        _ => return None,
    })
}

fn tooltip_repres_shown(repres: Option<&str>) -> bool {
    matches!(
        repres,
        Some("Button" | "ShowAuto" | "ShowTop" | "ShowLeft" | "ShowBottom" | "ShowRight")
    )
}

fn normalize_tm_title(s: String) -> String {
    if !s.contains(['\n', '\r']) && !s.starts_with('\u{a0}') && !s.ends_with('\u{a0}') {
        return s;
    }
    s.replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
        .trim_matches('\u{a0}')
        .to_string()
}

fn ext_tooltip_text(it: &FormItem) -> String {
    let raw = match &it.title {
        Some(t) if it.title_formatted => formatted_text(t),
        Some(t) => t.clone(),
        None => String::new(),
    };
    normalize_tm_title(raw)
}

fn listed(it: &FormItem, items: &[FormItem], platform: bool) -> bool {
    if it.tag == "extTooltipRef" {
        return false;
    }
    if it
        .command
        .as_deref()
        .is_some_and(|c| c.ends_with(SEARCH_HISTORY))
    {
        return false;
    }
    if it.tag == "extTooltip" {
        if it.title.as_deref().is_none_or(str::is_empty) {
            return false;
        }
        let Some(p) = it.parent.and_then(|pid| items.iter().find(|x| x.id == pid)) else {
            return false;
        };
        let parent_allows = match p.tag.as_str() {
            "table"
            | "extTooltip"
            | "autoCommandBar"
            | "contextMenu"
            | "contextMenuRef"
            | "searchStringRepresentationRef"
            | "viewStatusRepresentationRef" => false,
            "group" => !matches!(
                p.kind.as_deref(),
                Some(
                    "AutoCommandBar"
                        | "Navigator"
                        | "SelectedItemsActionsPanel"
                        | "RowActionsPanel"
                )
            ),
            "addition" => p.kind.as_deref() == Some("SearchControl"),
            _ => true,
        };
        if !parent_allows {
            return false;
        }
        let parent_has_other_children = p.tag == "searchControlRef"
            || (p.tag == "addition" && p.kind.as_deref() == Some("SearchControl"))
            || items
                .iter()
                .any(|c| c.parent == Some(p.id) && !c.predefined)
            || items.iter().any(|c| {
                c.parent == Some(p.id)
                    && matches!(c.tag.as_str(), "contextMenu" | "contextMenuRef")
                    && items.iter().any(|x| x.parent == Some(c.id))
            });
        return tooltip_repres_shown(p.tooltip_repres.as_deref()) || parent_has_other_children;
    }
    if !it.predefined {
        return true;
    }
    let parent = it.parent.and_then(|p| items.iter().find(|x| x.id == p));
    if matches!(it.tag.as_str(), "contextMenu" | "contextMenuRef")
        && parent.is_some_and(|p| p.tag == "table")
        && !items.iter().any(|c| c.parent == Some(it.id))
    {
        return false;
    }
    if it.tag == "autoCommandBar"
        && parent.is_some_and(|p| p.tag == "table" && (p.created || platform))
        && !items.iter().any(|c| c.parent == Some(it.id))
    {
        return false;
    }
    parent.is_some_and(|p| p.tag == "table")
        || (matches!(it.tag.as_str(), "button" | "group") && in_search_control(it, items))
}

fn placed_nowhere(cx: &Cx<'_>, it: &FormItem) -> bool {
    if it.placed_nowhere {
        return true;
    }
    let Some(table) = it
        .parent
        .and_then(|p| cx.items.iter().find(|x| x.id == p))
        .filter(|p| p.tag == "table")
        .and_then(|p| cx.desc.and_then(|d| d.find(&p.name)))
    else {
        return false;
    };
    let props = &table.props;
    if it.tag == "autoCommandBar" && super::interface_85(cx.presenter.cfg) {
        return false;
    }
    let location = match it.tag.as_str() {
        "autoCommandBar" => props.command_bar_location,
        "searchStringRepresentationRef" => props.search_string_location,
        "viewStatusRepresentationRef" => props.view_status_location,
        "searchControlRef" => props.search_control_location,
        _ => return false,
    };
    location == Some(form_model::Location::None)
}

fn platform_common_command(cx: &Cx<'_>, it: &FormItem, d_item: Option<&Item>) -> bool {
    if d_item.is_some()
        || it.tag != "button"
        || it.org.as_deref() != Some("AutoGenerated")
        || it.plcm.as_deref() != Some("autoCmds")
    {
        return false;
    }
    let Some(id) = it.command.as_deref().and_then(|c| c.strip_prefix("0:")) else {
        return false;
    };
    let id = id.to_ascii_lowercase();
    cx.presenter
        .cfg
        .objects
        .iter()
        .any(|o| o.kind == MdKind::CommonCommand && o.id.to_string().to_ascii_lowercase() == id)
}

fn has_live_content(cx: &Cx<'_>, it: &FormItem) -> bool {
    if !it.visible || user_hidden_created(it) || off_layout(cx, it) {
        return false;
    }
    if matches!(it.kind.as_deref(), Some("UsualGroup" | "Pages" | "Page")) {
        let mut kids = cx
            .items
            .iter()
            .filter(|c| c.parent == Some(it.id) && !c.predefined)
            .peekable();
        if kids.peek().is_none() {
            if it.kind.as_deref() == Some("UsualGroup") {
                return false;
            }
            return !cx.view.layout.as_ref().is_some_and(|l| !l.shows(&it.name));
        }
        return kids.any(|c| has_live_content(cx, c));
    }
    true
}

fn emptied_group(cx: &Cx<'_>, it: &FormItem) -> bool {
    let kind = it.kind.as_deref();
    if !matches!(kind, Some("UsualGroup" | "Pages" | "Page")) {
        return false;
    }
    if kind == Some("UsualGroup") && cx.desc.and_then(|d| d.find(&it.name)).is_none() {
        return false;
    }
    if platform_form(cx) {
        return false;
    }
    let mut children = cx
        .items
        .iter()
        .filter(|c| c.parent == Some(it.id) && !c.predefined)
        .peekable();
    if children.peek().is_none() {
        return matches!(kind, Some("Pages" | "Page"))
            && cx.view.layout.as_ref().is_some_and(|l| !l.shows(&it.name));
    }
    !children.any(|c| has_live_content(cx, c))
}

fn empty_titled_group(cx: &Cx<'_>, it: &FormItem) -> bool {
    it.kind.as_deref() == Some("UsualGroup")
        && cx
            .desc
            .and_then(|d| d.find(&it.name))
            .is_some_and(|d| d.props.show_title != Some(false))
        && contentless(cx, it, 0)
}

fn contentless(cx: &Cx<'_>, it: &FormItem, depth: usize) -> bool {
    depth < 16
        && cx
            .items
            .iter()
            .filter(|c| c.parent == Some(it.id) && !c.predefined)
            .all(|c| {
                c.kind.as_deref() == Some("UsualGroup")
                    && cx.desc.and_then(|d| d.find(&c.name)).is_some_and(|d| {
                        d.props.show_title == Some(false) || d.props.title.is_none()
                    })
                    && contentless(cx, c, depth + 1)
            })
}

fn user_hidden(item: Option<&Item>) -> bool {
    item.is_some_and(|i| {
        i.props.user_visible_common == Some(false)
            && i.props.title.is_none()
            && matches!(
                i.kind,
                ItemKind::InputField
                    | ItemKind::LabelField
                    | ItemKind::CheckBoxField
                    | ItemKind::PictureField
                    | ItemKind::RadioButtonField
            )
    })
}

fn table_of<'a>(cx: &Cx<'a>, it: &FormItem) -> Option<(&'a FormItem, Option<&'a Item>)> {
    let mut cur = it.parent;
    while let Some(p) = cur.and_then(|id| cx.items.iter().find(|x| x.id == id)) {
        if p.tag == "table" {
            return Some((p, cx.desc.and_then(|d| d.find(&p.name))));
        }
        if let Some(t) = free_search_control_table(p, cx.items) {
            return Some((t, cx.desc.and_then(|d| d.find(&t.name))));
        }
        cur = p.parent;
    }
    None
}

fn free_search_control_table<'a>(p: &FormItem, items: &'a [FormItem]) -> Option<&'a FormItem> {
    if p.tag != "addition" || p.kind.as_deref() != Some("SearchControl") {
        return None;
    }
    let table = p.source?;
    items.iter().find(|x| x.id == table && x.tag == "table")
}

fn dynamic_list(cx: &Cx<'_>, table_item: Option<&FormItem>, table: Option<&Item>) -> bool {
    if let (Some(d), Some(path)) = (cx.desc, table.and_then(|t| t.props.data_path.as_deref())) {
        return d
            .attributes
            .iter()
            .any(|a| a.name == path && a.ty.types.iter().any(|t| t == "cfg:DynamicList"));
    }
    let Some(path) = table_item.and_then(|t| t.data_path.as_deref()) else {
        return false;
    };
    cx.view.attributes.iter().any(|a| {
        [
            a.attribute.field.name.as_deref(),
            a.attribute.field.name_ru.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|n| crate::names::same(n, path))
            && matches!(&a.value, AttrValue::Other(raw) if raw.contains("dl:SettingsComposer"))
    })
}

fn value_tree(cx: &Cx<'_>, table_item: Option<&FormItem>, table: Option<&Item>) -> bool {
    if let (Some(d), Some(path)) = (cx.desc, table.and_then(|t| t.props.data_path.as_deref())) {
        return d.attributes.iter().any(|a| {
            a.name == path
                && a.ty
                    .types
                    .iter()
                    .any(|t| t == "v8:ValueTree" || t.ends_with(":ValueTree"))
        });
    }
    let Some(path) = table_item.and_then(|t| t.data_path.as_deref()) else {
        return false;
    };
    cx.view.attributes.iter().any(|a| {
        [
            a.attribute.field.name.as_deref(),
            a.attribute.field.name_ru.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|n| crate::names::same(n, path))
            && matches!(&a.value, AttrValue::Other(raw) if raw.contains("ValueTree") || raw.contains("FormDataTree"))
    })
}

fn view_mode_target_active(cx: &Cx<'_>, target: Option<i64>) -> bool {
    let table_shown = |tbl: &FormItem| {
        tbl.visible
            && !in_hidden_group(cx, tbl)
            && !in_collapsed(cx, tbl)
            && shown_page(cx, tbl)
            && cx.view.layout.as_ref().is_none_or(|l| l.shows(&tbl.name))
    };
    match target {
        None => {
            let main_name = cx
                .view
                .attributes
                .iter()
                .find(|a| a.main)
                .and_then(|a| a.attribute.field.name.as_deref());
            let tbl = cx.items.iter().find(|i| {
                if i.tag != "table" {
                    return false;
                }
                let path = i.data_path.as_deref().or_else(|| {
                    cx.desc
                        .and_then(|d| d.find(&i.name))
                        .and_then(|d| d.props.data_path.as_deref())
                });
                main_name.is_some_and(|m| path.is_some_and(|p| crate::names::same(p, m)))
            });
            let Some(tbl) = tbl else {
                return false;
            };
            let d_tbl = cx.desc.and_then(|d| d.find(&tbl.name));
            dynamic_list(cx, Some(tbl), d_tbl) && table_shown(tbl)
        }
        Some(tid) => {
            let Some(tbl) = cx.items.iter().find(|i| i.id == tid && i.tag == "table") else {
                return false;
            };
            let d_tbl = cx.desc.and_then(|d| d.find(&tbl.name));
            (dynamic_list(cx, Some(tbl), d_tbl) || value_tree(cx, Some(tbl), d_tbl))
                && table_shown(tbl)
        }
    }
}

fn search_control_title(cx: &Cx<'_>, it: &FormItem) -> String {
    if cx
        .view
        .layout
        .as_ref()
        .is_some_and(|l| l.has_typed_elems() && !l.has_form_item(&it.name))
    {
        return String::new();
    }
    match table_of(cx, it) {
        Some((table_item, table))
            if !off_layout(cx, table_item) && dynamic_list(cx, Some(table_item), table) =>
        {
            "Управление поиском".to_string()
        }
        _ => String::new(),
    }
}

fn search_string_in_layout(cx: &Cx<'_>, it: &FormItem) -> bool {
    if cx.client || platform_form(cx) {
        return false;
    }
    let table_pair = table_of(cx, it);
    if table_pair.is_some_and(|(ti, _)| off_layout(cx, ti)) {
        return false;
    }
    if let Some(l) = cx.view.layout.as_ref().filter(|l| l.has_typed_elems()) {
        return l.has_form_item(&it.name);
    }
    let table = table_pair.and_then(|(_, t)| t);
    let movements = table
        .and_then(|t| t.props.data_path.as_deref())
        .is_some_and(|p| p.split('.').nth(1) == Some("RegisterRecords"));
    !movements
}

fn search_string_seen(cx: &Cx<'_>, it: &FormItem) -> bool {
    search_string_in_layout(cx, it)
        && it.visible
        && !in_hidden_group(cx, it)
        && !in_collapsed(cx, it)
        && table_of(cx, it).is_none_or(|(t, _)| t.visible)
}

const LIST_COMMAND_TITLES: &[(&str, &str)] = &[
    ("0f8d6d98-2f8b-405a-b8b3-0538e9d95da5", "Создать"),
    ("d82ca05c-2966-4d77-9a39-a1eea087bfa7", "Создать группу"),
    ("0ae4bea5-23be-42a7-b69e-97b11b29c453", "Скопировать"),
    ("b41f5bbc-ba5d-4888-8cd1-db246a371418", "Изменить"),
    (
        "a2f737a8-0114-4e86-a214-45e5c213fa65",
        "Пометить на удаление / Снять пометку",
    ),
    (
        "27bd521a-51c6-4fe7-846d-a98f988774b5",
        "Переместить в группу",
    ),
    (
        "0e9b637d-cf6e-4330-8a8f-cd44842e34bb",
        "Перейти на уровень выше",
    ),
    (
        "dc118d99-b351-4e30-9310-e864f2e53ec0",
        "Перейти на уровень ниже",
    ),
    (
        "714d44cc-63da-4431-b33a-428e398d2a08",
        "Найти по текущему значению",
    ),
    ("44ad3ec9-f3c2-4913-9224-5f9fb6418743", "Отменить поиск"),
    ("0e36114c-5b59-4005-9426-374a6c067e4a", "Получить ссылку..."),
    ("88078230-1f6b-415f-99e4-ad2ff73810cf", "Копировать"),
    ("7b683784-b474-441a-ba63-3d757bd0ffd4", "Искать везде"),
    ("8969c93a-23e5-4bef-941d-aaef315858d2", "Выбрать"),
    ("11761e12-cf32-4826-a175-b23213e3b229", "История изменений"),
    (
        "daa306cd-a78a-4e74-a14c-739daba624cb",
        "Установить период...",
    ),
    ("e3dd8850-fc3c-41b1-bbb3-7c66af082608", "Провести"),
    (
        "04ac7211-e74f-4776-9749-35a9282b1d52",
        "Отменить проведение",
    ),
    ("8d772f97-c0ef-47c0-9cb0-efea28c61341", "Удалить"),
];

const FORMATTED_DOCUMENT_TITLES: &[(&str, &str)] = &[
    ("ВырезатьВБуферОбмена", "Вырезать"),
    ("КопироватьВБуферОбмена", "Копировать"),
    ("ВставитьИзБуфераОбмена", "Вставить"),
    ("НайтиВезде", "Искать везде"),
    ("Отменить", "Отменить"),
    ("Вернуть", "Вернуть"),
    ("Шрифт1", "Шрифт"),
    ("УвеличитьРазмерШрифта", "Увеличить размер шрифта"),
    ("УменьшитьРазмерШрифта", "Уменьшить размер шрифта"),
    ("Полужирный", "Полужирный"),
    ("Наклонный", "Курсив"),
    ("Подчеркивание", "Подчеркивание"),
    ("Зачеркивание", "Перечеркивание"),
    ("ЦветФона", "Цвет фона"),
    ("ЦветТекста", "Цвет текста"),
    ("Гиперссылка", "Вставить гиперссылку"),
    ("Картинка", "Вставить картинку"),
    ("Символ", "Вставить символ"),
    ("МаркированныйСписок", "Маркированный список"),
    ("НумерованныйСписок", "Нумерованный список"),
    ("ВыровнятьВлево", "Влево"),
    ("ВыровнятьПоЦентру", "По центру"),
    ("ВыровнятьВправо", "Вправо"),
    ("ВыровнятьПоШирине", "По ширине"),
    ("УвеличитьОтступ", "Увеличить отступ"),
    ("УменьшитьОтступ", "Уменьшить отступ"),
    ("МеждустрочныйИнтервал", "Междустрочный интервал"),
];

fn formatted_document_checked(it: &FormItem) -> bool {
    it.tag == "button"
        && it
            .command
            .as_deref()
            .and_then(|c| c.split_once(':'))
            .and_then(|(_, u)| crate::proto::autoitems::formatted_document_command(u))
            == Some("ВыровнятьВлево")
}

fn spreadsheet_window(view: &FormView) -> bool {
    view.names.iter().any(|n| {
        matches!(
            n.as_str(),
            "SpreadsheetDocumentForm" | "SpreadsheetDocumentForm85"
        )
    })
}

fn formatted_document_title(it: &FormItem) -> Option<String> {
    if it.tag != "button" {
        return None;
    }
    let uuid = it.command.as_deref()?.split_once(':')?.1;
    let name = crate::proto::autoitems::formatted_document_command(uuid)?;
    FORMATTED_DOCUMENT_TITLES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| (*t).to_string())
}

const FIND: &str = "c0519548-2a9a-44de-a25e-faf01e089d4d";

const SEARCH_HISTORY: &str = "d96b0c03-b209-4d01-a3fc-17a14f873b64";

fn table_above(cx: &Cx<'_>, it: &FormItem) -> Option<i64> {
    let mut cur = it.parent;
    loop {
        let p = cx.items.iter().find(|x| Some(x.id) == cur)?;
        if p.tag == "table" {
            return Some(p.id);
        }
        cur = p.parent;
    }
}

fn searching_status(cx: &Cx<'_>, it: &FormItem) -> bool {
    it.tag == "viewStatusRepresentationRef"
        && it.visible
        && !in_hidden_group(cx, it)
        && !in_collapsed(cx, it)
        && cx
            .view
            .layout
            .as_ref()
            .is_none_or(|l| !l.has_typed_elems() || l.has_form_item(&it.name))
        && table_of(cx, it).is_some_and(|(t, _)| {
            t.visible
                && !off_layout(cx, t)
                && (cx.view.searching.contains(&t.id)
                    || t.period.as_ref().is_some_and(|p| !p.is_none()))
        })
}

fn view_status_dropped(cx: &Cx<'_>, it: &FormItem) -> bool {
    it.tag == "viewStatusRepresentationRef"
        && table_above(cx, it)
            .and_then(|t| cx.items.iter().find(|i| i.id == t))
            .is_some_and(|t| off_layout(cx, t))
}

fn search_history_title(cx: &Cx<'_>, it: &FormItem) -> Option<String> {
    if !it
        .command
        .as_deref()
        .is_some_and(|c| c.ends_with(SEARCH_HISTORY))
    {
        return None;
    }
    let table = table_above(cx, it)?;
    let raw = cx
        .view
        .searches
        .iter()
        .find(|(t, _)| *t == table)
        .map(|(_, s)| s.as_str())?;
    if let Some((col, val)) = raw.split_once(" - ")
        && let Some(pres) = cx.presenter.type_presentation(val)
    {
        let short = if pres.chars().count() > 20 {
            format!("{}…", pres.chars().take(20).collect::<String>())
        } else {
            pres
        };
        return Some(format!("{col} - {short}"));
    }
    Some(raw.to_string())
}

fn list_command_title(cx: &Cx<'_>, it: &FormItem) -> Option<String> {
    if it.tag != "button" || !(in_context_menu(it, cx.items) || in_search_control(it, cx.items)) {
        return None;
    }
    let (table_item, table) = table_of(cx, it)?;
    if !dynamic_list(cx, Some(table_item), table) {
        return None;
    }
    let uuid = it.command.as_deref()?.split_once(':')?.1;
    if uuid == FIND {
        let nowhere = table
            .is_some_and(|t| t.props.search_string_location == Some(form_model::Location::None))
            && !form_text(cx.presenter.cfg, &russian_name(cx.view))
                .is_some_and(|text| free_search_string(&text, &table_item.name));
        return Some(
            if nowhere {
                "Найти..."
            } else {
                "Расширенный поиск"
            }
            .to_string(),
        );
    }
    if uuid == "b59f3c87-e213-4947-abae-9dbaffaef147"
        && let Some((_, doc_name)) = it.name.rsplit_once("СоздатьПоПараметру")
        && let Some(d) = cx
            .presenter
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::Document && o.name == doc_name)
    {
        return Some(local_ru(&d.synonym).unwrap_or_else(|| d.name.clone()));
    }
    LIST_COMMAND_TITLES
        .iter()
        .find(|(u, _)| *u == uuid)
        .map(|(_, t)| (*t).to_string())
}

fn free_search_string(text: &str, table: &str) -> bool {
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return false;
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "SearchStringAddition")
        .filter(|n| !n.ancestors().any(|a| a.tag_name().name() == "Table"))
        .any(|n| {
            n.children()
                .find(|c| c.is_element() && c.tag_name().name() == "AdditionSource")
                .and_then(|s| {
                    s.children()
                        .find(|c| c.is_element() && c.tag_name().name() == "Item")
                })
                .and_then(|i| i.text())
                .is_some_and(|t| t.trim() == table)
        })
}

fn in_context_menu(it: &FormItem, items: &[FormItem]) -> bool {
    let mut cur = it.parent;
    while let Some(p) = cur.and_then(|id| items.iter().find(|x| x.id == id)) {
        if matches!(p.tag.as_str(), "contextMenu" | "contextMenuRef") {
            return p
                .parent
                .and_then(|t| items.iter().find(|x| x.id == t))
                .is_some_and(|t| t.tag == "table");
        }
        if p.tag != "group" {
            return false;
        }
        cur = p.parent;
    }
    false
}

fn search_control_of<'a>(it: &FormItem, items: &'a [FormItem]) -> Option<&'a FormItem> {
    let mut cur = it.parent;
    while let Some(p) = cur.and_then(|id| items.iter().find(|x| x.id == id)) {
        if p.tag == "searchControlRef" || free_search_control_table(p, items).is_some() {
            return Some(p);
        }
        if p.tag != "group" || !(p.predefined || p.created) {
            return None;
        }
        cur = p.parent;
    }
    None
}

fn in_search_control(it: &FormItem, items: &[FormItem]) -> bool {
    search_control_of(it, items).is_some()
}

fn path_synonym(
    cfg: &Configuration,
    owner: Option<&md_model::MdObject>,
    path: &str,
) -> Option<String> {
    let owner = owner?;
    let mut steps = path.split('.');
    let _main = steps.next()?;
    let rest: Vec<&str> = path.split('.').skip(1).collect();
    if let [one] = rest.as_slice() {
        if owner.kind == MdKind::DocumentJournal && *one == "Type" {
            return Some("Тип документа".to_string());
        }
        if let Some(syn) = standard_synonym(owner, one) {
            return Some(syn);
        }
    }
    let mut children = &owner.children;
    let mut last = None;
    let steps: Vec<&str> = steps.collect();
    for (i, s) in steps.iter().enumerate() {
        let found = children.iter().find(|c| c.name == *s).or_else(|| {
            referenced(cfg, last?)?
                .children
                .iter()
                .find(|c| c.tag == md_model::ChildTag::Attribute && c.name == *s)
        });
        let Some(c) = found else {
            let column = s.strip_prefix("Total").filter(|_| i + 1 == steps.len())?;
            let c = children.iter().find(|c| c.name == column)?;
            return Some(format!(
                "{} (итог)",
                local_ru(&c.synonym).unwrap_or_else(|| c.name.clone())
            ));
        };
        last = Some(c);
        children = &c.children;
    }
    last.and_then(|c| local_ru(&c.synonym))
}

fn referenced<'c>(cfg: &'c Configuration, c: &md_model::Child) -> Option<&'c md_model::MdObject> {
    let md_model::Value::Type(t) = c.prop("Type")? else {
        return None;
    };
    let [r] = t.types.as_slice() else {
        return None;
    };
    let (word, name) = r.name.local.split_once('.')?;
    let kind = match word {
        "CatalogRef" => MdKind::Catalog,
        "DocumentRef" => MdKind::Document,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn constant_synonym(cfg: &Configuration, desc: &FormDesc, path: &str) -> Option<String> {
    let (attr, constant) = path.split_once('.')?;
    if constant.contains('.') {
        return None;
    }
    let a = desc.attributes.iter().find(|a| a.name == attr)?;
    if a.ty.types.len() != 1 || a.ty.types.first().map(String::as_str) != Some("cfg:ConstantsSet") {
        return None;
    }
    let c = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Constant && o.name == constant)?;
    Some(local_ru(&c.synonym).unwrap_or_else(|| c.name.clone()))
}

fn standard_synonym(owner: &md_model::MdObject, name: &str) -> Option<String> {
    match owner.prop("StandardAttributes")? {
        md_model::Value::StandardAttributes(l) => {
            let a = l.iter().find(|a| a.name == name)?;
            a.props
                .iter()
                .find(|p| p.name == "Synonym" || p.name.ends_with(":Synonym"))
                .and_then(|p| match &p.value {
                    md_model::Value::LStr(l) => local_ru(l),
                    md_model::Value::Xml(x) => xml_ru(x),
                    _ => None,
                })
        }
        md_model::Value::Xml(x) => {
            let a = x.children.iter().find(|c| {
                c.name.ends_with("StandardAttribute")
                    && c.attrs.iter().any(|(k, v)| k == "name" && v == name)
            })?;
            let syn = a.children.iter().find(|c| c.name.ends_with("Synonym"))?;
            xml_ru(syn)
        }
        _ => None,
    }
}

fn xml_ru(x: &md_model::XmlElem) -> Option<String> {
    x.children
        .iter()
        .filter(|i| i.name.ends_with("item"))
        .find(|i| {
            i.children
                .iter()
                .any(|c| c.name.ends_with("lang") && c.text.as_deref() == Some("ru"))
        })
        .and_then(|i| i.children.iter().find(|c| c.name.ends_with("content")))
        .and_then(|c| c.text.clone())
        .filter(|t| !t.is_empty())
}

fn command_title(cfg: &Configuration, cmd: &str) -> Option<String> {
    let parts: Vec<&str> = cmd.split('.').collect();
    let kind_of = |k: &str| -> Option<MdKind> {
        Some(match k {
            "Catalog" => MdKind::Catalog,
            "Document" => MdKind::Document,
            "DataProcessor" => MdKind::DataProcessor,
            "Report" => MdKind::Report,
            "InformationRegister" => MdKind::InformationRegister,
            "AccumulationRegister" => MdKind::AccumulationRegister,
            "DocumentJournal" => MdKind::DocumentJournal,
            "CommonCommand" => MdKind::CommonCommand,
            _ => return None,
        })
    };
    match parts.as_slice() {
        ["CommonCommand", name] => {
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::CommonCommand && o.name == *name)?;
            local_ru(&o.synonym)
        }
        [k, name, "StandardCommand", "Open"] => {
            let kind = kind_of(k)?;
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind && o.name == *name)?;
            local_ru(&o.synonym)
        }
        [k, name, "Command", c] => {
            let kind = kind_of(k)?;
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind && o.name == *name)?;
            o.children
                .iter()
                .find(|ch| ch.name == *c)
                .and_then(|ch| local_ru(&ch.synonym))
        }
        _ => None,
    }
}

const STANDARD_FIELDS: &[(&str, &str)] = &[
    ("LineNumber", "N"),
    ("RecordType", "Вид движения"),
    ("Active", "Активность"),
    ("Value", "Значение"),
    ("Check", "Пометка"),
    ("Presentation", "Представление"),
];

fn standard_field_title(desc: &FormDesc, path: &str) -> Option<String> {
    let steps: Vec<&str> = path.split('.').collect();
    let row = match steps.as_slice() {
        [attr, _] => desc.attributes.iter().any(|a| a.name == *attr && !a.main),
        [_, _, _, ..] => true,
        _ => false,
    };
    if !row {
        return None;
    }
    let last = steps.last()?;
    STANDARD_FIELDS
        .iter()
        .find(|(n, _)| n == last)
        .map(|(_, t)| (*t).to_string())
}

fn column_title(desc: &FormDesc, path: &str) -> Option<String> {
    let (attr, column) = path.split_once('.')?;
    let a = desc.attributes.iter().find(|a| a.name == attr && !a.main)?;
    let c = a.columns.iter().find(|c| c.name == column)?;
    Some(
        c.title
            .as_ref()
            .and_then(|t| t.any())
            .map_or_else(|| c.name.clone(), str::to_string),
    )
}

fn record_field_synonym(
    cfg: &Configuration,
    owner: Option<&md_model::MdObject>,
    path: &str,
) -> Option<String> {
    let [_, "RegisterRecords", register, field] = path.split('.').collect::<Vec<_>>()[..] else {
        return None;
    };
    let named = match owner?.prop("RegisterRecords")? {
        md_model::Value::RefList(l) => l
            .iter()
            .find(|r| r.name.rsplit_once('.').map(|(_, n)| n) == Some(register))?
            .name
            .clone(),
        _ => return None,
    };
    let kind = match named.split_once('.')?.0 {
        "AccumulationRegister" => MdKind::AccumulationRegister,
        "InformationRegister" => MdKind::InformationRegister,
        "AccountingRegister" => MdKind::AccountingRegister,
        "CalculationRegister" => MdKind::CalculationRegister,
        _ => return None,
    };
    let r = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == register)?;
    let c = r.children.iter().find(|c| c.name == field)?;
    Some(local_ru(&c.synonym).unwrap_or_else(|| c.name.clone()))
}

fn main_table_object<'c>(
    cfg: &'c Configuration,
    desc: &FormDesc,
    path: &str,
) -> Option<&'c md_model::MdObject> {
    let first = path.split('.').next()?;
    let mt = desc
        .attributes
        .iter()
        .find(|a| a.name == first)
        .and_then(|a| a.main_table.as_deref())?;
    let mut parts = mt.split('.');
    let kind_word = parts.next()?;
    let name = parts.next()?;
    let kind = ObjKind::from_word(kind_word)?.md_kind();
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn default_title_opt(
    cfg: &Configuration,
    desc: &FormDesc,
    owner: Option<&md_model::MdObject>,
    item: Option<&Item>,
) -> Option<String> {
    let item = item?;
    if let Some(t) = item.props.title.as_ref().and_then(|t| t.any()) {
        return Some(t.to_string());
    }
    match &item.kind {
        ItemKind::InputField
        | ItemKind::LabelField
        | ItemKind::CheckBoxField
        | ItemKind::PictureField
        | ItemKind::RadioButtonField
        | ItemKind::SpreadSheetDocumentField
        | ItemKind::Stub(_) => {
            let path = item.props.data_path.as_deref()?;
            if !path.contains('.') {
                return desc
                    .attributes
                    .iter()
                    .find(|a| a.name == path)
                    .and_then(|a| a.title.as_ref())
                    .and_then(|t| t.any())
                    .map(str::to_string);
            }
            standard_field_title(desc, path)
                .or_else(|| column_title(desc, path))
                .or_else(|| constant_synonym(cfg, desc, path))
                .or_else(|| record_field_synonym(cfg, owner, path))
                .or_else(|| path_synonym(cfg, main_table_object(cfg, desc, path).or(owner), path))
        }
        ItemKind::Button => {
            let cmd = item.props.command_name.as_deref().unwrap_or("");
            if let Some(c) = cmd.strip_prefix("Form.Command.")
                && let Some(c) = desc.commands.iter().find(|x| x.name == c)
                && let Some(t) = c.title.as_ref().and_then(|t| t.any())
            {
                return Some(t.to_string());
            }
            command_title(cfg, cmd)
                .or_else(|| sheet_command_title(desc, cmd))
                .or_else(|| item_command_title(cmd))
                .or_else(|| form_command_title(cmd))
        }
        ItemKind::Table => item
            .props
            .data_path
            .as_deref()
            .filter(|_| item.props.title_location == Some(form_model::TitleLocation::Top))
            .filter(|p| !p.contains('.'))
            .and_then(|p| desc.attributes.iter().find(|a| a.name == p))
            .and_then(|a| a.title.as_ref().and_then(|t| t.any()))
            .map(str::to_string),
        _ => None,
    }
}

const FORM_COMMANDS: &[(&str, &str)] = &[
    ("WriteAndClose", "Записать и закрыть"),
    ("Write", "Записать"),
    ("PostAndClose", "Провести и закрыть"),
    ("Post", "Провести"),
    ("UndoPosting", "Отменить проведение"),
    ("Reread", "Перечитать"),
    ("Copy", "Скопировать"),
    ("Delete", "Удалить"),
    ("ShowInList", "Показать в списке"),
    ("CustomizeForm", "Изменить форму..."),
    ("Help", "Справка"),
    ("Create", "Создать"),
    ("CreateFolder", "Создать группу"),
    ("Change", "Изменить"),
    ("Refresh", "Обновить"),
    ("Choose", "Выбрать"),
    ("GetURL", "Получить ссылку..."),
    ("ListSettings", "Настроить список..."),
    ("OutputList", "Вывести список..."),
    ("SaveValues", "Сохранить параметры..."),
    ("RestoreValues", "Восстановить параметры..."),
    ("ChangeHistory", "История изменений"),
    ("Cancel", "Отмена"),
];

fn form_command_title(cmd: &str) -> Option<String> {
    let id = cmd.strip_prefix("Form.StandardCommand.")?;
    FORM_COMMANDS
        .iter()
        .find(|(c, _)| *c == id)
        .map(|(_, t)| (*t).to_string())
}

fn item_command_title(cmd: &str) -> Option<String> {
    let c = cmd
        .strip_prefix("Form.Item.")?
        .split_once(".StandardCommand.")?
        .1;
    Some(
        match c {
            "Back" => "Назад",
            "Today" => "Сегодня",
            "Forward" => "Вперёд",
            "Delete" => "Удалить",
            "Refresh" => "Обновить",
            "OutputList" => "Вывести список...",
            _ => return None,
        }
        .to_string(),
    )
}

fn sheet_command_title(desc: &FormDesc, cmd: &str) -> Option<String> {
    let (item, c) = cmd
        .strip_prefix("Form.Item.")?
        .split_once(".StandardCommand.")?;
    if !matches!(desc.find(item)?.kind, ItemKind::SpreadSheetDocumentField) {
        return None;
    }
    Some(
        match c {
            "Print" => "Печать...",
            "PrintImmediately" => "Печать с текущими настройками",
            "Preview" => "Предварительный просмотр...",
            "PageSetup" => "Параметры страницы...",
            _ => return None,
        }
        .to_string(),
    )
}

fn date_text(xsd: &str) -> String {
    let (d, t) = xsd.split_once('T').unwrap_or((xsd, "00:00:00"));
    let dp: Vec<&str> = d.split('-').collect();
    let tp: Vec<&str> = t.split(':').collect();
    if dp.len() != 3 || tp.len() != 3 {
        return xsd.to_string();
    }
    let h = tp[0].trim_start_matches('0');
    let h = if h.is_empty() { "0" } else { h };
    format!("{}.{}.{} {}:{}:{}", dp[2], dp[1], dp[0], h, tp[1], tp[2])
}

fn date_only_text(xsd: &str) -> String {
    let d = xsd.split_once('T').map_or(xsd, |(d, _)| d);
    let dp: Vec<&str> = d.split('-').collect();
    if dp.len() != 3 {
        return xsd.to_string();
    }
    format!("{}.{}.{}", dp[2], dp[1], dp[0])
}

fn number_text(n: &str) -> String {
    let (neg, n) = n.strip_prefix('-').map_or((false, n), |r| (true, r));
    let (int, frac) = n.split_once('.').unwrap_or((n, ""));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    let frac = frac.trim_end_matches('0');
    if !frac.is_empty() {
        out.push(',');
        out.push_str(frac);
    }
    if neg { format!("-{out}") } else { out }
}

pub(super) struct Presenter<'a> {
    pub cfg: &'a Configuration,
    pub refs: Option<&'a onec_client::Presentations>,
}

impl Presenter<'_> {
    fn enum_text(&self, e: &onec_client::EnumRef) -> Option<String> {
        if e.is_empty() {
            return Some(String::new());
        }
        let local = e.type_name().local();
        let name = local.strip_prefix("EnumRef.")?;
        let o = self
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::Enum && o.name == name)?;
        let v = o.children.iter().find(|c| c.name == e.name())?;
        Some(local_ru(&v.synonym).unwrap_or_else(|| v.name.clone()))
    }

    fn type_presentation(&self, local: &str) -> Option<String> {
        let (prefix, name) = local.split_once('.')?;
        let kind = match prefix {
            "DocumentRef" => MdKind::Document,
            "CatalogRef" => MdKind::Catalog,
            "EnumRef" => MdKind::Enum,
            "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
            "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
            "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
            "BusinessProcessRef" => MdKind::BusinessProcess,
            "TaskRef" => MdKind::Task,
            "ExchangePlanRef" => MdKind::ExchangePlan,
            _ => return None,
        };
        let o = self.cfg.find(kind, name)?;
        if let Some(md_model::Value::LStr(l)) = o.prop("ObjectPresentation")
            && let Some(t) = local_ru(l)
        {
            return Some(t);
        }
        Some(local_ru(&o.synonym).unwrap_or_else(|| o.name.clone()))
    }

    fn type_descr_item_text(&self, item: &onec_client::dlist::TypeDescrItem) -> Option<String> {
        use onec_client::dlist::TypeDescrItem;
        match item {
            TypeDescrItem::String => Some("Строка".into()),
            TypeDescrItem::Number => Some("Число".into()),
            TypeDescrItem::Date => Some("Дата".into()),
            TypeDescrItem::Bool => Some("Булево".into()),
            TypeDescrItem::Ref(ty) => self.type_presentation(ty.local()),
        }
    }
}

fn value_text(p: &Presenter<'_>, v: &Value) -> Option<String> {
    Some(match v {
        Value::EnumRef(e) => return p.enum_text(e),
        Value::Ref(r) => match p.refs?.get(r)? {
            onec_client::Presentation::Valid(t) | onec_client::Presentation::NotFound(t) => {
                t.clone()
            }
            onec_client::Presentation::Empty => String::new(),
            _ => return None,
        },
        Value::Undefined | Value::Null => String::new(),
        Value::Bool(b) => if *b { "Да" } else { "Нет" }.to_string(),
        Value::Number(d) => number_text(&d.to_string()),
        Value::String(s) => s.clone(),
        Value::Date(d) => date_text(&d.to_string()),
        Value::ValueList(l) => {
            let items: Vec<(&Value, &str)> = l
                .items()
                .iter()
                .map(|i| (&i.value, i.presentation.as_str()))
                .collect();
            return list_items_text(p, !l.value_type.types.is_empty(), &items);
        }
        _ => return None,
    })
}

fn list_items_text(p: &Presenter<'_>, typed: bool, items: &[(&Value, &str)]) -> Option<String> {
    const SHOWN: usize = 10;
    const CUT: usize = 25;
    let mut texts = Vec::new();
    for (value, presentation) in items.iter().take(SHOWN) {
        if !presentation.is_empty() {
            texts.push((*presentation).to_string());
            continue;
        }
        let text = match value {
            Value::Number(d) if typed => match d.to_string().trim_start_matches('-') {
                n if n.trim_matches(|c| c == '0' || c == '.').is_empty() => String::new(),
                _ => return None,
            },
            Value::Date(d) if typed => {
                if d.to_string().starts_with("0001-01-01T00:00:00") {
                    String::new()
                } else {
                    return None;
                }
            }
            Value::Ref(r) if r.is_empty() => String::new(),
            _ => value_text(p, value)?,
        };
        if text.is_empty() && !matches!(value, Value::String(_)) {
            texts.push("<Пустое значение>".to_string());
        } else {
            texts.push(text);
        }
    }
    let long: Vec<usize> = (0..texts.len())
        .filter(|&i| texts[i].chars().count() > CUT)
        .collect();
    let mut shown = texts.clone();
    let mut n = CUT;
    loop {
        for &i in &long {
            let cut: String = texts[i].chars().take(n).collect();
            shown[i] = if n < texts[i].chars().count() {
                format!("{cut}...")
            } else {
                cut
            };
        }
        let clash = long.iter().any(|&i| {
            long.iter()
                .any(|&j| i != j && shown[i] == shown[j] && texts[i] != texts[j])
        });
        if !clash {
            break;
        }
        n += 1;
    }
    let mut out = shown.join("; ");
    if items.len() > SHOWN {
        out.push_str(";...");
    }
    Some(out)
}

fn raw_value(v: &AttrValue) -> Option<&str> {
    match v {
        AttrValue::Other(raw) | AttrValue::Cell(onec_client::Cell::Raw(raw)) => Some(raw),
        _ => None,
    }
}

fn list_refs(raw: &str) -> Option<Vec<onec_client::Ref>> {
    const CORE: &str = "http://v8.1c.ru/8.1/data/core";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let text = format!(
        "<r xmlns:v8=\"{CORE}\" xmlns:xsi=\"{XSI}\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{raw}</r>"
    );
    let doc = roxmltree::Document::parse(&text).ok()?;
    let v = doc.root_element().first_element_child()?;
    v.children().find(|n| n.has_tag_name((CORE, "valueType")))?;
    v.children()
        .filter(|n| n.has_tag_name((CORE, "item")))
        .map(|item| {
            let value = item.children().find(|n| n.has_tag_name((CORE, "value")))?;
            let ty = value.attribute((XSI, "type"))?;
            onec_client::object::parse_ref(&format!("{ty}({})", value.text()?)).ok()
        })
        .collect()
}

fn list_string_presentation(v: &AttrValue) -> Option<String> {
    let AttrValue::Cell(onec_client::Cell::Value(Value::ValueList(list))) = v else {
        return None;
    };
    match list.items() {
        [item] if matches!(item.value, Value::String(_)) && !item.presentation.is_empty() => {
            Some(item.presentation.clone())
        }
        _ => None,
    }
}

fn path_value<'v>(view: &'v FormView, path: &str) -> Option<&'v Value> {
    let mut steps = path.split('.');
    let first = steps.next()?;
    let a = view.attributes.iter().find(|a| {
        a.attribute
            .field
            .name
            .as_deref()
            .is_some_and(|n| crate::names::same(n, first))
    })?;
    let second = steps.next();
    match (&a.value, second) {
        (AttrValue::Cell(onec_client::Cell::Value(v)), None) => Some(v),
        (AttrValue::Object { fields, .. }, Some(f)) if steps.next().is_none() => fields
            .iter()
            .find(|(ff, _)| {
                [ff.name.as_deref(), ff.name_ru.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|n| crate::names::same(n, f))
            })
            .and_then(|(_, c)| match c {
                onec_client::Cell::Value(v) => Some(v),
                _ => None,
            }),
        _ => None,
    }
}

fn field_path<'a>(
    item: Option<&'a Item>,
    client: &'a FormItem,
    generated: bool,
) -> Option<&'a str> {
    match item {
        Some(i) => i.props.data_path.as_deref(),
        None if client.created || generated => client.data_path.as_deref(),
        None => None,
    }
}

fn formatted_field_text(
    view: &FormView,
    item: Option<&Item>,
    client: &FormItem,
    in_table: bool,
    generated: bool,
) -> J {
    if in_table {
        return J::Null;
    }
    let Some(path) = field_path(item, client, generated || view.has_ext_modules) else {
        return json!("");
    };
    let text = view
        .attributes
        .iter()
        .find(|a| a.attribute.field.name.as_deref() == Some(path))
        .and_then(|a| raw_value(&a.value))
        .and_then(fdom_text);
    match text {
        Some(t) => json!(t),
        None => json!(format!("<not known: {path}>")),
    }
}

fn fdom_text(raw: &str) -> Option<String> {
    const FDI: &str = "http://v8.1c.ru/8.2/data/formatted-document-internal";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    fn kind<'a>(n: &roxmltree::Node<'a, '_>) -> Option<&'a str> {
        n.attribute((XSI, "type"))
    }
    fn inline(n: roxmltree::Node<'_, '_>, out: &mut String) -> Option<()> {
        match kind(&n)? {
            "FDOMText" => {
                for c in n.children().filter(|c| c.is_element()) {
                    match c.tag_name().name() {
                        "textContent" => out.push_str(c.text().unwrap_or("")),
                        "styl" => {}
                        _ => return None,
                    }
                }
                Some(())
            }
            "FDOMFormattedBlock" => {
                for c in n.children().filter(|c| c.is_element()) {
                    match c.tag_name().name() {
                        "childNodes" => inline(c, out)?,
                        "styl" => {}
                        _ => return None,
                    }
                }
                Some(())
            }
            _ => None,
        }
    }
    let text = format!(
        "<r xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:xsi=\"{XSI}\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">{raw}</r>"
    );
    let doc = roxmltree::Document::parse(&text).ok()?;
    let document = doc
        .descendants()
        .find(|n| n.has_tag_name((FDI, "document")))?;
    let body = document
        .children()
        .find(|n| n.has_tag_name((FDI, "body")))?;
    let mut lines = Vec::new();
    for p in body.children().filter(|n| n.is_element()) {
        if !p.has_tag_name((FDI, "childNodes")) || kind(&p)? != "FDOMParagraph" {
            return None;
        }
        let nodes: Vec<_> = p
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() != "styl")
            .collect();
        if nodes.iter().any(|c| !c.has_tag_name((FDI, "childNodes"))) {
            return None;
        }
        let mut line = String::new();
        if let [one] = nodes.as_slice()
            && kind(one) == Some("FDOMBreak")
        {
            line.push('\n');
        } else {
            for c in nodes {
                inline(c, &mut line)?;
            }
        }
        lines.push(line);
    }
    Some(lines.join("\n"))
}

fn empty_ref_deref(view: &FormView, path: &str) -> bool {
    let mut steps = path.split('.');
    let Some(first) = steps.next() else {
        return false;
    };
    let Some(second) = steps.next() else {
        return false;
    };
    let Some(a) = view.attributes.iter().find(|a| {
        a.attribute
            .field
            .name
            .as_deref()
            .is_some_and(|n| crate::names::same(n, first))
    }) else {
        return false;
    };
    match &a.value {
        AttrValue::Cell(onec_client::Cell::Value(Value::Ref(r))) => r.is_empty(),
        AttrValue::Object { fields, .. } if steps.next().is_some() => fields
            .iter()
            .find(|(ff, _)| {
                [ff.name.as_deref(), ff.name_ru.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|n| crate::names::same(n, second))
            })
            .is_some_and(
                |(_, c)| matches!(c, onec_client::Cell::Value(Value::Ref(r)) if r.is_empty()),
            ),
        _ => false,
    }
}

fn parse_current_data_path(path: &str) -> Option<(&str, &str)> {
    let (p0, tail) = path.split_once('.')?;
    if !crate::names::same(p0, "Items") && !crate::names::same(p0, "Элементы") {
        return None;
    }
    let (table, tail) = tail.split_once('.')?;
    let (p2, rest) = tail.split_once('.')?;
    if table.is_empty()
        || rest.is_empty()
        || (!crate::names::same(p2, "CurrentData") && !crate::names::same(p2, "ТекущиеДанные"))
    {
        return None;
    }
    Some((table, rest))
}

fn current_data_cell_text(
    p: &Presenter<'_>,
    cell: &onec_client::formcall::RowCell,
) -> Option<String> {
    if cell.absent {
        return Some(String::new());
    }
    if let Some(info) = &cell.type_info {
        return match info {
            onec_client::dlist::CellTypeInfo::Type(ty) => p.type_presentation(ty.local()),
            onec_client::dlist::CellTypeInfo::TypeDescr(items) => items
                .iter()
                .map(|i| p.type_descr_item_text(i))
                .collect::<Option<Vec<_>>>()
                .map(|v| v.join(", ")),
        };
    }
    let Some(value) = cell.value.as_ref() else {
        return Some(cell.text.clone().unwrap_or_default());
    };
    match value {
        Value::Ref(_) if cell.text.is_some() => cell.text.clone(),
        v => value_text(p, v),
    }
}

fn current_data_valuelist_text(
    cx: &Cx<'_>,
    table: &FormItem,
    rest: &str,
) -> Option<Option<String>> {
    let path = table.data_path.as_deref()?;
    let (head, sub) = match path.split_once('.') {
        Some((h, r)) => (h, Some(r)),
        None => (path, None),
    };
    let named = |f: &onec_client::FormField, n: &str| {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|x| crate::names::same(x, n))
    };
    let attr = cx
        .view
        .attributes
        .iter()
        .find(|a| named(&a.attribute.field, head))?;
    let cell = match (&attr.value, sub) {
        (AttrValue::Cell(c), None) => c,
        (AttrValue::Object { fields, .. }, Some(f)) => &fields.iter().find(|(x, _)| named(x, f))?.1,
        _ => return None,
    };
    let onec_client::Cell::Value(Value::ValueList(list)) = cell else {
        return None;
    };
    let Some(tv) = cx.view.current.as_ref().and_then(|c| {
        c.tables
            .iter()
            .find(|t| crate::names::same(&t.table, &table.name))
    }) else {
        return Some(Some(String::new()));
    };
    let Some(Value::Number(d)) = tv.row.as_ref() else {
        return Some(Some(String::new()));
    };
    let Some(id) = d.to_string().parse::<u64>().ok() else {
        return Some(Some(String::new()));
    };
    let Some(item) = list.items().iter().find(|i| i.id() == id) else {
        return Some(Some(String::new()));
    };
    if let Some((first, _)) = rest.split_once('.') {
        if crate::names::same(first, "Value") || crate::names::same(first, "Значение") {
            return match &item.value {
                Value::Ref(r) if r.is_empty() => Some(Some(String::new())),
                Value::Undefined | Value::Null => Some(Some(String::new())),
                Value::Ref(_) => Some(None),
                _ => Some(Some(String::new())),
            };
        }
        return Some(Some(String::new()));
    }
    let out = if crate::names::same(rest, "Value") || crate::names::same(rest, "Значение") {
        value_text(&cx.presenter, &item.value)
    } else if crate::names::same(rest, "Presentation") || crate::names::same(rest, "Представление")
    {
        Some(item.presentation.clone())
    } else if crate::names::same(rest, "Check") || crate::names::same(rest, "Пометка") {
        Some(if item.check { "Да" } else { "Нет" }.to_string())
    } else {
        Some(String::new())
    };
    Some(out)
}

fn current_data_field_text(
    cx: &Cx<'_>,
    client: &FormItem,
    d_item: Option<&Item>,
    in_table: bool,
) -> Option<String> {
    if in_table {
        return None;
    }
    let path = field_path(d_item, client, cx.desc.is_none() || cx.view.has_ext_modules)?;
    let (table_name, rest) = parse_current_data_path(path)?;

    if !cx.client && client.kind.as_deref() == Some("LabelField") {
        let has_label_ctrl = client.visible
            && !in_hidden_group(cx, client)
            && !in_collapsed(cx, client)
            && shown_page(cx, client)
            && cx
                .view
                .layout
                .as_ref()
                .is_none_or(|l| l.shows(&client.name));
        if has_label_ctrl {
            return Some(String::new());
        }
    }

    let Some(tbl) = cx
        .items
        .iter()
        .find(|i| i.tag == "table" && crate::names::same(&i.name, table_name))
    else {
        return Some(String::new());
    };
    let table_live = tbl.visible
        && !in_hidden_group(cx, tbl)
        && !in_collapsed(cx, tbl)
        && shown_page(cx, tbl)
        && cx.view.layout.as_ref().is_none_or(|l| l.shows(&tbl.name));
    if !table_live {
        return Some(String::new());
    }

    if let Some(vl) = current_data_valuelist_text(cx, tbl, rest) {
        return vl;
    }

    let Some(tv) = cx.view.current.as_ref().and_then(|c| {
        c.tables
            .iter()
            .find(|t| crate::names::same(&t.table, &tbl.name))
    }) else {
        return Some(String::new());
    };
    if tv.row == Some(Value::Undefined) || tv.cells.is_empty() {
        return Some(String::new());
    }

    if let Some(cell) = tv
        .cells
        .iter()
        .find(|c| crate::names::same(&c.ru, rest) || crate::names::same(&c.en, rest))
    {
        return current_data_cell_text(&cx.presenter, cell);
    }

    if let Some((first, _)) = rest.split_once('.') {
        let d_tbl = cx.desc.and_then(|d| d.find(&tbl.name));
        if dynamic_list(cx, Some(tbl), d_tbl) {
            return Some(String::new());
        }
        let Some(base_cell) = tv
            .cells
            .iter()
            .find(|c| crate::names::same(&c.ru, first) || crate::names::same(&c.en, first))
        else {
            return Some(String::new());
        };
        return match base_cell.value.as_ref() {
            None | Some(Value::Undefined | Value::Null) => Some(String::new()),
            Some(Value::Ref(r)) if r.is_empty() => Some(String::new()),
            Some(Value::Ref(_)) => None,
            _ => Some(String::new()),
        };
    }

    Some(String::new())
}

fn field_text(
    p: &Presenter<'_>,
    view: &FormView,
    item: Option<&Item>,
    client: &FormItem,
    in_table: bool,
    generated: bool,
    today: (i64, u32, u32),
) -> J {
    if in_table {
        return J::Null;
    }
    let Some(path) = field_path(item, client, generated || view.has_ext_modules) else {
        return json!("");
    };
    match path_value(view, path).and_then(|v| value_text(p, v)) {
        Some(t) => json!(t),
        None if let Some(t) = list_text(p, view, path) => json!(t),
        None if let Some(t) = collection_text(view, path) => json!(t),
        None if let Some(t) = total_text(view, path) => json!(t),
        None if let Some(t) = formatted_value_text(view, path) => json!(t),
        None if sheet_attribute(view, path) => json!("ТабличныйДокумент"),
        None if client.kind.as_deref() == Some("ChartField") => json!("Диаграмма"),
        None if let Some(t) = type_description_text(p, view, path) => json!(t),
        None if let Some(t) = onec_client::user_setting_value(view, path)
            .filter(|v| matches!(v, Value::Ref(r) if !r.is_empty()))
            .and_then(|v| value_text(p, &v)) =>
        {
            json!(t)
        }
        None if let Some(t) = user_setting_text(view, path) => json!(t),
        None if let Some(t) = period_text(view, path, today) => json!(t),
        None if empty_ref_deref(view, path) => json!(""),
        None => match platform_value_text(view, path) {
            Some(t) => json!(t),
            None => json!(format!("<not known: {path}>")),
        },
    }
}

fn list_text(p: &Presenter<'_>, view: &FormView, path: &str) -> Option<String> {
    let a = view.attributes.iter().find(|a| {
        a.attribute
            .field
            .name
            .as_deref()
            .is_some_and(|n| crate::names::same(n, path))
    })?;
    if let Some(t) = list_string_presentation(&a.value) {
        return Some(t);
    }
    let (typed, items) = raw_list_items(raw_value(&a.value)?)?;
    let items: Vec<(&Value, &str)> = items.iter().map(|(v, t)| (v, t.as_str())).collect();
    list_items_text(p, typed, &items)
}

fn raw_list_items(raw: &str) -> Option<(bool, Vec<(Value, String)>)> {
    const CORE: &str = "http://v8.1c.ru/8.1/data/core";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let text = format!(
        "<r xmlns:v8=\"{CORE}\" xmlns:xsi=\"{XSI}\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{raw}</r>"
    );
    let doc = roxmltree::Document::parse(&text).ok()?;
    let v = doc.root_element().first_element_child()?;
    let value_type = v.children().find(|n| n.has_tag_name((CORE, "valueType")))?;
    let typed = value_type.children().any(|n| n.is_element());
    let items = v
        .children()
        .filter(|n| n.has_tag_name((CORE, "item")))
        .map(|item| {
            let value = item.children().find(|n| n.has_tag_name((CORE, "value")))?;
            let ty = value.attribute((XSI, "type"))?;
            let r = onec_client::object::parse_ref(&format!("{ty}({})", value.text()?)).ok()?;
            let presentation = item
                .children()
                .find(|n| n.has_tag_name((CORE, "presentation")))
                .and_then(|n| n.text())
                .unwrap_or("")
                .to_string();
            Some((Value::Ref(r), presentation))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((typed, items))
}

fn total_text(view: &FormView, path: &str) -> Option<String> {
    let [first, table, total] = path.split('.').collect::<Vec<_>>()[..] else {
        return None;
    };
    let column = total.strip_prefix("Total")?;
    let named = |f: &onec_client::FormField, name: &str| {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|n| crate::names::same(n, name))
    };
    let a = view.attributes.iter().find(|a| {
        a.main
            && a.attribute
                .field
                .name
                .as_deref()
                .is_some_and(|n| crate::names::same(n, first))
    })?;
    let AttrValue::Object { tables, .. } = &a.value else {
        return None;
    };
    let (_, columns, rows) = tables.iter().find(|(f, _, _)| named(f, table))?;
    let k = columns.iter().position(|c| named(c, column))?;
    let mut sum = bsl_prim::Number::from_i64(0);
    for row in rows {
        match row.get(k)? {
            onec_client::Cell::Value(Value::Number(d)) => {
                sum = sum.add(&bsl_prim::Number::parse(&d.to_string())?);
            }
            _ => return None,
        }
    }
    Some(number_text(&sum.to_string()))
}

fn collection_text(view: &FormView, path: &str) -> Option<String> {
    if !path.contains('.')
        && view.attributes.iter().any(|a| {
            matches!(a.value, AttrValue::Rows { .. })
                && a.attribute
                    .field
                    .name
                    .as_deref()
                    .is_some_and(|n| crate::names::same(n, path))
        })
    {
        return Some("ДанныеФормыКоллекция".to_string());
    }
    let (first, table) = path.split_once('.')?;
    if table.contains('.') {
        return None;
    }
    let a = view.attributes.iter().find(|a| {
        a.main
            && a.attribute
                .field
                .name
                .as_deref()
                .is_some_and(|n| crate::names::same(n, first))
    })?;
    let AttrValue::Object { tables, .. } = &a.value else {
        return None;
    };
    tables
        .iter()
        .any(|(f, _, _)| {
            [f.name.as_deref(), f.name_ru.as_deref()]
                .into_iter()
                .flatten()
                .any(|n| crate::names::same(n, table))
        })
        .then(|| "ДанныеФормыКоллекция".to_string())
}

fn formatted_value_text(view: &FormView, path: &str) -> Option<String> {
    let a = view
        .attributes
        .iter()
        .find(|a| a.attribute.field.name.as_deref() == Some(path))?;
    let raw = match &a.value {
        AttrValue::Other(raw) | AttrValue::Cell(onec_client::Cell::Raw(raw)) => raw,
        _ => return None,
    };
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let text = format!(
        "<r xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:xsi=\"{XSI}\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">{raw}</r>"
    );
    if let Ok(doc) = roxmltree::Document::parse(&text)
        && let Some(v) = doc.root_element().first_element_child()
    {
        let ty = v.attribute((XSI, "type"))?;
        return (ty.rsplit(':').next() == Some("FormattedString"))
            .then(|| formatted_text(v.text().unwrap_or("")));
    }
    is_formatted_type(&a.attribute.field.ty.ids).then(|| formatted_text(raw))
}

fn is_formatted_type(ids: &[String]) -> bool {
    let [id] = ids else {
        return false;
    };
    let c = platform_catalog::catalog();
    c.types().iter().any(|t| {
        t.name_en == "FormattedString"
            && t.guid.is_some_and(|g| {
                let h: String = g.iter().map(|b| format!("{b:02x}")).collect();
                format!(
                    "{}-{}-{}-{}-{}",
                    &h[0..8],
                    &h[8..12],
                    &h[12..16],
                    &h[16..20],
                    &h[20..32]
                )
                .eq_ignore_ascii_case(id)
            })
    })
}

fn formatted_text(markup: &str) -> String {
    let mut out = String::with_capacity(markup.len());
    let mut chars = markup.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                out.push('<');
            }
            '<' => {
                let mut tag = String::new();
                let mut depth = 1usize;
                for t in chars.by_ref() {
                    match t {
                        '<' => depth += 1,
                        '>' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    tag.push(t);
                }
                if tag.starts_with("img") {
                    out.push(' ');
                }
            }
            '>' if chars.peek() == Some(&'>') => {
                chars.next();
                out.push('>');
            }
            c => out.push(c),
        }
    }
    out
}

fn sheet_attribute(view: &FormView, path: &str) -> bool {
    view.attributes.iter().any(|a| {
        matches!(a.value, AttrValue::Sheet)
            && a.attribute
                .field
                .name
                .as_deref()
                .is_some_and(|n| crate::names::same(n, path))
    })
}

fn type_description_text(p: &Presenter<'_>, view: &FormView, path: &str) -> Option<String> {
    let named = |f: &onec_client::FormField, n: &str| {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|x| crate::names::same(x, n))
    };
    let (head, rest) = match path.split_once('.') {
        Some((h, r)) => (h, Some(r)),
        None => (path, None),
    };
    let attr = view
        .attributes
        .iter()
        .find(|a| named(&a.attribute.field, head))?;
    let raw = match (&attr.value, rest) {
        (AttrValue::Cell(onec_client::Cell::Raw(raw)), None) | (AttrValue::Other(raw), None) => raw,
        (AttrValue::Object { fields, .. }, Some(f)) => {
            match &fields.iter().find(|(x, _)| named(x, f))?.1 {
                onec_client::Cell::Raw(raw) => raw,
                _ => return None,
            }
        }
        _ => return None,
    };
    if !raw.contains("v8:Type") {
        return None;
    }
    const CORE: &str = "http://v8.1c.ru/8.1/data/core";
    let wrapped = format!(
        "<r xmlns:v8=\"{CORE}\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">{raw}</r>"
    );
    let doc = roxmltree::Document::parse(&wrapped).ok()?;
    let mut parts = Vec::new();
    for node in doc
        .root_element()
        .descendants()
        .filter(|n| n.has_tag_name((CORE, "Type")))
    {
        let ty = node.text()?.trim();
        let text = match ty {
            "xs:string" => "Строка".to_string(),
            "xs:decimal" => "Число".to_string(),
            "xs:dateTime" => "Дата".to_string(),
            "xs:boolean" => "Булево".to_string(),
            other => {
                let local = other.strip_prefix("cfg:").unwrap_or(other);
                p.type_presentation(local)?
            }
        };
        parts.push(text);
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn user_setting_text(view: &FormView, path: &str) -> Option<String> {
    const COMPOSER_MARK: &str = ".SETTINGSCOMPOSER.USERSETTINGS[";
    const DIRECT_MARK: &str = ".USERSETTINGS[";
    let upper = path.to_uppercase();
    let (at, mark_len) = upper
        .find(COMPOSER_MARK)
        .map(|at| (at, COMPOSER_MARK.len()))
        .or_else(|| upper.find(DIRECT_MARK).map(|at| (at, DIRECT_MARK.len())))?;
    let head = &path[..at];
    let rest = &upper[at + mark_len..];
    let (index, prop) = rest.split_once("].")?;
    let index: usize = index.parse().ok()?;
    let a = view.attributes.iter().find(|a| {
        [
            a.attribute.field.name.as_deref(),
            a.attribute.field.name_ru.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|n| crate::names::same(n, head))
    })?;
    let raw = match &a.value {
        AttrValue::Other(s) => s.as_str(),
        AttrValue::Object { fields, .. } => fields.iter().find_map(|(f, c)| {
            let composer = f.name.as_deref() == Some("SettingsComposer")
                || f.name_ru.as_deref() == Some("КомпоновщикНастроек");
            match c {
                onec_client::Cell::Raw(s) if composer => Some(s.as_str()),
                _ => None,
            }
        })?,
        _ => return None,
    };
    let text = format!(
        "<w xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
         xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
         xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
         xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" \
         xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
         xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
         xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\">{raw}</w>"
    );
    let doc = roxmltree::Document::parse(&text).ok()?;
    let local = |n: &roxmltree::Node, name: &str| n.is_element() && n.tag_name().name() == name;
    let settings = doc.descendants().find(|n| local(n, "userSettings"))?;
    let top: Vec<_> = settings.children().filter(|n| local(n, "item")).collect();
    let inner = top.iter().flat_map(|t| {
        t.descendants()
            .skip(1)
            .filter(|n| local(n, "item") && n.children().any(|c| local(&c, "userSettingID")))
    });
    let item = top.iter().copied().chain(inner).nth(index)?;
    let child = |name: &str| item.children().find(|n| local(n, name));
    match prop {
        "USE" => match child("use").and_then(|u| u.text()) {
            None => Some("Да".into()),
            Some("true") => Some("Да".into()),
            Some("false") => Some("Нет".into()),
            Some(_) => None,
        },
        "COMPARISONTYPE" => match child("comparisonType").and_then(|c| c.text()) {
            Some("Equal") => Some("Равно".into()),
            Some("NotEqual") => Some("Не равно".into()),
            Some("InList") => Some("В списке".into()),
            Some("NotInList") => Some("Не в списке".into()),
            Some("InHierarchy") => Some("В иерархии".into()),
            Some("NotInHierarchy") => Some("Не в иерархии".into()),
            Some("InListByHierarchy") => Some("В списке по иерархии".into()),
            Some("NotInListByHierarchy") => Some("Не в списке по иерархии".into()),
            Some("Contains") => Some("Содержит".into()),
            Some("NotContains") => Some("Не содержит".into()),
            Some("Greater") => Some("Больше".into()),
            Some("GreaterOrEqual") => Some("Больше или равно".into()),
            Some("Less") => Some("Меньше".into()),
            Some("LessOrEqual") => Some("Меньше или равно".into()),
            Some("BeginsWith") => Some("Начинается с".into()),
            Some("NotBeginsWith") => Some("Не начинается с".into()),
            Some("Filled") => Some("Заполнено".into()),
            Some("NotFilled") => Some("Не заполнено".into()),
            _ => None,
        },
        "VALUE" => {
            const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
            if let Some(r) = child("right") {
                let by_list = matches!(
                    child("comparisonType").and_then(|c| c.text()),
                    Some("InList" | "NotInList" | "InListByHierarchy" | "NotInListByHierarchy")
                );
                if by_list && r.text() == Some("00000000-0000-0000-0000-000000000000") {
                    return Some("<Пустое значение>".into());
                }
                if r.text() == Some("00000000-0000-0000-0000-000000000000")
                    || r.attribute((XSI, "nil")) == Some("true")
                {
                    return Some(String::new());
                }
                let ty = r.attribute((XSI, "type")).unwrap_or("");
                if ty.ends_with("ValueListType") && !r.children().any(|c| local(&c, "item")) {
                    return Some(String::new());
                }
                if ty.ends_with("StandardBeginningDate") {
                    let variant = r
                        .children()
                        .find(|c| local(c, "variant"))
                        .and_then(|c| c.text())?;
                    if variant == "Custom" {
                        let raw = r
                            .children()
                            .find(|c| local(c, "date"))
                            .and_then(|c| c.text())
                            .unwrap_or("0001-01-01T00:00:00");
                        return Some(date_text(raw));
                    }
                    return beginning_date_variant_ru(variant).map(str::to_string);
                }
                return match (ty, r.text()) {
                    ("xs:dateTime", t) => Some(date_text(t.unwrap_or("0001-01-01T00:00:00"))),
                    ("xs:boolean", Some("true")) => Some("Да".into()),
                    ("xs:boolean", Some("false")) => Some("Нет".into()),
                    _ => None,
                };
            }
            let Some(v) = child("value") else {
                return Some(String::new());
            };
            if v.attribute((XSI, "nil")) == Some("true")
                || v.text() == Some("00000000-0000-0000-0000-000000000000")
            {
                return Some(String::new());
            }
            let ty = v.attribute((XSI, "type")).unwrap_or("");
            if ty.ends_with("ValueListType") && !v.children().any(|c| local(&c, "item")) {
                return Some(String::new());
            }
            if ty.ends_with("StandardPeriod") {
                let variant = v
                    .children()
                    .find(|c| local(c, "variant"))
                    .and_then(|c| c.text())?;
                let start = v
                    .children()
                    .find(|c| local(c, "startDate"))
                    .and_then(|c| c.text());
                let end = v
                    .children()
                    .find(|c| local(c, "endDate"))
                    .and_then(|c| c.text());
                return standard_period_text(variant, start, end);
            }
            if ty.ends_with("StandardBeginningDate") {
                let variant = v
                    .children()
                    .find(|c| local(c, "variant"))
                    .and_then(|c| c.text())?;
                if variant == "Custom" {
                    let raw = v
                        .children()
                        .find(|c| local(c, "date"))
                        .and_then(|c| c.text())
                        .unwrap_or("0001-01-01T00:00:00");
                    return Some(date_text(raw));
                }
                return beginning_date_variant_ru(variant).map(str::to_string);
            }
            match ty {
                "xs:dateTime" => Some(date_text(v.text().unwrap_or("0001-01-01T00:00:00"))),
                "xs:boolean" => match v.text() {
                    Some("true") => Some("Да".into()),
                    Some("false") => Some("Нет".into()),
                    _ => None,
                },
                "xs:string" => Some(v.text().unwrap_or("").to_string()),
                "xs:decimal" => v.text().map(number_text),
                _ => None,
            }
        }
        _ => None,
    }
}

fn period_variant_ru(variant: &str) -> Option<&'static str> {
    Some(match variant {
        "Custom" => "Произвольный период",
        "Today" => "Сегодня",
        "ThisWeek" => "Эта неделя",
        "ThisTenDays" => "Эта декада",
        "ThisMonth" => "Этот месяц",
        "ThisQuarter" => "Этот квартал",
        "ThisHalfYear" => "Это полугодие",
        "ThisYear" => "Этот год",
        "FromBeginningOfThisWeek" => "С начала этой недели",
        "FromBeginningOfThisTenDays" => "С начала этой декады",
        "FromBeginningOfThisMonth" => "С начала этого месяца",
        "FromBeginningOfThisQuarter" => "С начала этого квартала",
        "FromBeginningOfThisHalfYear" => "С начала этого полугодия",
        "FromBeginningOfThisYear" => "С начала этого года",
        "Yesterday" => "Вчера",
        "LastWeek" => "Прошлая неделя",
        "LastTenDays" => "Прошлая декада",
        "LastMonth" => "Прошлый месяц",
        "LastQuarter" => "Прошлый квартал",
        "LastHalfYear" => "Прошлое полугодие",
        "LastYear" => "Прошлый год",
        "LastWeekTillSameWeekDay" => "Прошлая неделя, до такого же дня недели",
        "LastTenDaysTillSameDayNumber" => "Прошлая декада, до такого же номера дня",
        "LastMonthTillSameDate" => "Прошлый месяц, до такой же даты",
        "LastQuarterTillSameDate" => "Прошлый квартал, до такой же даты",
        "LastHalfYearTillSameDate" => "Прошлое полугодие, до такой же даты",
        "LastYearTillSameDate" => "Прошлый год, до такой же даты",
        "Tomorrow" => "Завтра",
        "NextWeek" => "Следующая неделя",
        "NextTenDays" => "Следующая декада",
        "NextMonth" => "Следующий месяц",
        "NextQuarter" => "Следующий квартал",
        "NextHalfYear" => "Следующее полугодие",
        "NextYear" => "Следующий год",
        "NextWeekTillSameWeekDay" => "Следующая неделя, до такого же дня недели",
        "NextTenDaysTillSameDayNumber" => "Следующая декада, до такого же номера дня",
        "NextMonthTillSameDate" => "Следующий месяц, до такой же даты",
        "NextQuarterTillSameDate" => "Следующий квартал, до такой же даты",
        "NextHalfYearTillSameDate" => "Следующее полугодие, до такой же даты",
        "NextYearTillSameDate" => "Следующий год, до такой же даты",
        "TillEndOfThisWeek" => "До конца этой недели",
        "TillEndOfThisTenDays" => "До конца этой декады",
        "TillEndOfThisMonth" => "До конца этого месяца",
        "TillEndOfThisQuarter" => "До конца этого квартала",
        "TillEndOfThisHalfYear" => "До конца этого полугодия",
        "TillEndOfThisYear" => "До конца этого года",
        "Last7Days" => "Последние 7 дней",
        "Next7Days" => "Следующие 7 дней",
        "Month" => "Месяц",
        _ => return None,
    })
}

fn beginning_date_variant_ru(variant: &str) -> Option<&'static str> {
    Some(match variant {
        "Custom" => "Произвольная дата",
        "BeginningOfThisDay" => "Начало этого дня",
        "BeginningOfThisWeek" => "Начало этой недели",
        "BeginningOfThisTenDays" => "Начало этой декады",
        "BeginningOfThisMonth" => "Начало этого месяца",
        "BeginningOfThisQuarter" => "Начало этого квартала",
        "BeginningOfThisHalfYear" => "Начало этого полугодия",
        "BeginningOfThisYear" => "Начало этого года",
        "BeginningOfLastDay" => "Начало вчерашнего дня",
        "BeginningOfLastWeek" => "Начало прошлой недели",
        "BeginningOfLastTenDays" => "Начало прошлой декады",
        "BeginningOfLastMonth" => "Начало прошлого месяца",
        "BeginningOfLastQuarter" => "Начало прошлого квартала",
        "BeginningOfLastHalfYear" => "Начало прошлого полугодия",
        "BeginningOfLastYear" => "Начало прошлого года",
        "BeginningOfNextDay" => "Начало завтрашнего дня",
        "BeginningOfNextWeek" => "Начало следующей недели",
        "BeginningOfNextTenDays" => "Начало следующей декады",
        "BeginningOfNextMonth" => "Начало следующего месяца",
        "BeginningOfNextQuarter" => "Начало следующего квартала",
        "BeginningOfNextHalfYear" => "Начало следующего полугодия",
        "BeginningOfNextYear" => "Начало следующего года",
        _ => return None,
    })
}

fn is_empty_xsd_date(d: Option<&str>) -> bool {
    d.is_none_or(|s| s.is_empty() || s == "0001-01-01T00:00:00")
}

fn standard_period_text(variant: &str, start: Option<&str>, end: Option<&str>) -> Option<String> {
    if variant != "Custom" {
        return period_variant_ru(variant).map(str::to_string);
    }
    let s = if is_empty_xsd_date(start) {
        String::new()
    } else {
        date_only_text(start.unwrap_or_default())
    };
    let e = if is_empty_xsd_date(end) {
        String::new()
    } else {
        date_only_text(end.unwrap_or_default())
    };
    if s.is_empty() && e.is_empty() {
        Some(String::new())
    } else {
        Some(format!("{s} - {e}"))
    }
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from((m + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}

fn add_months_day(z: i64, delta: i64) -> i64 {
    let (y, m, d) = civil_from_days(z);
    let idx = y * 12 + i64::from(m) - 1 + delta;
    let ny = idx.div_euclid(12);
    let nm = (idx.rem_euclid(12) + 1) as u32;
    days_from_civil(ny, nm, d.min(days_in_month(ny, nm)))
}

#[derive(Clone, Copy)]
enum PeriodUnit {
    Week,
    TenDays,
    Month,
    Quarter,
    HalfYear,
    Year,
}

impl PeriodUnit {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "Week" => Self::Week,
            "TenDays" => Self::TenDays,
            "Month" => Self::Month,
            "Quarter" => Self::Quarter,
            "HalfYear" => Self::HalfYear,
            "Year" => Self::Year,
            _ => return None,
        })
    }
    fn months(self) -> Option<i64> {
        match self {
            Self::Month => Some(1),
            Self::Quarter => Some(3),
            Self::HalfYear => Some(6),
            Self::Year => Some(12),
            Self::Week | Self::TenDays => None,
        }
    }
    fn beg(self, z: i64) -> i64 {
        let (y, m, d) = civil_from_days(z);
        match self {
            Self::Week => z - (z + 3).rem_euclid(7),
            Self::TenDays => days_from_civil(
                y,
                m,
                if d <= 10 {
                    1
                } else if d <= 20 {
                    11
                } else {
                    21
                },
            ),
            Self::Month => days_from_civil(y, m, 1),
            Self::Quarter => days_from_civil(y, ((m - 1) / 3) * 3 + 1, 1),
            Self::HalfYear => days_from_civil(y, ((m - 1) / 6) * 6 + 1, 1),
            Self::Year => days_from_civil(y, 1, 1),
        }
    }
    fn end(self, z: i64) -> i64 {
        let (y, m, d) = civil_from_days(z);
        match self {
            Self::Week => self.beg(z) + 6,
            Self::TenDays => days_from_civil(
                y,
                m,
                if d <= 10 {
                    10
                } else if d <= 20 {
                    20
                } else {
                    days_in_month(y, m)
                },
            ),
            Self::Month => days_from_civil(y, m, days_in_month(y, m)),
            Self::Quarter => {
                let em = ((m - 1) / 3) * 3 + 3;
                days_from_civil(y, em, days_in_month(y, em))
            }
            Self::HalfYear => {
                let em = if m <= 6 { 6 } else { 12 };
                days_from_civil(y, em, days_in_month(y, em))
            }
            Self::Year => days_from_civil(y, 12, 31),
        }
    }
}

fn relative_period_days(variant: &str, ref_day: i64) -> Option<(i64, i64)> {
    match variant {
        "Today" => return Some((ref_day, ref_day)),
        "Yesterday" => return Some((ref_day - 1, ref_day - 1)),
        "Tomorrow" => return Some((ref_day + 1, ref_day + 1)),
        "Last7Days" => return Some((ref_day - 6, ref_day)),
        "Next7Days" => return Some((ref_day, ref_day + 6)),
        "Month" => return Some((add_months_day(ref_day + 1, -1), ref_day)),
        _ => {}
    }
    if let Some(u) = variant.strip_prefix("This").and_then(PeriodUnit::parse) {
        return Some((u.beg(ref_day), u.end(ref_day)));
    }
    if let Some(u) = variant
        .strip_prefix("FromBeginningOfThis")
        .and_then(PeriodUnit::parse)
    {
        return Some((u.beg(ref_day), ref_day));
    }
    if let Some(u) = variant
        .strip_prefix("TillEndOfThis")
        .and_then(PeriodUnit::parse)
    {
        return Some((ref_day, u.end(ref_day)));
    }
    for (prefix, sign) in [("Last", -1i64), ("Next", 1i64)] {
        let Some(rest) = variant.strip_prefix(prefix) else {
            continue;
        };
        let (unit, till) = match ["TillSameWeekDay", "TillSameDayNumber", "TillSameDate"]
            .iter()
            .find_map(|s| rest.strip_suffix(s))
        {
            Some(u) => (PeriodUnit::parse(u)?, true),
            None => (PeriodUnit::parse(rest)?, false),
        };
        let shifted = match unit {
            PeriodUnit::Week => ref_day + sign * 7,
            PeriodUnit::TenDays => {
                if sign < 0 {
                    unit.beg(ref_day) - 1
                } else {
                    unit.end(ref_day) + 1
                }
            }
            _ => add_months_day(ref_day, sign * unit.months()?),
        };
        let start = unit.beg(shifted);
        if !till {
            return Some((start, unit.end(shifted)));
        }
        let end = match unit.months() {
            Some(_) => shifted,
            None => (start + (ref_day - unit.beg(ref_day))).min(unit.end(start)),
        };
        return Some((start, end));
    }
    None
}

fn format_bound_day(z: i64, is_end: bool) -> String {
    let (y, m, d) = civil_from_days(z);
    if is_end {
        format!("{d:02}.{m:02}.{y:04} 23:59:59")
    } else {
        format!("{d:02}.{m:02}.{y:04} 0:00:00")
    }
}

fn period_bound_text(
    variant: &str,
    start: Option<&str>,
    end: Option<&str>,
    is_end: bool,
    today: (i64, u32, u32),
) -> Option<String> {
    if variant == "Custom" {
        let raw = if is_end { end } else { start };
        if is_empty_xsd_date(raw) {
            return Some("01.01.0001 0:00:00".to_string());
        }
        let d = date_only_text(raw?);
        return Some(if is_end {
            format!("{d} 23:59:59")
        } else {
            format!("{d} 0:00:00")
        });
    }
    let ref_day = days_from_civil(today.0, today.1, today.2);
    let (s, e) = relative_period_days(variant, ref_day)?;
    Some(format_bound_day(if is_end { e } else { s }, is_end))
}

fn period_text(view: &FormView, path: &str, today: (i64, u32, u32)) -> Option<String> {
    let (name, part) = match path.split_once('.') {
        Some((n, p)) => (n, Some(p)),
        None => (path, None),
    };
    let a = view.attributes.iter().find(|a| {
        a.attribute
            .field
            .name
            .as_deref()
            .is_some_and(|n| crate::names::same(n, name))
    })?;
    let p = match (&a.value, part) {
        (AttrValue::Period(p), _) => p.clone(),
        (AttrValue::Object { fields, .. }, Some(f)) => {
            let raw = fields.iter().find_map(|(ff, c)| {
                let named = [ff.name.as_deref(), ff.name_ru.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|n| crate::names::same(n, f));
                match c {
                    onec_client::Cell::Raw(r) if named => Some(r.clone()),
                    _ => None,
                }
            })?;
            return raw_period(&raw).and_then(|p| {
                standard_period_text(&p.variant, p.start.as_deref(), p.end.as_deref())
            });
        }
        _ => return None,
    };
    match part {
        None => standard_period_text(&p.variant, p.start.as_deref(), p.end.as_deref()),
        Some(part)
            if crate::names::same(part, "StartDate") || crate::names::same(part, "ДатаНачала") =>
        {
            period_bound_text(
                &p.variant,
                p.start.as_deref(),
                p.end.as_deref(),
                false,
                today,
            )
        }
        Some(part)
            if crate::names::same(part, "EndDate") || crate::names::same(part, "ДатаОкончания") =>
        {
            period_bound_text(
                &p.variant,
                p.start.as_deref(),
                p.end.as_deref(),
                true,
                today,
            )
        }
        Some(part)
            if crate::names::same(part, "Variant") || crate::names::same(part, "Вариант") =>
        {
            period_variant_ru(&p.variant).map(str::to_string)
        }
        Some(_) => None,
    }
}

fn raw_period(raw: &str) -> Option<onec_client::Period> {
    let text = format!(
        "<w xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{raw}</w>"
    );
    let doc = roxmltree::Document::parse(&text).ok()?;
    let v = doc.root_element().first_element_child()?;
    let part = |name: &str| {
        v.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
            .map(|c| c.text().unwrap_or_default().to_string())
    };
    let variant = part("variant")?;
    let custom = variant == "Custom";
    Some(onec_client::Period {
        start: part("startDate").filter(|_| custom),
        end: part("endDate").filter(|_| custom),
        variant,
    })
}

fn platform_value_text(view: &FormView, path: &str) -> Option<String> {
    let a = view
        .attributes
        .iter()
        .find(|a| a.attribute.field.name.as_deref() == Some(path))?;
    if !matches!(a.value, AttrValue::Other(_)) {
        return None;
    }
    let [id] = a.attribute.field.ty.ids.as_slice() else {
        return None;
    };
    let c = platform_catalog::catalog();
    let info = c.types().iter().find(|t| {
        t.guid.is_some_and(|g| {
            let h: String = g.iter().map(|b| format!("{b:02x}")).collect();
            let text = format!(
                "{}-{}-{}-{}-{}",
                &h[0..8],
                &h[8..12],
                &h[12..16],
                &h[16..20],
                &h[20..32]
            );
            text.eq_ignore_ascii_case(id)
        })
    })?;
    Some(
        info.presentation_ru
            .clone()
            .unwrap_or_else(|| info.name_ru.clone()),
    )
}

struct Cx<'a> {
    presenter: Presenter<'a>,
    desc: Option<&'a FormDesc>,
    owner: Option<&'a md_model::MdObject>,
    items: &'a [FormItem],
    view: &'a FormView,
    client: bool,
    groups: std::collections::HashMap<String, (Option<String>, bool)>,
    collapsed: std::collections::HashSet<String>,
    hidden: Vec<HiddenCells>,
    today: (i64, u32, u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HiddenCells {
    fields: Vec<String>,
    column: String,
    value: bool,
}

fn ca_kids<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &str) -> Vec<roxmltree::Node<'a, 'i>> {
    n.children()
        .filter(|c| c.is_element() && c.tag_name().name() == tag)
        .collect()
}

fn ca_text(n: roxmltree::Node<'_, '_>, tag: &str) -> Option<String> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == tag)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
}

fn ca_unused(n: roxmltree::Node<'_, '_>) -> bool {
    ca_text(n, "use").as_deref() == Some("false")
}

fn hidden_cells(text: &str) -> Vec<HiddenCells> {
    let mut out = Vec::new();
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    for ca in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "ConditionalAppearance")
    {
        for item in ca_kids(ca, "item") {
            if ca_unused(item) {
                continue;
            }
            let hides = ca_kids(item, "appearance").into_iter().any(|a| {
                ca_kids(a, "item").into_iter().any(|p| {
                    !ca_unused(p)
                        && ca_text(p, "parameter").as_deref() == Some("Отображать")
                        && ca_text(p, "value").as_deref() == Some("false")
                })
            });
            if !hides {
                continue;
            }
            let filters: Vec<_> = ca_kids(item, "filter")
                .into_iter()
                .flat_map(|f| ca_kids(f, "item"))
                .collect();
            let [cmp] = filters.as_slice() else {
                continue;
            };
            let right = cmp
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "right");
            let boolean = right
                .and_then(|r| {
                    r.attributes()
                        .find(|a| a.name() == "type")
                        .map(|a| a.value().ends_with(":boolean"))
                })
                .unwrap_or(false);
            let value = match right.and_then(|r| r.text()).map(str::trim) {
                Some("true") => true,
                Some("false") => false,
                _ => continue,
            };
            if ca_unused(*cmp)
                || !boolean
                || ca_text(*cmp, "comparisonType").as_deref() != Some("Equal")
            {
                continue;
            }
            let Some(column) = ca_text(*cmp, "left") else {
                continue;
            };
            let fields: Vec<String> = ca_kids(item, "selection")
                .into_iter()
                .flat_map(|s| ca_kids(s, "item"))
                .filter_map(|f| ca_text(f, "field"))
                .collect();
            if !fields.is_empty() {
                out.push(HiddenCells {
                    fields,
                    column,
                    value,
                });
            }
        }
    }
    out
}

fn cell_hidden(
    cx: &Cx<'_>,
    item: &str,
    path: &str,
    cells: &[onec_client::formcall::RowCell],
) -> bool {
    cx.hidden.iter().any(|h| {
        if !h.fields.iter().any(|f| crate::names::same(f, item)) {
            return false;
        }
        let Some((table, column)) = h.column.rsplit_once('.') else {
            return false;
        };
        let same_table = path
            .rsplit_once('.')
            .is_some_and(|(t, _)| crate::names::same(t, table));
        same_table
            && cells.iter().any(|c| {
                (crate::names::same(&c.ru, column) || crate::names::same(&c.en, column))
                    && c.value == Some(Value::Bool(h.value))
            })
    })
}

fn group_props(text: &str) -> std::collections::HashMap<String, (Option<String>, bool)> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    for g in doc.descendants().filter(|n| n.has_tag_name("UsualGroup")) {
        let Some(name) = g.attribute("name") else {
            continue;
        };
        let child = |tag: &str| {
            g.children()
                .find(|c| c.is_element() && c.tag_name().name() == tag)
        };
        let behavior = child("Behavior").and_then(|b| b.text()).map(str::to_string);
        out.insert(name.to_string(), (behavior, child("BackColor").is_some()));
    }
    out
}

fn collapsed_groups(text: &str) -> std::collections::HashSet<String> {
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return Default::default();
    };
    doc.descendants()
        .filter(|n| n.has_tag_name("UsualGroup"))
        .filter(|g| {
            let collapsible = g.children().any(|c| {
                c.is_element()
                    && c.tag_name().name() == "Behavior"
                    && c.text() == Some("Collapsible")
            });
            let collapsed = g.children().any(|c| {
                c.is_element() && c.tag_name().name() == "Collapsed" && c.text() == Some("true")
            });
            collapsible && collapsed
        })
        .filter_map(|g| g.attribute("name").map(str::to_string))
        .collect()
}

fn in_collapsed(cx: &Cx<'_>, it: &FormItem) -> bool {
    let mut parent = it.parent;
    while let Some(id) = parent {
        let Some(p) = cx.items.iter().find(|i| i.id == id) else {
            return false;
        };
        if cx.collapsed.contains(&p.name) {
            return true;
        }
        parent = p.parent;
    }
    false
}

fn in_hidden_group(cx: &Cx<'_>, it: &FormItem) -> bool {
    let mut parent = it.parent;
    while let Some(id) = parent {
        let Some(p) = cx.items.iter().find(|i| i.id == id) else {
            return false;
        };
        if matches!(p.kind.as_deref(), Some("UsualGroup" | "Pages"))
            && (!p.visible || p.user_visible == Some(false) || emptied_group(cx, p))
        {
            return true;
        }
        if p.kind.as_deref() == Some("Page") && !p.visible {
            return true;
        }
        parent = p.parent;
    }
    false
}

fn any_ancestor_hidden(cx: &Cx<'_>, it: &FormItem) -> bool {
    let mut parent = it.parent;
    while let Some(id) = parent {
        let Some(p) = cx.items.iter().find(|i| i.id == id) else {
            return false;
        };
        if !p.visible || p.user_visible == Some(false) {
            return true;
        }
        parent = p.parent;
    }
    false
}

fn bar_or_table_read_only(cx: &Cx<'_>, it: &FormItem) -> bool {
    let mut parent = it.parent;
    while let Some(id) = parent {
        let Some(p) = cx.items.iter().find(|i| i.id == id) else {
            return false;
        };
        if p.tag == "table"
            || p.tag == "autoCommandBar"
            || matches!(p.tag.as_str(), "contextMenu" | "contextMenuRef")
            || matches!(
                p.kind.as_deref(),
                Some("CommandBar" | "AutoCommandBar" | "ContextMenu")
            )
        {
            return p.read_only;
        }
        parent = p.parent;
    }
    false
}

fn under_bar_or_table(cx: &Cx<'_>, it: &FormItem) -> bool {
    let mut parent = it.parent;
    while let Some(id) = parent {
        let Some(p) = cx.items.iter().find(|i| i.id == id) else {
            return false;
        };
        if p.tag == "table"
            || p.tag == "autoCommandBar"
            || matches!(p.kind.as_deref(), Some("CommandBar" | "AutoCommandBar"))
        {
            return true;
        }
        parent = p.parent;
    }
    false
}

pub(crate) fn hidden_for_input(app: &Application, view: &FormView) -> Vec<i64> {
    let observed = form(app, view, None, false, (1, 1, 1));
    let Some(items) = observed["items"].as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|o| o["visible"] == json!(false) || o["enabled"] == json!(false))
        .filter_map(|o| o["name"].as_str())
        .filter_map(|n| view.item_states.iter().find(|it| it.name == n))
        .map(|it| it.id)
        .collect()
}

fn second_in_cell(cx: &Cx<'_>, it: &FormItem) -> bool {
    let Some(parent) = it.parent.and_then(|p| cx.items.iter().find(|i| i.id == p)) else {
        return false;
    };
    if parent.grouping.as_deref() != Some("InCell") {
        return false;
    }
    let text = |i: &FormItem| matches!(i.kind.as_deref(), Some("LabelField" | "InputField"));
    let first = cx
        .items
        .iter()
        .find(|i| i.parent == Some(parent.id) && i.tag == "field" && i.visible && text(i));
    text(it) && first.is_some_and(|f| f.id != it.id)
}

fn row_of(cx: &Cx<'_>, table: &FormItem, below: &[J]) -> J {
    if !table.visible || in_hidden_group(cx, table) || off_layout(cx, table) {
        let text = crate::proto::platform_text(
            "testbase:IDS_TESTBASE_ERROR_DESCR_IMCOMPATIBLE_CONTROL_TYPE",
        )
        .unwrap_or_default();
        return json!(format!("error: {text}"));
    }
    if let Some(row) = list_row_of(cx, table, below) {
        return row;
    }
    let Some(tv) = cx
        .view
        .current
        .as_ref()
        .and_then(|c| c.tables.iter().find(|t| t.table == table.name))
        .filter(|t| !t.cells.is_empty())
    else {
        return J::Null;
    };
    if let Some(group_cell) = tv.cells.iter().find(|c| c.en == "RowGroup") {
        let Some(text) = row_group_text(&cx.presenter, group_cell) else {
            return J::Null;
        };
        let mut cols: Vec<(&str, Option<&FormItem>)> = Vec::new();
        for o in below {
            let shown = o["t"] == "field" && o["visible"] == json!(true);
            let Some(title) = o["title"].as_str().filter(|t| shown && !t.is_empty()) else {
                continue;
            };
            let it = o["name"]
                .as_str()
                .and_then(|n| cx.items.iter().find(|i| i.name == n));
            if it.is_some_and(|i| i.kind.as_deref() == Some("PictureField")) {
                continue;
            }
            cols.push((title, it));
        }
        let target_idx = cols
            .iter()
            .position(|(_, it)| {
                it.is_none_or(|i| {
                    matches!(i.kind.as_deref(), Some("LabelField" | "InputField") | None)
                })
            })
            .or_else(|| (!cols.is_empty()).then_some(0));
        let mut row = Map::new();
        for (idx, (title, _)) in cols.into_iter().enumerate() {
            let cell = if Some(idx) == target_idx {
                text.as_str()
            } else {
                ""
            };
            row.insert(title.to_string(), json!(cell));
        }
        return J::Object(row);
    }
    let root = tv.row == Some(onec_client::Value::Undefined);
    let layout = cx.view.layout.as_ref();
    let v85_grid = is_v85(cx);
    let dlist_main_field = layout.and_then(|l| l.dlist_main_field(&table.name));
    let mut row = Map::new();
    let mut first_visible_col = true;
    for o in below {
        let shown = o["t"] == "field" && o["visible"] == json!(true);
        let Some(title) = o["title"].as_str().filter(|t| shown && !t.is_empty()) else {
            continue;
        };
        let Some(it) = o["name"]
            .as_str()
            .and_then(|n| cx.items.iter().find(|i| i.name == n))
        else {
            return J::Null;
        };
        if it.kind.as_deref() == Some("PictureField") {
            continue;
        }
        if layout.is_some_and(|l| l.has_typed_elems() && !l.has_form_item(&it.name)) {
            continue;
        }
        if second_in_cell(cx, it) {
            continue;
        }
        let is_first_col = first_visible_col;
        first_visible_col = false;
        let d_item = cx.desc.and_then(|d| d.find(&it.name));
        let Some(path) = field_path(d_item, it, true) else {
            return J::Null;
        };
        let field = path.rsplit('.').next().unwrap_or(path);
        let Some(cell) = tv
            .cells
            .iter()
            .find(|c| crate::names::same(&c.ru, field) || crate::names::same(&c.en, field))
        else {
            if root {
                row.insert(title.to_string(), json!(""));
                continue;
            }
            return J::Null;
        };
        let format = it.format.as_deref().or_else(|| {
            layout
                .and_then(|l| l.column_formats.get(&it.name))
                .map(String::as_str)
        });
        let Some(text) = format
            .and_then(|f| formatted_cell_text(cell, f))
            .or_else(|| cell_text(&cx.presenter, cell))
        else {
            return J::Null;
        };
        let mut text = if cell_hidden(cx, &it.name, path, &tv.cells) {
            String::new()
        } else {
            text
        };
        if v85_grid
            && !root
            && text.is_empty()
            && let Some(l) = layout
            && v85_cell_hover_emdash(
                cx,
                l,
                table,
                it,
                cell,
                field,
                dlist_main_field,
                is_first_col,
            )
        {
            text = "\u{2014}".to_string();
        }
        row.insert(title.to_string(), json!(text));
    }
    J::Object(row)
}

#[allow(clippy::too_many_arguments)]
fn v85_cell_hover_emdash(
    cx: &Cx<'_>,
    layout: &onec_client::FormLayout,
    table: &FormItem,
    col: &FormItem,
    cell: &onec_client::formcall::RowCell,
    field: &str,
    main_field: Option<&str>,
    is_first_col: bool,
) -> bool {
    if matches!(col.kind.as_deref(), Some("CheckBoxField" | "PictureField"))
        || matches!(layout.column_mode(&col.name), Some("CheckBox" | "Picture"))
    {
        return false;
    }
    if layout.column_explicit_hyperlink(&col.name) {
        return false;
    }
    if layout.column_hyperlink_display_variant(&col.name) == Some("Always") {
        return false;
    }
    let is_single_col = || -> bool {
        let Some(mf) = main_field else {
            return is_first_col;
        };
        if crate::names::same(&cell.ru, mf)
            || crate::names::same(&cell.en, mf)
            || crate::names::same(field, mf)
        {
            return true;
        }
        if let Some(parent_id) = col.parent
            && let Some(parent) = cx.items.iter().find(|i| i.id == parent_id)
            && parent.kind.as_deref() == Some("ColumnGroup")
            && parent.grouping.as_deref() == Some("InCell")
        {
            return cx
                .items
                .iter()
                .filter(|c| c.parent == Some(parent_id) && c.tag == "field")
                .any(|sib| {
                    let sib_desc = cx.desc.and_then(|d| d.find(&sib.name));
                    field_path(sib_desc, sib, true).is_some_and(|p| {
                        let f = p.rsplit('.').next().unwrap_or(p);
                        crate::names::same(f, mf)
                            || cx.view.current.as_ref().is_some_and(|cur| {
                                cur.tables
                                    .iter()
                                    .find(|t| t.table == table.name)
                                    .is_some_and(|tv| {
                                        tv.cells.iter().any(|c| {
                                            (crate::names::same(&c.ru, f)
                                                || crate::names::same(&c.en, f))
                                                && (crate::names::same(&c.ru, mf)
                                                    || crate::names::same(&c.en, mf))
                                        })
                                    })
                            })
                    })
                });
        }
        false
    };
    match layout.column_hyperlink_repr(&col.name) {
        Some("DontShow") => false,
        Some("Show") => true,
        _ => match layout.table_cell_hyperlinks_repr(&table.name) {
            Some("DontShow") => false,
            Some("ForAll") => true,
            Some("AutoForSingle") => is_single_col(),
            _ => {
                layout.is_dlist_table(&table.name)
                    && !layout.table_choice_mode(&table.name)
                    && is_single_col()
            }
        },
    }
}

fn list_row_of(cx: &Cx<'_>, table: &FormItem, below: &[J]) -> Option<J> {
    let path = table.data_path.as_deref()?;
    let (head, rest) = match path.split_once('.') {
        Some((h, r)) => (h, Some(r)),
        None => (path, None),
    };
    let named = |f: &onec_client::FormField, n: &str| {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|x| crate::names::same(x, n))
    };
    let attr = cx
        .view
        .attributes
        .iter()
        .find(|a| named(&a.attribute.field, head))?;
    let cell = match (&attr.value, rest) {
        (AttrValue::Cell(c), None) => c,
        (AttrValue::Object { fields, .. }, Some(f)) => &fields.iter().find(|(x, _)| named(x, f))?.1,
        _ => return None,
    };
    let onec_client::Cell::Value(Value::ValueList(list)) = cell else {
        return None;
    };
    let tv = cx
        .view
        .current
        .as_ref()
        .and_then(|c| c.tables.iter().find(|t| t.table == table.name))?;
    let id = match tv.row.as_ref()? {
        Value::Number(d) => d.to_string().parse::<u64>().ok()?,
        _ => return Some(J::Null),
    };
    let Some(item) = list.items().iter().find(|i| i.id() == id) else {
        return Some(J::Null);
    };
    let mut row = Map::new();
    for o in below {
        let shown = o["t"] == "field" && o["visible"] == json!(true);
        let Some(title) = o["title"].as_str().filter(|t| shown && !t.is_empty()) else {
            continue;
        };
        let Some(it) = o["name"]
            .as_str()
            .and_then(|n| cx.items.iter().find(|i| i.name == n))
        else {
            return Some(J::Null);
        };
        let d_item = cx.desc.and_then(|d| d.find(&it.name));
        let Some(field) =
            field_path(d_item, it, true).map(|p| p.rsplit('.').next().unwrap_or(p).to_string())
        else {
            return Some(J::Null);
        };
        let text = match bsl_prim::fold_name(&field).as_str() {
            "presentation" | "представление" if !item.presentation.is_empty() => {
                Some(item.presentation.clone())
            }
            _ => None,
        };
        let Some(text) = text else {
            return Some(J::Null);
        };
        row.insert(title.to_string(), json!(text));
    }
    Some(J::Object(row))
}

fn formatted_cell_text(cell: &onec_client::formcall::RowCell, format: &str) -> Option<String> {
    if cell.absent || cell.type_info.is_some() {
        return None;
    }
    let fmt: Vec<u16> = format.encode_utf16().collect();
    let locale = bsl_intl::locale::locale("ru_RU")?;
    let env = bsl_intl::format::FormatEnv { session: locale };
    let number;
    let value = match cell.value.as_ref()? {
        Value::Date(d) => bsl_intl::format::FmtValue::Date(bsl_date(d)?),
        Value::Number(d) => {
            number = bsl_prim::Number::parse(&d.to_string())?;
            bsl_intl::format::FmtValue::Num(&number)
        }
        Value::Bool(b) => bsl_intl::format::FmtValue::Bool(*b),
        _ => return None,
    };
    Some(bsl_intl::format::format(value, &fmt, &env))
}

fn bsl_date(d: &onec_client::value::Date) -> Option<bsl_prim::BslDate> {
    let (y, mo, day, h, mi, sec) = d.parts();
    bsl_prim::BslDate::from_parts(y, mo, day, h, mi, sec)
}

fn row_group_text(p: &Presenter<'_>, cell: &onec_client::formcall::RowCell) -> Option<String> {
    if let Some(t) = cell.text.as_deref().filter(|t| !t.is_empty()) {
        return Some(t.to_string());
    }
    if cell.absent {
        return Some(String::new());
    }
    if cell.type_info.is_some() {
        return cell_text(p, cell);
    }
    let Some(value) = cell.value.as_ref() else {
        return Some(cell.text.clone().unwrap_or_default());
    };
    match value {
        Value::Date(d) => Some(date_only_text(&d.to_string())),
        Value::Number(d) => Some(number_text(&d.to_string())),
        Value::Null | Value::Undefined => Some(String::new()),
        Value::Ref(_) if cell.text.is_some() => cell.text.clone(),
        v => value_text(p, v),
    }
}

fn cell_text(p: &Presenter<'_>, cell: &onec_client::formcall::RowCell) -> Option<String> {
    if cell.absent {
        return Some(String::new());
    }
    if let Some(info) = &cell.type_info {
        return match info {
            onec_client::dlist::CellTypeInfo::Type(ty) => p.type_presentation(ty.local()),
            onec_client::dlist::CellTypeInfo::TypeDescr(items) => items
                .iter()
                .map(|i| p.type_descr_item_text(i))
                .collect::<Option<Vec<_>>>()
                .map(|v| v.join(", ")),
        };
    }
    let Some(value) = cell.value.as_ref() else {
        return cell.text.clone();
    };
    match value {
        Value::Number(d) => {
            let n = bsl_prim::Number::parse(&d.to_string())?;
            if n.is_zero() {
                return Some(String::new());
            }
            Some(match cell.fraction {
                Some(f) => fixed_text(&n, f),
                None => number_text(&d.to_string()),
            })
        }
        Value::Date(d) if d.is_empty() => Some(String::new()),
        Value::Date(d) if cell.date_only => Some(date_only_text(&d.to_string())),
        Value::Ref(_) if cell.text.is_some() => cell.text.clone(),
        v => value_text(p, v),
    }
}

fn fixed_text(n: &bsl_prim::Number, fraction: u32) -> String {
    let r = n.round(i64::from(fraction), bsl_prim::RoundMode::HalfAwayFromZero);
    let mut out = number_text(&r.int_digits());
    if fraction > 0 {
        let width = usize::try_from(fraction).unwrap_or(0);
        out.push(',');
        out.push_str(&format!("{:0<width$}", r.frac_digits()));
    }
    if r.is_negative() {
        format!("-{out}")
    } else {
        out
    }
}

fn hidden_page(cx: &Cx<'_>, it: &FormItem) -> bool {
    it.kind.as_deref() == Some("Page")
        && !it.visible
        && it
            .parent
            .and_then(|p| cx.items.iter().find(|i| i.id == p))
            .is_some_and(|g| emptied_group(cx, g))
}

fn hidden_column(cx: &Cx<'_>, it: &FormItem) -> bool {
    let mut cur = Some(it);
    while let Some(i) = cur {
        if i.tag == "table" {
            return false;
        }
        if !i.visible {
            return true;
        }
        cur = i.parent.and_then(|p| cx.items.iter().find(|x| x.id == p));
    }
    false
}

fn user_hidden_column(cx: &Cx<'_>, it: &FormItem) -> bool {
    let mut cur = Some(it);
    while let Some(i) = cur {
        if i.tag == "table" {
            return false;
        }
        if cx
            .desc
            .and_then(|d| d.find(&i.name))
            .is_some_and(|d| d.props.user_visible_common == Some(false))
        {
            return true;
        }
        cur = i.parent.and_then(|p| cx.items.iter().find(|x| x.id == p));
    }
    false
}

fn editor_text(cx: &Cx<'_>, it: &FormItem) -> Option<String> {
    let (table, table_item) = table_of(cx, it)?;
    let tv = cx
        .view
        .current
        .as_ref()?
        .tables
        .iter()
        .find(|t| t.table == table.name)?;
    let column = match cx.view.editing.iter().find(|(t, _, _)| *t == table.name) {
        Some((_, column, _))
            if it.kind.as_deref() == Some("CheckBoxField") && *column != it.name =>
        {
            it.name.clone()
        }
        Some((_, _, Some(typed))) => return Some(typed.clone()),
        Some((_, column, None)) => column.clone(),
        None if tv.row.is_some() && !dynamic_list(cx, Some(table), table_item) => {
            let current = match tv.column.clone() {
                Some(c) => c,
                None => {
                    let columns = || {
                        cx.items.iter().filter(|i| {
                            i.tag == "field"
                                && i.visible
                                && table_of(cx, i).is_some_and(|(t, _)| t.id == table.id)
                        })
                    };
                    columns()
                        .find(|i| i.default_item)
                        .or_else(|| columns().next())?
                        .name
                        .clone()
                }
            };
            let col = cx.items.iter().find(|i| i.name == current)?;
            if col.kind.as_deref() != Some("CheckBoxField") {
                if it.kind.as_deref() == Some("CheckBoxField") {
                    it.name.clone()
                } else {
                    return None;
                }
            } else {
                current
            }
        }
        None => return None,
    };
    let col = cx.items.iter().find(|i| i.name == column)?;
    let d = cx.desc.and_then(|d| d.find(&col.name));
    let path = field_path(d, col, true)?;
    let field = path.rsplit('.').next().unwrap_or(path);
    let cell = tv
        .cells
        .iter()
        .find(|c| crate::names::same(&c.ru, field) || crate::names::same(&c.en, field))?;
    cell_text(&cx.presenter, cell)
}

fn list_check_text(
    cx: &Cx<'_>,
    it: &FormItem,
    d_item: Option<&Item>,
    item_off_layout: bool,
) -> Option<String> {
    if it.kind.as_deref() != Some("CheckBoxField") {
        return None;
    }
    if !it.visible
        || item_off_layout
        || hidden_column(cx, it)
        || user_hidden_column(cx, it)
        || it.user_visible == Some(false)
    {
        return None;
    }
    let (table, table_item) = table_of(cx, it)?;
    if !dynamic_list(cx, Some(table), table_item) {
        return None;
    }
    let tv = cx.view.current.as_ref()?.tables.iter().find(|t| {
        t.table == table.name && (t.row.is_some() || t.cells.iter().any(|c| c.en == "RowGroup"))
    })?;
    let Some(path) = field_path(d_item, it, true) else {
        return Some(String::new());
    };
    let field = path.rsplit('.').next().unwrap_or(path);
    let Some(cell) = tv
        .cells
        .iter()
        .find(|c| crate::names::same(&c.ru, field) || crate::names::same(&c.en, field))
    else {
        return Some(String::new());
    };
    if cell.absent {
        return Some(String::new());
    }
    match cell.value.as_ref() {
        None => Some(cell.text.clone().unwrap_or_default()),
        Some(v) => Some(value_text(&cx.presenter, v).unwrap_or_default()),
    }
}

fn form_text(cfg: &Configuration, name: &str) -> Option<String> {
    let id = cfg
        .objects
        .iter()
        .flat_map(|o| std::iter::once(o.id).chain(o.forms.iter().map(|f| f.id)))
        .find(|id| form_name_of(cfg, *id).as_deref() == Some(name))?;
    crate::proto::descr::form_xml_text(cfg, id)
}

fn shown(cx: &Cx<'_>, d: &Item) -> bool {
    cx.items
        .iter()
        .find(|i| i.name == d.name)
        .is_none_or(|it| it.visible && shown_page(cx, it) && !off_layout(cx, it))
}

fn off_layout(cx: &Cx<'_>, it: &FormItem) -> bool {
    !it.created
        && cx
            .view
            .layout
            .as_ref()
            .is_some_and(|l| match it.tag.as_str() {
                "field" | "table" => !l.shows(&it.name),
                "searchControlRef" => l.has_typed_elems() && !l.has_form_item(&it.name),
                "button" if matches!(it.kind.as_deref(), Some("UsualButton" | "Hyperlink")) => {
                    !l.has_form_item(&it.name)
                }
                "group" if it.kind.as_deref() == Some("Page") => {
                    l.has_typed_elems() && !l.has_form_item(&it.name)
                }
                _ => false,
            })
        || dead_page(cx, it)
}

fn dead_page(cx: &Cx<'_>, it: &FormItem) -> bool {
    it.tag == "group"
        && it.kind.as_deref() == Some("Page")
        && !it.created
        && cx
            .items
            .iter()
            .any(|c| c.parent == Some(it.id) && !c.predefined)
        && shown_children(cx, it).next().is_none()
}

fn view_mode_table_off_layout(cx: &Cx<'_>, it: &FormItem) -> bool {
    const FORM_HIER: &str = "0:ffc5e8d5-40a7-4893-a590-49bd588f9466";
    const FORM_LIST: &str = "0:a2b927a1-35af-43e3-af73-4af22ac2c0fa";
    const FORM_TREE: &str = "0:0b83270d-7f95-4cdd-93c3-342d7991fed5";
    const TBL_HIER: &str = "01833a5a-6553-4c49-b445-095018107bb5";
    const TBL_LIST: &str = "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc";
    const TBL_TREE: &str = "05468165-f954-45a5-84f2-6641c51f9f23";

    if !it.created && cx.view.layout.as_ref().is_some_and(|l| !l.shows(&it.name)) {
        return true;
    }
    let Some(cmd) = it.command.as_deref() else {
        return false;
    };
    let (prefix, suffix) = cmd.split_once(':').unwrap_or(("", ""));
    if matches!(cmd, FORM_HIER | FORM_LIST | FORM_TREE) {
        let main_table = cx
            .items
            .iter()
            .find(|t| t.tag == "table" && t.default_item)
            .or_else(|| cx.items.iter().find(|t| t.tag == "table"));
        return main_table.is_some_and(|t| off_layout(cx, t));
    }
    if matches!(suffix, TBL_HIER | TBL_LIST | TBL_TREE)
        && let Ok(tid) = prefix.parse::<i64>()
    {
        return cx
            .items
            .iter()
            .find(|t| t.id == tid && t.tag == "table")
            .is_some_and(|t| off_layout(cx, t));
    }
    false
}

fn rows(cx: &Cx<'_>, it: &FormItem, depth: u32) -> u32 {
    let d = if it.created {
        None
    } else {
        cx.desc.and_then(|x| x.find(&it.name))
    };
    let seen = match d {
        Some(d) => shown(cx, d),
        None => it.visible && !user_hidden_created(it) && shown_page(cx, it),
    };
    if !seen || depth > 32 {
        return 0;
    }
    if it.tag == "table" {
        return 99;
    }
    if let Some(h) = d.and_then(|d| d.props.height).filter(|h| *h > 0) {
        return h;
    }
    let children = || {
        cx.items
            .iter()
            .filter(|c| c.parent == Some(it.id) && !c.predefined)
            .map(|c| rows(cx, c, depth + 1))
    };
    match it.kind.as_deref() {
        Some("UsualGroup" | "Page") => {
            let vertical = match d {
                Some(d) => matches!(d.props.group, None | Some(form_model::GroupKind::Vertical)),
                None => matches!(it.grouping.as_deref(), None | Some("Vertical")),
            };
            if vertical {
                children().sum()
            } else {
                children().max().unwrap_or(0)
            }
        }
        Some("Pages") => children().max().unwrap_or(0),
        Some(
            "InputField"
            | "LabelField"
            | "RadioButtonField"
            | "SpreadSheetDocumentField"
            | "SpreadsheetDocumentField"
            | "CalendarField"
            | "TextDocumentField",
        ) => {
            let off = match d {
                Some(d) => d.props.title_location == Some(form_model::TitleLocation::None),
                None => it.title_location.as_deref() == Some("None"),
            };
            u32::from(!off)
        }
        _ => 0,
    }
}

fn child_rows<'a>(cx: &'a Cx<'a>, group: &'a FormItem) -> impl Iterator<Item = u32> + 'a {
    cx.items
        .iter()
        .filter(move |c| c.parent == Some(group.id) && !c.predefined)
        .map(move |c| rows(cx, c, 0))
}

fn enabled(cx: &Cx<'_>, it: &FormItem, d: Option<&Item>) -> bool {
    match d {
        Some(d) if matches!(d.kind, ItemKind::UsualGroup) => {
            it.enabled
                && (group_has_element(cx, d)
                    || it
                        .separation
                        .as_deref()
                        .or(d.props.representation.as_deref())
                        == Some("None"))
        }
        Some(d) if matches!(d.kind, ItemKind::CommandBar) => it.enabled && shows_button(cx, it),
        None if it.kind.as_deref() == Some("CommandBar") => it.enabled && shows_button(cx, it),
        None if managed_usual_group(cx, it) => {
            it.enabled
                && (it.separation.as_deref().is_none_or(|s| s == "None")
                    || created_group_has_element(cx, it))
        }
        _ => it.enabled,
    }
}

fn shows_button(cx: &Cx<'_>, bar: &FormItem) -> bool {
    onec_client::bar_shows_button(cx.items, bar)
}

fn platform_usual_group(cx: &Cx<'_>, it: &FormItem) -> bool {
    it.kind.as_deref() == Some("UsualGroup") && platform_form(cx)
}

fn platform_form(cx: &Cx<'_>) -> bool {
    let name = russian_name(cx.view);
    cx.desc.is_none()
        && !name.is_empty()
        && !name.contains('.')
        && !matches!(name.as_str(), "MessageBox" | "MessageBox85" | "ErrorWindow")
}

fn managed_usual_group(cx: &Cx<'_>, it: &FormItem) -> bool {
    it.kind.as_deref() == Some("UsualGroup")
        && !matches!(
            russian_name(cx.view).as_str(),
            "MessageBox" | "MessageBox85" | "ErrorWindow"
        )
}

fn has_visible_content_child(cx: &Cx<'_>, it: &FormItem) -> bool {
    cx.items
        .iter()
        .filter(|c| c.parent == Some(it.id) && !c.predefined)
        .any(|c| {
            if !c.visible || user_hidden_created(c) {
                return false;
            }
            if c.kind.as_deref() == Some("UsualGroup") {
                has_visible_content_child(cx, c)
            } else {
                true
            }
        })
}

fn is_v85(cx: &Cx<'_>) -> bool {
    cx.view.layout.as_ref().is_some_and(|l| l.v85) || super::interface_85(cx.presenter.cfg)
}

fn group_repr_has_control(cx: &Cx<'_>, it: &FormItem, behavior: Option<&str>) -> bool {
    if let Some(layout) = cx.view.layout.as_ref().filter(|l| l.has_typed_elems()) {
        if !layout.shows(&it.name) {
            return false;
        }
        return match layout
            .sizes
            .get(&it.name)
            .and_then(|s| s.group_repr.as_deref())
        {
            Some("GroupBox" | "Line") => true,
            Some("LeftLine" | "MobileMarginLeftLine") => {
                !matches!(behavior, Some("PopUp")) && !cx.collapsed.contains(&it.name)
            }
            _ => false,
        };
    }
    !is_v85(cx)
        && it.separation.as_deref() == Some("StrongSeparation")
        && !matches!(behavior, Some("PopUp"))
}

fn group_repr_extra_rows(layout: &onec_client::FormLayout, it: &FormItem) -> u32 {
    if it.kind.as_deref() != Some("UsualGroup") {
        return 0;
    }
    match layout
        .sizes
        .get(&it.name)
        .and_then(|s| s.group_repr.as_deref())
    {
        Some("GroupBox") => 2,
        Some("Line") => 1,
        _ => 0,
    }
}

fn pages_tabs_none(layout: &onec_client::FormLayout, it: &FormItem) -> bool {
    if let Some(sz) = layout.sizes.get(&it.name) {
        if let Some(tabs) = sz.pages_tabs.as_deref() {
            return tabs == "None";
        }
        if sz.elem_type.as_deref() == Some("Pages") {
            return false;
        }
    }
    it.separation.as_deref() == Some("None") || it.representation.as_deref() == Some("None")
}

fn live_pages<'a>(
    cx: &'a Cx<'a>,
    layout: &'a onec_client::FormLayout,
    pages: &'a FormItem,
) -> impl Iterator<Item = &'a FormItem> + 'a {
    cx.items.iter().filter(move |c| {
        c.parent == Some(pages.id)
            && !c.predefined
            && c.visible
            && !user_hidden_created(c)
            && !off_layout(cx, c)
            && layout.shows(&c.name)
    })
}

fn laid_flag85(
    cx: &Cx<'_>,
    layout: &onec_client::FormLayout,
    it: &FormItem,
    hip_collapsed: bool,
    depth: u32,
) -> bool {
    if depth > 32 {
        return false;
    }
    let own = layout.sizes.get(&it.name);
    let elem_type = own.and_then(|s| s.elem_type.as_deref());
    match elem_type {
        Some("Table" | "TextDoc" | "Calendar" | "Period") => return true,
        Some("Pages") => {
            if !pages_tabs_none(layout, it) {
                return true;
            }
            return live_pages(cx, layout, it)
                .any(|c| laid_flag85(cx, layout, c, hip_collapsed, depth + 1));
        }
        Some("TextBox") => return own.is_some_and(|s| s.multi_line),
        Some(
            "Moxel" | "HTML" | "FormattedDoc" | "Planner" | "Chart" | "GanttChart" | "Dendrogram"
            | "Flowchart" | "GeographicalMap" | "PDFDocument" | "Image",
        ) => return laid_rows_at(cx, layout, it, hip_collapsed, depth) > 1,
        Some("ProgressBar" | "TrackBar") => {
            return own.and_then(|s| s.orientation.as_deref()) == Some("Vertical");
        }
        Some("Tumbler") => {
            if is_v85(cx) {
                return false;
            }
            return laid_rows_at(cx, layout, it, hip_collapsed, depth) > 1;
        }
        Some("RadioGroup") => {
            if laid_rows_at(cx, layout, it, hip_collapsed, depth) > 1 {
                return true;
            }
            let items = own.map_or(0, |s| s.radio_items);
            if items <= 1 {
                return false;
            }
            return own.is_some_and(|s| {
                s.orientation.as_deref() == Some("Vertical") || s.columns_count == Some(1)
            });
        }
        Some(
            "Label"
            | "CheckBox"
            | "Switcher"
            | "Button"
            | "CommandBar"
            | "ViewStatus"
            | "TableColumn"
            | "TableColumnsGroup"
            | "HippoLayHierarchyPanel"
            | "HippoLayVerticalScrollPanel",
        ) => {
            return false;
        }
        Some("LogGroup" | "Page" | "SeparatePanel" | "Panel" | "Form") => {
            if laid_size(layout, it)
                .and_then(|s| s.height)
                .is_some_and(|h| h > 0)
            {
                return false;
            }
            return shown_children(cx, it)
                .filter(|c| layout.shows(&c.name))
                .any(|c| laid_flag85(cx, layout, c, hip_collapsed, depth + 1));
        }
        _ => {}
    }
    if it.tag == "table" {
        return true;
    }
    match it.kind.as_deref() {
        Some("TextDocumentField" | "CalendarField" | "PeriodField") => true,
        Some("Pages") => {
            if !pages_tabs_none(layout, it) {
                true
            } else {
                live_pages(cx, layout, it)
                    .any(|c| laid_flag85(cx, layout, c, hip_collapsed, depth + 1))
            }
        }
        Some("InputField") => own.is_some_and(|s| s.multi_line),
        Some(
            "SpreadSheetDocumentField"
            | "SpreadsheetDocumentField"
            | "HTMLDocumentField"
            | "FormattedDocumentField"
            | "PlannerField"
            | "ChartField"
            | "GanttChartField"
            | "DendrogramField"
            | "GraphicalSchemaField"
            | "GeographicalSchemaField"
            | "PictureField"
            | "Picture",
        ) => laid_rows_at(cx, layout, it, hip_collapsed, depth) > 1,
        Some("ProgressBarField" | "TrackBarField") => {
            own.and_then(|s| s.orientation.as_deref()) == Some("Vertical")
        }
        Some("UsualGroup" | "Page") => {
            if laid_size(layout, it)
                .and_then(|s| s.height)
                .is_some_and(|h| h > 0)
            {
                return false;
            }
            shown_children(cx, it)
                .filter(|c| layout.shows(&c.name))
                .any(|c| laid_flag85(cx, layout, c, hip_collapsed, depth + 1))
        }
        _ => false,
    }
}

fn group_has_element(cx: &Cx<'_>, d: &Item) -> bool {
    if !shown(cx, d) {
        return false;
    }
    let titled = d.props.show_title != Some(false) && d.props.title.is_some();
    let (behavior, back) = cx.groups.get(&d.name).cloned().unwrap_or_default();
    let item = cx.items.iter().find(|i| i.name == d.name);
    let layout = cx.view.layout.as_ref();
    let v85 = is_v85(cx);
    let live_back = item.is_some_and(|g| g.has_back_color)
        || layout.is_some_and(|l| l.group_back_color.contains(&d.name));
    let scroll_or_card = layout.is_some_and(|l| {
        (behavior.as_deref() != Some("PopUp") && l.group_scroll_on_compress.contains(&d.name))
            || l.group_separate_panel.contains(&d.name)
            || (v85
                && (l.group_show_as_card.contains(&d.name)
                    || l.group_collapsible_btn_in_parent.contains(&d.name)))
    });
    let repr_control = item.is_some_and(|g| {
        has_visible_content_child(cx, g)
            && !in_hidden_group(cx, g)
            && !in_collapsed(cx, g)
            && !emptied_group(cx, g)
            && group_repr_has_control(cx, g, behavior.as_deref())
    });
    let live_fixed_width = item.is_some_and(|it| {
        it.width.is_some_and(|w| w > 0)
            && it.hor_stretch != Some(true)
            && !in_hidden_group(cx, it)
            && !in_collapsed(cx, it)
            && !emptied_group(cx, it)
    });
    if titled
        || matches!(behavior.as_deref(), Some("Collapsible" | "PopUp"))
        || back
        || live_back
        || scroll_or_card
        || repr_control
    {
        return true;
    }
    let horizontal = !matches!(d.props.group, None | Some(form_model::GroupKind::Vertical));
    if let Some(v) = item.and_then(|g| laid_element(cx, g, horizontal)) {
        return v;
    }
    if live_fixed_width {
        let own = item.and_then(|g| g.width).unwrap_or(0);
        let filled = item.is_some_and(|g| {
            shown_children(cx, g).any(|c| {
                c.tag == "group"
                    && c.kind.as_deref() == Some("UsualGroup")
                    && c.hor_stretch == Some(false)
                    && c.width.is_some_and(|w| w >= own)
            })
        });
        return !filled;
    }
    !v85 && horizontal && item.is_some_and(|g| child_rows(cx, g).filter(|r| *r >= 2).count() >= 2)
}

fn shown_children<'a>(cx: &'a Cx<'a>, g: &'a FormItem) -> impl Iterator<Item = &'a FormItem> + 'a {
    cx.items.iter().filter(move |c| {
        c.parent == Some(g.id)
            && !c.predefined
            && c.visible
            && !user_hidden_created(c)
            && shown_page(cx, c)
            && !off_layout(cx, c)
    })
}

fn laid_element(cx: &Cx<'_>, g: &FormItem, horizontal: bool) -> Option<bool> {
    let layout = cx.view.layout.as_ref()?;
    let own = layout.sizes.get(&g.name)?;
    let children: Vec<&FormItem> = shown_children(cx, g)
        .filter(|c| layout.shows(&c.name))
        .collect();
    let unsized_field = |c: &&FormItem| {
        c.tag == "field"
            && !matches!(
                c.kind.as_deref(),
                Some("CheckBoxField" | "LabelField" | "ProgressBarField" | "TrackBarField")
            )
            && !layout.sizes.get(&c.name).is_some_and(|s| s.sized)
            && !layout
                .sizes
                .get(&format!("{}#richGroup", c.name))
                .is_some_and(|s| s.sized)
    };
    if children.is_empty()
        || children.iter().any(|c| {
            !layout.sizes.contains_key(&c.name)
                && !layout.sizes.contains_key(&format!("{}#richGroup", c.name))
                && !matches!(
                    c.kind.as_deref(),
                    Some("CheckBoxField" | "LabelField" | "ProgressBarField" | "TrackBarField")
                )
        })
        || laid_fields(cx, layout, g, 0).iter().any(unsized_field)
    {
        return None;
    }
    if let Some(w) = own.width {
        let widths: Option<Vec<u32>> = children
            .iter()
            .map(|c| laid_width(cx, layout, c, 0))
            .collect();
        let content = widths.map(|w| {
            if horizontal {
                w.iter().sum::<u32>() + w.len().saturating_sub(1) as u32
            } else {
                w.into_iter().max().unwrap_or(0)
            }
        })?;
        if content < w {
            return Some(true);
        }
    }
    let hip_collapsed = has_hip_descendant(cx, layout, g, 0)
        && hip_target_width(cx, layout, g)
            .is_some_and(|target| laid_min_width(cx, layout, g, 0).is_some_and(|w| w > target));
    let eff_horizontal =
        horizontal && !(hip_collapsed && g.grouping.as_deref() == Some("HorizontalIfPossible"));
    if let Some(h) = own.height {
        let content_h: u32 = if eff_horizontal {
            children
                .iter()
                .map(|c| laid_rows_at(cx, layout, c, hip_collapsed, 0))
                .max()
                .unwrap_or(0)
        } else {
            children
                .iter()
                .map(|c| laid_rows_at(cx, layout, c, hip_collapsed, 0))
                .sum()
        };
        if content_h < h {
            return Some(true);
        }
    }
    let spacing = if eff_horizontal {
        own.hor_spacing.as_deref()
    } else {
        own.ver_spacing.as_deref()
    };
    let direct_hsp = |c: &FormItem| {
        c.tag != "group"
            && !layout.sizes.contains_key(&format!("{}#title", c.name))
            && (layout
                .sizes
                .get(&format!("{}#richGroup", c.name))
                .is_some_and(|s| s.hor_stretch_priority)
                || layout
                    .sizes
                    .get(&c.name)
                    .is_some_and(|s| s.hor_stretch_priority))
    };
    if is_v85(cx) {
        if spacing == Some("None") {
            return Some(false);
        }
        let allow_spl = !matches!(spacing, Some("None" | "Half"));
        let is_collapsible = |c: &FormItem| {
            layout
                .sizes
                .get(&c.name)
                .and_then(|s| s.behavior.as_deref())
                == Some("Collapsible")
                || c.behavior.as_deref() == Some("Collapsible")
                || cx.groups.get(&c.name).and_then(|(b, _)| b.as_deref()) == Some("Collapsible")
        };
        let is_btn_in_parent = |c: &FormItem| {
            is_collapsible(c) && layout.group_collapsible_btn_in_parent.contains(&c.name)
        };
        for (idx, p) in children.windows(2).enumerate() {
            if !eff_horizontal && (is_btn_in_parent(p[1]) || (idx == 0 && is_btn_in_parent(p[0]))) {
                continue;
            }
            if allow_spl {
                let spl = if eff_horizontal {
                    !(direct_hsp(p[0]) || direct_hsp(p[1]))
                        && laid_soft_stretch(cx, layout, p[0], true, 0)
                        && laid_soft_stretch(cx, layout, p[1], true, 0)
                        && (laid_flag85(cx, layout, p[0], hip_collapsed, 0)
                            || laid_flag85(cx, layout, p[1], hip_collapsed, 0))
                } else {
                    laid_soft_stretch(cx, layout, p[0], false, 0)
                        && laid_soft_stretch(cx, layout, p[1], false, 0)
                };
                if spl {
                    return Some(true);
                }
            }
            let has_line = if eff_horizontal {
                is_collapsible(p[0])
                    || is_collapsible(p[1])
                    || layout.group_show_as_card.contains(&p[0].name)
            } else {
                (is_collapsible(p[0]) && !is_btn_in_parent(p[0]))
                    || layout.group_show_as_card.contains(&p[0].name)
            };
            if has_line {
                return Some(true);
            }
        }
        return Some(false);
    }
    if matches!(spacing, Some("None" | "Half" | "Single")) {
        return Some(false);
    }
    let can_split = |a: &FormItem, b: &FormItem| {
        if !laid_soft_stretch(cx, layout, a, eff_horizontal, 0)
            || !laid_soft_stretch(cx, layout, b, eff_horizontal, 0)
        {
            return false;
        }
        if eff_horizontal && (direct_hsp(a) || direct_hsp(b)) {
            return false;
        }
        laid_rows_at(cx, layout, a, hip_collapsed, 0) >= 2
            && laid_rows_at(cx, layout, b, hip_collapsed, 0) >= 2
    };
    Some(children.windows(2).any(|p| can_split(p[0], p[1])))
}

fn has_hip_descendant(
    cx: &Cx<'_>,
    layout: &onec_client::FormLayout,
    it: &FormItem,
    depth: u32,
) -> bool {
    if depth > 32 {
        return false;
    }
    if matches!(it.kind.as_deref(), Some("UsualGroup" | "Page"))
        && it.grouping.as_deref() == Some("HorizontalIfPossible")
    {
        return true;
    }
    if matches!(it.kind.as_deref(), Some("UsualGroup" | "Page" | "Pages")) {
        return shown_children(cx, it)
            .filter(|c| layout.shows(&c.name))
            .any(|c| has_hip_descendant(cx, layout, c, depth + 1));
    }
    false
}

fn hip_target_width(cx: &Cx<'_>, layout: &onec_client::FormLayout, g: &FormItem) -> Option<u32> {
    let mut best = layout.form_width.filter(|&w| w > 0);
    let mut cur = Some(g);
    let mut depth = 0u32;
    while let Some(it) = cur {
        if depth > 32 {
            break;
        }
        if let Some(w) = layout
            .sizes
            .get(&it.name)
            .and_then(|s| s.width)
            .filter(|&w| w > 0)
        {
            best = Some(best.map_or(w, |b| b.min(w)));
        }
        cur = it.parent.and_then(|p| cx.items.iter().find(|i| i.id == p));
        depth += 1;
    }
    best
}

fn title_min_width(layout: &onec_client::FormLayout, name: &str) -> u32 {
    let Some(t) = layout.titles.get(name) else {
        return 0;
    };
    let wraps = layout
        .sizes
        .get(&format!("{name}#title"))
        .is_some_and(|s| s.width_depended_height);
    if wraps {
        t.split_whitespace().map(text_width).max().unwrap_or(0)
    } else {
        text_width(t)
    }
}

fn laid_min_width(
    cx: &Cx<'_>,
    layout: &onec_client::FormLayout,
    it: &FormItem,
    depth: u32,
) -> Option<u32> {
    if depth > 32 {
        return None;
    }
    let size = layout.sizes.get(&it.name);
    if it.tag == "group"
        && let Some(w) = size.and_then(|s| s.width)
    {
        return Some(w);
    }
    if it.tag == "field" {
        if it.kind.as_deref() == Some("CheckBoxField") {
            return Some(3 + title_min_width(layout, &it.name));
        }
        let hor_stretches = size
            .and_then(|s| s.stretch.as_deref())
            .is_some_and(|st| matches!(st, "Hor" | "Any"));
        let base = if hor_stretches {
            size.and_then(|s| s.min_width.filter(|&m| m > 0).or(s.width))
        } else {
            size.and_then(|s| s.width.or_else(|| s.min_width.filter(|&m| m > 0)))
        };
        if let Some(w) = base {
            let title = if it.title_location.as_deref() != Some("None") {
                let tw = title_min_width(layout, &it.name);
                if tw > 0 { tw + 1 } else { 0 }
            } else {
                0
            };
            return Some(w + 1 + title + 2 * size.map_or(0, |s| s.buttons));
        }
    }
    if it.tag == "table" {
        return laid_size(layout, it).and_then(|s| s.min_width.filter(|&m| m > 0).or(s.width));
    }
    if it.tag == "decoration" && it.kind.as_deref() == Some("Label") {
        let text = layout
            .titles
            .get(&it.name)
            .or(it.title.as_ref())
            .map_or("", String::as_str);
        if text.is_empty() {
            return Some(0);
        }
        let sz = laid_size(layout, it);
        if let Some(m) = sz.as_ref().and_then(|s| s.min_width).filter(|&m| m > 0) {
            return Some(m);
        }
        if sz.as_ref().is_some_and(|s| {
            s.width_depended_height
                || s.stretch
                    .as_deref()
                    .is_some_and(|st| matches!(st, "Hor" | "Any"))
        }) {
            return Some(text.split_whitespace().map(text_width).max().unwrap_or(0));
        }
        return laid_width(cx, layout, it, depth);
    }
    match it.kind.as_deref() {
        Some("UsualGroup" | "Page" | "Pages") => {
            let pages = it.kind.as_deref() == Some("Pages");
            let w: Option<Vec<u32>> = cx
                .items
                .iter()
                .filter(|c| {
                    c.parent == Some(it.id)
                        && !c.predefined
                        && (if pages {
                            true
                        } else {
                            shown_children(cx, it).any(|x| x.id == c.id)
                        })
                })
                .filter(|c| layout.shows(&c.name))
                .map(|c| laid_min_width(cx, layout, c, depth + 1))
                .collect();
            let w = w?;
            let horizontal = matches!(it.kind.as_deref(), Some("UsualGroup" | "Page"))
                && !matches!(it.grouping.as_deref(), None | Some("Vertical"));
            Some(if horizontal {
                w.iter().sum::<u32>() + w.len().saturating_sub(1) as u32
            } else {
                w.into_iter().max().unwrap_or(0)
            })
        }
        _ => laid_width(cx, layout, it, depth),
    }
}

fn text_width(t: &str) -> u32 {
    (t.chars().count() as u32 * 3).div_ceil(5)
}

fn laid_fields<'a>(
    cx: &'a Cx<'a>,
    layout: &onec_client::FormLayout,
    g: &'a FormItem,
    depth: u32,
) -> Vec<&'a FormItem> {
    if depth > 32 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for c in shown_children(cx, g).filter(|c| layout.shows(&c.name)) {
        if c.tag == "field" {
            out.push(c);
        } else if c.tag != "table" {
            out.extend(laid_fields(cx, layout, c, depth + 1));
        }
    }
    out
}

fn laid_rows_at(
    cx: &Cx<'_>,
    layout: &onec_client::FormLayout,
    it: &FormItem,
    hip_collapsed: bool,
    depth: u32,
) -> u32 {
    if depth > 32 {
        return 0;
    }
    let rich_plcm = layout
        .sizes
        .get(&format!("{}#richGroup", it.name))
        .and_then(|s| s.title_plcm.as_deref());
    let apply_rich = |r: u32| -> u32 {
        if r >= 2 {
            r
        } else if matches!(rich_plcm, Some("Top" | "Bottom")) {
            2
        } else {
            r
        }
    };
    if let Some(h) = laid_size(layout, it)
        .and_then(|s| s.height)
        .filter(|&h| h > 0)
    {
        return apply_rich(h) + group_repr_extra_rows(layout, it);
    }
    if it.tag == "table" {
        return layout
            .sizes
            .get(&it.name)
            .and_then(|s| s.height_in_table_rows)
            .filter(|&h| h > 0)
            .unwrap_or(99);
    }
    match it.kind.as_deref() {
        Some("Pages") => {
            if !pages_tabs_none(layout, it) {
                2
            } else {
                live_pages(cx, layout, it)
                    .map(|c| laid_rows_at(cx, layout, c, hip_collapsed, depth + 1))
                    .max()
                    .unwrap_or(0)
            }
        }
        Some("UsualGroup" | "Page") => {
            let rows = shown_children(cx, it)
                .filter(|c| layout.shows(&c.name))
                .map(|c| laid_rows_at(cx, layout, c, hip_collapsed, depth + 1));
            let vertical = matches!(it.grouping.as_deref(), None | Some("Vertical"))
                || (hip_collapsed && it.grouping.as_deref() == Some("HorizontalIfPossible"));
            let base = if vertical {
                rows.sum()
            } else {
                rows.max().unwrap_or(0)
            };
            base + group_repr_extra_rows(layout, it)
        }
        Some("Label") if it.tag == "decoration" => {
            let text = layout
                .titles
                .get(&it.name)
                .or(it.title.as_ref())
                .map(String::as_str)
                .unwrap_or("");
            let wrap = laid_size(layout, it)
                .and_then(|s| s.width.or(s.max_width))
                .filter(|&w| w > 0);
            let mut lines: u32 = 0;
            for part in text.split('\n') {
                let len = part.trim_end_matches('\r').chars().count() as u32;
                lines += match wrap {
                    Some(w) if len > 0 => len.div_ceil(w),
                    _ => 1,
                };
            }
            let lines = lines.max(1);
            match laid_size(layout, it)
                .and_then(|s| s.max_height)
                .filter(|&m| m > 0)
            {
                Some(m) => lines.min(m),
                None => lines,
            }
        }
        Some("Hyperlink") if it.tag == "button" => {
            let text = layout
                .titles
                .get(&it.name)
                .or(it.title.as_ref())
                .map(String::as_str)
                .unwrap_or("");
            let text_sz = layout.sizes.get(&format!("{}#text", it.name));
            let own_sz = laid_size(layout, it);
            let wrap = own_sz
                .as_ref()
                .and_then(|s| s.width.or(s.max_width))
                .or_else(|| text_sz.and_then(|s| s.width.or(s.max_width)))
                .filter(|&w| w > 0);
            let mut lines: u32 = 0;
            for part in text.split('\n') {
                let len = part.trim_end_matches('\r').chars().count() as u32;
                lines += match wrap {
                    Some(w) if len > 0 => len.div_ceil(w),
                    _ => 1,
                };
            }
            let lines = lines.max(1);
            let max_h = own_sz
                .as_ref()
                .and_then(|s| s.max_height)
                .or_else(|| text_sz.and_then(|s| s.max_height))
                .filter(|&m| m > 0);
            apply_rich(match max_h {
                Some(m) => lines.min(m),
                None => lines,
            })
        }
        _ if it.tag == "button" => apply_rich(1),
        _ if it.tag == "field" => apply_rich(1),
        _ => 0,
    }
}

fn laid_soft_stretch(
    cx: &Cx<'_>,
    layout: &onec_client::FormLayout,
    it: &FormItem,
    horizontal: bool,
    depth: u32,
) -> bool {
    if depth > 32 {
        return false;
    }
    let axis_stretches = |s: &str| {
        if horizontal {
            matches!(s, "Hor" | "Any")
        } else {
            matches!(s, "Ver" | "Any")
        }
    };
    let size = layout.sizes.get(&it.name);
    match it.kind.as_deref() {
        Some("UsualGroup" | "Page" | "Pages") => {
            let explicit = if horizontal {
                size.and_then(|s| s.hor_stretch)
            } else {
                size.and_then(|s| s.ver_stretch)
            };
            explicit.unwrap_or_else(|| {
                shown_children(cx, it)
                    .filter(|c| layout.shows(&c.name))
                    .any(|c| laid_soft_stretch(cx, layout, c, horizontal, depth + 1))
            })
        }
        _ if it.tag == "table" => {
            let explicit_off = if horizontal {
                size.and_then(|s| s.hor_stretch) == Some(false)
            } else {
                size.and_then(|s| s.ver_stretch) == Some(false)
            };
            !explicit_off
                && laid_size(layout, it)
                    .and_then(|s| s.stretch)
                    .as_deref()
                    .is_none_or(axis_stretches)
        }
        _ => {
            if horizontal {
                if let Some(own) = size
                    && let Some(st) = own.stretch.as_deref()
                {
                    if !axis_stretches(st) {
                        return false;
                    }
                    if own.hor_stretch_priority
                        && (!own.show_data
                            && own.content_stretchable_mode
                            && !own.collapsible_group_title)
                    {
                        return false;
                    }
                    return true;
                }
                let title_node = layout.sizes.get(&format!("{}#title", it.name));
                if let Some(t) = title_node {
                    return t.stretch.as_deref().is_some_and(axis_stretches)
                        && !(t.hor_stretch_priority
                            && t.content_stretchable_mode
                            && !t.collapsible_group_title);
                }
                laid_size(layout, it)
                    .and_then(|s| s.stretch)
                    .as_deref()
                    .is_some_and(axis_stretches)
            } else {
                if is_v85(cx)
                    && it.tag == "field"
                    && (size.and_then(|s| s.elem_type.as_deref()) == Some("TextBox")
                        || it.kind.as_deref() == Some("InputField"))
                    && !size.is_some_and(|s| s.multi_line)
                {
                    return false;
                }
                laid_size(layout, it)
                    .and_then(|s| s.stretch)
                    .as_deref()
                    .is_some_and(axis_stretches)
            }
        }
    }
}

fn laid_size(
    layout: &onec_client::FormLayout,
    it: &FormItem,
) -> Option<onec_client::formcall::ItemSize> {
    let rich = layout.sizes.get(&format!("{}#richGroup", it.name));
    let own = layout.sizes.get(&it.name);
    match (rich, own) {
        (None, None) => None,
        (r, o) => {
            let mut s = r.or(o).cloned().unwrap_or_default();
            if let (Some(r), Some(o)) = (r, o) {
                s.height = r.height.or(o.height);
                s.width = r.width.or(o.width);
                s.min_width = r.min_width.or(o.min_width);
                s.max_width = r.max_width.or(o.max_width);
                s.max_height = r.max_height.or(o.max_height);
                s.stretch = r.stretch.clone().or_else(|| o.stretch.clone());
                s.height_in_table_rows = r.height_in_table_rows.or(o.height_in_table_rows);
                s.sized = r.sized || o.sized;
            }
            Some(s)
        }
    }
}

fn laid_width(
    cx: &Cx<'_>,
    layout: &onec_client::FormLayout,
    it: &FormItem,
    depth: u32,
) -> Option<u32> {
    if depth > 32 {
        return None;
    }
    let size = layout.sizes.get(&it.name);
    if let Some(w) = size.and_then(|s| s.width) {
        if it.tag == "group" {
            return Some(w);
        }
        let title = match it.tag.as_str() {
            "field" if it.title_location.as_deref() != Some("None") => {
                layout.titles.get(&it.name).map_or(0, |t| text_width(t) + 1)
            }
            _ => 0,
        };
        return Some(w + 1 + title + 2 * size.map_or(0, |s| s.buttons));
    }
    if it.kind.as_deref() == Some("CheckBoxField") {
        return Some(3 + layout.titles.get(&it.name).map_or(0, |t| text_width(t)));
    }
    if it.tag == "decoration" && it.kind.as_deref() == Some("Label") {
        let text = layout
            .titles
            .get(&it.name)
            .or(it.title.as_ref())
            .map_or("", String::as_str);
        if text.is_empty() {
            return Some(0);
        }
        let sz = laid_size(layout, it);
        if sz
            .as_ref()
            .and_then(|s| s.stretch.as_deref())
            .is_some_and(|st| matches!(st, "Hor" | "Any"))
        {
            return None;
        }
        let raw = text.lines().map(text_width).max().unwrap_or(0);
        return Some(match sz.and_then(|s| s.max_width).filter(|&m| m > 0) {
            Some(m) => raw.min(m),
            None => raw,
        });
    }
    match it.kind.as_deref() {
        Some("UsualGroup" | "Page" | "Pages") => {
            let pages = it.kind.as_deref() == Some("Pages");
            let w: Option<Vec<u32>> = cx
                .items
                .iter()
                .filter(|c| {
                    c.parent == Some(it.id)
                        && !c.predefined
                        && (if pages {
                            true
                        } else {
                            shown_children(cx, it).any(|x| x.id == c.id)
                        })
                })
                .filter(|c| layout.shows(&c.name))
                .map(|c| laid_width(cx, layout, c, depth + 1))
                .collect();
            let w = w?;
            let horizontal = matches!(it.kind.as_deref(), Some("UsualGroup" | "Page"))
                && !matches!(it.grouping.as_deref(), None | Some("Vertical"));
            Some(if horizontal {
                w.iter().sum::<u32>() + w.len().saturating_sub(1) as u32
            } else {
                w.into_iter().max().unwrap_or(0)
            })
        }
        _ => None,
    }
}

fn user_hidden_created(it: &FormItem) -> bool {
    it.created && it.user_visible == Some(false)
}

fn created_group_has_element(cx: &Cx<'_>, it: &FormItem) -> bool {
    if !it.visible || user_hidden_created(it) || !has_visible_content_child(cx, it) {
        return false;
    }
    let titled = it.show_title != Some(false) && (it.title.is_some() || it.created);
    let layout = cx.view.layout.as_ref();
    let v85 = is_v85(cx);
    let live_back =
        it.has_back_color || layout.is_some_and(|l| l.group_back_color.contains(&it.name));
    let scroll_or_card = layout.is_some_and(|l| {
        (it.behavior.as_deref() != Some("PopUp") && l.group_scroll_on_compress.contains(&it.name))
            || l.group_separate_panel.contains(&it.name)
            || (v85
                && (l.group_show_as_card.contains(&it.name)
                    || l.group_collapsible_btn_in_parent.contains(&it.name)))
    });
    if titled
        || matches!(it.behavior.as_deref(), Some("Collapsible" | "PopUp"))
        || group_repr_has_control(cx, it, it.behavior.as_deref())
        || live_back
        || scroll_or_card
    {
        return true;
    }
    match it.grouping.as_deref() {
        None | Some("Vertical") => laid_element(cx, it, false).unwrap_or(false),
        Some(_) => laid_element(cx, it, true)
            .unwrap_or_else(|| !v85 && child_rows(cx, it).filter(|r| *r >= 2).count() >= 2),
    }
}

fn shown_page(cx: &Cx<'_>, it: &FormItem) -> bool {
    if it.kind.as_deref() != Some("Page") {
        return true;
    }
    let Some(group) = it.parent.and_then(|p| cx.items.iter().find(|x| x.id == p)) else {
        return true;
    };
    let tabless = match cx.desc.and_then(|d| d.find(&group.name)) {
        Some(g) => g.props.pages_representation.as_deref() == Some("None"),
        None => group.separation.as_deref() == Some("None"),
    };
    if !tabless {
        return true;
    }
    current_page(cx, group).as_deref() == Some(it.name.as_str())
}

fn current_page(cx: &Cx<'_>, group: &FormItem) -> Option<String> {
    cx.view
        .current
        .as_ref()
        .and_then(|c| {
            c.pages
                .iter()
                .find(|(g, _)| g == &group.name)
                .map(|(_, p)| p.clone())
        })
        .or_else(|| {
            cx.items
                .iter()
                .find(|x| x.parent == Some(group.id) && x.kind.as_deref() == Some("Page"))
                .map(|x| x.name.clone())
        })
}

fn titled_by_name(
    desc: &FormDesc,
    item: &Item,
    in_table: bool,
    layout: Option<&onec_client::FormLayout>,
) -> bool {
    if in_table || item.props.title.is_some() {
        return false;
    }
    match item.kind {
        ItemKind::Button => {
            if layout.is_some_and(|l| l.picture_buttons.contains(&item.name)) {
                return true;
            }
            let cmd = item.props.command_name.as_deref().and_then(|c| {
                let name = c
                    .strip_prefix("Form.Command.")
                    .or_else(|| c.strip_prefix("Форма.Команда."))?;
                desc.commands
                    .iter()
                    .find(|x| crate::names::same(&x.name, name))
            });
            let btn_repr = item.props.representation.as_deref();
            let cmd_repr = cmd.and_then(|c| c.representation.as_deref());
            let is_auto = matches!(btn_repr, None | Some("Auto"));
            let has_pic = item.props.picture.is_some() || cmd.is_some_and(|c| c.picture.is_some());
            match item.props.button_type.as_deref() {
                Some("UsualButton") => {
                    btn_repr == Some("Picture")
                        || (is_auto && cmd_repr == Some("Picture") && has_pic)
                }
                Some("Hyperlink") => {
                    (btn_repr == Some("Picture") || (is_auto && cmd_repr == Some("Picture")))
                        && has_pic
                }
                _ => false,
            }
        }
        _ => item.props.title_location == Some(form_model::TitleLocation::None),
    }
}

fn table_part(it: &FormItem) -> bool {
    matches!(
        it.tag.as_str(),
        "contextMenu"
            | "contextMenuRef"
            | "autoCommandBar"
            | "searchStringRepresentationRef"
            | "viewStatusRepresentationRef"
            | "searchControlRef"
    )
}

fn walk(cx: &Cx<'_>, out: &mut Vec<J>, parent: Option<i64>, depth: u32, in_table: bool) {
    walk_live(cx, out, parent, depth, in_table, true);
}

fn walk_live(
    cx: &Cx<'_>,
    out: &mut Vec<J>,
    parent: Option<i64>,
    depth: u32,
    in_table: bool,
    parent_live: bool,
) {
    let mut children: Vec<&FormItem> = cx.items.iter().filter(|i| i.parent == parent).collect();
    if in_table {
        children.sort_by_key(|i| (!table_part(i), i.tag != "extTooltip"));
    } else {
        children.sort_by_key(|i| i.tag != "extTooltip");
    }
    for it in children {
        if !listed(it, cx.items, platform_form(cx)) && search_history_title(cx, it).is_none() {
            continue;
        }
        let Some((t, kind)) = kind_of(it) else {
            out.push(json!({"d": depth, "name": it.name, "t": "?", "kind": format!("<{} {:?}>", it.tag, it.kind)}));
            continue;
        };
        let d_item = cx.desc.and_then(|d| d.find(&it.name));
        if placed_nowhere(cx, it) {
            continue;
        }
        if it.tag == "extTooltip" {
            let parent_item = it
                .parent
                .and_then(|pid| cx.items.iter().find(|x| x.id == pid));
            let in_ctrl_map = parent_live
                && it.visible
                && !in_hidden_group(cx, it)
                && !in_collapsed(cx, it)
                && parent_item.is_some_and(|p| tooltip_repres_shown(p.tooltip_repres.as_deref()));
            out.push(json!({
                "d": depth,
                "t": t,
                "name": it.name,
                "title": ext_tooltip_text(it),
                "kind": kind,
                "visible": in_ctrl_map,
                "enabled": in_ctrl_map && it.enabled,
                "readonly": true,
            }));
            continue;
        }
        if it.tag == "addition" {
            let live = match cx.view.layout.as_ref() {
                Some(l) if l.has_typed_elems() => {
                    l.has_form_item(&it.name)
                        && it.visible
                        && !in_hidden_group(cx, it)
                        && !any_ancestor_hidden(cx, it)
                        && !in_collapsed(cx, it)
                }
                _ => !platform_form(cx),
            };
            let string = kind == "Отображение строки поиска" && live;
            let title = it
                .title
                .clone()
                .or_else(|| {
                    cx.view
                        .layout
                        .as_ref()
                        .and_then(|l| l.titles.get(&it.name))
                        .cloned()
                })
                .unwrap_or_else(|| it.name.clone());
            out.push(json!({
                "d": depth, "t": t, "name": it.name, "kind": kind,
                "title": title,
                "visible": false,
                "enabled": if string { J::Null } else { json!(false) },
                "readonly": if string { J::Null } else { json!(true) },
            }));
            walk_live(cx, out, Some(it.id), depth + 1, in_table, false);
            continue;
        }
        if d_item.is_some_and(|d| {
            d.kind == ItemKind::Button && d.props.command_name.as_deref() == Some("0")
        }) {
            continue;
        }
        let layout = cx.view.layout.as_ref();
        let item_off_layout = off_layout(cx, it);
        let under_search = it.tag == "button"
            && it.title.is_none()
            && search_control_of(it, cx.items).is_some_and(|sc| {
                !table_of(cx, it).is_some_and(|(ti, t)| dynamic_list(cx, Some(ti), t))
                    || layout.is_some_and(|l| l.has_typed_elems() && !l.has_form_item(&sc.name))
            })
            && !layout.is_some_and(|l| l.has_form_item(&it.name));
        let no_window = matches!(
            it.tag.as_str(),
            "searchStringRepresentationRef" | "viewStatusRepresentationRef" | "searchControlRef"
        );
        let in_off_layout_table = in_table
            && table_of(cx, it).is_some_and(|(table, _)| {
                off_layout(cx, table)
                    || !table.visible
                    || in_hidden_group(cx, table)
                    || any_ancestor_hidden(cx, table)
                    || in_collapsed(cx, table)
            });
        let off_column = item_off_layout
            && in_table
            && it.tag == "field"
            && (in_off_layout_table
                || user_hidden(d_item)
                || user_hidden_column(cx, it)
                || it.user_visible == Some(false)
                || table_of(cx, it).is_some_and(|(ti, t)| dynamic_list(cx, Some(ti), t)));
        let off = (item_off_layout && !off_column) || no_window;
        let folded = in_collapsed(cx, it) || emptied_group(cx, it) || empty_titled_group(cx, it);
        let plain_platform_group =
            platform_usual_group(cx, it) && it.separation.as_deref() == Some("None");
        let in_hidden = !in_table
            && !plain_platform_group
            && (matches!(t, "field" | "decoration" | "table")
                || matches!(it.kind.as_deref(), Some("UsualGroup" | "Page"))
                || (t == "button" && matches!(kind, "Обычная кнопка" | "Гиперссылка")))
            && in_hidden_group(cx, it);
        let bar_veiled = it.kind.as_deref() == Some("CommandBar")
            && !under_bar_or_table(cx, it)
            && (in_hidden_group(cx, it) || in_collapsed(cx, it));
        let page_veiled = matches!(it.kind.as_deref(), Some("Page" | "Pages"))
            && !under_bar_or_table(cx, it)
            && (in_hidden_group(cx, it) || in_collapsed(cx, it));
        let user_hidden_group =
            it.kind.as_deref() == Some("UsualGroup") && it.user_visible == Some(false);
        let veiled = (in_hidden && t != "group")
            || bar_veiled
            || page_veiled
            || (user_hidden_created(it) && !under_bar_or_table(cx, it));
        let bar_group = matches!(it.kind.as_deref(), Some("Popup" | "ButtonGroup"))
            && under_bar_or_table(cx, it);
        let hidden_own_page = it.kind.as_deref() == Some("Page") && !it.visible;
        let bar_button = t == "button" && under_bar_or_table(cx, it);
        let hidden = ((!it.visible || folded)
            && !in_table
            && !plain_platform_group
            && !bar_group
            && !bar_button
            && !matches!(
                kind,
                "Кнопка командной панели" | "Гиперссылка командной панели" | "Страница"
            ))
            || hidden_own_page
            || veiled
            || user_hidden_group
            || hidden_page(cx, it);
        let plain_group = it.kind.as_deref() == Some("UsualGroup")
            && it
                .separation
                .as_deref()
                .or(d_item.and_then(|d| d.props.representation.as_deref()))
                == Some("None");
        let seen_string = it.tag == "searchStringRepresentationRef" && search_string_seen(cx, it);
        let bar_off = (d_item.is_some_and(|d| matches!(d.kind, ItemKind::CommandBar))
            || it.kind.as_deref() == Some("CommandBar"))
            && !enabled(cx, it, d_item);
        let emptied = it.tag == "decoration"
            && (it.title.as_deref() == Some("")
                || layout
                    .and_then(|l| l.titles.get(&it.name))
                    .is_some_and(|t| t.is_empty()));
        let title = match &it.title {
            _ if emptied => it.name.clone(),
            None if bar_off => String::new(),
            _ if it.tag == "searchControlRef" => search_control_title(cx, it),
            _ if let Some(h) = search_history_title(cx, it) => h,
            Some(t) if it.tag == "searchStringRepresentationRef" && !t.is_empty() => t.clone(),
            _ if it.tag == "searchStringRepresentationRef" => {
                if search_string_in_layout(cx, it) {
                    it.name.clone()
                } else {
                    String::new()
                }
            }
            Some(t) if it.tag == "viewStatusRepresentationRef" && !t.is_empty() => t.clone(),
            _ if it.tag == "viewStatusRepresentationRef"
                && layout.is_some_and(|l| l.has_typed_elems() && !l.has_form_item(&it.name)) =>
            {
                String::new()
            }
            _ if under_search => String::new(),
            Some(t) if it.title_formatted => formatted_text(t),
            Some(t) => t.clone(),
            None if view_status_dropped(cx, it) => String::new(),
            _ if (item_off_layout && !off_column && it.tag != "table") || user_hidden(d_item) => {
                String::new()
            }
            _ if in_table
                && it.tag == "field"
                && d_item.is_some_and(|d| d.props.title.is_none())
                && user_hidden_column(cx, it) =>
            {
                String::new()
            }
            None if item_off_layout => String::new(),
            None if (!it.created || it.created_at_opening)
                && ((it.tag == "button" && layout.is_some_and(|l| !l.has_form_item(&it.name)))
                    || (matches!(
                        it.kind.as_deref(),
                        Some("UsualGroup" | "ButtonGroup" | "ColumnGroup" | "Pages")
                    ) && layout.is_some_and(|l| !l.shows(&it.name)))) =>
            {
                String::new()
            }
            None if in_off_layout_table
                && ((it.tag == "button" && layout.is_some_and(|l| !l.has_form_item(&it.name)))
                    || (it.tag == "group"
                        && !matches!(it.kind.as_deref(), Some("ContextMenu"))
                        && layout.is_some_and(|l| !l.shows(&it.name)))) =>
            {
                String::new()
            }
            None if platform_common_command(cx, it, d_item) => layout
                .and_then(|l| l.titles.get(&it.name))
                .cloned()
                .unwrap_or_default(),
            None if let Some(t) = formatted_document_title(it) => t,
            None if let Some(t) = list_command_title(cx, it) => t,
            None if it.tag == "group"
                && in_context_menu(it, cx.items)
                && table_of(cx, it).is_some_and(|(ti, t)| dynamic_list(cx, Some(ti), t)) =>
            {
                it.name.clone()
            }
            None if let Some(t) = layout.and_then(|l| l.titles.get(&it.name)) => t.clone(),
            None => match (it.tag.as_str(), cx.desc) {
                ("autoCommandBar", _) => "Командная панель".to_string(),
                ("contextMenu" | "contextMenuRef", _) => "Контекстное меню".to_string(),
                (_, Some(d)) if d_item.is_some_and(|i| titled_by_name(d, i, in_table, layout)) => {
                    it.name.clone()
                }
                (_, Some(d)) => default_title_opt(cx.presenter.cfg, d, cx.owner, d_item)
                    .or_else(|| layout.and_then(|l| l.inv_titles.get(&it.name)).cloned())
                    .unwrap_or_else(|| it.name.clone()),
                (_, None) => layout
                    .and_then(|l| l.inv_titles.get(&it.name))
                    .cloned()
                    .unwrap_or_else(|| it.name.clone()),
            },
        };
        let title = if cx.client {
            title
        } else {
            normalize_tm_title(title)
        };
        let mut o = Map::new();
        o.insert("d".into(), json!(depth));
        o.insert("t".into(), json!(t));
        o.insert("name".into(), json!(it.name));
        o.insert("title".into(), json!(title));
        o.insert("kind".into(), json!(kind));
        let show_title_off = it.kind.as_deref() == Some("UsualGroup")
            && (it.show_title == Some(false)
                || d_item.is_some_and(|d| d.props.show_title == Some(false)));
        let hidden_usual_group = in_hidden && it.kind.as_deref() == Some("UsualGroup");
        let vis = if show_title_off && !off {
            it.visible
        } else {
            !off && !folded
                && !veiled
                && !user_hidden_group
                && !bar_off
                && !hidden_usual_group
                && it.visible
                && shown_page(cx, it)
        };
        o.insert("visible".into(), json!(vis));
        let available = !off
            && ((!hidden && !in_hidden) || (plain_group && !veiled))
            && enabled(cx, it, d_item);
        o.insert(
            "enabled".into(),
            if seen_string || searching_status(cx, it) {
                J::Null
            } else {
                json!(available)
            },
        );
        match t {
            "button" => {
                let checked = if let Some((target, _)) = it
                    .command
                    .as_deref()
                    .and_then(onec_client::view_mode_command)
                {
                    !view_mode_table_off_layout(cx, it)
                        && it.check
                        && vis
                        && !under_search
                        && view_mode_target_active(cx, target)
                } else {
                    it.check
                        || (!cx.client
                            && !spreadsheet_window(cx.view)
                            && formatted_document_checked(it))
                };
                o.insert("check".into(), json!(checked));
                if !cx.client && it.name.contains('.') {
                    for k in ["visible", "enabled", "check"] {
                        o.insert(k.into(), J::Null);
                    }
                }
            }
            "group" => {
                let no_element = d_item.is_some_and(|d| {
                    matches!(d.kind, ItemKind::UsualGroup) && !group_has_element(cx, d)
                }) || (d_item.is_none()
                    && managed_usual_group(cx, it)
                    && !created_group_has_element(cx, it));
                let columns_read_only = it.kind.as_deref() == Some("ColumnGroup")
                    && table_of(cx, it).is_some_and(|(table, _)| table.read_only);
                let bar_or_table_ro = matches!(it.kind.as_deref(), Some("ButtonGroup" | "Popup"))
                    && bar_or_table_read_only(cx, it);
                let group_read_only = if it.kind.as_deref() == Some("ColumnGroup") && in_table {
                    columns_read_only || hidden || in_hidden || !available
                } else {
                    it.read_only
                        || no_element
                        || platform_usual_group(cx, it)
                        || off
                        || hidden
                        || in_hidden
                        || columns_read_only
                        || bar_or_table_ro
                        || bar_off
                };
                o.insert("readonly".into(), json!(group_read_only));
                let page = (it.kind.as_deref() == Some("Pages"))
                    .then(|| current_page(cx, it))
                    .flatten();
                o.insert("page".into(), json!(page));
            }
            "table" => {
                o.insert("readonly".into(), json!(it.read_only || hidden || off));
                o.insert("row".into(), J::Null);
            }
            "field" => {
                let column_read_only = in_table
                    && (off_column || user_hidden_column(cx, it) || hidden_column(cx, it))
                    && table_of(cx, it).is_some_and(|(table, _)| table.read_only);
                let in_hidden_table =
                    in_table && table_of(cx, it).is_some_and(|(table, _)| !table.visible);
                let in_group_hidden_table = in_table
                    && !in_hidden_table
                    && table_of(cx, it).is_some_and(|(table, _)| in_hidden_group(cx, table));
                let field_read_only = if in_group_hidden_table || in_off_layout_table || off_column
                {
                    table_of(cx, it).is_some_and(|(table, _)| table.read_only)
                } else {
                    (item_off_layout && !off_column)
                        || hidden
                        || it.read_only
                        || column_read_only
                        || in_hidden_table
                };
                o.insert("readonly".into(), json!(field_read_only));
                let formatted = !cx.client && it.kind.as_deref() == Some("FormattedDocumentField");
                o.insert(
                    "text".into(),
                    if in_hidden_table || in_group_hidden_table || in_off_layout_table {
                        json!("")
                    } else if in_table
                        && (user_hidden_column(cx, it) || it.user_visible == Some(false))
                        && cx.view.editing.iter().any(|(t, _, _)| {
                            table_of(cx, it).is_some_and(|(table, _)| *t == table.name)
                        })
                    {
                        J::Null
                    } else if let Some(t) = in_table.then(|| editor_text(cx, it)).flatten() {
                        json!(t)
                    } else if let Some(t) = in_table
                        .then(|| list_check_text(cx, it, d_item, item_off_layout))
                        .flatten()
                    {
                        json!(t)
                    } else if formatted {
                        formatted_field_text(cx.view, d_item, it, in_table, cx.desc.is_none())
                    } else if let Some(t) = current_data_field_text(cx, it, d_item, in_table) {
                        json!(t)
                    } else {
                        field_text(
                            &cx.presenter,
                            cx.view,
                            d_item,
                            it,
                            in_table,
                            cx.desc.is_none(),
                            cx.today,
                        )
                    },
                );
            }
            _ if seen_string || searching_status(cx, it) => {
                o.insert("readonly".into(), J::Null);
            }
            _ => {
                o.insert(
                    "readonly".into(),
                    json!(off || hidden || it.read_only || t == "decoration"),
                );
            }
        }
        let at = out.len();
        out.push(J::Object(o));
        if matches!(t, "group" | "table" | "decoration" | "addition") {
            let live_inactive_page =
                it.kind.as_deref() == Some("Page") && !off && !folded && !veiled && it.visible;
            let child_live = parent_live && (vis || live_inactive_page) && !in_hidden_group(cx, it);
            walk_live(
                cx,
                out,
                Some(it.id),
                depth + 1,
                in_table || t == "table",
                child_live,
            );
        }
        if t == "table" {
            let disabled = out
                .get(at)
                .is_some_and(|o| o["visible"] == json!(true) && o["enabled"] == json!(false));
            let row = if disabled {
                let text =
                    crate::proto::platform_text("testbase:IDS_TESTBASE_ERROR_DESCR_DISABLED")
                        .unwrap_or_default();
                let title = out
                    .get(at)
                    .and_then(|o| o["title"].as_str())
                    .unwrap_or_default();
                json!(format!("error: {text}({title})"))
            } else {
                row_of(cx, it, out.get(at + 1..).unwrap_or_default())
            };
            if let Some(J::Object(o)) = out.get_mut(at) {
                o.insert("row".into(), row);
            }
        }
    }
}

pub(super) fn russian_name(view: &FormView) -> String {
    if view.form_id.starts_with("urn:form:sys:")
        && let Some(n) = view.names.first()
    {
        return n.clone();
    }
    view.names
        .iter()
        .find(|n| n.contains(".Форма.") || n.starts_with("ОбщаяФорма."))
        .or_else(|| view.names.last())
        .cloned()
        .unwrap_or_default()
}

fn form_owner<'c>(cfg: &'c Configuration, name: &str) -> Option<&'c md_model::MdObject> {
    let (w, n) = match name.split_once(".Форма.") {
        Some((prefix, _)) => prefix.split_once('.')?,
        None => {
            let mut parts = name.split('.');
            let (w, n, role) = (parts.next()?, parts.next()?, parts.next()?);
            if parts.next().is_some() || role.is_empty() {
                return None;
            }
            (w, n)
        }
    };
    let kind = ObjKind::from_word(w)?.md_kind();
    cfg.objects.iter().find(|o| o.kind == kind && o.name == n)
}

pub(super) const LIST_SETTINGS_NAME: &str = "ФормаНастроекДинамическихСписков";

pub(super) fn form(
    app: &Application,
    view: &FormView,
    refs: Option<&onec_client::Presentations>,
    client: bool,
    today: (i64, u32, u32),
) -> J {
    let cfg = &app.model().config;
    let name = russian_name(view);
    let module_form = view.module.as_ref().and_then(|m| {
        m.name
            .strip_suffix(".Форма")
            .or_else(|| m.name.strip_suffix(".Form"))
    });
    let direct_spec = FormSpec::of(app, &name)
        .ok()
        .or_else(|| module_form.and_then(|m| FormSpec::of(app, m).ok()));
    let direct_text = form_text(cfg, &name).or_else(|| module_form.and_then(|m| form_text(cfg, m)));
    let generated = direct_spec
        .is_none()
        .then(|| crate::proto::descr::generated_form_text(cfg, &name))
        .flatten();
    let spec = direct_spec.or_else(|| {
        generated
            .as_deref()
            .and_then(|t| FormSpec::from_text(app, &name, t).ok())
    });
    let desc = spec.as_ref().map(|s| &s.desc);
    let owner = form_owner(cfg, &name);
    let text = direct_text.or(generated);
    let cx = Cx {
        presenter: Presenter { cfg, refs },
        desc,
        owner,
        items: &view.item_states,
        view,
        client,
        groups: text.as_deref().map(group_props).unwrap_or_default(),
        collapsed: text.as_deref().map(collapsed_groups).unwrap_or_default(),
        hidden: text.as_deref().map(hidden_cells).unwrap_or_default(),
        today,
    };
    let mut out = Vec::new();
    walk(&cx, &mut out, None, 0, false);
    let current = view.current.as_ref().and_then(|c| c.item.clone());
    let mut title = view.title.clone().unwrap_or_default();
    if name == LIST_SETTINGS_NAME && title.is_empty() {
        title = crate::proto::sysform_settings::client_title().to_string();
    }
    if view.title_by_code
        && !view.no_auto_title
        && let Some(spec) = spec.as_ref()
        && let Some(shown) = crate::proto::query::shown_code_title(cfg, spec, &name, &title)
    {
        title = shown;
    }
    json!({
        "blocked": false, "current": current, "enabled": true, "items": out, "modified": view.modified,
        "name": name, "readonly": view.read_only, "title": title,
    })
}

pub(super) fn error_of(app: &Application, text: &str, cause: Option<&str>) -> J {
    let t = text.find('{').map(|i| &text[i..]).unwrap_or(text);
    let parsed = t.strip_prefix('{').and_then(|r| {
        let (place, rest) = r.split_once("}: ")?;
        let (module, line) = place.rsplit_once('(')?;
        let line: u32 = line.strip_suffix(')')?.parse().ok()?;
        Some((module.to_string(), line, rest.trim_end().to_string()))
    });
    match parsed {
        Some((module, line, description)) => {
            let source = module_line(app, &module, line);
            let mut e = json!({"description": description, "module": module, "line": line, "source": source});
            if let Some(c) = cause {
                e["cause"] = json!(c);
            }
            e
        }
        None if text.is_empty() && cause.is_some() => {
            json!({
                "description": "",
                "module": "",
                "line": 0,
                "source": "",
                "cause": cause.unwrap_or_default(),
            })
        }
        None => {
            json!({"description": text, "module": J::Null, "line": J::Null, "source": J::Null})
        }
    }
}

fn other_module_line(app: &Application, module: &str, line: u32) -> J {
    if module.ends_with(".МодульКоманды") {
        return crate::proto::cmi::command_module_text(&app.model().config, module)
            .and_then(|t| {
                t.trim_start_matches('\u{feff}')
                    .lines()
                    .nth(line.saturating_sub(1) as usize)
                    .map(str::to_string)
            })
            .map_or(J::Null, |l| json!(l));
    }
    let mut parts = module.splitn(3, '.');
    let (Some(w), Some(n), Some(m)) = (parts.next(), parts.next(), parts.next()) else {
        return J::Null;
    };
    let mkind = match m {
        "Модуль" => md_model::ModuleKind::Module,
        "МодульОбъекта" => md_model::ModuleKind::ObjectModule,
        "МодульМенеджера" => md_model::ModuleKind::ManagerModule,
        "МодульНабораЗаписей" => md_model::ModuleKind::RecordSetModule,
        _ => return J::Null,
    };
    let kind = if w == "ОбщийМодуль" {
        Some(MdKind::CommonModule)
    } else {
        ObjKind::from_word(w).map(ObjKind::md_kind)
    };
    let Some(kind) = kind else {
        return J::Null;
    };
    app.model()
        .config
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == n)
        .and_then(|o| o.modules.iter().find(|x| x.kind == mkind))
        .and_then(|x| {
            x.text()
                .lines()
                .nth(line.saturating_sub(1) as usize)
                .map(str::to_string)
        })
        .map_or(J::Null, |l| json!(l))
}

fn module_line(app: &Application, module: &str, line: u32) -> J {
    let Some(form) = module.strip_suffix(".Форма") else {
        return other_module_line(app, module, line);
    };
    let cfg = &app.model().config;
    let (owner, fname) = match form.split_once(".Форма.") {
        Some((o, f)) => (o, Some(f)),
        None => (form, None),
    };
    let Some((w, n)) = owner.split_once('.') else {
        return J::Null;
    };
    let src = cfg.objects.iter().find_map(|o| {
        if o.name != n {
            return None;
        }
        match fname {
            None if w == "ОбщаяФорма" && o.kind == MdKind::CommonForm => {
                o.modules.first().map(|m| m.source.clone())
            }
            Some(f) if ObjKind::from_word(w).map(ObjKind::md_kind) == Some(o.kind) => o
                .forms
                .iter()
                .find(|x| x.kind == SubKind::Form && x.name == f)
                .and_then(|x| x.module.as_ref())
                .map(|m| m.source.clone()),
            _ => None,
        }
    });
    match src.and_then(|s| {
        String::from_utf8_lossy(&s)
            .trim_start_matches('\u{feff}')
            .lines()
            .nth(line.saturating_sub(1) as usize)
            .map(str::to_string)
    }) {
        Some(l) => json!(l),
        None => J::Null,
    }
}

pub(super) const DEFAULT_ERROR_TEXT: &str = "К сожалению, возникла непредвиденная ошибка  Попробуйте повторить операцию. Если ошибка повторится, попробуйте перезапустить приложение или обратитесь к администратору приложения или техническому специалисту.";

pub(super) fn error_window_items_with(title: &str, can_create_report: bool, is_v85: bool) -> J {
    let report_title = if is_v85 {
        "Сообщить об ошибке"
    } else {
        "Сформировать отчет об ошибке"
    };
    json!([
        {"d": 3, "enabled": true, "kind": "Надпись", "name": "ErrorInfo", "readonly": true, "t": "decoration",
         "title": title,
         "visible": true},
        {"check": false, "d": 3, "enabled": true, "kind": "Обычная кнопка", "name": "OK", "t": "button", "title": "OK", "visible": true},
        {"check": false, "d": 3, "enabled": can_create_report, "kind": "Гиперссылка", "name": "OpenReport", "t": "button", "title": report_title, "visible": can_create_report},
    ])
}

pub fn platform_form_compared(f: &J) -> Option<J> {
    let name = f.get("name")?.as_str()?;
    if !matches!(name, "MessageBox" | "MessageBox85" | "ErrorWindow") {
        return None;
    }
    let items = f
        .get("items")
        .and_then(J::as_array)
        .cloned()
        .unwrap_or_default();
    let visible = |it: &J| it.get("visible").and_then(J::as_bool).unwrap_or(false);
    let texts: Vec<J> = items
        .iter()
        .filter(|it| {
            visible(it)
                && matches!(
                    it.get("name").and_then(J::as_str),
                    Some("Message" | "ErrorInfo")
                )
        })
        .filter_map(|it| it.get("title").cloned())
        .collect();
    let buttons: Vec<J> = items
        .iter()
        .filter(|it| visible(it) && it.get("t").and_then(J::as_str) == Some("button"))
        .filter_map(|it| it.get("title").cloned())
        .collect();
    Some(json!({"name": name, "title": f.get("title"), "texts": texts, "buttons": buttons}))
}

pub(super) fn refs_of(view: &FormView) -> Vec<onec_client::Ref> {
    let mut out = row_refs(view);
    for it in &view.item_states {
        if let Some(Value::Ref(r)) = it
            .data_path
            .as_deref()
            .and_then(|d| onec_client::user_setting_value(view, d))
            && !r.is_empty()
        {
            out.push(r);
        }
    }
    for a in &view.attributes {
        match &a.value {
            AttrValue::Cell(onec_client::Cell::Value(Value::Ref(r))) => out.push(r.clone()),
            AttrValue::Object { fields, .. } => {
                for (_, c) in fields {
                    if let onec_client::Cell::Value(Value::Ref(r)) = c {
                        out.push(r.clone());
                    }
                }
            }
            AttrValue::Cell(onec_client::Cell::Value(Value::ValueList(l))) => {
                out.extend(l.items().iter().filter_map(|i| match &i.value {
                    Value::Ref(r) => Some(r.clone()),
                    _ => None,
                }));
            }
            AttrValue::Other(_) | AttrValue::Cell(onec_client::Cell::Raw(_)) => {
                out.extend(raw_value(&a.value).and_then(list_refs).unwrap_or_default())
            }
            _ => {}
        }
    }
    out
}

fn row_refs(view: &FormView) -> Vec<onec_client::Ref> {
    let Some(current) = &view.current else {
        return Vec::new();
    };
    let items = &view.item_states;
    let under = |it: &FormItem, table: i64| {
        let mut p = it.parent;
        while let Some(id) = p {
            if id == table {
                return true;
            }
            p = items.iter().find(|i| i.id == id).and_then(|i| i.parent);
        }
        false
    };
    let mut out = Vec::new();
    for tv in &current.tables {
        let Some(table) = items
            .iter()
            .find(|i| i.name == tv.table && i.tag == "table")
        else {
            continue;
        };
        let shown: Vec<&str> = items
            .iter()
            .filter(|i| i.tag == "field" && i.visible && under(i, table.id))
            .filter_map(|i| i.data_path.as_deref())
            .map(|p| p.rsplit('.').next().unwrap_or(p))
            .collect();
        for c in &tv.cells {
            if let Some(Value::Ref(r)) = &c.value
                && c.text.is_none()
                && (c.en == "RowGroup"
                    || shown
                        .iter()
                        .any(|f| crate::names::same(&c.ru, f) || crate::names::same(&c.en, f)))
            {
                out.push(r.clone());
            }
        }
    }
    out
}

pub(super) fn opening_mode(cfg: &Configuration, name: &str) -> Option<String> {
    let id = cfg.objects.iter().find_map(|o| {
        if o.kind == MdKind::CommonForm {
            return (format!("ОбщаяФорма.{}", o.name) == name).then_some(o.id);
        }
        o.forms
            .iter()
            .filter(|f| f.kind == SubKind::Form)
            .find(|f| form_name_of(cfg, f.id).as_deref() == Some(name))
            .map(|f| f.id)
    })?;
    let text = crate::proto::descr::form_xml_text(cfg, id)?;
    let doc = roxmltree::Document::parse(&text).ok()?;
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name() == "WindowOpeningMode")
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
}

pub(super) fn auto_command(item: &str) -> Option<String> {
    let c = match item {
        "ФормаЗаписать" => "Write",
        "ФормаЗаписатьИЗакрыть" => "WriteAndClose",
        "ФормаЗакрыть" => "Close",
        "ФормаСкопировать" => "Copy",
        "ФормаПровести" => "Post",
        "ФормаПровестиИЗакрыть" => "PostAndClose",
        "ФормаОтменаПроведения" => "UndoPosting",
        "ФормаПеречитать" => "Reread",
        "ФормаУстановитьПометкуУдаления" => "SetDeletionMark",
        "ФормаСформировать" => "Generate",
        "ФормаСоздать" => "Create",
        "ФормаСоздатьГруппу" => "CreateFolder",
        _ => return None,
    };
    Some(format!("Form.StandardCommand.{c}"))
}

fn writes_constants(cfg: &Configuration, name: &str) -> bool {
    let Some(text) = form_text(cfg, name) else {
        return false;
    };
    let Ok(doc) = roxmltree::Document::parse(&text) else {
        return false;
    };
    let main = |a: &roxmltree::Node| {
        a.children().any(|c| {
            c.tag_name().name() == "MainAttribute" && c.text().map(str::trim) == Some("true")
        })
    };
    let types = |a: &roxmltree::Node| -> Vec<String> {
        a.children()
            .filter(|c| c.tag_name().name() == "Type")
            .flat_map(|t| t.children().filter(|c| c.tag_name().name() == "Type"))
            .filter_map(|c| c.text().map(|x| x.trim().to_string()))
            .collect()
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Attribute")
        .any(|a| main(&a) && types(&a) == ["cfg:ConstantsSet"])
}

pub(super) fn writable(cfg: &Configuration, form: &str) -> Result<bool, String> {
    if form.starts_with("Справочник.")
        || writes_constants(cfg, form)
        || (form.starts_with("РегистрСведений.") && form.ends_with(".ФормаЗаписи"))
    {
        Ok(false)
    } else if form.starts_with("Документ.") {
        Ok(true)
    } else {
        Err(format!(
            "the write of the object of {form} is not implemented in the replica"
        ))
    }
}
