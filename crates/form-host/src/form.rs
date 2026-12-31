use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_prim::Str;
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value,
};
use platform_catalog::TypeIdx;

use crate::args;
use crate::data;
use crate::names::{member_ru, own, own_index, refuse, same, type_idx};

pub(crate) const FORM: &str = "ФормаКлиентскогоПриложения";

pub(crate) const APPEARANCE: &str = "УсловноеОформление";

pub(crate) const PURPOSE_KEY: &str = "КлючНазначенияИспользования";

pub(crate) const WINDOW_KEY: &str = "КлючСохраненияПоложенияОкна";
const WRITE_MEMBER: MemberId = MemberId(u32::MAX);
const READ_MEMBER: MemberId = MemberId(u32::MAX - 65);
const CHOICE_MEMBER: MemberId = MemberId(u32::MAX - 66);
const REPORT_EXTENSION_BASE: u32 = u32::MAX - 64;
const REPORT_EXTENSION: &[(&str, &str)] = &[
    ("АвтоОтображениеСостояния", "AutoShowState"),
    (
        "КлючТекущихПользовательскихНастроек",
        "CurrentUserSettingsKey",
    ),
    (
        "ПредставлениеТекущихПользовательскихНастроек",
        "CurrentUserSettingsPresentation",
    ),
    ("КлючТекущегоВарианта", "CurrentVariantKey"),
    (
        "ПредставлениеТекущегоВарианта",
        "CurrentVariantPresentation",
    ),
    ("ТипФормыОтчета", "ReportFormType"),
    ("РежимОтображенияРезультата", "ResultViewMode"),
    (
        "ПользовательскиеНастройкиМодифицированы",
        "UserSettingsModified",
    ),
    ("ВариантМодифицирован", "VariantModified"),
    (
        "ПрименениеРежимаОтображенияПриУстановкеРезультата",
        "ViewModeApplicationOnSetResult",
    ),
    ("СкомпоноватьРезультат", "ComposeResult"),
    (
        "СоздатьЭлементыФормыПользовательскихНастроек",
        "CreateUserSettingsFormItems",
    ),
    (
        "ПолучитьНавигационнуюСсылкуТекущихНастроекОтчета",
        "GetCurrentReportSettingsURL",
    ),
    (
        "ПолучитьНавигационнуюСсылкуТекущегоВариантаОтчета",
        "GetCurrentReportVariantURL",
    ),
    (
        "ПолучитьТекущийРежимОтображенияРезультата",
        "GetCurrentResultViewMode",
    ),
    ("ПолучитьНавигационнуюСсылкуОтчета", "GetReportURL"),
    ("ПолучитьРежимОтображенияРезультата", "GetResultViewMode"),
    ("ПолучитьПодсказку", "GetToolTip"),
    (
        "УстановитьТекущиеПользовательскиеНастройки",
        "SetCurrentUserSettings",
    ),
    ("УстановитьТекущийВариант", "SetCurrentVariant"),
    ("УстановитьРежимОтображенияРезультата", "SetResultViewMode"),
];

#[derive(Clone, Debug)]
pub(crate) struct QuickItemsState {
    pub created: Vec<(i32, i32)>,
    pub folder: i32,
    pub in_columns: bool,
    pub next: i32,
    pub as_created: String,
}

pub(crate) struct ReportExtension {
    pub variant_key: Value,
    pub variant_presentation: String,
    pub variant_attr: Option<String>,
    pub main: String,
    pub object: String,
    pub user_settings_key: Value,
    pub user_settings_presentation: String,
    pub variant_modified: bool,
    pub user_settings_modified: bool,
    pub user_settings_unread: bool,
    pub form_type: Value,
    pub view_mode: Value,
    pub auto_show: Value,
    pub view_application: Value,
    pub quick_items: Option<QuickItemsState>,
    pub broken: bool,
}

fn report_extension(m: MemberId) -> Option<&'static str> {
    let i = m.0.checked_sub(REPORT_EXTENSION_BASE)? as usize;
    (m != WRITE_MEMBER && m != LOCK_DATA && m != UNLOCK_DATA)
        .then(|| REPORT_EXTENSION.get(i).map(|(ru, _)| *ru))
        .flatten()
}
const MODIFIED: &str = "Модифицированность";
const LOCK_DATA: MemberId = MemberId(u32::MAX - 1);
const UNLOCK_DATA: MemberId = MemberId(u32::MAX - 2);

const NOT_IN_FORM_DATA: [&str; 10] = [
    "Массив",
    "Соответствие",
    "Запрос",
    "ДанныеФормыСтруктура",
    "ДанныеФормыКоллекция",
    "ДанныеФормыДерево",
    "ДанныеФормыСтруктураСКоллекцией",
    "ДанныеФормыЭлементКоллекции",
    "ДанныеФормыЭлементДерева",
    "ДанныеФормыКоллекцияЭлементовДерева",
];

fn refuse_in_form_data(ex: &Execution, v: &Value) -> CallResult<()> {
    if !matches!(v, Value::Object(_))
        || !NOT_IN_FORM_DATA
            .iter()
            .any(|t| crate::proto::query::is_of(v, t))
    {
        return Ok(());
    }
    let name = ex.runtime().types().name(v.type_id(), ex.script_variant());
    Err(HostError::text(
        &format!("Тип \"{name}\" не может использоваться в данных формы"),
        &format!("\"{name}\" type can not be used in form data"),
    )
    .into())
}
const CURRENT_ITEM: &str = "ТекущийЭлемент";

#[derive(Clone, Debug)]
pub(crate) enum Lost {
    Document(String),
    Part { field: String, reread: bool },
}

#[derive(Clone, Debug)]
pub(crate) struct NotTaken {
    pub(crate) attribute: String,
    pub(crate) field: Option<String>,
    pub(crate) stays: Value,
}

pub struct ServerFormObject {
    t: TypeIdx,
    attrs: RefCell<Vec<(String, Value)>>,
    items: Value,
    params: Value,
    props: RefCell<Vec<(String, Value)>>,
    described_appearance: Option<String>,
    fo_set: std::cell::Cell<bool>,
    dates: RefCell<Vec<(String, form_model::DateParts)>>,
    only_dates: RefCell<Vec<String>>,
    only_numbers: RefCell<Vec<String>>,
    untyped: RefCell<Vec<String>>,
    plain_types: RefCell<Vec<(String, crate::open::FieldType)>>,
    string_columns: RefCell<Vec<(String, Vec<String>)>>,
    composite_columns: RefCell<Vec<(String, data::TypedColumns)>>,
    changed: RefCell<AttributeChanges>,
    main_changed: std::cell::Cell<bool>,
    read_only_set: std::cell::Cell<bool>,
    modified: std::cell::Cell<Option<bool>>,
    modified_set: std::cell::Cell<bool>,
    opened_modified: std::cell::Cell<bool>,
    data_locked: std::cell::Cell<bool>,
    changes_lost: RefCell<Option<Lost>>,
    not_taken: RefCell<(Vec<NotTaken>, bool)>,
    closing_refused: std::cell::Cell<bool>,
    method_skipped: std::cell::Cell<bool>,
    refilled: std::cell::Cell<u64>,
    created: std::cell::Cell<bool>,
    report: RefCell<Option<ReportExtension>>,
    write_spec: RefCell<Option<WriteSpec>>,
    running: RefCell<Option<bsl_vm::ModuleInstanceRef>>,
    running_ext: RefCell<Vec<bsl_vm::ModuleInstanceRef>>,
    written_by_client: std::cell::Cell<bool>,
    fill_attrs: RefCell<Vec<FormFillAttr>>,
    form_events: RefCell<Vec<(String, String)>>,
    main_kind: std::cell::Cell<Option<md_model::MdKind>>,
    handlers_set: std::cell::Cell<bool>,
    form_ext_events: RefCell<Vec<Vec<(String, String, u8)>>>,
    by_code: RefCell<Vec<String>>,
    current: RefCell<Value>,
    current_set: std::cell::Cell<bool>,
    described_attrs: RefCell<Vec<DescribedAttribute>>,
    column_titles: RefCell<Vec<(String, String, String)>>,
    list_user: RefCell<Vec<crate::proto::list_quick::ListUser>>,
}

#[derive(Clone)]
pub(crate) struct DescribedAttribute {
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) saved: bool,
    pub(crate) children: AttributeChildren,
    pub(crate) ty: crate::open::FieldType,
}

#[derive(Clone)]
pub(crate) enum AttributeChildren {
    Leaf,
    Columns(Vec<(String, String, bool, crate::open::FieldType)>),
    Object(String, Vec<crate::open::SectionTitles>),
    Unseen(String),
}

#[derive(Clone, Debug)]
pub(crate) struct FormFillAttr {
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) fill_check: bool,
    pub(crate) is_main: bool,
    pub(crate) columns: Vec<(String, String, bool)>,
}

#[derive(Clone)]
struct WriteSpec {
    main: String,
    options: Vec<String>,
    record_checks: Vec<(String, String)>,
    registers: Vec<String>,
    document: DocumentForm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AutoTime {
    DontUse,
    First,
    Last,
    CurrentOrFirst,
    CurrentOrLast,
}

#[derive(Clone, Copy)]
pub(crate) struct DocumentForm {
    pub(crate) reposts: bool,
    pub(crate) auto_time: AutoTime,
    pub(crate) regular: bool,
    pub(crate) real_time: bool,
}

impl Default for DocumentForm {
    fn default() -> Self {
        DocumentForm {
            reposts: true,
            auto_time: AutoTime::CurrentOrLast,
            regular: false,
            real_time: false,
        }
    }
}

impl DocumentForm {
    pub(crate) fn of(text: &str) -> Self {
        let props = crate::proto::elements::form_top_props(text);
        let prop = |name: &str| (props.iter().find(|(k, _)| k == name)).map(|(_, v)| v.as_str());
        DocumentForm {
            reposts: prop("RepostOnWrite") != Some("false"),
            auto_time: match prop("AutoTime") {
                Some("DontUse") => AutoTime::DontUse,
                Some("First") => AutoTime::First,
                Some("Last") => AutoTime::Last,
                Some("CurrentOrFirst") => AutoTime::CurrentOrFirst,
                _ => AutoTime::CurrentOrLast,
            },
            regular: prop("UsePostingMode") == Some("Regular"),
            real_time: prop("UsePostingMode") == Some("RealTime"),
        }
    }
}

#[derive(Clone)]
pub struct AddedAttribute {
    pub name: String,
    pub types: Value,
    pub stored: bool,
    pub title: String,
    pub number: i64,
    pub table: bool,
}

fn of_values(ex: &Execution, t: &Value) -> bool {
    bsl_stdlib::type_description_of(t).is_some_and(|td| {
        !td.types().is_empty()
            && td.types().iter().all(|t| {
                [TypeId::NUMBER, TypeId::STRING, TypeId::BOOL, TypeId::DATE].contains(t)
                    || *t == crate::names::type_id("УникальныйИдентификатор")
                    || (ex.runtime().types().app_type(*t))
                        .is_some_and(|i| i.name_ru.contains("Ссылка."))
            })
    })
}

#[derive(Clone)]
pub struct AddedColumn {
    pub path: String,
    pub name: String,
    pub types: Value,
    pub title: String,
    pub number: i64,
}

type Attribute = (String, String, String, bool, AttributeType);

fn attributes_array(ex: &mut Execution, attributes: Vec<Attribute>) -> CallResult<Value> {
    let list = ex.construct_by_name("Массив", &mut [])?;
    for (name, path, title, saved, ty) in attributes {
        let a = Value::Object(Rc::new(AttributeInfo {
            name,
            path,
            title,
            saved,
            ty,
            set: RefCell::new(Vec::new()),
        }) as bsl_vm::ObjRef);
        ex.call_method(&list, "Добавить", &mut [Arg::Val(a)], false)?;
    }
    Ok(list)
}

struct Removed {
    path: String,
    name: String,
    number: i64,
    table: bool,
    values: Vec<Value>,
}

struct Numbers {
    attribute: i64,
    columns: Vec<(String, i64)>,
    new_tables: Vec<String>,
}

impl Numbers {
    fn of(changed: &AttributeChanges) -> Numbers {
        let mut columns: Vec<(String, i64)> = Vec::new();
        for c in &changed.columns {
            match columns.iter_mut().find(|(p, _)| same(p, &c.path)) {
                Some((_, n)) => *n = (*n).max(c.number + 1),
                None => columns.push((c.path.clone(), c.number + 1)),
            }
        }
        Numbers {
            attribute: changed
                .added
                .iter()
                .map(|a| a.number + 1)
                .max()
                .unwrap_or(0),
            columns,
            new_tables: Vec::new(),
        }
    }

    fn new_table(&mut self, name: &str) {
        self.columns.retain(|(p, _)| !same(p, name));
        self.new_tables.push(name.to_string());
    }

    fn is_new(&self, table: &str) -> bool {
        self.new_tables.iter().any(|t| same(t, table))
    }

    fn of_attribute(&mut self) -> i64 {
        self.attribute += 1;
        self.attribute - 1
    }

    fn of_column(&mut self, table: &str) -> i64 {
        if let Some((_, n)) = self.columns.iter_mut().find(|(p, _)| same(p, table)) {
            *n += 1;
            return *n - 1;
        }
        self.columns.push((table.to_string(), 1));
        0
    }
}

fn again<'a>(removed: &'a [Removed], path: &str, name: &str) -> Option<&'a Removed> {
    (removed.iter()).find(|r| same(&r.path, path) && same(&r.name, name))
}

fn brought(ex: &mut Execution, types: &Value, v: &Value) -> CallResult<Value> {
    if matches!(types, Value::Undefined) {
        return Ok(v.clone());
    }
    Ok(ex.call_method(types, "ПривестиЗначение", &mut [Arg::Val(v.clone())], true)?)
}

struct NewAttribute {
    path: String,
    name: String,
    value: Value,
    table: bool,
}

impl NewAttribute {
    fn full_name(&self) -> String {
        if self.path.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.path, self.name)
        }
    }
}

fn collection_of(v: &Value) -> Option<&crate::data::FormColl> {
    v.as_object()?.as_any().downcast_ref()
}

#[derive(Default)]
pub struct AttributeChanges {
    pub added: Vec<AddedAttribute>,
    pub removed: Vec<String>,
    pub columns: Vec<AddedColumn>,
    pub uo_base: u64,
    pub uo_first: Option<u64>,
}

pub(crate) struct FormParts<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) command_bar: Option<Value>,
    pub(crate) children: Value,
    pub(crate) commands: Value,
    pub(crate) size: (i64, i64),
    pub(crate) purpose: String,
    pub(crate) described_appearance: Option<String>,
}

impl ServerFormObject {
    pub(crate) fn take_fo_set(&self) -> bool {
        self.fo_set.take()
    }

    pub(crate) fn fo_params(&self) -> Value {
        self.prop("ПараметрыФункциональныхОпцийФормы")
            .unwrap_or(Value::Undefined)
    }

    pub(crate) fn set_fo_params(&self, v: Value) {
        self.fo_set.set(true);
        self.put_prop("ПараметрыФункциональныхОпцийФормы", v);
    }

    pub(crate) fn set_report_form(&self, ext: ReportExtension) {
        *self.report.borrow_mut() = Some(ext);
    }

    fn report_get(&self, name: &str) -> CallResult<Value> {
        let r = self.report.borrow();
        let Some(r) = r.as_ref() else {
            return Err(HostError::not_implemented(FORM, name).into());
        };
        Ok(match name {
            "КлючТекущегоВарианта" => r.variant_key.clone(),
            "ПредставлениеТекущегоВарианта" => {
                Value::from(r.variant_presentation.as_str())
            }
            "КлючТекущихПользовательскихНастроек" => {
                r.user_settings_key.clone()
            }
            "ПредставлениеТекущихПользовательскихНастроек" => {
                Value::from(r.user_settings_presentation.as_str())
            }
            "ВариантМодифицирован" => Value::Bool(r.variant_modified),
            "ПользовательскиеНастройкиМодифицированы" => {
                Value::Bool(r.user_settings_modified)
            }
            "ТипФормыОтчета" => r.form_type.clone(),
            "РежимОтображенияРезультата" => r.view_mode.clone(),
            "АвтоОтображениеСостояния" => r.auto_show.clone(),
            "ПрименениеРежимаОтображенияПриУстановкеРезультата" => {
                r.view_application.clone()
            }
            _ => return Err(HostError::not_implemented(FORM, name).into()),
        })
    }

    fn report_set(&self, ex: &mut Execution, name: &str, v: Value) -> CallResult<()> {
        if name == "ПредставлениеТекущегоВарианта"
            && let Value::String(s) = &v
            && self.report.borrow().is_some()
        {
            return self.set_variant_presentation(ex, s.to_string_lossy());
        }
        let mut r = self.report.borrow_mut();
        let Some(r) = r.as_mut() else {
            return Err(HostError::not_implemented(FORM, name).into());
        };
        let text = |v: &Value| match v {
            Value::String(s) => Some(s.to_string_lossy()),
            _ => None,
        };
        let refuse = |what: &str| -> CallResult<()> {
            Err(HostError::not_implemented(FORM, &format!("{name}: {what}")).into())
        };
        match (name, &v) {
            ("КлючТекущегоВарианта", Value::String(_) | Value::Undefined) => {
                r.variant_key = v
            }
            ("КлючТекущихПользовательскихНастроек", Value::String(_) | Value::Undefined) => {
                r.user_settings_key = v
            }
            ("ПредставлениеТекущихПользовательскихНастроек", _) if text(&v).is_some() => {
                r.user_settings_presentation = text(&v).unwrap_or_default()
            }
            ("ВариантМодифицирован", Value::Bool(b)) => r.variant_modified = *b,
            ("ПользовательскиеНастройкиМодифицированы", Value::Bool(b)) => {
                r.user_settings_modified = *b
            }
            ("ТипФормыОтчета", _) if v.type_id() == r.form_type.type_id() => {
                r.form_type = v
            }
            ("РежимОтображенияРезультата", _) if v.type_id() == r.view_mode.type_id() => {
                r.view_mode = v
            }
            ("АвтоОтображениеСостояния", _) if v.type_id() == r.auto_show.type_id() => {
                r.auto_show = v
            }
            ("ПрименениеРежимаОтображенияПриУстановкеРезультата", _) =>
            {
                return refuse("запись (не наблюдалась)");
            }
            _ => return refuse("значение этого типа (не наблюдалось)"),
        }
        Ok(())
    }

    pub(crate) fn set_variant_presentation(&self, ex: &mut Execution, p: String) -> CallResult<()> {
        let (attr, main) = {
            let mut r = self.report.borrow_mut();
            let Some(r) = r.as_mut() else {
                return Ok(());
            };
            r.variant_presentation = p.clone();
            (r.variant_attr.clone(), r.main.clone())
        };
        let Some(a) = attr else {
            return Ok(());
        };
        let mut text = p;
        if let Some(data) = self.attribute(&main)
            && fixed_settings_in_use(ex, &data)?
        {
            text.push_str(" (Установлен дополнительный отбор)");
        }
        self.set_attribute(&a, Value::from(text.as_str()));
        Ok(())
    }

    pub(crate) fn purpose(&self) -> String {
        match self.prop(PURPOSE_KEY) {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        }
    }

    pub(crate) fn list_user(
        &self,
    ) -> std::cell::RefMut<'_, Vec<crate::proto::list_quick::ListUser>> {
        self.list_user.borrow_mut()
    }

    pub(crate) fn report_state(&self) -> std::cell::RefMut<'_, Option<ReportExtension>> {
        self.report.borrow_mut()
    }

    pub(crate) fn set_date_parts(&self, dates: Vec<(String, form_model::DateParts)>) {
        *self.dates.borrow_mut() = dates;
    }

    pub(crate) fn set_only_dates(&self, names: Vec<String>) {
        *self.only_dates.borrow_mut() = names;
    }

    pub(crate) fn set_untyped(&self, names: Vec<String>) {
        *self.untyped.borrow_mut() = names;
    }

    pub(crate) fn set_only_numbers(&self, names: Vec<String>) {
        *self.only_numbers.borrow_mut() = names;
    }

    pub(crate) fn set_plain_types(&self, types: Vec<(String, crate::open::FieldType)>) {
        *self.plain_types.borrow_mut() = types;
    }

    fn cast_plain(&self, ex: &mut Execution, name: &str, v: Value) -> CallResult<Value> {
        let ty = self
            .plain_types
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, t)| t.clone());
        let added = (self.changed.borrow().added.iter())
            .find(|a| same(&a.name, name))
            .map(|a| a.types.clone())
            .filter(|t| of_values(ex, t));
        let list = (ty.as_ref()).is_some_and(|t| t.ty.types == ["v8:ValueListType"]);
        if list {
            return Ok(if bsl_stdlib::value_list_items(&v).is_some() {
                v
            } else {
                ex.construct_by_name("СписокЗначений", &mut [])?
            });
        }
        let td = match (ty, added) {
            (Some(ty), _) => crate::open::field_description(ex, &ty)?,
            (None, added) => added,
        };
        let Some(td) = td.filter(|_| !self.attribute(name).is_some_and(|v| data::is_form_data(&v)))
        else {
            return Ok(v);
        };
        match bsl_stdlib::type_description_of(&td) {
            Some(td) => Ok(crate::assign::to_field_type(ex, &td, v)?),
            None => Ok(v),
        }
    }

    fn is_plain(&self, name: &str) -> bool {
        self.plain_types.borrow().iter().any(|(n, _)| same(n, name))
            || self
                .changed
                .borrow()
                .added
                .iter()
                .any(|a| same(&a.name, name))
    }

    pub(crate) fn set_string_columns(&self, columns: Vec<(String, Vec<String>)>) {
        *self.string_columns.borrow_mut() = columns;
    }

    pub(crate) fn set_composite_columns(&self, columns: Vec<(String, data::TypedColumns)>) {
        *self.composite_columns.borrow_mut() = columns;
    }

    fn fit_date(&self, name: &str, d: bsl_prim::BslDate) -> bsl_prim::BslDate {
        let parts = self
            .dates
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, p)| *p);
        let p = d.parts();
        let fitted = match parts {
            Some(form_model::DateParts::Date) => {
                bsl_prim::BslDate::from_parts(p.year, p.month, p.day, 0, 0, 0)
            }
            Some(form_model::DateParts::Time) => {
                bsl_prim::BslDate::from_parts(1, 1, 1, p.hour, p.minute, p.second)
            }
            _ => None,
        };
        fitted.unwrap_or(d)
    }

    pub(crate) fn new(
        attrs: Vec<(String, Value)>,
        items: Value,
        params: Value,
        title: &str,
        uuid: Value,
        parts: FormParts<'_>,
    ) -> Rc<ServerFormObject> {
        let FormParts {
            name: form_name,
            command_bar,
            children,
            commands,
            size,
            purpose,
            described_appearance,
        } = parts;
        let mut props = vec![
            ("Заголовок".into(), Value::from(title)),
            ("ТолькоПросмотр".into(), Value::Bool(false)),
            ("КлючУникальности".into(), Value::Undefined),
            ("ВладелецФормы".into(), Value::Undefined),
            ("ЗакрыватьПриВыборе".into(), Value::Bool(true)),
            ("РежимВыбора".into(), Value::Bool(false)),
            ("ЗакрыватьПриЗакрытииВладельца".into(), Value::Bool(false)),
            ("УникальныйИдентификатор".into(), uuid),
            ("Ширина".into(), Value::from(size.0)),
            ("Высота".into(), Value::from(size.1)),
        ];
        if let Some(n) = form_name {
            props.push(("ИмяФормы".into(), Value::from(n)));
        }
        if let Some(b) = command_bar {
            props.push(("КоманднаяПанель".into(), b));
        }
        props.push(("ПодчиненныеЭлементы".into(), children));
        props.push(("Команды".into(), commands));
        props.push((PURPOSE_KEY.into(), Value::from(purpose.as_str())));
        props.push((WINDOW_KEY.into(), Value::from("")));
        Rc::new(ServerFormObject {
            fo_set: Default::default(),
            t: type_idx(FORM),
            attrs: RefCell::new(attrs),
            dates: RefCell::new(Vec::new()),
            only_dates: RefCell::new(Vec::new()),
            untyped: RefCell::new(Vec::new()),
            only_numbers: RefCell::new(Vec::new()),
            plain_types: RefCell::new(Vec::new()),
            string_columns: RefCell::new(Vec::new()),
            composite_columns: RefCell::new(Vec::new()),
            changed: RefCell::new(AttributeChanges {
                uo_base: crate::data::uo_ops(),
                ..AttributeChanges::default()
            }),
            main_changed: std::cell::Cell::new(false),
            read_only_set: std::cell::Cell::new(false),
            modified: std::cell::Cell::new(None),
            modified_set: std::cell::Cell::new(false),
            opened_modified: std::cell::Cell::new(false),
            data_locked: std::cell::Cell::new(false),
            changes_lost: RefCell::new(None),
            not_taken: RefCell::new((Vec::new(), false)),
            closing_refused: std::cell::Cell::new(false),
            method_skipped: std::cell::Cell::new(false),
            refilled: std::cell::Cell::new(0),
            created: std::cell::Cell::new(false),
            report: RefCell::new(None),
            write_spec: RefCell::new(None),
            running: RefCell::new(None),
            running_ext: RefCell::new(Vec::new()),
            written_by_client: std::cell::Cell::new(false),
            fill_attrs: RefCell::new(Vec::new()),
            form_events: RefCell::new(Vec::new()),
            main_kind: std::cell::Cell::new(None),
            handlers_set: std::cell::Cell::new(false),
            form_ext_events: RefCell::new(Vec::new()),
            by_code: RefCell::new(Vec::new()),
            current: RefCell::new(Value::Undefined),
            current_set: std::cell::Cell::new(false),
            described_attrs: RefCell::new(Vec::new()),
            column_titles: RefCell::new(Vec::new()),
            list_user: RefCell::new(Vec::new()),
            items,
            params,
            props: RefCell::new(props),
            described_appearance,
        })
    }

    pub(crate) fn set_described_attributes(
        &self,
        attrs: Vec<DescribedAttribute>,
        titles: Vec<(String, String, String)>,
    ) {
        *self.described_attrs.borrow_mut() = attrs;
        *self.column_titles.borrow_mut() = titles;
    }

    pub(crate) fn described_object(&self, name: &str) -> Option<String> {
        let described = self.described_attrs.borrow();
        let d = described.iter().find(|d| same(&d.name, name))?;
        let [ty] = d.ty.ty.types.as_slice() else {
            return None;
        };
        let (kind, object) = ty.rsplit(':').next()?.split_once('.')?;
        let kind = ["Object", "RecordManager", "RecordSet"]
            .iter()
            .find_map(|end| kind.strip_suffix(end))?;
        Some(format!("{kind}.{object}"))
    }

    fn get_attributes(&self, ex: &mut Execution, path: &str) -> CallResult<Value> {
        let invalid = || -> bsl_vm::CallError { bad_first_param().into() };
        let unseen = |what: &str| -> bsl_vm::CallError {
            HostError::not_implemented(FORM, &format!("ПолучитьРеквизиты: {what}")).into()
        };
        let mut out: Vec<Attribute> = Vec::new();
        if path.is_empty() {
            let described = self.described_attrs.borrow();
            let changed = self.changed.borrow();
            for name in self.attribute_names() {
                if let Some(d) = described.iter().find(|d| same(&d.name, &name)) {
                    let ty = AttributeType::Described(d.ty.clone());
                    out.push((name, String::new(), d.title.clone(), d.saved, ty));
                } else if let Some(a) = changed.added.iter().find(|a| same(&a.name, &name)) {
                    let ty = AttributeType::Given(a.types.clone());
                    out.push((name, String::new(), a.title.clone(), a.stored, ty));
                } else {
                    return Err(unseen(&format!("реквизит {name} без описания")));
                }
            }
        } else {
            let mut parts = path.split('.');
            let head = parts.next().unwrap_or_default();
            let column = parts.next();
            if parts.next().is_some() {
                return Err(unseen(&format!("путь {path}")));
            }
            if self.attribute(head).is_none() {
                return Err(invalid());
            }
            let described = self.described_attrs.borrow();
            let Some(d) = described.iter().find(|d| same(&d.name, head)) else {
                let changed = self.changed.borrow();
                let primitive = changed
                    .added
                    .iter()
                    .find(|a| same(&a.name, head))
                    .and_then(|a| bsl_stdlib::type_description_of(&a.types))
                    .is_some_and(|td| {
                        !td.types().is_empty()
                            && td.types().iter().all(|t| {
                                matches!(
                                    *t,
                                    bsl_vm::TypeId::STRING
                                        | bsl_vm::TypeId::NUMBER
                                        | bsl_vm::TypeId::BOOL
                                        | bsl_vm::TypeId::DATE
                                )
                            })
                    });
                if primitive && column.is_none() {
                    return Ok(ex.construct_by_name("Массив", &mut [])?);
                }
                let table = changed
                    .added
                    .iter()
                    .find(|a| same(&a.name, head))
                    .and_then(|a| bsl_stdlib::type_description_of(&a.types))
                    .is_some_and(|td| {
                        matches!(td.types(), [t] if *t == crate::names::type_id("ТаблицаЗначений")
                            || *t == crate::names::type_id("ДеревоЗначений"))
                    });
                if table {
                    drop(changed);
                    let columns = self.columns_of_code(head, path);
                    return match column {
                        None => attributes_array(ex, columns),
                        Some(c) if columns.iter().any(|x| same(&x.0, c)) => {
                            attributes_array(ex, Vec::new())
                        }
                        Some(_) => Err(invalid()),
                    };
                }
                return Err(unseen(&format!("реквизит {path}, добавленный кодом")));
            };
            match (&d.children, column) {
                (AttributeChildren::Leaf, None) => {}
                (AttributeChildren::Columns(cols), None) => {
                    for (name, title, _, ty) in cols {
                        let ty = AttributeType::Described(ty.clone());
                        out.push((name.clone(), path.to_string(), title.clone(), false, ty));
                    }
                    out.extend(self.columns_of_code(head, path));
                }
                (AttributeChildren::Columns(cols), Some(c)) => {
                    match cols.iter().find(|(n, ..)| same(n, c)) {
                        Some((_, _, true, _)) => {}
                        Some(_) => return Err(unseen(&format!("колонка {path}"))),
                        None if self
                            .columns_of_code(head, path)
                            .iter()
                            .any(|x| same(&x.0, c)) => {}
                        None => return Err(invalid()),
                    }
                }
                (AttributeChildren::Object(kind, _), None) => {
                    let object = self.attribute(head).unwrap_or(Value::Undefined);
                    let own = object_attributes(ex, kind, &object)?
                        .ok_or_else(|| unseen(&format!("{kind} {path}")))?;
                    for (name, title, ty) in own {
                        out.push((name, path.to_string(), title, false, ty));
                    }
                }
                (AttributeChildren::Object(kind, sections), section) => {
                    let Some((section, titles)) =
                        section.and_then(|s| sections.iter().find(|(n, _)| same(n, s)))
                    else {
                        return Err(unseen(&format!("{kind} {path}")));
                    };
                    let coll = self
                        .attribute(head)
                        .and_then(|o| ex.get_member(&o, section).ok());
                    let Some(coll) = coll
                        .as_ref()
                        .and_then(Value::as_object)
                        .and_then(|o| o.as_any().downcast_ref::<crate::data::FormColl>())
                    else {
                        return Err(unseen(&format!("{kind} {path}")));
                    };
                    let mut added = self.column_titles.borrow().clone();
                    added.retain(|(p, _, _)| same(p, path));
                    let added: Vec<(String, String)> = added
                        .into_iter()
                        .map(|(_, n, t)| (n, t))
                        .chain(
                            self.changed
                                .borrow()
                                .columns
                                .iter()
                                .filter(|c| same(&c.path, path))
                                .map(|c| (c.name.clone(), c.title.clone())),
                        )
                        .collect();
                    for (name, title, ty) in coll.section_attributes(ex, titles, &added)? {
                        let ty = ty.map_or(AttributeType::Unknown, AttributeType::Given);
                        out.push((name, path.to_string(), title, false, ty));
                    }
                }
                (AttributeChildren::Unseen(kind), _) => {
                    return Err(unseen(&format!("{kind} {head}")));
                }
                (AttributeChildren::Leaf, Some(_)) => return Err(unseen(&format!("путь {path}"))),
            }
        }
        attributes_array(ex, out)
    }

    fn columns_of_code(&self, table: &str, path: &str) -> Vec<Attribute> {
        let changed = self.changed.borrow();
        let of = changed.columns.iter().filter(|c| same(&c.path, table));
        of.map(|c| {
            let ty = AttributeType::Given(c.types.clone());
            (c.name.clone(), path.to_string(), c.title.clone(), false, ty)
        })
        .collect()
    }

    pub(crate) fn note_refilled(&self) {
        self.refilled.set(self.refilled.get().saturating_add(1));
    }

    pub(crate) fn take_refilled(&self) -> u64 {
        self.refilled.take()
    }

    pub(crate) fn filled_by_code(&self, name: &str) -> bool {
        self.by_code.borrow().iter().any(|n| same(n, name))
    }

    pub(crate) fn set_created(&self) {
        self.created.set(true);
    }

    pub(crate) fn seed_modified(&self, now: Option<bool>) {
        self.modified.set(now);
        self.modified_set.set(false);
    }

    pub(crate) fn opened_modified(&self) -> bool {
        self.opened_modified.get()
    }

    pub(crate) fn seed_data_locked(&self, on: bool) {
        self.data_locked.set(on);
    }

    pub(crate) fn changes_refused(&self, field: &str) {
        let mut lost = self.changes_lost.borrow_mut();
        if !matches!(*lost, Some(Lost::Document(_))) {
            *lost = Some(Lost::Document(field.to_string()));
        }
    }

    pub(crate) fn lines_lost(&self, field: String, reread: bool) {
        let mut lost = self.changes_lost.borrow_mut();
        match &*lost {
            None => {}
            Some(Lost::Part { reread: true, .. }) if !reread => {}
            Some(_) => return,
        }
        *lost = Some(Lost::Part { field, reread });
    }

    pub(crate) fn values_lost(&self, values: Vec<NotTaken>) {
        if values.is_empty() {
            return;
        }
        let mut kept = self.not_taken.borrow_mut();
        for v in values {
            if !(kept.0.iter()).any(|k| k.attribute == v.attribute && k.field == v.field) {
                kept.0.push(v);
            }
        }
        kept.1 = false;
    }

    pub(crate) fn take_values_lost(&self) -> (Vec<NotTaken>, bool) {
        self.not_taken.take()
    }

    pub(crate) fn values_told(&self, values: Vec<NotTaken>) {
        *self.not_taken.borrow_mut() = (values, true);
    }

    pub(crate) fn read_anew(&self, main: &str) {
        self.not_taken
            .borrow_mut()
            .0
            .retain(|v| v.attribute != main);
        let mut lost = self.changes_lost.borrow_mut();
        if matches!(*lost, Some(Lost::Part { reread: true, .. })) {
            *lost = None;
            self.closing_refused.set(false);
        }
    }

    pub(crate) fn changes_lost(&self) -> Option<Lost> {
        self.changes_lost.borrow().clone()
    }

    pub(crate) fn refuse_closing(&self) -> bool {
        self.closing_refused.replace(true)
    }

    pub(crate) fn skip_method(&self) {
        self.method_skipped.set(true);
    }

    pub(crate) fn take_skipped(&self) -> bool {
        self.method_skipped.replace(false)
    }

    pub(crate) fn data_locked(&self) -> bool {
        self.data_locked.get()
    }

    fn main_reference(&self, ex: &mut Execution) -> CallResult<Option<(Value, Value)>> {
        let Some(main) = self.write_spec.borrow().as_ref().map(|s| s.main.clone()) else {
            return Ok(None);
        };
        let data = self.attribute(&main).unwrap_or_default();
        let reference = ex
            .get_member(&data, "Ссылка")
            .ok()
            .filter(|r| appobj::values::refs::as_ref(r).is_some());
        let Some(reference) = reference else {
            return Err(HostError::not_implemented(
                FORM,
                "ЗаблокироватьДанныеФормыДляРедактирования (основной реквизит не объект)",
            )
            .into());
        };
        let version = ex.get_member(&data, "ВерсияДанных").unwrap_or_default();
        Ok(Some((reference, version)))
    }

    pub(crate) fn lock_data(&self, ex: &mut Execution) -> CallResult<()> {
        if self.data_locked.get() {
            return Ok(());
        }
        if let Some((reference, version)) = self.main_reference(ex)? {
            if appobj::values::refs::as_ref(&reference).is_some_and(|r| r.is_empty()) {
                return Ok(());
            }
            let form = self.prop("УникальныйИдентификатор").unwrap_or_default();
            appobj::lock_form_data(ex, &reference, version, form, true)?;
        }
        self.data_locked.set(true);
        Ok(())
    }

    fn unlock_data(&self, ex: &mut Execution) -> CallResult<()> {
        if !self.data_locked.get() {
            return Ok(());
        }
        if let Some((reference, _)) = self.main_reference(ex)?
            && !appobj::values::refs::as_ref(&reference).is_some_and(|r| r.is_empty())
        {
            let form = self.prop("УникальныйИдентификатор").unwrap_or_default();
            appobj::lock_form_data(ex, &reference, Value::Undefined, form, false)?;
        }
        self.data_locked.set(false);
        Ok(())
    }

    pub(crate) fn assigned_modified(&self) -> Option<bool> {
        self.modified.get().filter(|_| self.modified_set.get())
    }

    pub(crate) fn main_changed(&self, written: bool) {
        self.main_changed.set(!written);
    }

    pub(crate) fn set_write_spec(
        &self,
        main: &str,
        options: Vec<String>,
        record_checks: Vec<(String, String)>,
        registers: Vec<String>,
        document: DocumentForm,
    ) {
        *self.write_spec.borrow_mut() = Some(WriteSpec {
            main: main.to_string(),
            options,
            record_checks,
            registers,
            document,
        });
    }

    pub(crate) fn document_form(&self) -> DocumentForm {
        (self.write_spec.borrow().as_ref()).map_or_else(DocumentForm::default, |s| s.document)
    }

    pub(crate) fn record_checks(&self) -> Vec<(String, String)> {
        self.write_spec
            .borrow()
            .as_ref()
            .map(|s| s.record_checks.clone())
            .unwrap_or_default()
    }

    pub(crate) fn object_options(&self) -> Vec<String> {
        self.write_spec
            .borrow()
            .as_ref()
            .map(|s| s.options.clone())
            .unwrap_or_default()
    }

    pub(crate) fn set_written_by_client(&self, on: bool) -> bool {
        self.written_by_client.replace(on)
    }

    pub(crate) fn set_running(
        &self,
        inst: Option<bsl_vm::ModuleInstanceRef>,
    ) -> Option<bsl_vm::ModuleInstanceRef> {
        std::mem::replace(&mut *self.running.borrow_mut(), inst)
    }

    fn exports(&self) -> crate::exports::Exports {
        crate::exports::Exports(
            self.running
                .borrow()
                .iter()
                .chain(self.running_ext.borrow().iter())
                .cloned()
                .collect(),
        )
    }

    pub(crate) fn set_running_ext(
        &self,
        ext: Vec<bsl_vm::ModuleInstanceRef>,
    ) -> Vec<bsl_vm::ModuleInstanceRef> {
        std::mem::replace(&mut *self.running_ext.borrow_mut(), ext)
    }

    pub(crate) fn set_fill_attrs(&self, attrs: Vec<FormFillAttr>) {
        *self.fill_attrs.borrow_mut() = attrs;
    }

    pub(crate) fn events_now(&self) -> Vec<(String, String)> {
        self.form_events.borrow().clone()
    }

    pub(crate) fn handler(&self, event: &str) -> Option<String> {
        let events = self.form_events.borrow();
        events
            .iter()
            .find(|(e, _)| e == event)
            .map(|(_, h)| h.clone())
    }

    fn event(&self, name: &str) -> CallResult<&'static str> {
        if SETTINGS_EVENTS.iter().any(|e| same(name, e)) {
            return Err(
                HostError::not_implemented(FORM, &format!("обработчик события {name}")).into(),
            );
        }
        let Some((en, _, own)) = EVENTS
            .iter()
            .find(|(en, ru, _)| same(name, ru) || same(name, en))
        else {
            return Err(bad_first_param().into());
        };
        let described = self.form_events.borrow().iter().any(|(e, _)| e == en);
        if !own && !described && self.main_kind.get() != Some(md_model::MdKind::Document) {
            return Err(
                HostError::not_implemented(FORM, &format!("обработчик события {name}")).into(),
            );
        }
        Ok(en)
    }

    fn set_handler(&self, event: &'static str, action: String) -> CallResult<()> {
        let mut events = self.form_events.borrow_mut();
        let at = events.iter().position(|(e, _)| e == event);
        let was = at.map_or("", |i| events[i].1.as_str());
        if was == action {
            return Ok(());
        }
        if !self.form_ext_events.borrow().iter().all(Vec::is_empty) {
            return Err(HostError::not_implemented(
                FORM,
                "УстановитьДействие (форма с расширением)",
            )
            .into());
        }
        match at {
            Some(i) if action.is_empty() => {
                events.remove(i);
            }
            Some(i) => events[i].1 = action,
            None => events.push((event.to_string(), action)),
        }
        self.handlers_set.set(true);
        Ok(())
    }

    pub(crate) fn handler_part(&self) -> String {
        if !self.handlers_set.replace(false) {
            return String::new();
        }
        let events = self.form_events.borrow();
        let mut handlers: Vec<(&str, &str)> = events
            .iter()
            .filter(|(_, h)| !h.is_empty())
            .filter_map(|(e, h)| {
                crate::proto::elements::event_id(e, self.main_kind.get()).map(|id| (id, h.as_str()))
            })
            .collect();
        handlers.sort_unstable();
        let mut out = String::from("<lf:elemcs type=\"3\" id=\"0\"><lf:main clearEvents=\"true\">");
        for (id, h) in handlers {
            crate::proto::write_action_event(&mut out, id, h);
        }
        out.push_str("</lf:main></lf:elemcs>");
        out
    }

    pub(crate) fn extension_handler(&self, names: &[&str]) -> Option<(String, String)> {
        self.form_ext_events
            .borrow()
            .iter()
            .flatten()
            .find(|(e, h, _)| !h.is_empty() && names.contains(&e.as_str()))
            .map(|(e, h, _)| (e.clone(), h.clone()))
    }

    pub(crate) fn fill_attrs(&self) -> Vec<FormFillAttr> {
        self.fill_attrs.borrow().clone()
    }

    pub(crate) fn set_form_events(
        &self,
        events: Vec<(String, String)>,
        ext_events: Vec<Vec<(String, String, u8)>>,
        main_kind: Option<md_model::MdKind>,
    ) {
        self.main_kind.set(main_kind);
        *self.form_events.borrow_mut() = events;
        *self.form_ext_events.borrow_mut() = ext_events;
    }

    pub(crate) fn check_filling(&self, ex: &mut Execution) -> CallResult<Value> {
        self.check_filling_on_server(ex, &[])
    }

    fn check_filling_on_server(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        if !args.is_empty() {
            return Err(
                HostError::not_implemented(FORM, "ПроверитьЗаполнение (с параметрами)").into(),
            );
        }
        let fill_attrs = self.fill_attrs.borrow().clone();
        let events = self.form_events.borrow().clone();
        let ext_events = self.form_ext_events.borrow().clone();
        let inst = self.running.borrow().clone();
        let ext_insts = self.running_ext.borrow().clone();
        let main = self
            .write_spec
            .borrow()
            .as_ref()
            .map(|s| s.main.clone())
            .or_else(|| {
                fill_attrs
                    .iter()
                    .find(|a| a.is_main)
                    .map(|a| a.name.clone())
            });
        let has_handler = events
            .iter()
            .any(|(e, _)| e == "FillCheckProcessingAtServer")
            || ext_events.iter().any(|evs| {
                evs.iter()
                    .any(|(e, _, _)| e == "FillCheckProcessingAtServer")
            });
        if has_handler && inst.is_none() && ext_insts.is_empty() {
            return Err(HostError::not_implemented(
                FORM,
                "ПроверитьЗаполнение (вне серверного метода формы)",
            )
            .into());
        }
        let ok = crate::open::fill_check_form(
            ex,
            self,
            inst.as_ref(),
            &ext_insts,
            main.as_deref(),
            &events,
            &ext_events,
            &fill_attrs,
        )?;
        Ok(Value::Bool(ok))
    }

    fn write_on_server(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let params = match crate::args::value(ex, args, 0)? {
            Value::Undefined => None,
            given
                if bsl_stdlib::structure_fields(&given).is_some()
                    && !bsl_stdlib::is_fixed_structure(&given) =>
            {
                Some(given)
            }
            _ => {
                return Err(bsl_stdlib::bind::type_mismatch(1).into());
            }
        };
        if self.written_by_client.get() {
            return Err(HostError::not_implemented(
                FORM,
                "Записать (из обработчика записи формы клиентом)",
            )
            .into());
        }
        let spec = self.write_spec.borrow().clone();
        let inst = self.running.borrow().clone();
        let (Some(WriteSpec { main, .. }), Some(inst)) = (spec, inst) else {
            return Err(
                HostError::not_implemented(FORM, "Записать (вне серверного метода формы)").into(),
            );
        };
        let events = self.events_now();
        let document = crate::open::is_document(ex, self, &main)?;
        let named = |key, of: &str| -> CallResult<Option<&'static str>> {
            match (params.as_ref()).and_then(|p| crate::open::write_parameter(p, key).0) {
                Some(v) if document => match bsl_stdlib::api::system_enum_names(&v) {
                    Some((t, name)) if t == of => Ok(Some(name)),
                    _ => Err(HostError::text(
                        "Недопустимое значение параметра (параметр номер '1')",
                        "Invalid parameter value (parameter number '1')",
                    )
                    .into()),
                },
                _ => Ok(None),
            }
        };
        let asked = named(crate::open::WRITE_MODE, "DocumentWriteMode")?.unwrap_or("Write");
        let posting = match named(crate::open::POSTING_MODE, "DocumentPostingMode")? {
            Some("RealTime") => crate::open::PostingAsked::RealTime,
            Some(_) => crate::open::PostingAsked::Regular,
            None => crate::open::PostingAsked::Form,
        };
        let ev = crate::WriteEvents {
            events: &events,
            command: false,
            posting,
            params,
        };
        let mode = if document {
            Some(crate::open::mode_of_write(ex, self, &main, asked)?)
        } else {
            None
        };
        if mode == Some("Posting")
            && let Some(data) = self.attribute(&main)
            && let Some(object) = crate::data::from_form(ex, &data)?
        {
            let new = matches!(
                ex.call_method(&object, "ЭтоНовый", &mut [], true)?,
                Value::Bool(true)
            );
            let kind = (new, false, false);
            if let Some(refused) =
                crate::interactive_rights::of_form_write(ex, self, &object, kind, mode, ev.posting)?
            {
                return Err(ex.error(refused.error()).into());
            }
            if let crate::open::PostingMode::Refused(e) =
                crate::open::posting_mode(ex, self, &object, ev.posting)?
            {
                return Err(e.into());
            }
        }
        match crate::open::write_form(ex, self, Some(inst), &main, mode, &ev)? {
            crate::WriteOutcome::Written(_) => {
                self.main_changed(true);
                Ok(Value::Bool(true))
            }
            crate::WriteOutcome::NotFilled | crate::WriteOutcome::Cancelled => {
                Ok(Value::Bool(false))
            }
        }
    }

    fn read_on_server(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let refuse = |what: &str| -> CallError {
            HostError::not_implemented(FORM, &format!("Прочитать ({what})")).into()
        };
        if !args.is_empty() {
            return Err(refuse("с параметрами"));
        }
        let Some(spec) = self.write_spec.borrow().clone() else {
            return Err(refuse("без основного реквизита"));
        };
        let Some(inst) = self.running.borrow().clone() else {
            return Err(refuse("вне серверного метода формы"));
        };
        if !self.form_ext_events.borrow().iter().all(Vec::is_empty) {
            return Err(refuse("форма с расширением"));
        }
        let data = self
            .attribute(&spec.main)
            .ok_or_else(|| no_attribute(&spec.main))?;
        let object = data::object_of(ex, &data)?
            .filter(appobj::objects::is_reference_object)
            .ok_or_else(|| refuse("основной реквизит не объект ссылочного типа"))?;
        let reference = ex.get_member(&object, "Ссылка")?;
        let read = match ex.call_method(&reference, "Пустая", &mut [], true)? {
            Value::Bool(false) => ex.call_method(&reference, "ПолучитьОбъект", &mut [], true)?,
            _ => return Err(refuse("новый объект")),
        };
        if matches!(read, Value::Undefined | Value::Null) {
            return Err(refuse("объекта нет в базе"));
        }
        data::fill_form_as(ex, &read, &data, true)?;
        crate::open::read_movements(ex, &data, &spec.registers)?;
        self.main_changed(true);
        self.note_refilled();
        if let Some(handler) = self.handler("OnReadAtServer") {
            crate::open::call_handler(ex, &inst, &handler, vec![read])?;
        }
        Ok(Value::Undefined)
    }

    pub fn attribute(&self, name: &str) -> Option<Value> {
        self.attrs
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, v)| v.clone())
    }

    pub fn set_attribute(&self, name: &str, v: Value) -> bool {
        let mut attrs = self.attrs.borrow_mut();
        match attrs.iter_mut().find(|(n, _)| same(n, name)) {
            Some((_, slot)) => {
                let old = std::mem::replace(slot, v);
                drop(attrs);
                drop(old);
                true
            }
            None => false,
        }
    }

    pub fn attribute_changes(&self) -> std::cell::Ref<'_, AttributeChanges> {
        self.changed.borrow()
    }

    pub(crate) fn count_operations_from_here(&self) {
        self.changed.borrow_mut().uo_base = crate::data::uo_ops();
    }

    pub(crate) fn begin_attributes_of_call(&self) {
        self.changed.borrow_mut().uo_first = None;
    }

    fn change_attributes(
        &self,
        ex: &mut Execution,
        added: &Value,
        removed: &Value,
    ) -> CallResult<()> {
        let removed = array_values(ex, removed)?;
        for v in &removed {
            let Value::String(s) = v else {
                return Err(HostError::text(
                    "Неверный тип параметра (2)",
                    "Invalid parameter type (2)",
                )
                .into());
            };
            let name = s.to_string_lossy();
            if self
                .changed
                .borrow()
                .added
                .iter()
                .any(|a| same(&a.name, &name))
            {
                continue;
            }
            if (self.changed.borrow().columns.iter())
                .any(|c| same(&format!("{}.{}", c.path, c.name), &name))
            {
                continue;
            }
            if self.attribute(&name).is_some() {
                return Err(HostError::text(
                    "Допустимо удаление только программно добавленного реквизита",
                    "Only an attribute added by the code may be removed",
                )
                .into());
            }
            return Err(HostError::text(
                &format!("Недопустимый путь к реквизиту. Путь: \"{name}\""),
                &format!("Invalid attribute path. Path: \"{name}\""),
            )
            .into());
        }
        let values = array_values(ex, added)?;
        let mut items = Vec::new();
        for v in &values {
            let Some(a) = crate::attribute::RecordObject::form_attribute(v) else {
                return Err(HostError::text(
                    "Неверный тип параметра (1)",
                    "Invalid parameter type (1)",
                )
                .into());
            };
            items.push(a);
        }
        items.sort_by_key(|a| match a.path() {
            p if p.is_empty() => 0,
            p => p.split('.').count(),
        });
        if items.is_empty() && removed.is_empty() {
            return Ok(());
        }
        let mut new = Vec::with_capacity(items.len());
        for a in &items {
            let value = default_of(ex, &a.types())?;
            let table = a.path().is_empty() && data::is_value_table(&value);
            let value = if table {
                data::to_form(ex, &value)?
            } else {
                value
            };
            new.push(NewAttribute {
                path: a.path(),
                name: a.name(),
                value,
                table,
            });
        }
        let gone: Vec<String> = removed
            .iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(s.to_string_lossy()),
                _ => None,
            })
            .collect();
        for (k, name) in gone.iter().enumerate() {
            let mut before = gone.iter().take(k);
            let table = name.rsplit_once('.').map(|(t, _)| t);
            if before.any(|g| same(g, name) || table.is_some_and(|t| same(g, t))) {
                return Err(HostError::text(
                    &format!("Недопустимый путь к реквизиту. Путь: \"{name}\""),
                    &format!("Invalid attribute path. Path: \"{name}\""),
                )
                .into());
            }
            if !new.iter().any(|a| a.full_name() == *name) {
                crate::items::check_bound(&self.items, name)?;
            }
        }
        for (k, a) in new.iter().enumerate() {
            let (path, name) = (&a.path, &a.name);
            let twice = (new.iter().take(k)).any(|b| same(&b.path, path) && same(&b.name, name));
            if !path.is_empty() {
                self.check_column(ex, path, name, twice, &new, &gone)?;
                continue;
            }
            let stays = self.attribute(name).is_some() && !gone.iter().any(|g| same(g, name));
            if stays || twice {
                return Err(HostError::text(
                    &format!("Неуникальное имя реквизита. Имя: \"{name}\""),
                    &format!("The attribute name is not unique. Name: \"{name}\""),
                )
                .into());
            }
        }
        {
            let mut c = self.changed.borrow_mut();
            if c.uo_first.is_none() {
                c.uo_first = Some(crate::data::uo_ops().wrapping_sub(c.uo_base));
            }
        }
        let mut next = Numbers::of(&self.changed.borrow());
        let names: Vec<String> = new.iter().map(NewAttribute::full_name).collect();
        let mut old = Vec::new();
        for name in &gone {
            self.remove_attribute(ex, name, &names, &mut old)?;
        }
        for (a, n) in items.into_iter().zip(new) {
            if !n.path.is_empty() {
                self.add_column(ex, a, n, &old, &mut next)?;
                continue;
            }
            let was = again(&old, "", &n.name);
            if n.table {
                next.new_table(&n.name);
            }
            let value = match was.and_then(|w| Some((w, w.values.first()?))) {
                Some((w, v)) if w.table && n.table => {
                    if let Some(coll) = collection_of(v) {
                        for c in old.iter().filter(|c| same(&c.path, &w.name)) {
                            coll.remove_column(&c.name);
                        }
                    }
                    v.clone()
                }
                Some((w, v)) if !n.table && !w.table => brought(ex, &a.types(), v)?,
                _ => n.value,
            };
            self.attrs.borrow_mut().push((n.name.clone(), value));
            let mut changed = self.changed.borrow_mut();
            let number = (was.filter(|w| w.name == n.name))
                .map_or_else(|| next.of_attribute(), |w| w.number);
            changed.added.push(AddedAttribute {
                name: n.name,
                types: a.types(),
                stored: a.stored(),
                title: a.title(),
                number,
                table: n.table,
            });
        }
        Ok(())
    }

    fn column_table(&self, ex: &mut Execution, path: &str, name: &str) -> CallResult<Value> {
        let attr = match path.split_once('.') {
            None => self.attribute(path),
            Some((_, section)) if section.contains('.') => {
                return Err(HostError::not_implemented(
                    "ИзменитьРеквизиты",
                    &format!("{path}.{name}"),
                )
                .into());
            }
            Some((object, section)) => self
                .attribute(object)
                .filter(crate::data::is_struct)
                .and_then(|o| ex.get_member(&o, section).ok()),
        };
        let Some(coll) = attr.as_ref().and_then(collection_of) else {
            if attr.as_ref().is_some_and(crate::data::is_value_tree) {
                return Err(HostError::not_implemented(
                    "ИзменитьРеквизиты",
                    &format!("{path}.{name} (a tree)"),
                )
                .into());
            }
            return Err(HostError::text(
                &format!("Недопустимый путь к реквизиту. Путь: \"{path}\""),
                &format!("Invalid attribute path. Path: \"{path}\""),
            )
            .into());
        };
        if coll.is_tree() {
            return Err(HostError::not_implemented(
                "ИзменитьРеквизиты",
                &format!("{path}.{name} (a tree)"),
            )
            .into());
        }
        Ok(attr.unwrap_or_default())
    }

    fn check_column(
        &self,
        ex: &mut Execution,
        path: &str,
        name: &str,
        twice: bool,
        new: &[NewAttribute],
        gone: &[String],
    ) -> CallResult<()> {
        let of_call = (new.iter()).find(|a| a.path.is_empty() && same(&a.name, path));
        let has = if let Some(a) = of_call {
            if crate::data::is_value_tree(&a.value) {
                return Err(HostError::not_implemented(
                    "ИзменитьРеквизиты",
                    &format!("{path}.{name} (a tree)"),
                )
                .into());
            }
            if !a.table {
                return Err(HostError::text(
                    &format!("Недопустимый путь к реквизиту. Путь: \"{name}\""),
                    &format!("Invalid attribute path. Path: \"{name}\""),
                )
                .into());
            }
            false
        } else {
            let removed = |n: &str| gone.iter().any(|g| same(g, n));
            if removed(path) {
                return Err(HostError::text(
                    &format!("Недопустимый путь к реквизиту. Путь: \"{path}\""),
                    &format!("Invalid attribute path. Path: \"{path}\""),
                )
                .into());
            }
            let table = self.column_table(ex, path, name)?;
            collection_of(&table).is_some_and(|c| c.has_column(name))
                && !removed(&format!("{path}.{name}"))
        };
        if has || twice {
            return Err(HostError::text(
                &format!("Неуникальное имя реквизита. Имя: \"{name}\""),
                &format!("The attribute name is not unique. Name: \"{name}\""),
            )
            .into());
        }
        Ok(())
    }

    fn add_column(
        &self,
        ex: &mut Execution,
        a: &crate::attribute::RecordObject,
        new: NewAttribute,
        removed: &[Removed],
        next: &mut Numbers,
    ) -> CallResult<()> {
        let NewAttribute {
            path, name, value, ..
        } = new;
        let table = self.column_table(ex, &path, &name)?;
        let types = a.types();
        let Some(coll) = collection_of(&table) else {
            return Err(no_attribute(&path));
        };
        coll.add_column(&name, value);
        coll.add_column_type(&name, types.clone());
        let was = again(removed, &path, &name);
        if let Some(w) = was {
            let mut values = Vec::with_capacity(w.values.len());
            for v in &w.values {
                values.push(brought(ex, &types, v)?);
            }
            coll.set_column(&name, values);
        }
        let mut changed = self.changed.borrow_mut();
        let number = (was.filter(|w| w.name == name && !next.is_new(&path)))
            .map_or_else(|| next.of_column(&path), |w| w.number);
        changed.columns.push(AddedColumn {
            path,
            name,
            types,
            title: a.title(),
            number,
        });
        Ok(())
    }

    fn remove_attribute(
        &self,
        ex: &mut Execution,
        name: &str,
        names: &[String],
        old: &mut Vec<Removed>,
    ) -> CallResult<()> {
        let mut changed = self.changed.borrow_mut();
        let column = (changed.columns.iter())
            .position(|c| same(&format!("{}.{}", c.path, c.name), name))
            .map(|i| changed.columns.remove(i));
        let mut gone = Vec::new();
        if let Some(c) = column {
            drop(changed);
            let table = match c.path.split_once('.') {
                None => self.attribute(&c.path),
                Some((object, section)) => match self.attribute(object) {
                    Some(o) => Some(ex.get_member(&o, section)?),
                    None => None,
                },
            };
            let mut values = Vec::new();
            if let Some(t) = table.as_ref().and_then(collection_of) {
                values = t.column_values(&c.name);
                t.remove_column(&c.name);
            }
            gone.push(format!("{}.{}", c.path, c.name));
            old.push(Removed {
                path: c.path,
                name: c.name,
                number: c.number,
                table: false,
                values,
            });
        } else {
            let Some(i) = changed.added.iter().position(|a| same(&a.name, name)) else {
                return Err(no_attribute(name));
            };
            let a = changed.added.remove(i);
            let (columns, rest) = std::mem::take(&mut changed.columns)
                .into_iter()
                .partition(|c| same(&c.path, name));
            changed.columns = rest;
            drop(changed);
            let columns: Vec<AddedColumn> = columns;
            let mut attrs = self.attrs.borrow_mut();
            let value = (attrs.iter().position(|(n, _)| same(n, name))).map(|i| attrs.remove(i).1);
            drop(attrs);
            let coll = value.as_ref().and_then(collection_of);
            for c in columns {
                gone.push(format!("{}.{}", c.path, c.name));
                old.push(Removed {
                    values: (coll.as_ref()).map_or_else(Vec::new, |t| t.column_values(&c.name)),
                    path: c.path,
                    name: c.name,
                    number: c.number,
                    table: false,
                });
            }
            gone.push(a.name.clone());
            old.push(Removed {
                path: String::new(),
                name: a.name,
                number: a.number,
                table: a.table,
                values: value.into_iter().collect(),
            });
        }
        for path in gone.iter().filter(|g| !names.contains(g)) {
            crate::items::delete_bound(ex, &self.items, path)?;
        }
        Ok(())
    }

    pub fn attribute_names(&self) -> Vec<String> {
        self.attrs.borrow().iter().map(|(n, _)| n.clone()).collect()
    }

    pub(crate) fn seed_current_item(&self, v: Value) {
        let old = std::mem::replace(&mut *self.current.borrow_mut(), v);
        drop(old);
        self.current_set.set(false);
    }

    pub(crate) fn assigned_current_item(&self) -> Option<Value> {
        self.current_set
            .get()
            .then(|| self.current.borrow().clone())
    }

    pub fn items(&self) -> &Value {
        &self.items
    }

    fn put_attr(&self, name: &str, v: Value) -> bool {
        let mut a = self.attrs.borrow_mut();
        let old = a
            .iter_mut()
            .find(|(n, _)| same(n, name))
            .map(|x| std::mem::replace(&mut x.1, v));
        drop(a);
        let found = old.is_some();
        drop(old);
        found
    }

    pub(crate) fn put_prop(&self, name: &str, v: Value) {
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

    pub(crate) fn set_title_from_client(&self, title: &str) {
        self.put_prop("Заголовок", Value::from(title));
    }

    pub(crate) fn set_read_only(&self, on: bool) {
        if self.read_only() != on {
            self.read_only_set.set(true);
            self.put_prop("ТолькоПросмотр", Value::Bool(on));
        }
    }

    pub(crate) fn set_read_only_known(&self, on: bool) {
        self.put_prop("ТолькоПросмотр", Value::Bool(on));
    }

    pub(crate) fn take_read_only_set(&self) -> bool {
        self.read_only_set.replace(false)
    }

    pub(crate) fn read_only(&self) -> bool {
        matches!(self.prop("ТолькоПросмотр"), Some(Value::Bool(true)))
    }

    pub(crate) fn title_now(&self) -> String {
        match self.prop("Заголовок") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        }
    }

    pub(crate) fn added_commands_count(&self) -> usize {
        self.prop("Команды")
            .as_ref()
            .and_then(|v| v.as_object())
            .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
            .map_or(0, |c| c.added_numbered().len())
    }

    pub(crate) fn retitled_commands(&self) -> Option<Value> {
        let v = self.prop("Команды")?;
        v.as_object()
            .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
            .is_some_and(|c| c.any_retitled())
            .then_some(v)
    }

    pub(crate) fn command_edits(&self) -> u64 {
        self.prop("Команды")
            .as_ref()
            .and_then(|v| v.as_object())
            .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
            .map_or(0, |c| c.edits())
    }

    pub(crate) fn property(&self, name: &str) -> Option<Value> {
        self.prop(name)
    }

    pub(crate) fn set_property(&self, name: &str, v: Value) {
        let mut props = self.props.borrow_mut();
        match props.iter_mut().find(|(n, _)| same(n, name)) {
            Some(slot) => slot.1 = v,
            None => props.push((name.to_string(), v)),
        }
    }

    pub(crate) fn prop(&self, name: &str) -> Option<Value> {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, v)| v.clone())
    }
}

fn array_values(ex: &mut Execution, v: &Value) -> Result<Vec<Value>, CallError> {
    if matches!(v, Value::Undefined) {
        return Ok(Vec::new());
    }
    let n = match ex.call_method(v, "Количество", &mut [], true)? {
        Value::Number(n) => n.to_i64().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::new();
    for i in 0..n {
        out.push(ex.call_method(v, "Получить", &mut [Arg::Val(Value::from(i))], true)?);
    }
    Ok(out)
}

fn default_of(ex: &mut Execution, types: &Value) -> Result<Value, CallError> {
    if matches!(types, Value::Undefined) {
        return Ok(Value::Undefined);
    }
    Ok(ex.call_method(
        types,
        "ПривестиЗначение",
        &mut [Arg::Val(Value::Undefined)],
        true,
    )?)
}

impl ServerFormObject {
    pub(crate) fn value_to_attribute(
        &self,
        ex: &mut Execution,
        v: &Value,
        name: &str,
    ) -> CallResult<()> {
        let name = name.to_string();
        let old = self.attribute(&name).ok_or_else(|| no_attribute(&name))?;
        data::check_columns(ex, v, &old)?;
        if !data::fill_form(ex, v, &old)? {
            let made = data::to_form(ex, v)?;
            self.put_attr(&name, made);
        }
        let strings = self
            .string_columns
            .borrow()
            .iter()
            .find(|(n, _)| same(n, &name))
            .map(|(_, c)| c.clone());
        if let (Some(columns), Some(now)) = (strings, self.attribute(&name)) {
            data::strings_of_columns(ex, &now, &columns)?;
        }
        let composite = self
            .composite_columns
            .borrow()
            .iter()
            .find(|(n, _)| same(n, &name))
            .map(|(_, c)| c.clone());
        if let (Some(columns), Some(now)) = (composite, self.attribute(&name)) {
            data::fit_composite_columns(ex, &now, &columns)?;
        }
        if let Some(now) = self.attribute(&name) {
            data::fit_columns(ex, &now)?;
        }
        if !self.filled_by_code(&name) {
            self.by_code.borrow_mut().push(name);
        }
        Ok(())
    }

    fn path_to_value(
        &self,
        ex: &mut Execution,
        name: &str,
        head: &str,
        rest: &str,
    ) -> CallResult<Value> {
        let mut v = self.attribute(head).ok_or_else(|| no_attribute(name))?;
        for step in rest.split('.') {
            v = ex.get_member(&v, step).map_err(|_| no_attribute(name))?;
        }
        if data::is_form_data(&v) {
            return Err(HostError::not_implemented("РеквизитФормыВЗначение", name).into());
        }
        Ok(v)
    }
}

fn object_attributes(
    ex: &mut Execution,
    kind: &str,
    object: &Value,
) -> CallResult<Option<Vec<(String, String, AttributeType)>>> {
    const DOCUMENT: &[(&str, &str)] = &[
        ("Ссылка", "Ссылка"),
        ("Номер", "Номер"),
        ("Дата", "Дата"),
        ("Проведен", "Проведен"),
        ("ПометкаУдаления", "Пометка удаления"),
    ];
    const CATALOG: &[(&str, &str)] = &[
        ("Ссылка", "Ссылка"),
        ("Код", "Код"),
        ("Наименование", "Наименование"),
        ("Владелец", "Владелец"),
        ("Родитель", "Родитель"),
        ("ЭтоГруппа", "Это группа"),
        ("ПометкаУдаления", "Пометка удаления"),
        ("Предопределенный", "Предопределенный"),
        ("ИмяПредопределенныхДанных", "Имя предопределенных данных"),
    ];
    let Some((word, name)) = kind.strip_prefix("cfg:").and_then(|k| k.split_once('.')) else {
        return Ok(None);
    };
    let (class, standard) = match word {
        "DocumentObject" => ("Документ", DOCUMENT),
        "CatalogObject" => ("Справочник", CATALOG),
        _ => return Ok(None),
    };
    let text = |v: Value| match v {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let all = ex.global_property("Метаданные")?;
    let full = Value::from(format!("{class}.{name}").as_str());
    let md = ex.call_method(&all, "НайтиПоПолномуИмени", &mut [Arg::Val(full)], true)?;
    let mut out = Vec::new();
    let described = ex.get_member(&md, "СтандартныеРеквизиты")?;
    for (name, title) in standard {
        if ex.get_member(object, name).is_err() {
            continue;
        }
        let absent = match (word, *name) {
            ("CatalogObject", "Владелец") => {
                let owners = ex.get_member(&md, "Владельцы")?;
                let n = ex.call_method(&owners, "Количество", &mut [], true)?;
                matches!(n, Value::Number(n) if n.to_i64() == Some(0))
            }
            ("CatalogObject", "Родитель") => {
                matches!(ex.get_member(&md, "Иерархический")?, Value::Bool(false))
            }
            _ => false,
        };
        if absent {
            continue;
        }
        let own = ex.index_get(&described, &Value::from(*name)).ok();
        let synonym = own
            .as_ref()
            .and_then(|a| ex.get_member(a, "Синоним").ok())
            .map(text)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| (*title).to_string());
        let ty = if *name == "ИмяПредопределенныхДанных" {
            let q =
                ex.construct_by_name("КвалификаторыСтроки", &mut [Arg::Val(Value::from(256_i64))])?;
            AttributeType::Given(ex.construct_by_name(
                "ОписаниеТипов",
                &mut [Arg::Val(Value::from("Строка")), Arg::Omitted, Arg::Val(q)],
            )?)
        } else {
            own.and_then(|a| ex.get_member(&a, "Тип").ok())
                .map_or(AttributeType::Unknown, AttributeType::Given)
        };
        out.push(((*name).to_string(), synonym, ty));
    }
    if word == "DocumentObject" {
        let name = "Движения".to_string();
        out.push((name.clone(), name, AttributeType::Unknown));
    }
    for (list, typed) in [("Реквизиты", true), ("ТабличныеЧасти", false)] {
        let list = ex.get_member(&md, list)?;
        let n = match ex.call_method(&list, "Количество", &mut [], true)? {
            Value::Number(n) => n.to_i64().unwrap_or(0),
            _ => 0,
        };
        for i in 0..n {
            let a = ex.call_method(&list, "Получить", &mut [Arg::Val(Value::from(i))], true)?;
            let name = text(ex.get_member(&a, "Имя")?);
            let synonym = text(ex.get_member(&a, "Синоним")?);
            let title = if synonym.is_empty() {
                crate::proto::title_of_name(&name)
            } else {
                synonym
            };
            let ty = if typed {
                AttributeType::Given(ex.get_member(&a, "Тип")?)
            } else {
                AttributeType::Unknown
            };
            out.push((name, title, ty));
        }
    }
    Ok(Some(out))
}

fn no_attribute(name: &str) -> CallError {
    HostError::text(
        &format!("Реквизит формы не найден ({name})"),
        &format!("Form attribute not found ({name})"),
    )
    .into()
}

impl HostObject for ServerFormObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let own_attr = self
            .attrs
            .borrow()
            .iter()
            .position(|(n, _)| same(n, name))
            .and_then(own);
        own_attr
            .or_else(|| {
                (self.write_spec.borrow().is_some()
                    && (same(name, "Записать") || same(name, "Write")))
                .then_some(WRITE_MEMBER)
            })
            .or_else(|| {
                let is = |ru: &str, en: &str| same(name, ru) || same(name, en);
                if is(
                    "ЗаблокироватьДанныеФормыДляРедактирования",
                    "LockFormDataForEdit",
                ) {
                    Some(LOCK_DATA)
                } else if is(
                    "РазблокироватьДанныеФормыДляРедактирования",
                    "UnlockFormDataForEdit",
                ) {
                    Some(UNLOCK_DATA)
                } else if self.write_spec.borrow().is_some() && is("Прочитать", "Read") {
                    Some(READ_MEMBER)
                } else {
                    None
                }
            })
            .or_else(|| {
                (self.main_kind.get().is_some()
                    && (same(name, "РежимВыбора") || same(name, "ChoiceMode")))
                .then_some(CHOICE_MEMBER)
            })
            .or_else(|| {
                if self.report.borrow().is_none() {
                    return None;
                }
                REPORT_EXTENSION
                    .iter()
                    .position(|(ru, en)| same(name, ru) || same(name, en))
                    .map(|i| MemberId(REPORT_EXTENSION_BASE + i as u32))
            })
            .or_else(|| self.exports().find(name))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if let Some(name) = report_extension(m) {
            let method = REPORT_EXTENSION
                .iter()
                .position(|(ru, _)| *ru == name)
                .is_some_and(|i| i >= 10);
            return Some(if method {
                MemberKind::Method {
                    is_function: true,
                    min_args: 0,
                    max_args: None,
                }
            } else {
                MemberKind::Property {
                    readable: true,
                    writable: true,
                }
            });
        }
        if m == CHOICE_MEMBER {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        if m == READ_MEMBER || m == LOCK_DATA || m == UNLOCK_DATA {
            return Some(MemberKind::Method {
                is_function: false,
                min_args: 0,
                max_args: Some(0),
            });
        }
        if m == WRITE_MEMBER {
            return Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(1),
            });
        }
        if crate::exports::is(m) {
            return self.exports().kind(m);
        }
        own_index(m).map(|_| MemberKind::Property {
            readable: true,
            writable: true,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(name) = report_extension(m) {
            return self.report_get(name);
        }
        if crate::exports::is(m) {
            let place = self.exports().var(m).ok_or_else(|| refuse(self.t, m))?;
            return Ok(place.get(ex)?);
        }
        if m == CHOICE_MEMBER {
            return Ok(self.prop("РежимВыбора").unwrap_or(Value::Bool(false)));
        }
        if let Some(i) = own_index(m) {
            let v = self
                .attrs
                .borrow()
                .get(i)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| refuse(self.t, m))?;
            return Ok(crate::opaque::made_sheet(ex, &v)?.unwrap_or(v));
        }
        match member_ru(self.t, m).unwrap_or("") {
            "Элементы" => Ok(self.items.clone()),
            "Параметры" => Ok(self.params.clone()),
            CURRENT_ITEM => Ok(self.current.borrow().clone()),
            APPEARANCE => {
                if let Some(v) = self.prop(APPEARANCE) {
                    return Ok(v);
                }
                if let Some(text) = &self.described_appearance {
                    let v = described_appearance(ex, text)?;
                    self.put_prop(APPEARANCE, v.clone());
                    return Ok(v);
                }
                let v = dcs_objects::new_conditional_appearance();
                self.put_prop(APPEARANCE, v.clone());
                Ok(v)
            }
            MODIFIED if self.modified.get().is_some() => {
                Ok(Value::Bool(self.modified.get().unwrap_or_default()))
            }
            MODIFIED if !self.created.get() => Ok(Value::Bool(self.opened_modified.get())),
            MODIFIED => {
                Err(HostError::not_implemented(FORM, "Модифицированность (на сервере)").into())
            }
            name => self.prop(name).ok_or_else(|| refuse(self.t, m).into()),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if let Some(name) = report_extension(m) {
            return self.report_set(ex, name, v);
        }
        if crate::exports::is(m) {
            let place = self.exports().var(m).ok_or_else(|| refuse(self.t, m))?;
            return Ok(place.set(ex, v)?);
        }
        if m == CHOICE_MEMBER {
            return Err(HostError::not_implemented(FORM, "РежимВыбора: присваивание").into());
        }
        if let Some(i) = own_index(m) {
            let attribute = self.attrs.borrow().get(i).cloned();
            if let Some((_, now)) = &attribute {
                data::keeps_form_data(ex, now)?;
            }
            let name = attribute.map(|x| x.0);
            let v = match (name.as_deref(), v) {
                (Some(name), Value::Date(d)) if !self.is_plain(name) => {
                    Value::Date(self.fit_date(name, d))
                }
                (Some(name), Value::Undefined)
                    if self.only_dates.borrow().iter().any(|n| same(n, name)) =>
                {
                    Value::Date(bsl_prim::BslDate::EMPTY)
                }
                (Some(name), Value::Bool(b))
                    if self.only_numbers.borrow().iter().any(|n| same(n, name)) =>
                {
                    Value::Number(bsl_prim::Number::from_i64(i64::from(b)))
                }
                (Some(name), v) => {
                    if self.untyped.borrow().iter().any(|n| same(n, name)) {
                        refuse_in_form_data(ex, &v)?;
                    }
                    self.cast_plain(ex, name, v)?
                }
                (None, v) => v,
            };
            let mut a = self.attrs.borrow_mut();
            let old = a.get_mut(i).map(|x| std::mem::replace(&mut x.1, v));
            drop(a);
            drop(old);
            return Ok(());
        }
        let Some(name) = member_ru(self.t, m) else {
            return Err(refuse(self.t, m).into());
        };
        if name == CURRENT_ITEM {
            let old = std::mem::replace(&mut *self.current.borrow_mut(), v);
            drop(old);
            self.current_set.set(true);
            return Ok(());
        }
        if name == MODIFIED {
            let on = crate::items::boolean_value(ex, &v)?;
            if self.modified.get().is_some() {
                self.modified.set(Some(on));
                self.modified_set.set(true);
            } else if !self.created.get() {
                self.opened_modified.set(on);
            } else if on || self.main_changed.get() {
                return Err(
                    HostError::not_implemented(FORM, "Модифицированность (на сервере)").into(),
                );
            }
            return Ok(());
        }
        if name == "ТолькоПросмотр" {
            let on = crate::items::boolean_value(ex, &v)?;
            self.set_read_only(on);
            return Ok(());
        }
        let v = if name == "Заголовок" {
            crate::items::title_value(ex, v, false)?
        } else if (name == PURPOSE_KEY || name == WINDOW_KEY) && !matches!(v, Value::String(_)) {
            if name == PURPOSE_KEY && matches!(v, Value::Object(_) | Value::Type(_)) {
                return Err(HostError::not_implemented(
                    FORM,
                    &format!("{name}: значение не строкой, числом, датой или булевым"),
                )
                .into());
            }
            Value::String(bsl_stdlib::present::present(ex, &v)?)
        } else if crate::data_settings::PROPERTIES
            .iter()
            .any(|(p, ..)| *p == name)
        {
            let kind = |v: &Value| v.as_object().map(|o| o.type_id());
            if kind(&v).is_none() || kind(&v) != self.prop(name).as_ref().and_then(kind) {
                return Err(HostError::key(bsl_stdlib::bind::msg::PROPERTY_TYPE_MISMATCH).into());
            }
            v
        } else {
            v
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
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if let Some(name) = report_extension(m) {
            return Err(HostError::not_implemented(FORM, name).into());
        }
        if m == WRITE_MEMBER {
            return self.write_on_server(ex, args);
        }
        if m == READ_MEMBER {
            return self.read_on_server(ex, args);
        }
        if m == LOCK_DATA {
            self.lock_data(ex)?;
            return Ok(Value::Undefined);
        }
        if m == UNLOCK_DATA {
            self.unlock_data(ex)?;
            return Ok(Value::Undefined);
        }
        if crate::exports::is(m) {
            return self
                .exports()
                .call(ex, m, args)
                .unwrap_or_else(|| Err(refuse(self.t, m).into()));
        }
        match member_ru(self.t, m).unwrap_or("") {
            "ПолучитьРеквизиты" => {
                let path = match args::value(ex, args, 0)? {
                    Value::Undefined => String::new(),
                    Value::String(s) => s.to_string_lossy(),
                    _ => {
                        return Err(bad_first_param().into());
                    }
                };
                self.get_attributes(ex, &path)
            }
            "ЗаблокироватьДанныеФормыДляРедактирования" => {
                self.lock_data(ex)?;
                Ok(Value::Undefined)
            }
            "РазблокироватьДанныеФормыДляРедактирования" =>
            {
                self.unlock_data(ex)?;
                Ok(Value::Undefined)
            }
            "ИзменитьРеквизиты" => {
                let added = args::value(ex, args, 0)?;
                let removed = args::value(ex, args, 1)?;
                self.change_attributes(ex, &added, &removed)?;
                Ok(Value::Undefined)
            }
            "РеквизитФормыВЗначение" => {
                let name = args::text(ex, args, 0)?;
                if let Some((head, rest)) = name.split_once('.') {
                    return self.path_to_value(ex, &name, head, rest);
                }
                let v = self.attribute(&name).ok_or_else(|| no_attribute(&name))?;
                match data::from_form(ex, &v)? {
                    Some(v) => {
                        appobj::objects::ask_use(ex, &v)?;
                        Ok(v)
                    }
                    None => Ok(v),
                }
            }
            "ЗначениеВРеквизитФормы" => {
                let v = args::value(ex, args, 0)?;
                let name = args::text(ex, args, 1)?;
                self.value_to_attribute(ex, &v, &name)?;
                if let Some(now) = self.attribute(&name) {
                    data::count_filled(&now);
                }
                Ok(Value::Undefined)
            }
            "УстановитьПараметрыФункциональныхОпцийФормы" =>
            {
                let v = args::value(ex, args, 0)?;
                self.set_fo_params(v);
                Ok(Value::Undefined)
            }
            "ПолучитьПараметрыФункциональныхОпцийФормы" => {
                match self.prop("ПараметрыФункциональныхОпцийФормы")
                {
                    Some(v) => Ok(v),
                    None => Ok(ex.construct_by_name("Структура", &mut [])?),
                }
            }
            "ПолучитьФункциональнуюОпциюФормы" => {
                let name = args::value(ex, args, 0)?;
                let mut call = vec![Arg::Val(name)];
                let params = self.fo_params();
                if !matches!(params, Value::Undefined) {
                    call.push(Arg::Val(params));
                }
                Ok(ex.call_global("ПолучитьФункциональнуюОпцию", &mut call)?)
            }
            "ПроверитьЗаполнение" => self.check_filling_on_server(ex, args),
            "ПолучитьДействие" => {
                let event = self.event(&args::text(ex, args, 0)?)?;
                let events = self.form_events.borrow();
                let set = events.iter().find(|(e, _)| e == event);
                Ok(Value::from(set.map_or("", |(_, h)| h.as_str())))
            }
            "УстановитьДействие" => {
                let event = self.event(&args::text(ex, args, 0)?)?;
                let action = args::text(ex, args, 1)?;
                self.set_handler(event, action)?;
                Ok(Value::Undefined)
            }
            _ => Err(refuse(self.t, m).into()),
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(match self.prop("Заголовок") {
            Some(Value::String(s)) => Some(s),
            _ => None,
        })
    }
}

const EVENTS: &[(&str, &str, bool)] = &[
    ("AfterWrite", "ПослеЗаписи", false),
    ("AfterWriteAtServer", "ПослеЗаписиНаСервере", false),
    ("BeforeClose", "ПередЗакрытием", true),
    ("BeforeWrite", "ПередЗаписью", false),
    ("BeforeWriteAtServer", "ПередЗаписьюНаСервере", false),
    ("ChoiceProcessing", "ОбработкаВыбора", true),
    ("ExternalEvent", "ВнешнееСобытие", true),
    (
        "FillCheckProcessingAtServer",
        "ОбработкаПроверкиЗаполненияНаСервере",
        true,
    ),
    ("NavigationProcessing", "ОбработкаПерехода", true),
    ("NewWriteProcessing", "ОбработкаЗаписиНового", true),
    ("NotificationProcessing", "ОбработкаОповещения", true),
    ("OnClose", "ПриЗакрытии", true),
    ("OnCreateAtServer", "ПриСозданииНаСервере", true),
    ("OnOpen", "ПриОткрытии", true),
    ("OnReadAtServer", "ПриЧтенииНаСервере", false),
    ("OnReopen", "ПриПовторномОткрытии", true),
    ("OnWriteAtServer", "ПриЗаписиНаСервере", false),
    ("URLProcessing", "ОбработкаНавигационнойСсылки", true),
];

const SETTINGS_EVENTS: &[&str] = &[
    "ПередЗагрузкойДанныхИзНастроекНаСервере",
    "ПриЗагрузкеДанныхИзНастроекНаСервере",
    "ПриСохраненииДанныхВНастройкахНаСервере",
    "ПередЗагрузкойВариантаНаСервере",
    "ПриЗагрузкеВариантаНаСервере",
    "ПриСохраненииВариантаНаСервере",
    "ПередЗагрузкойПользовательскихНастроекНаСервере",
    "ПриЗагрузкеПользовательскихНастроекНаСервере",
    "ПриСохраненииПользовательскихНастроекНаСервере",
    "ПриОбновленииСоставаПользовательскихНастроекНаСервере",
    "ПриИзмененииПараметровЭкрана",
    "ПриИзмененииДоступностиОсновногоСервера",
    "ОбработкаПолученияНавигационнойСсылки",
    "ОбработкаПолученияСпискаНавигационныхСсылок",
];

pub(crate) fn bad_first_param() -> HostError {
    bad_param(1)
}

pub(crate) fn bad_param(number: usize) -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: VALUE_MISMATCH,
        args: vec![number.to_string()],
        suffix: String::new(),
    });
    e
}

enum AttributeType {
    Described(crate::open::FieldType),
    Given(Value),
    Unknown,
}

struct AttributeInfo {
    name: String,
    path: String,
    title: String,
    saved: bool,
    ty: AttributeType,
    set: RefCell<Vec<(&'static str, Value)>>,
}

const ATTRIBUTE_INFO_PROPS: [&str; 4] = ["Имя", "Путь", "Заголовок", "СохраняемыеДанные"];

impl HostObject for AttributeInfo {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx("РеквизитФормы"))
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = type_idx("РеквизитФормы");
        let name = member_ru(t, m).unwrap_or("");
        if let Some((_, v)) = self.set.borrow().iter().find(|(n, _)| *n == name) {
            return Ok(v.clone());
        }
        match name {
            "Имя" => Ok(Value::from(self.name.as_str())),
            "Путь" => Ok(Value::from(self.path.as_str())),
            "Заголовок" => Ok(Value::from(self.title.as_str())),
            "СохраняемыеДанные" => Ok(Value::Bool(self.saved)),
            "ТипЗначения" => match &self.ty {
                AttributeType::Described(ty) if ty.ty.types.is_empty() => {
                    Ok(ex.construct_by_name("ОписаниеТипов", &mut [])?)
                }
                AttributeType::Described(ty) => match crate::open::attribute_description(ex, ty)? {
                    Some(v) => Ok(v),
                    None => Err(HostError::not_implemented(
                        "РеквизитФормы",
                        &format!("ТипЗначения: тип {}", ty.ty.types.join(", ")),
                    )
                    .into()),
                },
                AttributeType::Given(v) => Ok(v.clone()),
                AttributeType::Unknown => Err(refuse(t, m).into()),
            },
            _ => Err(refuse(t, m).into()),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let t = type_idx("РеквизитФормы");
        let Some(name) =
            member_ru(t, m).and_then(|n| ATTRIBUTE_INFO_PROPS.iter().find(|p| **p == n))
        else {
            return Err(refuse(t, m).into());
        };
        let mut set = self.set.borrow_mut();
        let old = match set.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => Some(std::mem::replace(&mut slot.1, v)),
            None => {
                set.push((name, v));
                None
            }
        };
        drop(set);
        drop(old);
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(type_idx("РеквизитФормы"), m).into())
    }
}

fn fixed_settings_in_use(ex: &mut Execution, data: &Value) -> CallResult<bool> {
    let Ok(composer) = ex.get_member(data, "КомпоновщикНастроек") else {
        return Ok(false);
    };
    let fixed = ex.get_member(&composer, "ФиксированныеНастройки")?;
    if matches!(fixed, Value::Undefined) {
        return Ok(false);
    }
    let params = ex.get_member(&fixed, "ПараметрыДанных")?;
    let params = ex.get_member(&params, "Элементы")?;
    if items_in_use(ex, &params, "ЗначенияВложенныхПараметров")? {
        return Ok(true);
    }
    let filter = ex.get_member(&fixed, "Отбор")?;
    let filter = ex.get_member(&filter, "Элементы")?;
    items_in_use(ex, &filter, "Элементы")
}

fn items_in_use(ex: &mut Execution, items: &Value, nested: &str) -> CallResult<bool> {
    let count = ex.call_method(items, "Количество", &mut [], true)?;
    let n = match count {
        Value::Number(n) => n.to_i64().unwrap_or(0),
        _ => 0,
    };
    for i in 0..n {
        let item = ex.call_method(items, "Получить", &mut [Arg::Val(Value::from(i))], true)?;
        if matches!(ex.get_member(&item, "Использование"), Ok(Value::Bool(true))) {
            return Ok(true);
        }
        if let Ok(sub) = ex.get_member(&item, nested)
            && !matches!(sub, Value::Undefined)
            && items_in_use(ex, &sub, nested)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn described_appearance(ex: &mut Execution, text: &str) -> CallResult<Value> {
    let refused = |e: &str| -> bsl_vm::CallError {
        HostError::not_implemented(
            FORM,
            &format!("УсловноеОформление (оформление описания: {e})"),
        )
        .into()
    };
    let read = |ex: &mut Execution| -> Result<Value, bsl_vm::CallError> {
        let r = ex.construct_by_name("ЧтениеXML", &mut [])?;
        ex.call_method(
            &r,
            "УстановитьСтроку",
            &mut [Arg::Val(Value::from(text))],
            false,
        )?;
        ex.call_method(&r, "ПерейтиКСодержимому", &mut [], true)?;
        let ser = ex.global_property("СериализаторXDTO")?;
        let settings = ex.call_method(&ser, "ПрочитатьXML", &mut [Arg::Val(r)], true)?;
        ex.get_member(&settings, "УсловноеОформление")
            .map_err(bsl_vm::CallError::Exc)
    };
    match read(ex) {
        Ok(v) => Ok(v),
        Err(bsl_vm::CallError::Exc(x)) => Err(refused(&crate::proto::exc_text(&x))),
        Err(bsl_vm::CallError::Host(h)) => {
            let x = ex.error(h);
            Err(refused(&crate::proto::exc_text(&x)))
        }
    }
}
