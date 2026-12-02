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
            if let Some(name) = uuid
                .and_then(brace::Guid::parse)
                .and_then(|g| form_name_of(cfg, g))
            {
                out.push(name);
            }
        }
        i += n;
    }
    out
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
                "SpreadSheetDocumentField" => "Поле табличного документа",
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
        "searchStringRepresentationRef" => ("addition", "Отображение строки поиска"),
        "viewStatusRepresentationRef" => ("addition", "Отображение состояния просмотра"),
        "searchControlRef" => ("addition", "Управление поиском"),
        _ => return None,
    })
}

fn listed(it: &FormItem, items: &[FormItem]) -> bool {
    if it.tag == "extTooltipRef" {
        return false;
    }
    if !it.predefined {
        return true;
    }
    let parent = it.parent.and_then(|p| items.iter().find(|x| x.id == p));
    parent.is_some_and(|p| p.tag == "table" || (p.tag == "searchControlRef" && it.tag == "button"))
}

fn path_synonym(owner: Option<&md_model::MdObject>, path: &str) -> Option<String> {
    let owner = owner?;
    let mut steps = path.split('.');
    let _main = steps.next()?;
    let rest: Vec<&str> = path.split('.').skip(1).collect();
    if let [one] = rest.as_slice()
        && let Some(syn) = standard_synonym(owner, one)
    {
        return Some(syn);
    }
    let mut children = &owner.children;
    let mut last = None;
    let steps: Vec<&str> = steps.collect();
    for (i, s) in steps.iter().enumerate() {
        let Some(c) = children.iter().find(|c| c.name == *s) else {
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

fn default_title(
    cfg: &Configuration,
    desc: &FormDesc,
    owner: Option<&md_model::MdObject>,
    item: Option<&Item>,
    name: &str,
) -> String {
    let Some(item) = item else {
        return name.to_string();
    };
    if let Some(t) = item.props.title.as_ref().and_then(|t| t.any()) {
        return t.to_string();
    }
    match &item.kind {
        ItemKind::Table
        | ItemKind::InputField
        | ItemKind::LabelField
        | ItemKind::CheckBoxField
        | ItemKind::PictureField
        | ItemKind::RadioButtonField
        | ItemKind::SpreadSheetDocumentField
        | ItemKind::Stub(_) => {
            let Some(path) = item.props.data_path.as_deref() else {
                return name.to_string();
            };
            if !path.contains('.') {
                if let Some(a) = desc.attributes.iter().find(|a| a.name == path)
                    && let Some(t) = a.title.as_ref().and_then(|t| t.any())
                {
                    return t.to_string();
                }
                return name.to_string();
            }
            constant_synonym(cfg, desc, path)
                .or_else(|| path_synonym(owner, path))
                .unwrap_or_else(|| name.to_string())
        }
        ItemKind::Button => {
            let cmd = item.props.command_name.as_deref().unwrap_or("");
            if let Some(c) = cmd.strip_prefix("Form.Command.")
                && let Some(c) = desc.commands.iter().find(|x| x.name == c)
                && let Some(t) = c.title.as_ref().and_then(|t| t.any())
            {
                return t.to_string();
            }
            command_title(cfg, cmd)
                .or_else(|| item_command_title(cmd))
                .or_else(|| form_command_title(cmd))
                .unwrap_or_else(|| name.to_string())
        }
        _ => name.to_string(),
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
        Value::Number(d) => {
            let t = d.to_string();
            if t == "0" {
                String::new()
            } else {
                number_text(&t)
            }
        }
        Value::String(s) => s.clone(),
        Value::Date(d) => date_text(&d.to_string()),
        _ => return None,
    })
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
            .find(|(ff, _)| ff.name.as_deref() == Some(f) || ff.name_ru.as_deref() == Some(f))
            .and_then(|(_, c)| match c {
                onec_client::Cell::Value(v) => Some(v),
                _ => None,
            }),
        _ => None,
    }
}

fn field_text(
    p: &Presenter<'_>,
    view: &FormView,
    item: Option<&Item>,
    client: &FormItem,
    in_table: bool,
) -> J {
    if in_table {
        return J::Null;
    }
    let path = match item {
        Some(i) => i.props.data_path.as_deref(),
        None if client.created => client.data_path.as_deref(),
        None => None,
    };
    let Some(path) = path else {
        return json!("");
    };
    match path_value(view, path).and_then(|v| value_text(p, v)) {
        Some(t) => json!(t),
        None if let Some(t) = list_text(p, view, path) => json!(t),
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
    let AttrValue::Other(raw) = &a.value else {
        return None;
    };
    match list_refs(raw)?.as_slice() {
        [] => Some(String::new()),
        [one] => value_text(p, &Value::Ref(one.clone())),
        _ => None,
    }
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
    groups: std::collections::HashMap<String, (Option<String>, bool)>,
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
        .is_none_or(|it| it.visible && shown_page(cx, it))
}

fn titled_rows(cx: &Cx<'_>, d: &Item) -> u32 {
    if !shown(cx, d) {
        return 0;
    }
    match &d.kind {
        ItemKind::Table => 99,
        ItemKind::UsualGroup => {
            let rows = d.children.iter().map(|c| titled_rows(cx, c));
            match d.props.group {
                None | Some(form_model::GroupKind::Vertical) => rows.sum(),
                Some(_) => rows.max().unwrap_or(0),
            }
        }
        ItemKind::InputField
        | ItemKind::LabelField
        | ItemKind::RadioButtonField
        | ItemKind::SpreadSheetDocumentField => {
            u32::from(d.props.title_location != Some(form_model::TitleLocation::None))
        }
        ItemKind::Stub(t) if t == "CalendarField" || t == "TextDocumentField" => {
            u32::from(d.props.title_location != Some(form_model::TitleLocation::None))
        }
        _ => 0,
    }
}

fn enabled(cx: &Cx<'_>, it: &FormItem, d: Option<&Item>) -> bool {
    match d {
        Some(d) if matches!(d.kind, ItemKind::UsualGroup) => {
            it.enabled
                && (group_has_element(cx, d) || d.props.representation.as_deref() == Some("None"))
        }
        _ => it.enabled,
    }
}

fn group_has_element(cx: &Cx<'_>, d: &Item) -> bool {
    if !shown(cx, d) {
        return false;
    }
    let titled = d.props.show_title != Some(false) && d.props.title.is_some();
    let (behavior, back) = cx.groups.get(&d.name).cloned().unwrap_or_default();
    if titled || matches!(behavior.as_deref(), Some("Collapsible" | "PopUp")) || back {
        return true;
    }
    match d.props.group {
        None | Some(form_model::GroupKind::Vertical) => false,
        Some(_) => {
            d.children
                .iter()
                .filter(|c| titled_rows(cx, c) >= 2)
                .count()
                >= 2
        }
    }
}

fn shown_page(cx: &Cx<'_>, it: &FormItem) -> bool {
    if it.kind.as_deref() != Some("Page") {
        return true;
    }
    let Some(group) = it.parent.and_then(|p| cx.items.iter().find(|x| x.id == p)) else {
        return true;
    };
    let tabless = cx
        .desc
        .and_then(|d| d.find(&group.name))
        .and_then(|g| g.props.pages_representation.as_deref())
        == Some("None");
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

fn titled_by_name(item: &Item, in_table: bool) -> bool {
    if in_table || item.props.title.is_some() {
        return false;
    }
    match item.kind {
        ItemKind::Button => {
            item.props.representation.as_deref() == Some("Picture")
                && item.props.button_type.as_deref() == Some("UsualButton")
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
    let mut children: Vec<&FormItem> = cx.items.iter().filter(|i| i.parent == parent).collect();
    if in_table {
        children.sort_by_key(|i| !table_part(i));
    }
    for it in children {
        if !listed(it, cx.items) {
            continue;
        }
        let Some((t, kind)) = kind_of(it) else {
            out.push(json!({"d": depth, "name": it.name, "t": "?", "kind": format!("<{} {:?}>", it.tag, it.kind)}));
            continue;
        };
        let d_item = cx.desc.and_then(|d| d.find(&it.name));
        let layout = cx.view.layout.as_ref();
        let off_layout = !it.created
            && layout.is_some_and(|l| {
                matches!(it.tag.as_str(), "field" | "searchControlRef") && !l.shows(&it.name)
            });
        let under_search = it
            .parent
            .and_then(|p| cx.items.iter().find(|i| i.id == p))
            .is_some_and(|p| p.tag == "searchControlRef");
        let title = match &it.title {
            _ if off_layout || under_search => String::new(),
            Some(t) => t.clone(),
            None if let Some(t) = layout.and_then(|l| l.titles.get(&it.name)) => t.clone(),
            None => match (it.tag.as_str(), cx.desc) {
                ("autoCommandBar", _) => "Командная панель".to_string(),
                ("contextMenu" | "contextMenuRef", _) => "Контекстное меню".to_string(),
                (_, Some(_)) if d_item.is_some_and(|i| titled_by_name(i, in_table)) => {
                    it.name.clone()
                }
                (_, Some(d)) => default_title(cx.presenter.cfg, d, cx.owner, d_item, &it.name),
                (_, None) => it.name.clone(),
            },
        };
        let mut o = Map::new();
        o.insert("d".into(), json!(depth));
        o.insert("t".into(), json!(t));
        o.insert("name".into(), json!(it.name));
        o.insert("title".into(), json!(title));
        o.insert("kind".into(), json!(kind));
        o.insert(
            "visible".into(),
            json!(!off_layout && it.visible && shown_page(cx, it)),
        );
        o.insert(
            "enabled".into(),
            json!(!off_layout && enabled(cx, it, d_item)),
        );
        match t {
            "button" => {
                o.insert("check".into(), json!(it.check));
            }
            "group" => {
                let no_element = d_item.is_some_and(|d| {
                    matches!(d.kind, ItemKind::UsualGroup) && !group_has_element(cx, d)
                });
                o.insert("readonly".into(), json!(it.read_only || no_element));
                let page = (it.kind.as_deref() == Some("Pages"))
                    .then(|| current_page(cx, it))
                    .flatten();
                o.insert("page".into(), json!(page));
            }
            "table" => {
                o.insert("readonly".into(), json!(it.read_only));
                o.insert("row".into(), J::Null);
            }
            "field" => {
                o.insert("readonly".into(), json!(off_layout || it.read_only));
                o.insert(
                    "text".into(),
                    field_text(&cx.presenter, cx.view, d_item, it, in_table),
                );
            }
            _ => {
                o.insert(
                    "readonly".into(),
                    json!(off_layout || it.read_only || t == "decoration"),
                );
            }
        }
        out.push(J::Object(o));
        walk(cx, out, Some(it.id), depth + 1, in_table || t == "table");
    }
}

pub(super) fn russian_name(view: &FormView) -> String {
    view.names
        .iter()
        .find(|n| n.contains(".Форма.") || n.starts_with("ОбщаяФорма."))
        .or_else(|| view.names.last())
        .cloned()
        .unwrap_or_default()
}

pub(super) fn form(
    app: &Application,
    view: &FormView,
    refs: Option<&onec_client::Presentations>,
) -> J {
    let cfg = &app.model().config;
    let name = russian_name(view);
    let spec = FormSpec::of(app, &name).ok();
    let desc = spec.as_ref().map(|s| &s.desc);
    let owner_name = name.split(".Форма.").next().unwrap_or("");
    let owner = owner_name.split_once('.').and_then(|(w, n)| {
        let kind = ObjKind::from_word(w)?.md_kind();
        cfg.objects.iter().find(|o| o.kind == kind && o.name == n)
    });
    let cx = Cx {
        presenter: Presenter { cfg, refs },
        desc,
        owner,
        items: &view.item_states,
        view,
        groups: form_text(cfg, &name)
            .map(|t| group_props(&t))
            .unwrap_or_default(),
    };
    let mut out = Vec::new();
    walk(&cx, &mut out, None, 0, false);
    let current = view.current.as_ref().and_then(|c| c.item.clone());
    let mut title = view.title.clone().unwrap_or_default();
    if view.title_by_code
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

pub(super) fn error_of(app: &Application, text: &str) -> J {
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
            json!({"description": description, "module": module, "line": line, "source": source})
        }
        None => {
            json!({"description": text, "module": J::Null, "line": J::Null, "source": J::Null})
        }
    }
}

fn module_line(app: &Application, module: &str, line: u32) -> J {
    let Some(form) = module.strip_suffix(".Форма") else {
        return J::Null;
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

pub(super) fn error_window_items() -> J {
    json!([
        {"d": 3, "enabled": true, "kind": "Надпись", "name": "ErrorInfo", "readonly": true, "t": "decoration",
         "title": "К сожалению, возникла непредвиденная ошибка  Попробуйте повторить операцию. Если ошибка повторится, попробуйте перезапустить приложение или обратитесь к администратору приложения или техническому специалисту.",
         "visible": true},
        {"check": false, "d": 3, "enabled": true, "kind": "Обычная кнопка", "name": "OK", "t": "button", "title": "OK", "visible": true},
        {"check": false, "d": 3, "enabled": true, "kind": "Гиперссылка", "name": "OpenReport", "t": "button", "title": "Сформировать отчет об ошибке", "visible": true},
    ])
}

pub fn platform_form_compared(f: &J) -> Option<J> {
    let name = f.get("name")?.as_str()?;
    if name != "MessageBox" && name != "ErrorWindow" {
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
    let mut out = Vec::new();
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
            AttrValue::Other(raw) => out.extend(list_refs(raw).unwrap_or_default()),
            _ => {}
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
        _ => return None,
    };
    Some(format!("Form.StandardCommand.{c}"))
}

pub(super) fn writable(form: &str) -> Result<bool, String> {
    if form.starts_with("Справочник.") {
        Ok(false)
    } else if form.starts_with("Документ.") {
        Ok(true)
    } else {
        Err(format!(
            "the write of the object of {form} is not implemented in the replica"
        ))
    }
}
