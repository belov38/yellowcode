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
    log: RefCell<Vec<(String, Value)>>,
    actions: RefCell<Vec<(String, String)>>,
    colors: (bool, bool),
    described_link: bool,
    described: Vec<(&'static str, Value)>,
    picture_ref: Option<String>,
    parent: RefCell<std::rc::Weak<ItemObject>>,
    root: RefCell<std::rc::Weak<ItemsObject>>,
    autofill_menu: std::cell::Cell<bool>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ListUserIds {
    pub(crate) filter: String,
    pub(crate) order: String,
    pub(crate) appearance: String,
    pub(crate) items: String,
}

const SUBMENU_IMPORTANCE: MemberId = MemberId(crate::names::OWN_BASE - 1);
const DISPLAY_IMPORTANCE: &str = "ВажностьПриОтображении";

impl ItemObject {
    fn submenu_importance(&self, name: &str) -> bool {
        self.t == type_idx("ГруппаФормы")
            && same(name, DISPLAY_IMPORTANCE)
            && self.ext.get().is_some()
            && self.ext.get() == ext_of(&ItemKind::Popup, false)
    }
}

const PICTURE_CHANGED: &str = "\u{1}picture changed";

#[derive(Clone, Copy, Default)]
struct ListMutations {
    direct: u32,
    source_reset: bool,
    source_events: u32,
}

struct ListState {
    ids: ListUserIds,
    restricted: std::cell::Cell<bool>,
    restrictions: RefCell<[Vec<String>; 3]>,
    mutations: std::cell::Cell<ListMutations>,
}

#[derive(Debug, Clone)]
pub(crate) struct Created {
    pub parent: Option<String>,
    pub in_bar: bool,
    pub in_pages: bool,
    pub before: Option<String>,
}

pub struct ItemsObject {
    t: TypeIdx,
    items: RefCell<Vec<Rc<ItemObject>>>,
    reordered: std::cell::Cell<bool>,
    me: std::rc::Weak<ItemsObject>,
    form: RefCell<Option<std::rc::Weak<dyn HostObject>>>,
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
        | ItemKind::ViewStatusAddition => "ДополнениеФормы",
        _ => "ГруппаФормы",
    }
}

fn ext_of(kind: &ItemKind, list: bool) -> Option<TypeIdx> {
    let en = match kind {
        ItemKind::InputField => "Extension for a text box",
        ItemKind::CheckBoxField => "Extension for a check box field",
        ItemKind::LabelField => {
            return crate::names::type_en_having("Extension for a label", "РежимПароля");
        }
        ItemKind::PictureField => "Extension for a picture field",
        ItemKind::RadioButtonField => "Extension for a radio button field",
        ItemKind::SpreadSheetDocumentField => "Extension for a spreadsheet document",
        ItemKind::LabelDecoration => "Extension for a label",
        ItemKind::PictureDecoration => {
            return crate::names::type_en_having("Extension for a picture", "Картинка");
        }
        ItemKind::UsualGroup => "Extension for a usual group",
        ItemKind::Page => "Extension for a page",
        ItemKind::CommandBar | ItemKind::AutoCommandBar => "Extension for a command bar",
        ItemKind::Popup => "Extension for a popup",
        ItemKind::ButtonGroup => "Extension for a button group",
        ItemKind::ColumnGroup => "Extension for a group of columns",
        ItemKind::Table if list => "Form table extension for dynamic list",
        ItemKind::Stub(s) if s == "CalendarField" => "Extension for a calendar field",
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
            reordered: std::cell::Cell::new(false),
            me: std::rc::Weak::new(),
            form: RefCell::new(None),
        }),
        created: None,
        list: Some(ListState {
            ids,
            restricted: std::cell::Cell::new(false),
            restrictions: RefCell::new(Default::default()),
            mutations: std::cell::Cell::new(ListMutations::default()),
        }),
        choices: Vec::new(),
        described_choices: RefCell::new(None),
        log: RefCell::new(Vec::new()),
        actions: RefCell::new(Vec::new()),
        colors: (false, false),
        described_link: false,
        described: Vec::new(),
        picture_ref: None,
        parent: RefCell::new(std::rc::Weak::new()),
        root: RefCell::new(std::rc::Weak::new()),
        autofill_menu: std::cell::Cell::new(false),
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
        for p in query_parameters(&query) {
            let it = ex.call_method(&items, "Добавить", &mut [], true)?;
            ex.set_member(&it, "Параметр", dcs_objects::new_parameter(&p))?;
            ex.set_member(&it, "Использование", Value::Bool(false))?;
        }
        dcs_objects::reset_composer_notifications(&composer);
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
        ItemKind::Pages => Some(("FormGroupType", "Pages")),
        ItemKind::Page => Some(("FormGroupType", "Page")),
        ItemKind::ColumnGroup => Some(("FormGroupType", "ColumnGroup")),
        ItemKind::InputField => Some(("FormFieldType", "InputField")),
        ItemKind::LabelField => Some(("FormFieldType", "LabelField")),
        ItemKind::CheckBoxField => Some(("FormFieldType", "CheckBoxField")),
        ItemKind::PictureField => Some(("FormFieldType", "PictureField")),
        ItemKind::RadioButtonField => Some(("FormFieldType", "RadioButtonField")),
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
    if item.kind == ItemKind::LabelField {
        out.push((
            "Гиперссылка".to_string(),
            Value::Bool(extra.label_hyperlink.unwrap_or(false)),
        ));
    }
    out
}

fn make(
    item: &Item,
    lists: &dyn Fn(&str) -> bool,
    extras: &std::collections::HashMap<String, crate::described::Extras>,
    all: &mut Vec<Rc<ItemObject>>,
) -> Rc<ItemObject> {
    let start = all.len();
    let mut direct = Vec::new();
    for c in item.children.iter().chain(item.parts.iter()) {
        direct.push(make(c, lists, extras, all));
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
    if matches!(
        type_of(&item.kind),
        "ПолеФормы" | "ТаблицаФормы" | "ДекорацияФормы" | "ДополнениеФормы"
    ) && item.kind != ItemKind::ExtendedTooltip
        && let Some(menu) = part(ItemKind::ContextMenu)
    {
        props.push(("КонтекстноеМеню".to_string(), menu));
        let filled = item
            .children
            .iter()
            .chain(item.parts.iter())
            .zip(direct.iter())
            .find(|(c, _)| c.kind == ItemKind::ContextMenu);
        if let Some((c, o)) = filled
            && c.props.autofill != Some(false)
            && !(matches!(
                item.kind,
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
            ) || matches!(&item.kind, ItemKind::Stub(t) if t == "HTMLDocumentField"))
        {
            o.autofill_menu.set(true);
        }
    }
    if let Some(tip) = part(ItemKind::ExtendedTooltip) {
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
            reordered: std::cell::Cell::new(false),
            me: std::rc::Weak::new(),
            form: RefCell::new(None),
        }),
        created: None,
        list: None,
        choices: extra.choices.clone(),
        described_choices: RefCell::new(None),
        log: RefCell::new(Vec::new()),
        actions: RefCell::new(Vec::new()),
        colors: (extra.back_color, extra.text_color),
        described_link: extra.label_hyperlink.unwrap_or(false),
        described: described_members(item, extra),
        picture_ref: extra.picture.clone(),
        parent: RefCell::new(std::rc::Weak::new()),
        root: RefCell::new(std::rc::Weak::new()),
        autofill_menu: std::cell::Cell::new(false),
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
    for i in bar.into_iter().chain(top.iter()) {
        make(i, lists, extras, &mut all);
    }
    Rc::new_cyclic(|me| {
        for it in &all {
            *it.root.borrow_mut() = me.clone();
        }
        ItemsObject {
            t: type_idx("ВсеЭлементыФормы"),
            items: RefCell::new(all),
            reordered: std::cell::Cell::new(false),
            me: me.clone(),
            form: RefCell::new(None),
        }
    })
}

impl ItemsObject {
    fn find(&self, name: &str) -> Option<usize> {
        self.items.borrow().iter().position(|i| same(&i.name, name))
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
        let group = match &parent {
            Value::Undefined => None,
            _ if form_parent => None,
            Value::Object(o) => Some(
                o.as_any()
                    .downcast_ref::<ItemObject>()
                    .ok_or_else(bad_parent)?
                    .name
                    .clone(),
            ),
            _ => return Err(bad_parent().into()),
        };
        let in_bar = match &parent {
            Value::Object(o) => o.as_any().downcast_ref::<ItemObject>().is_some_and(|p| {
                p.ext.get().is_some()
                    && [ItemKind::CommandBar, ItemKind::Popup, ItemKind::ButtonGroup]
                        .iter()
                        .any(|k| p.ext.get() == ext_of(k, false))
            }),
            _ => false,
        };
        let in_pages = match &parent {
            Value::Object(o) => o.as_any().downcast_ref::<ItemObject>().is_some_and(|p| {
                p.ext.get().is_some() && p.ext.get() == ext_of(&ItemKind::Pages, false)
            }),
            _ => false,
        };
        let kind = match kind {
            ItemKind::UsualGroup if in_pages => ItemKind::Page,
            ItemKind::UsualGroup if in_bar => ItemKind::Popup,
            ItemKind::UsualGroup => ItemKind::CommandBar,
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
        let it = Rc::new(ItemObject {
            t: type_idx(type_name),
            ext: std::cell::Cell::new(ext_of(&kind, false)),
            own: own_props(&kind),
            name: name.clone(),
            props: RefCell::new(props),
            children: Rc::new(ItemsObject {
                t: type_idx("ЭлементыФормы"),
                items: RefCell::new(Vec::new()),
                reordered: std::cell::Cell::new(false),
                me: std::rc::Weak::new(),
                form: RefCell::new(None),
            }),
            created: Some(Created {
                parent: group.clone(),
                in_bar,
                in_pages,
                before: before.clone(),
            }),
            list: None,
            choices: Vec::new(),
            described_choices: RefCell::new(None),
            log: RefCell::new(Vec::new()),
            actions: RefCell::new(Vec::new()),
            colors: (false, false),
            described_link: false,
            described: Vec::new(),
            picture_ref: None,
            parent: RefCell::new(std::rc::Weak::new()),
            root: RefCell::new(std::rc::Weak::new()),
            autofill_menu: std::cell::Cell::new(false),
        });
        *it.root.borrow_mut() = self.me.clone();
        if let Some(g) = group.as_deref().and_then(|g| self.by_name(g)) {
            *it.parent.borrow_mut() = Rc::downgrade(&g);
            let mut children = g.children.items.borrow_mut();
            let at = before
                .as_deref()
                .and_then(|b| children.iter().position(|x| x.name == b))
                .unwrap_or(children.len());
            children.insert(at, it.clone());
        }
        self.items.borrow_mut().push(it.clone());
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
        let Some(created) = &it.created else {
            return Err(HostError::not_implemented(
                "ЭлементыФормы.Удалить",
                "элемент описания формы",
            )
            .into());
        };
        fn take(items: &RefCell<Vec<Rc<ItemObject>>>, name: &str) -> Option<Rc<ItemObject>> {
            let mut items = items.borrow_mut();
            let at = items.iter().position(|x| x.name == name)?;
            Some(items.remove(at))
        }
        if let Some(g) = created.parent.as_deref().and_then(|g| self.by_name(g)) {
            drop(take(&g.children.items, &it.name));
        }
        drop(take(&self.items, &it.name));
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
                self.reordered.set(true);
                Ok(Value::Undefined)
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
    pub(crate) fn picture_changed(&self) -> Option<String> {
        self.items
            .borrow()
            .iter()
            .find(|i| i.prop(PICTURE_CHANGED).is_some())
            .map(|i| i.name.clone())
    }

    pub(crate) fn reordered(&self) -> bool {
        self.reordered.get()
    }

    pub(crate) fn top(&self, names: &[&str]) -> Rc<ItemsObject> {
        Rc::new(ItemsObject {
            t: type_idx("ЭлементыФормы"),
            items: RefCell::new(names.iter().filter_map(|n| self.by_name(n)).collect()),
            reordered: std::cell::Cell::new(false),
            me: std::rc::Weak::new(),
            form: RefCell::new(None),
        })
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

    pub(crate) fn is_type(&self, name: &str) -> bool {
        self.t == type_idx(name)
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
        found
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m == SUBMENU_IMPORTANCE {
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
        if m == SUBMENU_IMPORTANCE {
            return self.prop(DISPLAY_IMPORTANCE).ok_or_else(|| {
                HostError::not_implemented("ГруппаФормы", DISPLAY_IMPORTANCE).into()
            });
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
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if m == SUBMENU_IMPORTANCE {
            self.note(DISPLAY_IMPORTANCE, &v);
            self.put(DISPLAY_IMPORTANCE, v);
            return Ok(());
        }
        let (t, k, name) = self.member(m);
        let Some(name) = name else {
            return Err(refuse(t, k).into());
        };
        if self.t == type_idx("ГруппаФормы")
            && name == "Вид"
            && let Some(created) = &self.created
            && let Some(("FormGroupType", kind)) = bsl_stdlib::api::system_enum_names(&v)
        {
            let allowed: &[&str] = if created.in_bar {
                &["Popup", "ButtonGroup"]
            } else if created.in_pages {
                if kind != "Page" {
                    return Err(HostError::not_implemented(
                        "ГруппаФормы",
                        "Вид группы в группе страниц",
                    )
                    .into());
                }
                &["Page"]
            } else {
                &["UsualGroup", "CommandBar", "Pages"]
            };
            if !allowed.contains(&kind) {
                return Err(HostError::key("core85:IDS_PROPERTY_VALUE_MISMATCH").into());
            }
        }
        if name == "Картинка" && self.created.is_none() {
            self.put(PICTURE_CHANGED, Value::Bool(true));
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
            let changed = !old.as_ref().is_some_and(|o| bsl_vm::ops::equal(o, &v));
            match name {
                "ТекстЗапроса" => {
                    m.direct = m.direct.saturating_add(1);
                    m.source_reset = true;
                }
                "ОсновнаяТаблица" => {
                    m.direct = m.direct.saturating_add(1);
                    if changed {
                        m.source_events = m.source_events.saturating_add(1);
                    }
                }
                "ДинамическоеСчитываниеДанных" | "ВидКлюча" => {
                    if changed {
                        m.direct = m.direct.saturating_add(1);
                    }
                }
                "ПроизвольныйЗапрос" => {
                    if changed && matches!(v, Value::Bool(false)) {
                        m.direct = m.direct.saturating_add(1);
                    }
                }
                "АвтоЗаполнениеДоступныхПолей" => {
                    m.direct = m.direct.saturating_add(1);
                }
                _ => {}
            }
            list.mutations.set(m);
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
