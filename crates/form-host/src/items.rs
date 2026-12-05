use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef, TypeId, Value,
};
use form_model::{Item, ItemKind};
use platform_catalog::TypeIdx;

use crate::args;
use crate::names::{member_ru, own, own_index, refuse, same, type_idx};

pub struct ItemObject {
    t: TypeIdx,
    ext: Option<TypeIdx>,
    own: &'static [&'static str],
    name: String,
    props: RefCell<Vec<(String, Value)>>,
    children: Rc<ItemsObject>,
    created: Option<Created>,
}

#[derive(Debug, Clone)]
pub(crate) struct Created {
    pub parent: Option<String>,
}

pub struct ItemsObject {
    t: TypeIdx,
    items: RefCell<Vec<Rc<ItemObject>>>,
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
        ItemKind::LabelField => "Extension for a label field",
        ItemKind::PictureField => "Extension for a picture field",
        ItemKind::RadioButtonField => "Extension for a radio button field",
        ItemKind::SpreadSheetDocumentField => "Extension for a spreadsheet document",
        ItemKind::LabelDecoration => "Extension for a label",
        ItemKind::PictureDecoration => "Extension for a picture",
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

pub(crate) fn dynamic_list(main_table: Option<&str>, query: &str, manual: bool) -> ObjRef {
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
        ext: crate::names::type_en("Extension for dynamic lists"),
        own: &[],
        name: String::new(),
        props: RefCell::new(props),
        children: Rc::new(ItemsObject {
            t: type_idx("ЭлементыФормы"),
            items: RefCell::new(Vec::new()),
        }),
        created: None,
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

const LIST_PARTS: &[(&str, &str)] = &[
    ("Параметры", "ПараметрыДанных"),
    ("Отбор", "Отбор"),
    ("Порядок", "Порядок"),
    ("УсловноеОформление", "УсловноеОформление"),
];

impl ItemObject {
    fn list_parts(&self, ex: &mut Execution) -> CallResult<()> {
        if self.prop("Отбор").is_some() {
            return Ok(());
        }
        let settings = dcs_objects::new_settings();
        let query = match self.prop("ТекстЗапроса") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        let params = ex.get_member(&settings, "ПараметрыДанных")?;
        let items = ex.get_member(&params, "Элементы")?;
        for p in query_parameters(&query) {
            let it = ex.call_method(&items, "Добавить", &mut [], true)?;
            ex.set_member(&it, "Параметр", dcs_objects::new_parameter(&p))?;
            ex.set_member(&it, "Использование", Value::Bool(false))?;
        }
        for (own, part) in LIST_PARTS {
            let v = ex.get_member(&settings, part)?;
            self.props.borrow_mut().push((own.to_string(), v));
        }
        Ok(())
    }
}

fn initial(item: &Item) -> Vec<(String, Value)> {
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
    if let Some(d) = &p.data_path {
        out.push(("ПутьКДанным".to_string(), Value::from(d.as_str())));
    }
    if let Some(c) = &p.command_name {
        out.push(("ИмяКоманды".to_string(), Value::from(c.as_str())));
    }
    out
}

fn make(
    item: &Item,
    lists: &dyn Fn(&str) -> bool,
    all: &mut Vec<Rc<ItemObject>>,
) -> Rc<ItemObject> {
    let start = all.len();
    let mut direct = Vec::new();
    for c in item.children.iter().chain(item.parts.iter()) {
        direct.push(make(c, lists, all));
    }
    let list = item
        .props
        .data_path
        .as_deref()
        .is_some_and(|p| !p.contains('.') && lists(p));
    let it = Rc::new(ItemObject {
        t: type_idx(type_of(&item.kind)),
        ext: ext_of(&item.kind, list),
        own: own_props(&item.kind),
        name: item.name.clone(),
        props: RefCell::new(initial(item)),
        children: Rc::new(ItemsObject {
            t: type_idx("ЭлементыФормы"),
            items: RefCell::new(direct),
        }),
        created: None,
    });
    all.insert(start, it.clone());
    it
}

pub(crate) fn all_items(
    top: &[Item],
    bar: Option<&Item>,
    lists: &dyn Fn(&str) -> bool,
) -> Rc<ItemsObject> {
    let mut all = Vec::new();
    for i in bar.into_iter().chain(top.iter()) {
        make(i, lists, &mut all);
    }
    Rc::new(ItemsObject {
        t: type_idx("ВсеЭлементыФормы"),
        items: RefCell::new(all),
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
        let group = match &parent {
            Value::Undefined => None,
            Value::Object(o) => Some(
                o.as_any()
                    .downcast_ref::<ItemObject>()
                    .ok_or_else(bad_parent)?
                    .name
                    .clone(),
            ),
            _ => return Err(bad_parent().into()),
        };
        let it = Rc::new(ItemObject {
            t: type_idx(type_name),
            ext: ext_of(&kind, false),
            own: own_props(&kind),
            name: name.clone(),
            props: RefCell::new(vec![
                ("Имя".to_string(), Value::from(name.as_str())),
                ("Видимость".to_string(), Value::Bool(true)),
                ("Доступность".to_string(), Value::Bool(true)),
                ("Заголовок".to_string(), Value::from("")),
            ]),
            children: Rc::new(ItemsObject {
                t: type_idx("ЭлементыФормы"),
                items: RefCell::new(Vec::new()),
            }),
            created: Some(Created {
                parent: group.clone(),
            }),
        });
        if let Some(g) = group.as_deref().and_then(|g| self.by_name(g)) {
            g.children.items.borrow_mut().push(it.clone());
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
    pub(crate) fn by_name(&self, name: &str) -> Option<Rc<ItemObject>> {
        self.items
            .borrow()
            .iter()
            .find(|i| same(&i.name, name))
            .cloned()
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

impl ItemObject {
    fn member(&self, m: MemberId) -> (TypeIdx, MemberId, Option<&'static str>) {
        match (crate::names::ext_index(m), self.ext) {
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
        crate::names::ext_member(self.ext?, name).map(|(m, _)| m)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if crate::names::own_index(m).is_some_and(|i| i < self.own.len()) {
            return Some(MemberKind::Property {
                readable: true,
                writable: false,
            });
        }
        let ext = self.ext?;
        let (_, k, name) = self.member(m);
        let _ = k;
        crate::names::ext_member(ext, name?).and_then(|(_, kind)| kind)
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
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
            return Ok(Value::Object(self.children.clone()));
        }
        if self.t == type_idx("ДинамическийСписок") && LIST_PARTS.iter().any(|(p, _)| *p == name)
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
        if name == "СписокВыбора" && self.prop(name).is_none() {
            let v = ex.construct_by_name("СписокЗначений", &mut [])?;
            self.props.borrow_mut().push((name.to_string(), v));
        }
        self.prop(name).ok_or_else(|| refuse(t, k).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let (t, k, name) = self.member(m);
        let Some(name) = name else {
            return Err(refuse(t, k).into());
        };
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
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let (t, k, _) = self.member(m);
        Err(refuse(t, k).into())
    }
}
