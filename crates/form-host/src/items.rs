use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef,
    TypeId, Value,
};
use form_model::{Item, ItemKind};
use platform_catalog::TypeIdx;

use crate::args;
use crate::names::{member_ru, own, own_index, refuse, same, type_idx};

pub struct ItemObject {
    t: TypeIdx,
    ext: std::cell::Cell<Option<TypeIdx>>,
    own: &'static [&'static str],
    name: String,
    props: RefCell<Vec<(String, Value)>>,
    children: Rc<ItemsObject>,
    created: Option<Created>,
    list: Option<ListState>,
    choices: Vec<crate::described::ChoiceItem>,
    described_choices: RefCell<Option<Vec<(Value, String, bool)>>>,
    collapse: Collapse,
    log: RefCell<Vec<(String, Value)>>,
    actions: RefCell<Vec<(String, String)>>,
    colors: (bool, bool),
    described_link: bool,
    described_default: bool,
    described: Vec<(&'static str, Value)>,
    picture_ref: Option<String>,
    parent: RefCell<std::rc::Weak<ItemObject>>,
    root: RefCell<std::rc::Weak<ItemsObject>>,
    autofill_menu: std::cell::Cell<bool>,
    initial_kind: ItemKind,
    predefined: bool,
    deleted: std::cell::Cell<bool>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ListUserIds {
    pub(crate) filter: String,
    pub(crate) order: String,
    pub(crate) appearance: String,
    pub(crate) items: String,
}

const SUBMENU_IMPORTANCE: MemberId = MemberId(crate::names::OWN_BASE - 1);
const CTX_AUTOFILL: MemberId = MemberId(crate::names::OWN_BASE - 2);
const DISPLAY_IMPORTANCE: &str = "ВажностьПриОтображении";

impl ItemObject {
    fn submenu_importance(&self, name: &str) -> bool {
        self.t == type_idx("ГруппаФормы")
            && same(name, DISPLAY_IMPORTANCE)
            && self.ext.get().is_some()
            && self.ext.get() == ext_of(&ItemKind::Popup, false)
    }

    fn ctx_autofill(&self, name: &str) -> bool {
        self.t == type_idx("ГруппаФормы")
            && self.initial_kind == ItemKind::ContextMenu
            && (same(name, "Автозаполнение") || same(name, "Autofill"))
    }
}

const STATE: &str = "ОтображениеСостояния";

const PICTURE_CHANGED: &str = "\u{1}picture changed";

#[derive(Clone, Copy, Default)]
struct ListMutations {
    direct: u32,
    source_reset: bool,
    source_events: u32,
}

struct ListState {
    ids: ListUserIds,
    cfg: Option<std::sync::Arc<md_model::Configuration>>,
    restricted: std::cell::Cell<bool>,
    restrictions: RefCell<[Vec<String>; 3]>,
    mutations: std::cell::Cell<ListMutations>,
    ops: std::cell::Cell<ListOps>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct ListOps {
    pub query_text: u32,
    pub main_table: u32,
    pub manual_query: u32,
    pub other: u32,
    pub autofill: u32,
    pub restrictions: u32,
    pub direct: u32,
    pub refresh: u32,
}

impl ListOps {
    pub(crate) fn since(&self, before: &ListOps) -> ListOps {
        ListOps {
            query_text: self.query_text - before.query_text,
            main_table: self.main_table - before.main_table,
            manual_query: self.manual_query - before.manual_query,
            other: self.other - before.other,
            autofill: self.autofill - before.autofill,
            restrictions: self.restrictions - before.restrictions,
            direct: self.direct - before.direct,
            refresh: self.refresh - before.refresh,
        }
    }

    pub(crate) fn of_list(&self) -> bool {
        ListOps {
            refresh: 0,
            ..*self
        } != ListOps::default()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Created {
    pub parent: Option<String>,
    pub before: Option<String>,
    pub offset: i32,
}

pub(crate) fn created_span(it: &ItemObject) -> i32 {
    if it.is_type("ТаблицаФормы") {
        return 21;
    }
    if it.is_type("ГруппаФормы") || it.is_type("КнопкаФормы") {
        2
    } else if it.is_type("ДекорацияФормы") {
        3
    } else {
        4
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ItemOp {
    Create(String),
    Delete {
        item: String,
        offset: i32,
    },
    Move {
        item: String,
        parent: Option<String>,
        after_before: Option<String>,
        kind_change: Option<(&'static str, &'static str)>,
    },
}

pub(crate) type ItemPlace = (String, Option<String>, usize);

pub struct ItemsObject {
    t: TypeIdx,
    items: RefCell<Vec<Rc<ItemObject>>>,
    me: std::rc::Weak<ItemsObject>,
    form: RefCell<Option<std::rc::Weak<dyn HostObject>>>,
    top_children: RefCell<std::rc::Weak<ItemsObject>>,
    ops: RefCell<Vec<ItemOp>>,
}

fn type_of(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::InputField
        | ItemKind::LabelField
        | ItemKind::CheckBoxField
        | ItemKind::PictureField
        | ItemKind::RadioButtonField
        | ItemKind::SpreadSheetDocumentField => "ПолеФормы",
        ItemKind::Stub(s) if s.ends_with("Field") => "ПолеФормы",
        ItemKind::Table => "ТаблицаФормы",
        ItemKind::Button => "КнопкаФормы",
        ItemKind::LabelDecoration | ItemKind::PictureDecoration | ItemKind::ExtendedTooltip => {
            "ДекорацияФормы"
        }
        ItemKind::SearchStringAddition
        | ItemKind::SearchControlAddition
        | ItemKind::ViewStatusAddition => "ДополнениеЭлементаФормы",
        _ => "ГруппаФормы",
    }
}

fn ext_of(kind: &ItemKind, list: bool) -> Option<TypeIdx> {
    let en = match kind {
        ItemKind::InputField => "Extension for a text box",
        ItemKind::CheckBoxField => "Extension for a check box",
        ItemKind::LabelField => {
            return crate::names::type_en_having("Extension for a label", "РежимПароля");
        }
        ItemKind::PictureField => {
            return crate::names::type_en_having("Extension for a picture", "КартинкаЗначений");
        }
        ItemKind::RadioButtonField => "Extension for a radio button",
        ItemKind::SpreadSheetDocumentField => "Extension for a spreadsheet document",
        ItemKind::LabelDecoration => "Extension for a label",
        ItemKind::PictureDecoration => {
            return crate::names::type_en_having("Extension for a picture", "Картинка");
        }
        ItemKind::UsualGroup => "Extension for a usual group",
        ItemKind::Page => "Extension for a page",
        ItemKind::CommandBar | ItemKind::AutoCommandBar | ItemKind::ContextMenu => {
            "Extension for a command bar"
        }
        ItemKind::Popup => "Extension for a popup",
        ItemKind::ButtonGroup => "Extension for a button group",
        ItemKind::SearchStringAddition => "Extension for a search string representation",
        ItemKind::SearchControlAddition => "Extension for a search control",
        ItemKind::ViewStatusAddition => "Extension for a view status representation",
        ItemKind::ColumnGroup => "Extension for a group of columns",
        ItemKind::Table if list => "Form table extension for dynamic list",
        ItemKind::Stub(s) if s == "CalendarField" => "Extension for a calendar",
        ItemKind::Stub(s) if s == "PlannerField" => "Extension for a planner",
        ItemKind::Stub(s) if s == "ChartField" => "Extension for a chart",
        ItemKind::Pages => {
            return crate::names::type_en("Extension for pages")
                .or_else(|| crate::names::type_en("Extension for a pages group"))
                .or_else(|| crate::names::type_en("Extension for a group of pages"));
        }
        _ => return None,
    };
    crate::names::type_en(en)
}

pub(crate) const UNREAD_ROWS: &str = "\u{1}unread:";

fn own_props(kind: &ItemKind) -> &'static [&'static str] {
    match kind {
        ItemKind::Stub(s) if s == "CalendarField" => &["ВыделенныеДаты"],
        ItemKind::Table => &["ВыделенныеСтроки"],
        _ => &[],
    }
}

pub(crate) fn dynamic_list(
    main_table: Option<&str>,
    query: &str,
    manual: bool,
    ids: ListUserIds,
    cfg: Option<std::sync::Arc<md_model::Configuration>>,
) -> ObjRef {
    let mut props = vec![
        ("ТекстЗапроса".to_string(), Value::from(query)),
        ("ПроизвольныйЗапрос".to_string(), Value::Bool(manual)),
        (
            "ДинамическоеСчитываниеДанных".to_string(),
            Value::Bool(true),
        ),
    ];
    props.push((
        "ОсновнаяТаблица".to_string(),
        Value::from(main_table.unwrap_or("")),
    ));
    Rc::new(ItemObject {
        t: type_idx("ДинамическийСписок"),
        ext: std::cell::Cell::new(crate::names::type_en("Extension for dynamic lists")),
        own: &[],
        name: String::new(),
        props: RefCell::new(props),
        children: Rc::new(ItemsObject {
            t: type_idx("ЭлементыФормы"),
            items: RefCell::new(Vec::new()),
            me: std::rc::Weak::new(),
            form: RefCell::new(None),
            top_children: RefCell::new(std::rc::Weak::new()),
            ops: RefCell::new(Vec::new()),
        }),
        created: None,
        list: Some(ListState {
            ids,
            cfg,
            restricted: std::cell::Cell::new(false),
            restrictions: RefCell::new(Default::default()),
            mutations: std::cell::Cell::new(ListMutations::default()),
            ops: std::cell::Cell::new(ListOps::default()),
        }),
        choices: Vec::new(),
        described_choices: RefCell::new(None),
        collapse: Collapse::default(),
        log: RefCell::new(Vec::new()),
        actions: RefCell::new(Vec::new()),
        colors: (false, false),
        described_link: false,
        described_default: false,
        described: Vec::new(),
        picture_ref: None,
        parent: RefCell::new(std::rc::Weak::new()),
        root: RefCell::new(std::rc::Weak::new()),
        autofill_menu: std::cell::Cell::new(false),
        initial_kind: ItemKind::Table,
        predefined: false,
        deleted: std::cell::Cell::new(false),
    })
}

fn query_parameters(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c != '&' {
            continue;
        }
        let mut name = String::new();
        while let Some((_, n)) = chars.peek() {
            if n.is_alphanumeric() || *n == '_' {
                name.push(*n);
                chars.next();
            } else {
                break;
            }
        }
        if !name.is_empty() && !out.iter().any(|x| same(x, &name)) {
            out.push(name);
        }
    }
    out
}

const LIST_PARTS: &[(&str, &str, &str)] = &[
    ("Параметры", "ФиксированныеНастройки", "ПараметрыДанных"),
    ("Отбор", "ФиксированныеНастройки", "Отбор"),
    ("Порядок", "Настройки", "Порядок"),
    (
        "УсловноеОформление",
        "ФиксированныеНастройки",
        "УсловноеОформление",
    ),
];

const COMPOSER: &str = "КомпоновщикНастроек";

const RESTRICTIONS: &[&str] = &[
    "УстановитьОграниченияИспользованияВГруппировке",
    "УстановитьОграниченияИспользованияВПорядке",
    "УстановитьОграниченияИспользованияВОтборе",
];

impl ItemObject {
    fn list_parts(&self, ex: &mut Execution) -> CallResult<()> {
        if self.prop(COMPOSER).is_some() {
            return Ok(());
        }
        let ids = self
            .list
            .as_ref()
            .map(|l| l.ids.clone())
            .unwrap_or_default();
        let composer = dcs_objects::new_list_composer(&[
            ("Filter", &ids.filter),
            ("Order", &ids.order),
            ("ConditionalAppearance", &ids.appearance),
            ("Structure", &ids.items),
        ]);
        let settings = ex.get_member(&composer, "Настройки")?;
        let fixed = ex.get_member(&composer, "ФиксированныеНастройки")?;
        let query = match self.prop("ТекстЗапроса") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        let params = ex.get_member(&fixed, "ПараметрыДанных")?;
        let items = ex.get_member(&params, "Элементы")?;
        dcs_objects::set_list_parameters(&composer, query_parameters(&query));
        for p in query_parameters(&query) {
            let it = ex.call_method(&items, "Добавить", &mut [], true)?;
            ex.set_member(&it, "Параметр", dcs_objects::new_parameter(&p))?;
            ex.set_member(&it, "Использование", Value::Bool(false))?;
        }
        dcs_objects::reset_composer_notifications(&composer);
        dcs_objects::reset_composer_changes(&composer);
        if let Some(cfg) = self.list.as_ref().and_then(|l| l.cfg.clone()) {
            dcs_objects::set_fields_host(
                &composer,
                std::rc::Rc::new(crate::proto::list_fields::ListFields {
                    cfg,
                    main_table: match self.prop("ОсновнаяТаблица") {
                        Some(Value::String(s)) => s.to_string_lossy(),
                        _ => String::new(),
                    },
                    manual: matches!(self.prop("ПроизвольныйЗапрос"), Some(Value::Bool(true))),
                    params: query_parameters(&query),
                    query: query.clone(),
                }),
            );
        }
        for (own, of, part) in LIST_PARTS {
            let holder = if *of == "Настройки" {
                &settings
            } else {
                &fixed
            };
            let v = ex.get_member(holder, part)?;
            self.props.borrow_mut().push((own.to_string(), v));
        }
        self.props
            .borrow_mut()
            .push((COMPOSER.to_string(), composer));
        Ok(())
    }

    fn restrict(&self, ex: &mut Execution, name: &str, args: &[Arg]) -> CallResult<Value> {
        if args.is_empty() {
            return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").raw().into());
        }
        let v = args::value(ex, args, 0)?;
        if ex.runtime().types().by_name("Array") != Some(v.type_id()) {
            return Err(bsl_stdlib::bind::type_mismatch(1).into());
        }
        let n = ex.call_method(&v, "Количество", &mut [], true)?;
        let n = match n {
            Value::Number(n) => n.to_i64().unwrap_or(0),
            _ => 0,
        };
        let mut fields = Vec::new();
        for i in 0..n {
            let f = ex.call_method(&v, "Получить", &mut [Arg::Val(Value::from(i))], true)?;
            let Value::String(f) = f else {
                return Err(HostError::not_implemented(name, "поле не строкой").into());
            };
            fields.push(f.to_string_lossy());
        }
        if let Some(list) = &self.list {
            let mut m = list.mutations.get();
            m.direct = m.direct.saturating_add(1);
            m.source_reset = true;
            list.mutations.set(m);
            let mut ops = list.ops.get();
            ops.restrictions += 1;
            ops.direct += 1;
            list.ops.set(ops);
            if n > 0 {
                list.restricted.set(true);
                let k = RESTRICTIONS.iter().position(|r| *r == name).unwrap_or(0);
                let mut all = list.restrictions.borrow_mut();
                if !all[k].is_empty() {
                    return Err(HostError::not_implemented(name, "повторный вызов").into());
                }
                all[k] = fields;
            }
        }
        Ok(Value::Undefined)
    }
}

pub(crate) fn list_ops(v: &Value) -> Option<ListOps> {
    let Value::Object(o) = v else {
        return None;
    };
    let item = o.as_any().downcast_ref::<ItemObject>()?;
    item.list.as_ref().map(|l| l.ops.get())
}

pub(crate) fn list_composer(v: &Value) -> Option<Value> {
    let Value::Object(o) = v else {
        return None;
    };
    let item = o.as_any().downcast_ref::<ItemObject>()?;
    item.list.as_ref()?;
    item.prop(COMPOSER)
}

pub(crate) fn list_changes_delta(v: &Value) -> u32 {
    let Value::Object(o) = v else {
        return 0;
    };
    let Some(item) = o.as_any().downcast_ref::<ItemObject>() else {
        return 0;
    };
    let Some(list) = &item.list else {
        return 0;
    };
    let m = list.mutations.get();
    let mut total = m
        .direct
        .saturating_add(if m.source_reset { 4 } else { 0 })
        .saturating_add(m.source_events.saturating_mul(2));
    if let Some(composer) = item.prop(COMPOSER) {
        total =
            total.saturating_add(dcs_objects::composer_notifications(&composer).saturating_mul(2));
    }
    total
}

pub(crate) fn list_restricted(v: &Value) -> bool {
    let Value::Object(o) = v else {
        return false;
    };
    o.as_any()
        .downcast_ref::<ItemObject>()
        .and_then(|i| i.list.as_ref())
        .is_some_and(|l| l.restricted.get())
}

pub(crate) fn list_restrictions(v: &Value) -> Option<[Vec<String>; 3]> {
    let Value::Object(o) = v else {
        return None;
    };
    o.as_any()
        .downcast_ref::<ItemObject>()
        .and_then(|i| i.list.as_ref())
        .map(|l| l.restrictions.borrow().clone())
}

pub(crate) fn described_members(
    item: &Item,
    extra: &crate::described::Extras,
) -> Vec<(&'static str, Value)> {
    let p = &item.props;
    let e = |ty: &str, v: &str| bsl_stdlib::api::system_enum_value(ty, v);
    let mut out: Vec<(&'static str, Value)> = Vec::new();
    let mut push = |name: &'static str, v: Option<Value>| {
        if let Some(v) = v {
            out.push((name, v));
        }
    };
    let importance = extra.importance.as_deref().unwrap_or("Auto");
    match item.kind {
        ItemKind::Button => {
            push(
                "Отображение",
                e(
                    "ButtonRepresentation",
                    p.representation.as_deref().unwrap_or("Auto"),
                ),
            );
            let location = extra.location.as_deref().unwrap_or("Auto");
            push(
                "ПоложениеВКоманднойПанели",
                e("ButtonLocationInCommandBar", location),
            );
            push(
                "ТолькоВоВсехДействиях",
                match location {
                    "Auto" => Some(Value::Undefined),
                    "InAdditionalSubmenu" => Some(Value::Bool(true)),
                    _ => None,
                },
            );
            push(DISPLAY_IMPORTANCE, e("DisplayImportance", importance));
        }
        ItemKind::Popup => {
            push(
                "Отображение",
                e(
                    "ButtonRepresentation",
                    p.representation.as_deref().unwrap_or("Auto"),
                ),
            );
            push(DISPLAY_IMPORTANCE, e("DisplayImportance", importance));
        }
        ItemKind::UsualGroup => {
            let spacing = |s: Option<form_model::Spacing>| {
                let name = match s {
                    None => "Auto",
                    Some(form_model::Spacing::None) => "None",
                    Some(form_model::Spacing::Half) => "Half",
                    Some(form_model::Spacing::Single) => "Single",
                    Some(form_model::Spacing::OneAndHalf) => "OneAndHalf",
                    Some(form_model::Spacing::Double) => "Double",
                };
                e("FormItemSpacing", name)
            };
            push("ГоризонтальныйИнтервал", spacing(p.horizontal_spacing));
            push("ВертикальныйИнтервал", spacing(p.vertical_spacing));
            push(
                "Отображение",
                e(
                    "UsualGroupRepresentation",
                    p.representation.as_deref().unwrap_or("Auto"),
                ),
            );
            let grouping = match p.group {
                None => "Auto",
                Some(form_model::GroupKind::Vertical) => "Vertical",
                Some(form_model::GroupKind::Horizontal) => "Horizontal",
                Some(form_model::GroupKind::HorizontalIfPossible) => "HorizontalIfPossible",
                Some(form_model::GroupKind::AlwaysHorizontal) => "AlwaysHorizontal",
            };
            push("Группировка", e("ChildFormItemsGroup", grouping));
            if p.show_title.is_none() {
                push("ОтображатьЗаголовок", Some(Value::Undefined));
            }
        }
        _ => {}
    }
    out
}

fn initial(item: &Item, extra: &crate::described::Extras) -> Vec<(String, Value)> {
    let p = &item.props;
    let mut out = vec![
        ("Имя".to_string(), Value::from(item.name.as_str())),
        (
            "Видимость".to_string(),
            Value::Bool(p.visible.unwrap_or(true)),
        ),
        (
            "Доступность".to_string(),
            Value::Bool(p.enabled.unwrap_or(true)),
        ),
    ];
    if let Some(r) = p.read_only {
        out.push(("ТолькоПросмотр".to_string(), Value::Bool(r)));
    }
    let title = p.title.as_ref().and_then(|t| t.any()).unwrap_or("");
    out.push(("Заголовок".to_string(), Value::from(title)));
    let tooltip = p.tooltip.as_ref().and_then(|t| t.any()).unwrap_or("");
    out.push(("Подсказка".to_string(), Value::from(tooltip)));
    if !matches!(
        item.kind,
        ItemKind::CheckBoxField | ItemKind::RadioButtonField
    ) {
        out.push((
            "Ширина".to_string(),
            Value::from(i64::from(p.width.unwrap_or(0))),
        ));
    }
    if item.kind == ItemKind::InputField {
        let hint = p.input_hint.as_ref().and_then(|t| t.any()).unwrap_or("");
        out.push(("ПодсказкаВвода".to_string(), Value::from(hint)));
    }
    if let Some(d) = &p.data_path {
        out.push(("ПутьКДанным".to_string(), Value::from(d.as_str())));
    }
    if let Some(c) = &p.command_name {
        let name = c.strip_prefix("Form.Command.").unwrap_or("");
        out.push(("ИмяКоманды".to_string(), Value::from(name)));
    }
    if item.kind == ItemKind::Table {
        let location = match p.command_bar_location {
            None | Some(form_model::Location::Auto) => Some("Auto"),
            Some(form_model::Location::None) => Some("None"),
            Some(form_model::Location::Top) => Some("Top"),
            Some(form_model::Location::Bottom) => Some("Bottom"),
            Some(form_model::Location::CommandBar) => None,
        };
        if let Some(v) = location
            .and_then(|l| bsl_stdlib::api::system_enum_value("FormItemCommandBarLabelLocation", l))
        {
            out.push(("ПоложениеКоманднойПанели".to_string(), v));
        }
        let representation = match p.representation.as_deref() {
            None => Some("HierarchicalList"),
            Some(r @ ("List" | "HierarchicalList" | "Tree")) => Some(r),
            Some(_) => None,
        };
        if let Some(v) = representation
            .and_then(|r| bsl_stdlib::api::system_enum_value("TableRepresentation", r))
        {
            out.push(("Отображение".to_string(), v));
        }
    }
    let kind = match &item.kind {
        ItemKind::UsualGroup => Some(("FormGroupType", "UsualGroup")),
        ItemKind::Popup => Some(("FormGroupType", "Popup")),
        ItemKind::ButtonGroup => Some(("FormGroupType", "ButtonGroup")),
        ItemKind::CommandBar => Some(("FormGroupType", "CommandBar")),
        ItemKind::ContextMenu => Some(("FormGroupType", "ContextMenu")),
        ItemKind::Pages => Some(("FormGroupType", "Pages")),
        ItemKind::Page => Some(("FormGroupType", "Page")),
        ItemKind::ColumnGroup => Some(("FormGroupType", "ColumnGroup")),
        ItemKind::InputField => Some(("FormFieldType", "InputField")),
        ItemKind::LabelField => Some(("FormFieldType", "LabelField")),
        ItemKind::CheckBoxField => Some(("FormFieldType", "CheckBoxField")),
        ItemKind::PictureField => Some(("FormFieldType", "PictureField")),
        ItemKind::RadioButtonField => Some(("FormFieldType", "RadioButtonField")),
        ItemKind::SpreadSheetDocumentField => Some(("FormFieldType", "ПолеТабличногоДокумента")),
        ItemKind::LabelDecoration => Some(("FormDecorationType", "Label")),
        ItemKind::PictureDecoration => Some(("FormDecorationType", "Picture")),
        _ => None,
    };
    if let Some(v) = kind.and_then(|(t, v)| bsl_stdlib::api::system_enum_value(t, v)) {
        out.push(("Вид".to_string(), v));
    }
    out.extend(
        described_members(item, extra)
            .into_iter()
            .map(|(n, v)| (n.to_string(), v)),
    );
    if item.kind == ItemKind::Button {
        out.push(("Пометка".to_string(), Value::Bool(false)));
    }
    if item.kind == ItemKind::ContextMenu {
        out.push((
            "Автозаполнение".to_string(),
            Value::Bool(item.props.autofill.unwrap_or(true)),
        ));
    }
    if item.kind == ItemKind::LabelField {
        out.push((
            "Гиперссылка".to_string(),
            Value::Bool(extra.label_hyperlink.unwrap_or(false)),
        ));
    }
    out
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let suf_chars = suffix.chars().count();
    let total_chars = s.chars().count();
    if total_chars < suf_chars {
        return None;
    }
    let byte_end = s
        .char_indices()
        .nth(total_chars - suf_chars)
        .map_or(s.len(), |(idx, _)| idx);
    same(&s[byte_end..], suffix).then_some(&s[..byte_end])
}

fn make_predefined_context_menu(
    owner_name: &str,
    existing: &[Rc<ItemObject>],
    root: std::rc::Weak<ItemsObject>,
) -> Rc<ItemObject> {
    let base = format!("{owner_name}КонтекстноеМеню");
    let mut name = base.clone();
    let mut suffix = 1u32;
    while existing.iter().any(|it| same(&it.name, &name)) {
        name = format!("{base}{suffix}");
        suffix += 1;
    }
    let mut props = vec![
        ("Имя".to_string(), Value::from(name.as_str())),
        ("Видимость".to_string(), Value::Bool(true)),
        ("Доступность".to_string(), Value::Bool(true)),
        ("ТолькоПросмотр".to_string(), Value::Bool(false)),
        ("РазрешитьИзменениеСостава".to_string(), Value::Bool(true)),
        ("Автозаполнение".to_string(), Value::Bool(true)),
        ("Заголовок".to_string(), Value::from("")),
        ("Подсказка".to_string(), Value::from("")),
    ];
    if let Some(v) = bsl_stdlib::api::system_enum_value("FormGroupType", "ContextMenu") {
        props.push(("Вид".to_string(), v));
    }
    Rc::new(ItemObject {
        t: type_idx("ГруппаФормы"),
        ext: std::cell::Cell::new(ext_of(&ItemKind::ContextMenu, false)),
        own: &[],
        name,
        props: RefCell::new(props),
        children: Rc::new(ItemsObject {
            t: type_idx("ЭлементыФормы"),
            items: RefCell::new(Vec::new()),
            me: std::rc::Weak::new(),
            form: RefCell::new(None),
            top_children: RefCell::new(std::rc::Weak::new()),
            ops: RefCell::new(Vec::new()),
        }),
        created: None,
        list: None,
        choices: Vec::new(),
        described_choices: RefCell::new(None),
        collapse: Collapse::default(),
        log: RefCell::new(Vec::new()),
        actions: RefCell::new(Vec::new()),
        colors: (false, false),
        described_link: false,
        described_default: false,
        described: Vec::new(),
        picture_ref: None,
        parent: RefCell::new(std::rc::Weak::new()),
        root: RefCell::new(root),
        autofill_menu: std::cell::Cell::new(false),
        initial_kind: ItemKind::ContextMenu,
        predefined: true,
        deleted: std::cell::Cell::new(false),
    })
}

fn make(
    item: &Item,
    predefined: bool,
    lists: &dyn Fn(&str) -> bool,
    extras: &std::collections::HashMap<String, crate::described::Extras>,
    all: &mut Vec<Rc<ItemObject>>,
) -> Rc<ItemObject> {
    let start = all.len();
    let mut direct = Vec::new();
    for c in item.children.iter() {
        direct.push(make(c, false, lists, extras, all));
    }
    for c in item.parts.iter() {
        direct.push(make(c, true, lists, extras, all));
    }
    let list = item
        .props
        .data_path
        .as_deref()
        .is_some_and(|p| !p.contains('.') && lists(p));
    let none = crate::described::Extras::default();
    let extra = extras.get(&item.name).unwrap_or(&none);
    let mut props = initial(item, extra);
    let part = |kind: ItemKind| {
        item.children
            .iter()
            .chain(item.parts.iter())
            .zip(direct.iter())
            .find(|(c, _)| c.kind == kind)
            .map(|(_, o)| Value::Object(o.clone()))
    };
    if item.kind == ItemKind::Table
        && let Some(bar) = part(ItemKind::AutoCommandBar)
    {
        props.push(("КоманднаяПанель".to_string(), bar));
    }
    let ext_tip = part(ItemKind::ExtendedTooltip);
    let cm_autofill_unobserved = |k: &ItemKind| {
        !(matches!(
            k,
            ItemKind::InputField
                | ItemKind::LabelField
                | ItemKind::CheckBoxField
                | ItemKind::RadioButtonField
                | ItemKind::PictureField
                | ItemKind::SpreadSheetDocumentField
                | ItemKind::LabelDecoration
                | ItemKind::PictureDecoration
                | ItemKind::SearchStringAddition
                | ItemKind::SearchControlAddition
                | ItemKind::ViewStatusAddition
        ) || matches!(k, ItemKind::Stub(t) if t == "HTMLDocumentField"))
    };
    if matches!(
        type_of(&item.kind),
        "ПолеФормы" | "ТаблицаФормы" | "ДекорацияФормы" | "ДополнениеЭлементаФормы"
    ) && item.kind != ItemKind::ExtendedTooltip
    {
        if let Some(menu) = part(ItemKind::ContextMenu) {
            props.push(("КонтекстноеМеню".to_string(), menu));
            let filled = item
                .children
                .iter()
                .chain(item.parts.iter())
                .zip(direct.iter())
                .find(|(c, _)| c.kind == ItemKind::ContextMenu);
            if let Some((c, o)) = filled
                && c.props.autofill != Some(false)
                && !extra.menu_filled
                && cm_autofill_unobserved(&item.kind)
            {
                o.autofill_menu.set(true);
            }
        } else {
            let cm = make_predefined_context_menu(&item.name, all, std::rc::Weak::new());
            if cm_autofill_unobserved(&item.kind) {
                cm.autofill_menu.set(true);
            }
            props.push(("КонтекстноеМеню".to_string(), Value::Object(cm.clone())));
            direct.push(cm.clone());
            all.push(cm);
        }
    }
    if let Some(tip) = ext_tip {
        props.push(("РасширеннаяПодсказка".to_string(), tip));
    }
    let it = Rc::new(ItemObject {
        t: type_idx(type_of(&item.kind)),
        ext: std::cell::Cell::new(ext_of(&item.kind, list)),
        own: own_props(&item.kind),
        name: item.name.clone(),
        props: RefCell::new(props),
        children: Rc::new(ItemsObject {
            t: type_idx("ЭлементыФормы"),
            items: RefCell::new(direct[..item.children.len()].to_vec()),
            me: std::rc::Weak::new(),
            form: RefCell::new(None),
            top_children: RefCell::new(std::rc::Weak::new()),
            ops: RefCell::new(Vec::new()),
        }),
        created: None,
        list: None,
        choices: extra.choices.clone(),
        described_choices: RefCell::new(None),
        collapse: Collapse {
            behavior: extra.behavior.clone(),
            collapsed: std::cell::Cell::new(extra.collapsed),
            changed: std::cell::Cell::new(false),
        },
        log: RefCell::new(Vec::new()),
        actions: RefCell::new(Vec::new()),
        colors: (extra.back_color, extra.text_color),
        described_link: extra.label_hyperlink.unwrap_or(false),
        described_default: extra.default_button,
        described: described_members(item, extra),
        picture_ref: extra.picture.clone(),
        parent: RefCell::new(std::rc::Weak::new()),
        root: RefCell::new(std::rc::Weak::new()),
        autofill_menu: std::cell::Cell::new(false),
        initial_kind: item.kind.clone(),
        predefined,
        deleted: std::cell::Cell::new(false),
    });
    for c in &direct {
        *c.parent.borrow_mut() = Rc::downgrade(&it);
    }
    all.insert(start, it.clone());
    it
}

pub(crate) fn all_items(
    top: &[Item],
    bar: Option<&Item>,
    lists: &dyn Fn(&str) -> bool,
    extras: &std::collections::HashMap<String, crate::described::Extras>,
) -> Rc<ItemsObject> {
    let mut all = Vec::new();
    if let Some(b) = bar {
        make(b, true, lists, extras, &mut all);
    }
    for i in top {
        make(i, false, lists, extras, &mut all);
    }
    Rc::new_cyclic(|me| {
        for it in &all {
            *it.root.borrow_mut() = me.clone();
        }
        ItemsObject {
            t: type_idx("ВсеЭлементыФормы"),
            items: RefCell::new(all),
            me: me.clone(),
            form: RefCell::new(None),
            top_children: RefCell::new(std::rc::Weak::new()),
            ops: RefCell::new(Vec::new()),
        }
    })
}

impl ItemsObject {
    fn find(&self, name: &str) -> Option<usize> {
        let items = self.items.borrow();
        if let Some(pos) = items.iter().position(|i| same(&i.name, name)) {
            return Some(pos);
        }
        let alt = if let Some(stem) = strip_suffix_ci(name, "ContextMenu") {
            format!("{stem}КонтекстноеМеню")
        } else {
            let stem = strip_suffix_ci(name, "КонтекстноеМеню")?;
            format!("{stem}ContextMenu")
        };
        items.iter().position(|i| {
            i.predefined && i.initial_kind == ItemKind::ContextMenu && same(&i.name, &alt)
        })
    }

    fn at(&self, i: usize) -> Option<Rc<ItemObject>> {
        self.items.borrow().get(i).cloned()
    }

    fn add(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        self.add_before(ex, args, None)
    }

    fn add_before(
        &self,
        ex: &mut Execution,
        args: &mut [Arg],
        before: Option<String>,
    ) -> CallResult<Value> {
        let name = args::text(ex, args, 0)?;
        let ty = args::value(ex, args, 1)?;
        let parent = args::value(ex, args, 2)?;
        if !matches!(args::value(ex, args, 3)?, Value::Undefined) {
            return Err(
                HostError::not_implemented("ЭлементыФормы.Добавить", "МестоРасположения").into(),
            );
        }
        if self.find(&name).is_some() {
            return Err(HostError::text(
                &format!("Неуникальное имя элемента формы ({name})"),
                &format!("The name of the form item is not unique ({name})"),
            )
            .into());
        }
        let kinds = [
            ("ПолеФормы", ItemKind::InputField),
            ("ГруппаФормы", ItemKind::UsualGroup),
            ("ДекорацияФормы", ItemKind::LabelDecoration),
            ("КнопкаФормы", ItemKind::Button),
            ("ТаблицаФормы", ItemKind::Table),
        ];
        let Some((type_name, kind)) = kinds
            .into_iter()
            .find(|(n, _)| matches!(&ty, Value::Type(t) if *t == crate::names::type_id(n)))
        else {
            return Err(HostError::text(
                "Неверный тип параметра (2)",
                "Invalid parameter type (2)",
            )
            .into());
        };
        let bad_parent =
            || HostError::text("Неверный тип параметра (3)", "Invalid parameter type (3)");
        let form_parent = parent.as_object().is_some_and(|o| {
            o.as_any()
                .downcast_ref::<crate::form::ServerFormObject>()
                .is_some()
        });
        let parent_obj: Option<Rc<ItemObject>> = match &parent {
            Value::Undefined => None,
            _ if form_parent => None,
            Value::Object(o) => {
                let p = o
                    .as_any()
                    .downcast_ref::<ItemObject>()
                    .ok_or_else(bad_parent)?;
                if p.deleted.get() {
                    return Err(HostError::text(
                        "Элемент был удален из формы",
                        "Item was deleted from the form",
                    )
                    .into());
                }
                let live = self.by_name(&p.name).ok_or_else(|| {
                    HostError::text(
                        "Элемент был удален из формы",
                        "Item was deleted from the form",
                    )
                })?;
                Some(live)
            }
            _ => return Err(bad_parent().into()),
        };
        let group = parent_obj.as_ref().map(|p| p.name.clone());
        let parent_class = container_class(parent_obj.as_deref());
        let allowed_child = match parent_class {
            1 => true,
            2 => matches!(type_name, "КнопкаФормы" | "ГруппаФормы"),
            3 => {
                type_name == "ПолеФормы"
                    || type_name == "ГруппаФормы"
                        && !parent_obj.as_ref().is_some_and(|p| {
                            p.current_kind() == ItemKind::ColumnGroup
                                && p.prop("Группировка").is_some_and(|v| {
                                    matches!(
                                        bsl_stdlib::api::system_enum_names(&v),
                                        Some((_, "InCell"))
                                    )
                                })
                        })
            }
            4 => type_name == "ГруппаФормы",
            _ => false,
        };
        if !allowed_child {
            return Err(HostError::text(
                "Недопустимое значение параметра",
                "Invalid parameter value",
            )
            .into());
        }
        let kind = match kind {
            ItemKind::UsualGroup => match parent_class {
                4 => ItemKind::Page,
                3 => ItemKind::ColumnGroup,
                2 => ItemKind::Popup,
                _ => ItemKind::CommandBar,
            },
            k => k,
        };
        let mut props = vec![
            ("Имя".to_string(), Value::from(name.as_str())),
            ("Видимость".to_string(), Value::Bool(true)),
            ("Доступность".to_string(), Value::Bool(true)),
            ("Заголовок".to_string(), Value::from("")),
            ("Подсказка".to_string(), Value::from("")),
        ];
        let enums: &[(&str, &str, &str)] = match kind {
            ItemKind::Popup => &[
                ("Вид", "FormGroupType", "Popup"),
                ("Отображение", "ButtonRepresentation", "Auto"),
            ],
            ItemKind::CommandBar => &[("Вид", "FormGroupType", "CommandBar")],
            ItemKind::ColumnGroup => &[("Вид", "FormGroupType", "ColumnGroup")],
            ItemKind::Page => &[("Вид", "FormGroupType", "Page")],
            ItemKind::LabelDecoration => &[("Вид", "FormDecorationType", "Label")],
            ItemKind::Button => &[
                ("Вид", "FormButtonType", "UsualButton"),
                ("Отображение", "ButtonRepresentation", "Auto"),
                (
                    "ПоложениеВКоманднойПанели",
                    "ButtonLocationInCommandBar",
                    "Auto",
                ),
            ],
            _ => &[],
        };
        for (prop, ty, value) in enums {
            if let Some(v) = bsl_stdlib::api::system_enum_value(ty, value) {
                props.push((prop.to_string(), v));
            }
        }
        if type_name == "ПолеФормы" {
            for p in ["Маска", "ФормаВыбора", "ФорматРедактирования"]
            {
                props.push((p.to_string(), Value::from("")));
            }
        }
        if kind == ItemKind::Button {
            props.push(("ИмяКоманды".to_string(), Value::from("")));
            props.push((
                "Картинка".to_string(),
                ex.construct_by_name("Картинка", &mut [])?,
            ));
            props.push(("Пометка".to_string(), Value::Bool(false)));
            props.push(("ТолькоВоВсехДействиях".to_string(), Value::Undefined));
        }
        let cm = if matches!(type_name, "ПолеФормы" | "ТаблицаФормы" | "ДекорацияФормы")
        {
            let cm = make_predefined_context_menu(&name, &self.items.borrow(), self.me.clone());
            props.push(("КонтекстноеМеню".to_string(), Value::Object(cm.clone())));
            Some(cm)
        } else {
            None
        };
        let it = Rc::new(ItemObject {
            t: type_idx(type_name),
            ext: std::cell::Cell::new(ext_of(&kind, false)),
            own: own_props(&kind),
            name: name.clone(),
            props: RefCell::new(props),
            children: Rc::new(ItemsObject {
                t: type_idx("ЭлементыФормы"),
                items: RefCell::new(Vec::new()),
                me: std::rc::Weak::new(),
                form: RefCell::new(None),
                top_children: RefCell::new(std::rc::Weak::new()),
                ops: RefCell::new(Vec::new()),
            }),
            created: Some(Created {
                parent: group.clone(),
                before: before.clone(),
                offset: self.next_created_offset(),
            }),
            list: None,
            choices: Vec::new(),
            described_choices: RefCell::new(None),
            collapse: Collapse::default(),
            log: RefCell::new(Vec::new()),
            actions: RefCell::new(Vec::new()),
            colors: (false, false),
            described_link: false,
            described_default: false,
            described: Vec::new(),
            picture_ref: None,
            parent: RefCell::new(std::rc::Weak::new()),
            root: RefCell::new(std::rc::Weak::new()),
            autofill_menu: std::cell::Cell::new(false),
            initial_kind: kind,
            predefined: false,
            deleted: std::cell::Cell::new(false),
        });
        *it.root.borrow_mut() = self.me.clone();
        if let Some(cm) = &cm {
            *cm.parent.borrow_mut() = Rc::downgrade(&it);
        }
        if let Some(g) = parent_obj {
            *it.parent.borrow_mut() = Rc::downgrade(&g);
            let mut children = g.children.items.borrow_mut();
            let at = before
                .as_deref()
                .and_then(|b| children.iter().position(|x| x.name == b))
                .unwrap_or(children.len());
            children.insert(at, it.clone());
        } else if let Some(top) = self.top_children.borrow().upgrade() {
            let mut children = top.items.borrow_mut();
            let at = before
                .as_deref()
                .and_then(|b| children.iter().position(|x| x.name == b))
                .unwrap_or(children.len());
            children.insert(at, it.clone());
        }
        {
            let mut items = self.items.borrow_mut();
            if let Some(cm) = cm {
                items.push(cm);
            }
            items.push(it.clone());
        }
        self.ops.borrow_mut().push(ItemOp::Create(it.name.clone()));
        Ok(Value::Object(it as ObjRef))
    }

    fn remove(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let v = args::value(ex, args, 0)?;
        let Some(it) = v
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<ItemObject>())
        else {
            return Err(HostError::text(
                "Неверный тип параметра (1)",
                "Invalid parameter type (1)",
            )
            .into());
        };
        if it.created.is_none() {
            return Err(HostError::not_implemented(
                "ЭлементыФормы.Удалить",
                "элемент описания формы",
            )
            .into());
        }
        fn take(items: &RefCell<Vec<Rc<ItemObject>>>, name: &str) -> Option<Rc<ItemObject>> {
            let mut items = items.borrow_mut();
            let at = items.iter().position(|x| same(&x.name, name))?;
            Some(items.remove(at))
        }
        fn collect_subtree(node: &ItemObject, out: &mut Vec<String>) {
            node.deleted.set(true);
            out.push(node.name.clone());
            if let Some(Value::Object(cm_obj)) = node.prop("КонтекстноеМеню")
                && let Some(cm) = cm_obj.as_any().downcast_ref::<ItemObject>()
            {
                collect_subtree(cm, out);
            }
            for c in node.children.items.borrow().iter() {
                collect_subtree(c, out);
            }
        }
        let mut subtree = Vec::new();
        collect_subtree(it, &mut subtree);
        if let Some(p) = it.parent.borrow().upgrade() {
            drop(take(&p.children.items, &it.name));
        } else if let Some(top) = self.top_children.borrow().upgrade() {
            drop(take(&top.items, &it.name));
        }
        *it.parent.borrow_mut() = std::rc::Weak::new();
        self.items
            .borrow_mut()
            .retain(|x| !subtree.iter().any(|n| same(&x.name, n)));
        let mut ops = self.ops.borrow_mut();
        let created_here = ops
            .iter()
            .find_map(|op| match op {
                ItemOp::Create(n) if same(n, &it.name) => Some(true),
                ItemOp::Move { item, .. } if same(item, &it.name) => Some(false),
                ItemOp::Delete { item, .. } if same(item, &it.name) => Some(false),
                _ => None,
            })
            .unwrap_or(false);
        ops.retain(|op| match op {
            ItemOp::Create(n) => !subtree.iter().any(|d| same(n, d)),
            ItemOp::Move { item, .. } => !subtree.iter().any(|d| same(item, d)),
            ItemOp::Delete { .. } => true,
        });
        for op in ops.iter_mut() {
            if let ItemOp::Move {
                parent,
                after_before,
                ..
            } = op
            {
                if parent
                    .as_deref()
                    .is_some_and(|p| subtree.iter().any(|d| same(p, d)))
                {
                    *parent = None;
                }
                if after_before
                    .as_deref()
                    .is_some_and(|a| subtree.iter().any(|d| same(a, d)))
                {
                    *after_before = None;
                }
            }
        }
        if !created_here && let Some(c) = &it.created {
            ops.push(ItemOp::Delete {
                item: it.name.clone(),
                offset: c.offset,
            });
        }
        Ok(Value::Undefined)
    }

    fn next_created_offset(&self) -> i32 {
        self.items
            .borrow()
            .iter()
            .filter_map(|i| i.created.as_ref().map(|c| c.offset + created_span(i)))
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn begin_answer(&self) {
        self.ops.borrow_mut().clear();
    }

    pub(crate) fn has_structure_changes(&self) -> bool {
        self.ops
            .borrow()
            .iter()
            .any(|op| matches!(op, ItemOp::Move { .. } | ItemOp::Delete { .. }))
    }

    pub(crate) fn places(&self) -> Vec<ItemPlace> {
        let top = self.top_children.borrow().upgrade();
        self.items
            .borrow()
            .iter()
            .map(|i| {
                let parent = i.parent.borrow().upgrade();
                let index = match (&parent, &top) {
                    (Some(p), _) => p
                        .children
                        .items
                        .borrow()
                        .iter()
                        .position(|x| Rc::ptr_eq(x, i)),
                    (None, Some(t)) => t.items.borrow().iter().position(|x| Rc::ptr_eq(x, i)),
                    (None, None) => None,
                };
                (
                    i.name.clone(),
                    parent.map(|p| p.name.clone()),
                    index.unwrap_or(usize::MAX),
                )
            })
            .collect()
    }

    fn move_item(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let v_elem = args::value(ex, args, 0)?;
        let Some(elem_raw) = v_elem
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<ItemObject>())
        else {
            return Err(HostError::text(
                "Неверный тип параметра (1)",
                "Invalid parameter type (1)",
            )
            .into());
        };
        let Some(elem) = self.by_name(&elem_raw.name) else {
            return Err(HostError::text(
                "Недопустимое значение параметра (параметр номер '1')",
                "Invalid parameter value (parameter number '1')",
            )
            .into());
        };

        let v_parent = args::value(ex, args, 1)?;
        let target: Option<Rc<ItemObject>> = if v_parent.as_object().is_some_and(|o| {
            o.as_any()
                .downcast_ref::<crate::form::ServerFormObject>()
                .is_some()
        }) {
            None
        } else if let Some(p_raw) = v_parent
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<ItemObject>())
        {
            let Some(p) = self.by_name(&p_raw.name) else {
                return Err(HostError::text(
                    "Недопустимое значение параметра (параметр номер '2')",
                    "Invalid parameter value (parameter number '2')",
                )
                .into());
            };
            if !p.is_container() {
                return Err(HostError::text(
                    "Недопустимое значение параметра (параметр номер '2')",
                    "Invalid parameter value (parameter number '2')",
                )
                .into());
            }
            Some(p)
        } else {
            return Err(HostError::text(
                "Неверный тип параметра (2)",
                "Invalid parameter type (2)",
            )
            .into());
        };

        let v_before = args::value(ex, args, 2)?;
        let before: Option<Rc<ItemObject>> = match &v_before {
            Value::Undefined => None,
            Value::Object(o) => {
                let Some(b_raw) = o.as_any().downcast_ref::<ItemObject>() else {
                    return Err(HostError::text(
                        "Неверный тип параметра (4)",
                        "Invalid parameter type (4)",
                    )
                    .into());
                };
                self.by_name(&b_raw.name)
            }
            _ => {
                return Err(HostError::text(
                    "Неверный тип параметра (4)",
                    "Invalid parameter type (4)",
                )
                .into());
            }
        };

        if !can_move(target.as_deref(), &elem) {
            return Ok(Value::Undefined);
        }

        let old_parent = elem.parent.borrow().upgrade();
        let same_parent = match (&old_parent, &target) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };

        if matches!(
            elem.prop("АктивизироватьПоУмолчанию"),
            Some(Value::Bool(true))
        ) && enclosing_scope(old_parent.as_deref()) != enclosing_scope(target.as_deref())
        {
            elem.note("АктивизироватьПоУмолчанию", &Value::Bool(false));
            elem.put("АктивизироватьПоУмолчанию", Value::Bool(false));
        }

        if let Some(old_p) = &old_parent {
            let mut items = old_p.children.items.borrow_mut();
            if let Some(pos) = items.iter().position(|x| Rc::ptr_eq(x, &elem)) {
                items.remove(pos);
            }
        } else if let Some(top) = self.top_children.borrow().upgrade() {
            let mut items = top.items.borrow_mut();
            if let Some(pos) = items.iter().position(|x| Rc::ptr_eq(x, &elem)) {
                items.remove(pos);
            }
        }
        *elem.parent.borrow_mut() = std::rc::Weak::new();

        let old_class = container_class(old_parent.as_deref());
        let target_class = container_class(target.as_deref());
        let kind_change = if !same_parent {
            adapt_moved_kind(&elem, old_class, target_class)
        } else {
            None
        };

        let insert_into = |items: &RefCell<Vec<Rc<ItemObject>>>| -> Option<String> {
            let mut list = items.borrow_mut();
            match &before {
                None => {
                    list.push(elem.clone());
                    None
                }
                Some(b) => {
                    let idx = list.iter().position(|x| Rc::ptr_eq(x, b)).unwrap_or(0);
                    list.insert(idx, elem.clone());
                    list.get(idx + 1).map(|next| next.name.clone())
                }
            }
        };
        let after_before = if let Some(t) = &target {
            *elem.parent.borrow_mut() = Rc::downgrade(t);
            insert_into(&t.children.items)
        } else if let Some(top) = self.top_children.borrow().upgrade() {
            insert_into(&top.items)
        } else {
            None
        };

        self.ops.borrow_mut().push(ItemOp::Move {
            item: elem.name.clone(),
            parent: target.as_ref().map(|t| t.name.clone()),
            after_before,
            kind_change,
        });
        Ok(Value::Undefined)
    }
}

impl HostObject for ItemsObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.find(name).and_then(own)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        own_index(m).map(|_| MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match own_index(m).and_then(|i| self.at(i)) {
            Some(i) => Ok(Value::Object(i as ObjRef)),
            None => Err(refuse(self.t, m).into()),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(self.t, m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_ru(self.t, m).unwrap_or("") {
            "Найти" => {
                let name = args::text(ex, args, 0)?;
                Ok(self
                    .find(&name)
                    .and_then(|i| self.at(i))
                    .map(|i| Value::Object(i as ObjRef))
                    .unwrap_or_default())
            }
            "Количество" => Ok(Value::from(self.items.borrow().len() as i64)),
            "Добавить" if self.t == type_idx("ВсеЭлементыФормы") => {
                self.add(ex, args)
            }
            "Удалить" if self.t == type_idx("ВсеЭлементыФормы") => {
                self.remove(ex, args)
            }
            "Вставить" if self.t == type_idx("ВсеЭлементыФормы") => {
                let before = match args::value(ex, args, 3)? {
                    Value::Undefined => None,
                    Value::Object(o) => Some(
                        o.as_any()
                            .downcast_ref::<ItemObject>()
                            .ok_or_else(|| {
                                HostError::text(
                                    "Неверный тип параметра (4)",
                                    "Invalid parameter type (4)",
                                )
                            })?
                            .name
                            .clone(),
                    ),
                    _ => {
                        return Err(HostError::text(
                            "Неверный тип параметра (4)",
                            "Invalid parameter type (4)",
                        )
                        .into());
                    }
                };
                let n = args.len().min(3);
                self.add_before(ex, &mut args[..n], before)
            }
            "Переместить" if self.t == type_idx("ВсеЭлементыФормы") => {
                self.move_item(ex, args)
            }
            "Получить" => {
                let i = match args::value(ex, args, 0)? {
                    Value::Number(n) => n.to_i64().and_then(|i| usize::try_from(i).ok()),
                    _ => None,
                };
                i.and_then(|i| self.at(i))
                    .map(|i| Value::Object(i as ObjRef))
                    .ok_or_else(|| {
                        HostError::text(
                            "Индекс находится за границами диапазона",
                            "Index is out of range",
                        )
                        .into()
                    })
            }
            _ => Err(refuse(self.t, m).into()),
        }
    }
    fn index_get(&self, _ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let found = match key {
            Value::String(s) => self.find(&s.to_string_lossy()),
            Value::Number(n) => n.to_i64().and_then(|i| usize::try_from(i).ok()),
            _ => None,
        };
        found
            .and_then(|i| self.at(i))
            .map(|i| Value::Object(i as ObjRef))
            .ok_or_else(|| {
                HostError::key("bsl:IDS_RTE_PROP_NOTFOUND")
                    .with_arg("")
                    .into()
            })
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.items.borrow().len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.at(i)
            .map(|i| Value::Object(i as ObjRef))
            .ok_or_else(|| HostError::text("Нет элемента", "No item").into())
    }
}

impl ItemsObject {
    pub(crate) fn picture_marked(&self) -> Vec<Rc<ItemObject>> {
        self.items
            .borrow()
            .iter()
            .filter(|i| i.prop(PICTURE_CHANGED).is_some())
            .cloned()
            .collect()
    }

    pub(crate) fn clear_picture_marks(&self) {
        for i in self.items.borrow().iter() {
            i.props.borrow_mut().retain(|(k, _)| k != PICTURE_CHANGED);
        }
    }

    pub(crate) fn item_ops(&self) -> Vec<ItemOp> {
        self.ops.borrow().clone()
    }

    pub(crate) fn has_moves(&self) -> bool {
        self.ops
            .borrow()
            .iter()
            .any(|op| matches!(op, ItemOp::Move { .. }))
    }

    pub(crate) fn top(&self, names: &[&str]) -> Rc<ItemsObject> {
        let top = Rc::new(ItemsObject {
            t: type_idx("ЭлементыФормы"),
            items: RefCell::new(names.iter().filter_map(|n| self.by_name(n)).collect()),
            me: std::rc::Weak::new(),
            form: RefCell::new(None),
            top_children: RefCell::new(std::rc::Weak::new()),
            ops: RefCell::new(Vec::new()),
        });
        *self.top_children.borrow_mut() = Rc::downgrade(&top);
        top
    }

    pub(crate) fn by_name(&self, name: &str) -> Option<Rc<ItemObject>> {
        self.items
            .borrow()
            .iter()
            .find(|i| same(&i.name, name))
            .cloned()
    }

    pub(crate) fn set_form(&self, form: std::rc::Weak<dyn HostObject>) {
        *self.form.borrow_mut() = Some(form);
    }

    pub(crate) fn all(&self) -> Vec<Rc<ItemObject>> {
        self.items.borrow().clone()
    }

    pub(crate) fn created(&self) -> Vec<(Rc<ItemObject>, Created)> {
        self.items
            .borrow()
            .iter()
            .filter_map(|i| i.created.clone().map(|c| (i.clone(), c)))
            .collect()
    }
}

impl ItemObject {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
    pub(crate) fn property(&self, name: &str) -> Option<Value> {
        self.prop(name)
    }
    pub(crate) fn put(&self, name: &str, v: Value) {
        let mut props = self.props.borrow_mut();
        let old = match props.iter_mut().find(|(n, _)| same(n, name)) {
            Some(p) => Some(std::mem::replace(&mut p.1, v)),
            None => {
                props.push((name.to_string(), v));
                None
            }
        };
        drop(props);
        drop(old);
    }
    pub(crate) fn set_state(&self, st: Option<Value>) {
        self.props.borrow_mut().retain(|(n, _)| n != STATE);
        if let Some(v) = st {
            self.props.borrow_mut().push((STATE.to_string(), v));
        }
    }
    pub(crate) fn state(&self) -> Option<Value> {
        self.prop(STATE)
    }
    fn prop(&self, name: &str) -> Option<Value> {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, v)| v.clone())
    }
}

fn described_choice(
    ex: &mut Execution,
    item: &str,
    v: &crate::described::ChoiceValue,
) -> CallResult<Value> {
    use crate::described::ChoiceValue as C;
    let refused = |what: &str| -> CallError {
        HostError::not_implemented(
            "ПолеФормы",
            &format!("СписокВыбора ({item}: {what} описания)"),
        )
        .into()
    };
    Ok(match v {
        C::Str(s) => Value::from(s.as_str()),
        C::Bool(b) => Value::Bool(*b),
        C::Decimal(d) => {
            Value::Number(bsl_prim::Number::parse(d).ok_or_else(|| refused(&format!("число {d}")))?)
        }
        C::Ref(r) => {
            let parts: Vec<&str> = r.split('.').collect();
            match parts.as_slice() {
                ["Enum", name, "EnumValue", value] => {
                    let enums = ex.global_property("Перечисления")?;
                    let manager = ex.get_member(&enums, name)?;
                    ex.get_member(&manager, value)?
                }
                _ => return Err(refused(&format!("ссылка {r}"))),
            }
        }
        C::Other(t, _) => return Err(refused(&format!("значение типа {t}"))),
    })
}

#[derive(Default)]
struct Collapse {
    behavior: Option<String>,
    collapsed: std::cell::Cell<bool>,
    changed: std::cell::Cell<bool>,
}

pub(crate) const ACTION_CHANGE: &str = "#Действие:";
pub(crate) const CHOICE_LIST_CHANGE: &str = "#СписокВыбора";

impl ItemObject {
    fn note(&self, name: &str, v: &Value) {
        if self.created.is_none() {
            return;
        }
        let same_value = self
            .prop(name)
            .is_some_and(|old| bsl_vm::ops::equal(&old, v));
        if !same_value {
            self.log.borrow_mut().push((name.to_string(), v.clone()));
        }
    }

    pub(crate) fn changes(&self) -> Vec<(String, Value)> {
        self.log.borrow().clone()
    }

    pub(crate) fn described_link(&self) -> bool {
        self.described_link
    }

    fn same_picture(&self, ex: &mut Execution, v: &Value) -> CallResult<bool> {
        let current = match self.prop("Картинка") {
            Some(c) => c,
            None => match self.picture_ref.as_deref().and_then(|r| {
                r.strip_prefix("StdPicture.")
                    .or_else(|| r.strip_prefix("CommonPicture."))
            }) {
                Some(name) => {
                    let library = ex.global_property("БиблиотекаКартинок")?;
                    match ex.get_member(&library, name) {
                        Ok(p) => p,
                        Err(_) => return Ok(false),
                    }
                }
                None => {
                    return Ok(matches!(
                        crate::proto::picture_kind(ex, v),
                        crate::proto::PictureKind::Empty
                    ));
                }
            },
        };
        let text = |ex: &mut Execution, x: &Value| -> CallResult<Option<String>> {
            Ok(
                match ex.call_global("ЗначениеВСтрокуВнутр", &mut [bsl_vm::Arg::Val(x.clone())])?
                {
                    Value::String(s) => Some(s.to_string_lossy()),
                    _ => None,
                },
            )
        };
        let (a, b) = (text(ex, &current)?, text(ex, v)?);
        Ok(a.is_some() && a == b)
    }

    fn is_popup(&self) -> bool {
        self.t == type_idx("ГруппаФормы")
            && self.prop("Вид").is_some_and(|v| {
                matches!(
                    bsl_stdlib::api::system_enum_names(&v),
                    Some(("FormGroupType", "Popup"))
                )
            })
    }

    pub(crate) fn described_members(&self) -> &[(&'static str, Value)] {
        &self.described
    }

    pub(crate) fn actions(&self) -> Vec<(String, String)> {
        self.actions.borrow().clone()
    }

    pub(crate) fn child_names(&self) -> Vec<String> {
        self.children
            .items
            .borrow()
            .iter()
            .map(|c| c.name.clone())
            .collect()
    }

    pub(crate) fn live_children(&self) -> Vec<Rc<ItemObject>> {
        self.children.items.borrow().clone()
    }

    pub(crate) fn created_at(&self) -> Option<&Created> {
        self.created.as_ref()
    }

    pub(crate) fn is_type(&self, name: &str) -> bool {
        self.t == type_idx(name)
    }

    pub(crate) fn parent_name(&self) -> Option<String> {
        self.parent.borrow().upgrade().map(|p| p.name.clone())
    }

    pub(crate) fn ancestors_visible(&self) -> bool {
        let mut cur = self.parent.borrow().upgrade();
        while let Some(p) = cur {
            if matches!(p.prop("Видимость"), Some(Value::Bool(false))) {
                return false;
            }
            cur = p.parent.borrow().upgrade();
        }
        true
    }

    pub(crate) fn button_group_representation(&self) -> Option<String> {
        let mut cur = self.parent.borrow().upgrade();
        while let Some(p) = cur {
            let button_group = p.is_type("ГруппаФормы")
                && p.prop("Вид").is_some_and(|v| {
                    matches!(
                        bsl_stdlib::api::system_enum_names(&v),
                        Some(("FormGroupType", "ButtonGroup"))
                    )
                });
            if !button_group {
                return None;
            }
            match p
                .prop("Отображение")
                .as_ref()
                .and_then(bsl_stdlib::api::system_enum_names)
            {
                Some(("ButtonGroupRepresentation", r)) if r != "Auto" => {
                    return Some(r.to_string());
                }
                _ => {}
            }
            cur = p.parent.borrow().upgrade();
        }
        None
    }

    pub(crate) fn is_container(&self) -> bool {
        self.is_type("ГруппаФормы")
            || self.is_type("ТаблицаФормы")
            || (self.is_type("ДополнениеЭлементаФормы")
                && self.initial_kind == ItemKind::SearchControlAddition)
    }

    pub(crate) fn current_kind(&self) -> ItemKind {
        if self.is_type("ГруппаФормы")
            && let Some(v) = self.prop("Вид")
            && let Some(("FormGroupType", k)) = bsl_stdlib::api::system_enum_names(&v)
        {
            return match k {
                "UsualGroup" => ItemKind::UsualGroup,
                "Popup" => ItemKind::Popup,
                "ButtonGroup" => ItemKind::ButtonGroup,
                "CommandBar" => ItemKind::CommandBar,
                "Pages" => ItemKind::Pages,
                "Page" => ItemKind::Page,
                "ColumnGroup" => ItemKind::ColumnGroup,
                _ => self.initial_kind.clone(),
            };
        }
        if self.is_type("ПолеФормы")
            && let Some(v) = self.prop("Вид")
            && let Some(("FormFieldType", k)) = bsl_stdlib::api::system_enum_names(&v)
        {
            return match k {
                "InputField" => ItemKind::InputField,
                "LabelField" => ItemKind::LabelField,
                "CheckBoxField" => ItemKind::CheckBoxField,
                "PictureField" => ItemKind::PictureField,
                "RadioButtonField" => ItemKind::RadioButtonField,
                "SpreadSheetDocumentField" => ItemKind::SpreadSheetDocumentField,
                _ => self.initial_kind.clone(),
            };
        }
        if self.is_type("ДекорацияФормы")
            && let Some(v) = self.prop("Вид")
            && let Some(("FormDecorationType", k)) = bsl_stdlib::api::system_enum_names(&v)
        {
            return match k {
                "Label" => ItemKind::LabelDecoration,
                "Picture" => ItemKind::PictureDecoration,
                _ => self.initial_kind.clone(),
            };
        }
        self.initial_kind.clone()
    }

    fn live_parent_class(&self) -> u8 {
        let parent = self.parent.borrow().upgrade();
        container_class(parent.as_deref())
    }

    fn set_collapsed(&self, hide: bool) -> CallResult<()> {
        match self.group_behavior().as_str() {
            "Collapsible" if self.created.is_none() => {
                if self.collapse.collapsed.replace(hide) != hide {
                    self.collapse.changed.set(true);
                }
                Ok(())
            }
            "Usual" | "Auto" => Ok(()),
            b => Err(HostError::not_implemented(
                "ГруппаФормы",
                &format!(
                    "{} (Поведение {b}{})",
                    if hide {
                        "Скрыть"
                    } else {
                        "Показать"
                    },
                    if self.created.is_some() {
                        ", группа добавлена кодом"
                    } else {
                        ""
                    }
                ),
            )
            .into()),
        }
    }

    fn group_behavior(&self) -> String {
        self.prop("Поведение")
            .as_ref()
            .and_then(bsl_stdlib::api::system_enum_names)
            .map(|(_, n)| n.to_string())
            .or_else(|| self.collapse.behavior.clone())
            .unwrap_or_else(|| "Auto".to_string())
    }

    pub(crate) fn take_collapse_change(&self) -> Option<bool> {
        self.collapse
            .changed
            .replace(false)
            .then(|| self.collapse.collapsed.get())
    }

    pub(crate) fn set_collapsed_from_client(&self, collapsed: bool) {
        self.collapse.collapsed.set(collapsed);
    }

    pub(crate) fn has_described_choices(&self) -> bool {
        !self.choices.is_empty()
    }

    pub(crate) fn described_choice_items(&self) -> Option<Vec<(Value, String, bool)>> {
        self.described_choices.borrow().clone()
    }

    pub(crate) fn choice_list_as_described(&self) -> bool {
        let Some(described) = self.described_choices.borrow().clone() else {
            return false;
        };
        let Some(now) = self
            .prop("СписокВыбора")
            .as_ref()
            .and_then(bsl_stdlib::value_list_items)
        else {
            return false;
        };
        now.len() == described.len()
            && now
                .iter()
                .zip(described.iter())
                .all(|(a, b)| bsl_vm::ops::equal(&a.0, &b.0) && a.1 == b.1 && a.2 == b.2)
    }

    fn member(&self, m: MemberId) -> (TypeIdx, MemberId, Option<&'static str>) {
        match (crate::names::ext_index(m), self.ext.get()) {
            (Some(k), Some(ext)) => (ext, k, member_ru(ext, k)),
            _ => (self.t, m, member_ru(self.t, m)),
        }
    }
}

impl HostObject for ItemObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        if let Some(i) = self.own.iter().position(|p| same(p, name)) {
            return crate::names::own(i);
        }
        let found = self
            .ext
            .get()
            .and_then(|ext| crate::names::ext_member(ext, name))
            .map(|(m, _)| m);
        if found.is_none() && self.submenu_importance(name) {
            return Some(SUBMENU_IMPORTANCE);
        }
        if found.is_none() && self.ctx_autofill(name) {
            return Some(CTX_AUTOFILL);
        }
        found
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m == SUBMENU_IMPORTANCE || m == CTX_AUTOFILL {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        if crate::names::own_index(m).is_some_and(|i| i < self.own.len()) {
            return Some(MemberKind::Property {
                readable: true,
                writable: false,
            });
        }
        let ext = self.ext.get()?;
        let (_, k, name) = self.member(m);
        let _ = k;
        crate::names::ext_member(ext, name?).and_then(|(_, kind)| kind)
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if self.deleted.get() {
            return Err(HostError::text(
                "Элемент был удален из формы",
                "Item was deleted from the form",
            )
            .into());
        }
        if m == SUBMENU_IMPORTANCE {
            return self.prop(DISPLAY_IMPORTANCE).ok_or_else(|| {
                HostError::not_implemented("ГруппаФормы", DISPLAY_IMPORTANCE).into()
            });
        }
        if m == CTX_AUTOFILL {
            return Ok(self.prop("Автозаполнение").unwrap_or(Value::Bool(true)));
        }
        if let Some(&own) = crate::names::own_index(m).and_then(|i| self.own.get(i)) {
            if self.prop(own).is_none() {
                let v = ex.construct_by_name("Массив", &mut [])?;
                self.props.borrow_mut().push((own.to_string(), v));
            }
            if let Some(Value::String(t)) = self.prop(own)
                && let Some(what) = t.to_string_lossy().strip_prefix(UNREAD_ROWS)
            {
                return Err(HostError::not_implemented(own, what).into());
            }
            return Ok(self.prop(own).unwrap_or_default());
        }
        let (t, k, name) = self.member(m);
        let name = name.unwrap_or("");
        if name == "КнопкаПоУмолчанию"
            && self.t == type_idx("КнопкаФормы")
            && self.prop(name).is_none()
        {
            return Ok(Value::Bool(self.described_default));
        }
        if name == "КонтекстноеМеню" && self.initial_kind == ItemKind::ExtendedTooltip
        {
            return Err(HostError::text(
                "Декорация является расширенной подсказкой",
                "Decoration is an extended tooltip",
            )
            .into());
        }
        if name == "РасширеннаяПодсказка"
            && matches!(
                self.initial_kind,
                ItemKind::ContextMenu | ItemKind::AutoCommandBar
            )
        {
            return Err(HostError::text(
                "Свойство не поддерживается для данного вида элемента",
                "Property is not supported for this item kind",
            )
            .into());
        }
        if name == "ПодчиненныеЭлементы" {
            if self.autofill_menu.get() {
                return Err(HostError::not_implemented(
                    "ГруппаФормы",
                    &format!(
                        "ПодчиненныеЭлементы контекстного меню {} с автозаполнением",
                        self.name
                    ),
                )
                .into());
            }
            return Ok(Value::Object(self.children.clone()));
        }
        if name == "Родитель" {
            if let Some(p) = self.parent.borrow().upgrade() {
                return Ok(Value::Object(p));
            }
            let form = self
                .root
                .borrow()
                .upgrade()
                .and_then(|r| r.form.borrow().as_ref().and_then(|f| f.upgrade()));
            return form.map(Value::Object).ok_or_else(|| refuse(t, k).into());
        }
        if name == "Период"
            && self.prop(name).is_none()
            && self.ext.get().is_some()
            && self.ext.get() == ext_of(&ItemKind::Table, true)
        {
            let v = ex.construct_by_name("СтандартныйПериод", &mut [])?;
            self.props.borrow_mut().push((name.to_string(), v));
        }
        if name == "ТекущиеДанные" && self.t == type_idx("ТаблицаФормы") {
            return Err(HostError::text(
                "Текущие данные таблицы недоступны на сервере",
                "Current table data not available on server",
            )
            .into());
        }
        if self.t == type_idx("ДинамическийСписок")
            && (name == COMPOSER || LIST_PARTS.iter().any(|(p, _, _)| *p == name))
        {
            self.list_parts(ex)?;
        }
        if name == "ТекущаяСтраница"
            && self.prop(name).is_none()
            && let Some(first) = self.children.at(0)
        {
            let page: ObjRef = first;
            return Ok(Value::Object(page));
        }
        if matches!(name, "ЦветФона" | "ЦветТекста")
            && self.prop(name).is_none()
            && self.created.is_none()
        {
            let described = if name == "ЦветФона" {
                self.colors.0
            } else {
                self.colors.1
            };
            if !described {
                let v = ex.construct_by_name("Цвет", &mut [])?;
                self.props.borrow_mut().push((name.to_string(), v));
            }
        }
        if name == "Картинка"
            && self.prop(name).is_none()
            && self.created.is_none()
            && (self.t == type_idx("КнопкаФормы") || self.is_popup())
        {
            let v = match self.picture_ref.as_deref() {
                None => ex.construct_by_name("Картинка", &mut [])?,
                Some(r) => {
                    let name = r
                        .strip_prefix("StdPicture.")
                        .or_else(|| r.strip_prefix("CommonPicture."))
                        .ok_or_else(|| -> CallError {
                            HostError::not_implemented("ГруппаФормы", &format!("Картинка ({r})"))
                                .into()
                        })?;
                    let library = ex.global_property("БиблиотекаКартинок")?;
                    ex.get_member(&library, name)?
                }
            };
            self.props.borrow_mut().push((name.to_string(), v));
        }
        if name == "СписокВыбора" && self.prop(name).is_none() {
            let v = ex.construct_by_name("СписокЗначений", &mut [])?;
            for c in &self.choices {
                let value = described_choice(ex, &self.name, &c.value)?;
                let shown = c
                    .presentation
                    .as_ref()
                    .and_then(|l| l.any())
                    .unwrap_or("")
                    .to_string();
                ex.call_method(
                    &v,
                    "Добавить",
                    &mut [
                        Arg::Val(value),
                        Arg::Val(Value::from(shown.as_str())),
                        Arg::Val(Value::Bool(c.checked)),
                    ],
                    true,
                )?;
            }
            if !self.choices.is_empty() {
                *self.described_choices.borrow_mut() = bsl_stdlib::value_list_items(&v);
            }
            self.props.borrow_mut().push((name.to_string(), v));
            if self.created.is_some() {
                self.log
                    .borrow_mut()
                    .push((CHOICE_LIST_CHANGE.to_string(), Value::Undefined));
            }
        }
        self.prop(name).ok_or_else(|| refuse(t, k).into())
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if self.deleted.get() {
            return Err(HostError::text(
                "Элемент был удален из формы",
                "Item was deleted from the form",
            )
            .into());
        }
        if m == SUBMENU_IMPORTANCE {
            self.note(DISPLAY_IMPORTANCE, &v);
            self.put(DISPLAY_IMPORTANCE, v);
            return Ok(());
        }
        if m == CTX_AUTOFILL {
            if matches!(v, Value::Bool(false)) {
                self.autofill_menu.set(false);
            }
            self.note("Автозаполнение", &v);
            self.put("Автозаполнение", v);
            return Ok(());
        }
        let (t, k, name) = self.member(m);
        let Some(name) = name else {
            return Err(refuse(t, k).into());
        };
        if self.t == type_idx("ГруппаФормы")
            && name == "Вид"
            && self.created.is_some()
            && let Some(("FormGroupType", kind)) = bsl_stdlib::api::system_enum_names(&v)
        {
            let allowed: &[&str] = match self.live_parent_class() {
                2 => &["Popup", "ButtonGroup"],
                3 => &["ColumnGroup"],
                4 => {
                    if kind != "Page" {
                        return Err(HostError::not_implemented(
                            "ГруппаФормы",
                            "Вид группы в группе страниц",
                        )
                        .into());
                    }
                    &["Page"]
                }
                _ => &["UsualGroup", "CommandBar", "Pages"],
            };
            if !allowed.contains(&kind) {
                return Err(HostError::key("core85:IDS_PROPERTY_VALUE_MISMATCH").into());
            }
        }
        if name == "Картинка" && self.created.is_none() && !self.same_picture(ex, &v)? {
            self.put(PICTURE_CHANGED, Value::Bool(true));
        }
        if self.t == type_idx("ПолеФормы")
            && name == "Вид"
            && let Some(("FormFieldType", "PictureField")) = bsl_stdlib::api::system_enum_names(&v)
        {
            self.ext.set(ext_of(&ItemKind::PictureField, false));
        }
        if self.t == type_idx("ДекорацияФормы")
            && name == "Вид"
            && let Some(("FormDecorationType", kind)) = bsl_stdlib::api::system_enum_names(&v)
        {
            match kind {
                "Label" => self.ext.set(ext_of(&ItemKind::LabelDecoration, false)),
                "Picture" => self.ext.set(ext_of(&ItemKind::PictureDecoration, false)),
                _ => {}
            }
        }
        if self.t == type_idx("ГруппаФормы")
            && name == "Вид"
            && let Some(("FormGroupType", kind)) = bsl_stdlib::api::system_enum_names(&v)
        {
            let group = match kind {
                "UsualGroup" => Some(ItemKind::UsualGroup),
                "Popup" => Some(ItemKind::Popup),
                "ButtonGroup" => Some(ItemKind::ButtonGroup),
                "CommandBar" => Some(ItemKind::CommandBar),
                "ColumnGroup" => Some(ItemKind::ColumnGroup),
                "Page" => Some(ItemKind::Page),
                "Pages" => Some(ItemKind::Pages),
                _ => None,
            };
            if let Some(g) = group {
                self.ext.set(ext_of(&g, false));
            }
        }
        if self.t == type_idx("КнопкаФормы")
            && name == "ПоложениеВКоманднойПанели"
            && let Some(("ButtonLocationInCommandBar", place)) =
                bsl_stdlib::api::system_enum_names(&v)
        {
            let only = match place {
                "InAdditionalSubmenu" => Some(true),
                "InCommandBar" => Some(false),
                _ => None,
            };
            if let Some(b) = only {
                self.put("ТолькоВоВсехДействиях", Value::Bool(b));
            }
        }
        if self.t == type_idx("КнопкаФормы")
            && name == "ТолькоВоВсехДействиях"
            && matches!(v, Value::Bool(false))
            && self.prop("ПоложениеВКоманднойПанели").is_some_and(|p| {
                matches!(
                    bsl_stdlib::api::system_enum_names(&p),
                    Some(("ButtonLocationInCommandBar", "InAdditionalSubmenu" | "Auto"))
                )
            })
            && let Some(place) = bsl_stdlib::api::system_enum_value(
                "ButtonLocationInCommandBar",
                "InCommandBarAndInAdditionalSubmenu",
            )
        {
            self.put("ПоложениеВКоманднойПанели", place);
        }
        self.note(name, &v);
        let mut props = self.props.borrow_mut();
        let old = match props.iter_mut().find(|(n, _)| same(n, name)) {
            Some(p) => Some(std::mem::replace(&mut p.1, v.clone())),
            None => {
                props.push((name.to_string(), v.clone()));
                None
            }
        };
        drop(props);
        if self.t == type_idx("ДинамическийСписок")
            && let Some(list) = &self.list
        {
            let mut m = list.mutations.get();
            let mut ops = list.ops.get();
            let direct = m.direct;
            let changed = !old.as_ref().is_some_and(|o| bsl_vm::ops::equal(o, &v));
            match name {
                "ТекстЗапроса" => {
                    m.direct = m.direct.saturating_add(1);
                    m.source_reset = true;
                    ops.query_text += 1;
                }
                "ОсновнаяТаблица" => {
                    m.direct = m.direct.saturating_add(1);
                    if changed {
                        m.source_events = m.source_events.saturating_add(1);
                    }
                    ops.main_table += 1;
                }
                "ДинамическоеСчитываниеДанных" | "ВидКлюча" => {
                    if changed {
                        m.direct = m.direct.saturating_add(1);
                        ops.other += 1;
                    }
                }
                "ПроизвольныйЗапрос" => {
                    if changed && matches!(v, Value::Bool(false)) {
                        m.direct = m.direct.saturating_add(1);
                    }
                    if changed {
                        ops.manual_query += 1;
                    }
                }
                "АвтоЗаполнениеДоступныхПолей" => {
                    m.direct = m.direct.saturating_add(1);
                    ops.autofill += 1;
                }
                _ => {}
            }
            ops.direct += m.direct - direct;
            list.mutations.set(m);
            list.ops.set(ops);
        }
        drop(old);
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let (t, k, name) = self.member(m);
        if self.t == type_idx("ДинамическийСписок")
            && let Some(name) = name.filter(|n| RESTRICTIONS.contains(n))
        {
            return self.restrict(ex, name, args);
        }
        match name {
            Some("УстановитьДействие") => {
                let event = args::text(ex, args, 0)?;
                let action = args::text(ex, args, 1)?;
                if self.created.is_some() {
                    self.log.borrow_mut().push((
                        format!("{ACTION_CHANGE}{event}"),
                        Value::from(action.as_str()),
                    ));
                }
                let mut actions = self.actions.borrow_mut();
                match actions.iter_mut().find(|(e, _)| same(e, &event)) {
                    Some(a) => a.1 = action,
                    None => actions.push((event, action)),
                }
                Ok(Value::Undefined)
            }
            Some("Обновить") if self.is_type("ТаблицаФормы") => {
                let path = match self.prop("ПутьКДанным") {
                    Some(Value::String(s)) => s.to_string_lossy(),
                    _ => String::new(),
                };
                let form = self
                    .root
                    .borrow()
                    .upgrade()
                    .and_then(|r| r.form.borrow().as_ref().and_then(|f| f.upgrade()));
                let mut value = form.map(Value::Object);
                for part in path.split('.').filter(|p| !p.is_empty()) {
                    value = match value {
                        Some(v) => ex.get_member(&v, part).ok(),
                        None => None,
                    };
                }
                if !path.is_empty()
                    && let Some(list) = value
                        .as_ref()
                        .and_then(Value::as_object)
                        .and_then(|o| o.as_any().downcast_ref::<ItemObject>())
                        .and_then(|i| i.list.as_ref())
                {
                    let mut ops = list.ops.get();
                    ops.refresh += 1;
                    list.ops.set(ops);
                }
                Ok(Value::Undefined)
            }
            Some(method @ ("Скрыть" | "Показать")) if self.is_type("ГруппаФормы") =>
            {
                self.set_collapsed(method == "Скрыть")?;
                Ok(Value::Undefined)
            }
            Some("Скрыта") if self.is_type("ГруппаФормы") => {
                match self.group_behavior().as_str() {
                    "Collapsible" => Ok(Value::Bool(self.collapse.collapsed.get())),
                    "Usual" | "Auto" => Ok(Value::Bool(false)),
                    _ => Err(refuse(t, k).into()),
                }
            }
            Some("ПолучитьДействие") => {
                let event = args::text(ex, args, 0)?;
                Ok(self
                    .actions
                    .borrow()
                    .iter()
                    .find(|(e, _)| same(e, &event))
                    .map(|(_, a)| Value::from(a.as_str()))
                    .unwrap_or_else(|| Value::from("")))
            }
            _ => Err(refuse(t, k).into()),
        }
    }
}

fn container_class(node: Option<&ItemObject>) -> u8 {
    let mut cur: Option<Rc<ItemObject>> = None;
    let mut direct = true;
    loop {
        let item = match (&cur, node) {
            (Some(c), _) => c.as_ref(),
            (None, Some(n)) => n,
            (None, None) => return 1,
        };
        if item.is_type("ТаблицаФормы") {
            return 3;
        }
        if item.is_type("ДополнениеЭлементаФормы") {
            return if item.initial_kind == ItemKind::SearchControlAddition {
                2
            } else {
                0
            };
        }
        if item.is_type("ГруппаФормы") {
            match item.current_kind() {
                ItemKind::CommandBar
                | ItemKind::Popup
                | ItemKind::ButtonGroup
                | ItemKind::ContextMenu
                | ItemKind::AutoCommandBar => return 2,
                ItemKind::ColumnGroup => return 3,
                ItemKind::Pages => return if direct { 4 } else { 1 },
                ItemKind::Page | ItemKind::UsualGroup => {
                    direct = false;
                    let next = item.parent.borrow().upgrade();
                    cur = next;
                    if cur.is_none() {
                        return 1;
                    }
                    continue;
                }
                _ => return 0,
            }
        }
        return 0;
    }
}

fn enclosing_scope(node: Option<&ItemObject>) -> Option<String> {
    let mut cur: Option<Rc<ItemObject>> = None;
    loop {
        let item = match (&cur, node) {
            (Some(c), _) => c.as_ref(),
            (None, Some(n)) => n,
            (None, None) => return None,
        };
        if item.is_type("ТаблицаФормы")
            || (item.is_type("ГруппаФормы") && item.current_kind() == ItemKind::Page)
        {
            return Some(item.name.clone());
        }
        let next = item.parent.borrow().upgrade();
        cur = next;
        cur.as_ref()?;
    }
}

fn enclosing_table_path(node: Option<&ItemObject>) -> Option<String> {
    let mut cur: Option<Rc<ItemObject>> = None;
    loop {
        let item = match (&cur, node) {
            (Some(c), _) => c.as_ref(),
            (None, Some(n)) => n,
            (None, None) => return None,
        };
        if item.is_type("ТаблицаФормы") {
            return match item.prop("ПутьКДанным") {
                Some(Value::String(s)) => Some(s.to_string_lossy()),
                _ => Some(String::new()),
            };
        }
        let next = item.parent.borrow().upgrade();
        cur = next;
        cur.as_ref()?;
    }
}

fn can_move(parent: Option<&ItemObject>, elem: &ItemObject) -> bool {
    if let Some(p) = parent
        && std::ptr::eq(p, elem)
    {
        return false;
    }
    if elem.predefined {
        return false;
    }
    let old_parent = elem.parent.borrow().upgrade();
    let same_parent = match (&old_parent, parent) {
        (Some(a), Some(b)) => std::ptr::eq(a.as_ref(), b),
        (None, None) => true,
        _ => false,
    };
    if same_parent {
        return true;
    }
    if let Some(p) = parent {
        if !p.is_container() {
            return false;
        }
        let mut up = p.parent.borrow().upgrade();
        while let Some(a) = up {
            if std::ptr::eq(a.as_ref(), elem) {
                return false;
            }
            up = a.parent.borrow().upgrade();
        }
    }
    match container_class(parent) {
        0 => false,
        1 => true,
        2 => {
            if !elem.is_type("ГруппаФормы") {
                if elem.is_type("КнопкаФормы") {
                    return true;
                }
                if elem.is_type("ДополнениеЭлементаФормы") {
                    return elem.current_kind() != ItemKind::ViewStatusAddition
                        && parent.is_some_and(|p| {
                            p.is_type("ГруппаФормы")
                                && matches!(
                                    p.current_kind(),
                                    ItemKind::CommandBar | ItemKind::AutoCommandBar
                                )
                        });
                }
                return false;
            }
            match elem.current_kind() {
                ItemKind::Popup | ItemKind::ButtonGroup => true,
                ItemKind::CommandBar => !elem
                    .children
                    .items
                    .borrow()
                    .iter()
                    .any(|c| c.initial_kind == ItemKind::SearchStringAddition),
                _ => elem.actions.borrow().is_empty() && elem.children.items.borrow().is_empty(),
            }
        }
        3 => {
            if !elem.is_type("ГруппаФормы") {
                if !elem.is_type("ПолеФормы") {
                    return false;
                }
                let dp = match elem.prop("ПутьКДанным") {
                    Some(Value::String(s)) => s.to_string_lossy(),
                    _ => String::new(),
                };
                if dp.is_empty() {
                    return true;
                }
                let target_tp = enclosing_table_path(parent).unwrap_or_default();
                let old_class = container_class(old_parent.as_deref());
                if old_class == 3 {
                    return enclosing_table_path(old_parent.as_deref())
                        .is_some_and(|ot| same(&ot, &target_tp));
                }
                return target_tp.is_empty()
                    || dp
                        .split_once('.')
                        .is_some_and(|(head, _)| same(head, &target_tp))
                    || dp
                        .to_lowercase()
                        .starts_with(&format!("{}.", target_tp.to_lowercase()));
            }
            if let Some(p) = parent
                && p.current_kind() == ItemKind::ColumnGroup
                && p.prop("Группировка").is_some_and(|v| {
                    matches!(bsl_stdlib::api::system_enum_names(&v), Some((_, "InCell")))
                })
            {
                return false;
            }
            if elem.current_kind() != ItemKind::ColumnGroup && !elem.actions.borrow().is_empty() {
                return false;
            }
            elem.children.items.borrow().is_empty()
                || (elem.current_kind() == ItemKind::ColumnGroup
                    && enclosing_table_path(old_parent.as_deref()) == enclosing_table_path(parent))
        }
        4 => {
            if !elem.is_type("ГруппаФормы") {
                return false;
            }
            if matches!(elem.current_kind(), ItemKind::Page | ItemKind::UsualGroup) {
                return true;
            }
            elem.actions.borrow().is_empty() && elem.children.items.borrow().is_empty()
        }
        _ => false,
    }
}

fn adapt_moved_kind(
    elem: &ItemObject,
    old_class: u8,
    target_class: u8,
) -> Option<(&'static str, &'static str)> {
    let set_group = |it: &ItemObject, kind_en: &'static str, kind: ItemKind| {
        if let Some(v) = bsl_stdlib::api::system_enum_value("FormGroupType", kind_en) {
            it.ext.set(ext_of(&kind, false));
            it.note("Вид", &v);
            it.put("Вид", v);
        }
    };
    let set_button = |it: &ItemObject, kind_en: &'static str| {
        if let Some(v) = bsl_stdlib::api::system_enum_value("FormButtonType", kind_en) {
            it.note("Вид", &v);
            it.put("Вид", v);
        }
    };
    let set_field = |it: &ItemObject, kind_en: &'static str, kind: ItemKind| {
        if let Some(v) = bsl_stdlib::api::system_enum_value("FormFieldType", kind_en) {
            it.ext.set(ext_of(&kind, false));
            it.note("Вид", &v);
            it.put("Вид", v);
        }
    };
    fn convert_col_groups(it: &ItemObject) {
        if it.is_type("ГруппаФормы") && it.current_kind() == ItemKind::ColumnGroup {
            if let Some(v) = bsl_stdlib::api::system_enum_value("FormGroupType", "UsualGroup") {
                it.ext.set(ext_of(&ItemKind::UsualGroup, false));
                it.note("Вид", &v);
                it.put("Вид", v);
            }
            for c in it.children.items.borrow().iter() {
                convert_col_groups(c);
            }
        }
    }

    match target_class {
        1 => {
            if elem.is_type("ГруппаФормы") {
                match elem.current_kind() {
                    ItemKind::Popup | ItemKind::ButtonGroup => {
                        set_group(elem, "CommandBar", ItemKind::CommandBar);
                        return Some(("lf:group", "CommandBar"));
                    }
                    ItemKind::Page => {
                        set_group(elem, "UsualGroup", ItemKind::UsualGroup);
                        return Some(("lf:group", "UsualGroup"));
                    }
                    ItemKind::ColumnGroup => {
                        convert_col_groups(elem);
                        return Some(("lf:group", "UsualGroup"));
                    }
                    _ => {}
                }
            } else if elem.is_type("КнопкаФормы") {
                let cur = elem
                    .prop("Вид")
                    .and_then(|v| bsl_stdlib::api::system_enum_names(&v).map(|(_, n)| n))
                    .unwrap_or(if old_class == 2 {
                        "CommandBarButton"
                    } else {
                        "UsualButton"
                    });
                match cur {
                    "CommandBarButton" => {
                        set_button(elem, "UsualButton");
                        return Some(("lf:button", "UsualButton"));
                    }
                    "CommandBarHyperlink" => {
                        set_button(elem, "Hyperlink");
                        return Some(("lf:button", "Hyperlink"));
                    }
                    _ => {}
                }
            }
        }
        2 => {
            if elem.is_type("ГруппаФормы") {
                if !matches!(elem.current_kind(), ItemKind::Popup | ItemKind::ButtonGroup) {
                    set_group(elem, "Popup", ItemKind::Popup);
                    return Some(("lf:group", "Popup"));
                }
            } else if elem.is_type("КнопкаФормы") {
                let cur = elem
                    .prop("Вид")
                    .and_then(|v| bsl_stdlib::api::system_enum_names(&v).map(|(_, n)| n))
                    .unwrap_or(if old_class == 2 {
                        "CommandBarButton"
                    } else {
                        "UsualButton"
                    });
                match cur {
                    "UsualButton" => {
                        set_button(elem, "CommandBarButton");
                        return Some(("lf:button", "CommandBarButton"));
                    }
                    "Hyperlink" => {
                        set_button(elem, "CommandBarHyperlink");
                        return Some(("lf:button", "CommandBarHyperlink"));
                    }
                    _ => {}
                }
            }
        }
        3 => {
            if elem.is_type("ГруппаФормы") && elem.current_kind() != ItemKind::ColumnGroup
            {
                set_group(elem, "ColumnGroup", ItemKind::ColumnGroup);
                return Some(("lf:group", "ColumnGroup"));
            } else if elem.is_type("ПолеФормы")
                && !matches!(
                    elem.current_kind(),
                    ItemKind::LabelField
                        | ItemKind::InputField
                        | ItemKind::CheckBoxField
                        | ItemKind::PictureField
                )
            {
                set_field(elem, "InputField", ItemKind::InputField);
                return Some(("lf:field", "InputField"));
            }
        }
        4 if elem.is_type("ГруппаФормы") && elem.current_kind() != ItemKind::Page => {
            set_group(elem, "Page", ItemKind::Page);
            return Some(("lf:group", "Page"));
        }
        _ => {}
    }
    None
}
